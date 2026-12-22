// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::flags::Flags;
use crate::section_type::SectionType;

pub const GROUPED: [&[u8]; 13] = [
    b".text",
    b".rodata",
    b".data",
    b".bss",
    b".tdata",
    b".tbss",
    b".sdata",
    b".sbss",
    b".srodata",
    b".init_array",
    b".fini_array",
    b".preinit_array",
    b".gcc_except_table",
];

pub fn family(name: &[u8], prefix: &[u8]) -> bool {
    name == prefix
        || (name.len() > prefix.len() && name.starts_with(prefix) && name[prefix.len()] == b'.')
}

pub fn grouped(name: &[u8]) -> Option<&'static [u8]> {
    let mut i = 0;
    while i < GROUPED.len() {
        if family(name, GROUPED[i]) {
            return Some(GROUPED[i]);
        }
        i += 1;
    }
    None
}

pub fn defaults(name: &[u8]) -> (Flags, SectionType) {
    if family(name, b".text") {
        return (
            Flags::new(Flags::ALLOC | Flags::EXECUTE),
            SectionType::Progbits,
        );
    }
    if family(name, b".data") || family(name, b".sdata") {
        return (
            Flags::new(Flags::ALLOC | Flags::WRITE),
            SectionType::Progbits,
        );
    }
    if family(name, b".bss") || family(name, b".sbss") {
        return (Flags::new(Flags::ALLOC | Flags::WRITE), SectionType::Nobits);
    }
    if family(name, b".tbss") {
        return (
            Flags::new(Flags::ALLOC | Flags::WRITE | Flags::TLS),
            SectionType::Nobits,
        );
    }
    if family(name, b".tdata") {
        return (
            Flags::new(Flags::ALLOC | Flags::WRITE | Flags::TLS),
            SectionType::Progbits,
        );
    }
    if family(name, b".rodata")
        || family(name, b".srodata")
        || family(name, b".eh_frame")
        || name == b".eh_frame_hdr"
        || family(name, b".gcc_except_table")
    {
        return (Flags::new(Flags::ALLOC), SectionType::Progbits);
    }
    if family(name, b".init_array") {
        return (
            Flags::new(Flags::ALLOC | Flags::WRITE),
            SectionType::InitArray,
        );
    }
    if family(name, b".fini_array") {
        return (
            Flags::new(Flags::ALLOC | Flags::WRITE),
            SectionType::FiniArray,
        );
    }
    if family(name, b".preinit_array") {
        return (
            Flags::new(Flags::ALLOC | Flags::WRITE),
            SectionType::PreinitArray,
        );
    }
    if family(name, b".note") {
        return (Flags::new(0), SectionType::Note);
    }
    (Flags::new(0), SectionType::Progbits)
}
