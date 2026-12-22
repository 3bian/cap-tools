// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod replay;

use cap_common::system::access::Access;
use cap_common::system::file::File;

use crate::cli::ExitStatus;
use crate::cli::Status;
use crate::error::Error;
use crate::error::Number;
use crate::error::codes;
use crate::protocol::message::InputItem;
use crate::runtime::Disposition;
use crate::runtime::Progress;
use crate::transport::Io;
use crate::transport::Outbox;

pub const PATH_LIMIT: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Path {
    bytes: [u8; PATH_LIMIT],
    length: usize,
}

impl Path {
    pub fn new(text: &[u8]) -> Result<Path, Error> {
        if text.is_empty() {
            return Err(Error::refused(b"name a file"));
        }
        if text.len() > PATH_LIMIT {
            return Err(Error::refused(b"a path is over 512 bytes"));
        }
        let mut path = Path {
            bytes: [0; PATH_LIMIT],
            length: text.len(),
        };
        path.bytes[..text.len()].copy_from_slice(text);
        Ok(path)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

pub fn destination(io: &mut Io<'_>, path: &Path) -> Result<File, Error> {
    if path.bytes() == b"-" {
        return Ok(File::OUTPUT);
    }
    match io.system.open(path.bytes(), Access::Write) {
        Ok(file) => {
            io.opened(file);
            Ok(file)
        }
        Err(code) => {
            let mut number = Number::new();
            number.signed(i64::from(code));
            Err(Error::of(
                ExitStatus::Refused,
                &[
                    b"`",
                    path.bytes(),
                    b"` could not be written (error ",
                    number.bytes(),
                    b")",
                ],
            )
            .with_code(codes::FILE))
        }
    }
}

pub struct Tracer {
    path: Path,
    output: Option<File>,
}

impl Tracer {
    pub fn build(path: &[u8]) -> Result<Tracer, Error> {
        Ok(Tracer {
            path: Path::new(path)?,
            output: None,
        })
    }

    pub fn release(&mut self) {}

    pub fn advance(&mut self, _outbox: &mut Outbox) -> Result<Progress, Error> {
        Ok(Progress::Waiting)
    }

    pub fn finish(&mut self, _outbox: &mut Outbox) -> Result<ExitStatus, Error> {
        Ok(ExitStatus::Success)
    }

    pub fn receive(&mut self, item: InputItem, outbox: &mut Outbox) -> Result<Disposition, Error> {
        let slot = match item {
            InputItem::Message(slot) => slot,
            _ => return Ok(Disposition::Pass),
        };
        let messages = &outbox.messages;
        if messages.stamp(slot).is_to_center() {
            return Ok(Disposition::Pass);
        }
        let end = messages.channel(slot).is(b"*") && messages.kind(slot).is(b"end");
        if !end && !messages.channel(slot).is(b"trace") {
            return Ok(Disposition::Pass);
        }
        let input = messages.kind(slot).is(b"input");
        if let Some(file) = self.output {
            outbox.write_message(file, slot);
        }
        if input || end {
            Ok(Disposition::Pass)
        } else {
            Ok(Disposition::Take)
        }
    }

    pub fn start(
        &mut self,
        io: &mut Io<'_>,
        _outbox: &mut Outbox,
        _printer: &Status,
    ) -> Result<(), Error> {
        self.output = Some(destination(io, &self.path)?);
        Ok(())
    }
}

pub struct Recorder {
    path: Path,
    output: Option<File>,
}

impl Recorder {
    pub fn build(path: &[u8]) -> Result<Recorder, Error> {
        Ok(Recorder {
            path: Path::new(path)?,
            output: None,
        })
    }

    pub fn release(&mut self) {}

    pub fn advance(&mut self, _outbox: &mut Outbox) -> Result<Progress, Error> {
        Ok(Progress::Waiting)
    }

    pub fn finish(&mut self, _outbox: &mut Outbox) -> Result<ExitStatus, Error> {
        Ok(ExitStatus::Success)
    }

    pub fn receive(&mut self, item: InputItem, outbox: &mut Outbox) -> Result<Disposition, Error> {
        let slot = match item {
            InputItem::Message(slot) => slot,
            _ => return Ok(Disposition::Pass),
        };
        let wanted = outbox.messages.is(slot, b"trace", b"input")
            && !outbox.messages.stamp(slot).is_to_center();
        if wanted && let Some(file) = self.output {
            outbox.write_message(file, slot);
        }
        Ok(Disposition::Pass)
    }

    pub fn start(
        &mut self,
        io: &mut Io<'_>,
        _outbox: &mut Outbox,
        _printer: &Status,
    ) -> Result<(), Error> {
        self.output = Some(destination(io, &self.path)?);
        Ok(())
    }
}
