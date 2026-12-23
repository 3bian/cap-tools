// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::buffer::Buffer;
use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::lex::token::{TEXT, Token};
use cap_common::system::system::System;
use cap_common::text::field::Field;

pub const FRAMES: usize = 384;
pub const NO_MACRO: u32 = u32::MAX;
pub const HEADER: usize = 34;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub start: u64,
    pub cursor: u64,
    pub end: u64,
    pub name: u32,
    pub barrier: bool,
    pub owned: bool,
}

pub struct Expander {
    pub frames: [Frame; FRAMES],
    pub depth: usize,
    pub tokens: Buffer,
    pub expanded: Buffer,
    pub hold: u32,
    pub invocations: u64,
}

fn kind_code(k: Kind) -> u8 {
    match k {
        Kind::Character => 0,
        Kind::End => 1,
        Kind::Identifier => 2,
        Kind::Keyword => 3,
        Kind::Line => 4,
        Kind::Number => 5,
        Kind::Other => 6,
        Kind::Placemarker => 7,
        Kind::Punctuator => 8,
        Kind::StringLiteral => 9,
        Kind::TypedefName => 10,
    }
}

fn kind_of(c: u8) -> Kind {
    match c {
        0 => Kind::Character,
        1 => Kind::End,
        2 => Kind::Identifier,
        3 => Kind::Keyword,
        4 => Kind::Line,
        5 => Kind::Number,
        6 => Kind::Other,
        7 => Kind::Placemarker,
        8 => Kind::Punctuator,
        9 => Kind::StringLiteral,
        _ => Kind::TypedefName,
    }
}

impl Expander {
    pub fn new(tokens: Buffer, expanded: Buffer) -> Expander {
        Expander {
            frames: [Frame {
                start: 0,
                cursor: 0,
                end: 0,
                name: NO_MACRO,
                barrier: false,
                owned: false,
            }; FRAMES],
            depth: 0,
            tokens,
            expanded,
            hold: 0,
            invocations: 0,
        }
    }

    pub fn write(
        system: &mut System,
        to: &mut Buffer,
        token: &Token,
        text: &[u8],
    ) -> Result<(), Error> {
        let mut h = [0u8; HEADER];
        h[0] = kind_code(token.kind);
        h[1] = (token.space as u8) | ((token.noexpand as u8) << 1) | ((token.first as u8) << 2);
        Field::put32(&mut h, 2, token.length as u32);
        Field::put32(&mut h, 6, token.file);
        Field::put32(&mut h, 10, token.line);
        Field::put32(&mut h, 14, token.column);
        Field::put32(&mut h, 18, token.expansion as u32);
        Field::put32(&mut h, 22, (token.expansion >> 32) as u32);
        Field::put32(&mut h, 26, token.offset as u32);
        Field::put32(&mut h, 30, (token.offset >> 32) as u32);
        to.add(system, &h)?;
        to.add(system, &text[..token.length])
    }

    pub fn read(
        system: &mut System,
        from: &mut Buffer,
        at: u64,
        token: &mut Token,
        text: &mut [u8; TEXT],
    ) -> Result<u64, Error> {
        let mut h = [0u8; HEADER];
        from.copy(system, at, &mut h)?;
        let mut t = Token::new(kind_of(h[0]));
        t.space = h[1] & 1 != 0;
        t.noexpand = h[1] & 2 != 0;
        t.first = h[1] & 4 != 0;
        t.length = Field::get32(&h, 2) as usize;
        t.file = Field::get32(&h, 6);
        t.line = Field::get32(&h, 10);
        t.column = Field::get32(&h, 14);
        t.expansion = Field::get32(&h, 18) as u64 | ((Field::get32(&h, 22) as u64) << 32);
        t.offset = Field::get32(&h, 26) as u64 | ((Field::get32(&h, 30) as u64) << 32);
        t.keyword = Keyword::None;
        from.copy(system, at + HEADER as u64, &mut text[..t.length])?;
        *token = t;
        Ok(at + HEADER as u64 + t.length as u64)
    }

    pub fn head(system: &mut System, from: &mut Buffer, at: u64) -> Result<Token, Error> {
        let mut h = [0u8; HEADER];
        from.copy(system, at, &mut h)?;
        let mut t = Token::new(kind_of(h[0]));
        t.space = h[1] & 1 != 0;
        t.noexpand = h[1] & 2 != 0;
        t.first = h[1] & 4 != 0;
        t.length = Field::get32(&h, 2) as usize;
        t.file = Field::get32(&h, 6);
        t.line = Field::get32(&h, 10);
        t.column = Field::get32(&h, 14);
        t.expansion = Field::get32(&h, 18) as u64 | ((Field::get32(&h, 22) as u64) << 32);
        t.offset = Field::get32(&h, 26) as u64 | ((Field::get32(&h, 30) as u64) << 32);
        Ok(t)
    }

    pub fn set_length(
        system: &mut System,
        to: &mut Buffer,
        at: u64,
        length: usize,
    ) -> Result<(), Error> {
        let mut i = 0;
        while i < 4 {
            to.set(system, at + 2 + i as u64, (length >> (8 * i)) as u8)?;
            i += 1;
        }
        Ok(())
    }

    pub fn set_space(
        system: &mut System,
        to: &mut Buffer,
        at: u64,
        space: bool,
    ) -> Result<(), Error> {
        let flags = to.get(system, at + 1)?;
        to.set(system, at + 1, (flags & !1) | space as u8)
    }

    pub fn set_leading(
        system: &mut System,
        to: &mut Buffer,
        at: u64,
        space: bool,
        first: bool,
    ) -> Result<(), Error> {
        let flags = to.get(system, at + 1)?;
        to.set(
            system,
            at + 1,
            (flags & !5) | (space as u8) | ((first as u8) << 2),
        )
    }

    pub fn push(&mut self, frame: Frame, at: &Token) -> Result<(), Error> {
        if self.depth == FRAMES {
            return Err(Error::at(
                b"R010",
                at,
                &[b"macro expansion nested too deeply"],
            ));
        }
        if self.depth == 0 {
            self.invocations += 1;
        }
        self.frames[self.depth] = frame;
        self.depth += 1;
        Ok(())
    }

    pub fn pop(&mut self) {
        if self.depth == 0 {
            return;
        }
        self.depth -= 1;
        let f = self.frames[self.depth];
        if self.hold > 0 {
            return;
        }
        if f.owned && f.end == self.tokens.length() {
            self.tokens.truncate(f.start);
        }
        if self.depth == 0 {
            self.tokens.truncate(0);
            self.expanded.truncate(0);
        }
    }

    pub fn disabled(&self, name: u32) -> bool {
        let mut i = 0;
        while i < self.depth {
            if self.frames[i].name == name {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn finish(&mut self, system: &mut System) {
        self.tokens.finish(system);
        self.expanded.finish(system);
    }
}
