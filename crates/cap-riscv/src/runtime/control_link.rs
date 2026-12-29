// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::ExitStatus;
use crate::cli::Status;
use crate::error::Error;
use crate::protocol::message::InputItem;
use crate::protocol::stream::MessageDecoder;
use crate::transport::CHUNK_BYTES;
use crate::transport::Direction;
use crate::transport::Io;
use crate::transport::Outbox;
use crate::transport::Transport;
use crate::transport::address::TransportAddress;

use super::Disposition;
use super::Progress;

pub struct ControlLink {
    pub(super) address: TransportAddress,
    pub(super) decoder: MessageDecoder,
    pub(super) transport: Option<Transport>,
    pub(super) backlog: bool,
}

impl ControlLink {
    pub fn advance(&mut self, outbox: &mut Outbox) -> Result<Progress, Error> {
        if self.backlog {
            self.drain(outbox)?;
            if self.backlog {
                return Ok(Progress::Blocked);
            }
            return Ok(Progress::Running);
        }
        Ok(Progress::Waiting)
    }

    pub fn finish(&mut self, _outbox: &mut Outbox) -> Result<ExitStatus, Error> {
        Ok(ExitStatus::Success)
    }

    pub fn new(address: TransportAddress) -> Result<ControlLink, Error> {
        Ok(ControlLink {
            address,
            decoder: MessageDecoder::create()?,
            transport: None,
            backlog: false,
        })
    }

    pub fn receive(&mut self, item: InputItem, outbox: &mut Outbox) -> Result<Disposition, Error> {
        match item {
            InputItem::Mark => {
                self.decoder.restart();
                Ok(Disposition::Take)
            }
            InputItem::Transport { chunk, length } => {
                if self.backlog {
                    return Ok(Disposition::Keep);
                }
                let mut buffer = [0u8; CHUNK_BYTES];
                let count = outbox.chunk(chunk, length, &mut buffer);
                self.decoder.push(&buffer[..count])?;
                self.drain(outbox)?;
                Ok(Disposition::Take)
            }
            InputItem::Message(slot) => {
                let messages = &outbox.messages;
                if messages.channel(slot).is(b"control")
                    && !messages.stamp(slot).is_to_center()
                    && let Some(transport) = &self.transport
                {
                    transport.write_message(outbox, slot);
                }
                Ok(Disposition::Pass)
            }
            InputItem::Ended => Ok(Disposition::Pass),
        }
    }

    pub fn release(&mut self) {
        self.decoder.release();
    }

    pub fn start(
        &mut self,
        io: &mut Io<'_>,
        _outbox: &mut Outbox,
        printer: &Status,
    ) -> Result<(), Error> {
        self.transport = Some(Transport::open(
            self.address,
            Direction::InOut,
            b"control",
            io,
            printer,
        )?);
        Ok(())
    }

    pub(super) fn drain(&mut self, outbox: &mut Outbox) -> Result<(), Error> {
        self.backlog = false;
        loop {
            if outbox.room() == 0 {
                self.backlog = true;
                return Ok(());
            }
            let slot = match self.decoder.next(&mut outbox.messages)? {
                Some(slot) => slot,
                None => return Ok(()),
            };
            let ours = outbox.messages.channel(slot).is(b"control");
            if ours && outbox.messages.stamp(slot).is_to_center() {
                outbox.push(slot);
            } else {
                outbox.messages.free(slot);
            }
        }
    }
}
