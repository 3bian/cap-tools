// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::region;
use cap_common::system::system::System;

use crate::cli::ExitStatus;
use crate::cli::Status;
use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;
use crate::protocol::message::InputItem;
use crate::runtime::Queues;
use crate::transport::web_socket::Framing;

use super::CHUNK_BYTES;
use super::MAXIMUM_FRAMINGS;
use super::MAXIMUM_WATCHES;
use super::Marks;
use super::Outbox;
use super::READ_CHUNK;
use super::RawTerminal;
use super::Watch;
use super::filter_raw_tty_escape;
use super::normalize_raw_tty_newlines;
use super::web_socket;

pub struct Io<'a> {
    pub system: &'a mut System,
    pub stage: usize,
    pub quit_requested: bool,
    pub(super) framings: [Option<Framing>; MAXIMUM_FRAMINGS],
    pub(super) opened: [Option<File>; MAXIMUM_WATCHES],
    pub(super) printer: Status,
    pub(super) raw_input: Option<File>,
    pub(super) raw_input_escape: bool,
    pub(super) raw_input_escape_only: bool,
    pub(super) raw_terminals: [RawTerminal; MAXIMUM_FRAMINGS],
    pub(super) watches: [Watch; MAXIMUM_WATCHES],
}

impl<'a> Io<'a> {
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

    pub fn listen(&mut self, file: File, marks: Marks) -> Result<(), Error> {
        self.add(Watch::Listener {
            file,
            stage: self.stage,
            current: None,
            marks,
        })
    }

    pub fn mark_raw_input(&mut self, file: File, escape_only: bool) {
        self.raw_input = Some(file);
        self.raw_input_escape = false;
        self.raw_input_escape_only = escape_only;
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

    pub fn raw_input_file(&self) -> Option<File> {
        self.raw_input
    }

    pub fn watch(&mut self, file: File, mark_end: bool) -> Result<(), Error> {
        self.add(Watch::Source {
            file,
            stage: self.stage,
            owner: None,
            mark_end,
        })
    }

    pub fn write(&mut self, file: File, bytes: &[u8]) -> Result<(), Error> {
        self.write_from(file, bytes, None)
    }

    pub(super) fn add(&mut self, watch: Watch) -> Result<(), Error> {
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

    pub(super) fn deliver(queues: &mut Queues, outbox: &mut Outbox, stage: usize, bytes: &[u8]) {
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

    pub(super) fn end(&mut self, slot: usize, file: File, owner: Option<File>) {
        self.watches[slot] = Watch::Empty;
        if let Some(listener) = owner {
            self.forget(listener, file);
        }
    }

    pub(super) fn forget(&mut self, listener: File, file: File) {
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

    pub(super) fn framing(&self, file: File) -> Option<usize> {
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

    pub(super) fn mark(queues: &mut Queues, outbox: &mut Outbox, stage: usize) {
        if !queues.push(stage, InputItem::Mark) {
            outbox.overflowed = true;
        }
    }

    pub(super) fn raw_terminal_index(&self, file: File) -> Option<usize> {
        let mut index = 0;
        while index < MAXIMUM_FRAMINGS {
            if self.raw_terminals[index].active && self.raw_terminals[index].file == file {
                return Some(index);
            }
            index += 1;
        }
        None
    }

    pub(super) fn take(&mut self, slot: usize, queues: &mut Queues, outbox: &mut Outbox) -> Result<(), Error> {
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

    pub(super) fn target(&self, file: File) -> Option<File> {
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

    pub(super) fn write_from(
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
}
