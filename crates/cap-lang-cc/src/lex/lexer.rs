// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;

use super::keyword::Keyword;
use super::kind::Kind;
use super::source::Source;
use super::token::{TEXT, Token, WORD};

pub const KEPT: usize = 1024;

pub struct Lexer {
    pub source: Source,
    first: bool,
    pub directive: bool,
    pub skipping: bool,
    pub assembly: bool,
    pub keep: bool,
    pub kept: [u8; KEPT],
    pub kept_length: usize,
}

impl Lexer {
    pub fn character_constant(
        &mut self,
        system: &mut System,
        text: &mut [u8; TEXT],
        t: &mut Token,
        from: usize,
    ) -> Result<(), Error> {
        t.kind = Kind::Character;
        self.quoted(system, text, t, from, b'\'')
    }

    pub fn comment(&mut self, system: &mut System) -> Result<(), Error> {
        let at = self.start(Kind::Other, false);
        self.take(system)?;
        self.keep_byte(b'/');
        let block = self.take(system)? == Some(b'*');
        self.keep_byte(if block { b'*' } else { b'/' });
        if !block {
            loop {
                match self.peek(system)? {
                    None | Some(b'\n') => return Ok(()),
                    Some(c) => {
                        self.take(system)?;
                        self.keep_byte(c);
                    }
                }
            }
        }
        let mut star = false;
        loop {
            match self.take(system)? {
                None => {
                    return Err(Error::at(b"X007", &at, &[b"unterminated comment"]));
                }
                Some(b'/') if star => {
                    self.keep_byte(b'/');
                    return Ok(());
                }
                Some(c) => {
                    self.keep_byte(c);
                    star = c == b'*';
                }
            }
        }
    }

    pub fn identifier(
        &mut self,
        system: &mut System,
        text: &mut [u8; TEXT],
        t: &mut Token,
    ) -> Result<(), Error> {
        let mut n = 0;
        while let Some(b) = self.peek(system)? {
            if !word_byte(b) {
                break;
            }
            put(text, &mut n, b, WORD, t)?;
            self.take(system)?;
        }
        t.kind = Kind::Identifier;
        t.keyword = Keyword::None;
        t.length = n;
        let prefix = &text[..n] == b"L" || &text[..n] == b"u" || &text[..n] == b"U";
        match self.peek(system)? {
            Some(b'"') if prefix || &text[..n] == b"u8" => self.string_literal(system, text, t, n),
            Some(b'\'') if prefix => self.character_constant(system, text, t, n),
            _ => Ok(()),
        }
    }

    pub fn new(source: Source) -> Lexer {
        Lexer {
            source,
            first: true,
            directive: false,
            skipping: false,
            assembly: false,
            keep: false,
            kept: [0; KEPT],
            kept_length: 0,
        }
    }

    pub fn pp_number(
        &mut self,
        system: &mut System,
        text: &mut [u8; TEXT],
        t: &mut Token,
        from: usize,
    ) -> Result<(), Error> {
        let mut n = from;
        let mut last = 0u8;
        while let Some(b) = self.peek(system)? {
            if b == b'\'' {
                match self.source.second(system)? {
                    Some(c) if word_byte(c) => {
                        self.take(system)?;
                        last = b;
                        continue;
                    }
                    _ => break,
                }
            }
            let sign = (b == b'+' || b == b'-')
                && (last == b'e' || last == b'E' || last == b'p' || last == b'P');
            if !(word_byte(b) || b == b'.' || sign) {
                break;
            }
            put(text, &mut n, b, WORD, t)?;
            self.take(system)?;
            last = b;
        }
        t.kind = Kind::Number;
        t.length = n;
        Ok(())
    }

    pub fn punctuator(
        &mut self,
        system: &mut System,
        text: &mut [u8; TEXT],
        t: &mut Token,
    ) -> Result<(), Error> {
        let b = match self.take(system)? {
            Some(b) => b,
            None => return Ok(()),
        };
        let next = self.peek(system)?;
        let c = match next {
            Some(c) => c,
            None => 0,
        };
        let mut spelling: &[u8] = &[];
        let mut extra = 0;
        match b {
            b'[' if c == b'[' => {
                spelling = b"[[";
                extra = 1;
            }
            b'[' | b']' | b'(' | b')' | b'{' | b'}' | b'?' | b';' | b',' | b'~' => {}
            b'.' => {
                if c == b'.' && self.source.second(system)? == Some(b'.') {
                    spelling = b"...";
                    extra = 2;
                }
            }
            b'-' if c == b'>' || c == b'-' || c == b'=' => extra = 1,
            b'+' if c == b'+' || c == b'=' => extra = 1,
            b'&' if c == b'&' || c == b'=' => extra = 1,
            b'|' if c == b'|' || c == b'=' => extra = 1,
            b'*' | b'/' | b'=' | b'!' | b'^' if c == b'=' => extra = 1,
            b'#' if c == b'#' => extra = 1,
            b'<' | b'>' if c == b => {
                self.take(system)?;
                if self.peek(system)? == Some(b'=') {
                    self.take(system)?;
                    spelling = if b == b'<' { b"<<=" } else { b">>=" };
                } else {
                    spelling = if b == b'<' { b"<<" } else { b">>" };
                }
            }
            b'<' | b'>' if c == b'=' => extra = 1,
            b'<' if c == b':' => {
                spelling = b"[";
                extra = 1;
            }
            b'<' if c == b'%' => {
                spelling = b"{";
                extra = 1;
            }
            b':' if c == b'>' => {
                spelling = b"]";
                extra = 1;
            }
            b'%' if c == b'>' => {
                spelling = b"}";
                extra = 1;
            }
            b'%' if c == b':' => {
                self.take(system)?;
                if self.peek(system)? == Some(b'%') && self.source.second(system)? == Some(b':') {
                    self.take(system)?;
                    self.take(system)?;
                    spelling = b"##";
                } else {
                    spelling = b"#";
                }
            }
            b'%' if c == b'=' => extra = 1,
            _ => {}
        }
        let mut n = 0;
        if spelling.is_empty() {
            text[0] = b;
            n = 1;
            if extra == 1 {
                text[1] = c;
                n = 2;
            }
        } else {
            while n < spelling.len() {
                text[n] = spelling[n];
                n += 1;
            }
        }
        while extra > 0 {
            self.take(system)?;
            extra -= 1;
        }
        t.kind = Kind::Punctuator;
        if n == 1 && !(b.is_ascii_punctuation()) {
            t.kind = Kind::Other;
        }
        if n == 1 && (b == b'@' || b == b'`' || b == b'\\') {
            t.kind = Kind::Other;
        }
        t.length = n;
        Ok(())
    }

    pub fn string_literal(
        &mut self,
        system: &mut System,
        text: &mut [u8; TEXT],
        t: &mut Token,
        from: usize,
    ) -> Result<(), Error> {
        t.kind = Kind::StringLiteral;
        self.quoted(system, text, t, from, b'"')
    }

    pub fn token(&mut self, system: &mut System, text: &mut [u8; TEXT]) -> Result<Token, Error> {
        let mut space = false;
        loop {
            let b = match self.peek(system)? {
                Some(b) => b,
                None => {
                    let kind = if self.directive {
                        Kind::Line
                    } else {
                        Kind::End
                    };
                    self.directive = false;
                    let t = self.start(kind, space);
                    self.first = true;
                    return Ok(t);
                }
            };
            if b == b'\n' {
                if self.directive {
                    let t = self.start(Kind::Line, space);
                    self.take(system)?;
                    self.directive = false;
                    self.first = true;
                    return Ok(t);
                }
                self.take(system)?;
                self.first = true;
                space = true;
                continue;
            }
            if b == b' ' || b == b'\t' || b == b'\r' || b == 0x0b || b == 0x0c {
                self.take(system)?;
                space = true;
                continue;
            }
            if b == b'/' {
                let second = self.source.second(system)?;
                if second == Some(b'*') || second == Some(b'/') {
                    self.comment(system)?;
                    space = true;
                    continue;
                }
            }
            break;
        }
        let mut t = self.start(Kind::Punctuator, space);
        self.first = false;
        let b = match self.peek(system)? {
            Some(b) => b,
            None => return Ok(t),
        };
        if letter(b) {
            self.identifier(system, text, &mut t)?;
        } else if b.is_ascii_digit() {
            self.pp_number(system, text, &mut t, 0)?;
        } else if b == b'.' {
            match self.source.second(system)? {
                Some(d) if d.is_ascii_digit() => self.pp_number(system, text, &mut t, 0)?,
                _ => self.punctuator(system, text, &mut t)?,
            }
        } else if b == b'"' {
            self.string_literal(system, text, &mut t, 0)?;
        } else if b == b'\'' {
            self.character_constant(system, text, &mut t, 0)?;
        } else {
            self.punctuator(system, text, &mut t)?;
        }
        Ok(t)
    }

    fn keep_byte(&mut self, b: u8) {
        if self.keep && !self.directive && self.kept_length < KEPT {
            self.kept[self.kept_length] = b;
            self.kept_length += 1;
        }
    }

    fn peek(&mut self, system: &mut System) -> Result<Option<u8>, Error> {
        self.source.peek(system)
    }

    fn quoted(
        &mut self,
        system: &mut System,
        text: &mut [u8; TEXT],
        t: &mut Token,
        from: usize,
        quote: u8,
    ) -> Result<(), Error> {
        let mut n = from;
        put(text, &mut n, quote, TEXT, t)?;
        self.take(system)?;
        loop {
            let b = match self.peek(system)? {
                None | Some(b'\n') => {
                    if self.skipping || self.assembly {
                        t.kind = Kind::Other;
                        t.length = n;
                        return Ok(());
                    }
                    let what: &[u8] = if quote == b'"' {
                        b"missing terminating \" character"
                    } else {
                        b"missing terminating ' character"
                    };
                    return Err(Error::at(b"X007", t, &[what]));
                }
                Some(b) => b,
            };
            put(text, &mut n, b, TEXT, t)?;
            self.take(system)?;
            if b == quote {
                break;
            }
            if b == b'\\'
                && let Some(c) = self.peek(system)?
                && c != b'\n'
            {
                put(text, &mut n, c, TEXT, t)?;
                self.take(system)?;
            }
        }
        t.length = n;
        Ok(())
    }

    fn start(&self, kind: Kind, space: bool) -> Token {
        let mut t = Token::new(kind);
        t.space = space;
        t.first = self.first;
        t.file = self.source.file;
        t.line = self.source.presumed();
        t.column = self.source.column;
        t.offset = self.source.offset();
        t
    }

    fn take(&mut self, system: &mut System) -> Result<Option<u8>, Error> {
        self.source.next(system)
    }
}

fn letter(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

fn put(text: &mut [u8; TEXT], n: &mut usize, b: u8, limit: usize, at: &Token) -> Result<(), Error> {
    if *n >= limit {
        return Err(Error::at(b"R010", at, &[b"token longer than the limit"]));
    }
    text[*n] = b;
    *n += 1;
    Ok(())
}

pub(crate) fn word_byte(b: u8) -> bool {
    letter(b) || b.is_ascii_digit()
}
