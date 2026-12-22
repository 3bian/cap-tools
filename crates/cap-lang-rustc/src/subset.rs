// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::parser::Parser;
use crate::problem::Problem;

impl Parser {
    pub fn outside(&mut self, parts: &[&[u8]]) -> Problem {
        let t = self.lexer.token;
        self.lexer.report.problem(b"X005", t.start, t.length, parts)
    }

    pub fn defer(&mut self, parts: &[&[u8]]) {
        if self.has_deferred || !self.first {
            return;
        }
        let t = self.lexer.token;
        self.deferred.problem(b"X005", t.start, t.length, parts);
        self.has_deferred = true;
    }

    pub fn outside_keyword(&mut self) -> Option<Problem> {
        None
    }

    pub fn outside_item(&mut self) -> Option<Problem> {
        None
    }

    pub fn outside_impl(&mut self) -> Option<Problem> {
        None
    }

    pub fn outside_type(&mut self) -> Option<Problem> {
        None
    }

    pub fn outside_generics(&mut self) -> Option<Problem> {
        None
    }

    pub fn lifetimes_only_for(&self, mark: u64) -> bool {
        let last = last_segment(self.out.since(mark));
        last != b"option" && last != b"Result"
    }

    pub fn outside_segment(&mut self) {}

    pub fn outside_macro(&mut self, _mark: u64) -> Option<Problem> {
        None
    }

    pub fn outside_delimiter(&mut self) -> Option<Problem> {
        None
    }

    pub fn outside_expression(&mut self) -> Option<Problem> {
        None
    }

    pub fn outside_method(&mut self) {}

    pub fn outside_attribute(&mut self, _start: u64) {}
}

fn last_segment(path: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut i = 0;
    while i < path.len() {
        if path[i] == b'.' {
            start = i + 1;
        }
        i += 1;
    }
    &path[start..]
}

pub fn is_asm(path: &[u8]) -> bool {
    let p = if path.ends_with(b"_") {
        &path[..path.len() - 1]
    } else {
        path
    };
    p == b"asm" || p == b"arch.asm" || p == b"core.arch.asm" || p == b"std.arch.asm"
}

pub fn is_global_asm(path: &[u8]) -> bool {
    path == b"global_asm"
        || path == b"arch.global_asm"
        || path == b"core.arch.global_asm"
        || path == b"std.arch.global_asm"
}

pub fn is_offset_of(path: &[u8]) -> bool {
    path == b"offset_of"
        || path == b"mem.offset_of"
        || path == b"core.mem.offset_of"
        || path == b"std.mem.offset_of"
}

pub fn is_builtin_macro(path: &[u8]) -> bool {
    let last = last_segment(path);
    last == b"include_bytes"
        || last == b"include_str"
        || last == b"concat"
        || last == b"env"
        || last == b"file"
        || last == b"line"
        || last == b"column"
        || last == b"stringify"
        || last == b"cfg"
        || last == b"panic"
        || last == b"unreachable"
        || last == b"unimplemented"
        || last == b"todo"
        || last == b"assert"
        || last == b"assert_eq"
        || last == b"assert_ne"
        || last == b"debug_assert"
        || last == b"debug_assert_eq"
        || last == b"debug_assert_ne"
        || is_asm(path)
        || is_global_asm(path)
        || is_offset_of(path)
}
