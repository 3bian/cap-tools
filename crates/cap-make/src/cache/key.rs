// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::words::Words;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::hash::Hash;
use super::{CHUNK, SCHEME};

#[derive(Clone, Copy)]
pub struct Key {
    pub(super) a: Hash,
    pub(super) b: Hash,
}

impl Key {
    pub fn add_bytes(&mut self, tag: &[u8], bytes: &[u8]) {
        self.a.add(tag);
        self.a.add(b"=");
        self.add_u64(bytes.len() as u64);
        self.a.add(bytes);
        self.a.add(b"\0");
        self.b.add(bytes);
        self.b.add(b":");
        self.b.add(tag);
        self.b.add(b"\0");
    }

    pub fn add_file(&mut self, system: &mut System, tag: &[u8], path: &[u8]) -> bool {
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return false,
        };
        self.a.add(tag);
        self.a.add(b"@");
        self.b.add(tag);
        self.b.add(b"#");
        let mut buffer = [0u8; CHUNK];
        let mut total = 0u64;
        let mut ok = true;
        loop {
            match system.read(file, &mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    self.a.add(&buffer[..n]);
                    self.b.add(&buffer[..n]);
                    total += n as u64;
                }
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        system.close(file);
        self.add_u64(total);
        ok
    }

    pub fn add_u64(&mut self, value: u64) {
        let bytes = value.to_le_bytes();
        self.a.add(&bytes);
        let rev = [
            bytes[7], bytes[6], bytes[5], bytes[4], bytes[3], bytes[2], bytes[1], bytes[0],
        ];
        self.b.add(&rev);
    }

    pub fn add_words(&mut self, tag: &[u8], list: &Words) {
        self.add_bytes(tag, b"");
        self.add_u64(list.count() as u64);
        let mut i = 0;
        while i < list.count() {
            self.add_bytes(b"w", list.get(i));
            i += 1;
        }
    }

    pub fn hex(&self, out: &mut [u8; 32]) {
        put_hex(self.a.finish(), &mut out[..16]);
        put_hex(self.b.finish(), &mut out[16..]);
    }

    pub fn new(kind: &[u8]) -> Key {
        let mut a = Hash::new();
        let mut b = Hash::new();
        a.add(SCHEME);
        a.add(b"\0A\0");
        a.add(kind);
        a.add(b"\0");
        b.add(b"B\0");
        b.add(kind);
        b.add(b"\0");
        b.add(SCHEME);
        Key { a, b }
    }
}

fn put_hex(value: u64, out: &mut [u8]) {
    let digits = b"0123456789abcdef";
    let mut i = 0;
    while i < 16 {
        let shift = (15 - i) * 4;
        out[i] = digits[((value >> shift) & 0xf) as usize];
        i += 1;
    }
}
