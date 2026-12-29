// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;

use crate::cli::ExitStatus;
use crate::cli::Status;
use crate::error::Error;
use crate::protocol::message::InputItem;
use crate::runtime::Disposition;
use crate::runtime::Progress;
use crate::transport::Io;
use crate::transport::Outbox;

use super::Path;
use super::destination;

pub struct Recorder {
    pub(super) path: Path,
    pub(super) output: Option<File>,
}

impl Recorder {
    pub fn advance(&mut self, _outbox: &mut Outbox) -> Result<Progress, Error> {
        Ok(Progress::Waiting)
    }

    pub fn build(path: &[u8]) -> Result<Recorder, Error> {
        Ok(Recorder {
            path: Path::new(path)?,
            output: None,
        })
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

    pub fn release(&mut self) {}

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
