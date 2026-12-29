// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod block;
pub mod placing;

pub use crate::export::blocks::block::Block;
pub use crate::export::blocks::placing::Placing;
use crate::language::Language;
use crate::text::path::common_segments;

pub const ITEMS: usize = 8192;
pub const PATH: usize = 256;

pub fn opener(target: Language, block: Block) -> (&'static [u8], &'static [u8]) {
    match (target, block) {
        (Language::Rust, Block::Segment) => (b"pub mod ", b" {"),
        (Language::Cpp, Block::Segment) => (b"namespace ", b" {\n"),
        (Language::Cpp, Block::Linkage) => (b"extern \"C\" {", b"\n"),
        _ => (b"", b""),
    }
}

pub fn segment(path: &[u8], start: usize) -> Option<(usize, usize)> {
    if start >= path.len() {
        return None;
    }
    Some((start, crate::export::names::segment_end(path, start)))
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
