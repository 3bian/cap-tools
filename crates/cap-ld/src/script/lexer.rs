// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::byte_stream::ByteStream;
use crate::script::unsupported::Unsupported;
use super::{Kind, Script, Token};

impl Script {
    pub(super) fn expect(&mut self, s: &[u8]) -> Result<Token, Unsupported> {
        let t = self.next_token();
        if !self.is(&t, s) {
            return Err(self.unsupported(b"syntax this reader does not know", &t));
        }
        Ok(t)
    }

    pub(super) fn is(&self, t: &Token, s: &[u8]) -> bool {
        &self.text[t.start..t.end] == s
    }

    pub(super) fn next_token(&mut self) -> Token {
        if let Some(t) = self.peeked {
            self.peeked = None;
            return t;
        }
        let mut stream = ByteStream::new(&self.text[self.at..self.length]);
        loop {
            while let Some(b) = stream.peek() {
                if !b.is_ascii_whitespace() {
                    break;
                }
                if b == b'\n' {
                    self.line += 1;
                }
                stream.next();
            }
            if stream.eat(b"/*") {
                while !stream.is_empty() && !stream.eat(b"*/") {
                    if stream.next() == Some(b'\n') {
                        self.line += 1;
                    }
                }
                continue;
            }
            break;
        }
        self.at += stream.offset();
        if stream.is_empty() {
            return Token {
                end: self.length,
                kind: Kind::End,
                line: self.line,
                start: self.length,
            };
        }
        let base = self.at;
        let mut tok = ByteStream::new(&self.text[base..self.length]);
        let c = match tok.peek() {
            Some(b) => b,
            None => {
                return Token {
                    end: self.length,
                    kind: Kind::End,
                    line: self.line,
                    start: self.length,
                };
            }
        };
        if tok.eat_byte(b'"') {
            let line = self.line;
            let inner = base + tok.offset();
            while let Some(b) = tok.peek() {
                if b == b'"' {
                    break;
                }
                if b == b'\n' {
                    self.line += 1;
                }
                tok.next();
            }
            let end = base + tok.offset();
            let _ = tok.eat_byte(b'"');
            self.at = base + tok.offset();
            return Token {
                end,
                kind: Kind::Word,
                line,
                start: inner,
            };
        }
        if tok.eat(b"/DISCARD/") {
            self.at = base + tok.offset();
            return Token {
                end: self.at,
                kind: Kind::Word,
                line: self.line,
                start: base,
            };
        }
        if is_word_not_slash(c) {
            let _ = tok.take_while(is_word_not_slash);
            self.at = base + tok.offset();
            return Token {
                end: self.at,
                kind: Kind::Word,
                line: self.line,
                start: base,
            };
        }
        tok.next();
        self.at = base + tok.offset();
        Token {
            end: self.at,
            kind: Kind::Punctuation,
            line: self.line,
            start: base,
        }
    }

    pub(super) fn peek_token(&mut self) -> Token {
        let t = self.next_token();
        self.peeked = Some(t);
        t
    }

    pub(super) fn skip_parens(&mut self) -> Result<(), Unsupported> {
        self.expect(b"(")?;
        let mut depth = 1u32;
        while depth > 0 {
            let u = self.next_token();
            if u.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed parenthesis", &u));
            }
            if self.is(&u, b"(") {
                depth += 1;
            } else if self.is(&u, b")") {
                depth -= 1;
            }
        }
        Ok(())
    }

    pub(super) fn unsupported(&self, feature: &'static [u8], t: &Token) -> Unsupported {
        Unsupported::new(feature, t.line, t.start, t.end)
    }
}

pub(super) fn is_number(s: &[u8]) -> bool {
    parse_u64(s).is_some()
}

fn is_word_not_slash(c: u8) -> bool {
    c.is_ascii_alphanumeric()
        || c == b'_'
        || c == b'.'
        || c == b'$'
        || c == b'*'
        || c == b'?'
        || c == b'-'
        || c == b'['
        || c == b']'
        || c == b'~'
}

pub(super) fn parse_u64(s: &[u8]) -> Option<u64> {
    if s.is_empty() {
        return None;
    }
    let mut stream = ByteStream::new(s);
    let neg = stream.eat_byte(b'-');
    if stream.is_empty() {
        return None;
    }
    let body = stream.remaining();
    let mut end = body.len();
    let mut mul = 1u64;
    if body[end - 1] == b'K' || body[end - 1] == b'k' {
        mul = 1024;
        end -= 1;
    } else if body[end - 1] == b'M' || body[end - 1] == b'm' {
        mul = 1024 * 1024;
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    let mut num = ByteStream::new(&body[..end]);
    let radix = if num.eat(b"0x") || num.eat(b"0X") {
        16u64
    } else {
        10u64
    };
    if num.is_empty() {
        return None;
    }
    let mut val = 0u64;
    while let Some(c) = num.next() {
        let d = if c.is_ascii_digit() {
            (c - b'0') as u64
        } else if radix == 16 && (b'a'..=b'f').contains(&c) {
            (c - b'a' + 10) as u64
        } else if radix == 16 && (b'A'..=b'F').contains(&c) {
            (c - b'A' + 10) as u64
        } else {
            return None;
        };
        if d >= radix {
            return None;
        }
        val = val.wrapping_mul(radix).wrapping_add(d);
    }
    let scaled = val.wrapping_mul(mul);
    Some(if neg {
        0u64.wrapping_sub(scaled)
    } else {
        scaled
    })
}
