// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub struct ClangTriple {
    pub default_march: &'static [u8],
    pub default_mabi: Option<&'static [u8]>,
    pub freebsd_major: u32,
}
