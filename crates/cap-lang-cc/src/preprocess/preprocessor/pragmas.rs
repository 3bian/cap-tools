// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::kind::Kind;
use crate::lex::lexer::Lexer;
use crate::lex::source::{MEMORY, Source};
use crate::lex::token::{NO_NAME, TEXT, Token, WORD};
use crate::preprocess::includes::PATH;

use super::{PACK_STACK, Preprocessor, is};

impl Preprocessor {
    pub(super) fn pragma(&mut self, system: &mut System, at: &Token) -> Result<(), Error> {
        let first = self.raw(system)?;
        if first.kind == Kind::Line || first.kind == Kind::End {
            return Ok(());
        }
        let (word, n) = self.word(&first);
        if first.kind == Kind::Identifier {
            if &word[..n] == b"once" {
                let file = self.includes.files[self.includes.depth - 1];
                if file > 0 {
                    self.includes.set_once(system, file - 1)?;
                }
                return self.rest_of_line(system);
            }
            if &word[..n] == b"pack" {
                let mut line = [0u8; PATH];
                let (len, _) = self.expanded_line(system, &mut line)?;
                return self.pragma_pack(system, &line[..len], at);
            }
            if &word[..n] == b"STDC" {
                let k = self.raw(system)?;
                if k.kind == Kind::Line || k.kind == Kind::End {
                    return Ok(());
                }
                let (kw, kl) = self.word(&k);
                let v = self.raw(system)?;
                if v.kind == Kind::Line || v.kind == Kind::End {
                    return Ok(());
                }
                let (vw, vl) = self.word(&v);
                if k.kind == Kind::Identifier && v.kind == Kind::Identifier {
                    self.pragma_stdc(&kw[..kl], &vw[..vl]);
                }
                return self.rest_of_line(system);
            }
        }
        self.rest_of_line(system)
    }

    pub(super) fn pragma_operator(&mut self, system: &mut System, site: &Token) -> Result<(), Error> {
        let open = self.next(system)?;
        if !is(&self.text, &open, b"(") {
            return Err(Error::at(
                b"X007",
                site,
                &[b"_Pragma takes a parenthesized string literal"],
            ));
        }
        let s = self.next(system)?;
        if s.kind != Kind::StringLiteral {
            return Err(Error::at(
                b"X007",
                site,
                &[b"_Pragma takes a parenthesized string literal"],
            ));
        }
        let mut line = [0u8; MEMORY];
        let mut n = 0;
        let p = crate::lex::literal::Literal::prefix(&self.text[..s.length]);
        let mut i = p + 1;
        while i + 1 < s.length && n < MEMORY {
            if self.text[i] == b'\\' && (self.text[i + 1] == b'"' || self.text[i + 1] == b'\\') {
                i += 1;
            }
            line[n] = self.text[i];
            n += 1;
            i += 1;
        }
        let close = self.next(system)?;
        if !is(&self.text, &close, b")") {
            return Err(Error::at(
                b"X007",
                site,
                &[b"_Pragma takes a parenthesized string literal"],
            ));
        }
        let mut lexer = Lexer::new(Source::memory(&line[..n], site.file)?);
        let first = lexer.token(system, &mut self.text)?;
        if first.kind != Kind::Identifier {
            return Ok(());
        }
        let (word, m) = self.word(&first);
        if &word[..m] == b"once" {
            let file = self.includes.files[self.includes.depth - 1];
            if file > 0 {
                self.includes.set_once(system, file - 1)?;
            }
        } else if &word[..m] == b"pack" {
            let off = lexer.source.offset() as usize;
            let rest = if off <= n { &line[off..n] } else { b"" };
            self.pragma_pack(system, rest, site)?;
        } else if &word[..m] == b"STDC" {
            let mut buf = [0u8; TEXT];
            let k = lexer.token(system, &mut buf)?;
            let mut kw = [0u8; WORD];
            let kl = if k.length <= WORD { k.length } else { WORD };
            kw[..kl].copy_from_slice(&buf[..kl]);
            let v = lexer.token(system, &mut buf)?;
            let vl = if v.length <= WORD { v.length } else { WORD };
            let mut vw = [0u8; WORD];
            vw[..vl].copy_from_slice(&buf[..vl]);
            if k.kind == Kind::Identifier && v.kind == Kind::Identifier {
                self.pragma_stdc(&kw[..kl], &vw[..vl]);
            }
        }
        Ok(())
    }

    fn pragma_pack(&mut self, system: &mut System, rest: &[u8], at: &Token) -> Result<(), Error> {
        let mut lexer = Lexer::new(Source::memory(rest, at.file)?);
        let mut buf = [0u8; TEXT];
        let open = lexer.token(system, &mut buf)?;
        if !is(&buf, &open, b"(") {
            return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
        }
        let t = lexer.token(system, &mut buf)?;
        if is(&buf, &t, b")") {
            self.pack = 0;
            return Ok(());
        }
        if t.kind == Kind::Number {
            let align = parse_pack_align(&buf[..t.length], at)?;
            let close = lexer.token(system, &mut buf)?;
            if !is(&buf, &close, b")") {
                return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
            }
            self.pack = align;
            return Ok(());
        }
        if t.kind != Kind::Identifier {
            return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
        }
        let mut cmd = [0u8; WORD];
        let cl = if t.length <= WORD { t.length } else { WORD };
        cmd[..cl].copy_from_slice(&buf[..cl]);
        if &cmd[..cl] == b"show" {
            let close = lexer.token(system, &mut buf)?;
            if !is(&buf, &close, b")") {
                return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
            }
            return Ok(());
        }
        let push = &cmd[..cl] == b"push";
        let pop = &cmd[..cl] == b"pop";
        if !push && !pop {
            return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
        }
        let mut id = NO_NAME;
        let mut align: Option<u32> = None;
        loop {
            let u = lexer.token(system, &mut buf)?;
            if is(&buf, &u, b")") {
                break;
            }
            if !is(&buf, &u, b",") {
                return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
            }
            let v = lexer.token(system, &mut buf)?;
            if v.kind == Kind::Number {
                align = Some(parse_pack_align(&buf[..v.length], at)?);
            } else if v.kind == Kind::Identifier {
                let vl = if v.length <= WORD { v.length } else { WORD };
                let mut name = [0u8; WORD];
                name[..vl].copy_from_slice(&buf[..vl]);
                id = self.intern(system, &name[..vl])?;
            } else {
                return Err(Error::at(b"X007", at, &[b"malformed #pragma pack"]));
            }
        }
        if push {
            if self.pack_depth == PACK_STACK {
                return Err(Error::at(
                    b"R010",
                    at,
                    &[b"#pragma pack stack nested too deeply"],
                ));
            }
            self.pack_aligns[self.pack_depth] = self.pack;
            self.pack_ids[self.pack_depth] = id;
            self.pack_depth += 1;
            if let Some(a) = align {
                self.pack = a;
            }
        } else {
            if id != NO_NAME {
                let mut k = self.pack_depth;
                while k > 0 {
                    k -= 1;
                    if self.pack_ids[k] == id {
                        self.pack = self.pack_aligns[k];
                        self.pack_depth = k;
                        break;
                    }
                }
            } else if self.pack_depth > 0 {
                self.pack_depth -= 1;
                self.pack = self.pack_aligns[self.pack_depth];
            }
            if let Some(a) = align {
                self.pack = a;
            }
        }
        Ok(())
    }

    fn pragma_stdc(&mut self, kind: &[u8], state: &[u8]) {
        let val = match state {
            b"DEFAULT" => 0u8,
            b"OFF" => 1u8,
            b"ON" => 2u8,
            _ => return,
        };
        match kind {
            b"FENV_ACCESS" => self.fenv_access = val,
            b"FP_CONTRACT" => self.fp_contract = val,
            b"CX_LIMITED_RANGE" => self.cx_limited_range = val,
            _ => {}
        }
    }
}

fn parse_pack_align(text: &[u8], at: &Token) -> Result<u32, Error> {
    match crate::lex::literal::Literal::integer(text) {
        Some(i) if i.value == 0 => Ok(0),
        Some(i) if i.value <= 4096 && (i.value & (i.value - 1)) == 0 => Ok(i.value as u32),
        _ => Err(Error::at(
            b"X007",
            at,
            &[b"#pragma pack alignment must be a power of two"],
        )),
    }
}
