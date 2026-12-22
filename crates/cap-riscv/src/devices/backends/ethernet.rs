// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
use crate::devices::stage::Attachment;
use crate::error::Error;

pub const ABOUT: &[u8] = b"A network device, joined to a transport";

pub const OPTIONS: &[OptionDefinition] = &[
    OptionDefinition::value(b"mac", b"ADDRESS", b"The MAC address")
        .with_default(b"52:54:00:12:34:56"),
    OptionDefinition::value(b"speed", b"BITS", b"Bits a second on the wire")
        .with_default(b"1000000000"),
];

fn hex_digit(byte: u8) -> Option<u64> {
    if byte >= b'0' && byte <= b'9' {
        Some(u64::from(byte - b'0'))
    } else if byte >= b'a' && byte <= b'f' {
        Some(u64::from(byte - b'a' + 10))
    } else if byte >= b'A' && byte <= b'F' {
        Some(u64::from(byte - b'A' + 10))
    } else {
        None
    }
}

fn mac(text: &[u8]) -> Option<u64> {
    let mut value = 0u64;
    let mut parts = 0;
    let mut digits = 0;
    let mut part = 0u64;
    let mut index = 0;
    while index <= text.len() {
        if index == text.len() || text[index] == b':' {
            if digits == 0 || digits > 2 {
                return None;
            }
            value = (value << 8) | part;
            parts += 1;
            part = 0;
            digits = 0;
        } else {
            let digit = hex_digit(text[index])?;
            part = part * 16 + digit;
            digits += 1;
        }
        index += 1;
    }
    if parts == 6 { Some(value) } else { None }
}

pub fn attachment(command_line: &CommandLine) -> Result<Option<Attachment>, Error> {
    let address = match command_line.integer(b"address")? {
        Some(address) => address,
        None => {
            if let Some(out) = command_line.value(b"out")
                && out.len() >= 8
                && &out[..8] == b"capture:"
            {
                return Ok(None);
            }
            return Err(Error::refused(b"`at=` is needed")
                .with_help(b"or watch `ethernet0` with `--out capture:FILE`"));
        }
    };
    let mut attachment = Attachment::new(b"ethernet", address);
    if let Some(interrupt) = command_line.integer(b"interrupt")? {
        attachment.add(b"interrupt", interrupt);
    }
    let text = match command_line.value(b"mac") {
        Some(text) => text,
        None => b"52:54:00:12:34:56" as &[u8],
    };
    match mac(text) {
        Some(value) => attachment.add(b"mac", value),
        None => {
            return Err(Error::of(
                ExitStatus::Refused,
                &[
                    b"`--mac ",
                    text,
                    b"` is not six bytes in hexadecimal, such as `52:54:00:12:34:56`",
                ],
            ));
        }
    }
    if let Some(value) = command_line.integer(b"speed")? {
        attachment.add(b"speed", value);
    }
    Ok(Some(attachment))
}
