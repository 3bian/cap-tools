// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::store::Store;
use cap_common_elf::segment::Segment;
use cap_common_elf::strings::Strings;
use crate::linker::NONE;
use crate::relax::RECORD;
use super::SEGMENTS;

pub struct Layout {
    pub order: Store,
    pub segments: [Segment; SEGMENTS],
    pub segment_count: usize,
    pub headers: bool,
    pub tls_start: u64,
    pub tls_end: u64,
    pub entry: u64,
    pub got: u32,
    pub plt: u32,
    pub got_plt: u32,
    pub rela_dyn: u32,
    pub rela_plt: u32,
    pub dynamic: u32,
    pub dynsym: u32,
    pub dynstr: u32,
    pub hash: u32,
    pub interp: u32,
    pub eh_frame_hdr: u32,
    pub eh_frame_fdes: u32,
    pub versym: u32,
    pub verdef: u32,
    pub verneed: u32,
    pub needed: [u32; 64],
    pub needed_names: [[u8; 128]; 64],
    pub needed_lengths: [u8; 64],
    pub needed_files: [u32; 64],
    pub needed_count: usize,
    pub resolver: u32,
    pub dynsym_count: u32,
    pub buckets: u32,
    pub dynamic_entries: u32,
    pub dynstr_table: Strings,
    pub strtab: Strings,
    pub shstrtab: Strings,
    pub symtab_count: u32,
    pub symtab_locals: u32,
    pub symtab_index: u32,
    pub strtab_index: u32,
    pub shstrtab_index: u32,
    pub section_count: u32,
    pub note_taken: bool,
    pub build_id: u32,
    pub attributes_taken: bool,
    pub relaxations: Store,
    pub relaxed: Store,
}

impl Layout {
    pub fn finish(&mut self, system: &mut System) {
        self.order.finish(system);
        self.dynstr_table.finish(system);
        self.strtab.finish(system);
        self.shstrtab.finish(system);
        self.relaxations.finish(system);
        self.relaxed.finish(system);
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Option<Layout> {
        let order = match Store::new(system, directory, 4, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let dynstr_table = match Strings::new(system, directory, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let strtab = match Strings::new(system, directory, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let shstrtab = match Strings::new(system, directory, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let relaxations = match Store::new(system, directory, RECORD, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let relaxed = match Store::new(system, directory, 8, pages) {
            Ok(s) => s,
            Err(_) => return None,
        };
        Some(Layout {
            order,
            segments: [Segment::new(0, 0); SEGMENTS],
            segment_count: 0,
            headers: false,
            tls_start: 0,
            tls_end: 0,
            entry: 0,
            got: NONE,
            plt: NONE,
            got_plt: NONE,
            rela_dyn: NONE,
            rela_plt: NONE,
            dynamic: NONE,
            dynsym: NONE,
            dynstr: NONE,
            hash: NONE,
            interp: NONE,
            eh_frame_hdr: NONE,
            eh_frame_fdes: 0,
            versym: NONE,
            verdef: NONE,
            verneed: NONE,
            needed: [0; 64],
            needed_names: [[0; 128]; 64],
            needed_lengths: [0; 64],
            needed_files: [NONE; 64],
            needed_count: 0,
            resolver: NONE,
            dynsym_count: 0,
            buckets: 0,
            dynamic_entries: 0,
            dynstr_table,
            strtab,
            shstrtab,
            symtab_count: 0,
            symtab_locals: 0,
            symtab_index: 0,
            strtab_index: 0,
            shstrtab_index: 0,
            section_count: 0,
            note_taken: false,
            build_id: NONE,
            attributes_taken: false,
            relaxations,
            relaxed,
        })
    }
}
