// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::atom::Atom;

use super::buf::Buf;
use super::cst::{is_delim, is_ws};
use super::layout::format_canonical;
use super::pretty::format_pretty;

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

pub(super) fn format_clojure(src: &Buf, dst: &mut Buf) -> bool {
    let mut norm = match Buf::new(src.len() + 64) {
        Some(b) => b,
        None => return false,
    };
    let ok = normalize_clojure(src, &mut norm) && format_canonical(&norm, dst);
    norm.free();
    ok
}

pub(super) fn format_clojure_pretty(src: &Buf, dst: &mut Buf) -> bool {
    let mut norm = match Buf::new(src.len() + 64) {
        Some(b) => b,
        None => return false,
    };
    let ok = normalize_clojure(src, &mut norm) && format_pretty(&norm, dst);
    norm.free();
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
