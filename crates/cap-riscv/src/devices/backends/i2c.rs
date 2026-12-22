// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
use crate::devices::stage::Attachment;
use crate::error::Error;
use crate::error::Number;

pub const ABOUT: &[u8] = b"One target on an I2C bus, joined to a transport";

pub const OPTIONS: &[OptionDefinition] = &[
    OptionDefinition::value(
        b"target",
        b"TARGET",
        b"The address of the target: 7 bits, or 10 with --ten-bit",
    ),
    OptionDefinition::flag(b"ten-bit", b"The target has a 10-bit address"),
];
const TEN_BIT: u64 = 1 << 15;

pub fn attachment(command_line: &CommandLine) -> Result<Option<Attachment>, Error> {
    let address = match command_line.integer(b"address")? {
        Some(address) => address,
        None => return Err(Error::refused(b"`at=` is needed")),
    };
    let mut attachment = Attachment::new(b"i2c", address);
    if let Some(interrupt) = command_line.integer(b"interrupt")? {
        attachment.add(b"interrupt", interrupt);
    }
    if let Some(value) = command_line.integer(b"target")? {
        let ten_bit = command_line.flag(b"ten-bit");
        let limit = if ten_bit { 0x3ff } else { 0x7f };
        if value > limit {
            return Err(Error::of(
                ExitStatus::Refused,
                &[
                    b"`--target ",
                    Number::of_hex(value).bytes(),
                    b"` is more than ",
                    Number::of_hex(limit).bytes(),
                ],
            ));
        }
        let flag = if ten_bit { TEN_BIT } else { 0 };
        attachment.add(b"target", value | flag);
    }
    Ok(Some(attachment))
}
