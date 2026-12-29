// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::filter::Filter;
use cap_common::system::file::File;

pub struct Opened {
    pub filter: Filter,
    pub(super) file: File,
    pub(super) sink: File,
    pub(super) parked: bool,
    pub(super) saved: [u8; crate::report::FILE],
    pub(super) saved_length: usize,
    pub(super) outer: u32,
    pub scope: u32,
}
