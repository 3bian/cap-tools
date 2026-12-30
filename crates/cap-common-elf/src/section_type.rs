// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SectionType {
    Dynamic,
    Dynsym,
    FiniArray,
    GnuVerdef,
    GnuVerneed,
    GnuVersym,
    Group,
    Hash,
    InitArray,
    Nobits,
    Note,
    Null,
    Other(u32),
    PreinitArray,
    Progbits,
    Rel,
    Rela,
    RiscvAttributes,
    Strtab,
    Symtab,
    SymtabShndx,
}

impl SectionType {
    pub fn from_number(number: u32) -> SectionType {
        match number {
            0 => SectionType::Null,
            1 => SectionType::Progbits,
            2 => SectionType::Symtab,
            3 => SectionType::Strtab,
            4 => SectionType::Rela,
            5 => SectionType::Hash,
            6 => SectionType::Dynamic,
            7 => SectionType::Note,
            8 => SectionType::Nobits,
            9 => SectionType::Rel,
            11 => SectionType::Dynsym,
            14 => SectionType::InitArray,
            15 => SectionType::FiniArray,
            16 => SectionType::PreinitArray,
            17 => SectionType::Group,
            18 => SectionType::SymtabShndx,
            0x6fff_fffd => SectionType::GnuVerdef,
            0x6fff_fffe => SectionType::GnuVerneed,
            0x6fff_ffff => SectionType::GnuVersym,
            0x7000_0003 => SectionType::RiscvAttributes,
            n => SectionType::Other(n),
        }
    }

    pub fn number(self) -> u32 {
        match self {
            SectionType::Dynamic => 6,
            SectionType::Dynsym => 11,
            SectionType::FiniArray => 15,
            SectionType::GnuVerdef => 0x6fff_fffd,
            SectionType::GnuVerneed => 0x6fff_fffe,
            SectionType::GnuVersym => 0x6fff_ffff,
            SectionType::Group => 17,
            SectionType::Hash => 5,
            SectionType::InitArray => 14,
            SectionType::Nobits => 8,
            SectionType::Note => 7,
            SectionType::Null => 0,
            SectionType::Other(n) => n,
            SectionType::PreinitArray => 16,
            SectionType::Progbits => 1,
            SectionType::Rel => 9,
            SectionType::Rela => 4,
            SectionType::RiscvAttributes => 0x7000_0003,
            SectionType::Strtab => 3,
            SectionType::Symtab => 2,
            SectionType::SymtabShndx => 18,
        }
    }
}
