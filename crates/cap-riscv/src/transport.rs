// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod address;
pub mod base64;
pub mod chunks;
pub mod direction;
pub mod io;
pub mod marks;
pub mod outbox;
pub mod pcap;
pub mod transport_format;
pub mod usbip;
pub mod web_socket;

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::socket::Socket;

use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
use crate::cli::Status;
use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;
use crate::error::codes;
use crate::transport::address::AddressKind;
use crate::transport::address::TransportAddress;
use crate::transport::address::find;
use crate::transport::address::find_last;
pub use crate::transport::chunks::Chunks;
pub use crate::transport::direction::Direction;
pub use crate::transport::io::Io;
pub use crate::transport::marks::Marks;
pub use crate::transport::outbox::Outbox;
pub use crate::transport::transport_format::TransportFormat;
use crate::transport::web_socket::Framing;

pub const CHUNKS: usize = 64;
pub const CHUNK_BYTES: usize = READ_CHUNK + web_socket::LEFTOVER_LIMIT;
pub const CONSOLE_ESCAPE: u8 = 0x01;
pub const MAXIMUM_FRAMINGS: usize = 8;
pub const MAXIMUM_WATCHES: usize = 64;
pub const OPTION: OptionDefinition = OptionDefinition::value(
    b"transport-format",
    b"FORMAT",
    b"What a transport carries: messages (LISP lines, one message each) or raw bytes [default: by the transport]",
);
pub const READ_CHUNK: usize = 4096;
pub const RESERVE: usize = 8;
pub const WRITES: usize = 256;
pub const WRITE_BYTES: usize = 1 << 20;

const RETRY: u64 = 1_000_000_000;

#[derive(Clone, Copy)]
struct RawTerminal {
    active: bool,
    file: File,
    last_cr: bool,
}

pub struct Transport {
    pub address: TransportAddress,
    target: Option<File>,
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
struct Write {
    file: File,
    start: u32,
    length: u32,
}

impl RawTerminal {
    const EMPTY: RawTerminal = RawTerminal {
        active: false,
        file: File::OUTPUT,
        last_cr: false,
    };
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
