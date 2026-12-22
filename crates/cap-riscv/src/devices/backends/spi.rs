// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::CommandLine;
use crate::cli::OptionDefinition;
use crate::devices::stage::Attachment;
use crate::error::Error;

pub const ABOUT: &[u8] = b"One chip select of an SPI controller, joined to a transport";

pub const OPTIONS: &[OptionDefinition] = &[OptionDefinition::value(
    b"chip-select",
    b"N",
    b"The chip select, 0 to 3",
)];

pub fn attachment(command_line: &CommandLine) -> Result<Option<Attachment>, Error> {
    let address = match command_line.integer(b"address")? {
        Some(address) => address,
        None => return Err(Error::refused(b"`at=` is needed")),
    };
    let mut attachment = Attachment::new(b"spi", address);
    if let Some(interrupt) = command_line.integer(b"interrupt")? {
        attachment.add(b"interrupt", interrupt);
    }
    if let Some(value) = command_line.integer(b"chip-select")? {
        attachment.add(b"chip-select", value);
    }
    Ok(Some(attachment))
}
