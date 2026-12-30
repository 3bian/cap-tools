// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::cli::CommandLine;
use crate::cli::OptionDefinition;
use crate::devices::backends;
use crate::error::Error;
use crate::transport::TransportFormat;
use crate::transport::address::TransportAddress;

use super::Attachment;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Backend {
    Block,
    Ethernet,
    Gpio,
    I2c,
    SdCard,
    Spi,
    Uart,
    Usb,
}

impl Backend {
    pub fn about(self) -> &'static [u8] {
        match self {
            Backend::Block => backends::block::ABOUT,
            Backend::Ethernet => backends::ethernet::ABOUT,
            Backend::Gpio => backends::gpio::ABOUT,
            Backend::I2c => backends::i2c::ABOUT,
            Backend::SdCard => backends::sdcard::ABOUT,
            Backend::Spi => backends::spi::ABOUT,
            Backend::Uart => backends::uart::ABOUT,
            Backend::Usb => backends::usb::ABOUT,
        }
    }

    pub fn kind(self) -> &'static [u8] {
        match self {
            Backend::SdCard => b"spi",
            other => other.name(),
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            Backend::Block => b"block",
            Backend::Ethernet => b"ethernet",
            Backend::Gpio => b"gpio",
            Backend::I2c => b"i2c",
            Backend::SdCard => b"sdcard",
            Backend::Spi => b"spi",
            Backend::Uart => b"uart",
            Backend::Usb => b"usb",
        }
    }

    pub fn options(self) -> &'static [OptionDefinition] {
        match self {
            Backend::Block => backends::block::OPTIONS,
            Backend::Ethernet => backends::ethernet::OPTIONS,
            Backend::Gpio => backends::gpio::OPTIONS,
            Backend::I2c => backends::i2c::OPTIONS,
            Backend::SdCard => backends::sdcard::OPTIONS,
            Backend::Spi => backends::spi::OPTIONS,
            Backend::Uart => backends::uart::OPTIONS,
            Backend::Usb => backends::usb::OPTIONS,
        }
    }

    pub fn parse(kind: &[u8]) -> Option<Backend> {
        if kind == b"block" || kind == b"blk" {
            Some(Backend::Block)
        } else if kind == b"ethernet" {
            Some(Backend::Ethernet)
        } else if kind == b"gpio" {
            Some(Backend::Gpio)
        } else if kind == b"i2c" {
            Some(Backend::I2c)
        } else if kind == b"sdcard" {
            Some(Backend::SdCard)
        } else if kind == b"spi" {
            Some(Backend::Spi)
        } else if kind == b"uart" {
            Some(Backend::Uart)
        } else if kind == b"usb" {
            Some(Backend::Usb)
        } else {
            None
        }
    }

    pub fn raw(self) -> bool {
        self == Backend::Uart || self == Backend::Spi
    }

    pub(super) fn attachment(
        self,
        system: &mut System,
        command_line: &CommandLine,
    ) -> Result<Option<Attachment>, Error> {
        match self {
            Backend::Block => backends::block::attachment(system, command_line),
            Backend::Ethernet => backends::ethernet::attachment(command_line),
            Backend::Gpio => backends::gpio::attachment(command_line),
            Backend::I2c => backends::i2c::attachment(command_line),
            Backend::SdCard => backends::sdcard::attachment(system, command_line),
            Backend::Spi => backends::spi::attachment(command_line),
            Backend::Uart => backends::uart::attachment(command_line),
            Backend::Usb => backends::usb::attachment(command_line),
        }
    }

    pub(super) fn default_transport_format(self, address: &TransportAddress) -> TransportFormat {
        if self == Backend::Uart && !address.carries_messages() {
            return TransportFormat::Raw;
        }
        TransportFormat::Messages
    }
}
