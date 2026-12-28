// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod address;
pub mod base64;
pub mod pcap;
pub mod usbip;
pub mod web_socket;

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::region;
use cap_common::system::socket::Socket;
use cap_common::system::system::System;

use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
use crate::cli::Status;
use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;
use crate::error::codes;
use crate::protocol::message::InputItem;
use crate::protocol::message::Messages;
use crate::protocol::message::SLOTS;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::protocol::stream;
use crate::protocol::stream::Line;
use crate::runtime::Queues;
use crate::transport::address::AddressKind;
use crate::transport::address::TransportAddress;
use crate::transport::address::find;
use crate::transport::address::find_last;
use crate::transport::web_socket::Framing;

pub const MAXIMUM_WATCHES: usize = 64;
pub const MAXIMUM_FRAMINGS: usize = 8;
pub const READ_CHUNK: usize = 4096;
pub const CHUNK_BYTES: usize = READ_CHUNK + web_socket::LEFTOVER_LIMIT;
pub const CHUNKS: usize = 64;
pub const WRITE_BYTES: usize = 1 << 20;
pub const WRITES: usize = 256;
pub const RESERVE: usize = 8;
const RETRY: u64 = 1_000_000_000;

pub struct Transport {
    pub address: TransportAddress,
    target: Option<File>,
}

fn failed(channel: &[u8], code: i32) -> Error {
    let mut number = Number::new();
    number.signed(i64::from(code));
    Error::of(
        ExitStatus::Refused,
        &[
            b"the transport for `",
            channel,
            b"` could not be opened (error ",
            number.bytes(),
            b")",
        ],
    )
    .with_code(codes::FILE)
}

fn failed_because(channel: &[u8], error: Error) -> Error {
    Error::of(
        ExitStatus::Refused,
        &[
            b"the transport for `",
            channel,
            b"` could not be opened: ",
            error.text(),
        ],
    )
    .with_code(codes::FILE)
}

impl Transport {
    pub fn open(
        address: TransportAddress,
        direction: Direction,
        channel: &[u8],
        io: &mut Io<'_>,
        printer: &Status,
    ) -> Result<Transport, Error> {
        let reads = direction.reads();
        let text = address.text();
        let file = match address.kind {
            AddressKind::Stdio => {
                if reads {
                    if io.system.is_terminal(File::INPUT)
                        && io.system.terminal_mode(File::INPUT, true).is_ok()
                    {
                        io.mark_raw_input(File::INPUT, false);
                        if io.system.is_terminal(File::OUTPUT) {
                            io.mark_raw_terminal(File::OUTPUT);
                        }
                    }
                    io.watch(File::INPUT, false)?;
                } else if io.system.is_terminal(File::INPUT)
                    && io.raw_input_file().is_none()
                    && io.system.terminal_mode(File::INPUT, true).is_ok()
                {
                    io.mark_raw_input(File::INPUT, true);
                    if io.system.is_terminal(File::OUTPUT) {
                        io.mark_raw_terminal(File::OUTPUT);
                    }
                    io.watch(File::INPUT, false)?;
                }
                Some(File::OUTPUT)
            }
            AddressKind::File => {
                if reads {
                    printer.status(io.system, b"Reading", text);
                }
                if direction.writes() {
                    printer.status(io.system, b"Writing", text);
                }
                let whole = match io.system.size(text) {
                    Ok(size) => size > 0,
                    Err(_) => false,
                };
                let access = match direction {
                    Direction::In => Some(Access::Read),
                    Direction::Out => Some(Access::Write),
                    Direction::InOut => Some(Access::Both),
                    Direction::None => None,
                };
                match access {
                    Some(Access::Read) if whole => None,
                    Some(access) => {
                        let file = match io.system.open(text, access) {
                            Ok(file) => file,
                            Err(code) => return Err(failed(channel, code)),
                        };
                        io.opened(file);
                        if reads
                            && io.system.is_terminal(file)
                            && io.system.terminal_mode(file, true).is_ok()
                        {
                            io.mark_raw_input(file, false);
                            io.mark_raw_terminal(file);
                        }
                        if reads && !whole {
                            io.watch(file, false)?;
                        }
                        Some(file)
                    }
                    None => None,
                }
            }
            AddressKind::Capture => {
                printer.status(io.system, b"Capturing", text);
                let file = match io.system.open(text, Access::Write) {
                    Ok(file) => file,
                    Err(code) => return Err(failed(channel, code)),
                };
                io.opened(file);
                if let Err(code) = io.system.write(file, &pcap::header()) {
                    return Err(failed(channel, code));
                }
                Some(file)
            }
            AddressKind::Terminal => {
                let file = match io.system.open(b"/dev/tty", Access::Both) {
                    Ok(file) => file,
                    Err(code) => return Err(failed(channel, code)),
                };
                io.opened(file);
                if io.system.terminal_mode(file, true).is_ok() {
                    io.mark_raw_input(file, !reads);
                    io.mark_raw_terminal(file);
                }
                if reads {
                    io.watch(file, false)?;
                }
                Some(file)
            }
            AddressKind::Tcp => {
                let file = connect_retrying(io, text, printer);
                printer.status(io.system, b"Attached", text);
                if reads {
                    io.watch(file, false)?;
                }
                Some(file)
            }
            AddressKind::TcpListen => {
                let listener = match io.system.listen(text, Socket::Tcp) {
                    Ok(file) => file,
                    Err(code) => return Err(failed(channel, code)),
                };
                let local = local_name(io, text, listener);
                printer.waiting(
                    io.system,
                    Phrase::of(&[b"for a connection on ", local.bytes()]).bytes(),
                );
                let accepted = io.system.accept(listener);
                io.system.close(listener);
                let file = match accepted {
                    Ok(file) => file,
                    Err(code) => return Err(failed(channel, code)),
                };
                io.opened(file);
                printer.status(
                    io.system,
                    b"Attached",
                    Phrase::of(&[b"a connection on ", local.bytes()]).bytes(),
                );
                if reads {
                    io.watch(file, false)?;
                }
                Some(file)
            }
            AddressKind::UsbipListen => {
                let listener = match io.system.listen(text, Socket::Tcp) {
                    Ok(file) => file,
                    Err(code) => return Err(failed(channel, code)),
                };
                io.opened(listener);
                let local = local_name(io, text, listener);
                printer.waiting(
                    io.system,
                    Phrase::of(&[b"for a USB/IP client on ", local.bytes()]).bytes(),
                );
                io.listen(listener, Marks::OnAccept)?;
                Some(listener)
            }
            AddressKind::Websocket => {
                let (host, path) = match find(text, b'/') {
                    Some(index) => (&text[..index], &text[index..]),
                    None => (text, b"/" as &[u8]),
                };
                let file = connect_retrying(io, host, printer);
                let mut leftover = [0u8; web_socket::LEFTOVER_LIMIT];
                let rest = match web_socket::connect(io.system, file, host, path, &mut leftover) {
                    Ok(rest) => rest,
                    Err(error) => return Err(failed_because(channel, error)),
                };
                io.frame(Framing::new(file, true, &leftover[..rest]))?;
                printer.status(
                    io.system,
                    b"Attached",
                    Phrase::of(&[b"ws://", host, path]).bytes(),
                );
                if reads {
                    io.watch(file, false)?;
                }
                Some(file)
            }
            AddressKind::WebsocketListen => {
                let listener = match io.system.listen(text, Socket::Tcp) {
                    Ok(file) => file,
                    Err(code) => return Err(failed(channel, code)),
                };
                let local = local_name(io, text, listener);
                printer.waiting(
                    io.system,
                    Phrase::of(&[b"for a WebSocket on ", local.bytes()]).bytes(),
                );
                let accepted = io.system.accept(listener);
                io.system.close(listener);
                let file = match accepted {
                    Ok(file) => file,
                    Err(code) => return Err(failed(channel, code)),
                };
                io.opened(file);
                let mut leftover = [0u8; web_socket::LEFTOVER_LIMIT];
                let rest = match web_socket::accept(io.system, file, &mut leftover) {
                    Ok(rest) => rest,
                    Err(error) => return Err(failed_because(channel, error)),
                };
                io.frame(Framing::new(file, false, &leftover[..rest]))?;
                printer.status(
                    io.system,
                    b"Attached",
                    Phrase::of(&[b"a WebSocket on ", local.bytes()]).bytes(),
                );
                if reads {
                    io.watch(file, false)?;
                }
                Some(file)
            }
            AddressKind::Unix => {
                let file = match io.system.connect(text, Socket::Unix) {
                    Ok(file) => file,
                    Err(code) => return Err(failed(channel, code)),
                };
                io.opened(file);
                printer.status(io.system, b"Attached", text);
                if reads {
                    io.watch(file, false)?;
                }
                Some(file)
            }
            AddressKind::UnixListen => {
                let listener = match io.system.listen(text, Socket::Unix) {
                    Ok(file) => file,
                    Err(code) => return Err(failed(channel, code)),
                };
                printer.waiting(
                    io.system,
                    Phrase::of(&[b"for a connection on ", text]).bytes(),
                );
                let accepted = io.system.accept(listener);
                io.system.close(listener);
                let file = match accepted {
                    Ok(file) => file,
                    Err(code) => return Err(failed(channel, code)),
                };
                io.opened(file);
                printer.status(io.system, b"Attached", text);
                if reads {
                    io.watch(file, false)?;
                }
                Some(file)
            }
            AddressKind::Program => {
                printer.status(
                    io.system,
                    b"Starting",
                    Phrase::of(&[b"`", text, b"`"]).bytes(),
                );
                let suffix: &[u8] = b" \"$@\"";
                if text.len() + suffix.len() > crate::error::PHRASE {
                    return Err(Error::refused(
                        Phrase::of(&[b"the `program:` command for `", channel, b"` is too long"])
                            .bytes(),
                    )
                    .with_help(b"a command is at most 1019 bytes; put a longer one in a script"));
                }
                let script = Phrase::of(&[text, suffix]);
                let arguments: [&[u8]; 5] = [b"-c", script.bytes(), b"sh", b"--channel", channel];
                let file = match io.system.spawn_piped(b"sh", &arguments, &[]) {
                    Ok(file) => file,
                    Err(code) => return Err(failed(channel, code)),
                };
                io.opened(file);
                if reads {
                    io.watch(file, false)?;
                }
                Some(file)
            }
            AddressKind::Device => {
                return Err(Error::not_built(
                    b"`device:`, which waits on the USB host role",
                ));
            }
        };
        Ok(Transport {
            address,
            target: if direction.writes() { file } else { None },
        })
    }

    pub fn write(&self, outbox: &mut Outbox, bytes: &[u8]) {
        if let Some(file) = self.target {
            outbox.write(file, bytes);
        }
    }

    pub fn write_field(&self, outbox: &mut Outbox, slot: u16, name: &[u8]) {
        if let Some(file) = self.target {
            outbox.write_field(file, slot, name);
        }
    }

    pub fn write_message(&self, outbox: &mut Outbox, slot: u16) {
        if let Some(file) = self.target {
            outbox.write_message(file, slot);
        }
    }
}

fn connect_retrying(io: &mut Io<'_>, host: &[u8], printer: &Status) -> File {
    let mut said_waiting = false;
    loop {
        if let Ok(file) = io.system.connect(host, Socket::Tcp) {
            io.opened(file);
            return file;
        }
        if !said_waiting {
            printer.waiting(io.system, Phrase::of(&[b"for ", host]).bytes());
            said_waiting = true;
        }
        io.system.sleep(RETRY);
    }
}

fn local_name(io: &Io<'_>, host: &[u8], listener: File) -> Phrase {
    let name = match find_last(host, b':') {
        Some(colon) => &host[..colon],
        None => host,
    };
    match io.system.local_port(listener) {
        Ok(port) => {
            let mut phrase = Phrase::of(&[name, b":"]);
            phrase.decimal(u64::from(port));
            phrase
        }
        Err(_) => Phrase::of(&[host]),
    }
}

pub const OPTION: OptionDefinition = OptionDefinition::value(
    b"transport-format",
    b"FORMAT",
    b"What a transport carries: messages (LISP lines, one message each) or raw bytes [default: by the transport]",
);

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum TransportFormat {
    Messages,
    Raw,
}

impl TransportFormat {
    pub fn choose(
        given: Option<&[u8]>,
        default: TransportFormat,
    ) -> Result<TransportFormat, Error> {
        match given {
            Some(text) => TransportFormat::parse(text),
            None => Ok(default),
        }
    }

    pub fn is_messages(&self) -> bool {
        *self == TransportFormat::Messages
    }

    pub fn parse(text: &[u8]) -> Result<TransportFormat, Error> {
        if text == b"messages" {
            return Ok(TransportFormat::Messages);
        }
        if text == b"raw" {
            return Ok(TransportFormat::Raw);
        }
        Err(Error::of(
            ExitStatus::Refused,
            &[b"`", text, b"` is not a transport format"],
        )
        .with_help(b"use `messages` or `raw`"))
    }

    pub fn refuse_raw(&self, what: &[u8]) -> Result<(), Error> {
        if *self == TransportFormat::Raw {
            return Err(Error::of(
                ExitStatus::Refused,
                &[
                    b"`raw` carries a device's bytes alone, and ",
                    what,
                    b" has none",
                ],
            )
            .with_help(b"`raw` is for uart and spi devices"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Marks {
    OnAccept,
    OnEnd,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Watch {
    Empty,
    Source {
        file: File,
        stage: usize,
        owner: Option<File>,
        mark_end: bool,
    },
    Listener {
        file: File,
        stage: usize,
        current: Option<File>,
        marks: Marks,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Chunks {
    region: u32,
    free: [u16; CHUNKS],
    free_count: usize,
}

impl Chunks {
    pub fn create() -> Result<Chunks, Error> {
        let region = match region::create(CHUNKS * CHUNK_BYTES) {
            Some(region) => region,
            None => return Err(Error::internal(b"the transport chunks could not be made")),
        };
        let mut chunks = Chunks {
            region,
            free: [0; CHUNKS],
            free_count: CHUNKS,
        };
        let mut index = 0;
        while index < CHUNKS {
            chunks.free[index] = (CHUNKS - 1 - index) as u16;
            index += 1;
        }
        Ok(chunks)
    }

    pub fn release(&mut self) {
        region::free(self.region);
    }

    pub fn free_count(&self) -> usize {
        self.free_count
    }

    pub fn store(&mut self, bytes: &[u8]) -> Option<u16> {
        if self.free_count == 0 || bytes.len() > CHUNK_BYTES {
            return None;
        }
        self.free_count -= 1;
        let chunk = self.free[self.free_count];
        region::write(self.region, usize::from(chunk) * CHUNK_BYTES, bytes);
        Some(chunk)
    }

    pub fn free(&mut self, chunk: u16) {
        if self.free_count < CHUNKS {
            self.free[self.free_count] = chunk;
            self.free_count += 1;
        }
    }

    pub fn read(&self, chunk: u16, length: u16, out: &mut [u8]) -> usize {
        let mut count = usize::from(length);
        if count > out.len() {
            count = out.len();
        }
        region::read(
            self.region,
            usize::from(chunk) * CHUNK_BYTES,
            &mut out[..count],
        )
    }
}

#[derive(Clone, Copy)]
struct RawTerminal {
    active: bool,
    file: File,
    last_cr: bool,
}

impl RawTerminal {
    const EMPTY: RawTerminal = RawTerminal {
        active: false,
        file: File::OUTPUT,
        last_cr: false,
    };
}

pub fn normalize_raw_tty_newlines(input: &[u8], out: &mut [u8], last_cr: &mut bool) -> usize {
    let mut r = 0;
    let mut w = 0;
    while r < input.len() && w < out.len() {
        let byte = input[r];
        if byte == b'\n' && !*last_cr && w + 1 < out.len() {
            out[w] = b'\r';
            out[w + 1] = b'\n';
            w += 2;
        } else {
            out[w] = byte;
            w += 1;
        }
        *last_cr = byte == b'\r';
        r += 1;
    }
    w
}

pub const CONSOLE_ESCAPE: u8 = 0x01;

pub fn filter_raw_tty_escape(
    input: &[u8],
    out: &mut [u8],
    escape_pending: &mut bool,
) -> (usize, bool) {
    let mut r = 0;
    let mut w = 0;
    while r < input.len() {
        let byte = input[r];
        r += 1;
        if *escape_pending {
            *escape_pending = false;
            if byte == b'x' || byte == b'X' || byte == 0x18 {
                return (w, true);
            }
            if byte == CONSOLE_ESCAPE {
                if w < out.len() {
                    out[w] = CONSOLE_ESCAPE;
                    w += 1;
                }
            } else {
                if w < out.len() {
                    out[w] = CONSOLE_ESCAPE;
                    w += 1;
                }
                if w < out.len() {
                    out[w] = byte;
                    w += 1;
                }
            }
        } else if byte == CONSOLE_ESCAPE {
            *escape_pending = true;
        } else if w < out.len() {
            out[w] = byte;
            w += 1;
        }
    }
    (w, false)
}

pub struct Io<'a> {
    pub system: &'a mut System,
    pub stage: usize,
    pub quit_requested: bool,
    framings: [Option<Framing>; MAXIMUM_FRAMINGS],
    opened: [Option<File>; MAXIMUM_WATCHES],
    printer: Status,
    raw_input: Option<File>,
    raw_input_escape: bool,
    raw_input_escape_only: bool,
    raw_terminals: [RawTerminal; MAXIMUM_FRAMINGS],
    watches: [Watch; MAXIMUM_WATCHES],
}

impl<'a> Io<'a> {
    pub fn new(system: &'a mut System, printer: Status) -> Io<'a> {
        Io {
            system,
            stage: 0,
            quit_requested: false,
            framings: [None; MAXIMUM_FRAMINGS],
            opened: [None; MAXIMUM_WATCHES],
            printer,
            raw_input: None,
            raw_input_escape: false,
            raw_input_escape_only: false,
            raw_terminals: [RawTerminal::EMPTY; MAXIMUM_FRAMINGS],
            watches: [Watch::Empty; MAXIMUM_WATCHES],
        }
    }

    pub fn mark_raw_input(&mut self, file: File, escape_only: bool) {
        self.raw_input = Some(file);
        self.raw_input_escape = false;
        self.raw_input_escape_only = escape_only;
    }

    pub fn raw_input_file(&self) -> Option<File> {
        self.raw_input
    }

    pub fn mark_raw_terminal(&mut self, file: File) {
        let mut index = 0;
        while index < MAXIMUM_FRAMINGS {
            if self.raw_terminals[index].active && self.raw_terminals[index].file == file {
                return;
            }
            index += 1;
        }
        index = 0;
        while index < MAXIMUM_FRAMINGS {
            if !self.raw_terminals[index].active {
                self.raw_terminals[index] = RawTerminal {
                    active: true,
                    file,
                    last_cr: false,
                };
                return;
            }
            index += 1;
        }
    }

    fn raw_terminal_index(&self, file: File) -> Option<usize> {
        let mut index = 0;
        while index < MAXIMUM_FRAMINGS {
            if self.raw_terminals[index].active && self.raw_terminals[index].file == file {
                return Some(index);
            }
            index += 1;
        }
        None
    }

    pub fn watch(&mut self, file: File, mark_end: bool) -> Result<(), Error> {
        self.add(Watch::Source {
            file,
            stage: self.stage,
            owner: None,
            mark_end,
        })
    }

    pub fn listen(&mut self, file: File, marks: Marks) -> Result<(), Error> {
        self.add(Watch::Listener {
            file,
            stage: self.stage,
            current: None,
            marks,
        })
    }

    pub fn frame(&mut self, framing: Framing) -> Result<(), Error> {
        let mut index = 0;
        while index < MAXIMUM_FRAMINGS {
            if self.framings[index].is_none() {
                self.framings[index] = Some(framing);
                return Ok(());
            }
            index += 1;
        }
        Err(Error::refused(b"more than 8 WebSocket transports are open"))
    }

    pub fn opened(&mut self, file: File) {
        let mut index = 0;
        while index < MAXIMUM_WATCHES {
            if self.opened[index].is_none() {
                self.opened[index] = Some(file);
                return;
            }
            index += 1;
        }
    }

    fn add(&mut self, watch: Watch) -> Result<(), Error> {
        let mut index = 0;
        while index < MAXIMUM_WATCHES {
            if self.watches[index] == Watch::Empty {
                self.watches[index] = watch;
                return Ok(());
            }
            index += 1;
        }
        Err(Error::of(
            ExitStatus::Refused,
            &[
                b"more than ",
                Number::of(MAXIMUM_WATCHES as u64).bytes(),
                b" transports are open",
            ],
        ))
    }

    pub fn is_waiting(&self) -> bool {
        let mut index = 0;
        while index < MAXIMUM_WATCHES {
            match self.watches[index] {
                Watch::Empty => {}
                Watch::Source { file, .. }
                    if self.raw_input_escape_only && self.raw_input == Some(file) => {}
                _ => return true,
            }
            index += 1;
        }
        false
    }

    pub fn poll(
        &mut self,
        timeout: u64,
        queues: &mut Queues,
        outbox: &mut Outbox,
    ) -> Result<(), Error> {
        let full = outbox.chunks.free_count() == 0;
        let mut files = [File::INPUT; MAXIMUM_WATCHES];
        let mut slots = [0usize; MAXIMUM_WATCHES];
        let mut count = 0;
        let mut index = 0;
        while index < MAXIMUM_WATCHES {
            let file = match self.watches[index] {
                Watch::Source { file, .. } => {
                    if full {
                        None
                    } else {
                        Some(file)
                    }
                }
                Watch::Listener { file, current, .. } => {
                    if current.is_none() {
                        Some(file)
                    } else {
                        None
                    }
                }
                Watch::Empty => None,
            };
            if let Some(file) = file {
                files[count] = file;
                slots[count] = index;
                count += 1;
            }
            index += 1;
        }
        if count == 0 {
            if timeout != u64::MAX && timeout != 0 {
                self.system.sleep(timeout);
            }
            return Ok(());
        }
        let mut ready = [false; MAXIMUM_WATCHES];
        if let Err(code) = self
            .system
            .poll(&files[..count], &mut ready[..count], timeout)
        {
            let mut number = Number::new();
            number.signed(i64::from(code));
            return Err(Error::of(
                ExitStatus::InternalError,
                &[b"waiting for input failed (error ", number.bytes(), b")"],
            ));
        }
        let mut index = 0;
        while index < count {
            if ready[index] {
                self.take(slots[index], queues, outbox)?;
            }
            index += 1;
        }
        Ok(())
    }

    fn deliver(queues: &mut Queues, outbox: &mut Outbox, stage: usize, bytes: &[u8]) {
        match outbox.chunks.store(bytes) {
            Some(chunk) => {
                let item = InputItem::Transport {
                    chunk,
                    length: bytes.len() as u16,
                };
                if !queues.push(stage, item) {
                    outbox.chunks.free(chunk);
                    outbox.overflowed = true;
                }
            }
            None => outbox.overflowed = true,
        }
    }

    fn mark(queues: &mut Queues, outbox: &mut Outbox, stage: usize) {
        if !queues.push(stage, InputItem::Mark) {
            outbox.overflowed = true;
        }
    }

    fn take(&mut self, slot: usize, queues: &mut Queues, outbox: &mut Outbox) -> Result<(), Error> {
        match self.watches[slot] {
            Watch::Empty => Ok(()),
            Watch::Listener {
                file, stage, marks, ..
            } => {
                let connection = match self.system.accept(file) {
                    Ok(connection) => connection,
                    Err(_) => return Ok(()),
                };
                self.watches[slot] = Watch::Listener {
                    file,
                    stage,
                    current: Some(connection),
                    marks,
                };
                if marks == Marks::OnEnd {
                    let port = match self.system.local_port(file) {
                        Ok(port) => port,
                        Err(_) => 0,
                    };
                    let mut phrase = Phrase::of(&[b"a debugger on port "]);
                    phrase.decimal(u64::from(port));
                    self.printer
                        .status(self.system, b"Attached", phrase.bytes());
                }
                self.add(Watch::Source {
                    file: connection,
                    stage,
                    owner: Some(file),
                    mark_end: marks == Marks::OnEnd,
                })?;
                if marks == Marks::OnAccept {
                    Io::mark(queues, outbox, stage);
                }
                Ok(())
            }
            Watch::Source {
                file,
                stage,
                owner,
                mark_end,
            } => {
                let mut buffer = [0u8; READ_CHUNK];
                let count = match self.system.read(file, &mut buffer) {
                    Ok(count) => count,
                    Err(_) => 0,
                };
                if count == 0 {
                    self.end(slot, file, owner);
                    if mark_end {
                        Io::mark(queues, outbox, stage);
                    }
                    return Ok(());
                }
                let framing = match self.framing(file) {
                    Some(framing) => framing,
                    None => {
                        if self.raw_input == Some(file) {
                            if self.raw_input_escape_only {
                                let mut idx = 0;
                                while idx < count {
                                    if buffer[idx] == 0x03 {
                                        self.quit_requested = true;
                                        return Ok(());
                                    }
                                    idx += 1;
                                }
                            }
                            let mut filtered = [0u8; READ_CHUNK + 1];
                            let (written, quit) = filter_raw_tty_escape(
                                &buffer[..count],
                                &mut filtered,
                                &mut self.raw_input_escape,
                            );
                            if quit {
                                self.quit_requested = true;
                                return Ok(());
                            }
                            if !self.raw_input_escape_only && written > 0 {
                                Io::deliver(queues, outbox, stage, &filtered[..written]);
                            }
                            return Ok(());
                        }
                        Io::deliver(queues, outbox, stage, &buffer[..count]);
                        return Ok(());
                    }
                };
                let mut payload = [0u8; CHUNK_BYTES];
                let mut replies = [0u8; web_socket::REPLY_LIMIT];
                let mut closed = true;
                let mut pushed = web_socket::Pushed {
                    payload: 0,
                    replies: 0,
                    failed: true,
                };
                if let Some(state) = &mut self.framings[framing] {
                    pushed = state.push(&buffer[..count], &mut payload, &mut replies);
                    closed = state.closed;
                }
                if pushed.replies > 0 {
                    let _ = self.system.write(file, &replies[..pushed.replies]);
                }
                if pushed.payload > 0 {
                    Io::deliver(queues, outbox, stage, &payload[..pushed.payload]);
                }
                if pushed.failed || closed {
                    self.end(slot, file, owner);
                    if mark_end {
                        Io::mark(queues, outbox, stage);
                    }
                }
                Ok(())
            }
        }
    }

    fn end(&mut self, slot: usize, file: File, owner: Option<File>) {
        self.watches[slot] = Watch::Empty;
        if let Some(listener) = owner {
            self.forget(listener, file);
        }
    }

    fn forget(&mut self, listener: File, file: File) {
        let mut index = 0;
        while index < MAXIMUM_WATCHES {
            match self.watches[index] {
                Watch::Listener {
                    file: found,
                    stage,
                    current: Some(current),
                    marks,
                } => {
                    if found == listener && current == file {
                        self.watches[index] = Watch::Listener {
                            file: found,
                            stage,
                            current: None,
                            marks,
                        };
                    }
                }
                Watch::Source { file: found, .. } if found == file => {
                    self.watches[index] = Watch::Empty;
                }
                _ => {}
            }
            index += 1;
        }
        self.system.close(file);
    }

    fn framing(&self, file: File) -> Option<usize> {
        let mut index = 0;
        while index < MAXIMUM_FRAMINGS {
            if let Some(framing) = &self.framings[index]
                && framing.file == file
            {
                return Some(index);
            }
            index += 1;
        }
        None
    }

    fn target(&self, file: File) -> Option<File> {
        let mut index = 0;
        while index < MAXIMUM_WATCHES {
            if let Watch::Listener {
                file: found,
                current,
                ..
            } = self.watches[index]
                && found == file
            {
                return current;
            }
            index += 1;
        }
        Some(file)
    }

    pub fn write(&mut self, file: File, bytes: &[u8]) -> Result<(), Error> {
        self.write_from(file, bytes, None)
    }

    fn write_from(
        &mut self,
        file: File,
        bytes: &[u8],
        source: Option<(u32, usize, usize)>,
    ) -> Result<(), Error> {
        let target = match self.target(file) {
            Some(target) => target,
            None => return Ok(()),
        };
        let length = match source {
            Some((_, _, length)) => length,
            None => bytes.len(),
        };
        let framing = self.framing(target);
        let mut result = Ok(());
        if let Some(index) = framing {
            let mut header = [0u8; web_socket::HEADER_LIMIT];
            let mut size = 0;
            if let Some(state) = &mut self.framings[index] {
                size = state.header(web_socket::BINARY, length, &mut header);
            }
            result = self.system.write(target, &header[..size]);
        }
        let raw_tty = if framing.is_none() {
            self.raw_terminal_index(target)
        } else {
            None
        };
        let mut piece = [0u8; 4096];
        let mut expanded = [0u8; 8192];
        let mut done = 0;
        while result.is_ok() && done < length {
            let mut count = length - done;
            if count > piece.len() {
                count = piece.len();
            }
            match source {
                Some((region_handle, at, _)) => {
                    region::read(region_handle, at + done, &mut piece[..count]);
                }
                None => piece[..count].copy_from_slice(&bytes[done..done + count]),
            }
            if let Some(index) = framing
                && let Some(state) = &self.framings[index]
            {
                state.mask(&mut piece[..count], done);
            }
            if let Some(rt) = raw_tty {
                let elen = normalize_raw_tty_newlines(
                    &piece[..count],
                    &mut expanded,
                    &mut self.raw_terminals[rt].last_cr,
                );
                result = self.system.write(target, &expanded[..elen]);
            } else {
                result = self.system.write(target, &piece[..count]);
            }
            done += count;
        }
        match result {
            Ok(()) => Ok(()),
            Err(code) => {
                if target != file {
                    self.forget(file, target);
                    return Ok(());
                }
                let mut number = Number::new();
                number.signed(i64::from(code));
                Err(Error::of(
                    ExitStatus::InternalError,
                    &[
                        b"writing to the transport failed (error ",
                        number.bytes(),
                        b")",
                    ],
                ))
            }
        }
    }

    pub fn flush(&mut self, outbox: &mut Outbox) -> Result<(), Error> {
        let mut index = 0;
        let mut outcome = Ok(());
        while index < outbox.write_count {
            let write = outbox.writes[index];
            if outcome.is_ok() {
                outcome = self.write_from(
                    write.file,
                    b"",
                    Some((
                        outbox.write_region,
                        write.start as usize,
                        write.length as usize,
                    )),
                );
            }
            index += 1;
        }
        outbox.write_count = 0;
        outbox.write_used = 0;
        outcome
    }

    pub fn close_all(&mut self) {
        if let Some(file) = self.raw_input.take() {
            let _ = self.system.terminal_mode(file, false);
        }
        let mut index = 0;
        while index < MAXIMUM_FRAMINGS {
            if let Some(state) = &mut self.framings[index] {
                let mut header = [0u8; web_socket::HEADER_LIMIT];
                let size = state.header(web_socket::CLOSE, 0, &mut header);
                let file = state.file;
                let _ = self.system.write(file, &header[..size]);
            }
            self.framings[index] = None;
            index += 1;
        }
        let mut index = 0;
        while index < MAXIMUM_WATCHES {
            if let Some(file) = self.opened[index] {
                self.system.close(file);
            }
            self.opened[index] = None;
            self.watches[index] = Watch::Empty;
            index += 1;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Write {
    file: File,
    start: u32,
    length: u32,
}

pub struct Outbox {
    pub messages: Messages,
    pub chunks: Chunks,
    pub now: u64,
    pub line: Line,
    pub overflowed: bool,
    outgoing: [u16; SLOTS],
    outgoing_count: usize,
    write_region: u32,
    write_used: usize,
    writes: [Write; WRITES],
    write_count: usize,
}

impl Outbox {
    pub fn create() -> Result<Outbox, Error> {
        let write_region = match region::create(WRITE_BYTES) {
            Some(region) => region,
            None => return Err(Error::internal(b"the write buffer could not be made")),
        };
        Ok(Outbox {
            messages: Messages::create()?,
            chunks: Chunks::create()?,
            now: 0,
            line: Line::create()?,
            overflowed: false,
            outgoing: [0; SLOTS],
            outgoing_count: 0,
            write_region,
            write_used: 0,
            writes: [Write {
                file: File::OUTPUT,
                start: 0,
                length: 0,
            }; WRITES],
            write_count: 0,
        })
    }

    pub fn release(&mut self) {
        self.messages.release();
        self.chunks.release();
        self.line.release();
        region::free(self.write_region);
    }

    pub fn room(&self) -> usize {
        let free = self.messages.free_count();
        free.saturating_sub(RESERVE)
    }

    pub fn send(&mut self, stamp: Stamp, channel: &[u8], kind: &[u8]) -> u16 {
        let slot = self.messages.allocate();
        self.messages.begin(slot, stamp, channel, kind);
        self.push(slot);
        slot
    }

    pub fn push(&mut self, slot: u16) {
        if self.outgoing_count >= SLOTS {
            self.overflowed = true;
            self.messages.free(slot);
            return;
        }
        self.outgoing[self.outgoing_count] = slot;
        self.outgoing_count += 1;
    }

    pub fn integer(&mut self, slot: u16, name: &[u8], value: u64) {
        self.messages.integer(slot, name, value);
    }

    pub fn boolean(&mut self, slot: u16, name: &[u8], value: bool) {
        self.messages.boolean(slot, name, value);
    }

    pub fn text(&mut self, slot: u16, name: &[u8], text: &[u8]) {
        self.messages.text(slot, name, text);
    }

    pub fn bytes(&mut self, slot: u16, name: &[u8], bytes: &[u8]) {
        self.messages.bytes(slot, name, bytes);
    }

    pub fn is_empty(&self) -> bool {
        self.outgoing_count == 0
    }

    pub fn outgoing_count(&self) -> usize {
        self.outgoing_count
    }

    pub fn outgoing(&self, index: usize) -> u16 {
        self.outgoing[index]
    }

    pub fn clear_outgoing(&mut self) {
        self.outgoing_count = 0;
    }

    pub fn discard(&mut self) {
        let mut index = 0;
        while index < self.outgoing_count {
            self.messages.free(self.outgoing[index]);
            index += 1;
        }
        self.outgoing_count = 0;
    }

    pub fn chunk(&self, chunk: u16, length: u16, out: &mut [u8]) -> usize {
        self.chunks.read(chunk, length, out)
    }

    pub fn write(&mut self, file: File, bytes: &[u8]) {
        if self.write_used + bytes.len() > WRITE_BYTES {
            self.overflowed = true;
            return;
        }
        region::write(self.write_region, self.write_used, bytes);
        self.note_write(file, bytes.len());
    }

    fn note_write(&mut self, file: File, length: usize) {
        let start = self.write_used;
        self.write_used += length;
        if self.write_count > 0 {
            let last = self.write_count - 1;
            let previous = self.writes[last];
            if previous.file == file && (previous.start + previous.length) as usize == start {
                self.writes[last].length += length as u32;
                return;
            }
        }
        if self.write_count >= WRITES {
            self.overflowed = true;
            return;
        }
        self.writes[self.write_count] = Write {
            file,
            start: start as u32,
            length: length as u32,
        };
        self.write_count += 1;
    }

    pub fn write_field(&mut self, file: File, slot: u16, name: &[u8]) {
        let (start, length) = match self.messages.find(slot, name) {
            Some(Value::Bytes { start, length }) => (start, length),
            Some(Value::Text { start, length }) => (start, length),
            _ => return,
        };
        if self.write_used + length as usize > WRITE_BYTES {
            self.overflowed = true;
            return;
        }
        let mut piece = [0u8; 4096];
        let mut done = 0;
        while done < length as usize {
            let got = self.messages.payload(slot, start, length, done, &mut piece);
            if got == 0 {
                break;
            }
            region::write(self.write_region, self.write_used + done, &piece[..got]);
            done += got;
        }
        self.note_write(file, done);
    }

    pub fn write_message(&mut self, file: File, slot: u16) {
        self.line.clear();
        stream::encode(&self.messages, slot, &mut self.line);
        self.write_line(file);
    }

    pub fn write_line(&mut self, file: File) {
        if self.line.overflowed {
            self.overflowed = true;
            return;
        }
        let length = self.line.length();
        if self.write_used + length > WRITE_BYTES {
            self.overflowed = true;
            return;
        }
        let mut piece = [0u8; 4096];
        let mut done = 0;
        while done < length {
            let got = self.line.read(done, &mut piece);
            if got == 0 {
                break;
            }
            region::write(self.write_region, self.write_used + done, &piece[..got]);
            done += got;
        }
        self.note_write(file, done);
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Direction {
    In,
    InOut,
    None,
    Out,
}

impl Direction {
    pub fn reads(&self) -> bool {
        *self == Direction::In || *self == Direction::InOut
    }

    pub fn writes(&self) -> bool {
        *self == Direction::InOut || *self == Direction::Out
    }
}
