// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod numbers;
mod strings;

use cap_common::export::lower::{NOTE_LENGTH, read_note};
use cap_common::lisp::position::Position;
use cap_common::system::system::System;
use cap_common::window::input::Input;

use crate::edition::Edition;
use crate::keyword::keyword;
use crate::kind::Kind;
use crate::problem::Problem;
use crate::report::Report;
use crate::token::Token;

pub const STRAYS: usize = 16;
pub const TEXT: usize = 65536;
pub const TOKEN_LIMIT: usize = 1024;

pub struct Lexer {
    pub(crate) input: Input,
    pub(crate) edition: Edition,
    pub(crate) report: Report,
    pub(crate) position: Position,
    pub(crate) token: Token,
    pub(crate) text: [u8; TEXT],
    pub(crate) text_length: usize,
    pub(crate) angles: u32,
    dot: bool,
    slash: bool,
    slash_at: Position,
    pub(crate) note: [u8; NOTE_LENGTH],
    pub(crate) note_length: usize,
    pub(crate) note_at: Position,
    pub(crate) note_end: u64,
    pub(crate) strays: [Position; STRAYS],
    pub(crate) stray_count: usize,
}

impl Lexer {
    fn accept(&mut self, system: &mut System, c: u8) -> Result<bool, Problem> {
        if self.peek(system)? == Some(c) {
            self.take(system)?;
            return Ok(true);
        }
        Ok(false)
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

    fn fail(&mut self, at: Position, parts: &[&[u8]]) -> Problem {
        self.report.problem(b"X006", at, 1, parts)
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

    pub fn text(&self) -> &[u8] {
        &self.text[..self.text_length]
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
}

fn letter(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn subsequent(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}
