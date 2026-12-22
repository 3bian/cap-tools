// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::language::Language;
use crate::lisp::position::Position;
use crate::text::path::common_segments;

pub const ITEMS: usize = 8192;
pub const PATH: usize = 256;

pub struct Placing {
    pub places: [Position; ITEMS],
    pub ids: [u64; ITEMS],
    pub done: [bool; ITEMS],
    pub statics: [bool; ITEMS],
    pub count: usize,
    pub owner: [u8; PATH],
    pub owner_length: usize,
    pub open: u32,
}

impl Placing {
    pub fn new() -> Placing {
        Placing {
            places: [Position::new(); ITEMS],
            ids: [0; ITEMS],
            done: [false; ITEMS],
            statics: [false; ITEMS],
            count: 0,
            owner: [0; PATH],
            owner_length: 0,
            open: 0,
        }
    }
}

pub fn switch(from: &[u8], open: u32, to: &[u8]) -> (u32, usize) {
    let (mut common, end) = if open > 0 {
        common_segments(from, to)
    } else {
        (0, 0)
    };
    if common > open {
        common = open;
    }
    (open - common, if common > 0 { end } else { 0 })
}

pub fn segment(path: &[u8], start: usize) -> Option<(usize, usize)> {
    if start >= path.len() {
        return None;
    }
    Some((start, crate::export::names::segment_end(path, start)))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Block {
    Segment,
    Linkage,
}

pub fn opener(target: Language, block: Block) -> (&'static [u8], &'static [u8]) {
    match (target, block) {
        (Language::Rust, Block::Segment) => (b"pub mod ", b" {"),
        (Language::Cpp, Block::Segment) => (b"namespace ", b" {\n"),
        (Language::Cpp, Block::Linkage) => (b"extern \"C\" {", b"\n"),
        _ => (b"", b""),
    }
}
