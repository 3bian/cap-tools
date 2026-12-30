// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub struct Dynamic {}

impl Dynamic {
    pub const DF_1_NOW: u64 = 0x1;
    pub const DF_1_PIE: u64 = 0x0800_0000;
    pub const DF_BIND_NOW: u64 = 0x8;
    pub const DF_SYMBOLIC: u64 = 0x2;
    pub const FINI_ARRAY: u64 = 26;
    pub const FINI_ARRAYSZ: u64 = 28;
    pub const FLAGS: u64 = 30;
    pub const FLAGS_1: u64 = 0x6fff_fffb;
    pub const HASH: u64 = 4;
    pub const INIT_ARRAY: u64 = 25;
    pub const INIT_ARRAYSZ: u64 = 27;
    pub const JMPREL: u64 = 23;
    pub const NEEDED: u64 = 1;
    pub const NULL: u64 = 0;
    pub const PLTGOT: u64 = 3;
    pub const PLTREL: u64 = 20;
    pub const PLTRELSZ: u64 = 2;
    pub const RELA: u64 = 7;
    pub const RELAENT: u64 = 9;
    pub const RELASZ: u64 = 8;
    pub const SONAME: u64 = 14;
    pub const STRSZ: u64 = 10;
    pub const STRTAB: u64 = 5;
    pub const SYMBOLIC: u64 = 16;
    pub const SYMENT: u64 = 11;
    pub const SYMTAB: u64 = 6;
    pub const VERDEF: u64 = 0x6fff_fffc;
    pub const VERDEFNUM: u64 = 0x6fff_fffd;
    pub const VERNEED: u64 = 0x6fff_fffe;
    pub const VERNEEDNUM: u64 = 0x6fff_ffff;
    pub const VERSYM: u64 = 0x6fff_fff0;
}
