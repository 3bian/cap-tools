// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;

use crate::tree::Short;

pub struct Settings<'a> {
    pub directory: &'a [u8],
    pub input: File,
    pub spill: Option<File>,
    pub output: File,
    pub facts: Option<File>,
    pub unit: u64,
    pub pages: u32,
    pub path: &'a [u8],
    pub libraries: &'a [File],
    pub bisect_limit: Option<u64>,
    pub compress: bool,
    pub compartment: Option<Short>,
}
