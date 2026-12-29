// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub struct Usage {
    pub code: &'static [u8],
    pub detail: [u8; 256],
    pub length: usize,
}

impl Usage {
    pub fn new(code: &'static [u8], parts: &[&[u8]]) -> Usage {
        let mut detail = [0u8; 256];
        let mut n = 0;
        let mut k = 0;
        while k < parts.len() {
            let p = parts[k];
            let mut i = 0;
            while i < p.len() && n < detail.len() {
                detail[n] = p[i];
                n += 1;
                i += 1;
            }
            k += 1;
        }
        Usage {
            code,
            detail,
            length: n,
        }
    }

    pub fn text(&self) -> &[u8] {
        &self.detail[..self.length]
    }
}
