// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
use crate::devices::stage::Attachment;
use crate::error::Error;
use crate::error::Number;
use crate::error::codes;
use crate::protocol::message::Stamp;
use crate::trace::Path;
use crate::transport::Io;
use crate::transport::Outbox;

pub const ABOUT: &[u8] = b"A disk, joined to an image file";

pub const OPTIONS: &[OptionDefinition] = &[
    OptionDefinition::value(b"image", b"FILE", b"The disk image"),
    OptionDefinition::value(b"latency", b"DURATION", b"Of each request, in guest time")
        .with_default(b"0.1ms"),
    OptionDefinition::value(b"rate", b"BYTES", b"A second, in guest time")
        .with_default(b"100000000"),
    OptionDefinition::flag(b"read-only", b"Refuse writes"),
    OptionDefinition::value(
        b"snapshot",
        b"FILE",
        b"Send writes to this file, and leave the image as it is",
    ),
];

const SECTOR_SIZE: u64 = 512;
const PIECE: usize = 4096;

pub struct BlockDevice {
    image: Path,
    snapshot: Option<Path>,
    read_only: bool,
    file: Option<File>,
}

fn image(command_line: &CommandLine) -> Result<Path, Error> {
    match command_line.value(b"image") {
        Some(path) => Path::new(path),
        None => Err(Error::refused(b"`--image` is needed")),
    }
}

pub fn refused(path: &[u8], code: i32) -> Error {
    let mut number = Number::new();
    number.signed(i64::from(code));
    Error::of(
        ExitStatus::Refused,
        &[
            b"`",
            path,
            b"` could not be opened (error ",
            number.bytes(),
            b")",
        ],
    )
    .with_code(codes::FILE)
}

pub fn copy_file(system: &mut System, from: &[u8], to: &[u8]) -> Result<(), Error> {
    let source = match system.open(from, Access::Read) {
        Ok(file) => file,
        Err(code) => return Err(refused(from, code)),
    };
    let target = match system.open(to, Access::Write) {
        Ok(file) => file,
        Err(code) => {
            system.close(source);
            return Err(refused(to, code));
        }
    };
    let mut buffer = [0u8; PIECE];
    let mut outcome = Ok(());
    loop {
        let count = match system.read(source, &mut buffer) {
            Ok(count) => count,
            Err(code) => {
                outcome = Err(refused(from, code));
                break;
            }
        };
        if count == 0 {
            break;
        }
        if let Err(code) = system.write(target, &buffer[..count]) {
            outcome = Err(refused(to, code));
            break;
        }
    }
    system.close(source);
    system.close(target);
    outcome
}

pub fn attachment(
    system: &mut System,
    command_line: &CommandLine,
) -> Result<Option<Attachment>, Error> {
    let address = match command_line.integer(b"address")? {
        Some(address) => address,
        None => return Err(Error::refused(b"`at=` is needed")),
    };
    let path = image(command_line)?;
    let size = match system.size(path.bytes()) {
        Ok(size) => size,
        Err(code) => return Err(refused(path.bytes(), code)),
    };
    let latency = match command_line.duration(b"latency")? {
        Some(latency) => latency,
        None => 0,
    };
    let rate = match command_line.integer(b"rate")? {
        Some(rate) => rate,
        None => u64::MAX,
    };
    let mut attachment = Attachment::new(b"block", address);
    attachment.add(b"capacity", size / SECTOR_SIZE);
    attachment.add(b"latency", latency);
    attachment.add(b"rate", rate);
    attachment.add(
        b"read-only",
        if command_line.flag(b"read-only") {
            1
        } else {
            0
        },
    );
    if let Some(interrupt) = command_line.integer(b"interrupt")? {
        attachment.add(b"interrupt", interrupt);
    }
    Ok(Some(attachment))
}

impl BlockDevice {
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

    fn read_sectors(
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

    fn write_sectors(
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
}
