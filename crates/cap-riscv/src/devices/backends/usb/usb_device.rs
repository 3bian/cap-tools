// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::CommandLine;
use crate::error::Error;
use crate::transport::Outbox;
use crate::transport::Transport;
use crate::transport::usbip::UsbipServer;

use super::is_usbip;
use super::role;

pub struct UsbDevice {
    pub(super) server: Option<UsbipServer>,
}

impl UsbDevice {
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

    pub fn connection(&mut self) {
        if let Some(server) = &mut self.server {
            server.connection();
        }
    }

    pub fn from_transport(&mut self, bytes: &[u8], channel: &[u8], outbox: &mut Outbox) {
        if let Some(server) = &mut self.server {
            server.receive(bytes, outbox, channel);
        }
    }

    pub fn release(&mut self) {
        if let Some(server) = &mut self.server {
            server.release();
        }
        self.server = None;
    }

    pub fn take_transport(&mut self, transport: &Transport, outbox: &mut Outbox) {
        if let Some(server) = &mut self.server {
            server.take_outgoing(transport, outbox);
        }
    }
}
