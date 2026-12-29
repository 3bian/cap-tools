// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Isa;

#[derive(Clone, Copy)]
pub struct FdtConfig<'a> {
    pub isa: Isa,
    pub harts: usize,
    pub memory_base: u64,
    pub memory_size: u64,
    pub timebase: u64,
    pub uart_register_spacing: u64,
    pub cmdline: &'a [u8],
    pub initrd: Option<(u64, u64)>,
}
