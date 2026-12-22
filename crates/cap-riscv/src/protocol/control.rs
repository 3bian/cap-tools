// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::ExitStatus;
use crate::error::Error;
use crate::error::Number;
use crate::protocol::message::Messages;
use crate::protocol::message::Name;
use crate::protocol::message::Stamp;
use crate::transport::Outbox;

pub const MAXIMUM_MEMORY_LENGTH: u64 = 48 * 1024;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum ControlRequest {
    AddBreakpoint { address: u64 },
    Halt,
    ReadCsr { number: u64 },
    ReadMemory { address: u64, length: u64 },
    ReadRegisters,
    RemoveBreakpoint { address: u64 },
    Resume,
    Step { count: u64 },
    WriteCsr { number: u64, value: u64 },
    WriteMemory { address: u64 },
    WriteRegister { name: Name, value: u64 },
}

impl ControlRequest {
    pub fn from_message(messages: &Messages, slot: u16) -> Result<(u64, ControlRequest), Error> {
        let request = messages.required_integer(slot, b"request")?;
        let kind = messages.kind(slot);
        let kind = kind.as_bytes();
        let parsed = if kind == b"add-breakpoint" {
            ControlRequest::AddBreakpoint {
                address: messages.required_integer(slot, b"address")?,
            }
        } else if kind == b"halt" {
            ControlRequest::Halt
        } else if kind == b"read-csr" {
            ControlRequest::ReadCsr {
                number: messages.required_integer(slot, b"number")?,
            }
        } else if kind == b"read-memory" {
            let length = messages.required_integer(slot, b"length")?;
            if length > MAXIMUM_MEMORY_LENGTH {
                return Err(Error::of(
                    ExitStatus::InputOutputFailed,
                    &[
                        b"`read-memory` asks for ",
                        Number::of(length).bytes(),
                        b" bytes, and at most ",
                        Number::of(MAXIMUM_MEMORY_LENGTH).bytes(),
                        b" can be read at once",
                    ],
                )
                .with_code(crate::error::codes::MESSAGE));
            }
            ControlRequest::ReadMemory {
                address: messages.required_integer(slot, b"address")?,
                length,
            }
        } else if kind == b"read-registers" {
            ControlRequest::ReadRegisters
        } else if kind == b"remove-breakpoint" {
            ControlRequest::RemoveBreakpoint {
                address: messages.required_integer(slot, b"address")?,
            }
        } else if kind == b"resume" {
            ControlRequest::Resume
        } else if kind == b"step" {
            ControlRequest::Step {
                count: match messages.integer_of(slot, b"count") {
                    Some(count) => count,
                    None => 1,
                },
            }
        } else if kind == b"write-csr" {
            ControlRequest::WriteCsr {
                number: messages.required_integer(slot, b"number")?,
                value: messages.required_integer(slot, b"value")?,
            }
        } else if kind == b"write-memory" {
            if messages.length_of(slot, b"bytes").is_none() {
                let mut nothing = [0u8; 0];
                messages.required_bytes(slot, b"bytes", &mut nothing)?;
            }
            ControlRequest::WriteMemory {
                address: messages.required_integer(slot, b"address")?,
            }
        } else if kind == b"write-register" {
            let mut name = [0u8; 32];
            let length = messages.required_text(slot, b"name", &mut name)?;
            ControlRequest::WriteRegister {
                name: Name::new(&name[..length]),
                value: messages.required_integer(slot, b"value")?,
            }
        } else {
            return Err(Error::of(
                ExitStatus::InputOutputFailed,
                &[b"`", kind, b"` is not a control request"],
            )
            .with_code(crate::error::codes::MESSAGE));
        };
        Ok((request, parsed))
    }

    pub fn kind(&self) -> &'static [u8] {
        match self {
            ControlRequest::AddBreakpoint { .. } => b"add-breakpoint",
            ControlRequest::Halt => b"halt",
            ControlRequest::ReadCsr { .. } => b"read-csr",
            ControlRequest::ReadMemory { .. } => b"read-memory",
            ControlRequest::ReadRegisters => b"read-registers",
            ControlRequest::RemoveBreakpoint { .. } => b"remove-breakpoint",
            ControlRequest::Resume => b"resume",
            ControlRequest::Step { .. } => b"step",
            ControlRequest::WriteCsr { .. } => b"write-csr",
            ControlRequest::WriteMemory { .. } => b"write-memory",
            ControlRequest::WriteRegister { .. } => b"write-register",
        }
    }

    pub fn to_message(self, outbox: &mut Outbox, channel: &[u8], request: u64) -> u16 {
        let slot = outbox.send(Stamp::Next, channel, self.kind());
        outbox.integer(slot, b"request", request);
        match self {
            ControlRequest::AddBreakpoint { address } => outbox.integer(slot, b"address", address),
            ControlRequest::RemoveBreakpoint { address } => {
                outbox.integer(slot, b"address", address)
            }
            ControlRequest::Halt => {}
            ControlRequest::ReadRegisters => {}
            ControlRequest::Resume => {}
            ControlRequest::ReadCsr { number } => outbox.integer(slot, b"number", number),
            ControlRequest::ReadMemory { address, length } => {
                outbox.integer(slot, b"address", address);
                outbox.integer(slot, b"length", length);
            }
            ControlRequest::Step { count } => outbox.integer(slot, b"count", count),
            ControlRequest::WriteCsr { number, value } => {
                outbox.integer(slot, b"number", number);
                outbox.integer(slot, b"value", value);
            }
            ControlRequest::WriteMemory { address } => outbox.integer(slot, b"address", address),
            ControlRequest::WriteRegister { name, value } => {
                outbox.text(slot, b"name", name.as_bytes());
                outbox.integer(slot, b"value", value);
            }
        }
        slot
    }
}
