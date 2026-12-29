// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod integer;

use cap_common::text::byte_stream::ByteStream;

pub use crate::lex::literal::integer::Integer;

pub struct Literal {}

impl Literal {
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

    pub fn escape(text: &[u8], at: &mut usize) -> Option<u32> {
        let mut s = ByteStream::new(&text[*at..]);
        let b = s.next()?;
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
            while k < extra {
                match s.next() {
                    Some(d) => c = (c << 6) | (d as u32 & 0x3F),
                    None => break,
                }
                k += 1;
            }
            *at += s.offset();
            return Some(c);
        }
        let e = s.next()?;
        let out = match e {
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
                while k < 3 {
                    match s.peek() {
                        Some(d) if (b'0'..=b'7').contains(&d) => {
                            let _ = s.next();
                            v = v * 8 + (d - b'0') as u32;
                        }
                        _ => break,
                    }
                    k += 1;
                }
                Some(v)
            }
            b'x' => {
                let mut v: u32 = 0;
                let start = s.offset();
                while let Some(d) = s.peek() {
                    match digit(d) {
                        Some(val) => {
                            let _ = s.next();
                            v = v.wrapping_mul(16).wrapping_add(val);
                        }
                        None => break,
                    }
                }
                if s.offset() == start { None } else { Some(v) }
            }
            b'u' | b'U' => {
                let n = if e == b'u' { 4 } else { 8 };
                let mut v: u32 = 0;
                let mut k = 0;
                while k < n {
                    let d = s.next()?;
                    v = (v << 4) | digit(d)?;
                    k += 1;
                }
                Some(v)
            }
            _ => None,
        };
        *at += s.offset();
        out
    }

    pub fn integer(text: &[u8]) -> Option<Integer> {
        let mut s = ByteStream::new(text);
        let radix = if s.eat(b"0x") || s.eat(b"0X") {
            16
        } else if s.eat(b"0b") || s.eat(b"0B") {
            2
        } else if s.peek() == Some(b'0') {
            8
        } else {
            10
        };
        let digits_start = s.offset();
        let mut value: u64 = 0;
        let mut overflow = false;
        while let Some(b) = s.peek() {
            let d = match digit(b) {
                Some(d) if d < radix => d,
                _ => break,
            };
            let _ = s.next();
            match value.checked_mul(radix as u64) {
                Some(v) => match v.checked_add(d as u64) {
                    Some(w) => value = w,
                    None => overflow = true,
                },
                None => overflow = true,
            }
        }
        if s.offset() == digits_start {
            return None;
        }
        let mut unsigned = false;
        let mut longs = 0;
        while let Some(b) = s.next() {
            match b {
                b'u' | b'U' if !unsigned => unsigned = true,
                b'l' | b'L' if longs == 0 => {
                    if s.eat_byte(b) {
                        longs = 2;
                    } else {
                        longs = 1;
                    }
                }
                _ => return None,
            }
        }
        Some(Integer {
            value,
            radix,
            unsigned,
            longs,
            overflow,
        })
    }

    pub fn is_floating(text: &[u8]) -> bool {
        let mut s = ByteStream::new(text);
        let hex = s.starts_with(b"0x") || s.starts_with(b"0X");
        while let Some(b) = s.next() {
            if b == b'.' {
                return true;
            }
            if !hex && (b == b'e' || b == b'E') {
                return true;
            }
            if hex && (b == b'p' || b == b'P') {
                return true;
            }
        }
        false
    }

    pub fn prefix(text: &[u8]) -> usize {
        let mut s = ByteStream::new(text);
        while let Some(b) = s.peek() {
            if b == b'"' || b == b'\'' {
                break;
            }
            let _ = s.next();
        }
        s.offset()
    }
}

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
