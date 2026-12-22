// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::access::Access;
use crate::system::system::System;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Hash {
    state: u64,
}

impl Hash {
    pub fn new() -> Hash {
        Hash {
            state: 0xcbf2_9ce4_8422_2325,
        }
    }

    pub fn add(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() {
            self.state ^= bytes[i] as u64;
            self.state = self.state.wrapping_mul(0x0000_0100_0000_01b3);
            i += 1;
        }
    }

    pub fn finish(self) -> u64 {
        self.state
    }
}

pub fn of_file(system: &mut System, path: &[u8]) -> Option<(u64, u64)> {
    let file = system.open(path, Access::Read).ok()?;
    let mut h = Hash::new();
    let mut length = 0u64;
    let mut buffer = [0u8; 65536];
    loop {
        match system.read(file, &mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                h.add(&buffer[..n]);
                length += n as u64;
            }
            Err(_) => {
                system.close(file);
                return None;
            }
        }
    }
    system.close(file);
    Some((length, h.finish()))
}
