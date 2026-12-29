// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::text_buf::TextBuf;

use crate::tys::{Ty, put};

pub const PLACE: usize = 1024;

#[derive(Clone, Copy)]
pub struct Place {
    pub bytes: [u8; PLACE],
    pub length: usize,
    pub ty: Ty,
    pub mode: &'static [u8],
}

impl Place {
    pub fn around(&self, word: &[u8], rest: &[u8], ty: Ty) -> Place {
        let mut out = [0u8; PLACE];
        let mut w = TextBuf::new(&mut out);
        put(&mut w, b"(");
        put(&mut w, word);
        put(&mut w, b" ");
        put(&mut w, self.get());
        if !rest.is_empty() {
            put(&mut w, b" ");
            put(&mut w, rest);
        }
        put(&mut w, b")");
        let l = w.len();
        let mut p = Place::new(&out[..l], ty);
        p.mode = self.mode;
        p
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn new(text: &[u8], ty: Ty) -> Place {
        let mut p = Place {
            bytes: [0; PLACE],
            length: 0,
            ty,
            mode: b"",
        };
        let n = if text.len() > PLACE {
            PLACE
        } else {
            text.len()
        };
        p.bytes[..n].copy_from_slice(&text[..n]);
        p.length = n;
        p
    }
}
