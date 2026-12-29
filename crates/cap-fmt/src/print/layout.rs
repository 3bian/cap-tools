// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::atom::Atom;
use cap_common::window::arena::Arena;

use super::buf::Buf;
use super::wrap::wrap_lines;

const LINE_ATTACH: u32 = 4;
const LINE_BLANK: u32 = 1;
const LINE_NEEDS_BLANK: u32 = 8;
const LINE_TOP_DEF: u32 = 2;
const PENDING: usize = 4096;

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

#[derive(Clone, Copy)]
pub(super) struct ScanState {
    pub(super) depth: usize,
    string: bool,
    escape: bool,
    block: usize,
    previous: u8,
    literal: bool,
}

impl BaseLayout {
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

    fn hold(&mut self, dst: &mut Buf, b: u8) {
        if self.pending_length == PENDING {
            self.release(dst);
        }
        self.pending[self.pending_length] = b;
        self.pending_length += 1;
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
}

impl ScanState {
    pub(super) fn in_verbatim(&self) -> bool {
        self.string || self.block > 0
    }

    pub(super) fn new() -> ScanState {
        ScanState {
            depth: 0,
            string: false,
            escape: false,
            block: 0,
            previous: 0,
            literal: false,
        }
    }
}

pub(super) fn format_canonical(src: &Buf, dst: &mut Buf) -> bool {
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

pub(super) fn is_closer(b: u8) -> bool {
    b == b')' || b == b']' || b == b'}'
}

pub(super) fn is_hash_type_tag(src: &Buf, start: usize, end: usize) -> bool {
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

fn pack_u32_4(a: u32, b: u32, c: u32, d: u32) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a.to_le_bytes());
    out[4..8].copy_from_slice(&b.to_le_bytes());
    out[8..12].copy_from_slice(&c.to_le_bytes());
    out[12..16].copy_from_slice(&d.to_le_bytes());
    out
}

pub(super) fn scan_line_state(src: &Buf, start: usize, end: usize, state: &mut ScanState) -> usize {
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

pub(super) fn unpack_u32(rec: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([rec[off], rec[off + 1], rec[off + 2], rec[off + 3]])
}
