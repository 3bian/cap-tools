// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Command;

pub struct Entry {
    pub name: &'static [u8],
    pub command: Command,
    pub arguments: &'static [u8],
    pub help: &'static [u8],
}

impl Entry {
    pub const fn new(
        name: &'static [u8],
        command: Command,
        arguments: &'static [u8],
        help: &'static [u8],
    ) -> Entry {
        Entry {
            name,
            command,
            arguments,
            help,
        }
    }
}
