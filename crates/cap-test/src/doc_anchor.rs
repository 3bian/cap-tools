// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_query::problem::Problem;

const MAX_HEADINGS: usize = 256;
const MAX_LINE: usize = 512;
const MAX_MODS: usize = 64;
const MAX_NAME: usize = 96;
const MAX_PATH: usize = 1024;
const MAX_SYMBOLS: usize = 256;

#[derive(Clone, Copy)]
struct Cursor {
    at: u64,
}

#[derive(Clone, Copy)]
pub struct DocAnchor {
    checked_files: usize,
    mismatches: usize,
}

#[derive(Clone, Copy)]
struct HeadingEntry {
    level: u8,
    name: NameBuf,
}

#[derive(Clone, Copy)]
struct NameBuf {
    bytes: [u8; MAX_NAME],
    len: usize,
}

#[derive(Clone, Copy)]
struct Tok {
    kind: TokKind,
    len: usize,
    text: [u8; MAX_NAME],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TokKind {
    Eof,
    Ident,
    Other,
    Punct,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Vis {
    Private,
    Public,
    Restricted,
}

impl Cursor {
    fn byte(system: &mut System, input: &mut Input, at: u64) -> Option<u8> {
        match input.byte(system, at) {
            Ok(Some(b)) => Some(b),
            _ => None,
        }
    }

    fn is(system: &mut System, input: &mut Input, at: u64, b: u8) -> bool {
        Cursor::byte(system, input, at) == Some(b)
    }

    fn new() -> Cursor {
        Cursor { at: 0 }
    }

    fn next_tok(&mut self, system: &mut System, input: &mut Input) -> Tok {
        loop {
            let i = self.at;
            let c = match Cursor::byte(system, input, i) {
                Some(c) => c,
                None => return Tok::empty(TokKind::Eof),
            };
            if is_ws(c) {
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
                        j += 1;
                    }
                }
                self.at = j;
                continue;
            }
            if c == b'"' || ((c == b'b' || c == b'c') && Cursor::is(system, input, i + 1, b'"')) {
                let mut j = if c == b'"' { i + 1 } else { i + 2 };
                while let Some(d) = Cursor::byte(system, input, j) {
                    if d == b'\\' {
                        j += 2;
                    } else if d == b'"' {
                        j += 1;
                        break;
                    } else {
                        j += 1;
                    }
                }
                self.at = j;
                return Tok::empty(TokKind::Other);
            }
            if c == b'r' || (c == b'b' && Cursor::is(system, input, i + 1, b'r')) {
                let mut j = if c == b'r' { i + 1 } else { i + 2 };
                let mut hashes = 0u64;
                while Cursor::is(system, input, j, b'#') {
                    hashes += 1;
                    j += 1;
                }
                if Cursor::is(system, input, j, b'"') {
                    j += 1;
                    while let Some(d) = Cursor::byte(system, input, j) {
                        if d == b'"' {
                            let mut k = 0u64;
                            while k < hashes && Cursor::is(system, input, j + 1 + k, b'#') {
                                k += 1;
                            }
                            if k == hashes {
                                j += 1 + hashes;
                                break;
                            }
                        }
                        j += 1;
                    }
                    self.at = j;
                    return Tok::empty(TokKind::Other);
                }
            }
            if c == b'b' && Cursor::is(system, input, i + 1, b'\'') {
                let mut j = i + 2;
                while let Some(d) = Cursor::byte(system, input, j) {
                    if d == b'\\' {
                        j += 2;
                    } else if d == b'\'' {
                        j += 1;
                        break;
                    } else {
                        j += 1;
                    }
                }
                self.at = j;
                return Tok::empty(TokKind::Other);
            }
            if c == b'\'' {
                if Cursor::is(system, input, i + 1, b'\\') {
                    let mut j = i + 2;
                    while let Some(d) = Cursor::byte(system, input, j) {
                        j += 1;
                        if d == b'\'' {
                            break;
                        }
                    }
                    self.at = j;
                    return Tok::empty(TokKind::Other);
                }
                if Cursor::is(system, input, i + 2, b'\'') {
                    self.at = i + 3;
                    return Tok::empty(TokKind::Other);
                }
                let mut j = i + 1;
                while let Some(d) = Cursor::byte(system, input, j) {
                    if !is_ident_continue(d) {
                        break;
                    }
                    j += 1;
                }
                self.at = j;
                return Tok::empty(TokKind::Other);
            }
            if is_ident_start(c) {
                let mut tok = Tok::empty(TokKind::Ident);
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
                    if !is_ident_continue(d) && d != b'.' {
                        break;
                    }
                    j += 1;
                }
                self.at = j;
                return Tok::empty(TokKind::Other);
            }
            let mut tok = Tok::empty(TokKind::Punct);
            tok.push(c);
            self.at = i + 1;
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
}

impl DocAnchor {
    pub fn check_crate(
        &mut self,
        system: &mut System,
        repo_root: &[u8],
        crate_name: &[u8],
        docs_root: &[u8],
        out: &mut Output,
    ) -> Result<usize, Problem> {
        let mut lib_path = [0u8; MAX_PATH];
        let lib_len = join_parts(
            &[repo_root, b"/crates/", crate_name, b"/src/lib.rs"],
            &mut lib_path,
        );
        let mut mods = [NameBuf::empty(); MAX_MODS];
        let mut mod_count = 0usize;
        collect_pub_mods_file(system, &lib_path[..lib_len], &mut mods, &mut mod_count)?;

        let mut i = 0;
        while i < mod_count {
            let mname = mods[i].slice();
            let mut src = [0u8; MAX_PATH];
            let slen = join_parts(
                &[repo_root, b"/crates/", crate_name, b"/src/", mname, b".rs"],
                &mut src,
            );
            let mut doc = [0u8; MAX_PATH];
            let dlen = join_parts(
                &[docs_root, b"/", crate_name, b"/", mname, b".md"],
                &mut doc,
            );
            self.check_pair(system, &src[..slen], &doc[..dlen], out)?;
            i += 1;
        }
        Ok(self.mismatches)
    }

    pub fn check_mirrored(
        &mut self,
        system: &mut System,
        src_path: &[u8],
        docs_root: &[u8],
        out: &mut Output,
    ) -> Result<usize, Problem> {
        let mut doc_path = [0u8; MAX_PATH];
        let dlen = mirrored_doc_path(src_path, docs_root, &mut doc_path);
        self.check_pair(system, src_path, &doc_path[..dlen], out)
    }

    pub fn check_pair(
        &mut self,
        system: &mut System,
        src_path: &[u8],
        doc_path: &[u8],
        out: &mut Output,
    ) -> Result<usize, Problem> {
        let mut symbols = [NameBuf::empty(); MAX_SYMBOLS];
        let mut sym_count = 0usize;
        collect_public_symbols_file(system, src_path, &mut symbols, &mut sym_count)?;

        let mut headings = [HeadingEntry::empty(); MAX_HEADINGS];
        let mut heading_count = 0usize;
        let doc_exists =
            collect_doc_headings_file(system, doc_path, &mut headings, &mut heading_count)?;

        self.checked_files += 1;
        if !doc_exists {
            if sym_count > 0 {
                self.mismatches += 1;
                let _ = out.write(system, b"(doc-missing-file {:source \"");
                let _ = out.write(system, src_path);
                let _ = out.write(system, b"\", :doc \"");
                let _ = out.write(system, doc_path);
                let _ = out.write(system, b"\"})\n");
            }
            return Ok(self.mismatches);
        }

        let mut i = 0;
        while i < sym_count {
            let sym = symbols[i].slice();
            if !has_heading(&headings[..heading_count], sym) {
                self.mismatches += 1;
                let _ = out.write(system, b"(doc-missing {:source \"");
                let _ = out.write(system, src_path);
                let _ = out.write(system, b"\", :doc \"");
                let _ = out.write(system, doc_path);
                let _ = out.write(system, b"\", :symbol \"");
                let _ = out.write(system, sym);
                let _ = out.write(system, b"\"})\n");
            }
            i += 1;
        }

        let mut prev_h2 = NameBuf::empty();
        let mut has_h2 = false;
        let mut prev_h3 = NameBuf::empty();
        let mut has_h3 = false;

        i = 0;
        while i < heading_count {
            let h = &headings[i];
            let name = h.name.slice();
            if !has_symbol(&symbols[..sym_count], name) {
                self.mismatches += 1;
                let _ = out.write(system, b"(doc-stale {:source \"");
                let _ = out.write(system, src_path);
                let _ = out.write(system, b"\", :doc \"");
                let _ = out.write(system, doc_path);
                let _ = out.write(system, b"\", :symbol \"");
                let _ = out.write(system, name);
                let _ = out.write(system, b"\"})\n");
            }
            if h.level == 2 {
                if has_h2 && cmp_ascii(name, prev_h2.slice()) < 0 {
                    self.mismatches += 1;
                    let _ = out.write(system, b"(doc-unsorted {:doc \"");
                    let _ = out.write(system, doc_path);
                    let _ = out.write(system, b"\", :symbol \"");
                    let _ = out.write(system, name);
                    let _ = out.write(system, b"\", :before \"");
                    let _ = out.write(system, prev_h2.slice());
                    let _ = out.write(system, b"\"})\n");
                }
                prev_h2.set(name);
                has_h2 = true;
                has_h3 = false;
            } else if h.level >= 3 {
                if has_h3 && cmp_ascii(name, prev_h3.slice()) < 0 {
                    self.mismatches += 1;
                    let _ = out.write(system, b"(doc-unsorted {:doc \"");
                    let _ = out.write(system, doc_path);
                    let _ = out.write(system, b"\", :symbol \"");
                    let _ = out.write(system, name);
                    let _ = out.write(system, b"\", :before \"");
                    let _ = out.write(system, prev_h3.slice());
                    let _ = out.write(system, b"\"})\n");
                }
                prev_h3.set(name);
                has_h3 = true;
            }
            i += 1;
        }

        Ok(self.mismatches)
    }

    pub fn emit_summary(&self, system: &mut System, out: &mut Output) {
        if self.mismatches == 0 {
            let mut nbuf = [0u8; 20];
            let nlen = decimal(self.checked_files as u64, &mut nbuf);
            let _ = out.write(system, b"(docs-ok {:files ");
            let _ = out.write(system, &nbuf[..nlen]);
            let _ = out.write(system, b"})\n");
        }
    }

    pub fn mismatches(&self) -> usize {
        self.mismatches
    }

    pub fn new() -> DocAnchor {
        DocAnchor {
            checked_files: 0,
            mismatches: 0,
        }
    }
}

impl HeadingEntry {
    fn empty() -> HeadingEntry {
        HeadingEntry {
            level: 0,
            name: NameBuf::empty(),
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

impl Tok {
    fn empty(kind: TokKind) -> Tok {
        Tok {
            kind,
            len: 0,
            text: [0; MAX_NAME],
        }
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

fn add_unique_name(list: &mut [NameBuf], count: &mut usize, name: &[u8]) {
    if name.is_empty() || *count >= list.len() {
        return;
    }
    let mut i = 0;
    while i < *count {
        if list[i].slice() == name {
            return;
        }
        i += 1;
    }
    list[*count].set(name);
    *count += 1;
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

fn collect_doc_headings_file(
    system: &mut System,
    doc_path: &[u8],
    out: &mut [HeadingEntry; MAX_HEADINGS],
    count: &mut usize,
) -> Result<bool, Problem> {
    let fd = match system.open(doc_path, Access::Read) {
        Ok(f) => f,
        Err(_) => return Ok(false),
    };
    let mut input = match Input::new(system, fd, None, 4) {
        Ok(i) => i,
        Err(_) => {
            system.close(fd);
            return Err(Problem::new(b"C006", &[b"cannot read doc ", doc_path]));
        }
    };

    let mut at = 0u64;
    let mut in_fence = false;
    loop {
        let mut line = [0u8; MAX_LINE];
        let mut len = 0usize;
        let mut any = false;
        while let Some(b) = Cursor::byte(system, &mut input, at) {
            any = true;
            at += 1;
            if b == b'\n' {
                break;
            }
            if b != b'\r' && len < MAX_LINE {
                line[len] = b;
                len += 1;
            }
        }
        if !any {
            break;
        }
        let s = trim_left(&line[..len]);
        if starts_with(s, b"```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let mut level = 0u8;
        while (level as usize) < s.len() && s[level as usize] == b'#' {
            level += 1;
        }
        if level >= 2 && (level as usize) < s.len() && s[level as usize] == b' ' {
            let rest = trim_left(&s[level as usize..]);
            let mut sym = [0u8; MAX_NAME];
            let slen = extract_backtick_symbol(rest, &mut sym);
            if slen > 0 && *count < MAX_HEADINGS {
                out[*count].level = level;
                out[*count].name.set(&sym[..slen]);
                *count += 1;
            }
        }
    }

    input.finish();
    system.close(fd);
    Ok(true)
}

fn collect_impl_pub_fns(
    cur: &mut Cursor,
    system: &mut System,
    input: &mut Input,
    target: &[u8],
    symbols: &mut [NameBuf; MAX_SYMBOLS],
    count: &mut usize,
) {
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
            if vis == Vis::Public && mname.kind == TokKind::Ident && !target.is_empty() {
                let mut full = [0u8; MAX_NAME];
                let mut flen = 0usize;
                let mut k = 0;
                while k < target.len() && flen < MAX_NAME {
                    full[flen] = target[k];
                    flen += 1;
                    k += 1;
                }
                if flen + 2 <= MAX_NAME {
                    full[flen] = b':';
                    full[flen + 1] = b':';
                    flen += 2;
                }
                let ms = mname.slice();
                k = 0;
                while k < ms.len() && flen < MAX_NAME {
                    full[flen] = ms[k];
                    flen += 1;
                    k += 1;
                }
                add_unique_name(symbols, count, &full[..flen]);
            }
            skip_item_body(cur, system, input);
            continue;
        }
        if kw.punct(b'{') {
            cur.skip_balanced(system, input, b'{', b'}');
        }
    }
}

fn collect_pub_mods_file(
    system: &mut System,
    src_path: &[u8],
    mods: &mut [NameBuf; MAX_MODS],
    count: &mut usize,
) -> Result<(), Problem> {
    let fd = match system.open(src_path, Access::Read) {
        Ok(f) => f,
        Err(_) => return Err(Problem::new(b"C006", &[b"cannot open ", src_path])),
    };
    let mut input = match Input::new(system, fd, None, 4) {
        Ok(i) => i,
        Err(_) => {
            system.close(fd);
            return Err(Problem::new(b"C006", &[b"cannot read ", src_path]));
        }
    };
    let mut cur = Cursor::new();
    loop {
        let tok = cur.next_tok(system, &mut input);
        if tok.kind == TokKind::Eof {
            break;
        }
        if tok.punct(b'#') {
            if cur.peek_tok(system, &mut input).punct(b'!') {
                let _ = cur.next_tok(system, &mut input);
            }
            if cur.peek_tok(system, &mut input).punct(b'[') {
                let _ = cur.next_tok(system, &mut input);
                cur.skip_balanced(system, &mut input, b'[', b']');
            }
            continue;
        }
        if tok.ident(b"pub") {
            if cur.peek_tok(system, &mut input).punct(b'(') {
                let _ = cur.next_tok(system, &mut input);
                cur.skip_balanced(system, &mut input, b'(', b')');
                continue;
            }
            let next = cur.next_tok(system, &mut input);
            if next.ident(b"mod") {
                let name = cur.next_tok(system, &mut input);
                if name.kind == TokKind::Ident {
                    add_unique_name(mods, count, name.slice());
                }
            }
        } else if tok.punct(b'{') {
            cur.skip_balanced(system, &mut input, b'{', b'}');
        }
    }
    input.finish();
    system.close(fd);
    Ok(())
}

fn collect_public_symbols_file(
    system: &mut System,
    src_path: &[u8],
    symbols: &mut [NameBuf; MAX_SYMBOLS],
    count: &mut usize,
) -> Result<(), Problem> {
    let fd = match system.open(src_path, Access::Read) {
        Ok(f) => f,
        Err(_) => return Err(Problem::new(b"C006", &[b"cannot open source ", src_path])),
    };
    let mut input = match Input::new(system, fd, None, 4) {
        Ok(i) => i,
        Err(_) => {
            system.close(fd);
            return Err(Problem::new(b"C006", &[b"cannot read source ", src_path]));
        }
    };

    let mut cur = Cursor::new();
    loop {
        let tok = cur.next_tok(system, &mut input);
        if tok.kind == TokKind::Eof {
            break;
        }
        if tok.punct(b'#') {
            if cur.peek_tok(system, &mut input).punct(b'!') {
                let _ = cur.next_tok(system, &mut input);
            }
            if cur.peek_tok(system, &mut input).punct(b'[') {
                let _ = cur.next_tok(system, &mut input);
                cur.skip_balanced(system, &mut input, b'[', b']');
            }
            continue;
        }
        let mut vis = Vis::Private;
        let mut kw = tok;
        if kw.ident(b"pub") {
            if cur.peek_tok(system, &mut input).punct(b'(') {
                let _ = cur.next_tok(system, &mut input);
                cur.skip_balanced(system, &mut input, b'(', b')');
                vis = Vis::Restricted;
            } else {
                vis = Vis::Public;
            }
            kw = cur.next_tok(system, &mut input);
        }
        if kw.ident(b"const") && cur.peek_tok(system, &mut input).ident(b"fn") {
            kw = cur.next_tok(system, &mut input);
        }
        if kw.ident(b"unsafe") {
            let p = cur.peek_tok(system, &mut input);
            if p.ident(b"fn") || p.ident(b"impl") {
                kw = cur.next_tok(system, &mut input);
            }
        }
        if kw.ident(b"struct") || kw.ident(b"enum") {
            let name = cur.next_tok(system, &mut input);
            if vis == Vis::Public && name.kind == TokKind::Ident {
                add_unique_name(symbols, count, name.slice());
            }
            skip_item_body(&mut cur, system, &mut input);
            continue;
        }
        if kw.ident(b"fn") {
            let name = cur.next_tok(system, &mut input);
            if vis == Vis::Public && name.kind == TokKind::Ident {
                add_unique_name(symbols, count, name.slice());
            }
            skip_item_body(&mut cur, system, &mut input);
            continue;
        }
        if kw.ident(b"impl") {
            let target = read_impl_target(&mut cur, system, &mut input);
            collect_impl_pub_fns(&mut cur, system, &mut input, target.slice(), symbols, count);
            continue;
        }
        if kw.punct(b'{') {
            cur.skip_balanced(system, &mut input, b'{', b'}');
        }
    }

    input.finish();
    system.close(fd);
    Ok(())
}

fn extract_backtick_symbol(heading: &[u8], out: &mut [u8; MAX_NAME]) -> usize {
    let mut start = 0usize;
    while start < heading.len() && heading[start] != b'`' {
        start += 1;
    }
    if start >= heading.len() {
        return 0;
    }
    start += 1;
    let mut end = start;
    while end < heading.len() && heading[end] != b'`' {
        end += 1;
    }
    if end >= heading.len() || end == start {
        return 0;
    }
    let mut inner = trim_left(&heading[start..end]);
    if starts_with(inner, b"pub ") {
        inner = trim_left(&inner[4..]);
    }
    if starts_with(inner, b"struct ") {
        inner = trim_left(&inner[7..]);
    } else if starts_with(inner, b"enum ") {
        inner = trim_left(&inner[5..]);
    } else if starts_with(inner, b"fn ") {
        inner = trim_left(&inner[3..]);
    }
    let mut n = 0usize;
    while n < inner.len() && n < MAX_NAME {
        let b = inner[n];
        if b == b'(' || b == b'<' || b == b' ' || b == b'\t' {
            break;
        }
        out[n] = b;
        n += 1;
    }
    n
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn has_heading(headings: &[HeadingEntry], sym: &[u8]) -> bool {
    let mut i = 0;
    while i < headings.len() {
        if headings[i].name.slice() == sym {
            return true;
        }
        i += 1;
    }
    false
}

fn has_symbol(symbols: &[NameBuf], name: &[u8]) -> bool {
    let mut i = 0;
    while i < symbols.len() {
        if symbols[i].slice() == name {
            return true;
        }
        i += 1;
    }
    false
}

fn is_ident_continue(c: u8) -> bool {
    c == b'_' || c.is_ascii_alphanumeric()
}

fn is_ident_start(c: u8) -> bool {
    c == b'_' || c.is_ascii_alphabetic()
}

fn is_ws(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\n' || c == b'\r'
}

fn join_parts(parts: &[&[u8]], out: &mut [u8; MAX_PATH]) -> usize {
    let mut n = 0usize;
    let mut k = 0;
    while k < parts.len() {
        let p = parts[k];
        let mut i = 0;
        while i < p.len() && n < MAX_PATH {
            out[n] = p[i];
            n += 1;
            i += 1;
        }
        k += 1;
    }
    n
}

fn mirrored_doc_path(src_path: &[u8], docs_root: &[u8], out: &mut [u8; MAX_PATH]) -> usize {
    let base_root = if !docs_root.is_empty() && docs_root[docs_root.len() - 1] == b'/' {
        &docs_root[..docs_root.len() - 1]
    } else {
        docs_root
    };
    let needle = b"crates/";
    if let Some(pos) = find_bytes(src_path, needle) {
        let after_crates = &src_path[pos + needle.len()..];
        if let Some(src_pos) = find_bytes(after_crates, b"/src/") {
            let crate_name = &after_crates[..src_pos];
            let rel_rs = &after_crates[src_pos + 5..];
            let rel_stem = if rel_rs.len() >= 3 && &rel_rs[rel_rs.len() - 3..] == b".rs" {
                &rel_rs[..rel_rs.len() - 3]
            } else {
                rel_rs
            };
            return join_parts(&[base_root, b"/", crate_name, b"/", rel_stem, b".md"], out);
        }
    }
    let mut start = 0;
    let mut i = 0;
    while i < src_path.len() {
        if src_path[i] == b'/' {
            start = i + 1;
        }
        i += 1;
    }
    let base = &src_path[start..];
    let stem = if base.len() >= 3 && &base[base.len() - 3..] == b".rs" {
        &base[..base.len() - 3]
    } else {
        base
    };
    join_parts(&[base_root, b"/", stem, b".md"], out)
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

fn skip_item_body(cur: &mut Cursor, system: &mut System, input: &mut Input) {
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

fn trim_left(s: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < s.len() && (s[i] == b' ' || s[i] == b'\t') {
        i += 1;
    }
    &s[i..]
}
