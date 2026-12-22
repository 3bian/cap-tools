// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;

use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
use crate::devices::backends::block::refused;
use crate::devices::sd_card::BLOCK_SIZE;
use crate::devices::sd_card::CAPACITY_UNIT;
use crate::devices::sd_card::CardStorage;
use crate::devices::sd_card::MAXIMUM_CAPACITY_UNITS;
use crate::devices::sd_card::SdCard;
use crate::devices::stage::Attachment;
use crate::error::Error;
use crate::error::Number;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::protocol::sizes::MESSAGE_LIMIT;
use crate::trace::Path;
use crate::transport::Io;
use crate::transport::Outbox;

pub const ABOUT: &[u8] = b"A microSD card in SPI mode, answering from an image file";

pub const OPTIONS: &[OptionDefinition] = &[
    OptionDefinition::value(b"chip-select", b"N", b"The chip select, 0 to 3"),
    OptionDefinition::value(b"image", b"FILE", b"The card's image"),
    OptionDefinition::flag(b"read-only", b"Refuse writes, as a write-protected card"),
    OptionDefinition::flag(
        b"snapshot",
        b"Keep writes in memory, and leave the image as it is",
    ),
];

pub struct SdCardDevice {
    image: Path,
    read_only: bool,
    snapshot: bool,
    blocks: u64,
    card: Option<SdCard>,
}

fn image(command_line: &CommandLine) -> Result<Path, Error> {
    match command_line.value(b"image") {
        Some(path) => Path::new(path),
        None => Err(Error::refused(b"`image=` is needed")),
    }
}

fn image_size(system: &mut System, path: &[u8]) -> Result<u64, Error> {
    let size = match system.size(path) {
        Ok(size) => size,
        Err(code) => return Err(refused(path, code)),
    };
    if size % BLOCK_SIZE as u64 != 0 {
        return Err(Error::of(
            ExitStatus::Refused,
            &[b"`", path, b"` is ", Number::of(size).bytes(), b" bytes, not a whole number of 512-byte blocks"],
        )
        .with_help(b"an SD card's image is a whole number of 512 KiB, such as one made by `mkfs.fat -C card.img 1024`"));
    }
    if size % CAPACITY_UNIT != 0 || size == 0 || size / CAPACITY_UNIT > MAXIMUM_CAPACITY_UNITS {
        return Err(Error::of(
            ExitStatus::Refused,
            &[
                b"`",
                path,
                b"` is ",
                Number::of(size).bytes(),
                b" bytes, and an SD card's capacity is a whole number of 512 KiB from 512 KiB to 2 TiB",
            ],
        )
        .with_help(b"`truncate -s` it to a multiple of 512 KiB, or make it with `mkfs.fat -C card.img 1024`"));
    }
    Ok(size)
}

pub fn attachment(
    system: &mut System,
    command_line: &CommandLine,
) -> Result<Option<Attachment>, Error> {
    let address = match command_line.integer(b"address")? {
        Some(address) => address,
        None => return Err(Error::refused(b"`at=` is needed")),
    };
    let chip_select = match command_line.integer(b"chip-select")? {
        Some(chip_select) => chip_select,
        None => return Err(Error::refused(b"`chip-select=` is needed")),
    };
    if chip_select > 3 {
        return Err(Error::of(
            ExitStatus::Refused,
            &[
                b"chip select ",
                Number::of(chip_select).bytes(),
                b" is not 0 to 3",
            ],
        ));
    }
    let path = image(command_line)?;
    image_size(system, path.bytes())?;
    let mut attachment = Attachment::new(b"spi", address);
    attachment.add(b"chip-select", chip_select);
    if let Some(interrupt) = command_line.integer(b"interrupt")? {
        attachment.add(b"interrupt", interrupt);
    }
    Ok(Some(attachment))
}

impl SdCardDevice {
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
}
