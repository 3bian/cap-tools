// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;

use crate::cli::CommandLine;
use crate::devices::backends::block::refused;
use crate::devices::sd_card::BLOCK_SIZE;
use crate::devices::sd_card::CardStorage;
use crate::devices::sd_card::SdCard;
use crate::error::Error;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::protocol::sizes::MESSAGE_LIMIT;
use crate::trace::Path;
use crate::transport::Io;
use crate::transport::Outbox;

use super::image;
use super::image_size;

pub struct SdCardDevice {
    pub(super) image: Path,
    pub(super) read_only: bool,
    pub(super) snapshot: bool,
    pub(super) blocks: u64,
    pub(super) card: Option<SdCard>,
}

impl SdCardDevice {
    pub fn answer(
        &mut self,
        system: &mut System,
        outbox: &mut Outbox,
        slot: u16,
        channel: &[u8],
    ) -> Result<bool, Error> {
        let card = match &mut self.card {
            Some(card) => card,
            None => return Ok(false),
        };
        let kind = outbox.messages.kind(slot);
        if kind.is(b"data") {
            let (start, length) = match outbox.messages.find(slot, b"bytes") {
                Some(Value::Bytes { start, length }) => (start, length),
                _ => (0, 0),
            };
            let length = if length as usize > MESSAGE_LIMIT {
                MESSAGE_LIMIT as u32
            } else {
                length
            };
            let answer = outbox.send(Stamp::Next, channel, b"data");
            let offset = outbox
                .messages
                .reserve_bytes(answer, b"bytes", length as usize);
            let mut sent = [0u8; 512];
            let mut received = [0u8; 512];
            let mut done = 0;
            while done < length as usize {
                let got = outbox
                    .messages
                    .payload(slot, start, length, done, &mut sent);
                if got == 0 {
                    break;
                }
                card.exchange_all(system, &sent[..got], &mut received[..got]);
                outbox
                    .messages
                    .put_bytes(answer, offset + done, &received[..got]);
                done += got;
            }
            return Ok(true);
        }
        if kind.is(b"select") {
            if outbox.messages.integer_of(slot, b"active") == Some(0) {
                card.deselect();
            }
            return Ok(false);
        }
        Ok(false)
    }

    pub fn build(system: &mut System, command_line: &CommandLine) -> Result<SdCardDevice, Error> {
        if command_line.value(b"in").is_some()
            || command_line.value(b"io").is_some()
            || command_line.value(b"out").is_some()
        {
            return Err(Error::refused(
                b"an `sdcard` answers from its image, and takes no `in=`, `io=` or `out=`",
            ));
        }
        let path = image(command_line)?;
        let size = image_size(system, path.bytes())?;
        Ok(SdCardDevice {
            image: path,
            read_only: command_line.flag(b"read-only"),
            snapshot: command_line.flag(b"snapshot"),
            blocks: size / BLOCK_SIZE as u64,
            card: None,
        })
    }

    pub fn release(&mut self) {
        if let Some(card) = &mut self.card {
            card.storage.release();
        }
    }

    pub fn start(&mut self, io: &mut Io<'_>) -> Result<(), Error> {
        let path = self.image.bytes();
        let writable = !self.read_only && !self.snapshot;
        let access = if writable { Access::Both } else { Access::Read };
        let file = match io.system.open(path, access) {
            Ok(file) => file,
            Err(code) => return Err(refused(path, code)),
        };
        io.opened(file);
        let storage = if self.snapshot {
            match CardStorage::snapshot(file, self.blocks) {
                Some(storage) => storage,
                None => {
                    return Err(Error::internal(
                        b"no memory for an SD card snapshot's overlay",
                    ));
                }
            }
        } else {
            CardStorage::file(file, self.blocks)
        };
        self.card = Some(SdCard::new(storage, self.read_only));
        Ok(())
    }
}
