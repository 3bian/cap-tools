// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod usb_device;

use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
pub use crate::devices::backends::usb::usb_device::UsbDevice;
use crate::devices::stage::Attachment;
use crate::error::Error;

pub const ABOUT: &[u8] = b"One end of a USB cable, joined to a transport";
pub const OPTIONS: &[OptionDefinition] = &[
    OptionDefinition::value(
        b"port",
        b"N",
        b"host: the guest controller's port this stage plugs into, 1 to 4",
    )
    .with_default(b"1"),
    OptionDefinition::value(
        b"role",
        b"ROLE",
        b"device: the guest is a USB device; host: the guest is a USB host",
    )
    .with_default(b"device"),
];

pub fn attachment(command_line: &CommandLine) -> Result<Option<Attachment>, Error> {
    let address = match command_line.integer(b"address")? {
        Some(address) => address,
        None => return Err(Error::refused(b"`at=` is needed")),
    };
    let given = role(command_line);
    let role: &'static [u8] = if given == b"device" {
        b"device"
    } else if given == b"host" {
        b"host"
    } else {
        return Err(Error::of(
            ExitStatus::Refused,
            &[
                b"`--role ",
                given,
                b"` is not a role: use `device` or `host`",
            ],
        ));
    };
    let mut attachment = Attachment::new(b"usb", address);
    attachment.set_role(role);
    if let Some(interrupt) = command_line.integer(b"interrupt")? {
        attachment.add(b"interrupt", interrupt);
    }
    if let Some(port) = command_line.integer(b"port")? {
        attachment.add(b"port", port);
    }
    Ok(Some(attachment))
}

fn is_usbip(command_line: &CommandLine, name: &[u8]) -> bool {
    match command_line.value(name) {
        Some(value) => value.starts_with(b"usbip-listen:"),
        None => false,
    }
}

fn role(command_line: &CommandLine) -> &[u8] {
    match command_line.value(b"role") {
        Some(role) => role,
        None => b"device",
    }
}
