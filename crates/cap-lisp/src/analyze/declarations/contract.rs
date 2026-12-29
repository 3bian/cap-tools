// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::CONTRACT_BYTES;
use super::EFFECT_SLOTS;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Contract {
    pub flags: u8,
    pub needs_count: u8,
    pub fails_count: u8,
    pub needs: [u32; EFFECT_SLOTS],
    pub fails: [u32; EFFECT_SLOTS],
}

impl Contract {
    pub fn add_fail(&mut self, word: u32) {
        if !self.has_fail(word) && (self.fails_count as usize) < EFFECT_SLOTS {
            self.fails[self.fails_count as usize] = word;
            self.fails_count += 1;
        }
    }

    pub fn add_need(&mut self, word: u32) {
        if !self.has_need(word) && (self.needs_count as usize) < EFFECT_SLOTS {
            self.needs[self.needs_count as usize] = word;
            self.needs_count += 1;
        }
    }

    pub fn empty() -> Contract {
        Contract {
            flags: 0,
            needs_count: 0,
            fails_count: 0,
            needs: [0; EFFECT_SLOTS],
            fails: [0; EFFECT_SLOTS],
        }
    }

    pub fn has_fail(&self, word: u32) -> bool {
        let mut i = 0;
        while i < self.fails_count as usize {
            if self.fails[i] == word {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn has_need(&self, word: u32) -> bool {
        let mut i = 0;
        while i < self.needs_count as usize {
            if self.needs[i] == word {
                return true;
            }
            i += 1;
        }
        false
    }

    pub(super) fn read(b: &[u8; CONTRACT_BYTES]) -> Contract {
        let mut c = Contract::empty();
        c.flags = b[0];
        c.needs_count = if b[1] as usize > EFFECT_SLOTS {
            EFFECT_SLOTS as u8
        } else {
            b[1]
        };
        c.fails_count = if b[2] as usize > EFFECT_SLOTS {
            EFFECT_SLOTS as u8
        } else {
            b[2]
        };
        let mut i = 0;
        while i < EFFECT_SLOTS {
            let off = 4 + i * 4;
            let mut w = [0u8; 4];
            w.copy_from_slice(&b[off..off + 4]);
            c.needs[i] = u32::from_le_bytes(w);
            let foff = 36 + i * 4;
            w.copy_from_slice(&b[foff..foff + 4]);
            c.fails[i] = u32::from_le_bytes(w);
            i += 1;
        }
        c
    }

    pub(super) fn write(&self, b: &mut [u8; CONTRACT_BYTES]) {
        b[0] = self.flags;
        b[1] = self.needs_count;
        b[2] = self.fails_count;
        b[3] = 0;
        let mut i = 0;
        while i < EFFECT_SLOTS {
            let off = 4 + i * 4;
            b[off..off + 4].copy_from_slice(&self.needs[i].to_le_bytes());
            let foff = 36 + i * 4;
            b[foff..foff + 4].copy_from_slice(&self.fails[i].to_le_bytes());
            i += 1;
        }
    }
}
