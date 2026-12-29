// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod sd_card_device;

use cap_common::system::system::System;

use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
use crate::devices::backends::block::refused;
pub use crate::devices::backends::sdcard::sd_card_device::SdCardDevice;
use crate::devices::sd_card::BLOCK_SIZE;
use crate::devices::sd_card::CAPACITY_UNIT;
use crate::devices::sd_card::MAXIMUM_CAPACITY_UNITS;
use crate::devices::stage::Attachment;
use crate::error::Error;
use crate::error::Number;
use crate::trace::Path;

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
