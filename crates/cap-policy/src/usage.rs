// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::name_buf::NameBuf;

pub struct Usage {
    pub code: &'static [u8],
    detail: NameBuf,
}

impl Usage {
    pub fn new(code: &'static [u8], parts: &[&[u8]]) -> Usage {
        let mut detail = NameBuf::new();
        let mut k = 0;
        while k < parts.len() {
            let p = parts[k];
            let mut i = 0;
            while i < p.len() && detail.push(p[i]) {
                i += 1;
            }
            k += 1;
        }
        Usage { code, detail }
    }

    pub fn text(&self) -> &[u8] {
        self.detail.as_slice()
    }
}
