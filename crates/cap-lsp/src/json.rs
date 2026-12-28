// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Pure Base Rust JSON-RPC `Content-Length` stdio framing and minimal JSON helpers
//! for `cap-lsp` (`LSP-001`, `LSP-002`, `LSP-TST-002`).

use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::{decimal, parse_decimal};

pub const MAX_FRAME: usize = 131_072;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FrameStatus {
    Ok(usize),
    Eof,
    Malformed,
}

fn read_byte(system: &mut System) -> Option<u8> {
    let mut b = [0u8; 1];
    match system.read(File::INPUT, &mut b) {
        Ok(1) => Some(b[0]),
        _ => None,
    }
}

fn read_line(system: &mut System, out: &mut [u8]) -> Option<usize> {
    let mut len = 0usize;
    loop {
        let b = match read_byte(system) {
            Some(c) => c,
            None => {
                if len == 0 {
                    return None;
                }
                return Some(len);
            }
        };
        if b == b'\n' {
            if len > 0 && out[len - 1] == b'\r' {
                len -= 1;
            }
            return Some(len);
        }
        if len >= out.len() {
            return None;
        }
        out[len] = b;
        len += 1;
    }
}

fn eq_ascii_icase(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        let ca = if a[i].is_ascii_uppercase() {
            a[i] + 32
        } else {
            a[i]
        };
        let cb = if b[i].is_ascii_uppercase() {
            b[i] + 32
        } else {
            b[i]
        };
        if ca != cb {
            return false;
        }
        i += 1;
    }
    true
}

/// Read one JSON-RPC message framed by `Content-Length: N\r\n\r\n`.
/// Rejects malformed, non-numeric, truncated, or oversized (> `MAX_FRAME`) frames cleanly.
pub fn read_frame(system: &mut System, out: &mut [u8]) -> FrameStatus {
    let mut content_len: Option<usize> = None;
    let mut saw_any_header = false;
    let mut line = [0u8; 512];
    let mut headers = 0usize;
    loop {
        if headers > 32 {
            return FrameStatus::Malformed;
        }
        let n = match read_line(system, &mut line) {
            Some(n) => n,
            None => {
                return if saw_any_header {
                    FrameStatus::Malformed
                } else {
                    FrameStatus::Eof
                };
            }
        };
        if n == 0 {
            if saw_any_header {
                break;
            }
            // Ignore leading empty lines before headers.
            headers += 1;
            continue;
        }
        saw_any_header = true;
        headers += 1;
        let mut colon = 0usize;
        while colon < n && line[colon] != b':' {
            colon += 1;
        }
        if colon == n {
            return FrameStatus::Malformed;
        }
        let key = &line[..colon];
        let mut vs = colon + 1;
        while vs < n && (line[vs] == b' ' || line[vs] == b'\t') {
            vs += 1;
        }
        let mut ve = n;
        while ve > vs && (line[ve - 1] == b' ' || line[ve - 1] == b'\t') {
            ve -= 1;
        }
        if eq_ascii_icase(key, b"content-length") {
            let val = match parse_decimal(&line[vs..ve], MAX_FRAME as u64) {
                Some(v) => v as usize,
                None => return FrameStatus::Malformed,
            };
            content_len = Some(val);
        }
    }

    let want = match content_len {
        Some(w) if w > 0 && w <= out.len() && w <= MAX_FRAME => w,
        _ => return FrameStatus::Malformed,
    };

    let mut got = 0usize;
    while got < want {
        match system.read(File::INPUT, &mut out[got..want]) {
            Ok(0) => return FrameStatus::Malformed,
            Ok(k) => got += k,
            Err(_) => return FrameStatus::Malformed,
        }
    }
    FrameStatus::Ok(got)
}

/// Write a JSON-RPC payload to stdout with exact `Content-Length` header and zero ANSI escapes.
pub fn write_frame(system: &mut System, payload: &[u8]) {
    let mut nbuf = [0u8; 20];
    let nlen = decimal(payload.len() as u64, &mut nbuf);
    let _ = system.write(File::OUTPUT, b"Content-Length: ");
    let _ = system.write(File::OUTPUT, &nbuf[..nlen]);
    let _ = system.write(File::OUTPUT, b"\r\n\r\n");
    let _ = system.write(File::OUTPUT, payload);
}

fn skip_json_ws(s: &[u8], pos: &mut usize) {
    while *pos < s.len()
        && (s[*pos] == b' ' || s[*pos] == b'\t' || s[*pos] == b'\r' || s[*pos] == b'\n')
    {
        *pos += 1;
    }
}

fn skip_json_value(s: &[u8], pos: &mut usize, depth: usize) -> bool {
    if depth >= 32 {
        return false;
    }
    skip_json_ws(s, pos);
    if *pos >= s.len() {
        return false;
    }
    let b = s[*pos];
    if b == b'"' {
        *pos += 1;
        while *pos < s.len() {
            if s[*pos] == b'\\' && *pos + 1 < s.len() {
                *pos += 2;
            } else if s[*pos] == b'"' {
                *pos += 1;
                return true;
            } else {
                *pos += 1;
            }
        }
        false
    } else if b == b'{' || b == b'[' {
        let close = if b == b'{' { b'}' } else { b']' };
        *pos += 1;
        skip_json_ws(s, pos);
        if *pos < s.len() && s[*pos] == close {
            *pos += 1;
            return true;
        }
        loop {
            if b == b'{' {
                skip_json_ws(s, pos);
                if !skip_json_value(s, pos, depth + 1) {
                    return false;
                }
                skip_json_ws(s, pos);
                if *pos >= s.len() || s[*pos] != b':' {
                    return false;
                }
                *pos += 1;
            }
            if !skip_json_value(s, pos, depth + 1) {
                return false;
            }
            skip_json_ws(s, pos);
            if *pos >= s.len() {
                return false;
            }
            if s[*pos] == b',' {
                *pos += 1;
            } else if s[*pos] == close {
                *pos += 1;
                return true;
            } else {
                return false;
            }
        }
    } else {
        let start = *pos;
        while *pos < s.len()
            && s[*pos] != b','
            && s[*pos] != b'}'
            && s[*pos] != b']'
            && s[*pos] != b' '
            && s[*pos] != b'\t'
            && s[*pos] != b'\r'
            && s[*pos] != b'\n'
        {
            *pos += 1;
        }
        *pos > start
    }
}

/// Find a top-level field `key` inside a JSON object slice `obj` (`{...}`) and return
/// the raw value slice `(start, end)`.
pub fn find_field(obj: &[u8], key: &[u8]) -> Option<(usize, usize)> {
    let mut pos = 0usize;
    skip_json_ws(obj, &mut pos);
    if pos >= obj.len() || obj[pos] != b'{' {
        return None;
    }
    pos += 1;
    loop {
        skip_json_ws(obj, &mut pos);
        if pos >= obj.len() || obj[pos] == b'}' {
            return None;
        }
        if obj[pos] != b'"' {
            return None;
        }
        let ks = pos + 1;
        if !skip_json_value(obj, &mut pos, 0) {
            return None;
        }
        let ke = pos - 1;
        skip_json_ws(obj, &mut pos);
        if pos >= obj.len() || obj[pos] != b':' {
            return None;
        }
        pos += 1;
        skip_json_ws(obj, &mut pos);
        let vs = pos;
        if !skip_json_value(obj, &mut pos, 0) {
            return None;
        }
        let ve = pos;
        if &obj[ks..ke] == key {
            return Some((vs, ve));
        }
        skip_json_ws(obj, &mut pos);
        if pos < obj.len() && obj[pos] == b',' {
            pos += 1;
        } else {
            return None;
        }
    }
}

/// Find the first element `{...}` inside a JSON array slice `[...]`.
pub fn first_array_elem(arr: &[u8]) -> Option<(usize, usize)> {
    let mut pos = 0usize;
    skip_json_ws(arr, &mut pos);
    if pos >= arr.len() || arr[pos] != b'[' {
        return None;
    }
    pos += 1;
    skip_json_ws(arr, &mut pos);
    if pos >= arr.len() || arr[pos] == b']' {
        return None;
    }
    let vs = pos;
    if !skip_json_value(arr, &mut pos, 0) {
        return None;
    }
    Some((vs, pos))
}

/// Unescape a JSON string literal (`"..."`) into `out`, returning decoded byte length.
pub fn decode_string(raw: &[u8], out: &mut [u8]) -> Option<usize> {
    if raw.len() < 2 || raw[0] != b'"' || raw[raw.len() - 1] != b'"' {
        return None;
    }
    let inner = &raw[1..raw.len() - 1];
    let mut i = 0usize;
    let mut o = 0usize;
    while i < inner.len() {
        if o >= out.len() {
            return None;
        }
        if inner[i] == b'\\' && i + 1 < inner.len() {
            i += 1;
            let ch = match inner[i] {
                b'"' => b'"',
                b'\\' => b'\\',
                b'/' => b'/',
                b'n' => b'\n',
                b'r' => b'\r',
                b't' => b'\t',
                other => other,
            };
            out[o] = ch;
            o += 1;
            i += 1;
        } else {
            out[o] = inner[i];
            o += 1;
            i += 1;
        }
    }
    Some(o)
}

pub fn decode_u64(raw: &[u8]) -> Option<u64> {
    parse_decimal(raw, u64::MAX)
}

pub struct JsonBuf {
    pub bytes: [u8; MAX_FRAME],
    pub len: usize,
}

impl JsonBuf {
    pub fn new() -> JsonBuf {
        JsonBuf {
            bytes: [0u8; MAX_FRAME],
            len: 0,
        }
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    pub fn put(&mut self, s: &[u8]) {
        let mut i = 0;
        while i < s.len() && self.len < MAX_FRAME {
            self.bytes[self.len] = s[i];
            self.len += 1;
            i += 1;
        }
    }

    pub fn put_u64(&mut self, n: u64) {
        let mut d = [0u8; 20];
        let k = decimal(n, &mut d);
        self.put(&d[..k]);
    }

    pub fn put_escaped(&mut self, s: &[u8]) {
        self.put(b"\"");
        let mut i = 0;
        while i < s.len() && self.len + 2 < MAX_FRAME {
            let b = s[i];
            match b {
                b'"' => self.put(b"\\\""),
                b'\\' => self.put(b"\\\\"),
                b'\n' => self.put(b"\\n"),
                b'\r' => self.put(b"\\r"),
                b'\t' => self.put(b"\\t"),
                c if c < 0x20 => self.put(b" "),
                _ => {
                    self.bytes[self.len] = b;
                    self.len += 1;
                }
            }
            i += 1;
        }
        self.put(b"\"");
    }
}
