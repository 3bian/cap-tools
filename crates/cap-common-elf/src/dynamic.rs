// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub struct Dynamic {}

impl Dynamic {
    pub const NULL: u64 = 0;
    pub const NEEDED: u64 = 1;
    pub const PLTRELSZ: u64 = 2;
    pub const PLTGOT: u64 = 3;
    pub const HASH: u64 = 4;
    pub const STRTAB: u64 = 5;
    pub const SYMTAB: u64 = 6;
    pub const RELA: u64 = 7;
    pub const RELASZ: u64 = 8;
    pub const RELAENT: u64 = 9;
    pub const STRSZ: u64 = 10;
    pub const SYMENT: u64 = 11;
    pub const SONAME: u64 = 14;
    pub const SYMBOLIC: u64 = 16;
    pub const PLTREL: u64 = 20;
    pub const JMPREL: u64 = 23;
    pub const FLAGS: u64 = 30;
    pub const FLAGS_1: u64 = 0x6fff_fffb;

    pub const DF_SYMBOLIC: u64 = 0x2;
    pub const DF_BIND_NOW: u64 = 0x8;
    pub const DF_1_NOW: u64 = 0x1;
    pub const DF_1_PIE: u64 = 0x0800_0000;
}
