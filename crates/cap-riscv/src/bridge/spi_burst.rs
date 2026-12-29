// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;
use crate::protocol::message::Messages;
use crate::protocol::message::Value;

use super::Command;
use super::Options;
use super::SPI_BURST;
use super::SpiSettings;
use super::SpiStep;
use super::decimal_into;
use super::flag;

pub struct SpiBurst {
    pub bytes: [u8; SPI_BURST],
    pub length: usize,
    pub wanted: SpiSettings,
    pub applied: Option<SpiSettings>,
}

impl SpiBurst {
    pub fn clear(&mut self) {
        self.length = 0;
    }

    pub fn config_command(&self, options: &Options) -> Option<Command> {
        if self.applied == Some(self.wanted) {
            return None;
        }
        let mut command = Command::new(b"spi-config");
        command.push(b"-d");
        command.push(options.host.bytes());
        let mut digits = [0u8; 24];
        command.push(b"-m");
        command.push(decimal_into(self.wanted.mode, &mut digits));
        command.push(b"-l");
        command.push(if self.wanted.least_significant_first {
            b"1"
        } else {
            b"0"
        });
        if self.wanted.speed > 0 {
            command.push(b"-s");
            command.push(decimal_into(self.wanted.speed, &mut digits));
        }
        Some(command)
    }

    pub fn new() -> SpiBurst {
        SpiBurst {
            bytes: [0; SPI_BURST],
            length: 0,
            wanted: SpiSettings {
                mode: 0,
                least_significant_first: false,
                speed: 0,
            },
            applied: None,
        }
    }

    pub fn receive(&mut self, messages: &Messages, slot: u16) -> Result<SpiStep, Error> {
        let kind = messages.kind(slot);
        if kind.is(b"select") {
            let active = match flag(messages, slot, b"active") {
                Some(active) => active,
                None => return Err(Error::message(b"an SPI `select` has no `:active`")),
            };
            if active {
                if let Some(mode) = messages.integer_of(slot, b"mode") {
                    self.wanted.mode = mode & 3;
                }
                if let Some(first) = flag(messages, slot, b"least-significant-first") {
                    self.wanted.least_significant_first = first;
                }
                if let Some(speed) = messages.integer_of(slot, b"speed") {
                    self.wanted.speed = speed;
                }
                return Ok(SpiStep::Nothing);
            }
            return Ok(if self.length > 0 {
                SpiStep::Send
            } else {
                SpiStep::Nothing
            });
        }
        if !kind.is(b"data") {
            return Ok(SpiStep::Nothing);
        }
        let (start, length) = match messages.find(slot, b"bytes") {
            Some(Value::Bytes { start, length }) => (start, length as usize),
            _ => return Err(Error::message(b"an SPI `data` has no `:bytes`")),
        };
        if self.length + length > SPI_BURST {
            return Err(Error::message(b"an SPI burst over the bridge's buffer"));
        }
        let got = messages.payload(
            slot,
            start,
            length as u32,
            0,
            &mut self.bytes[self.length..],
        );
        self.length += got;
        let reply = match flag(messages, slot, b"reply") {
            Some(reply) => reply,
            None => false,
        };
        Ok(if reply {
            SpiStep::Answer { tail: got }
        } else {
            SpiStep::Nothing
        })
    }

    pub fn would_overflow(&self, more: usize) -> bool {
        self.length > 0 && self.length + more > SPI_BURST
    }
}
