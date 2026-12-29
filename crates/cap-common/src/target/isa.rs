// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::text::byte_stream::ByteStream;

use super::extensions::Extensions;
use super::problem::Problem;

pub const LETTERS: &[u8] = b"mafdqlcbjtpvnhy";

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Isa {
    pub bits: u32,
    pub embedded: bool,
    pub extensions: Extensions,
}

impl Isa {
    pub fn base(&self) -> &'static [u8] {
        match (self.bits, self.embedded) {
            (32, true) => b"rv32e",
            (32, false) => b"rv32i",
            (_, true) => b"rv64e",
            _ => b"rv64i",
        }
    }

    pub fn extend(&mut self, text: &[u8], at: usize) -> Result<(), Problem> {
        let mut stream = ByteStream::new(text);
        let _ = stream.advance(at);
        self.parse_extensions(text, &mut stream)
    }

    pub fn extension(&mut self, name: &[u8]) -> bool {
        self.extensions.add(name)
    }

    pub fn isa_string(&self, out: &mut [u8]) -> usize {
        let mut n = 0;
        let base = self.base();
        out[..5].copy_from_slice(base);
        n += 5;
        let mut i = 0;
        while i < LETTERS.len() {
            if self.extensions.has(&LETTERS[i..i + 1]) && n < out.len() {
                out[n] = LETTERS[i];
                n += 1;
            }
            i += 1;
        }
        let groups = b"zsx";
        let mut g = 0;
        while g < 3 {
            let mut last: [u8; 32] = [0; 32];
            let mut last_length = 0;
            let mut first = true;
            loop {
                let mut best: Option<usize> = None;
                let mut k = 0;
                while k < self.extensions.length() {
                    let name = self.extensions.get(k);
                    if name.len() > 1
                        && name[0] == groups[g]
                        && (first || name > &last[..last_length])
                        && (best.is_none() || name < self.extensions.get(best.unwrap_or(0)))
                    {
                        best = Some(k);
                    }
                    k += 1;
                }
                let k = match best {
                    Some(k) => k,
                    None => break,
                };
                let name = self.extensions.get(k);
                if n + 1 + name.len() <= out.len() {
                    out[n] = b'_';
                    out[n + 1..n + 1 + name.len()].copy_from_slice(name);
                    n += 1 + name.len();
                }
                last[..name.len()].copy_from_slice(name);
                last_length = name.len();
                first = false;
            }
            g += 1;
        }
        n
    }

    pub fn new(bits: u32) -> Isa {
        Isa {
            bits,
            embedded: false,
            extensions: Extensions::new(),
        }
    }

    pub fn parse(text: &[u8]) -> Result<Option<Isa>, Problem> {
        let mut stream = ByteStream::new(text);
        Isa::parse_isa_string(text, &mut stream)
    }

    pub fn parse_isa_string(
        text: &[u8],
        stream: &mut ByteStream<'_>,
    ) -> Result<Option<Isa>, Problem> {
        let mark = *stream;
        if stream.remaining_len() < 5 || !stream.eat(b"rv") {
            *stream = mark;
            return Ok(None);
        }
        let bits = if stream.eat(b"32") {
            32
        } else if stream.eat(b"64") {
            64
        } else {
            *stream = mark;
            return Ok(None);
        };
        let mut isa = Isa::new(bits);
        isa.parse_base_letter(text, stream)?;
        isa.parse_extensions(text, stream)?;
        Ok(Some(isa))
    }

    fn parse_base_letter(
        &mut self,
        text: &[u8],
        stream: &mut ByteStream<'_>,
    ) -> Result<(), Problem> {
        match stream.next() {
            Some(b'i') => {
                self.extension(b"i");
                Ok(())
            }
            Some(b'e') => {
                self.embedded = true;
                self.extension(b"e");
                Ok(())
            }
            Some(b'g') => {
                self.extension(b"i");
                self.extension(b"m");
                self.extension(b"a");
                self.extension(b"f");
                self.extension(b"d");
                self.extension(b"zicsr");
                self.extension(b"zifencei");
                Ok(())
            }
            _ => Err(bad(text, b"the base letter must be i, e or g")),
        }
    }

    fn parse_extension(
        &mut self,
        text: &[u8],
        stream: &mut ByteStream<'_>,
    ) -> Result<(), Problem> {
        match stream.peek() {
            Some(b'z') | Some(b's') | Some(b'x') => self.parse_multi_extension(text, stream),
            Some(_) => self.parse_single_extension(text, stream),
            None => Ok(()),
        }
    }

    fn parse_extensions(
        &mut self,
        text: &[u8],
        stream: &mut ByteStream<'_>,
    ) -> Result<(), Problem> {
        while !stream.is_empty() {
            if stream.eat_byte(b'_') {
                continue;
            }
            self.parse_extension(text, stream)?;
        }
        Ok(())
    }

    fn parse_multi_extension(
        &mut self,
        text: &[u8],
        stream: &mut ByteStream<'_>,
    ) -> Result<(), Problem> {
        let start = stream.offset();
        while let Some(c) = stream.peek() {
            if c == b'_' {
                break;
            }
            if !is_lower_or_digit(c) {
                return Err(bad(
                    text,
                    b"extension names are lower-case letters and digits",
                ));
            }
            let _ = stream.advance(1);
        }
        let name = stream.slice_from(start);
        if name.len() < 2 || !self.extension(name) {
            return Err(bad(text, b"bad multi-letter extension"));
        }
        Ok(())
    }

    fn parse_single_extension(
        &mut self,
        text: &[u8],
        stream: &mut ByteStream<'_>,
    ) -> Result<(), Problem> {
        let start = stream.offset();
        let b = match stream.next() {
            Some(b) => b,
            None => return Err(bad(text, b"unknown single-letter extension")),
        };
        if !letter(b) {
            return Err(bad(text, b"unknown single-letter extension"));
        }
        if let Some(next) = stream.peek()
            && next.is_ascii_digit()
        {
            return Err(bad(text, b"extension versions are not supported"));
        }
        let name = stream.slice_from(start);
        self.extension(name);
        Ok(())
    }
}

fn bad(text: &[u8], why: &[u8]) -> Problem {
    Problem::new(b"C004", &[b"ISA string `", text, b"`: ", why])
}

fn is_lower_or_digit(c: u8) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit()
}

fn letter(b: u8) -> bool {
    let mut i = 0;
    while i < LETTERS.len() {
        if LETTERS[i] == b {
            return true;
        }
        i += 1;
    }
    false
}
