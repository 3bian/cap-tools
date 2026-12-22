// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::CommandLine;
use crate::cli::ExitStatus;
use crate::cli::OptionDefinition;
use crate::devices::stage::Attachment;
use crate::error::Error;
use crate::transport::Outbox;
use crate::transport::Transport;
use crate::transport::usbip::UsbipServer;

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

fn role(command_line: &CommandLine) -> &[u8] {
    match command_line.value(b"role") {
        Some(role) => role,
        None => b"device",
    }
}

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

pub struct UsbDevice {
    server: Option<UsbipServer>,
}

fn is_usbip(command_line: &CommandLine, name: &[u8]) -> bool {
    match command_line.value(name) {
        Some(value) => value.starts_with(b"usbip-listen:"),
        None => false,
    }
}

impl UsbDevice {
    pub fn build(command_line: &CommandLine) -> Result<UsbDevice, Error> {
        if is_usbip(command_line, b"in") || is_usbip(command_line, b"out") {
            return Err(Error::refused(
                b"`usbip-listen:` goes both ways: give it to `--io`",
            ));
        }
        let exported = is_usbip(command_line, b"io");
        if exported && role(command_line) != b"device" {
            return Err(Error::refused(
                b"`usbip-listen:` exports a guest that is a USB device",
            ));
        }
        let server = if exported {
            Some(UsbipServer::create()?)
        } else {
            None
        };
        Ok(UsbDevice { server })
    }

    pub fn release(&mut self) {
        if let Some(server) = &mut self.server {
            server.release();
        }
        self.server = None;
    }

    pub fn answer(
        &mut self,
        outbox: &mut Outbox,
        slot: u16,
        channel: &[u8],
    ) -> Result<bool, Error> {
        match &mut self.server {
            Some(server) => Ok(server.answer(outbox, slot, channel)),
            None => Ok(false),
        }
    }

    pub fn from_transport(&mut self, bytes: &[u8], channel: &[u8], outbox: &mut Outbox) {
        if let Some(server) = &mut self.server {
            server.receive(bytes, outbox, channel);
        }
    }

    pub fn connection(&mut self) {
        if let Some(server) = &mut self.server {
            server.connection();
        }
    }

    pub fn take_transport(&mut self, transport: &Transport, outbox: &mut Outbox) {
        if let Some(server) = &mut self.server {
            server.take_outgoing(transport, outbox);
        }
    }
}
