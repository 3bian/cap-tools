// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::kind::Kind;
use super::position::Position;
use super::quote::Quote;

pub const NO_NODE: u32 = u32::MAX;
pub const WIDTH: usize = 96;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Bracket {
    Round,
    Square,
    Curly,
}

impl Bracket {
    pub fn number(self) -> u8 {
        match self {
            Bracket::Round => 0,
            Bracket::Square => 1,
            Bracket::Curly => 2,
        }
    }

    pub fn from_number(n: u8) -> Bracket {
        match n {
            1 => Bracket::Square,
            2 => Bracket::Curly,
            _ => Bracket::Round,
        }
    }

    pub fn open(self) -> u8 {
        match self {
            Bracket::Round => b'(',
            Bracket::Square => b'[',
            Bracket::Curly => b'{',
        }
    }

    pub fn close(self) -> u8 {
        match self {
            Bracket::Round => b')',
            Bracket::Square => b']',
            Bracket::Curly => b'}',
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Node {
    pub kind: Kind,
    pub quote: Quote,
    pub bracket: Bracket,
    pub negative: bool,
    pub synthetic: bool,
    pub parent: u32,
    pub first: u32,
    pub last: u32,
    pub next: u32,
    pub children: u32,
    pub id: u64,
    pub start: Position,
    pub length: u64,
    pub text: u64,
    pub text_length: u64,
    pub value: u128,
}

fn put(b: &mut [u8], at: usize, width: usize, v: u128) {
    let mut i = 0;
    while i < width {
        b[at + i] = (v >> (8 * i)) as u8;
        i += 1;
    }
}

fn take(b: &[u8], at: usize, width: usize) -> u128 {
    let mut v: u128 = 0;
    let mut i = 0;
    while i < width {
        v |= (b[at + i] as u128) << (8 * i);
        i += 1;
    }
    v
}

impl Node {
    pub fn new(kind: Kind, parent: u32, id: u64, start: Position) -> Node {
        Node {
            kind,
            quote: Quote::None,
            bracket: Bracket::Round,
            negative: false,
            synthetic: false,
            parent,
            first: NO_NODE,
            last: NO_NODE,
            next: NO_NODE,
            children: 0,
            id,
            start,
            length: 0,
            text: 0,
            text_length: 0,
            value: 0,
        }
    }

    pub fn write(&self, b: &mut [u8; WIDTH]) {
        b[0] = self.kind.number();
        b[1] = self.quote.number();
        b[2] = (self.negative as u8) | ((self.synthetic as u8) << 1);
        b[3] = self.bracket.number();
        put(b, 4, 4, self.parent as u128);
        put(b, 8, 4, self.first as u128);
        put(b, 12, 4, self.last as u128);
        put(b, 16, 4, self.next as u128);
        put(b, 20, 4, self.children as u128);
        put(b, 24, 4, self.start.line as u128);
        put(b, 28, 4, self.start.column as u128);
        put(b, 32, 8, self.id as u128);
        put(b, 40, 8, self.start.offset as u128);
        put(b, 48, 8, self.length as u128);
        put(b, 56, 8, self.text as u128);
        put(b, 64, 8, self.text_length as u128);
        put(b, 72, 16, self.value);
        put(b, 88, 8, 0);
    }

    pub fn read(b: &[u8; WIDTH]) -> Node {
        Node {
            kind: Kind::from_number(b[0]),
            quote: Quote::from_number(b[1]),
            bracket: Bracket::from_number(b[3]),
            negative: b[2] & 1 != 0,
            synthetic: b[2] & 2 != 0,
            parent: take(b, 4, 4) as u32,
            first: take(b, 8, 4) as u32,
            last: take(b, 12, 4) as u32,
            next: take(b, 16, 4) as u32,
            children: take(b, 20, 4) as u32,
            id: take(b, 32, 8) as u64,
            start: Position {
                offset: take(b, 40, 8) as u64,
                line: take(b, 24, 4) as u32,
                column: take(b, 28, 4) as u32,
            },
            length: take(b, 48, 8) as u64,
            text: take(b, 56, 8) as u64,
            text_length: take(b, 64, 8) as u64,
            value: take(b, 72, 16),
        }
    }
}
