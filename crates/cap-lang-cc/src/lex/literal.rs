// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Integer {
    pub value: u64,
    pub radix: u32,
    pub unsigned: bool,
    pub longs: u32,
    pub overflow: bool,
}

pub struct Literal {}

fn digit(b: u8) -> Option<u32> {
    if b.is_ascii_digit() {
        Some((b - b'0') as u32)
    } else if (b'a'..=b'f').contains(&b) {
        Some((b - b'a') as u32 + 10)
    } else if (b'A'..=b'F').contains(&b) {
        Some((b - b'A') as u32 + 10)
    } else {
        None
    }
}

impl Literal {
    pub fn is_floating(text: &[u8]) -> bool {
        let hex = text.len() > 1 && text[0] == b'0' && (text[1] == b'x' || text[1] == b'X');
        let mut i = 0;
        while i < text.len() {
            let b = text[i];
            if b == b'.' {
                return true;
            }
            if !hex && (b == b'e' || b == b'E') {
                return true;
            }
            if hex && (b == b'p' || b == b'P') {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn integer(text: &[u8]) -> Option<Integer> {
        let mut i = 0;
        let mut radix = 10;
        if text.len() > 1 && text[0] == b'0' && (text[1] == b'x' || text[1] == b'X') {
            radix = 16;
            i = 2;
        } else if text.len() > 1 && text[0] == b'0' && (text[1] == b'b' || text[1] == b'B') {
            radix = 2;
            i = 2;
        } else if !text.is_empty() && text[0] == b'0' {
            radix = 8;
        }
        let digits_start = i;
        let mut value: u64 = 0;
        let mut overflow = false;
        while i < text.len() {
            let d = match digit(text[i]) {
                Some(d) if d < radix => d,
                _ => break,
            };
            match value.checked_mul(radix as u64) {
                Some(v) => match v.checked_add(d as u64) {
                    Some(w) => value = w,
                    None => overflow = true,
                },
                None => overflow = true,
            }
            i += 1;
        }
        if i == digits_start {
            return None;
        }
        let mut unsigned = false;
        let mut longs = 0;
        while i < text.len() {
            match text[i] {
                b'u' | b'U' if !unsigned => unsigned = true,
                b'l' | b'L' if longs == 0 => {
                    if i + 1 < text.len() && text[i + 1] == text[i] {
                        longs = 2;
                        i += 1;
                    } else {
                        longs = 1;
                    }
                }
                _ => return None,
            }
            i += 1;
        }
        Some(Integer {
            value,
            radix,
            unsigned,
            longs,
            overflow,
        })
    }

    pub fn escape(text: &[u8], at: &mut usize) -> Option<u32> {
        let b = text[*at];
        *at += 1;
        if b != b'\\' {
            let mut c = b as u32;
            let extra = if b >= 0xF0 {
                c &= 0x07;
                3
            } else if b >= 0xE0 {
                c &= 0x0F;
                2
            } else if b >= 0xC0 {
                c &= 0x1F;
                1
            } else {
                0
            };
            let mut k = 0;
            while k < extra && *at < text.len() {
                c = (c << 6) | (text[*at] as u32 & 0x3F);
                *at += 1;
                k += 1;
            }
            return Some(c);
        }
        if *at >= text.len() {
            return None;
        }
        let e = text[*at];
        *at += 1;
        match e {
            b'n' => Some(10),
            b't' => Some(9),
            b'r' => Some(13),
            b'a' => Some(7),
            b'b' => Some(8),
            b'f' => Some(12),
            b'v' => Some(11),
            b'e' | b'E' => Some(27),
            b'\\' | b'\'' | b'"' | b'?' => Some(e as u32),
            b'0'..=b'7' => {
                let mut v = (e - b'0') as u32;
                let mut k = 1;
                while k < 3 && *at < text.len() && text[*at] >= b'0' && text[*at] <= b'7' {
                    v = v * 8 + (text[*at] - b'0') as u32;
                    *at += 1;
                    k += 1;
                }
                Some(v)
            }
            b'x' => {
                let mut v: u32 = 0;
                let start = *at;
                while *at < text.len() {
                    match digit(text[*at]) {
                        Some(d) => v = v.wrapping_mul(16).wrapping_add(d),
                        None => break,
                    }
                    *at += 1;
                }
                if *at == start { None } else { Some(v) }
            }
            b'u' | b'U' => {
                let n = if e == b'u' { 4 } else { 8 };
                let mut v: u32 = 0;
                let mut k = 0;
                while k < n {
                    if *at >= text.len() {
                        return None;
                    }
                    v = (v << 4) | digit(text[*at])?;
                    *at += 1;
                    k += 1;
                }
                Some(v)
            }
            _ => None,
        }
    }

    pub fn prefix(text: &[u8]) -> usize {
        let mut n = 0;
        while n < text.len() && text[n] != b'"' && text[n] != b'\'' {
            n += 1;
        }
        n
    }

    pub fn character(text: &[u8], signed_char: bool) -> Option<i64> {
        let p = Literal::prefix(text);
        let mut at = p + 1;
        let end = text.len() - 1;
        let mut value: i64 = 0;
        let mut count = 0;
        while at < end {
            let c = Literal::escape(text, &mut at)?;
            if p > 0 {
                value = c as i64;
            } else {
                let mut b = (c & 0xFF) as i64;
                if signed_char && b >= 128 && count == 0 && at >= end {
                    b -= 256;
                }
                value = ((value << 8) | (b & 0xFF)) & 0xFFFF_FFFF;
                if count == 0 {
                    value = b;
                }
            }
            count += 1;
        }
        if count == 0 {
            return None;
        }
        if p == 0 && count > 1 {
            value = (value as u32) as i32 as i64;
        }
        Some(value)
    }
}
