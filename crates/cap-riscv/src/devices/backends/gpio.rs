// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::CommandLine;
use crate::cli::OptionDefinition;
use crate::devices::stage::Attachment;
use crate::error::Error;

pub const ABOUT: &[u8] = b"A block of GPIO pins, joined to a transport";

pub const OPTIONS: &[OptionDefinition] =
    &[OptionDefinition::value(b"pin-count", b"N", b"How many pins").with_default(b"32")];

pub fn attachment(command_line: &CommandLine) -> Result<Option<Attachment>, Error> {
    let address = match command_line.integer(b"address")? {
        Some(address) => address,
        None => return Err(Error::refused(b"`at=` is needed")),
    };
    let mut attachment = Attachment::new(b"gpio", address);
    if let Some(interrupt) = command_line.integer(b"interrupt")? {
        attachment.add(b"interrupt", interrupt);
    }
    if let Some(value) = command_line.integer(b"pin-count")? {
        attachment.add(b"pin-count", value);
    }
    Ok(Some(attachment))
}
