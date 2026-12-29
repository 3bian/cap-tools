// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::cli::CommandLine;
use crate::error::Error;
use crate::protocol::message::Stamp;
use crate::trace::Path;
use crate::transport::Io;
use crate::transport::Outbox;

use super::PIECE;
use super::SECTOR_SIZE;
use super::copy_file;
use super::image;
use super::refused;

pub struct BlockDevice {
    pub(super) image: Path,
    pub(super) snapshot: Option<Path>,
    pub(super) read_only: bool,
    pub(super) file: Option<File>,
}

impl BlockDevice {
    pub fn answer(
        &mut self,
        system: &mut System,
        outbox: &mut Outbox,
        slot: u16,
        channel: &[u8],
    ) -> Result<bool, Error> {
        let kind = outbox.messages.kind(slot);
        let sector = match outbox.messages.integer_of(slot, b"sector") {
            Some(sector) => sector,
            None => 0,
        };
        if kind.is(b"flush") {
            let synced = match self.file {
                Some(file) => system.sync(file).is_ok(),
                None => false,
            };
            let kind: &[u8] = if synced { b"done" } else { b"error" };
            outbox.send(Stamp::Next, channel, kind);
            return Ok(true);
        }
        if kind.is(b"read") {
            let length = match outbox.messages.integer_of(slot, b"length") {
                Some(length) => length as usize,
                None => 0,
            };
            let answer = outbox.send(Stamp::Next, channel, b"data");
            if !self.read_sectors(system, sector, length, outbox, answer) {
                outbox
                    .messages
                    .begin(answer, Stamp::Next, channel, b"error");
            }
            return Ok(true);
        }
        if kind.is(b"write") {
            if self.read_only || !self.write_sectors(system, sector, outbox, slot) {
                outbox.send(Stamp::Next, channel, b"error");
            } else {
                outbox.send(Stamp::Next, channel, b"done");
            }
            return Ok(true);
        }
        Ok(false)
    }

    pub fn build(_system: &mut System, command_line: &CommandLine) -> Result<BlockDevice, Error> {
        let snapshot = match command_line.value(b"snapshot") {
            Some(path) => Some(Path::new(path)?),
            None => None,
        };
        Ok(BlockDevice {
            image: image(command_line)?,
            snapshot,
            read_only: command_line.flag(b"read-only"),
            file: None,
        })
    }

    pub fn start(&mut self, io: &mut Io<'_>) -> Result<(), Error> {
        let path = match self.snapshot {
            Some(snapshot) => {
                copy_file(io.system, self.image.bytes(), snapshot.bytes())?;
                snapshot
            }
            None => self.image,
        };
        let access = if self.read_only {
            Access::Read
        } else {
            Access::Both
        };
        let file = match io.system.open(path.bytes(), access) {
            Ok(file) => file,
            Err(code) => return Err(refused(path.bytes(), code)),
        };
        io.opened(file);
        self.file = Some(file);
        Ok(())
    }

    pub(super) fn read_sectors(
        &mut self,
        system: &mut System,
        sector: u64,
        length: usize,
        outbox: &mut Outbox,
        answer: u16,
    ) -> bool {
        let file = match self.file {
            Some(file) => file,
            None => return false,
        };
        if system.seek(file, sector * SECTOR_SIZE).is_err() {
            return false;
        }
        let offset = outbox.messages.reserve_bytes(answer, b"bytes", length);
        let mut buffer = [0u8; PIECE];
        let mut done = 0;
        while done < length {
            let mut count = length - done;
            if count > PIECE {
                count = PIECE;
            }
            let mut got = 0;
            while got < count {
                match system.read(file, &mut buffer[got..count]) {
                    Ok(0) => return false,
                    Ok(read) => got += read,
                    Err(_) => return false,
                }
            }
            outbox
                .messages
                .put_bytes(answer, offset + done, &buffer[..count]);
            done += count;
        }
        true
    }

    pub(super) fn write_sectors(
        &mut self,
        system: &mut System,
        sector: u64,
        outbox: &Outbox,
        slot: u16,
    ) -> bool {
        let file = match self.file {
            Some(file) => file,
            None => return false,
        };
        if system.seek(file, sector * SECTOR_SIZE).is_err() {
            return false;
        }
        let (start, length) = match outbox.messages.find(slot, b"bytes") {
            Some(crate::protocol::message::Value::Bytes { start, length }) => (start, length),
            _ => (0, 0),
        };
        let mut buffer = [0u8; PIECE];
        let mut done = 0;
        while done < length as usize {
            let got = outbox
                .messages
                .payload(slot, start, length, done, &mut buffer);
            if got == 0 || system.write(file, &buffer[..got]).is_err() {
                return false;
            }
            done += got;
        }
        true
    }
}
