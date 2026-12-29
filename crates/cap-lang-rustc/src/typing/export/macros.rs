// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;

use crate::problem::Problem;
use crate::typing::macros::ASM_KINDS;
use crate::typing::{NAME, Typing, nodes_error};

const OPERANDS: usize = 8;

impl Typing {
    pub(super) fn asm_rust(&mut self, index: u32) -> Result<(), Problem> {
        let attrs = self.child(index, 1)?;
        let ops = self.next(attrs)?;
        let text = self.next(ops)?;
        if ops == NO_NODE
            || text == NO_NODE
            || self.node(text)?.kind != Kind::Text
            || self.next(text)? != NO_NODE
            || self.map_value(attrs, b":goto")? != NO_NODE
        {
            self.outside(&[
                b"an `asm` other than one text, with operands of `in`/`out` of a register",
            ]);
            return Ok(());
        }
        let volatile = self.map_value(attrs, b":volatile")? != NO_NODE;
        let mut kinds = [0usize; OPERANDS];
        let mut values = [NO_NODE; OPERANDS];
        let mut names = [NO_NODE; OPERANDS];
        let mut count = 0;
        let mut memory = false;
        let mut o = self.node(ops)?.first;
        let escape = o != NO_NODE;
        while o != NO_NODE {
            let mut h = [0u8; NAME];
            let hl = self.head(o, &mut h)?;
            let mut at = self.child(o, 1)?;
            let mut c = [0u8; NAME];
            if &h[..hl] == b"clobber" {
                let cl = self.word(at, &mut c)?;
                if &c[..cl] != b"memory" {
                    self.outside(&[b"an `asm` clobber other than \"memory\""]);
                    return Ok(());
                }
                memory = true;
                o = self.next(o)?;
                continue;
            }
            let out = &h[..hl] == b"out";
            if (!out && &h[..hl] != b"in") || count == OPERANDS {
                self.outside(&[b"an `asm` operand other than `in`, `out` or `clobber`"]);
                return Ok(());
            }
            if self.node(at)?.kind == Kind::Symbol {
                names[count] = at;
                at = self.next(at)?;
            }
            let cl = self.word(at, &mut c)?;
            let mut k = 0;
            while k < ASM_KINDS.len() && (ASM_KINDS[k].2 != out || ASM_KINDS[k].1 != &c[..cl]) {
                k += 1;
            }
            if k == ASM_KINDS.len() {
                self.outside(&[
                    b"the `asm` constraint \"",
                    &c[..cl],
                    b"\" (Rust's `reg` operands are \"r\", \"=&r\", \"=r\" and \"+r\")",
                ]);
                return Ok(());
            }
            kinds[count] = k;
            values[count] = self.next(at)?;
            count += 1;
            o = self.next(o)?;
        }
        let mut gnu = [0usize; OPERANDS];
        let mut outs = 0;
        let mut k = 0;
        while k < count {
            if ASM_KINDS[kinds[k]].2 {
                gnu[k] = outs;
                outs += 1;
            }
            k += 1;
        }
        let mut ins = 0;
        k = 0;
        while k < count {
            if !ASM_KINDS[kinds[k]].2 {
                gnu[k] = outs + ins;
                ins += 1;
            }
            k += 1;
        }
        self.write(b"core::arch::asm!(\"")?;
        let n = self.node(text)?;
        let mut i = 0;
        while i < n.text_length {
            let b = self.text_byte(text, i)?;
            if b == b'{' || b == b'}' {
                self.write(&[b, b])?;
            } else if b == b'%' && escape {
                let next = if i + 1 < n.text_length {
                    self.text_byte(text, i + 1)?
                } else {
                    0
                };
                if next == b'%' {
                    self.write(b"%")?;
                    i += 1;
                } else if next.is_ascii_digit() {
                    let mut g = 0usize;
                    while i + 1 < n.text_length && self.text_byte(text, i + 1)?.is_ascii_digit() {
                        g = g * 10 + (self.text_byte(text, i + 1)? - b'0') as usize;
                        i += 1;
                    }
                    let mut k = 0;
                    while k < count && gnu[k] != g {
                        k += 1;
                    }
                    if k == count {
                        self.outside(&[b"an `asm` text naming an operand that is not there"]);
                        return Ok(());
                    }
                    self.write(b"{")?;
                    self.number(k as u64)?;
                    self.write(b"}")?;
                } else if next == b'[' {
                    self.write(b"{")?;
                    i += 2;
                    while i < n.text_length && self.text_byte(text, i)? != b']' {
                        let c = self.text_byte(text, i)?;
                        self.write(&[c])?;
                        i += 1;
                    }
                    self.write(b"}")?;
                } else {
                    self.outside(&[b"an `asm` text with a `%` modifier"]);
                    return Ok(());
                }
            } else {
                self.rust_escaped(b)?;
            }
            i += 1;
        }
        self.write(b"\"")?;
        let mut k = 0;
        while k < count {
            self.write(b", ")?;
            if names[k] != NO_NODE {
                self.copy(names[k])?;
                self.write(b" = ")?;
            }
            self.write(ASM_KINDS[kinds[k]].0)?;
            self.write(b"(reg) ")?;
            self.expression_rust(values[k])?;
            k += 1;
        }
        let mut first = true;
        let options = self.map_value(attrs, b":rust/options")?;
        let mut kept = if options == NO_NODE {
            NO_NODE
        } else {
            self.node(options)?.first
        };
        let mut word = 0;
        while word < 2 || kept != NO_NODE {
            let mut w = [0u8; NAME];
            let wl = if word == 0 && !volatile {
                w[..4].copy_from_slice(b"pure");
                4
            } else if word == 1 && !memory {
                w[..5].copy_from_slice(b"nomem");
                5
            } else if word >= 2 {
                let l = self.word(kept, &mut w)?;
                kept = self.next(kept)?;
                l
            } else {
                0
            };
            word += 1;
            if wl == 0 {
                continue;
            }
            self.write(if first { b", options(" } else { b", " })?;
            first = false;
            let s = if w[0] == b':' { 1 } else { 0 };
            self.write(&w[s..wl])?;
        }
        if !first {
            self.write(b")")?;
        }
        self.write(b")")
    }

    pub(super) fn text_byte(&mut self, index: u32, i: u64) -> Result<u8, Problem> {
        let n = self.node(index)?;
        match self.nodes.value(&mut self.system, &n, i) {
            Ok(b) => Ok(b),
            Err(e) => Err(nodes_error(e)),
        }
    }
}
