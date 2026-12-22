// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::edition::Edition;
use crate::keyword::keyword;
use crate::kind::Kind;
use crate::problem::{Problem, Report};
use crate::token::Token;
use cap_common::export::lower::{NOTE_LENGTH, read_note};
use cap_common::lisp::position::Position;
use cap_common::system::system::System;
use cap_common::window::input::Input;

pub const TOKEN_LIMIT: usize = 1024;
pub const TEXT: usize = 65536;

pub struct Lexer {
    pub input: Input,
    pub edition: Edition,
    pub report: Report,
    pub position: Position,
    pub token: Token,
    pub text: [u8; TEXT],
    pub text_length: usize,
    pub angles: u32,
    dot: bool,
    slash: bool,
    slash_at: Position,
    pub note: [u8; NOTE_LENGTH],
    pub note_length: usize,
    pub note_at: Position,
    pub note_end: u64,
    pub strays: [Position; STRAYS],
    pub stray_count: usize,
}

pub const STRAYS: usize = 16;

fn letter(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn subsequent(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

const SUFFIXES: [&[u8]; 12] = [
    b"u8", b"u16", b"u32", b"u64", b"u128", b"usize", b"i8", b"i16", b"i32", b"i64", b"i128",
    b"isize",
];

impl Lexer {
    pub fn new(input: Input, edition: Edition) -> Lexer {
        Lexer {
            input,
            edition,
            report: Report::new(),
            position: Position::new(),
            token: Token::new(Kind::End, Position::new()),
            text: [0; TEXT],
            text_length: 0,
            angles: 0,
            dot: false,
            slash: false,
            slash_at: Position::new(),
            note: [0; NOTE_LENGTH],
            note_length: 0,
            note_at: Position::new(),
            note_end: 0,
            strays: [Position::new(); STRAYS],
            stray_count: 0,
        }
    }

    pub fn replay(&mut self) {
        self.input.replay(0);
        self.position = Position::new();
        self.text_length = 0;
        self.angles = 0;
        self.slash = false;
        self.note_length = 0;
        self.stray_count = 0;
    }

    pub fn stray(&mut self) {
        if self.note_length > 0 {
            self.stray_at(self.note_at);
            self.note_length = 0;
        }
    }

    pub fn stray_at(&mut self, at: Position) {
        if self.stray_count < STRAYS {
            self.strays[self.stray_count] = at;
        }
        self.stray_count += 1;
    }

    pub fn text(&self) -> &[u8] {
        &self.text[..self.text_length]
    }

    fn fail(&mut self, at: Position, parts: &[&[u8]]) -> Problem {
        self.report.problem(b"X006", at, 1, parts)
    }

    fn peek(&mut self, system: &mut System) -> Result<Option<u8>, Problem> {
        match self.input.peek(system) {
            Ok(b) => Ok(b),
            Err(_) => Err(self.report.problem(
                b"C006",
                self.position,
                0,
                &[b"the input could not be read again"],
            )),
        }
    }

    fn take(&mut self, system: &mut System) -> Result<Option<u8>, Problem> {
        match self.input.next(system) {
            Ok(Some(b)) => {
                self.position = self.position.next(b);
                Ok(Some(b))
            }
            Ok(None) => Ok(None),
            Err(_) => Err(self.report.problem(
                b"C006",
                self.position,
                0,
                &[b"the input could not be read again"],
            )),
        }
    }

    fn accept(&mut self, system: &mut System, c: u8) -> Result<bool, Problem> {
        if self.peek(system)? == Some(c) {
            self.take(system)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn put(&mut self, c: u8, limit: usize) -> Result<(), Problem> {
        if self.text_length == limit {
            return Err(self.report.problem(
                b"R010",
                self.token.start,
                0,
                &[b"a token or string literal is too long"],
            ));
        }
        self.text[self.text_length] = c;
        self.text_length += 1;
        Ok(())
    }

    fn put_char(&mut self, c: u32) -> Result<(), Problem> {
        if c < 0x80 {
            self.put(c as u8, TEXT)
        } else if c < 0x800 {
            self.put(0xC0 | (c >> 6) as u8, TEXT)?;
            self.put(0x80 | (c & 0x3F) as u8, TEXT)
        } else if c < 0x10000 {
            self.put(0xE0 | (c >> 12) as u8, TEXT)?;
            self.put(0x80 | ((c >> 6) & 0x3F) as u8, TEXT)?;
            self.put(0x80 | (c & 0x3F) as u8, TEXT)
        } else {
            self.put(0xF0 | (c >> 18) as u8, TEXT)?;
            self.put(0x80 | ((c >> 12) & 0x3F) as u8, TEXT)?;
            self.put(0x80 | ((c >> 6) & 0x3F) as u8, TEXT)?;
            self.put(0x80 | (c & 0x3F) as u8, TEXT)
        }
    }

    pub fn token(&mut self, system: &mut System) -> Result<(), Problem> {
        self.dot = self.token.kind == Kind::Punctuation && self.text() == b".";
        self.whitespace(system)?;
        self.text_length = 0;
        if self.slash {
            let at = self.slash_at;
            self.token = Token::new(Kind::Punctuation, at);
            return self.punctuation(system, b'/');
        }
        let start = self.position;
        self.token = Token::new(Kind::End, start);
        match self.peek(system)? {
            None => Ok(()),
            Some(c) if letter(c) => self.identifier(system),
            Some(c) if c.is_ascii_digit() => self.number(system),
            Some(b'\'') => self.lifetime(system),
            Some(b'"') => self.string(system, false),
            Some(_) => {
                let c = match self.take(system)? {
                    Some(c) => c,
                    None => return Ok(()),
                };
                self.token.kind = Kind::Punctuation;
                self.punctuation(system, c)
            }
        }
    }

    fn whitespace(&mut self, system: &mut System) -> Result<(), Problem> {
        self.slash = false;
        self.stray();
        loop {
            match self.peek(system)? {
                Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r') => {
                    self.take(system)?;
                }
                Some(b'/') => {
                    let at = self.position;
                    self.take(system)?;
                    match self.peek(system)? {
                        Some(b'/') => self.comment(system, false, at)?,
                        Some(b'*') => self.comment(system, true, at)?,
                        _ => {
                            self.slash = true;
                            self.slash_at = at;
                            return Ok(());
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn comment(&mut self, system: &mut System, block: bool, at: Position) -> Result<(), Problem> {
        self.take(system)?;
        if !block {
            loop {
                match self.take(system)? {
                    None | Some(b'\n') => return Ok(()),
                    Some(_) => {}
                }
            }
        }
        let mut text = [0u8; NOTE_LENGTH];
        let mut n = 0;
        let mut depth = 1;
        while depth > 0 {
            let c = self.take(system)?;
            if let Some(b) = c {
                if n < NOTE_LENGTH {
                    text[n] = b;
                }
                n += 1;
            }
            match c {
                None => return Err(self.fail(at, &[b"end of input inside a block comment"])),
                Some(b'*') => {
                    if self.accept(system, b'/')? {
                        depth -= 1;
                    }
                }
                Some(b'/') => {
                    if self.accept(system, b'*')? {
                        depth += 1;
                        n = NOTE_LENGTH + 1;
                    }
                }
                Some(_) => {}
            }
        }
        if n <= NOTE_LENGTH && n > 0 && read_note(&text[..n - 1]).is_some() {
            self.stray();
            self.note[..n - 1].copy_from_slice(&text[..n - 1]);
            self.note_length = n - 1;
            self.note_at = at;
            self.note_end = self.position.offset;
        }
        Ok(())
    }

    fn identifier(&mut self, system: &mut System) -> Result<(), Problem> {
        let start = self.token.start;
        while let Some(c) = self.peek(system)? {
            if !subsequent(c) {
                break;
            }
            self.take(system)?;
            self.put(c, TOKEN_LIMIT)?;
        }
        if self.text() == b"b" {
            match self.peek(system)? {
                Some(b'\'') => {
                    self.text_length = 0;
                    self.take(system)?;
                    return self.character(system, true);
                }
                Some(b'"') => {
                    self.text_length = 0;
                    return self.string(system, true);
                }
                _ => {}
            }
        }
        if self.text() == b"c" && self.peek(system)? == Some(b'"') {
            self.text_length = 0;
            return self.string(system, false);
        }
        if (self.text() == b"r" || self.text() == b"br" || self.text() == b"cr")
            && (self.peek(system)? == Some(b'"') || self.peek(system)? == Some(b'#'))
        {
            let byte = self.text() == b"br";
            let raw_ident = self.text() == b"r" && self.peek(system)? == Some(b'#') && {
                let after = self.input.position() + 1;
                match self.input.byte(system, after) {
                    Ok(Some(c)) => letter(c),
                    _ => false,
                }
            };
            if raw_ident {
                self.take(system)?;
                self.text_length = 0;
                while let Some(c) = self.peek(system)? {
                    if !subsequent(c) {
                        break;
                    }
                    self.take(system)?;
                    self.put(c, TOKEN_LIMIT)?;
                }
                self.token.kind = Kind::Identifier;
                self.token.length = self.position.offset - start.offset;
                return Ok(());
            }
            self.text_length = 0;
            return self.raw_string(system, byte);
        }
        self.token.kind = if keyword(self.text(), self.edition) {
            Kind::Keyword
        } else {
            Kind::Identifier
        };
        self.token.length = self.position.offset - start.offset;
        Ok(())
    }

    fn lifetime(&mut self, system: &mut System) -> Result<(), Problem> {
        let start = self.token.start;
        self.take(system)?;
        match self.peek(system)? {
            Some(c) if letter(c) => {
                self.take(system)?;
                if self.peek(system)? == Some(b'\'') {
                    self.take(system)?;
                    self.token.kind = Kind::Character;
                    self.token.value = c as u128;
                    self.token.length = self.position.offset - start.offset;
                    return Ok(());
                }
                self.put(c, TOKEN_LIMIT)?;
                while let Some(c) = self.peek(system)? {
                    if !subsequent(c) {
                        break;
                    }
                    self.take(system)?;
                    self.put(c, TOKEN_LIMIT)?;
                }
                self.token.kind = Kind::Lifetime;
                self.token.length = self.position.offset - start.offset;
                Ok(())
            }
            _ => self.character(system, false),
        }
    }

    fn character(&mut self, system: &mut System, byte: bool) -> Result<(), Problem> {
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

    fn string(&mut self, system: &mut System, byte: bool) -> Result<(), Problem> {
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

    fn raw_string(&mut self, system: &mut System, byte: bool) -> Result<(), Problem> {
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

    fn number(&mut self, system: &mut System) -> Result<(), Problem> {
        let start = self.token.start;
        let mut radix: u32 = 10;
        let mut value: u128 = 0;
        let mut digits = 0;
        let mut raw = [0u8; TOKEN_LIMIT];
        let mut raw_len = 0;
        let mut overflow = false;
        if self.peek(system)? == Some(b'0') {
            self.take(system)?;
            digits = 1;
            raw[raw_len] = b'0';
            raw_len += 1;
            match self.peek(system)? {
                Some(b'x') => radix = 16,
                Some(b'o') => radix = 8,
                Some(b'b') => radix = 2,
                _ => {}
            }
            if radix != 10 {
                self.take(system)?;
                digits = 0;
                raw_len = 0;
            }
        }
        while let Some(c) = self.peek(system)? {
            let d = if c == b'_' {
                self.take(system)?;
                continue;
            } else if c.is_ascii_digit() {
                (c - b'0') as u32
            } else if radix == 16 && (b'a'..=b'f').contains(&c) {
                (c - b'a') as u32 + 10
            } else if radix == 16 && (b'A'..=b'F').contains(&c) {
                (c - b'A') as u32 + 10
            } else {
                break;
            };
            if d >= radix {
                return Err(self.fail(start, &[b"digit out of range for the radix"]));
            }
            self.take(system)?;
            if radix == 10 && raw_len < TOKEN_LIMIT {
                raw[raw_len] = c;
                raw_len += 1;
            }
            if !overflow {
                match value.checked_mul(radix as u128) {
                    Some(v) => match v.checked_add(d as u128) {
                        Some(v) => value = v,
                        None => overflow = true,
                    },
                    None => overflow = true,
                }
            }
            digits += 1;
        }
        if digits == 0 {
            return Err(self.fail(start, &[b"integer literal without digits"]));
        }
        let mut is_float = false;
        if !self.dot && radix == 10 && self.peek(system)? == Some(b'.') {
            let after = self.input.position() + 1;
            if let Ok(Some(c)) = self.input.byte(system, after)
                && c.is_ascii_digit()
            {
                is_float = true;
                self.take(system)?;
                if raw_len < TOKEN_LIMIT {
                    raw[raw_len] = b'.';
                    raw_len += 1;
                }
                while let Some(c) = self.peek(system)? {
                    if c == b'_' {
                        self.take(system)?;
                        continue;
                    }
                    if !c.is_ascii_digit() {
                        break;
                    }
                    self.take(system)?;
                    if raw_len < TOKEN_LIMIT {
                        raw[raw_len] = c;
                        raw_len += 1;
                    }
                }
            }
        }
        if !self.dot
            && radix == 10
            && (self.peek(system)? == Some(b'e') || self.peek(system)? == Some(b'E'))
        {
            is_float = true;
            let e = match self.take(system)? {
                Some(b) => b,
                None => b'e',
            };
            if raw_len < TOKEN_LIMIT {
                raw[raw_len] = e;
                raw_len += 1;
            }
            if (self.peek(system)? == Some(b'+') || self.peek(system)? == Some(b'-'))
                && let Some(s) = self.take(system)?
                && raw_len < TOKEN_LIMIT
            {
                raw[raw_len] = s;
                raw_len += 1;
            }
            let mut exp_digits = 0;
            while let Some(c) = self.peek(system)? {
                if c == b'_' {
                    self.take(system)?;
                    continue;
                }
                if !c.is_ascii_digit() {
                    break;
                }
                self.take(system)?;
                if raw_len < TOKEN_LIMIT {
                    raw[raw_len] = c;
                    raw_len += 1;
                }
                exp_digits += 1;
            }
            if exp_digits == 0 {
                return Err(self.fail(start, &[b"float exponent without digits"]));
            }
        }
        while let Some(c) = self.peek(system)? {
            if !subsequent(c) {
                break;
            }
            self.take(system)?;
            self.put(c, TOKEN_LIMIT)?;
        }
        if self.text() == b"f32" || self.text() == b"f64" {
            if !is_float && raw_len + 2 <= TOKEN_LIMIT {
                raw[raw_len] = b'.';
                raw[raw_len + 1] = b'0';
                raw_len += 2;
            }
            is_float = true;
        }
        if is_float {
            let mut suf = [0u8; 8];
            let sl = self.text_length;
            if sl > 0 && self.text() != b"f32" && self.text() != b"f64" {
                return Err(self.fail(start, &[b"bad number suffix"]));
            }
            if sl > 0 {
                suf[..sl].copy_from_slice(&self.text[..sl]);
            }
            self.text_length = 0;
            let mut i = 0;
            while i < raw_len {
                self.put(raw[i], TOKEN_LIMIT)?;
                i += 1;
            }
            i = 0;
            while i < sl {
                self.put(suf[i], TOKEN_LIMIT)?;
                i += 1;
            }
            self.token.kind = Kind::Float;
            self.token.length = self.position.offset - start.offset;
            return Ok(());
        }
        if overflow {
            return Err(self.fail(start, &[b"integer literal too large"]));
        }
        if self.text_length > 0 {
            let mut ok = false;
            let mut i = 0;
            while i < SUFFIXES.len() {
                if SUFFIXES[i] == self.text() {
                    ok = true;
                }
                i += 1;
            }
            if !ok {
                return Err(self.fail(start, &[b"bad number suffix"]));
            }
        }
        self.token.kind = Kind::Number;
        self.token.value = value;
        self.token.length = self.position.offset - start.offset;
        Ok(())
    }

    fn punctuation(&mut self, system: &mut System, first: u8) -> Result<(), Problem> {
        let start = self.token.start;
        self.slash = false;
        self.put(first, TOKEN_LIMIT)?;
        let next = self.peek(system)?;
        let second: &[u8] = match (first, next) {
            (b':', Some(b':')) => b":",
            (b'-', Some(b'>')) | (b'=', Some(b'>')) => b">",
            (b'=', Some(b'='))
            | (b'!', Some(b'='))
            | (b'<', Some(b'='))
            | (b'+', Some(b'='))
            | (b'-', Some(b'='))
            | (b'*', Some(b'='))
            | (b'/', Some(b'='))
            | (b'%', Some(b'='))
            | (b'^', Some(b'='))
            | (b'&', Some(b'='))
            | (b'|', Some(b'=')) => b"=",
            (b'>', Some(b'=')) if self.angles == 0 => b"=",
            (b'<', Some(b'<')) => b"<",
            (b'>', Some(b'>')) if self.angles == 0 => b">",
            (b'&', Some(b'&')) => b"&",
            (b'|', Some(b'|')) => b"|",
            (b'.', Some(b'.')) => b".",
            (b'#', Some(b'!')) => b"!",
            (b'#', Some(b'"')) | (b'#', Some(b'#')) if self.edition == Edition::Rust2024 => {
                return Err(self.fail(
                    start,
                    &[b"`#\"` and `##` are reserved (guarded strings) in edition 2024"],
                ));
            }
            (b'(', _) | (b')', _) | (b'[', _) | (b']', _) | (b'{', _) | (b'}', _) => b"",
            (b',', _) | (b';', _) | (b'?', _) | (b'@', _) | (b'.', _) | (b':', _) => b"",
            (b'+', _) | (b'-', _) | (b'*', _) | (b'/', _) | (b'%', _) | (b'^', _) => b"",
            (b'!', _) | (b'=', _) | (b'<', _) | (b'>', _) | (b'&', _) | (b'|', _) => b"",
            (b'#', _) | (b'$', _) | (b'~', _) => b"",
            _ => return Err(self.fail(start, &[b"unexpected character"])),
        };
        if !second.is_empty() {
            self.take(system)?;
            self.put(second[0], TOKEN_LIMIT)?;
            let third = self.peek(system)?;
            let text = self.text();
            let joined = (third == Some(b'=') && (text == b"<<" || text == b">>" || text == b".."))
                || (third == Some(b'.') && text == b"..");
            if joined && let Some(c) = self.take(system)? {
                self.put(c, TOKEN_LIMIT)?;
            }
        }
        self.token.kind = Kind::Punctuation;
        self.token.length = self.position.offset - start.offset;
        Ok(())
    }
}
