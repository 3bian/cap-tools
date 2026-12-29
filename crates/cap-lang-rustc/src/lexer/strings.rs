// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::kind::Kind;
use crate::problem::Problem;

use super::{Lexer, TEXT};

impl Lexer {
    pub(super) fn character(&mut self, system: &mut System, byte: bool) -> Result<(), Problem> {
        let start = self.token.start;
        let value = match self.take(system)? {
            None | Some(b'\'') | Some(b'\n') => {
                return Err(self.fail(start, &[b"empty or unclosed character literal"]));
            }
            Some(b'\\') => self.escape(system, byte)?,
            Some(c) if c >= 0x80 => {
                if byte {
                    return Err(self.fail(start, &[b"a byte literal must be ASCII"]));
                }
                self.utf8(system, c)?
            }
            Some(c) => c as u32,
        };
        if self.take(system)? != Some(b'\'') {
            return Err(self.fail(start, &[b"a character literal holds one character"]));
        }
        self.token.kind = Kind::Character;
        self.token.byte = byte;
        self.token.value = value as u128;
        self.token.length = self.position.offset - start.offset;
        Ok(())
    }

    fn escape(&mut self, system: &mut System, byte: bool) -> Result<u32, Problem> {
        let at = self.position;
        match self.take(system)? {
            Some(b'n') => Ok(10),
            Some(b'r') => Ok(13),
            Some(b't') => Ok(9),
            Some(b'0') => Ok(0),
            Some(b'\\') => Ok(92),
            Some(b'\'') => Ok(39),
            Some(b'"') => Ok(34),
            Some(b'x') => {
                let mut value = 0;
                let mut i = 0;
                while i < 2 {
                    let d = match self.take(system)? {
                        Some(c) if c.is_ascii_digit() => c - b'0',
                        Some(c) if (b'a'..=b'f').contains(&c) => c - b'a' + 10,
                        Some(c) if (b'A'..=b'F').contains(&c) => c - b'A' + 10,
                        _ => return Err(self.fail(at, &[b"`\\x` needs two hex digits"])),
                    };
                    value = value * 16 + d as u32;
                    i += 1;
                }
                if !byte && value > 0x7F {
                    return Err(self.fail(at, &[b"`\\x` above 7f is only for bytes"]));
                }
                Ok(value)
            }
            Some(b'u') if !byte => {
                if self.take(system)? != Some(b'{') {
                    return Err(self.fail(at, &[b"`\\u` needs `{`"]));
                }
                let mut value: u32 = 0;
                let mut digits = 0;
                loop {
                    let d = match self.take(system)? {
                        Some(b'}') => break,
                        Some(b'_') => continue,
                        Some(c) if c.is_ascii_digit() => c - b'0',
                        Some(c) if (b'a'..=b'f').contains(&c) => c - b'a' + 10,
                        Some(c) if (b'A'..=b'F').contains(&c) => c - b'A' + 10,
                        _ => return Err(self.fail(at, &[b"bad `\\u{...}` escape"])),
                    };
                    digits += 1;
                    if digits > 6 {
                        return Err(self.fail(at, &[b"bad `\\u{...}` escape"]));
                    }
                    value = value * 16 + d as u32;
                }
                if digits == 0 || value > 0x10FFFF || (0xD800..=0xDFFF).contains(&value) {
                    return Err(self.fail(at, &[b"bad `\\u{...}` escape"]));
                }
                Ok(value)
            }
            _ => Err(self.fail(at, &[b"unknown escape"])),
        }
    }

    pub(super) fn raw_string(&mut self, system: &mut System, byte: bool) -> Result<(), Problem> {
        let start = self.token.start;
        let mut hashes: u32 = 0;
        while self.peek(system)? == Some(b'#') {
            self.take(system)?;
            hashes += 1;
        }
        if self.take(system)? != Some(b'"') {
            return Err(self.fail(start, &[b"expected `\"` in raw string"]));
        }
        loop {
            match self.take(system)? {
                None => return Err(self.fail(start, &[b"end of input inside a string"])),
                Some(b'"') => {
                    let mut matched: u32 = 0;
                    while matched < hashes && self.peek(system)? == Some(b'#') {
                        self.take(system)?;
                        matched += 1;
                    }
                    if matched == hashes {
                        break;
                    }
                    self.put(b'"', TEXT)?;
                    let mut k = 0;
                    while k < matched {
                        self.put(b'#', TEXT)?;
                        k += 1;
                    }
                }
                Some(c) => {
                    if byte && c >= 0x80 {
                        return Err(self.fail(start, &[b"a byte string must be ASCII"]));
                    }
                    self.put(c, TEXT)?;
                }
            }
        }
        self.token.kind = Kind::Text;
        self.token.byte = byte;
        self.token.length = self.position.offset - start.offset;
        Ok(())
    }

    pub(super) fn string(&mut self, system: &mut System, byte: bool) -> Result<(), Problem> {
        let start = self.token.start;
        self.take(system)?;
        loop {
            match self.take(system)? {
                None => return Err(self.fail(start, &[b"end of input inside a string"])),
                Some(b'"') => break,
                Some(b'\\') => {
                    if self.peek(system)? == Some(b'\n') {
                        while let Some(c) = self.peek(system)? {
                            if c != b' ' && c != b'\t' && c != b'\n' && c != b'\r' {
                                break;
                            }
                            self.take(system)?;
                        }
                    } else {
                        let c = self.escape(system, byte)?;
                        if byte {
                            self.put(c as u8, TEXT)?;
                        } else {
                            self.put_char(c)?;
                        }
                    }
                }
                Some(c) => {
                    if byte && c >= 0x80 {
                        return Err(self.fail(start, &[b"a byte string must be ASCII"]));
                    }
                    self.put(c, TEXT)?;
                }
            }
        }
        self.token.kind = Kind::Text;
        self.token.byte = byte;
        self.token.length = self.position.offset - start.offset;
        Ok(())
    }

    fn utf8(&mut self, system: &mut System, c: u8) -> Result<u32, Problem> {
        let (mut value, more) = if c >= 0xF0 {
            ((c & 0x07) as u32, 3)
        } else if c >= 0xE0 {
            ((c & 0x0F) as u32, 2)
        } else {
            ((c & 0x1F) as u32, 1)
        };
        let mut i = 0;
        while i < more {
            match self.take(system)? {
                Some(b) if b & 0xC0 == 0x80 => value = (value << 6) | (b & 0x3F) as u32,
                _ => return Err(self.fail(self.token.start, &[b"bad UTF-8"])),
            }
            i += 1;
        }
        Ok(value)
    }
}
