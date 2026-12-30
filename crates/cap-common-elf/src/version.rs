// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::field::Field;

pub struct Version {}

impl Version {
    pub const DEF_CURRENT: u16 = 1;
    pub const FLG_BASE: u16 = 1;
    pub const FLG_WEAK: u16 = 2;
    pub const NDX_GLOBAL: u16 = 1;
    pub const NDX_HIDDEN: u16 = 0x8000;
    pub const NDX_LOCAL: u16 = 0;
    pub const NEED_CURRENT: u16 = 1;
    pub const VERDAUX_SIZE: usize = 8;
    pub const VERDEF_SIZE: usize = 20;
    pub const VERNAUX_SIZE: usize = 16;
    pub const VERNEED_SIZE: usize = 16;
    pub const VERSYM_SIZE: usize = 2;

    pub fn hash(name: &[u8]) -> u32 {
        let mut h: u32 = 0;
        let mut i = 0;
        while i < name.len() {
            h = (h << 4).wrapping_add(name[i] as u32);
            let g = h & 0xf000_0000;
            if g != 0 {
                h ^= g >> 24;
            }
            h &= !g;
            i += 1;
        }
        h
    }

    pub fn read_verdaux(bytes: &[u8]) -> (u32, u32) {
        (Field::get32(bytes, 0), Field::get32(bytes, 4))
    }

    pub fn read_verdef(bytes: &[u8]) -> (u16, u16, u16, u16, u32, u32, u32) {
        (
            Field::get(bytes, 0, 2) as u16,
            Field::get(bytes, 2, 2) as u16,
            Field::get(bytes, 4, 2) as u16,
            Field::get(bytes, 6, 2) as u16,
            Field::get32(bytes, 8),
            Field::get32(bytes, 12),
            Field::get32(bytes, 16),
        )
    }

    pub fn read_vernaux(bytes: &[u8]) -> (u32, u16, u16, u32, u32) {
        (
            Field::get32(bytes, 0),
            Field::get(bytes, 4, 2) as u16,
            Field::get(bytes, 6, 2) as u16,
            Field::get32(bytes, 8),
            Field::get32(bytes, 12),
        )
    }

    pub fn read_verneed(bytes: &[u8]) -> (u16, u16, u32, u32, u32) {
        (
            Field::get(bytes, 0, 2) as u16,
            Field::get(bytes, 2, 2) as u16,
            Field::get32(bytes, 4),
            Field::get32(bytes, 8),
            Field::get32(bytes, 12),
        )
    }

    pub fn read_versym(bytes: &[u8]) -> u16 {
        Field::get(bytes, 0, 2) as u16
    }

    pub fn write_verdaux(name: u32, next: u32, out: &mut [u8]) -> usize {
        if out.len() < Version::VERDAUX_SIZE {
            return 0;
        }
        Field::put32(out, 0, name);
        Field::put32(out, 4, next);
        Version::VERDAUX_SIZE
    }

    pub fn write_verdef(
        flags: u16,
        ndx: u16,
        cnt: u16,
        hash: u32,
        aux: u32,
        next: u32,
        out: &mut [u8],
    ) -> usize {
        if out.len() < Version::VERDEF_SIZE {
            return 0;
        }
        Field::set(out, 0, 2, Version::DEF_CURRENT as u64);
        Field::set(out, 2, 2, flags as u64);
        Field::set(out, 4, 2, ndx as u64);
        Field::set(out, 6, 2, cnt as u64);
        Field::put32(out, 8, hash);
        Field::put32(out, 12, aux);
        Field::put32(out, 16, next);
        Version::VERDEF_SIZE
    }

    pub fn write_vernaux(
        hash: u32,
        flags: u16,
        other: u16,
        name: u32,
        next: u32,
        out: &mut [u8],
    ) -> usize {
        if out.len() < Version::VERNAUX_SIZE {
            return 0;
        }
        Field::put32(out, 0, hash);
        Field::set(out, 4, 2, flags as u64);
        Field::set(out, 6, 2, other as u64);
        Field::put32(out, 8, name);
        Field::put32(out, 12, next);
        Version::VERNAUX_SIZE
    }

    pub fn write_verneed(cnt: u16, file: u32, aux: u32, next: u32, out: &mut [u8]) -> usize {
        if out.len() < Version::VERNEED_SIZE {
            return 0;
        }
        Field::set(out, 0, 2, Version::NEED_CURRENT as u64);
        Field::set(out, 2, 2, cnt as u64);
        Field::put32(out, 4, file);
        Field::put32(out, 8, aux);
        Field::put32(out, 12, next);
        Version::VERNEED_SIZE
    }

    pub fn write_versym(ndx: u16, out: &mut [u8]) -> usize {
        if out.len() < Version::VERSYM_SIZE {
            return 0;
        }
        Field::set(out, 0, 2, ndx as u64);
        Version::VERSYM_SIZE
    }
}
