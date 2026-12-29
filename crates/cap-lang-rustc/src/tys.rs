// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
pub use cap_common::text::datum::{closer, count, datum_end, element, head, opener, space};
use cap_common::text::name::Name;
use cap_common::text::names::Names;
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;

pub const TYPE: usize = 1024;
pub type Ty = u32;
pub const UNKNOWN: Ty = u32::MAX;

pub struct Tys {
    names: Names,
    directory: [u8; 1024],
    directory_length: usize,
    pub unit: Ty,
    pub bool_: Ty,
    pub never: Ty,
    pub usize_: Ty,
    pub i32_: Ty,
    pub u8_: Ty,
}

impl Tys {
    pub fn element(&mut self, system: &mut System, t: Ty, i: usize) -> Result<Ty, Problem> {
        let mut text = [0u8; TYPE];
        let n = self.text(system, t, &mut text);
        match element(&text[..n], i) {
            Some((a, b)) => {
                let mut part = [0u8; TYPE];
                part[..b - a].copy_from_slice(&text[a..b]);
                self.intern(system, &part[..b - a])
            }
            None => Ok(UNKNOWN),
        }
    }

    pub fn finish(&mut self, system: &mut System) {
        self.names.finish(system);
    }

    pub fn head(&mut self, system: &mut System, t: Ty, out: &mut [u8; 64]) -> usize {
        let mut text = [0u8; TYPE];
        let n = self.text(system, t, &mut text);
        let (a, b) = head(&text[..n]);
        let m = if b - a > 64 { 64 } else { b - a };
        out[..m].copy_from_slice(&text[a..a + m]);
        m
    }

    pub fn integer(&mut self, system: &mut System, t: Ty) -> (bool, bool) {
        let mut h = [0u8; 64];
        let n = self.head(system, t, &mut h);
        let word = &h[..n];
        let signed = word == b"i8"
            || word == b"i16"
            || word == b"i32"
            || word == b"i64"
            || word == b"i128"
            || word == b"isize";
        let unsigned = word == b"u8"
            || word == b"u16"
            || word == b"u32"
            || word == b"u64"
            || word == b"u128"
            || word == b"usize";
        (signed || unsigned, signed)
    }

    pub fn intern(&mut self, system: &mut System, text: &[u8]) -> Result<Ty, Problem> {
        if text.is_empty() || text == b"_" {
            return Ok(UNKNOWN);
        }
        match self
            .names
            .add(system, &self.directory[..self.directory_length], text)
        {
            Ok(n) => Ok(n.index()),
            Err(e) => Err(window(e)),
        }
    }

    pub fn is(&mut self, system: &mut System, t: Ty, word: &[u8]) -> bool {
        let mut h = [0u8; 64];
        let n = self.head(system, t, &mut h);
        &h[..n] == word || (word == b"slice" && &h[..n] == b"slice-mut")
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Tys, Problem> {
        let names = match Names::new(system, directory, pages) {
            Ok(n) => n,
            Err(e) => return Err(window(e)),
        };
        let mut t = Tys {
            names,
            directory: [0; 1024],
            directory_length: 0,
            unit: 0,
            bool_: 0,
            never: 0,
            usize_: 0,
            i32_: 0,
            u8_: 0,
        };
        let n = if directory.len() > 1024 {
            1024
        } else {
            directory.len()
        };
        t.directory[..n].copy_from_slice(&directory[..n]);
        t.directory_length = n;
        t.unit = t.intern(system, b"unit")?;
        t.bool_ = t.intern(system, b"bool")?;
        t.never = t.intern(system, b"never")?;
        t.usize_ = t.intern(system, b"usize")?;
        t.i32_ = t.intern(system, b"i32")?;
        t.u8_ = t.intern(system, b"u8")?;
        Ok(t)
    }

    pub fn text(&mut self, system: &mut System, t: Ty, out: &mut [u8; TYPE]) -> usize {
        if t == UNKNOWN {
            return 0;
        }
        match self.names.get(system, Name { index: t }, out) {
            Ok(n) => n,
            Err(_) => 0,
        }
    }

    pub fn through(&mut self, system: &mut System, mut t: Ty) -> Result<Ty, Problem> {
        let mut depth = 0;
        while depth < 16 && self.is(system, t, b"lease") {
            t = self.element(system, t, 2)?;
            depth += 1;
        }
        Ok(t)
    }

    pub fn wrap(
        &mut self,
        system: &mut System,
        word: &[u8],
        t: Ty,
        rest: &[u8],
    ) -> Result<Ty, Problem> {
        if t == UNKNOWN {
            return Ok(UNKNOWN);
        }
        let mut inner = [0u8; TYPE];
        let n = self.text(system, t, &mut inner);
        let mut out = [0u8; TYPE];
        let mut w = TextBuf::new(&mut out);
        put(&mut w, b"(");
        put(&mut w, word);
        put(&mut w, b" ");
        put(&mut w, &inner[..n]);
        if !rest.is_empty() {
            put(&mut w, b" ");
            put(&mut w, rest);
        }
        put(&mut w, b")");
        let length = w.len();
        self.intern(system, &out[..length])
    }
}

pub fn put(buf: &mut TextBuf, text: &[u8]) {
    let take = if text.len() < buf.remaining() {
        text.len()
    } else {
        buf.remaining()
    };
    let _ = buf.append(&text[..take]);
}

pub fn put_decimal(buf: &mut TextBuf, value: u64) {
    let mut digits = [0u8; 20];
    let n = cap_common::text::number::decimal(value, &mut digits);
    put(buf, &digits[..n]);
}

pub fn window(e: cap_common::window::error::Error) -> Problem {
    use cap_common::window::error::Error;
    match e {
        Error::Beyond => Problem::Beyond,
        Error::Evicted => Problem::Evicted,
        Error::Pool | Error::Ring => Problem::Pages,
        Error::System(_) => Problem::Unread,
    }
}
