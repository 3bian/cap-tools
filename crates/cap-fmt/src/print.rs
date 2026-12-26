// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::atom::Atom;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::region;
use cap_common::system::system::System;
use cap_common::window::arena::{Arena, NO_REGION};

const BUFFER: usize = 65536;
const PENDING: usize = 4096;
const WIDTH: usize = 96;
const MIN_WRAP_CONTENT: usize = 40;
const NO_IDX: u32 = u32::MAX;
const MAX_PARSE_DEPTH: usize = 512;

struct Buf {
    handle: u32,
    len: usize,
    cap: usize,
}

impl Buf {
    fn new(initial: usize) -> Option<Buf> {
        let cap = if initial < 4096 { 4096 } else { initial };
        let handle = region::create(cap)?;
        Some(Buf {
            handle,
            len: 0,
            cap,
        })
    }

    fn free(&mut self) {
        if self.handle != NO_REGION {
            region::free(self.handle);
            self.handle = NO_REGION;
            self.len = 0;
            self.cap = 0;
        }
    }

    fn clear(&mut self) {
        self.len = 0;
    }

    fn len(&self) -> usize {
        self.len
    }

    fn byte(&self, at: usize) -> u8 {
        region::byte(self.handle, at)
    }

    fn reserve(&mut self, add: usize) -> bool {
        let need = match self.len.checked_add(add) {
            Some(n) => n,
            None => return false,
        };
        if need <= self.cap {
            return true;
        }
        let mut next = self.cap;
        while next < need {
            next = match next.checked_mul(2) {
                Some(v) => v,
                None => return false,
            };
        }
        if !region::grow(self.handle, next) {
            return false;
        }
        self.cap = next;
        true
    }

    fn push(&mut self, b: u8) -> bool {
        if !self.reserve(1) {
            return false;
        }
        region::set_byte(self.handle, self.len, b);
        self.len += 1;
        true
    }

    fn extend(&mut self, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return true;
        }
        if !self.reserve(bytes.len()) {
            return false;
        }
        region::write(self.handle, self.len, bytes);
        self.len += bytes.len();
        true
    }

    fn extend_from(&mut self, src: &Buf, start: usize, end: usize) -> bool {
        if start >= end || end > src.len {
            return true;
        }
        let mut pos = start;
        let mut chunk = [0u8; 4096];
        while pos < end {
            let take = if end - pos < chunk.len() {
                end - pos
            } else {
                chunk.len()
            };
            let n = region::read(src.handle, pos, &mut chunk[..take]);
            if n == 0 {
                return false;
            }
            if !self.extend(&chunk[..n]) {
                return false;
            }
            pos += n;
        }
        true
    }

    fn starts_with_at(&self, at: usize, prefix: &[u8]) -> bool {
        if at + prefix.len() > self.len {
            return false;
        }
        let mut i = 0;
        while i < prefix.len() {
            if self.byte(at + i) != prefix[i] {
                return false;
            }
            i += 1;
        }
        true
    }

    fn eq_range(&self, a_start: usize, a_end: usize, b_start: usize, b_end: usize) -> bool {
        let a_len = a_end - a_start;
        let b_len = b_end - b_start;
        if a_len != b_len {
            return false;
        }
        let mut i = 0;
        while i < a_len {
            if self.byte(a_start + i) != self.byte(b_start + i) {
                return false;
            }
            i += 1;
        }
        true
    }

    fn equal_to(&self, other: &Buf) -> bool {
        if self.len != other.len {
            return false;
        }
        let mut pos = 0;
        let mut a = [0u8; 4096];
        let mut b = [0u8; 4096];
        while pos < self.len {
            let take = if self.len - pos < a.len() {
                self.len - pos
            } else {
                a.len()
            };
            region::read(self.handle, pos, &mut a[..take]);
            region::read(other.handle, pos, &mut b[..take]);
            if a[..take] != b[..take] {
                return false;
            }
            pos += take;
        }
        true
    }

    fn read_file(system: &mut System, input: File) -> Option<Buf> {
        let mut buf = Buf::new(BUFFER)?;
        let mut chunk = [0u8; BUFFER];
        loop {
            let n = match system.read(input, &mut chunk) {
                Ok(n) => n,
                Err(_) => {
                    buf.free();
                    return None;
                }
            };
            if n == 0 {
                break;
            }
            if !buf.extend(&chunk[..n]) {
                buf.free();
                return None;
            }
        }
        Some(buf)
    }

    fn write_file(&self, system: &mut System, file: File) -> bool {
        let mut pos = 0;
        let mut chunk = [0u8; BUFFER];
        while pos < self.len {
            let take = if self.len - pos < chunk.len() {
                self.len - pos
            } else {
                chunk.len()
            };
            let n = region::read(self.handle, pos, &mut chunk[..take]);
            if n == 0 || system.write(file, &chunk[..n]).is_err() {
                return false;
            }
            pos += n;
        }
        true
    }
}

#[derive(Clone, Copy)]
struct ScanState {
    depth: usize,
    string: bool,
    escape: bool,
    block: usize,
    previous: u8,
    literal: bool,
}

impl ScanState {
    fn new() -> ScanState {
        ScanState {
            depth: 0,
            string: false,
            escape: false,
            block: 0,
            previous: 0,
            literal: false,
        }
    }

    fn in_verbatim(&self) -> bool {
        self.string || self.block > 0
    }
}

struct BaseLayout {
    depth: usize,
    string: bool,
    escape: bool,
    comment: bool,
    block: usize,
    start: bool,
    newlines: usize,
    pending: [u8; PENDING],
    pending_length: usize,
    started: bool,
    previous: u8,
    literal: bool,
    failed: bool,
}

impl BaseLayout {
    fn new() -> BaseLayout {
        BaseLayout {
            depth: 0,
            string: false,
            escape: false,
            comment: false,
            block: 0,
            start: true,
            newlines: 0,
            pending: [0; PENDING],
            pending_length: 0,
            started: false,
            previous: 0,
            literal: false,
            failed: false,
        }
    }

    fn put(&mut self, dst: &mut Buf, b: u8) {
        if !dst.push(b) {
            self.failed = true;
        }
    }

    fn release(&mut self, dst: &mut Buf) {
        if self.pending_length > 0 {
            if !dst.extend(&self.pending[..self.pending_length]) {
                self.failed = true;
            }
            self.pending_length = 0;
        }
    }

    fn hold(&mut self, dst: &mut Buf, b: u8) {
        if self.pending_length == PENDING {
            self.release(dst);
        }
        self.pending[self.pending_length] = b;
        self.pending_length += 1;
    }

    fn token(&mut self, dst: &mut Buf, closing: bool) {
        if !self.start {
            self.release(dst);
            return;
        }
        if self.started {
            let mut n = if self.newlines > 2 { 2 } else { self.newlines };
            while n > 0 {
                self.put(dst, b'\n');
                n -= 1;
            }
        }
        let mut level = self.depth;
        if closing && level > 0 {
            level -= 1;
        }
        let mut i = 0;
        while i < 2 * level {
            self.put(dst, b' ');
            i += 1;
        }
        self.start = false;
        self.started = true;
        self.newlines = 0;
        self.pending_length = 0;
    }

    fn line_end(&mut self) {
        self.pending_length = 0;
        if self.start {
            self.newlines += 1;
        } else {
            self.newlines = 1;
        }
        self.start = true;
        self.comment = false;
        self.previous = 0;
    }

    fn byte(&mut self, dst: &mut Buf, b: u8) {
        if self.string {
            self.put(dst, b);
            if self.escape {
                self.escape = false;
            } else if b == b'\\' {
                self.escape = true;
            } else if b == b'"' {
                self.string = false;
            }
            return;
        }
        if self.block > 0 {
            self.put(dst, b);
            if self.previous == b'|' && b == b'#' {
                self.block -= 1;
                self.previous = 0;
            } else if self.previous == b'#' && b == b'|' {
                self.block += 1;
                self.previous = 0;
            } else {
                self.previous = b;
            }
            return;
        }
        if self.literal {
            self.literal = false;
            self.token(dst, false);
            self.put(dst, b);
            self.previous = 0;
            return;
        }
        if b == b'\n' {
            self.line_end();
            return;
        }
        if b == b' ' || b == b'\t' || b == b'\r' {
            if !self.start {
                self.hold(dst, b);
            }
            return;
        }
        if self.comment {
            self.release(dst);
            self.put(dst, b);
            return;
        }
        let closing = b == b')' || b == b']' || b == b'}';
        self.token(dst, closing);
        self.put(dst, b);
        if b == b'(' || b == b'[' || b == b'{' {
            self.depth += 1;
        } else if closing {
            if self.depth > 0 {
                self.depth -= 1;
            }
        } else if b == b'"' {
            self.string = true;
        } else if b == b';' && self.previous != b'#' {
            self.comment = true;
        } else if self.previous == b'#' && b == b'|' {
            self.block = 1;
            self.previous = 0;
            return;
        } else if b == b'\\' {
            self.literal = true;
        }
        self.previous = b;
    }

    fn run(&mut self, src: &Buf, dst: &mut Buf) -> bool {
        let mut i = 0;
        let len = src.len();
        while i < len && !self.failed {
            self.byte(dst, src.byte(i));
            i += 1;
        }
        if self.string || self.block > 0 {
            self.release(dst);
        }
        if self.started {
            self.put(dst, b'\n');
        }
        !self.failed
    }
}

fn scan_line_state(src: &Buf, start: usize, end: usize, state: &mut ScanState) -> usize {
    let mut i = start;
    let mut last_token_end = start;
    let mut comment = false;
    while i < end {
        let b = src.byte(i);
        if state.string {
            if state.escape {
                state.escape = false;
            } else if b == b'\\' {
                state.escape = true;
            } else if b == b'"' {
                state.string = false;
            }
            last_token_end = i + 1;
            i += 1;
            continue;
        }
        if state.block > 0 {
            if state.previous == b'|' && b == b'#' {
                state.block -= 1;
                state.previous = 0;
            } else if state.previous == b'#' && b == b'|' {
                state.block += 1;
                state.previous = 0;
            } else {
                state.previous = b;
            }
            last_token_end = i + 1;
            i += 1;
            continue;
        }
        if state.literal {
            state.literal = false;
            state.previous = 0;
            last_token_end = i + 1;
            i += 1;
            continue;
        }
        if comment {
            i += 1;
            continue;
        }
        if b == b' ' || b == b'\t' || b == b'\r' {
            i += 1;
            continue;
        }
        if b == b';' && state.previous != b'#' {
            comment = true;
            state.previous = 0;
            i += 1;
            continue;
        }
        if b == b'(' || b == b'[' || b == b'{' {
            state.depth += 1;
            state.previous = b;
        } else if b == b')' || b == b']' || b == b'}' {
            if state.depth > 0 {
                state.depth -= 1;
            }
            state.previous = b;
        } else if b == b'"' {
            state.string = true;
            state.previous = b;
        } else if state.previous == b'#' && b == b'|' {
            state.block = 1;
            state.previous = 0;
        } else if b == b'\\' {
            state.literal = true;
            state.previous = b;
        } else {
            state.previous = b;
        }
        last_token_end = i + 1;
        i += 1;
    }
    if !state.in_verbatim() {
        state.previous = 0;
    }
    last_token_end
}

#[derive(Clone, Copy)]
struct BreakPoint {
    prefix_end: usize,
    next_start: usize,
    col_after_prefix: usize,
    depth: usize,
}

fn is_closer(b: u8) -> bool {
    b == b')' || b == b']' || b == b'}'
}

fn skip_spaces_on_line(src: &Buf, mut i: usize, end: usize) -> usize {
    while i < end {
        let b = src.byte(i);
        if b != b' ' && b != b'\t' {
            break;
        }
        i += 1;
    }
    i
}

fn is_hash_type_tag(src: &Buf, start: usize, end: usize) -> bool {
    if end <= start + 1 || end - start > 8 || src.byte(start) != b'#' {
        return false;
    }
    let mut tag = [0u8; 8];
    let len = end - start - 1;
    let mut i = 0;
    while i < len {
        tag[i] = src.byte(start + 1 + i);
        i += 1;
    }
    Atom::is_type_tag(&tag[..len])
}

fn choose_break(
    src: &Buf,
    content_start: usize,
    code_end: usize,
    indent: usize,
    start_depth: usize,
) -> Option<BreakPoint> {
    let mut min_depth = usize::MAX;
    let mut has_comma_at_min = false;
    let mut pass = 0;
    let mut best_fit: Option<BreakPoint> = None;
    let mut first_over: Option<BreakPoint> = None;

    while pass < 2 {
        let mut i = content_start;
        let mut d = start_depth;
        let mut in_str = false;
        let mut esc = false;
        let mut blk = 0usize;
        let mut prev = 0u8;
        let mut lit = false;
        let mut has_token = false;
        let mut tok_start = content_start;
        let mut in_tok = false;
        let mut last_token_end = content_start;
        let mut no_break_after = true;

        while i < code_end {
            let b = src.byte(i);
            if in_str {
                if esc {
                    esc = false;
                } else if b == b'\\' {
                    esc = true;
                } else if b == b'"' {
                    in_str = false;
                    no_break_after = false;
                }
                has_token = true;
                last_token_end = i + 1;
                i += 1;
                continue;
            }
            if blk > 0 {
                if prev == b'|' && b == b'#' {
                    blk -= 1;
                    prev = 0;
                    if blk == 0 {
                        no_break_after = false;
                    }
                } else if prev == b'#' && b == b'|' {
                    blk += 1;
                    prev = 0;
                } else {
                    prev = b;
                }
                has_token = true;
                last_token_end = i + 1;
                i += 1;
                continue;
            }
            if lit {
                lit = false;
                prev = 0;
                has_token = true;
                last_token_end = i + 1;
                no_break_after = false;
                i += 1;
                continue;
            }
            if b == b',' {
                in_tok = false;
                if has_token {
                    let next_start = skip_spaces_on_line(src, i + 1, code_end);
                    if next_start < code_end {
                        let nb = src.byte(next_start);
                        if !is_closer(nb) && nb != b';' && nb != b',' {
                            let bp = BreakPoint {
                                prefix_end: i + 1,
                                next_start,
                                col_after_prefix: indent + (i + 1 - content_start),
                                depth: d,
                            };
                            if pass == 0 {
                                if bp.depth < min_depth {
                                    min_depth = bp.depth;
                                    has_comma_at_min = true;
                                } else if bp.depth == min_depth {
                                    has_comma_at_min = true;
                                }
                            } else if bp.depth == min_depth {
                                if bp.col_after_prefix <= WIDTH {
                                    best_fit = Some(bp);
                                } else if first_over.is_none() {
                                    first_over = Some(bp);
                                }
                            }
                        }
                    }
                }
                no_break_after = true;
                prev = b;
                last_token_end = i + 1;
                i += 1;
                continue;
            }
            if b == b' ' || b == b'\t' {
                let after_tag = in_tok && is_hash_type_tag(src, tok_start, last_token_end);
                in_tok = false;
                if has_token && !no_break_after && !after_tag {
                    let next_start = skip_spaces_on_line(src, i + 1, code_end);
                    if next_start < code_end {
                        let nb = src.byte(next_start);
                        if !is_closer(nb) && nb != b';' && nb != b',' {
                            let bp = BreakPoint {
                                prefix_end: last_token_end,
                                next_start,
                                col_after_prefix: indent + (last_token_end - content_start),
                                depth: d,
                            };
                            if pass == 0 {
                                if bp.depth < min_depth {
                                    min_depth = bp.depth;
                                    has_comma_at_min = false;
                                }
                            } else if bp.depth == min_depth && !has_comma_at_min {
                                if bp.col_after_prefix <= WIDTH {
                                    best_fit = Some(bp);
                                } else if first_over.is_none() {
                                    first_over = Some(bp);
                                }
                            }
                        }
                    }
                    i = skip_spaces_on_line(src, i + 1, code_end);
                    prev = b' ';
                    continue;
                }
                i += 1;
                continue;
            }
            if b == b'(' || b == b'[' || b == b'{' {
                d += 1;
                in_tok = false;
                no_break_after = true;
                prev = b;
            } else if is_closer(b) {
                d = d.saturating_sub(1);
                in_tok = false;
                no_break_after = false;
                prev = b;
            } else if b == b'"' {
                in_str = true;
                in_tok = false;
                no_break_after = true;
                prev = b;
            } else if prev == b'#' && b == b'|' {
                blk = 1;
                in_tok = false;
                no_break_after = true;
                prev = 0;
            } else if b == b'\\' {
                lit = true;
                in_tok = false;
                no_break_after = true;
                prev = b;
            } else if (prev == b'#' && (b == b';' || b == b'_'))
                || (prev == b'~' && b == b'@')
                || b == b'\''
                || b == b'`'
                || b == b'~'
                || b == b'^'
            {
                in_tok = false;
                no_break_after = true;
                prev = b;
            } else {
                if !in_tok {
                    tok_start = i;
                    in_tok = true;
                }
                no_break_after = false;
                prev = b;
            }
            has_token = true;
            last_token_end = i + 1;
            i += 1;
        }
        if pass == 0 && min_depth == usize::MAX {
            return None;
        }
        pass += 1;
    }

    if best_fit.is_some() {
        best_fit
    } else {
        first_over
    }
}

fn push_spaces(dst: &mut Buf, count: usize) -> bool {
    let mut i = 0;
    while i < count {
        if !dst.push(b' ') {
            return false;
        }
        i += 1;
    }
    true
}

fn wrap_one_line(
    src: &Buf,
    mut content_start: usize,
    line_end: usize,
    mut indent: usize,
    mut start_depth: usize,
    dst: &mut Buf,
) -> bool {
    loop {
        let mut st = ScanState::new();
        st.depth = start_depth;
        let code_end = scan_line_state(src, content_start, line_end, &mut st);
        let content_len = code_end.saturating_sub(content_start);
        let code_len = indent + content_len;
        if code_len <= WIDTH || content_len <= MIN_WRAP_CONTENT {
            return push_spaces(dst, indent)
                && dst.extend_from(src, content_start, line_end)
                && dst.push(b'\n');
        }
        let bp = match choose_break(src, content_start, code_end, indent, start_depth) {
            Some(bp) => bp,
            None => {
                return push_spaces(dst, indent)
                    && dst.extend_from(src, content_start, line_end)
                    && dst.push(b'\n');
            }
        };
        let left_content_len = bp.prefix_end - content_start;
        if bp.col_after_prefix > WIDTH && left_content_len > MIN_WRAP_CONTENT {
            if !wrap_one_line(src, content_start, bp.prefix_end, indent, start_depth, dst) {
                return false;
            }
        } else if !push_spaces(dst, indent)
            || !dst.extend_from(src, content_start, bp.prefix_end)
            || !dst.push(b'\n')
        {
            return false;
        }
        let next_b = src.byte(bp.next_start);
        let level = if is_closer(next_b) && bp.depth > 0 {
            bp.depth - 1
        } else {
            bp.depth
        };
        content_start = bp.next_start;
        start_depth = bp.depth;
        indent = 2 * level;
    }
}

fn wrap_lines(src: &Buf, dst: &mut Buf) -> bool {
    let mut state = ScanState::new();
    let mut pos = 0;
    let len = src.len();
    while pos < len {
        let line_start = pos;
        let mut line_end = pos;
        while line_end < len && src.byte(line_end) != b'\n' {
            line_end += 1;
        }
        let has_nl = line_end < len;
        pos = if has_nl { line_end + 1 } else { line_end };

        let start_state = state;
        let code_end = scan_line_state(src, line_start, line_end, &mut state);
        if start_state.in_verbatim() || state.in_verbatim() || !has_nl {
            if !dst.extend_from(src, line_start, line_end) {
                return false;
            }
            if has_nl && !dst.push(b'\n') {
                return false;
            }
            continue;
        }
        let mut indent = 0;
        while line_start + indent < line_end && src.byte(line_start + indent) == b' ' {
            indent += 1;
        }
        let code_len = code_end - line_start;
        let content_len = code_len.saturating_sub(indent);
        if code_len <= WIDTH || content_len <= MIN_WRAP_CONTENT {
            if !dst.extend_from(src, line_start, line_end) || !dst.push(b'\n') {
                return false;
            }
            continue;
        }
        if !wrap_one_line(
            src,
            line_start + indent,
            line_end,
            indent,
            start_state.depth,
            dst,
        ) {
            return false;
        }
    }
    true
}

const LINE_BLANK: u32 = 1;
const LINE_TOP_DEF: u32 = 2;
const LINE_ATTACH: u32 = 4;
const LINE_NEEDS_BLANK: u32 = 8;

fn is_keyword_head(src: &Buf, start: usize, end: usize, kw: &[u8]) -> bool {
    let need = 1 + kw.len();
    if end - start < need || src.byte(start) != b'(' {
        return false;
    }
    if !src.starts_with_at(start + 1, kw) {
        return false;
    }
    if end - start == need {
        return true;
    }
    let next = src.byte(start + need);
    next == b' ' || next == b'\t'
}

fn is_top_def_line(src: &Buf, start: usize, end: usize) -> bool {
    is_keyword_head(src, start, end, b"defn")
        || is_keyword_head(src, start, end, b"record")
        || is_keyword_head(src, start, end, b"variant")
        || is_keyword_head(src, start, end, b"enum")
        || is_keyword_head(src, start, end, b"union")
}

fn is_attach_line(src: &Buf, start: usize, end: usize, end_state: ScanState) -> bool {
    if start >= end {
        return false;
    }
    let first = src.byte(start);
    if first == b';' {
        return true;
    }
    if end_state.depth == 0 && !end_state.in_verbatim() {
        if is_keyword_head(src, start, end, b"loc") {
            return true;
        }
        if first == b'^' {
            return true;
        }
        if end - start == 2
            && src.byte(start) == b'#'
            && (src.byte(start + 1) == b';' || src.byte(start + 1) == b'_')
        {
            return true;
        }
    }
    false
}

fn pack_u32_4(a: u32, b: u32, c: u32, d: u32) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a.to_le_bytes());
    out[4..8].copy_from_slice(&b.to_le_bytes());
    out[8..12].copy_from_slice(&c.to_le_bytes());
    out[12..16].copy_from_slice(&d.to_le_bytes());
    out
}

fn unpack_u32(rec: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([rec[off], rec[off + 1], rec[off + 2], rec[off + 3]])
}

fn space_top_level_defs(src: &Buf, dst: &mut Buf) -> bool {
    let mut lines = match Arena::new(16, 256) {
        Some(a) => a,
        None => return false,
    };
    let mut state = ScanState::new();
    let mut pos = 0;
    let len = src.len();
    while pos < len {
        let line_start = pos;
        let mut line_end = pos;
        while line_end < len && src.byte(line_end) != b'\n' {
            line_end += 1;
        }
        let has_nl = line_end < len;
        pos = if has_nl { line_end + 1 } else { line_end };

        let start_state = state;
        let _ = scan_line_state(src, line_start, line_end, &mut state);

        let mut flags = 0u32;
        if !start_state.in_verbatim() {
            if line_start == line_end {
                flags |= LINE_BLANK;
            } else if start_state.depth == 0 {
                if is_top_def_line(src, line_start, line_end) {
                    flags |= LINE_TOP_DEF;
                } else if is_attach_line(src, line_start, line_end, state) {
                    flags |= LINE_ATTACH;
                }
            }
        }
        let rec = pack_u32_4(
            line_start as u32,
            line_end as u32,
            flags,
            if has_nl { 1 } else { 0 },
        );
        if lines.push(&rec).is_none() {
            lines.free();
            return false;
        }
    }

    let count = lines.length();
    let mut i = 0;
    let mut rec = [0u8; 16];
    let mut prev_rec = [0u8; 16];
    while i < count {
        lines.get(i, &mut rec);
        let flags = unpack_u32(&rec, 8);
        if flags & LINE_TOP_DEF != 0 {
            let mut j = i;
            while j > 0 {
                lines.get(j - 1, &mut prev_rec);
                if unpack_u32(&prev_rec, 8) & LINE_ATTACH != 0 {
                    j -= 1;
                } else {
                    break;
                }
            }
            if j > 0 {
                lines.get(j - 1, &mut prev_rec);
                if unpack_u32(&prev_rec, 8) & LINE_BLANK == 0 {
                    lines.get(j, &mut prev_rec);
                    let f = unpack_u32(&prev_rec, 8) | LINE_NEEDS_BLANK;
                    let updated = pack_u32_4(
                        unpack_u32(&prev_rec, 0),
                        unpack_u32(&prev_rec, 4),
                        f,
                        unpack_u32(&prev_rec, 12),
                    );
                    lines.set(j, &updated);
                }
            }
        }
        i += 1;
    }

    let mut ok = true;
    i = 0;
    while i < count && ok {
        lines.get(i, &mut rec);
        let start = unpack_u32(&rec, 0) as usize;
        let end = unpack_u32(&rec, 4) as usize;
        let flags = unpack_u32(&rec, 8);
        let has_nl = unpack_u32(&rec, 12) != 0;
        if flags & LINE_NEEDS_BLANK != 0 {
            ok = dst.push(b'\n');
        }
        if ok {
            ok = dst.extend_from(src, start, end);
        }
        if ok && has_nl {
            ok = dst.push(b'\n');
        }
        i += 1;
    }
    lines.free();
    ok
}

fn format_canonical(src: &Buf, dst: &mut Buf) -> bool {
    let mut s1 = match Buf::new(src.len() + 64) {
        Some(b) => b,
        None => return false,
    };
    let mut s2 = match Buf::new(src.len() + 64) {
        Some(b) => b,
        None => {
            s1.free();
            return false;
        }
    };
    let mut base = BaseLayout::new();
    let ok = base.run(src, &mut s1) && wrap_lines(&s1, &mut s2) && space_top_level_defs(&s2, dst);
    s1.free();
    s2.free();
    ok
}

const NODE_LIST: u32 = 0;
const NODE_ATOM: u32 = 1;
const NODE_PREFIX: u32 = 2;
const NODE_META: u32 = 3;
const NODE_COMMENT: u32 = 4;

const NODE_SIZE: usize = 28;

#[derive(Clone, Copy)]
struct CstNode {
    kind: u32,
    bracket: u32,
    start: u32,
    end: u32,
    first_child: u32,
    next_sibling: u32,
    child_count: u32,
}

impl CstNode {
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
}

fn get_node(arena: &Arena, idx: u32) -> CstNode {
    let mut rec = [0u8; NODE_SIZE];
    arena.get(idx as usize, &mut rec);
    CstNode::decode(&rec)
}

fn set_node(arena: &mut Arena, idx: u32, node: CstNode) {
    let rec = node.encode();
    arena.set(idx as usize, &rec);
}

fn push_node(arena: &mut Arena, node: CstNode) -> Option<u32> {
    let rec = node.encode();
    let idx = arena.push(&rec)?;
    Some(idx as u32)
}

fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == b','
}

fn is_delim(b: u8) -> bool {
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

struct Parser<'a> {
    src: &'a Buf,
    pos: usize,
    len: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a Buf) -> Parser<'a> {
        Parser {
            src,
            pos: 0,
            len: src.len(),
            depth: 0,
        }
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

    fn parse_all(&mut self, arena: &mut Arena) -> Option<u32> {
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
}

fn atom_eq(src: &Buf, node: CstNode, word: &[u8]) -> bool {
    if node.kind != NODE_ATOM {
        return false;
    }
    let start = node.start as usize;
    let end = node.end as usize;
    end - start == word.len() && src.starts_with_at(start, word)
}

fn next_non_comment(arena: &Arena, mut idx: u32) -> u32 {
    while idx != NO_IDX {
        let n = get_node(arena, idx);
        if n.kind != NODE_COMMENT {
            return idx;
        }
        idx = n.next_sibling;
    }
    NO_IDX
}

fn paren_head(src: &Buf, arena: &Arena, idx: u32, word: &[u8]) -> bool {
    if idx == NO_IDX {
        return false;
    }
    let n = get_node(arena, idx);
    if n.kind != NODE_LIST || n.bracket != b'(' as u32 {
        return false;
    }
    let h = next_non_comment(arena, n.first_child);
    if h == NO_IDX {
        return false;
    }
    atom_eq(src, get_node(arena, h), word)
}

fn is_loc_form(src: &Buf, arena: &Arena, idx: u32) -> bool {
    paren_head(src, arena, idx, b"loc")
}

fn is_empty_begin(src: &Buf, arena: &Arena, idx: u32) -> bool {
    if !paren_head(src, arena, idx, b"begin") {
        return false;
    }
    let n = get_node(arena, idx);
    let h = next_non_comment(arena, n.first_child);
    let after_h = get_node(arena, h).next_sibling;
    after_h == NO_IDX && n.first_child == h
}

fn same_loc(src: &Buf, arena: &Arena, a_idx: u32, b_idx: u32) -> bool {
    let mut a = next_non_comment(arena, get_node(arena, a_idx).first_child);
    let mut b = next_non_comment(arena, get_node(arena, b_idx).first_child);
    while a != NO_IDX && b != NO_IDX {
        let na = get_node(arena, a);
        let nb = get_node(arena, b);
        if !src.eq_range(
            na.start as usize,
            na.end as usize,
            nb.start as usize,
            nb.end as usize,
        ) {
            return false;
        }
        a = next_non_comment(arena, na.next_sibling);
        b = next_non_comment(arena, nb.next_sibling);
    }
    a == NO_IDX && b == NO_IDX
}

fn is_valid_binding_vec(arena: &Arena, idx: u32) -> bool {
    if idx == NO_IDX {
        return false;
    }
    let n = get_node(arena, idx);
    if n.kind != NODE_LIST || n.bracket != b'[' as u32 {
        return false;
    }
    if n.child_count == 0 || (n.child_count & 1) != 0 {
        return false;
    }
    let mut c = n.first_child;
    while c != NO_IDX {
        let cn = get_node(arena, c);
        if cn.kind == NODE_COMMENT {
            return false;
        }
        c = cn.next_sibling;
    }
    true
}

fn unwrap_single_begin(src: &Buf, arena: &Arena, mut idx: u32) -> u32 {
    loop {
        if !paren_head(src, arena, idx, b"begin") {
            return idx;
        }
        let n = get_node(arena, idx);
        let h = n.first_child;
        if h == NO_IDX || get_node(arena, h).kind == NODE_COMMENT {
            return idx;
        }
        let c1 = get_node(arena, h).next_sibling;
        if c1 == NO_IDX || get_node(arena, c1).kind == NODE_COMMENT {
            return idx;
        }
        if get_node(arena, c1).next_sibling != NO_IDX {
            return idx;
        }
        if is_loc_form(src, arena, c1) {
            return idx;
        }
        idx = c1;
    }
}

fn find_nested_let(src: &Buf, arena: &Arena, body_start: u32) -> Option<(u32, u32, u32)> {
    let mut at = body_start;
    let mut last_loc = NO_IDX;
    while at != NO_IDX {
        let n = get_node(arena, at);
        if n.kind == NODE_COMMENT {
            return None;
        }
        if is_loc_form(src, arena, at) {
            last_loc = at;
            at = n.next_sibling;
            continue;
        }
        if n.next_sibling != NO_IDX {
            return None;
        }
        let inner = unwrap_single_begin(src, arena, at);
        if !paren_head(src, arena, inner, b"let") {
            return None;
        }
        let in_node = get_node(arena, inner);
        let h = in_node.first_child;
        if h == NO_IDX || get_node(arena, h).kind == NODE_COMMENT {
            return None;
        }
        let bvec = get_node(arena, h).next_sibling;
        if bvec == NO_IDX || get_node(arena, bvec).kind == NODE_COMMENT {
            return None;
        }
        if !is_valid_binding_vec(arena, bvec) {
            return None;
        }
        let inner_body = get_node(arena, bvec).next_sibling;
        return Some((last_loc, bvec, inner_body));
    }
    None
}

fn first_is_loc(src: &Buf, arena: &Arena, first: u32) -> bool {
    let c = next_non_comment(arena, first);
    c != NO_IDX && is_loc_form(src, arena, c)
}

fn emit_binding_pairs(
    src: &Buf,
    arena: &Arena,
    bvec_idx: u32,
    first_group: bool,
    dst: &mut Buf,
) -> bool {
    let bvec = get_node(arena, bvec_idx);
    let mut at = bvec.first_child;
    let mut pair = 0usize;
    while at != NO_IDX {
        let val = get_node(arena, at).next_sibling;
        if val == NO_IDX {
            break;
        }
        if !(first_group && pair == 0) && !dst.extend(b",\n") {
            return false;
        }
        if !emit_node(src, arena, at, false, dst)
            || !dst.push(b' ')
            || !emit_node(src, arena, val, false, dst)
        {
            return false;
        }
        at = get_node(arena, val).next_sibling;
        pair += 1;
    }
    true
}

struct BodyPlan {
    tail_begin_start: u32,
    last_real_idx: u32,
    kept_non_comment: usize,
    only_non_comment: u32,
}

fn plan_body(src: &Buf, arena: &Arena, first: u32, strip_tail_begin: bool) -> BodyPlan {
    let mut has_real = false;
    let mut tail_begin_start = NO_IDX;
    let mut last_real_idx = NO_IDX;
    if strip_tail_begin {
        let mut at = first;
        while at != NO_IDX {
            let n = get_node(arena, at);
            if n.kind != NODE_COMMENT && !is_loc_form(src, arena, at) {
                if is_empty_begin(src, arena, at) {
                    if has_real {
                        if tail_begin_start == NO_IDX {
                            tail_begin_start = at;
                        }
                    } else {
                        has_real = true;
                        tail_begin_start = NO_IDX;
                        last_real_idx = at;
                    }
                } else {
                    has_real = true;
                    tail_begin_start = NO_IDX;
                    last_real_idx = at;
                }
            }
            at = n.next_sibling;
        }
    }

    let mut kept_non_comment = 0usize;
    let mut only_non_comment = NO_IDX;
    let mut prev_loc = NO_IDX;
    let mut past_tail = false;
    let mut at = first;
    while at != NO_IDX {
        let n = get_node(arena, at);
        if strip_tail_begin && tail_begin_start != NO_IDX {
            if at == tail_begin_start {
                past_tail = true;
            }
            if past_tail && is_empty_begin(src, arena, at) {
                at = n.next_sibling;
                continue;
            }
        }
        if n.kind == NODE_COMMENT {
            prev_loc = NO_IDX;
        } else if is_loc_form(src, arena, at) {
            if prev_loc != NO_IDX && same_loc(src, arena, prev_loc, at) {
                at = n.next_sibling;
                continue;
            }
            prev_loc = at;
            kept_non_comment += 1;
            only_non_comment = at;
        } else {
            prev_loc = NO_IDX;
            kept_non_comment += 1;
            only_non_comment = at;
        }
        at = n.next_sibling;
    }

    BodyPlan {
        tail_begin_start,
        last_real_idx,
        kept_non_comment,
        only_non_comment,
    }
}

fn emit_body_seq(
    src: &Buf,
    arena: &Arena,
    first: u32,
    prev_anchor_idx: u32,
    strip_tail_begin: bool,
    force_leading_nl: bool,
    dst: &mut Buf,
) -> bool {
    let plan = plan_body(src, arena, first, strip_tail_begin);
    let mut prev_loc = NO_IDX;
    let mut prev_emitted = prev_anchor_idx;
    let mut past_tail = false;
    let mut at = first;
    let mut first_emitted = true;

    while at != NO_IDX {
        let n = get_node(arena, at);
        if strip_tail_begin && plan.tail_begin_start != NO_IDX {
            if at == plan.tail_begin_start {
                past_tail = true;
            }
            if past_tail && is_empty_begin(src, arena, at) {
                at = n.next_sibling;
                continue;
            }
        }
        if n.kind != NODE_COMMENT && is_loc_form(src, arena, at) {
            if prev_loc != NO_IDX && same_loc(src, arena, prev_loc, at) {
                at = n.next_sibling;
                continue;
            }
            prev_loc = at;
        } else {
            prev_loc = NO_IDX;
        }

        if first_emitted {
            if force_leading_nl {
            } else if prev_emitted != NO_IDX {
                let prev_n = get_node(arena, prev_emitted);
                if prev_n.next_sibling == at {
                    if !dst.extend_from(src, prev_n.end as usize, n.start as usize) {
                        return false;
                    }
                } else if !dst.push(b'\n') {
                    return false;
                }
            }
            first_emitted = false;
        } else {
            let prev_n = get_node(arena, prev_emitted);
            if prev_n.next_sibling == at {
                if !dst.extend_from(src, prev_n.end as usize, n.start as usize) {
                    return false;
                }
            } else if !dst.push(b'\n') {
                return false;
            }
        }

        let child_strip =
            strip_tail_begin && plan.tail_begin_start == NO_IDX && at == plan.last_real_idx;
        if !emit_node(src, arena, at, child_strip, dst) {
            return false;
        }
        prev_emitted = at;
        at = n.next_sibling;
    }
    true
}

fn emit_node(src: &Buf, arena: &Arena, idx: u32, strip_tail_begin: bool, dst: &mut Buf) -> bool {
    let n = get_node(arena, idx);
    if n.kind == NODE_ATOM || n.kind == NODE_COMMENT || n.kind == NODE_PREFIX {
        return dst.extend_from(src, n.start as usize, n.end as usize);
    }
    if n.kind == NODE_META {
        let meta = n.first_child;
        let target = get_node(arena, meta).next_sibling;
        let mn = get_node(arena, meta);
        return dst.push(b'^')
            && dst.extend_from(src, mn.start as usize, mn.end as usize)
            && dst.push(b' ')
            && emit_node(src, arena, target, strip_tail_begin, dst);
    }
    let open = n.bracket as u8;
    let close = if open == b'(' {
        b')'
    } else if open == b'[' {
        b']'
    } else {
        b'}'
    };
    if open != b'(' {
        if !dst.push(open) {
            return false;
        }
        let mut at = n.first_child;
        let mut prev = NO_IDX;
        while at != NO_IDX {
            let cn = get_node(arena, at);
            if prev != NO_IDX {
                let pn = get_node(arena, prev);
                if !dst.extend_from(src, pn.end as usize, cn.start as usize) {
                    return false;
                }
            }
            if !emit_node(src, arena, at, false, dst) {
                return false;
            }
            prev = at;
            at = cn.next_sibling;
        }
        return dst.push(close);
    }

    let head = next_non_comment(arena, n.first_child);
    if head == NO_IDX {
        return dst.extend_from(src, n.start as usize, n.end as usize);
    }
    let head_node = get_node(arena, head);

    if atom_eq(src, head_node, b"begin") {
        let after_head = head_node.next_sibling;
        let plan = plan_body(src, arena, after_head, strip_tail_begin);
        if plan.kept_non_comment == 1
            && plan.only_non_comment != NO_IDX
            && !is_loc_form(src, arena, plan.only_non_comment)
        {
            let mut c = n.first_child;
            while c != NO_IDX {
                let cn = get_node(arena, c);
                if cn.kind == NODE_COMMENT
                    && (!dst.extend_from(src, cn.start as usize, cn.end as usize)
                        || !dst.push(b'\n'))
                {
                    return false;
                }
                c = cn.next_sibling;
            }
            return emit_node(src, arena, plan.only_non_comment, strip_tail_begin, dst);
        }
        if !dst.push(b'(') {
            return false;
        }
        let mut c = n.first_child;
        let mut prev = NO_IDX;
        while c != NO_IDX {
            let cn = get_node(arena, c);
            if prev != NO_IDX {
                let pn = get_node(arena, prev);
                if !dst.extend_from(src, pn.end as usize, cn.start as usize) {
                    return false;
                }
            }
            if !emit_node(src, arena, c, false, dst) {
                return false;
            }
            prev = c;
            if c == head {
                break;
            }
            c = cn.next_sibling;
        }
        if !emit_body_seq(src, arena, after_head, head, strip_tail_begin, false, dst) {
            return false;
        }
        return dst.push(b')');
    }

    if atom_eq(src, head_node, b"defn") {
        let name = next_non_comment(arena, head_node.next_sibling);
        let mut after_ret = NO_IDX;
        let mut ret_idx = NO_IDX;
        if name != NO_IDX {
            let c2 = next_non_comment(arena, get_node(arena, name).next_sibling);
            if c2 != NO_IDX {
                let c2n = get_node(arena, c2);
                let params = if c2n.kind == NODE_LIST && c2n.bracket == b'{' as u32 {
                    next_non_comment(arena, c2n.next_sibling)
                } else {
                    c2
                };
                if params != NO_IDX {
                    ret_idx = next_non_comment(arena, get_node(arena, params).next_sibling);
                    if ret_idx != NO_IDX {
                        after_ret = get_node(arena, ret_idx).next_sibling;
                    }
                }
            }
        }
        if ret_idx != NO_IDX && after_ret != NO_IDX {
            if !dst.push(b'(') {
                return false;
            }
            let mut c = n.first_child;
            let mut prev = NO_IDX;
            while c != NO_IDX {
                let cn = get_node(arena, c);
                if prev != NO_IDX {
                    let pn = get_node(arena, prev);
                    if !dst.extend_from(src, pn.end as usize, cn.start as usize) {
                        return false;
                    }
                }
                if !emit_node(src, arena, c, false, dst) {
                    return false;
                }
                prev = c;
                if c == ret_idx {
                    break;
                }
                c = cn.next_sibling;
            }
            if !emit_body_seq(src, arena, after_ret, ret_idx, true, false, dst) {
                return false;
            }
            return dst.push(b')');
        }
    }

    if atom_eq(src, head_node, b"let") && n.first_child == head {
        let bvec = head_node.next_sibling;
        if bvec != NO_IDX && is_valid_binding_vec(arena, bvec) {
            let after_bvec = get_node(arena, bvec).next_sibling;
            if find_nested_let(src, arena, after_bvec).is_some() {
                if !dst.extend(b"(let [") || !emit_binding_pairs(src, arena, bvec, true, dst) {
                    return false;
                }
                let mut cur_after = after_bvec;
                let mut last_loc = NO_IDX;
                while let Some((intervening_loc, inner_b, inner_after)) =
                    find_nested_let(src, arena, cur_after)
                {
                    if intervening_loc != NO_IDX {
                        last_loc = intervening_loc;
                    }
                    if !emit_binding_pairs(src, arena, inner_b, false, dst) {
                        return false;
                    }
                    cur_after = inner_after;
                }
                if !dst.extend(b"]\n") {
                    return false;
                }
                if last_loc != NO_IDX
                    && !first_is_loc(src, arena, cur_after)
                    && (!emit_node(src, arena, last_loc, false, dst) || !dst.push(b'\n'))
                {
                    return false;
                }
                if !emit_body_seq(src, arena, cur_after, NO_IDX, strip_tail_begin, true, dst) {
                    return false;
                }
                return dst.push(b')');
            }
            if !dst.push(b'(') || !emit_node(src, arena, head, false, dst) {
                return false;
            }
            let bn = get_node(arena, bvec);
            if !dst.extend_from(src, head_node.end as usize, bn.start as usize)
                || !emit_node(src, arena, bvec, false, dst)
                || !emit_body_seq(src, arena, after_bvec, bvec, strip_tail_begin, false, dst)
            {
                return false;
            }
            return dst.push(b')');
        }
    }

    if !dst.push(b'(') {
        return false;
    }
    if !emit_body_seq(src, arena, n.first_child, NO_IDX, false, false, dst) {
        return false;
    }
    dst.push(b')')
}

fn pretty_once(src: &Buf, dst: &mut Buf) -> bool {
    let mut arena = match Arena::new(NODE_SIZE, 1024) {
        Some(a) => a,
        None => return false,
    };
    let mut parser = Parser::new(src);
    let root = match parser.parse_all(&mut arena) {
        Some(r) => r,
        None => {
            arena.free();
            return false;
        }
    };
    let ok = emit_body_seq(src, &arena, root, NO_IDX, false, false, dst);
    arena.free();
    ok
}

fn format_pretty(src: &Buf, dst: &mut Buf) -> bool {
    let mut cur = match Buf::new(src.len() + 64) {
        Some(b) => b,
        None => return false,
    };
    let mut next = match Buf::new(src.len() + 64) {
        Some(b) => b,
        None => {
            cur.free();
            return false;
        }
    };
    if !cur.extend_from(src, 0, src.len()) {
        cur.free();
        next.free();
        return false;
    }
    let mut iter = 0;
    while iter < 4 {
        next.clear();
        if !pretty_once(&cur, &mut next) {
            break;
        }
        if next.equal_to(&cur) {
            break;
        }
        cur.clear();
        if !cur.extend_from(&next, 0, next.len()) {
            cur.free();
            next.free();
            return false;
        }
        iter += 1;
    }
    let ok = format_canonical(&cur, dst);
    cur.free();
    next.free();
    ok
}

fn hex_digit_value(b: u8) -> Option<u32> {
    if b.is_ascii_digit() {
        Some((b - b'0') as u32)
    } else if (b'a'..=b'f').contains(&b) {
        Some((b - b'a' + 10) as u32)
    } else if (b'A'..=b'F').contains(&b) {
        Some((b - b'A' + 10) as u32)
    } else {
        None
    }
}

fn push_u4_escape(dst: &mut Buf, v: u32) -> bool {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let bytes = [
        b'\\',
        b'u',
        HEX[((v >> 12) & 0xf) as usize],
        HEX[((v >> 8) & 0xf) as usize],
        HEX[((v >> 4) & 0xf) as usize],
        HEX[(v & 0xf) as usize],
    ];
    dst.extend(&bytes)
}

fn push_utf8_scalar(dst: &mut Buf, c: u32) -> bool {
    let mut out = [0u8; 4];
    let n = if c < 0x80 {
        out[0] = c as u8;
        1
    } else if c < 0x800 {
        out[0] = 0xC0 | (c >> 6) as u8;
        out[1] = 0x80 | (c & 0x3F) as u8;
        2
    } else if c < 0x10000 {
        out[0] = 0xE0 | (c >> 12) as u8;
        out[1] = 0x80 | ((c >> 6) & 0x3F) as u8;
        out[2] = 0x80 | (c & 0x3F) as u8;
        3
    } else {
        out[0] = 0xF0 | (c >> 18) as u8;
        out[1] = 0x80 | ((c >> 12) & 0x3F) as u8;
        out[2] = 0x80 | ((c >> 6) & 0x3F) as u8;
        out[3] = 0x80 | (c & 0x3F) as u8;
        4
    };
    dst.extend(&out[..n])
}

fn emit_base10_no_leading_zeros(dst: &mut Buf, num: &[u8]) -> bool {
    let mut i = 0;
    if i < num.len() && (num[i] == b'+' || num[i] == b'-') {
        if !dst.push(num[i]) {
            return false;
        }
        i += 1;
    }
    let digits = &num[i..];
    let mut start = 0;
    while start + 1 < digits.len() && digits[start] == b'0' {
        start += 1;
    }
    dst.extend(&digits[start..])
}

fn parse_hex_slice(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() {
        return None;
    }
    let mut v: u32 = 0;
    let mut i = 0;
    while i < bytes.len() {
        let d = hex_digit_value(bytes[i])?;
        v = v.checked_mul(16)?.checked_add(d)?;
        if v > 0x10_FFFF {
            return None;
        }
        i += 1;
    }
    if (0xD800..0xE000).contains(&v) {
        return None;
    }
    Some(v)
}

fn emit_clojure_char(dst: &mut Buf, rest: &[u8]) -> bool {
    if rest.len() == 1 {
        let c = rest[0];
        if c == b' ' {
            return dst.extend(b"\\space");
        }
        if c == b'\n' {
            return dst.extend(b"\\newline");
        }
        if c == b'\t' {
            return dst.extend(b"\\tab");
        }
        if c == b'\r' {
            return dst.extend(b"\\return");
        }
        if c < 32 || c == 127 {
            return push_u4_escape(dst, c as u32);
        }
        return dst.push(b'\\') && dst.push(c);
    }
    if rest == b"space" {
        return dst.extend(b"\\space");
    }
    if rest == b"newline" {
        return dst.extend(b"\\newline");
    }
    if rest == b"tab" {
        return dst.extend(b"\\tab");
    }
    if rest == b"return" {
        return dst.extend(b"\\return");
    }
    if rest == b"formfeed" {
        return dst.extend(b"\\formfeed");
    }
    if rest == b"backspace" {
        return dst.extend(b"\\backspace");
    }
    if rest == b"null" {
        return push_u4_escape(dst, 0);
    }
    if rest.len() > 1
        && rest[0] == b'x'
        && let Some(v) = parse_hex_slice(&rest[1..])
        && v <= 0xFFFF
    {
        return push_u4_escape(dst, v);
    }
    dst.push(b'\\') && dst.extend(rest)
}

fn normalize_clojure(src: &Buf, dst: &mut Buf) -> bool {
    let mut i = 0;
    let len = src.len();
    while i < len {
        let b = src.byte(i);
        if b == b';' {
            let start = i;
            while i < len && src.byte(i) != b'\n' {
                i += 1;
            }
            if !dst.extend_from(src, start, i) {
                return false;
            }
            continue;
        }
        if b == b'"' {
            if !dst.push(b'"') {
                return false;
            }
            i += 1;
            while i < len {
                let c = src.byte(i);
                if c == b'"' {
                    if !dst.push(b'"') {
                        return false;
                    }
                    i += 1;
                    break;
                }
                if c == b'\\' && i + 1 < len {
                    let e = src.byte(i + 1);
                    if e == b'a' {
                        if !push_u4_escape(dst, 7) {
                            return false;
                        }
                        i += 2;
                        continue;
                    }
                    if e == b'x' {
                        let mut j = i + 2;
                        let mut hex_buf = [0u8; 16];
                        let mut hn = 0;
                        let mut ok_hex = true;
                        while j < len && src.byte(j) != b';' {
                            let d = src.byte(j);
                            if hex_digit_value(d).is_none() || hn >= hex_buf.len() {
                                ok_hex = false;
                                break;
                            }
                            hex_buf[hn] = d;
                            hn += 1;
                            j += 1;
                        }
                        if ok_hex
                            && j < len
                            && src.byte(j) == b';'
                            && let Some(v) = parse_hex_slice(&hex_buf[..hn])
                        {
                            let emitted = if v <= 0xFFFF {
                                push_u4_escape(dst, v)
                            } else {
                                push_utf8_scalar(dst, v)
                            };
                            if !emitted {
                                return false;
                            }
                            i = j + 1;
                            continue;
                        }
                    }
                    if !dst.push(b'\\') || !dst.push(e) {
                        return false;
                    }
                    i += 2;
                    continue;
                }
                if !dst.push(c) {
                    return false;
                }
                i += 1;
            }
            continue;
        }
        if b == b'#' && i + 1 < len && src.byte(i + 1) == b'|' {
            let body_start = i + 2;
            let mut j = body_start;
            let mut depth = 1usize;
            while j < len && depth > 0 {
                let c = src.byte(j);
                if c == b'#' && j + 1 < len && src.byte(j + 1) == b'|' {
                    depth += 1;
                    j += 2;
                } else if c == b'|' && j + 1 < len && src.byte(j + 1) == b'#' {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            if depth != 0 {
                if !dst.extend(b"#|") {
                    return false;
                }
                i += 2;
                continue;
            }
            let body_end = j - 2;
            let mut p = body_start;
            loop {
                let line_start = p;
                while p < body_end && src.byte(p) != b'\n' {
                    p += 1;
                }
                let mut line_end = p;
                if line_end > line_start && src.byte(line_end - 1) == b'\r' {
                    line_end -= 1;
                }
                if !dst.push(b';') {
                    return false;
                }
                if line_end > line_start {
                    let first = src.byte(line_start);
                    if first != b' ' && first != b'\t' && first != b';' && !dst.push(b' ') {
                        return false;
                    }
                    if !dst.extend_from(src, line_start, line_end) {
                        return false;
                    }
                }
                if p < body_end {
                    if !dst.push(b'\n') {
                        return false;
                    }
                    p += 1;
                } else {
                    break;
                }
            }
            let mut k = j;
            let mut trailing_code = false;
            while k < len && src.byte(k) != b'\n' {
                let c = src.byte(k);
                if c != b' ' && c != b'\t' && c != b'\r' {
                    trailing_code = true;
                    break;
                }
                k += 1;
            }
            if trailing_code && !dst.push(b'\n') {
                return false;
            }
            i = j;
            continue;
        }
        if b == b'#' && i + 1 < len && src.byte(i + 1) == b';' {
            if !dst.extend(b"#_") {
                return false;
            }
            i += 2;
            continue;
        }
        if (b == b'#' && i + 1 < len && src.byte(i + 1) == b'\\') || b == b'\\' {
            let start = i;
            let prefix = if b == b'#' { 2 } else { 1 };
            i += prefix;
            if i >= len {
                if !dst.extend_from(src, start, i) {
                    return false;
                }
                continue;
            }
            let ch = src.byte(i);
            i += 1;
            if !is_delim(ch) {
                while i < len && !is_delim(src.byte(i)) {
                    i += 1;
                }
            }
            let rest_len = i - (start + prefix);
            if rest_len <= 64 {
                let mut rest = [0u8; 64];
                let mut r = 0;
                while r < rest_len {
                    rest[r] = src.byte(start + prefix + r);
                    r += 1;
                }
                if !emit_clojure_char(dst, &rest[..rest_len]) {
                    return false;
                }
            } else if !dst.extend_from(src, start, i) {
                return false;
            }
            continue;
        }
        if is_ws(b)
            || b == b'('
            || b == b')'
            || b == b'['
            || b == b']'
            || b == b'{'
            || b == b'}'
            || b == b'\''
            || b == b'`'
            || b == b'~'
            || b == b'^'
        {
            if !dst.push(b) {
                return false;
            }
            i += 1;
            continue;
        }
        let start = i;
        while i < len && !is_delim(src.byte(i)) {
            i += 1;
        }
        let tok_len = i - start;
        if tok_len == 0 || tok_len > 1024 {
            if !dst.extend_from(src, start, i) {
                return false;
            }
            continue;
        }
        let mut tok = [0u8; 1024];
        let mut t = 0;
        while t < tok_len {
            tok[t] = src.byte(start + t);
            t += 1;
        }
        let slice = &tok[..tok_len];
        if tok_len > 2
            && slice[0] == b'#'
            && (slice[1] == b'x' || slice[1] == b'b' || slice[1] == b'o' || slice[1] == b'd')
        {
            let radix = match slice[1] {
                b'x' => 16,
                b'b' => 2,
                b'o' => 8,
                _ => 10,
            };
            if let Ok(Some(atom)) = Atom::integer(&slice[2..], radix) {
                let (sign_bytes, digits) = if slice[2] == b'-' || slice[2] == b'+' {
                    (&slice[2..3], &slice[3..])
                } else {
                    (&b""[..], &slice[2..])
                };
                if !dst.extend(sign_bytes) {
                    return false;
                }
                let ok = match slice[1] {
                    b'x' => dst.extend(b"0x") && dst.extend(digits),
                    b'b' => dst.extend(b"2r") && dst.extend(digits),
                    b'o' => dst.extend(b"8r") && dst.extend(digits),
                    _ => emit_base10_no_leading_zeros(dst, digits),
                };
                if !ok {
                    return false;
                }
                if atom.value > i64::MAX as u128 && !dst.push(b'N') {
                    return false;
                }
                continue;
            }
        }
        if slice[0] != b'#'
            && let Some(tag) = Atom::suffix(slice)
        {
            let num = &slice[..tok_len - tag.len()];
            if let Ok(Some(atom)) = Atom::integer(num, 10) {
                if !dst.push(b'#')
                    || !dst.extend(tag)
                    || !dst.push(b' ')
                    || !emit_base10_no_leading_zeros(dst, num)
                {
                    return false;
                }
                if atom.value > i64::MAX as u128 && !dst.push(b'N') {
                    return false;
                }
                continue;
            }
            if (tag[0] == b'f' || tag == b"bf16") && Atom::decimal(num) {
                if !dst.push(b'#') || !dst.extend(tag) || !dst.push(b' ') || !dst.extend(num) {
                    return false;
                }
                continue;
            }
        }
        if slice[0] != b'#'
            && let Ok(Some(atom)) = Atom::clojure_integer(slice)
        {
            let has_n = slice[tok_len - 1] == b'N';
            let core = if has_n { &slice[..tok_len - 1] } else { slice };
            let is_base10 = {
                let s = if !core.is_empty() && (core[0] == b'+' || core[0] == b'-') {
                    &core[1..]
                } else {
                    core
                };
                let mut all_digits = !s.is_empty();
                let mut k = 0;
                while k < s.len() {
                    if !s[k].is_ascii_digit() {
                        all_digits = false;
                        break;
                    }
                    k += 1;
                }
                all_digits
            };
            let ok = if is_base10 {
                emit_base10_no_leading_zeros(dst, core)
            } else {
                dst.extend(core)
            };
            if !ok {
                return false;
            }
            if (has_n || atom.value > i64::MAX as u128) && !dst.push(b'N') {
                return false;
            }
            continue;
        }
        if !dst.extend(slice) {
            return false;
        }
    }
    true
}

fn format_clojure(src: &Buf, dst: &mut Buf) -> bool {
    let mut norm = match Buf::new(src.len() + 64) {
        Some(b) => b,
        None => return false,
    };
    let ok = normalize_clojure(src, &mut norm) && format_canonical(&norm, dst);
    norm.free();
    ok
}

fn format_clojure_pretty(src: &Buf, dst: &mut Buf) -> bool {
    let mut norm = match Buf::new(src.len() + 64) {
        Some(b) => b,
        None => return false,
    };
    let ok = normalize_clojure(src, &mut norm) && format_pretty(&norm, dst);
    norm.free();
    ok
}

pub struct Print {
    file: File,
}

impl Print {
    pub fn new(file: File) -> Print {
        Print { file }
    }

    pub fn run(&mut self, system: &mut System, input: File) -> bool {
        let mut src = match Buf::read_file(system, input) {
            Some(b) => b,
            None => return false,
        };
        let mut out = match Buf::new(src.len() + 64) {
            Some(b) => b,
            None => {
                src.free();
                return false;
            }
        };
        let ok = format_canonical(&src, &mut out) && out.write_file(system, self.file);
        src.free();
        out.free();
        ok
    }

    pub fn run_pretty(&mut self, system: &mut System, input: File) -> bool {
        let mut src = match Buf::read_file(system, input) {
            Some(b) => b,
            None => return false,
        };
        let mut out = match Buf::new(src.len() + 64) {
            Some(b) => b,
            None => {
                src.free();
                return false;
            }
        };
        let ok = format_pretty(&src, &mut out) && out.write_file(system, self.file);
        src.free();
        out.free();
        ok
    }

    pub fn run_clojure(&mut self, system: &mut System, input: File) -> bool {
        let mut src = match Buf::read_file(system, input) {
            Some(b) => b,
            None => return false,
        };
        let mut out = match Buf::new(src.len() + 64) {
            Some(b) => b,
            None => {
                src.free();
                return false;
            }
        };
        let ok = format_clojure(&src, &mut out) && out.write_file(system, self.file);
        src.free();
        out.free();
        ok
    }

    pub fn run_clojure_pretty(&mut self, system: &mut System, input: File) -> bool {
        let mut src = match Buf::read_file(system, input) {
            Some(b) => b,
            None => return false,
        };
        let mut out = match Buf::new(src.len() + 64) {
            Some(b) => b,
            None => {
                src.free();
                return false;
            }
        };
        let ok = format_clojure_pretty(&src, &mut out) && out.write_file(system, self.file);
        src.free();
        out.free();
        ok
    }
}

fn format_file_in_place_mode(system: &mut System, path: &[u8], clojure: bool) -> bool {
    let input = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut src = match Buf::read_file(system, input) {
        Some(b) => b,
        None => {
            system.close(input);
            return false;
        }
    };
    system.close(input);

    let mut out = match Buf::new(src.len() + 64) {
        Some(b) => b,
        None => {
            src.free();
            return false;
        }
    };
    let formatted = if clojure {
        format_clojure(&src, &mut out)
    } else {
        format_canonical(&src, &mut out)
    };
    if !formatted {
        src.free();
        out.free();
        return false;
    }
    if out.equal_to(&src) {
        src.free();
        out.free();
        return true;
    }
    let output = match system.open(path, Access::Write) {
        Ok(f) => f,
        Err(_) => {
            src.free();
            out.free();
            return false;
        }
    };
    let ok = out.write_file(system, output);
    system.close(output);
    src.free();
    out.free();
    ok
}

pub fn format_file_in_place(system: &mut System, path: &[u8]) -> bool {
    format_file_in_place_mode(system, path, false)
}

pub fn format_file_clojure_in_place(system: &mut System, path: &[u8]) -> bool {
    format_file_in_place_mode(system, path, true)
}
