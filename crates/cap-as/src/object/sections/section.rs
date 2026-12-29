// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::flags::Flags;
use cap_common_elf::section_type::SectionType;

#[derive(Clone, Copy)]
pub struct Section {
    pub name_off: u64,
    pub name_length: usize,
    pub flags: Flags,
    pub kind: SectionType,
    pub align: u64,
    pub offset: u64,
    pub size: u64,
    pub index: u32,
    pub rela: u32,
    pub symbol: u32,
    pub parent: usize,
    pub sub: i64,
    pub base: u64,
    pub total: u64,
    pub group: u32,
    pub comdat: bool,
    pub group_index: u32,
    pub name_str: u32,
    pub rela_name_str: u32,
    pub next_bucket: u32,
    pub next_child: u32,
    pub chunk_head: u32,
    pub chunk_tail: u32,
    pub reloc_head: u32,
    pub reloc_tail: u32,
    pub reloc_count: u64,
}

impl Section {
    pub fn relocation_count(&self) -> u64 {
        self.reloc_count
    }
}
