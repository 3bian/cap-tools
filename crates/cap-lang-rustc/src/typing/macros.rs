// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;
use crate::tys::{Ty, UNKNOWN, put, put_decimal};

use super::{NAME, Typing, nodes_error};

pub const ASM_KINDS: [(&[u8], &[u8], bool); 5] = [
    (b"in", b"r", false),
    (b"out", b"=&r", true),
    (b"lateout", b"=r", true),
    (b"inout", b"+r", true),
    (b"inlateout", b"+r", true),
];

const OPERANDS: usize = 32;
const TEMPLATE: usize = 4096;

#[derive(Clone, Copy)]
struct Operand {
    kind: usize,
    name: [u8; 32],
    name_length: usize,
    value: u32,
}

impl Typing {
    pub(super) fn asm(&mut self, first: u32) -> Result<Ty, Problem> {
        let unit = self.tys.unit;
        let mut template = [0u8; TEMPLATE];
        let mut tl = 0;
        let mut at = first;
        while at != NO_NODE && self.node(at)?.kind == Kind::Text {
            if tl > 0 && tl < TEMPLATE {
                template[tl] = b'\n';
                tl += 1;
            }
            let n = self.node(at)?;
            let mut i = 0;
            while i < n.text_length && tl < TEMPLATE {
                template[tl] = match self.nodes.value(&mut self.system, &n, i) {
                    Ok(b) => b,
                    Err(e) => return Err(nodes_error(e)),
                };
                tl += 1;
                i += 1;
            }
            at = self.next(at)?;
        }
        if tl == TEMPLATE {
            self.outside(&[b"an `asm!` template longer than 4096 bytes"]);
            return Ok(unit);
        }
        let none = Operand {
            kind: 0,
            name: [0; 32],
            name_length: 0,
            value: NO_NODE,
        };
        let mut operands = [none; OPERANDS];
        let mut count = 0;
        let mut nomem = false;
        let mut pure = false;
        let mut options = [0u8; 256];
        let mut ow = TextBuf::new(&mut options);
        while at != NO_NODE {
            let mut op = at;
            let mut name = [0u8; NAME];
            let mut nl = 0;
            if self.is_headed(op, b"=")? {
                let n = self.child(op, 1)?;
                nl = self.word(n, &mut name)?;
                op = self.child(op, 2)?;
            }
            let mut h = [0u8; NAME];
            let hl = self.head(op, &mut h)?;
            let classes = self.child(op, 1)?;
            if &h[..hl] == b"options" && nl == 0 {
                let mut o = self.node(classes)?.first;
                while o != NO_NODE {
                    let mut w = [0u8; NAME];
                    let wl = self.word(o, &mut w)?;
                    match &w[..wl] {
                        b"nomem" => nomem = true,
                        b"pure" => pure = true,
                        b"att_syntax" | b"raw" => {
                            self.outside(&[b"the `asm!` option `", &w[..wl], b"`"]);
                            return Ok(unit);
                        }
                        _ => {
                            let sep: &[u8] = if ow.is_empty() { b":" } else { b" :" };
                            put(&mut ow, sep);
                            put(&mut ow, &w[..wl]);
                        }
                    }
                    o = self.next(o)?;
                }
                at = self.next(at)?;
                continue;
            }
            let mut kind = 0;
            while kind < ASM_KINDS.len() && ASM_KINDS[kind].0 != &h[..hl] {
                kind += 1;
            }
            if kind == ASM_KINDS.len() {
                self.outside(&[
                    b"the `asm!` operand `",
                    &h[..hl],
                    b"` (Cap's asm takes `in`, `out`, `lateout`, `inout` and `inlateout` of `reg`)",
                ]);
                return Ok(unit);
            }
            let class = self.node(classes)?;
            let value = self.next(classes)?;
            let reg = class.kind == Kind::List && class.first != NO_NODE && {
                let c = class.first;
                self.next(c)? == NO_NODE && self.is(c, b"reg")?
            };
            if !reg {
                self.outside(&[
                    b"an `asm!` operand of an explicit register or a class other than `reg`",
                ]);
                return Ok(unit);
            }
            if value == NO_NODE || self.is(value, b"_")? || self.next(value)? != NO_NODE {
                self.outside(&[b"an `asm!` operand of `_` or with `=>`"]);
                return Ok(unit);
            }
            if count == OPERANDS {
                self.outside(&[b"more than eight `asm!` operands"]);
                return Ok(unit);
            }
            let mut o = none;
            o.kind = kind;
            o.value = value;
            let l = if nl > 32 { 32 } else { nl };
            o.name[..l].copy_from_slice(&name[..l]);
            o.name_length = l;
            operands[count] = o;
            count += 1;
            at = self.next(at)?;
        }
        let ol = ow.len();
        let mut gnu = [0usize; OPERANDS];
        let mut outs = 0;
        let mut k = 0;
        while k < count {
            if ASM_KINDS[operands[k].kind].2 {
                gnu[k] = outs;
                outs += 1;
            }
            k += 1;
        }
        let mut ins = 0;
        k = 0;
        while k < count {
            if !ASM_KINDS[operands[k].kind].2 {
                gnu[k] = outs + ins;
                ins += 1;
            }
            k += 1;
        }
        let escape = count > 0 || !nomem;
        let mut text = [0u8; TEMPLATE];
        let mut w = TextBuf::new(&mut text);
        let mut implicit = 0;
        let mut i = 0;
        while i < tl {
            let b = template[i];
            if (b == b'{' || b == b'}') && i + 1 < tl && template[i + 1] == b {
                put(&mut w, &[b]);
                i += 2;
                continue;
            }
            if b == b'%' {
                put(&mut w, if escape { b"%%" } else { b"%" });
                i += 1;
                continue;
            }
            if b != b'{' {
                put(&mut w, &[b]);
                i += 1;
                continue;
            }
            let mut end = i + 1;
            while end < tl && template[end] != b'}' {
                end += 1;
            }
            let inner = &template[i + 1..end];
            let mut digits = !inner.is_empty();
            let mut j = 0;
            while j < inner.len() {
                if inner[j] == b':' || end == tl {
                    self.outside(&[b"an `asm!` template modifier or unclosed `{`"]);
                    return Ok(unit);
                }
                digits = digits && inner[j].is_ascii_digit();
                j += 1;
            }
            if digits || inner.is_empty() {
                let mut n = 0usize;
                if inner.is_empty() {
                    n = implicit;
                    implicit += 1;
                } else {
                    let mut j = 0;
                    while j < inner.len() {
                        n = n * 10 + (inner[j] - b'0') as usize;
                        j += 1;
                    }
                }
                if n >= count {
                    self.outside(&[b"an `asm!` template naming an operand that is not there"]);
                    return Ok(unit);
                }
                put(&mut w, b"%");
                put_decimal(&mut w, gnu[n] as u64);
            } else {
                let mut found = false;
                let mut k = 0;
                while k < count {
                    found = found || &operands[k].name[..operands[k].name_length] == inner;
                    k += 1;
                }
                if !found {
                    self.outside(&[b"an `asm!` template naming an operand that is not there"]);
                    return Ok(unit);
                }
                put(&mut w, b"%[");
                put(&mut w, inner);
                put(&mut w, b"]");
            }
            i = end + 1;
        }
        let xl = w.len();
        self.write(b"(asm {")?;
        if !pure {
            self.write(b":volatile true")?;
        }
        if ol > 0 {
            self.write(if pure {
                b":rust/options ["
            } else {
                b", :rust/options ["
            })?;
            self.write(&options[..ol])?;
            self.write(b"]")?;
        }
        self.write(b"} [")?;
        let mut k = 0;
        while k < count {
            let o = operands[k];
            if k > 0 {
                self.write(b", ")?;
            }
            self.write(if ASM_KINDS[o.kind].2 {
                b"(out "
            } else {
                b"(in "
            })?;
            if o.name_length > 0 {
                self.write(&o.name[..o.name_length])?;
                self.write(b" ")?;
            }
            self.write(b"\"")?;
            self.write(ASM_KINDS[o.kind].1)?;
            self.write(b"\" ")?;
            self.expression(o.value, UNKNOWN)?;
            self.write(b")")?;
            k += 1;
        }
        if !nomem {
            self.write(if count > 0 {
                b", (clobber \"memory\")"
            } else {
                b"(clobber \"memory\")"
            })?;
        }
        self.write(b"] ")?;
        self.string_literal(&text[..xl])?;
        self.write(b")")?;
        Ok(unit)
    }

    fn is_headed(&mut self, index: u32, word: &[u8]) -> Result<bool, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        Ok(&h[..hl] == word)
    }

    pub(super) fn offset_of(&mut self, first: u32) -> Result<Ty, Problem> {
        let field = if first == NO_NODE {
            NO_NODE
        } else {
            self.next(first)?
        };
        if field == NO_NODE
            || self.node(field)?.kind != Kind::Symbol
            || self.next(field)? != NO_NODE
        {
            self.outside(&[b"`offset_of!` other than of one named field"]);
            return Ok(UNKNOWN);
        }
        let t = self.type_of_type(first)?;
        self.write(b"(offsetof ")?;
        self.write_type(t)?;
        self.write(b" ")?;
        self.copy(field)?;
        self.write(b")")?;
        Ok(self.tys.usize_)
    }
}
