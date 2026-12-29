// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;

use crate::tree::Short;

use super::unit_path::UnitPath;

pub struct LtoSettings<'a> {
    pub directory: &'a [u8],
    pub manifest: &'a [u8],
    pub primary_input: &'a [u8],
    pub libraries: &'a [UnitPath],
    pub entries: &'a [Short],
    pub compartment: Option<Short>,
    pub output: File,
    pub facts: Option<File>,
    pub unit: u64,
    pub pages: u32,
    pub bisect_limit: Option<u64>,
}
