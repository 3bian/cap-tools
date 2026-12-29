// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::window::output::Output;
use cap_common_elf::writer::Writer;

pub struct Sink {
    pub writer: Option<Writer>,
    pub output: Output,
    pub written: u64,
}
