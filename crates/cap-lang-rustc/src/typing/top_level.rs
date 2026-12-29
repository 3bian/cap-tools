// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::position::Position;
use cap_common::text::words::one_of;

use crate::problem::Problem;
use crate::tys::{TYPE, Ty, UNKNOWN, count, element};

use super::{NAME, Typing};

const VALUE_ITEMS: [&[u8]; 7] = [
    b"record",
    b"union",
    b"variant",
    b"enum",
    b"deftype",
    b"defconst",
    b"defglobal",
];

impl Typing {
    fn attributes(&mut self, map: u32) -> Result<(), Problem> {
        let n = self.node(map)?;
        self.write(b"{")?;
        let mut at = n.first;
        let mut k = 0;
        while at != NO_NODE {
            if k > 0 {
                self.write(b", ")?;
            }
            let value = self.next(at)?;
            if self.is(at, b":repr")? && value != NO_NODE {
                let v = self.node(value)?;
                self.copy(at)?;
                self.write(b" ")?;
                if v.kind == Kind::List && v.children == 1 {
                    let mut t = [0u8; NAME];
                    let l = self.word(v.first, &mut t)?;
                    let mut i = 0;
                    while i < l {
                        t[i] = t[i].to_ascii_lowercase();
                        i += 1;
                    }
                    self.write(&t[..l])?;
                } else {
                    self.copy(value)?;
                }
            } else if self.is(at, b":rust/drop")? {
                if k > 0 {
                    self.out.truncate(self.out.mark() - 2);
                }
                at = self.next(value)?;
                continue;
            } else if self.is(at, b":cap.total")? {
                self.write(b":total true")?;
            } else if (self.is(at, b":cap.decreases")?
                || self.is(at, b":cap.invariant")?
                || self.is(at, b":cap.effects")?)
                && value != NO_NODE
            {
                let vn = self.node(value)?;
                if self.is(at, b":cap.decreases")? {
                    self.write(b":decreases ")?;
                } else if self.is(at, b":cap.invariant")? {
                    self.write(b":invariant ")?;
                } else {
                    self.write(b":effects ")?;
                }
                if vn.kind == Kind::Text {
                    let mut buf = [0u8; 512];
                    let bl = match self.nodes.text(&mut self.system, &vn, &mut buf) {
                        Ok(k) => k,
                        Err(e) => return Err(super::nodes_error(e)),
                    };
                    let bl = if bl > buf.len() { buf.len() } else { bl };
                    self.write(&buf[..bl])?;
                } else {
                    self.copy(value)?;
                }
            } else if self.is(at, b":cap.requires")?
                || self.is(at, b":cap.pre")?
                || self.is(at, b":cap.ensures")?
                || self.is(at, b":cap.post")?
            {
                let is_pre = self.is(at, b":cap.requires")? || self.is(at, b":cap.pre")?;
                let first_group = !self.earlier_contract_group(n.first, at, is_pre)?;
                if !first_group {
                    if k > 0 {
                        self.out.truncate(self.out.mark() - 2);
                    }
                    at = self.next(value)?;
                    continue;
                }
                self.write(if is_pre { b":pre [" } else { b":post [" })?;
                let mut first = true;
                let mut later = at;
                while later != NO_NODE {
                    let lv = self.next(later)?;
                    let matches = if is_pre {
                        self.is(later, b":cap.requires")? || self.is(later, b":cap.pre")?
                    } else {
                        self.is(later, b":cap.ensures")? || self.is(later, b":cap.post")?
                    };
                    if matches && lv != NO_NODE {
                        if !first {
                            self.write(b" ")?;
                        }
                        first = false;
                        let lvn = self.node(lv)?;
                        if lvn.kind == Kind::Text {
                            let mut buf = [0u8; 512];
                            let bl = match self.nodes.text(&mut self.system, &lvn, &mut buf) {
                                Ok(k) => k,
                                Err(e) => return Err(super::nodes_error(e)),
                            };
                            let bl = if bl > buf.len() { buf.len() } else { bl };
                            self.write(&buf[..bl])?;
                        } else {
                            self.copy(lv)?;
                        }
                    }
                    later = if lv == NO_NODE {
                        NO_NODE
                    } else {
                        self.next(lv)?
                    };
                }
                self.write(b"]")?;
            } else if self.earlier_key(n.first, at)? {
                if k > 0 {
                    self.out.truncate(self.out.mark() - 2);
                }
                at = self.next(value)?;
                continue;
            } else {
                self.copy(at)?;
                if value != NO_NODE {
                    self.write(b" ")?;
                    if self.node(value)?.kind == Kind::List
                        && self.node(value)?.bracket == Bracket::Square
                    {
                        self.write(b"[")?;
                        let mut first = true;
                        let mut later = at;
                        while later != NO_NODE {
                            let lv = self.next(later)?;
                            if self.same_word(later, at)? && lv != NO_NODE {
                                let mut e = self.node(lv)?.first;
                                while e != NO_NODE {
                                    if !first {
                                        self.write(b" ")?;
                                    }
                                    first = false;
                                    self.copy(e)?;
                                    e = self.next(e)?;
                                }
                            }
                            later = if lv == NO_NODE {
                                NO_NODE
                            } else {
                                self.next(lv)?
                            };
                        }
                        self.write(b"]")?;
                    } else {
                        self.copy(value)?;
                    }
                }
            }
            at = self.next(value)?;
            k += 1;
        }
        self.write(b"}")
    }

    fn earlier_contract_group(
        &mut self,
        first: u32,
        at: u32,
        is_pre: bool,
    ) -> Result<bool, Problem> {
        let mut k = first;
        while k != NO_NODE && k != at {
            let matches = if is_pre {
                self.is(k, b":cap.requires")? || self.is(k, b":cap.pre")?
            } else {
                self.is(k, b":cap.ensures")? || self.is(k, b":cap.post")?
            };
            if matches {
                return Ok(true);
            }
            let v = self.next(k)?;
            k = if v == NO_NODE { NO_NODE } else { self.next(v)? };
        }
        Ok(false)
    }

    fn earlier_key(&mut self, first: u32, at: u32) -> Result<bool, Problem> {
        let mut k = first;
        while k != NO_NODE && k != at {
            if self.same_word(k, at)? {
                return Ok(true);
            }
            let v = self.next(k)?;
            k = if v == NO_NODE { NO_NODE } else { self.next(v)? };
        }
        Ok(false)
    }

    fn enter_item_module(&mut self, form: u32) -> Result<(), Problem> {
        let name = self.child(form, 1)?;
        let mut n = [0u8; NAME];
        let nl = self.word(name, &mut n)?;
        self.enter_module_of(&n[..nl])
    }

    pub(super) fn enter_module_of(&mut self, name: &[u8]) -> Result<(), Problem> {
        self.here_length = 0;
        let mut start = 0;
        let mut d = 0;
        while d < name.len() {
            if name[d] == b'.' {
                if d == start || !self.marked(b"n/", &name[start..d])? {
                    break;
                }
                self.here_length = d;
                start = d + 1;
            }
            d += 1;
        }
        let hl = self.here_length;
        self.here[..hl].copy_from_slice(&name[..hl]);
        Ok(())
    }

    fn enumeration(&mut self, form: u32) -> Result<(), Problem> {
        let head = self.child(form, 0)?;
        let name = self.next(head)?;
        let mut rest = self.next(name)?;
        self.write(b"(enum ")?;
        self.copy(name)?;
        self.write(b" ")?;
        if self.is_map(rest)? {
            self.attributes(rest)?;
            self.write(b" ")?;
            rest = self.next(rest)?;
        }
        self.copy(rest)?;
        self.write(b" ")?;
        let cases = self.next(rest)?;
        let n = self.node(cases)?;
        self.write(b"[")?;
        let mut at = n.first;
        let mut k = 0;
        while at != NO_NODE {
            if k > 0 {
                self.write(if k % 2 == 0 { b", " } else { b" " })?;
            }
            self.copy(at)?;
            at = self.next(at)?;
            k += 1;
        }
        self.write(b"])")
    }

    fn field_vector(&mut self, vector: u32, cases: bool) -> Result<(), Problem> {
        self.write(b"[")?;
        let mut at = self.node(vector)?.first;
        let mut first = true;
        while at != NO_NODE {
            if !first {
                self.write(b", ")?;
            }
            first = false;
            let mut name = [0u8; NAME];
            let nl = self.word(at, &mut name)?;
            self.write(&name[..nl])?;
            self.write(b" ")?;
            let t = self.next(at)?;
            if cases {
                self.field_vector(t, false)?;
            } else {
                let ty = self.type_of_type(t)?;
                self.write_type(ty)?;
            }
            at = self.next(t)?;
            if self.is_map(at)? {
                self.write(b" ")?;
                self.copy(at)?;
                at = self.next(at)?;
            }
        }
        self.write(b"]")
    }

    pub(super) fn form(&mut self, form: u32) -> Result<(), Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(form, &mut h)?;
        let word = &h[..hl];
        if one_of(word, &VALUE_ITEMS) {
            self.enter_item_module(form)?;
        }
        match word {
            b"loc" => {
                let file = self.child(form, 1)?;
                let line = self.child(form, 2)?;
                let column = self.child(form, 3)?;
                let mut fn_buf = [0u8; NAME];
                let fl = self.word(file, &mut fn_buf)?;
                let take = fl.min(self.file_name.len());
                self.file_name[..take].copy_from_slice(&fn_buf[..take]);
                self.file_name_length = take;
                self.at = Position::new();
                self.at.line = self.integer_of(line)? as u32;
                self.at.column = self.integer_of(column)? as u32;
                self.copy(form)
            }
            b"declare" | b"defn" | b"extern" => self.function(form, word == b"defn"),
            b"record" | b"union" | b"variant" => self.record(form),
            b"trait" => self.trait_form(form),
            b"impl" => self.impl_form(form),
            b"template" => self.template_form(form),
            b"enum" => self.enumeration(form),
            b"deftype" => {
                let name = self.child(form, 1)?;
                let t = self.next(name)?;
                self.write(b"(deftype ")?;
                self.copy(name)?;
                self.write(b" ")?;
                let ty = self.type_of_type(t)?;
                self.write_type(ty)?;
                self.write(b")")
            }
            b"defconst" => {
                let name = self.child(form, 1)?;
                let t = self.next(name)?;
                let e = self.next(t)?;
                self.write(b"(def ^:const ")?;
                self.copy(name)?;
                self.write(b" ")?;
                let ty = self.type_of_type(t)?;
                self.write_type(ty)?;
                self.write(b" ")?;
                self.start_function(UNKNOWN);
                self.enter_item_module(form)?;
                self.in_constant = true;
                let r = self.expression(e, ty);
                self.in_constant = false;
                r?;
                self.write(b")")
            }
            b"defglobal" => {
                let name = self.child(form, 1)?;
                let mut t = self.next(name)?;
                self.write(b"(def ")?;
                if self.is_map(t)? {
                    self.write(b"^")?;
                    self.copy(t)?;
                    self.write(b" ")?;
                    t = self.next(t)?;
                }
                self.copy(name)?;
                self.write(b" ")?;
                let e = self.next(t)?;
                let ty = match self.included(e)? {
                    Some(n) => self.byte_array(n, false)?,
                    None => self.type_of_type(t)?,
                };
                self.write_type(ty)?;
                self.write(b" ")?;
                self.start_function(UNKNOWN);
                self.enter_item_module(form)?;
                self.in_constant = true;
                let r = self.expression(e, ty);
                self.in_constant = false;
                r?;
                self.write(b")")
            }
            b"import" => self.import_form(form),
            b"ns" => {
                let name = self.child(form, 1)?;
                let map = self.next(name)?;
                if !self.is_map(map)? {
                    return self.copy(form);
                }
                self.write(b"(ns ")?;
                self.copy(name)?;
                self.write(b" ")?;
                self.attributes(map)?;
                self.write(b")")
            }
            _ => self.copy(form),
        }
    }

    pub(super) fn function(&mut self, form: u32, body: bool) -> Result<(), Problem> {
        let head = self.child(form, 0)?;
        let name = self.next(head)?;
        let mut params = self.next(name)?;
        let mut n = [0u8; NAME];
        let mut nl = self.word(name, &mut n)?;
        let resolved = n[..nl].starts_with(b"super.")
            || n[..nl].starts_with(b"crate.")
            || n[..nl].starts_with(b"self.");
        if resolved {
            let mut full = [0u8; 512];
            if let Some(fl) = self.resolved_path(&n[..nl], &mut full)
                && fl <= NAME
            {
                n[..fl].copy_from_slice(&full[..fl]);
                nl = fl;
            }
        }
        self.write(b"(")?;
        self.copy(head)?;
        self.write(b" ")?;
        if resolved {
            self.write(&n[..nl])?;
        } else {
            self.copy(name)?;
        }
        self.write(b" ")?;
        if self.is_map(params)? {
            let m = self.node(params)?;
            if !(m.children == 2 && self.is(m.first, b":rust/drop")?) {
                self.attributes(params)?;
                self.write(b" ")?;
            }
            params = self.next(params)?;
        }
        let result = self.next(params)?;
        let nl = if self.instance_of == UNKNOWN {
            nl
        } else {
            let g = self.text(self.instance_of);
            n[..g.length].copy_from_slice(g.get());
            g.length
        };
        self.enter_module_of(&n[..nl])?;
        let (pt, rt) = self.signature(params, result)?;
        self.start_function(rt);
        self.enter_module_of(&n[..nl])?;
        let x = self.text(pt);
        self.write(b"[")?;
        let n = count(x.get());
        let mut k = 0;
        while k + 1 < n {
            if k > 0 {
                self.write(b", ")?;
            }
            if let (Some((a, b)), Some((c, d))) = (element(x.get(), k), element(x.get(), k + 1)) {
                self.write(&x.get()[a..b])?;
                self.write(b" ")?;
                self.write(&x.get()[c..d])?;
                let mut part = [0u8; TYPE];
                part[..d - c].copy_from_slice(&x.get()[c..d]);
                let t = self.tys.intern(&mut self.system, &part[..d - c])?;
                if body {
                    let mut nm = [0u8; NAME];
                    let l = b - a;
                    nm[..l].copy_from_slice(&x.get()[a..b]);
                    self.scope
                        .bind(&mut self.system, &mut self.tys, &nm[..l], t)?;
                }
            }
            k += 2;
        }
        self.write(b"] ")?;
        self.write_type(rt)?;
        if body {
            let saved_depth = self.depth;
            self.depth = saved_depth + 1;
            let first = self.next(result)?;
            self.body(first, rt)?;
            self.depth = saved_depth;
        }
        self.write(b")")
    }

    fn integer_of(&mut self, index: u32) -> Result<u64, Problem> {
        let mut t = [0u8; NAME];
        let n = self.word(index, &mut t)?;
        let mut v = 0u64;
        let mut i = 0;
        while i < n && t[i].is_ascii_digit() {
            v = v * 10 + (t[i] - b'0') as u64;
            i += 1;
        }
        Ok(v)
    }

    fn record(&mut self, form: u32) -> Result<(), Problem> {
        let head = self.child(form, 0)?;
        let variant = self.is(head, b"variant")?;
        let name = self.next(head)?;
        let mut fields = self.next(name)?;
        self.write(b"(")?;
        self.copy(head)?;
        self.write(b" ")?;
        self.copy(name)?;
        self.write(b" ")?;
        let mut n = [0u8; NAME];
        let nl = self.word(name, &mut n)?;
        let drop = self.marked(b"D/", &n[..nl])?;
        let map = self.is_map(fields)?;
        if map {
            self.attributes(fields)?;
            fields = self.next(fields)?;
            if drop {
                self.out.truncate(self.out.mark() - 1);
                self.write(b", ")?;
            }
        } else if drop {
            self.write(b"{")?;
        }
        if drop {
            self.write(b":destructor ")?;
            self.write(&n[..nl])?;
            self.write(b".drop}")?;
        }
        if map || drop {
            self.write(b" ")?;
        }
        self.field_vector(fields, variant)?;
        self.write(b")")
    }

    fn same_word(&mut self, a: u32, b: u32) -> Result<bool, Problem> {
        let mut x = [0u8; NAME];
        let xl = self.word(a, &mut x)?;
        let mut y = [0u8; NAME];
        let yl = self.word(b, &mut y)?;
        Ok(x[..xl] == y[..yl])
    }

    fn start_function(&mut self, result: Ty) {
        self.here_length = 0;
        self.renames_length = 0;
        self.result = result;
        self.temp = 0;
        self.depth = 0;
        self.scope.leave(0);
    }
}
