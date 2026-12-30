// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod block_device;

use cap_common::system::access::Access;
use cap_common::system::system::System;

use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
pub use crate::devices::backends::block::block_device::BlockDevice;
use crate::devices::stage::Attachment;
use crate::error::Error;
use crate::error::Number;
use crate::error::codes;
use crate::trace::Path;

pub const ABOUT: &[u8] = b"A disk, joined to an image file";
pub const OPTIONS: &[OptionDefinition] = &[
    OptionDefinition::value(b"file", b"FILE", b"Alias for image"),
    OptionDefinition::value(b"image", b"FILE", b"The disk image"),
    OptionDefinition::value(b"latency", b"DURATION", b"Of each request, in guest time")
        .with_default(b"0.1ms"),
    OptionDefinition::value(b"rate", b"BYTES", b"A second, in guest time")
        .with_default(b"100000000"),
    OptionDefinition::flag(b"read-only", b"Refuse writes"),
    OptionDefinition::value(
        b"snapshot",
        b"FILE",
        b"Send writes to this file, and leave the image as it is",
    ),
];

const PIECE: usize = 4096;
const SECTOR_SIZE: u64 = 512;

pub fn attachment(
    system: &mut System,
    command_line: &CommandLine,
) -> Result<Option<Attachment>, Error> {
    let address = match command_line.integer(b"address")? {
        Some(address) => address,
        None => return Err(Error::refused(b"`at=` is needed")),
    };
    let path = image(command_line)?;
    let size = match system.size(path.bytes()) {
        Ok(size) => size,
        Err(code) => return Err(refused(path.bytes(), code)),
    };
    let latency = match command_line.duration(b"latency")? {
        Some(latency) => latency,
        None => 0,
    };
    let rate = match command_line.integer(b"rate")? {
        Some(rate) => rate,
        None => u64::MAX,
    };
    let mut attachment = Attachment::new(b"block", address);
    attachment.add(b"capacity", size / SECTOR_SIZE);
    attachment.add(b"latency", latency);
    attachment.add(b"rate", rate);
    attachment.add(
        b"read-only",
        if command_line.flag(b"read-only") {
            1
        } else {
            0
        },
    );
    if let Some(interrupt) = command_line.integer(b"interrupt")? {
        attachment.add(b"interrupt", interrupt);
    }
    Ok(Some(attachment))
}

pub fn copy_file(system: &mut System, from: &[u8], to: &[u8]) -> Result<(), Error> {
    let source = match system.open(from, Access::Read) {
        Ok(file) => file,
        Err(code) => return Err(refused(from, code)),
    };
    let target = match system.open(to, Access::Write) {
        Ok(file) => file,
        Err(code) => {
            system.close(source);
            return Err(refused(to, code));
        }
    };
    let mut buffer = [0u8; PIECE];
    let mut outcome = Ok(());
    loop {
        let count = match system.read(source, &mut buffer) {
            Ok(count) => count,
            Err(code) => {
                outcome = Err(refused(from, code));
                break;
            }
        };
        if count == 0 {
            break;
        }
        if let Err(code) = system.write(target, &buffer[..count]) {
            outcome = Err(refused(to, code));
            break;
        }
    }
    system.close(source);
    system.close(target);
    outcome
}

pub fn refused(path: &[u8], code: i32) -> Error {
    let mut number = Number::new();
    number.signed(i64::from(code));
    Error::of(
        ExitStatus::Refused,
        &[
            b"`",
            path,
            b"` could not be opened (error ",
            number.bytes(),
            b")",
        ],
    )
    .with_code(codes::FILE)
}

fn image(command_line: &CommandLine) -> Result<Path, Error> {
    let found = match command_line.value(b"image") {
        Some(path) => Some(path),
        None => command_line.value(b"file"),
    };
    match found {
        Some(path) => Path::new(path),
        None => Err(Error::refused(b"`--image` is needed")),
    }
}
