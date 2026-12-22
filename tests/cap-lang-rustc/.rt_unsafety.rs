// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[repr(C)]
struct Header {
    magic: u32,
    size: u16,
}

const LIMIT: usize = 8;

static TOTAL: u64 = 0;

static MAGIC: &[u8] = include_bytes!("bytes.bin");

fn size(p: *const Header) -> u16 {
    unsafe {
        (*p).size
    }
}

fn add(n: u64) -> u64 {
    unsafe {
        TOTAL = (TOTAL + n);
        TOTAL
    }
}

fn magic(i: usize) -> u8 {
    let h: Header = Header { magic: 7, size: 2 };
    let p: *const Header = ((&h) as *const Header);
    let s: u16 = unsafe {
        size(p)
    };
    (MAGIC[((i % LIMIT) % (MAGIC).len())] + (s as u8))
}
