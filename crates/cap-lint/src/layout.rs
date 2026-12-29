// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::input::Input;

use crate::rust::Finding;

const MAX_NAME: usize = 96;
const MAX_PATH_USE: usize = 128;

#[derive(Clone, Copy)]
struct Config {
    alphabetical_const: bool,
    alphabetical_dispatch: bool,
    alphabetical_fn: bool,
    alphabetical_impl: bool,
    alphabetical_impl_method: bool,
    alphabetical_mod: bool,
    alphabetical_type: bool,
    alphabetical_use: bool,
    allow_child_chapters: bool,
    bands: bool,
    one_public_type_per_file: bool,
}

#[derive(Clone, Copy)]
struct Cursor {
    at: u64,
    line: u32,
    line_start: u64,
}

#[derive(Clone, Copy)]
pub struct Layout {
    config: Config,
}

#[derive(Clone, Copy)]
struct NameBuf {
    bytes: [u8; MAX_NAME],
    len: usize,
}

#[derive(Clone, Copy)]
struct OrderState {
    has_prev: bool,
    prev: NameBuf,
    prev_vis: Vis,
    saw_priv_before_pub: bool,
    split_to_priv: bool,
}

#[derive(Clone, Copy)]
struct Tok {
    column: u32,
    kind: TokKind,
    len: usize,
    line: u32,
    offset: u64,
    text: [u8; MAX_NAME],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TokKind {
    Eof,
    Ident,
    Other,
    Punct,
    StringLit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Vis {
    Private,
    Public,
    Restricted,
}

impl Config {
    fn from_table(table: &[u8]) -> Config {
        let mut c = Config {
            alphabetical_const: true,
            alphabetical_dispatch: true,
            alphabetical_fn: true,
            alphabetical_impl: true,
            alphabetical_impl_method: true,
            alphabetical_mod: true,
            alphabetical_type: true,
            alphabetical_use: true,
            allow_child_chapters: true,
            bands: true,
            one_public_type_per_file: true,
        };
        if table.is_empty() || !contains_bytes(table, b"(layout ") {
            return c;
        }
        c.bands = !contains_bytes(table, b":bands 0");
        c.one_public_type_per_file = !contains_bytes(table, b":one-public-type-per-file false");
        c.allow_child_chapters = !contains_bytes(table, b":allow-child-chapters false");
        if contains_bytes(table, b":alphabetical [") {
            c.alphabetical_mod = contains_word_in_list(table, b"mod");
            c.alphabetical_use = contains_word_in_list(table, b"use");
            c.alphabetical_const = contains_word_in_list(table, b"const");
            c.alphabetical_type = contains_word_in_list(table, b"type");
            c.alphabetical_impl = contains_word_in_list(table, b"impl");
            c.alphabetical_impl_method = contains_word_in_list(table, b"impl-method");
            c.alphabetical_fn = contains_word_in_list(table, b"fn");
            c.alphabetical_dispatch = contains_word_in_list(table, b"dispatch-table");
        }
        c
    }
}

impl Cursor {
    fn byte(system: &mut System, input: &mut Input, at: u64) -> Option<u8> {
        match input.byte(system, at) {
            Ok(Some(b)) => Some(b),
            _ => None,
        }
    }

    fn is(system: &mut System, input: &mut Input, at: u64, c: u8) -> bool {
        Cursor::byte(system, input, at) == Some(c)
    }

    fn new() -> Cursor {
        Cursor {
            at: 0,
            line: 1,
            line_start: 0,
        }
    }

    fn newline(&mut self, at: u64) {
        self.line += 1;
        self.line_start = at + 1;
    }

    fn next_tok(&mut self, system: &mut System, input: &mut Input) -> Tok {
        loop {
            let i = self.at;
            let c = match Cursor::byte(system, input, i) {
                Some(c) => c,
                None => return Tok::eof(self.line, i),
            };
            if is_ws(c) {
                if c == b'\n' {
                    self.newline(i);
                }
                self.at += 1;
                continue;
            }
            if c == b'/' && Cursor::is(system, input, i + 1, b'/') {
                let mut j = i + 2;
                while let Some(d) = Cursor::byte(system, input, j) {
                    if d == b'\n' {
                        break;
                    }
                    j += 1;
                }
                self.at = j;
                continue;
            }
            if c == b'/' && Cursor::is(system, input, i + 1, b'*') {
                let mut depth = 0u32;
                let mut j = i;
                while let Some(d) = Cursor::byte(system, input, j) {
                    if d == b'/' && Cursor::is(system, input, j + 1, b'*') {
                        depth += 1;
                        j += 2;
                    } else if d == b'*' && Cursor::is(system, input, j + 1, b'/') {
                        depth -= 1;
                        j += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        if d == b'\n' {
                            self.newline(j);
                        }
                        j += 1;
                    }
                }
                self.at = j;
                continue;
            }

            let line = self.line;
            let column = (i - self.line_start + 1) as u32;

            let raw_start = if c == b'r' {
                Some(i + 1)
            } else if c == b'b' && Cursor::is(system, input, i + 1, b'r') {
                Some(i + 2)
            } else {
                None
            };
            if let Some(start) = raw_start {
                let mut j = start;
                let mut hashes = 0u32;
                while Cursor::is(system, input, j, b'#') {
                    hashes += 1;
                    j += 1;
                }
                if Cursor::is(system, input, j, b'"') {
                    j += 1;
                    let mut tok = Tok::empty(TokKind::StringLit, line, column, i);
                    while let Some(d) = Cursor::byte(system, input, j) {
                        if d == b'\n' {
                            self.newline(j);
                        }
                        if d == b'"' {
                            let mut k = 0u32;
                            while k < hashes && Cursor::is(system, input, j + 1 + k as u64, b'#') {
                                k += 1;
                            }
                            if k == hashes {
                                j += 1 + hashes as u64;
                                break;
                            }
                        }
                        tok.push(d);
                        j += 1;
                    }
                    self.at = j;
                    return tok;
                }
                if c == b'r'
                    && hashes == 1
                    && let Some(d) = Cursor::byte(system, input, j)
                    && is_ident_start(d)
                {
                    let mut tok = Tok::empty(TokKind::Ident, line, column, i);
                    while let Some(e) = Cursor::byte(system, input, j) {
                        if !is_ident_continue(e) {
                            break;
                        }
                        tok.push(e);
                        j += 1;
                    }
                    self.at = j;
                    return tok;
                }
            }

            if c == b'"' || ((c == b'b' || c == b'c') && Cursor::is(system, input, i + 1, b'"')) {
                let mut j = if c == b'"' { i + 1 } else { i + 2 };
                let mut tok = Tok::empty(TokKind::StringLit, line, column, i);
                while let Some(d) = Cursor::byte(system, input, j) {
                    if d == b'"' {
                        j += 1;
                        break;
                    }
                    if d == b'\\' {
                        j += 1;
                        if let Some(esc) = Cursor::byte(system, input, j) {
                            if esc == b'\n' {
                                self.newline(j);
                            } else {
                                tok.push(esc);
                            }
                            j += 1;
                        }
                        continue;
                    }
                    if d == b'\n' {
                        self.newline(j);
                    }
                    tok.push(d);
                    j += 1;
                }
                self.at = j;
                return tok;
            }

            if c == b'b' && Cursor::is(system, input, i + 1, b'\'') {
                let mut j = i + 2;
                while let Some(d) = Cursor::byte(system, input, j) {
                    if d == b'\'' {
                        j += 1;
                        break;
                    }
                    if d == b'\\' {
                        j += 1;
                    }
                    j += 1;
                }
                self.at = j;
                return Tok::empty(TokKind::Other, line, column, i);
            }

            if c == b'\'' {
                if Cursor::is(system, input, i + 1, b'\\') {
                    let mut j = i + 2;
                    while let Some(d) = Cursor::byte(system, input, j) {
                        if d == b'\'' {
                            j += 1;
                            break;
                        }
                        j += 1;
                    }
                    self.at = j;
                    return Tok::empty(TokKind::Other, line, column, i);
                }
                let w = match Cursor::byte(system, input, i + 1) {
                    Some(d) => utf8_width(d),
                    None => 1,
                };
                if Cursor::is(system, input, i + 1 + w, b'\'') {
                    self.at = i + 2 + w;
                    return Tok::empty(TokKind::Other, line, column, i);
                }
                let mut j = i + 1;
                while let Some(d) = Cursor::byte(system, input, j) {
                    if !is_ident_continue(d) {
                        break;
                    }
                    j += 1;
                }
                self.at = j;
                return Tok::empty(TokKind::Other, line, column, i);
            }

            if is_ident_start(c) {
                let mut tok = Tok::empty(TokKind::Ident, line, column, i);
                let mut j = i;
                while let Some(d) = Cursor::byte(system, input, j) {
                    if !is_ident_continue(d) {
                        break;
                    }
                    tok.push(d);
                    j += 1;
                }
                self.at = j;
                return tok;
            }

            if c.is_ascii_digit() {
                let mut j = i;
                while let Some(d) = Cursor::byte(system, input, j) {
                    let frac = d == b'.'
                        && match Cursor::byte(system, input, j + 1) {
                            Some(e) => e.is_ascii_digit(),
                            None => false,
                        };
                    if !(is_ident_continue(d) || frac) {
                        break;
                    }
                    j += 1;
                }
                self.at = j;
                return Tok::empty(TokKind::Other, line, column, i);
            }

            let mut tok = Tok::empty(TokKind::Punct, line, column, i);
            tok.push(c);
            self.at = i + utf8_width(c);
            return tok;
        }
    }

    fn peek_tok(&self, system: &mut System, input: &mut Input) -> Tok {
        let mut copy = *self;
        copy.next_tok(system, input)
    }

    fn skip_balanced(&mut self, system: &mut System, input: &mut Input, open: u8, close: u8) {
        let mut depth = 1u32;
        while depth > 0 {
            let t = self.next_tok(system, input);
            if t.kind == TokKind::Eof {
                return;
            }
            if t.punct(open) {
                depth += 1;
            } else if t.punct(close) {
                depth -= 1;
            }
        }
    }

    fn skip_to_semicolon(&mut self, system: &mut System, input: &mut Input) {
        let mut brace = 0u32;
        let mut bracket = 0u32;
        let mut paren = 0u32;
        loop {
            let t = self.next_tok(system, input);
            if t.kind == TokKind::Eof {
                return;
            }
            if t.punct(b'{') {
                brace += 1;
            } else if t.punct(b'}') {
                brace = brace.saturating_sub(1);
            } else if t.punct(b'[') {
                bracket += 1;
            } else if t.punct(b']') {
                bracket = bracket.saturating_sub(1);
            } else if t.punct(b'(') {
                paren += 1;
            } else if t.punct(b')') {
                paren = paren.saturating_sub(1);
            } else if t.punct(b';') && brace == 0 && bracket == 0 && paren == 0 {
                return;
            }
        }
    }
}

impl Layout {
    pub fn check(
        &self,
        system: &mut System,
        input: &mut Input,
        path: &[u8],
        out: &mut [Finding],
    ) -> usize {
        let mut count = 0usize;
        if self.config.bands {
            check_spdx(system, input, out, &mut count);
        }

        let mut cur = Cursor::new();
        let mut prev_band = 1u8;

        let mut pub_mod_prev = NameBuf::empty();
        let mut has_pub_mod = false;
        let mut priv_mod_prev = NameBuf::empty();
        let mut has_priv_mod = false;

        let mut prev_use_group = 0u8;
        let mut has_use = false;
        let mut prev_use = [0u8; MAX_PATH_USE];
        let mut prev_use_len = 0usize;

        let mut band4_order = OrderState::new();
        let mut type_prev = NameBuf::empty();
        let mut has_type = false;
        let mut pub_type_count = 0usize;

        let mut impl_prev = NameBuf::empty();
        let mut has_impl = false;

        let mut fn_order = OrderState::new();

        loop {
            let tok = cur.next_tok(system, input);
            if tok.kind == TokKind::Eof {
                break;
            }

            if tok.punct(b'#') {
                let p = cur.peek_tok(system, input);
                if p.punct(b'!') {
                    let _ = cur.next_tok(system, input);
                    let open = cur.next_tok(system, input);
                    if open.punct(b'[') {
                        cur.skip_balanced(system, input, b'[', b']');
                    }
                    continue;
                }
                if p.punct(b'[') {
                    let _ = cur.next_tok(system, input);
                    cur.skip_balanced(system, input, b'[', b']');
                    continue;
                }
                continue;
            }

            let mut vis = Vis::Private;
            let mut kw = tok;
            if kw.ident(b"pub") {
                let p = cur.peek_tok(system, input);
                if p.punct(b'(') {
                    let _ = cur.next_tok(system, input);
                    cur.skip_balanced(system, input, b'(', b')');
                    vis = Vis::Restricted;
                } else {
                    vis = Vis::Public;
                }
                kw = cur.next_tok(system, input);
            }

            if kw.ident(b"const") && cur.peek_tok(system, input).ident(b"fn") {
                kw = cur.next_tok(system, input);
            }
            if kw.ident(b"unsafe") {
                let p = cur.peek_tok(system, input);
                if p.ident(b"fn") || p.ident(b"impl") {
                    kw = cur.next_tok(system, input);
                }
            }

            if kw.ident(b"mod") {
                let name = cur.next_tok(system, input);
                if self.config.bands && 2 < prev_band {
                    push_finding(
                        out,
                        &mut count,
                        &kw,
                        &[
                            b"layout: `mod ",
                            name.slice(),
                            b"` (band 2) appears after band ",
                            band_digit(prev_band),
                        ],
                    );
                }
                if 2 > prev_band {
                    prev_band = 2;
                }
                if self.config.alphabetical_mod && name.kind == TokKind::Ident {
                    if vis == Vis::Public {
                        if has_priv_mod {
                            push_finding(
                                out,
                                &mut count,
                                &name,
                                &[
                                    b"unsorted-items: `pub mod ",
                                    name.slice(),
                                    b"` must appear before private `mod` declarations",
                                ],
                            );
                        } else if has_pub_mod && cmp_ascii(name.slice(), pub_mod_prev.slice()) < 0 {
                            push_finding(
                                out,
                                &mut count,
                                &name,
                                &[
                                    b"unsorted-items: `mod ",
                                    name.slice(),
                                    b"` must come before `",
                                    pub_mod_prev.slice(),
                                    b"`",
                                ],
                            );
                        }
                        pub_mod_prev.set(name.slice());
                        has_pub_mod = true;
                    } else {
                        if has_priv_mod && cmp_ascii(name.slice(), priv_mod_prev.slice()) < 0 {
                            push_finding(
                                out,
                                &mut count,
                                &name,
                                &[
                                    b"unsorted-items: `mod ",
                                    name.slice(),
                                    b"` must come before `",
                                    priv_mod_prev.slice(),
                                    b"`",
                                ],
                            );
                        }
                        priv_mod_prev.set(name.slice());
                        has_priv_mod = true;
                    }
                }
                let next = cur.next_tok(system, input);
                if next.punct(b'{') {
                    cur.skip_balanced(system, input, b'{', b'}');
                }
                continue;
            }

            if kw.ident(b"use") {
                if self.config.bands && 3 < prev_band {
                    push_finding(
                        out,
                        &mut count,
                        &kw,
                        &[
                            b"layout: `use` (band 3) appears after band ",
                            band_digit(prev_band),
                        ],
                    );
                }
                if 3 > prev_band {
                    prev_band = 3;
                }
                let mut ubuf = [0u8; MAX_PATH_USE];
                let mut ulen = 0usize;
                loop {
                    let t = cur.next_tok(system, input);
                    if t.kind == TokKind::Eof || t.punct(b';') {
                        break;
                    }
                    let s = t.slice();
                    let mut k = 0;
                    while k < s.len() && ulen < MAX_PATH_USE {
                        ubuf[ulen] = s[k];
                        ulen += 1;
                        k += 1;
                    }
                }
                if self.config.alphabetical_use && ulen > 0 {
                    let path_slice = &ubuf[..ulen];
                    let group = use_group(path_slice);
                    if has_use {
                        if group < prev_use_group {
                            push_finding(
                                out,
                                &mut count,
                                &kw,
                                &[
                                    b"unsorted-items: `use ",
                                    path_slice,
                                    b"` group out of order (expected external -> crate -> super)",
                                ],
                            );
                        } else if group == prev_use_group
                            && cmp_ascii(path_slice, &prev_use[..prev_use_len]) < 0
                        {
                            push_finding(
                                out,
                                &mut count,
                                &kw,
                                &[
                                    b"unsorted-items: `use ",
                                    path_slice,
                                    b"` must come before `",
                                    &prev_use[..prev_use_len],
                                    b"`",
                                ],
                            );
                        }
                    }
                    prev_use_group = group;
                    prev_use[..ulen].copy_from_slice(path_slice);
                    prev_use_len = ulen;
                    has_use = true;
                }
                continue;
            }

            if kw.ident(b"const") || kw.ident(b"static") || kw.ident(b"type") {
                let mut name = cur.next_tok(system, input);
                if kw.ident(b"static") && name.ident(b"mut") {
                    name = cur.next_tok(system, input);
                }
                if self.config.bands && 4 < prev_band {
                    push_finding(
                        out,
                        &mut count,
                        &kw,
                        &[
                            b"layout: `",
                            kw.slice(),
                            b" ",
                            name.slice(),
                            b"` (band 4) appears after band ",
                            band_digit(prev_band),
                        ],
                    );
                }
                if 4 > prev_band {
                    prev_band = 4;
                }
                if self.config.alphabetical_const && name.kind == TokKind::Ident {
                    band4_order.check(b"Band 4", &name, vis, out, &mut count);
                }
                if self.config.alphabetical_dispatch
                    && (kw.ident(b"static") || kw.ident(b"const"))
                    && is_dispatch_table_name(name.slice())
                {
                    check_dispatch_table(&mut cur, system, input, name.slice(), out, &mut count);
                } else {
                    cur.skip_to_semicolon(system, input);
                }
                continue;
            }

            if kw.ident(b"enum") || kw.ident(b"struct") {
                let name = cur.next_tok(system, input);
                if self.config.bands && 5 < prev_band {
                    push_finding(
                        out,
                        &mut count,
                        &kw,
                        &[
                            b"layout: `",
                            kw.slice(),
                            b" ",
                            name.slice(),
                            b"` (band 5) appears after band ",
                            band_digit(prev_band),
                        ],
                    );
                }
                if 5 > prev_band {
                    prev_band = 5;
                }
                if self.config.alphabetical_type && name.kind == TokKind::Ident {
                    if has_type && cmp_ascii(name.slice(), type_prev.slice()) < 0 {
                        push_finding(
                            out,
                            &mut count,
                            &name,
                            &[
                                b"unsorted-items: type `",
                                name.slice(),
                                b"` must come before `",
                                type_prev.slice(),
                                b"`",
                            ],
                        );
                    }
                    type_prev.set(name.slice());
                    has_type = true;
                }
                if self.config.one_public_type_per_file
                    && vis == Vis::Public
                    && name.kind == TokKind::Ident
                {
                    pub_type_count += 1;
                    if pub_type_count > 1 {
                        push_finding(
                            out,
                            &mut count,
                            &name,
                            &[
                                b"one-public-type: `",
                                name.slice(),
                                b"` is a second public type in this file",
                            ],
                        );
                    } else {
                        let stem = file_stem(path);
                        let mut expected = [0u8; MAX_NAME];
                        let elen = pascal_to_snake(name.slice(), &mut expected);
                        if !stem.is_empty()
                            && stem != b"lib"
                            && stem != b"main"
                            && stem != &expected[..elen]
                        {
                            push_finding(
                                out,
                                &mut count,
                                &name,
                                &[
                                    b"one-public-type: public type `",
                                    name.slice(),
                                    b"` should live in `",
                                    &expected[..elen],
                                    b".rs`, not `",
                                    stem,
                                    b".rs`",
                                ],
                            );
                        }
                    }
                }
                skip_type_body(&mut cur, system, input);
                continue;
            }

            if kw.ident(b"impl") {
                if self.config.bands && 6 < prev_band {
                    push_finding(
                        out,
                        &mut count,
                        &kw,
                        &[
                            b"layout: `impl` (band 6) appears after band ",
                            band_digit(prev_band),
                        ],
                    );
                }
                if 6 > prev_band {
                    prev_band = 6;
                }
                let target = read_impl_target(&mut cur, system, input);
                if self.config.alphabetical_impl && target.kind == TokKind::Ident {
                    if has_impl && cmp_ascii(target.slice(), impl_prev.slice()) < 0 {
                        push_finding(
                            out,
                            &mut count,
                            &target,
                            &[
                                b"unsorted-items: `impl ",
                                target.slice(),
                                b"` must come before `impl ",
                                impl_prev.slice(),
                                b"`",
                            ],
                        );
                    }
                    impl_prev.set(target.slice());
                    has_impl = true;
                }
                if self.config.alphabetical_impl_method {
                    check_impl_methods(&mut cur, system, input, target.slice(), out, &mut count);
                } else {
                    cur.skip_balanced(system, input, b'{', b'}');
                }
                continue;
            }

            if kw.ident(b"fn") {
                let name = cur.next_tok(system, input);
                if self.config.bands && 7 < prev_band {
                    push_finding(
                        out,
                        &mut count,
                        &kw,
                        &[
                            b"layout: `fn ",
                            name.slice(),
                            b"` (band 7) appears after band ",
                            band_digit(prev_band),
                        ],
                    );
                }
                if 7 > prev_band {
                    prev_band = 7;
                }
                if self.config.alphabetical_fn && name.kind == TokKind::Ident {
                    fn_order.check(b"Band 7", &name, vis, out, &mut count);
                }
                skip_fn_body(&mut cur, system, input);
                continue;
            }

            if kw.punct(b'{') {
                cur.skip_balanced(system, input, b'{', b'}');
            }
        }

        count
    }

    pub fn from_table(table: &[u8]) -> Layout {
        Layout {
            config: Config::from_table(table),
        }
    }

    pub fn new() -> Layout {
        Layout {
            config: Config::from_table(b""),
        }
    }
}

impl NameBuf {
    fn empty() -> NameBuf {
        NameBuf {
            bytes: [0; MAX_NAME],
            len: 0,
        }
    }

    fn set(&mut self, s: &[u8]) {
        let n = if s.len() > MAX_NAME {
            MAX_NAME
        } else {
            s.len()
        };
        self.bytes[..n].copy_from_slice(&s[..n]);
        self.len = n;
    }

    fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl OrderState {
    fn check(
        &mut self,
        scope: &[u8],
        tok: &Tok,
        vis: Vis,
        out: &mut [Finding],
        count: &mut usize,
    ) {
        let name = tok.slice();
        if !self.has_prev {
            self.prev.set(name);
            self.prev_vis = vis;
            self.has_prev = true;
            if vis != Vis::Public {
                self.saw_priv_before_pub = true;
            }
            return;
        }
        if vis == Vis::Public && self.split_to_priv {
            push_finding(
                out,
                count,
                tok,
                &[
                    b"unsorted-items: public item `",
                    name,
                    b"` appears after private items in ",
                    scope,
                ],
            );
            self.prev.set(name);
            self.prev_vis = vis;
            return;
        }
        if vis != Vis::Public
            && self.prev_vis == Vis::Public
            && !self.saw_priv_before_pub
            && cmp_ascii(name, self.prev.slice()) < 0
        {
            self.split_to_priv = true;
            self.prev.set(name);
            self.prev_vis = vis;
            return;
        }
        if cmp_ascii(name, self.prev.slice()) < 0 {
            push_finding(
                out,
                count,
                tok,
                &[
                    b"unsorted-items: `",
                    name,
                    b"` must come before `",
                    self.prev.slice(),
                    b"` in ",
                    scope,
                ],
            );
        }
        if vis != Vis::Public && self.prev_vis != Vis::Public {
            self.saw_priv_before_pub = self.saw_priv_before_pub || !self.split_to_priv;
        }
        self.prev.set(name);
        self.prev_vis = vis;
    }

    fn new() -> OrderState {
        OrderState {
            has_prev: false,
            prev: NameBuf::empty(),
            prev_vis: Vis::Private,
            saw_priv_before_pub: false,
            split_to_priv: false,
        }
    }
}

impl Tok {
    fn empty(kind: TokKind, line: u32, column: u32, offset: u64) -> Tok {
        Tok {
            column,
            kind,
            len: 0,
            line,
            offset,
            text: [0; MAX_NAME],
        }
    }

    fn eof(line: u32, offset: u64) -> Tok {
        Tok::empty(TokKind::Eof, line, 1, offset)
    }

    fn ident(&self, expected: &[u8]) -> bool {
        self.kind == TokKind::Ident && self.slice() == expected
    }

    fn punct(&self, b: u8) -> bool {
        self.kind == TokKind::Punct && self.len == 1 && self.text[0] == b
    }

    fn push(&mut self, b: u8) {
        if self.len < MAX_NAME {
            self.text[self.len] = b;
            self.len += 1;
        }
    }

    fn slice(&self) -> &[u8] {
        &self.text[..self.len]
    }
}

fn band_digit(band: u8) -> &'static [u8] {
    match band {
        1 => b"1",
        2 => b"2",
        3 => b"3",
        4 => b"4",
        5 => b"5",
        6 => b"6",
        7 => b"7",
        _ => b"?",
    }
}

fn check_dispatch_table(
    cur: &mut Cursor,
    system: &mut System,
    input: &mut Input,
    table_name: &[u8],
    out: &mut [Finding],
    count: &mut usize,
) {
    let mut type_depth = 0u32;
    loop {
        let t = cur.next_tok(system, input);
        if t.kind == TokKind::Eof {
            return;
        }
        if t.punct(b'[') || t.punct(b'(') || t.punct(b'{') {
            type_depth += 1;
        } else if t.punct(b']') || t.punct(b')') || t.punct(b'}') {
            type_depth = type_depth.saturating_sub(1);
        } else if t.punct(b';') && type_depth == 0 {
            return;
        } else if t.punct(b'=') && type_depth == 0 {
            break;
        }
    }
    let open = cur.next_tok(system, input);
    if !open.punct(b'[') {
        cur.skip_to_semicolon(system, input);
        return;
    }

    let mut depth_bracket = 1u32;
    let mut depth_paren = 0u32;
    let mut depth_brace = 0u32;
    let mut has_prev = false;
    let mut prev_key = NameBuf::empty();
    let mut cur_key_tok = Tok::eof(1, 0);
    let mut has_cur_key = false;
    let mut is_positional = false;

    while depth_bracket > 0 {
        let t = cur.next_tok(system, input);
        if t.kind == TokKind::Eof {
            return;
        }
        if t.punct(b'[') {
            depth_bracket += 1;
        } else if t.punct(b']') {
            depth_bracket -= 1;
            if depth_bracket == 0 {
                if has_cur_key && !is_positional {
                    if has_prev && cmp_ascii(cur_key_tok.slice(), prev_key.slice()) < 0 {
                        push_finding(
                            out,
                            count,
                            &cur_key_tok,
                            &[
                                b"unsorted-items: dispatch table `",
                                table_name,
                                b"` entry `",
                                cur_key_tok.slice(),
                                b"` must come before `",
                                prev_key.slice(),
                                b"`",
                            ],
                        );
                    }
                    prev_key.set(cur_key_tok.slice());
                }
                break;
            }
        } else if t.punct(b'(') {
            depth_paren += 1;
        } else if t.punct(b')') {
            depth_paren = depth_paren.saturating_sub(1);
        } else if t.punct(b'{') {
            depth_brace += 1;
        } else if t.punct(b'}') {
            depth_brace = depth_brace.saturating_sub(1);
        } else if t.punct(b',') && depth_bracket == 1 && depth_paren == 0 && depth_brace == 0 {
            if has_cur_key && !is_positional {
                if has_prev && cmp_ascii(cur_key_tok.slice(), prev_key.slice()) < 0 {
                    push_finding(
                        out,
                        count,
                        &cur_key_tok,
                        &[
                            b"unsorted-items: dispatch table `",
                            table_name,
                            b"` entry `",
                            cur_key_tok.slice(),
                            b"` must come before `",
                            prev_key.slice(),
                            b"`",
                        ],
                    );
                }
                prev_key.set(cur_key_tok.slice());
                has_prev = true;
            }
            has_cur_key = false;
            is_positional = false;
        } else if t.kind == TokKind::StringLit && !has_cur_key {
            cur_key_tok = t;
            has_cur_key = true;
        } else if t.ident(b"Position") {
            is_positional = true;
        }
    }
    cur.skip_to_semicolon(system, input);
}

fn check_impl_methods(
    cur: &mut Cursor,
    system: &mut System,
    input: &mut Input,
    target_name: &[u8],
    out: &mut [Finding],
    count: &mut usize,
) {
    let mut order = OrderState::new();
    let mut scope = [0u8; MAX_NAME];
    let mut slen = 0usize;
    let pref = b"impl ";
    let mut k = 0;
    while k < pref.len() && slen < MAX_NAME {
        scope[slen] = pref[k];
        slen += 1;
        k += 1;
    }
    k = 0;
    while k < target_name.len() && slen < MAX_NAME {
        scope[slen] = target_name[k];
        slen += 1;
        k += 1;
    }

    loop {
        let tok = cur.next_tok(system, input);
        if tok.kind == TokKind::Eof || tok.punct(b'}') {
            return;
        }
        if tok.punct(b'#') {
            if cur.peek_tok(system, input).punct(b'[') {
                let _ = cur.next_tok(system, input);
                cur.skip_balanced(system, input, b'[', b']');
            }
            continue;
        }
        let mut vis = Vis::Private;
        let mut kw = tok;
        if kw.ident(b"pub") {
            if cur.peek_tok(system, input).punct(b'(') {
                let _ = cur.next_tok(system, input);
                cur.skip_balanced(system, input, b'(', b')');
                vis = Vis::Restricted;
            } else {
                vis = Vis::Public;
            }
            kw = cur.next_tok(system, input);
        }
        if kw.ident(b"const") && cur.peek_tok(system, input).ident(b"fn") {
            kw = cur.next_tok(system, input);
        }
        if kw.ident(b"unsafe") && cur.peek_tok(system, input).ident(b"fn") {
            kw = cur.next_tok(system, input);
        }
        if kw.ident(b"fn") {
            let mname = cur.next_tok(system, input);
            if mname.kind == TokKind::Ident {
                order.check(&scope[..slen], &mname, vis, out, count);
            }
            skip_fn_body(cur, system, input);
            continue;
        }
        if kw.punct(b'{') {
            cur.skip_balanced(system, input, b'{', b'}');
        }
    }
}

fn check_spdx(system: &mut System, input: &mut Input, out: &mut [Finding], count: &mut usize) {
    let mut line1 = [0u8; 64];
    let mut l1 = 0usize;
    let mut at = 0u64;
    while let Some(b) = Cursor::byte(system, input, at) {
        at += 1;
        if b == b'\n' {
            break;
        }
        if l1 < line1.len() {
            line1[l1] = b;
            l1 += 1;
        }
    }
    let mut line2 = [0u8; 64];
    let mut l2 = 0usize;
    while let Some(b) = Cursor::byte(system, input, at) {
        at += 1;
        if b == b'\n' {
            break;
        }
        if l2 < line2.len() {
            line2[l2] = b;
            l2 += 1;
        }
    }
    let ok1 = starts_with(&line1[..l1], b"// Copyright ");
    let ok2 = starts_with(&line2[..l2], b"// SPDX-License-Identifier: ");
    if !ok1 || !ok2 {
        let t = Tok::empty(TokKind::Other, 1, 1, 0);
        push_finding(
            out,
            count,
            &t,
            &[b"layout: missing Band 1 SPDX copyright and licence header"],
        );
    }
}

fn cmp_ascii(a: &[u8], b: &[u8]) -> i32 {
    let n = if a.len() < b.len() { a.len() } else { b.len() };
    let mut i = 0;
    while i < n {
        if a[i] < b[i] {
            return -1;
        }
        if a[i] > b[i] {
            return 1;
        }
        i += 1;
    }
    if a.len() < b.len() {
        -1
    } else if a.len() > b.len() {
        1
    } else {
        0
    }
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn contains_word_in_list(table: &[u8], word: &[u8]) -> bool {
    let key = b":alphabetical [";
    let mut i = 0;
    while i + key.len() <= table.len() {
        if &table[i..i + key.len()] == key {
            let mut j = i + key.len();
            while j < table.len() && table[j] != b']' {
                while j < table.len() && (is_ws(table[j]) || table[j] == b',') {
                    j += 1;
                }
                let start = j;
                while j < table.len() && !is_ws(table[j]) && table[j] != b']' && table[j] != b',' {
                    j += 1;
                }
                if &table[start..j] == word {
                    return true;
                }
            }
            return false;
        }
        i += 1;
    }
    true
}

fn ends_with(s: &[u8], suffix: &[u8]) -> bool {
    s.len() >= suffix.len() && &s[s.len() - suffix.len()..] == suffix
}

fn file_stem(path: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut i = 0;
    while i < path.len() {
        if path[i] == b'/' || path[i] == b'\\' {
            start = i + 1;
        }
        i += 1;
    }
    let base = &path[start..];
    if base.len() >= 3 && &base[base.len() - 3..] == b".rs" {
        &base[..base.len() - 3]
    } else {
        base
    }
}

fn is_dispatch_table_name(name: &[u8]) -> bool {
    name == b"FLAGS"
        || name == b"COMMANDS"
        || ends_with(name, b"_FLAGS")
        || ends_with(name, b"_COMMANDS")
}

fn is_ident_continue(c: u8) -> bool {
    c == b'_' || c.is_ascii_alphanumeric() || c >= 0x80
}

fn is_ident_start(c: u8) -> bool {
    c == b'_' || c.is_ascii_alphabetic() || c >= 0x80
}

fn is_ws(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' || c == 0x0b || c == 0x0c
}

fn pascal_to_snake(name: &[u8], out: &mut [u8; MAX_NAME]) -> usize {
    let mut n = 0usize;
    let mut i = 0usize;
    while i < name.len() && n < MAX_NAME {
        let c = name[i];
        if c.is_ascii_uppercase() {
            let prev_lower_or_digit = i > 0
                && (name[i - 1].is_ascii_lowercase() || name[i - 1].is_ascii_digit());
            let next_lower = i + 1 < name.len() && name[i + 1].is_ascii_lowercase();
            if i > 0 && (prev_lower_or_digit || (name[i - 1].is_ascii_uppercase() && next_lower)) {
                out[n] = b'_';
                n += 1;
                if n >= MAX_NAME {
                    break;
                }
            }
            out[n] = c.to_ascii_lowercase();
            n += 1;
        } else {
            out[n] = c;
            n += 1;
        }
        i += 1;
    }
    n
}

fn push_finding(out: &mut [Finding], count: &mut usize, tok: &Tok, parts: &[&[u8]]) {
    if *count >= out.len() {
        return;
    }
    let mut f = Finding::empty();
    f.line = tok.line;
    f.column = tok.column;
    f.offset = tok.offset;
    let mut k = 0;
    while k < parts.len() {
        let p = parts[k];
        let mut i = 0;
        while i < p.len() && f.length < f.message.len() {
            f.message[f.length] = p[i];
            f.length += 1;
            i += 1;
        }
        k += 1;
    }
    out[*count] = f;
    *count += 1;
}

fn read_impl_target(cur: &mut Cursor, system: &mut System, input: &mut Input) -> Tok {
    let mut t = cur.next_tok(system, input);
    if t.punct(b'<') {
        cur.skip_balanced(system, input, b'<', b'>');
        t = cur.next_tok(system, input);
    }
    let mut target = t;
    loop {
        let next = cur.next_tok(system, input);
        if next.kind == TokKind::Eof || next.punct(b'{') {
            return target;
        }
        if next.ident(b"for") {
            let after_for = cur.next_tok(system, input);
            if after_for.kind == TokKind::Ident {
                target = after_for;
            }
        } else if next.punct(b'<') {
            cur.skip_balanced(system, input, b'<', b'>');
        }
    }
}

fn skip_fn_body(cur: &mut Cursor, system: &mut System, input: &mut Input) {
    loop {
        let t = cur.next_tok(system, input);
        if t.kind == TokKind::Eof || t.punct(b';') {
            return;
        }
        if t.punct(b'{') {
            cur.skip_balanced(system, input, b'{', b'}');
            return;
        }
    }
}

fn skip_type_body(cur: &mut Cursor, system: &mut System, input: &mut Input) {
    loop {
        let t = cur.next_tok(system, input);
        if t.kind == TokKind::Eof || t.punct(b';') {
            return;
        }
        if t.punct(b'{') {
            cur.skip_balanced(system, input, b'{', b'}');
            return;
        }
    }
}

fn starts_with(s: &[u8], prefix: &[u8]) -> bool {
    s.len() >= prefix.len() && &s[..prefix.len()] == prefix
}

fn use_group(path: &[u8]) -> u8 {
    if starts_with(path, b"super::") {
        2
    } else if starts_with(path, b"crate::") {
        1
    } else {
        0
    }
}

fn utf8_width(c: u8) -> u64 {
    if c >= 0xf0 {
        4
    } else if c >= 0xe0 {
        3
    } else if c >= 0xc0 {
        2
    } else {
        1
    }
}
