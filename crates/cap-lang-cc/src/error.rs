// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::text_buf::TextBuf;

use crate::lex::token::Token;

pub const DETAIL: usize = 240;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Error {
    pub code: &'static [u8],
    pub detail: [u8; DETAIL],
    pub detail_length: usize,
    pub file: u32,
    pub line: u32,
    pub column: u32,
    pub length: u64,
    pub expansion: u64,
}

impl Error {
    pub fn add(&mut self, parts: &[&[u8]]) {
        let mut buf = TextBuf::from_parts(&mut self.detail, self.detail_length);
        let mut i = 0;
        while i < parts.len() {
            let rem = buf.remaining();
            let part = parts[i];
            let take = if part.len() < rem { part.len() } else { rem };
            let _ = buf.append(&part[..take]);
            i += 1;
        }
        self.detail_length = buf.len();
    }

    pub fn at(code: &'static [u8], token: &Token, parts: &[&[u8]]) -> Error {
        let mut e = Error::new(code, parts);
        e.file = token.file;
        e.line = token.line;
        e.column = token.column;
        e.length = token.length as u64;
        e.expansion = token.expansion;
        e
    }

    pub fn code(&self) -> &'static [u8] {
        self.code
    }

    pub fn facts(f: cap_common::facts::error::Error) -> Error {
        let code: &'static [u8] = f.code().as_bytes();
        Error::new(code, &[b"cannot write the facts"])
    }

    pub fn new(code: &'static [u8], parts: &[&[u8]]) -> Error {
        let mut e = Error {
            code,
            detail: [0; DETAIL],
            detail_length: 0,
            file: 0,
            line: 0,
            column: 0,
            length: 0,
            expansion: 0,
        };
        e.add(parts);
        e
    }

    pub fn text(&self) -> &[u8] {
        &self.detail[..self.detail_length]
    }

    pub fn window(w: cap_common::window::error::Error) -> Error {
        Error::new(w.code().as_bytes(), &[b"cannot read or write a window"])
    }
}
