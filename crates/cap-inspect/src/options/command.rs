// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Explain,
    Inspect,
    Targets,
}

impl Command {
    pub fn parse(name: &[u8]) -> Option<Command> {
        if name == b"explain" {
            Some(Command::Explain)
        } else if name == b"targets" {
            Some(Command::Targets)
        } else if name == b"inspect" {
            Some(Command::Inspect)
        } else {
            None
        }
    }
}
