// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::CommandLine;
use crate::cli::OptionDefinition;
use crate::devices::stage::Attachment;
use crate::error::Error;

pub const ABOUT: &[u8] = b"A UART, joined to a transport";

pub const OPTIONS: &[OptionDefinition] = &[OptionDefinition::value(
    b"baud",
    b"N",
    b"A serial port's speed [default: what the firmware sets]",
)];

pub fn attachment(command_line: &CommandLine) -> Result<Option<Attachment>, Error> {
    let address = match command_line.integer(b"address")? {
        Some(address) => address,
        None => return Ok(None),
    };
    let mut attachment = Attachment::new(b"uart", address);
    if let Some(interrupt) = command_line.integer(b"interrupt")? {
        attachment.add(b"interrupt", interrupt);
    }
    Ok(Some(attachment))
}
