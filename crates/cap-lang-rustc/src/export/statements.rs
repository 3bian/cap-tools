// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;

use super::{Path, Pattern, is_temporary};
use crate::problem::Problem;
use crate::ty::UNKNOWN;
use crate::typing::{NAME, Typing};

impl Typing {
    pub(super) fn statements(&mut self, first: u32, tail: bool) -> Result<(), Problem> {
        self.statements_to(first, NO_NODE, tail)
    }

    pub(super) fn statements_to(
        &mut self,
        first: u32,
        stop: u32,
        tail: bool,
    ) -> Result<(), Problem> {
        let in_begin = self.begin_body;
        self.begin_body = false;
        let mut pair = false;
        if in_begin && first != NO_NODE && first != stop {
            let mut h = [0u8; NAME];
            let hl = self.head(first, &mut h)?;
            let second = self.next(first)?;
            pair = &h[..hl] == b"loc"
                && second != NO_NODE
                && second != stop
                && self.next(second)? == stop;
        }
        let mut at = first;
        while at != NO_NODE && at != stop {
            let next = self.next(at)?;
            let last = next == stop;
            let mut h = [0u8; NAME];
            let hl = self.head(at, &mut h)?;
            let head = &h[..hl];
            if head == b"let" && !self.let_is_call(at)? {
                if last {
                    self.let_statements(at, tail)?;
                } else {
                    self.item_line()?;
                    self.write(b"{")?;
                    self.depth += 1;
                    self.let_statements(at, false)?;
                    self.depth -= 1;
                    self.item_line()?;
                    self.write(b"}")?;
                }
            } else if head == b"begin" {
                let inner = self.child(at, 1)?;
                self.begin_body = true;
                self.statements(inner, last && tail)?;
            } else if head == b"loc" {
            } else if head == b"import" {
                self.item_line()?;
                self.export_import_statement(at)?;
            } else if head == b"let-pat" {
                self.item_line()?;
                self.let_pat_rust(at)?;
                self.write(b";")?;
                let else_blk = self.child(at, 3)?;
                let body = if else_blk != NO_NODE {
                    self.next(else_blk)?
                } else {
                    NO_NODE
                };
                if body != NO_NODE {
                    self.statements(body, last && tail)?;
                }
            } else {
                self.item_line()?;
                self.expression_rust(at)?;
                if !last || !tail || pair {
                    self.write(b";")?;
                }
            }
            at = next;
        }
        Ok(())
    }

    fn mut_names(&mut self, index: u32) -> Result<u32, Problem> {
        if index == NO_NODE || self.node(index)?.kind != Kind::List {
            return Ok(NO_NODE);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        if &h[..hl] != b"let" {
            return Ok(NO_NODE);
        }
        let vector = self.child(index, 1)?;
        let first = self.node(vector)?.first;
        if first == NO_NODE || !self.binding_name(first)?.1 {
            return Ok(NO_NODE);
        }
        Ok(vector)
    }

    fn let_is_call(&mut self, index: u32) -> Result<bool, Problem> {
        let vector = self.child(index, 1)?;
        let first = self.node(vector)?.first;
        let (first, _) = self.binding_name(first)?;
        let mut t = [0u8; NAME];
        let l = self.word(first, &mut t)?;
        let name = &t[..l];
        Ok(is_temporary(name, b't')
            || is_temporary(name, b'c')
            || is_temporary(name, b'r')
            || is_temporary(name, b's')
            || is_temporary(name, b'x'))
    }

    pub(super) fn export_import_statement(&mut self, index: u32) -> Result<(), Problem> {
        let path = self.child(index, 1)?;
        self.write(b"use ")?;
        self.path(path)?;
        let at = self.next(path)?;
        if at != NO_NODE && self.node(at)?.first != NO_NODE {
            self.write(b"::{")?;
            let mut each = self.node(at)?.first;
            let mut first = true;
            while each != NO_NODE {
                if self.is(each, b":as")? {
                    self.write(b" as ")?;
                    each = self.next(each)?;
                    self.copy(each)?;
                } else {
                    if !first {
                        self.write(b", ")?;
                    }
                    self.copy(each)?;
                }
                first = false;
                each = self.next(each)?;
            }
            self.write(b"}")?;
        }
        self.write(b";")
    }

    fn let_statements(&mut self, index: u32, tail: bool) -> Result<(), Problem> {
        let vector = self.child(index, 1)?;
        let body = self.next(vector)?;
        let first_at = self.node(vector)?.first;
        let (first, mutable) = self.binding_name(first_at)?;
        let mut t = [0u8; NAME];
        let l = self.word(first, &mut t)?;
        let value = self.next(first)?;
        let after = self.next(value)?;
        let scope = self.scope.enter();
        if is_temporary(&t[..l], b'm') && after == NO_NODE {
            let inner = self.the_value(value)?;
            let ty = self.the_type(value)?;
            if ty != NO_NODE {
                let tt = self.type_of_type(ty)?;
                self.scope
                    .bind(&mut self.system, &mut self.tys, &t[..l], tt)?;
            }
            if self.next(body)? == NO_NODE && self.scrutinee_of(body, &t[..l])? {
                self.item_line()?;
                self.matching(body, inner)?;
                if !tail {
                    self.write(b";")?;
                }
                self.scope.leave(scope);
                return Ok(());
            }
        }
        let mut body = body;
        let mut_names = self.mut_names(body)?;
        if is_temporary(&t[..l], b'p') && (after != NO_NODE || mut_names != NO_NODE) {
            let mut p = Pattern::new();
            p.mutable = mutable;
            p.rooted(&t[..l]);
            let mut entry = after;
            while entry != NO_NODE {
                let v = self.next(entry)?;
                if !self.bind_place(entry, v, &mut p)? {
                    self.outside(&[b"a `let` of names not read from its value"]);
                }
                entry = self.next(v)?;
            }
            if mut_names != NO_NODE {
                let start = p.binding_count;
                let mut entry = self.node(mut_names)?.first;
                let mut all = true;
                while entry != NO_NODE && all {
                    let v = self.next(entry)?;
                    all = self.binding_name(entry)?.1 && self.bind_place(entry, v, &mut p)?;
                    entry = self.next(v)?;
                }
                if all {
                    body = self.next(mut_names)?;
                } else {
                    p.binding_count = start;
                    if after == NO_NODE {
                        self.outside(&[b"a `let` of names not read from its value"]);
                    }
                }
            }
            let ty = self.the_type(value)?;
            let ty = self.written_let_type(ty)?;
            self.item_line()?;
            self.write(b"let ")?;
            let root = Path::new();
            self.write_pattern(&p, &root, ty, false)?;
            if ty != NO_NODE {
                self.write(b": ")?;
                self.value_type(ty)?;
            }
            self.write(b" = ")?;
            let inner = self.the_value(value)?;
            self.value_of_type(ty, inner)?;
            self.write(b";")?;
            self.bind_names(&p)?;
        } else {
            let mut at = first_at;
            while at != NO_NODE {
                let v = self.next(at)?;
                let (entry, mutable) = self.binding_name(at)?;
                self.item_line()?;
                self.write(b"let ")?;
                if mutable {
                    self.write(b"mut ")?;
                }
                let mut n = [0u8; NAME];
                let nl = self.word(entry, &mut n)?;
                self.write(&n[..nl])?;
                let ty = self.the_type(v)?;
                let ty = self.written_let_type(ty)?;
                if ty != NO_NODE {
                    self.write(b": ")?;
                    self.value_type(ty)?;
                    let tt = self.type_of_type(ty)?;
                    self.scope
                        .bind(&mut self.system, &mut self.tys, &n[..nl], tt)?;
                }
                self.write(b" = ")?;
                let inner = self.the_value(v)?;
                self.value_of_type(ty, inner)?;
                self.write(b";")?;
                at = self.next(v)?;
            }
        }
        self.statements(body, tail)?;
        self.scope.leave(scope);
        Ok(())
    }

    pub(super) fn bind_names(&mut self, p: &Pattern) -> Result<(), Problem> {
        let mut i = 0;
        while i < p.binding_count {
            let b = p.bindings[i];
            self.scope.bind(
                &mut self.system,
                &mut self.tys,
                &b.name[..b.length],
                UNKNOWN,
            )?;
            i += 1;
        }
        Ok(())
    }

    fn has_hole(&mut self, ty: u32) -> Result<bool, Problem> {
        if ty == NO_NODE {
            return Ok(false);
        }
        let n = self.node(ty)?;
        if n.kind != Kind::List {
            return self.is(ty, b"_");
        }
        let mut h = [0u8; NAME];
        let hl = self.head(ty, &mut h)?;
        if (&h[..hl] == b"array" && n.children < 3)
            || &h[..hl] == b"impl-trait"
            || &h[..hl] == b"closure"
            || &h[..hl] == b"future"
            || &h[..hl] == b"generator"
        {
            return Ok(true);
        }
        let mut at = n.first;
        while at != NO_NODE {
            if self.has_hole(at)? || self.is(at, b":from")? {
                return Ok(true);
            }
            at = self.next(at)?;
        }
        Ok(false)
    }

    fn written_let_type(&mut self, ty: u32) -> Result<u32, Problem> {
        let generic = self.generic_own.length > 0 || self.generic_impl.length > 0;
        if self.has_hole(ty)? || (!generic && self.is_slice_value(ty)?) {
            return Ok(NO_NODE);
        }
        Ok(ty)
    }

    pub(super) fn is_slice_value(&mut self, ty: u32) -> Result<bool, Problem> {
        if ty == NO_NODE {
            return Ok(false);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(ty, &mut h)?;
        if &h[..hl] != b"slice" && &h[..hl] != b"slice-mut" {
            return Ok(false);
        }
        let mut at = self.node(ty)?.first;
        while at != NO_NODE {
            if self.is(at, b":region")? || self.is(at, b":from")? {
                return Ok(false);
            }
            at = self.next(at)?;
        }
        Ok(true)
    }

    fn the_type(&mut self, value: u32) -> Result<u32, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(value, &mut h)?;
        if &h[..hl] == b"the" {
            return self.child(value, 1);
        }
        Ok(NO_NODE)
    }

    pub(super) fn the_value(&mut self, value: u32) -> Result<u32, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(value, &mut h)?;
        if &h[..hl] == b"the" {
            return self.child(value, 2);
        }
        Ok(value)
    }
}
