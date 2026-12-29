// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::window::arena::Arena;

use super::buf::Buf;
use super::layout::{is_closer, is_hash_type_tag, unpack_u32};

const MAX_PARSE_DEPTH: usize = 512;
pub(super) const NODE_ATOM: u32 = 1;
pub(super) const NODE_COMMENT: u32 = 4;
pub(super) const NODE_LIST: u32 = 0;
pub(super) const NODE_META: u32 = 3;
pub(super) const NODE_PREFIX: u32 = 2;
pub(super) const NODE_SIZE: usize = 28;
pub(super) const NO_IDX: u32 = u32::MAX;

#[derive(Clone, Copy)]
pub(super) struct CstNode {
    pub(super) kind: u32,
    pub(super) bracket: u32,
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) first_child: u32,
    pub(super) next_sibling: u32,
    pub(super) child_count: u32,
}

pub(super) struct Parser<'a> {
    src: &'a Buf,
    pos: usize,
    len: usize,
    depth: usize,
}

impl CstNode {
    fn decode(rec: &[u8; NODE_SIZE]) -> CstNode {
        CstNode {
            kind: unpack_u32(rec, 0),
            bracket: unpack_u32(rec, 4),
            start: unpack_u32(rec, 8),
            end: unpack_u32(rec, 12),
            first_child: unpack_u32(rec, 16),
            next_sibling: unpack_u32(rec, 20),
            child_count: unpack_u32(rec, 24),
        }
    }

    fn encode(&self) -> [u8; NODE_SIZE] {
        let mut out = [0u8; NODE_SIZE];
        out[0..4].copy_from_slice(&self.kind.to_le_bytes());
        out[4..8].copy_from_slice(&self.bracket.to_le_bytes());
        out[8..12].copy_from_slice(&self.start.to_le_bytes());
        out[12..16].copy_from_slice(&self.end.to_le_bytes());
        out[16..20].copy_from_slice(&self.first_child.to_le_bytes());
        out[20..24].copy_from_slice(&self.next_sibling.to_le_bytes());
        out[24..28].copy_from_slice(&self.child_count.to_le_bytes());
        out
    }
}

impl<'a> Parser<'a> {
    pub(super) fn new(src: &'a Buf) -> Parser<'a> {
        Parser {
            src,
            pos: 0,
            len: src.len(),
            depth: 0,
        }
    }

    pub(super) fn parse_all(&mut self, arena: &mut Arena) -> Option<u32> {
        let mut first = NO_IDX;
        let mut last = NO_IDX;
        loop {
            self.skip_ws();
            if self.pos >= self.len {
                return Some(first);
            }
            let item = self.parse_item(arena)?;
            if first == NO_IDX {
                first = item;
            } else {
                let mut p = get_node(arena, last);
                p.next_sibling = item;
                set_node(arena, last, p);
            }
            last = item;
        }
    }

    fn parse_datum(&mut self, arena: &mut Arena) -> Option<u32> {
        if self.depth >= MAX_PARSE_DEPTH || self.pos >= self.len {
            return None;
        }
        let start = self.pos;
        let b = self.src.byte(self.pos);
        if is_closer(b) {
            return None;
        }
        let is_prefix = b == b'\''
            || b == b'`'
            || b == b'~'
            || (b == b'#'
                && self.pos + 1 < self.len
                && (self.src.byte(self.pos + 1) == b';' || self.src.byte(self.pos + 1) == b'_'));
        if is_prefix {
            if b == b'#'
                || (b == b'~' && self.pos + 1 < self.len && self.src.byte(self.pos + 1) == b'@')
            {
                self.pos += 2;
            } else {
                self.pos += 1;
            }
            if !self.skip_ws_and_comments() {
                return None;
            }
            self.depth += 1;
            let inner = self.parse_datum(arena);
            self.depth -= 1;
            inner?;
            return push_node(
                arena,
                CstNode {
                    kind: NODE_PREFIX,
                    bracket: 0,
                    start: start as u32,
                    end: self.pos as u32,
                    first_child: NO_IDX,
                    next_sibling: NO_IDX,
                    child_count: 0,
                },
            );
        }
        if b == b'^' {
            self.pos += 1;
            if !self.skip_ws_and_comments() {
                return None;
            }
            self.depth += 1;
            let meta = self.parse_datum(arena);
            let target = if meta.is_some() && self.skip_ws_and_comments() {
                self.parse_datum(arena)
            } else {
                None
            };
            self.depth -= 1;
            let meta_idx = meta?;
            let target_idx = target?;
            let mut m = get_node(arena, meta_idx);
            m.next_sibling = target_idx;
            set_node(arena, meta_idx, m);
            return push_node(
                arena,
                CstNode {
                    kind: NODE_META,
                    bracket: 0,
                    start: start as u32,
                    end: self.pos as u32,
                    first_child: meta_idx,
                    next_sibling: NO_IDX,
                    child_count: 2,
                },
            );
        }
        if b == b'(' || b == b'[' || b == b'{' {
            let close = if b == b'(' {
                b')'
            } else if b == b'[' {
                b']'
            } else {
                b'}'
            };
            self.pos += 1;
            self.depth += 1;
            let mut first = NO_IDX;
            let mut last = NO_IDX;
            let mut count = 0u32;
            loop {
                self.skip_ws();
                if self.pos >= self.len {
                    self.depth -= 1;
                    return None;
                }
                if self.src.byte(self.pos) == close {
                    self.pos += 1;
                    break;
                }
                let child = match self.parse_item(arena) {
                    Some(c) => c,
                    None => {
                        self.depth -= 1;
                        return None;
                    }
                };
                if first == NO_IDX {
                    first = child;
                } else {
                    let mut p = get_node(arena, last);
                    p.next_sibling = child;
                    set_node(arena, last, p);
                }
                last = child;
                count += 1;
            }
            self.depth -= 1;
            return push_node(
                arena,
                CstNode {
                    kind: NODE_LIST,
                    bracket: b as u32,
                    start: start as u32,
                    end: self.pos as u32,
                    first_child: first,
                    next_sibling: NO_IDX,
                    child_count: count,
                },
            );
        }
        if b == b'"' {
            self.pos += 1;
            let mut esc = false;
            while self.pos < self.len {
                let c = self.src.byte(self.pos);
                self.pos += 1;
                if esc {
                    esc = false;
                } else if c == b'\\' {
                    esc = true;
                } else if c == b'"' {
                    return push_node(
                        arena,
                        CstNode {
                            kind: NODE_ATOM,
                            bracket: 0,
                            start: start as u32,
                            end: self.pos as u32,
                            first_child: NO_IDX,
                            next_sibling: NO_IDX,
                            child_count: 0,
                        },
                    );
                }
            }
            return None;
        }
        if (b == b'#' && self.pos + 1 < self.len && self.src.byte(self.pos + 1) == b'\\')
            || b == b'\\'
        {
            self.pos += if b == b'#' { 2 } else { 1 };
            if self.pos >= self.len {
                return None;
            }
            let ch = self.src.byte(self.pos);
            self.pos += 1;
            if !is_delim(ch) {
                while self.pos < self.len && !is_delim(self.src.byte(self.pos)) {
                    self.pos += 1;
                }
            }
            return push_node(
                arena,
                CstNode {
                    kind: NODE_ATOM,
                    bracket: 0,
                    start: start as u32,
                    end: self.pos as u32,
                    first_child: NO_IDX,
                    next_sibling: NO_IDX,
                    child_count: 0,
                },
            );
        }
        while self.pos < self.len && !is_delim(self.src.byte(self.pos)) {
            self.pos += 1;
        }
        if self.pos == start {
            return None;
        }
        if is_hash_type_tag(self.src, start, self.pos)
            && (self.pos >= self.len || self.src.byte(self.pos) != b'(')
        {
            if !self.skip_ws_and_comments() {
                return None;
            }
            let num_start = self.pos;
            while self.pos < self.len && !is_delim(self.src.byte(self.pos)) {
                self.pos += 1;
            }
            if self.pos == num_start {
                return None;
            }
        }
        push_node(
            arena,
            CstNode {
                kind: NODE_ATOM,
                bracket: 0,
                start: start as u32,
                end: self.pos as u32,
                first_child: NO_IDX,
                next_sibling: NO_IDX,
                child_count: 0,
            },
        )
    }

    fn parse_item(&mut self, arena: &mut Arena) -> Option<u32> {
        self.skip_ws();
        if self.pos >= self.len {
            return None;
        }
        let start = self.pos;
        let b = self.src.byte(self.pos);
        if b == b';' {
            while self.pos < self.len && self.src.byte(self.pos) != b'\n' {
                self.pos += 1;
            }
            return push_node(
                arena,
                CstNode {
                    kind: NODE_COMMENT,
                    bracket: 0,
                    start: start as u32,
                    end: self.pos as u32,
                    first_child: NO_IDX,
                    next_sibling: NO_IDX,
                    child_count: 0,
                },
            );
        }
        if b == b'#' && self.pos + 1 < self.len && self.src.byte(self.pos + 1) == b'|' {
            if !self.scan_block_comment() {
                return None;
            }
            return push_node(
                arena,
                CstNode {
                    kind: NODE_COMMENT,
                    bracket: 0,
                    start: start as u32,
                    end: self.pos as u32,
                    first_child: NO_IDX,
                    next_sibling: NO_IDX,
                    child_count: 0,
                },
            );
        }
        self.parse_datum(arena)
    }

    fn scan_block_comment(&mut self) -> bool {
        self.pos += 2;
        let mut blk = 1usize;
        while self.pos < self.len && blk > 0 {
            let b = self.src.byte(self.pos);
            if b == b'#' && self.pos + 1 < self.len && self.src.byte(self.pos + 1) == b'|' {
                blk += 1;
                self.pos += 2;
            } else if b == b'|' && self.pos + 1 < self.len && self.src.byte(self.pos + 1) == b'#' {
                blk -= 1;
                self.pos += 2;
            } else {
                self.pos += 1;
            }
        }
        blk == 0
    }

    fn skip_ws(&mut self) {
        while self.pos < self.len && is_ws(self.src.byte(self.pos)) {
            self.pos += 1;
        }
    }

    fn skip_ws_and_comments(&mut self) -> bool {
        loop {
            self.skip_ws();
            if self.pos >= self.len {
                return true;
            }
            let b = self.src.byte(self.pos);
            if b == b';' {
                while self.pos < self.len && self.src.byte(self.pos) != b'\n' {
                    self.pos += 1;
                }
            } else if b == b'#' && self.pos + 1 < self.len && self.src.byte(self.pos + 1) == b'|' {
                if !self.scan_block_comment() {
                    return false;
                }
            } else {
                return true;
            }
        }
    }
}

pub(super) fn get_node(arena: &Arena, idx: u32) -> CstNode {
    let mut rec = [0u8; NODE_SIZE];
    arena.get(idx as usize, &mut rec);
    CstNode::decode(&rec)
}

pub(super) fn is_delim(b: u8) -> bool {
    is_ws(b)
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b'"'
        || b == b';'
}

pub(super) fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == b','
}

fn push_node(arena: &mut Arena, node: CstNode) -> Option<u32> {
    let rec = node.encode();
    let idx = arena.push(&rec)?;
    Some(idx as u32)
}

fn set_node(arena: &mut Arena, idx: u32, node: CstNode) {
    let rec = node.encode();
    arena.set(idx as usize, &rec);
}
