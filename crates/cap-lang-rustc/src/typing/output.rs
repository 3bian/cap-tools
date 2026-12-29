// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::export::lower;
use cap_common::language::Language;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::quote::Quote;
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;
use crate::tys::{TYPE, Ty, UNKNOWN, put, put_decimal};

use super::{NAME, Text, Typing, nodes_error};

impl Typing {
    pub(super) fn ascii(&mut self, index: u32) -> Result<bool, Problem> {
        let n = self.node(index)?;
        let mut i = 0;
        while i < n.text_length {
            let b = match self.nodes.value(&mut self.system, &n, i) {
                Ok(b) => b,
                Err(e) => return Err(nodes_error(e)),
            };
            if b >= 0x80 {
                return Ok(false);
            }
            i += 1;
        }
        Ok(true)
    }

    pub fn copy(&mut self, index: u32) -> Result<(), Problem> {
        let n = self.node(index)?;
        match n.kind {
            Kind::List if n.quote != Quote::None && n.first != NO_NODE => {
                self.write(n.quote.prefix())?;
                let mut at = self.node(n.first)?.next;
                let mut k = 0;
                while at != NO_NODE {
                    if k > 0 {
                        self.write(b" ")?;
                    }
                    self.copy(at)?;
                    at = self.node(at)?.next;
                    k += 1;
                }
                Ok(())
            }
            Kind::List => {
                self.write(&[n.bracket.open()])?;
                let mut at = n.first;
                let mut k = 0;
                while at != NO_NODE {
                    if k > 0 {
                        if n.bracket == Bracket::Curly && k % 2 == 0 {
                            self.write(b", ")?;
                        } else {
                            self.write(b" ")?;
                        }
                    }
                    self.copy(at)?;
                    at = self.node(at)?.next;
                    k += 1;
                }
                self.write(&[n.bracket.close()])
            }
            Kind::Text => self.text_literal(index),
            Kind::Bytes => {
                self.write(b"(byte-array [")?;
                let mut i = 0;
                while i < n.text_length {
                    let b = match self.nodes.value(&mut self.system, &n, i) {
                        Ok(b) => b,
                        Err(e) => return Err(nodes_error(e)),
                    };
                    if i > 0 {
                        self.write(b" ")?;
                    }
                    self.number(b as u64)?;
                    i += 1;
                }
                self.write(b"])")
            }
            _ => self.copy_word(index),
        }
    }

    fn copy_word(&mut self, index: u32) -> Result<(), Problem> {
        let n = self.node(index)?;
        let mut i = 0;
        while i < n.text_length {
            let b = match self.nodes.value(&mut self.system, &n, i) {
                Ok(b) => b,
                Err(e) => return Err(nodes_error(e)),
            };
            self.write(&[b])?;
            i += 1;
        }
        Ok(())
    }

    fn escaped(&mut self, b: u8) -> Result<(), Problem> {
        if b == b'"' || b == b'\\' {
            self.write(&[b'\\', b])?;
        } else if b == b'\n' {
            self.write(b"\\n")?;
        } else if b == b'\t' {
            self.write(b"\\t")?;
        } else if b == b'\r' {
            self.write(b"\\r")?;
        } else if b < 0x20 || b == 0x7F {
            let mut w = [0u8; 8];
            let mut x = TextBuf::new(&mut w);
            put(&mut x, b"\\x");
            put(&mut x, &[hex(b >> 4), hex(b & 15)]);
            put(&mut x, b";");
            let l = x.len();
            self.write(&w[..l])?;
        } else {
            self.write(&[b])?;
        }
        Ok(())
    }

    pub fn fresh(&mut self, prefix: &[u8], out: &mut [u8; NAME]) -> usize {
        self.temp += 1;
        let mut w = TextBuf::new(out);
        put(&mut w, b"_");
        put(&mut w, prefix);
        put_decimal(&mut w, self.temp as u64);
        w.len()
    }

    pub fn line(&mut self) -> Result<(), Problem> {
        if self.inline > 0 {
            return self.write(b" ");
        }
        self.out.line(self.depth)
    }

    pub fn lowered_fact(
        &mut self,
        index: u32,
        note: Option<(u64, u64)>,
        from: Language,
        head: &[u8],
    ) -> Result<(), Problem> {
        if self.dry > 0 || self.facts.is_none() {
            return Ok(());
        }
        let written = match (note, &mut self.facts) {
            (Some((start, end)), Some(f)) => {
                let at = lower::At {
                    node: None,
                    file: cap_common::facts::stage::file(0, cap_common::facts::stage::RUST_IMPORT),
                    start,
                    end,
                };
                lower::fact(&mut self.system, f, 0, from, head, at)
            }
            (None, Some(f)) => {
                lower::export_fact(&mut self.system, &mut self.nodes, f, 0, index, from, head)
            }
            (_, None) => return Ok(()),
        };
        if written.is_err() {
            return Err(Problem::Unwritten);
        }
        Ok(())
    }

    pub fn number(&mut self, v: u64) -> Result<(), Problem> {
        let mut d = [0u8; 24];
        let mut w = TextBuf::new(&mut d);
        put_decimal(&mut w, v);
        let l = w.len();
        self.write(&d[..l])
    }

    pub fn outside(&mut self, parts: &[&[u8]]) {
        if self.dry > 0 || self.failed {
            return;
        }
        self.report.problem(b"X005", self.at, 0, parts);
        self.failed = true;
    }

    pub(super) fn string_literal(&mut self, bytes: &[u8]) -> Result<(), Problem> {
        self.write(b"\"")?;
        let mut i = 0;
        while i < bytes.len() {
            self.escaped(bytes[i])?;
            i += 1;
        }
        self.write(b"\"")
    }

    pub fn text(&mut self, t: Ty) -> Text {
        let mut x = Text::new();
        x.length = self.tys.text(&mut self.system, t, &mut x.bytes);
        x
    }

    pub(super) fn text_literal(&mut self, index: u32) -> Result<(), Problem> {
        let n = self.node(index)?;
        self.write(b"\"")?;
        let mut i = 0;
        while i < n.text_length {
            let b = match self.nodes.value(&mut self.system, &n, i) {
                Ok(b) => b,
                Err(e) => return Err(nodes_error(e)),
            };
            self.escaped(b)?;
            i += 1;
        }
        self.write(b"\"")
    }

    pub fn write(&mut self, text: &[u8]) -> Result<(), Problem> {
        if self.exporting
            && text.len() > 1
            && text[text.len() - 1] == b'_'
            && (text[0].is_ascii_alphabetic() || text[0] == b'_')
            && identifier(text)
            && crate::parser::is_escaped_head(&text[..text.len() - 1])
        {
            return self.out.token(&text[..text.len() - 1]);
        }
        self.out.token(text)
    }

    pub fn write_type(&mut self, t: Ty) -> Result<(), Problem> {
        if t == UNKNOWN || t == self.integer {
            return self.write(b"_");
        }
        let mut text = [0u8; TYPE];
        let n = self.tys.text(&mut self.system, t, &mut text);
        let mut q = [0u8; TYPE];
        let ql = self.qualified(&text[..n], &mut q)?;
        self.out.token(&q[..ql])
    }
}

fn hex(v: u8) -> u8 {
    if v < 10 { b'0' + v } else { b'a' + v - 10 }
}

fn identifier(text: &[u8]) -> bool {
    let mut i = 0;
    while i < text.len() {
        if !(text[i].is_ascii_alphanumeric() || text[i] == b'_') {
            return false;
        }
        i += 1;
    }
    true
}
