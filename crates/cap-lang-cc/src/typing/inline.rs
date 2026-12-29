// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind as Atom;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_infer::text::{Name, ShortName, Text};

use crate::typing::declarations::Meaning;
use crate::typing::fault::Fault;
use crate::typing::source::{bytes, child, first, get, head, is_head, is_map, is_vector, next, symbol};
use crate::typing::state::{INLINE_TEMPLATES, InlineSpec, InlineTemplate, MAX_SPECS, MAX_SPEC_ARGS};
use crate::typing::types::Kind;

use super::Typing;
use super::emit::fnv1a_name;

impl Typing {
    pub fn add_const_fn(&mut self, name: &[u8], val: i128) {
        if val < i64::MIN as i128 || val > i64::MAX as i128 {
            return;
        }
        let h = fnv1a_name(name);
        let b = (h as usize) & 4095;
        let v = val as i64;
        let mut idx = self.const_fn_heads[b];
        while idx != u16::MAX {
            if self.const_fns[idx as usize].0 == h {
                self.const_fns[idx as usize].1 = v;
                return;
            }
            idx = self.const_fn_next[idx as usize];
        }
        if self.const_fn_count < self.const_fns.len() {
            let pos = self.const_fn_count;
            self.const_fns[pos] = (h, v);
            self.const_fn_next[pos] = self.const_fn_heads[b];
            self.const_fn_heads[b] = pos as u16;
            self.const_fn_count += 1;
        }
    }

    pub fn add_inline_template(&mut self, name: Name, pos: u64) {
        if self.find_inline_template(&name).is_some() {
            return;
        }
        if self.inline_template_count < INLINE_TEMPLATES {
            let i = self.inline_template_count;
            self.inline_templates[i] = InlineTemplate { name, pos };
            self.inline_template_count += 1;
        }
    }

    pub fn const_return_body(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<Option<i128>, Fault> {
        if index == NO_NODE || depth > 16 {
            return Ok(None);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(None),
        };
        match h.get() {
            b"begin" => {
                let mut c = child(system, nodes, index, 1)?;
                while c != NO_NODE {
                    if is_head(system, nodes, c, b"loc")? {
                        c = next(system, nodes, c)?;
                        continue;
                    }
                    if is_head(system, nodes, c, b"return")? {
                        let e = child(system, nodes, c, 1)?;
                        return if e == NO_NODE {
                            Ok(None)
                        } else {
                            self.constant_value(system, nodes, e)
                        };
                    }
                    if is_head(system, nodes, c, b"if")? {
                        let cond = child(system, nodes, c, 1)?;
                        let then_b = next(system, nodes, cond)?;
                        let else_b = next(system, nodes, then_b)?;
                        if let Some(cv) = self.constant_value(system, nodes, cond)? {
                            let taken = if cv != 0 { then_b } else { else_b };
                            if taken != NO_NODE
                                && let Some(rv) =
                                    self.const_return_body(system, nodes, taken, depth + 1)?
                            {
                                return Ok(Some(rv));
                            }
                            if taken == NO_NODE || self.pure(system, nodes, taken)? {
                                c = next(system, nodes, c)?;
                                continue;
                            }
                        }
                    }
                    if is_head(system, nodes, c, b"begin")? {
                        if let Some(rv) = self.const_return_body(system, nodes, c, depth + 1)? {
                            return Ok(Some(rv));
                        }
                        if child(system, nodes, c, 1)? == NO_NODE {
                            c = next(system, nodes, c)?;
                            continue;
                        }
                    }
                    return Ok(None);
                }
                Ok(None)
            }
            b"return" => {
                let e = child(system, nodes, index, 1)?;
                if e == NO_NODE {
                    Ok(None)
                } else {
                    self.constant_value(system, nodes, e)
                }
            }
            _ => Ok(None),
        }
    }

    pub fn find_const_fn(&self, name: &Name) -> Option<i128> {
        let h = fnv1a_name(name.get());
        let b = (h as usize) & 4095;
        let mut idx = self.const_fn_heads[b];
        while idx != u16::MAX {
            if self.const_fns[idx as usize].0 == h {
                return Some(self.const_fns[idx as usize].1 as i128);
            }
            idx = self.const_fn_next[idx as usize];
        }
        None
    }

    pub fn find_inline_template(&self, name: &Name) -> Option<usize> {
        let mut i = 0;
        while i < self.inline_template_count {
            if self.inline_templates[i].name == *name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn get_or_add_spec(
        &mut self,
        template_idx: usize,
        base_name: &Name,
        arg_count: u8,
        has_const: &[bool; MAX_SPEC_ARGS],
        const_vals: &[i128; MAX_SPEC_ARGS],
        has_sym: &[bool; MAX_SPEC_ARGS],
        const_syms: &[ShortName; MAX_SPEC_ARGS],
        const_sym_offs: &[i128; MAX_SPEC_ARGS],
        ne_param: u8,
        ne_field: ShortName,
        ne_val: i128,
    ) -> Option<usize> {
        let mut i = 0;
        while i < self.spec_count {
            let s = &self.specs[i];
            if s.template as usize == template_idx
                && s.arg_count == arg_count
                && s.ne_param == ne_param
                && (ne_param == u8::MAX || (s.ne_field == ne_field && s.ne_val == ne_val))
            {
                let mut same = true;
                let mut k = 0usize;
                while k < arg_count as usize && k < MAX_SPEC_ARGS {
                    if s.has_const[k] != has_const[k]
                        || (has_const[k] && s.const_vals[k] != const_vals[k])
                        || s.has_sym[k] != has_sym[k]
                        || (has_sym[k]
                            && (s.const_syms[k] != const_syms[k]
                                || s.const_sym_offs[k] != const_sym_offs[k]))
                    {
                        same = false;
                        break;
                    }
                    k += 1;
                }
                if same {
                    return Some(i);
                }
            }
            i += 1;
        }
        if self.spec_count >= MAX_SPECS {
            return None;
        }
        let idx = self.spec_count;
        let mut nbuf = Text::new();
        nbuf.put(base_name.get());
        nbuf.put(b"__s");
        nbuf.number(idx as i64);
        let spec_name = Name::from(nbuf.get())?;
        self.specs[idx] = InlineSpec {
            template: template_idx as u16,
            spec_name,
            arg_count,
            has_const: *has_const,
            const_vals: *const_vals,
            has_sym: *has_sym,
            const_syms: *const_syms,
            const_sym_offs: *const_sym_offs,
            ne_param,
            ne_field,
            ne_val,
            declared: false,
        };
        self.spec_count += 1;
        Some(idx)
    }

    pub fn needs_inline_template(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE || depth > 128 {
            return Ok(false);
        }
        let n = get(system, nodes, index)?;
        if n.kind != Atom::List {
            return Ok(false);
        }
        if let Some(h) = head(system, nodes, index)? {
            if h.is(b"asm") {
                let mut part = child(system, nodes, index, 1)?;
                if is_map(system, nodes, part)? {
                    part = next(system, nodes, part)?;
                }
                let outputs = if part != NO_NODE {
                    next(system, nodes, part)?
                } else {
                    NO_NODE
                };
                let inputs = if outputs != NO_NODE {
                    next(system, nodes, outputs)?
                } else {
                    NO_NODE
                };
                if inputs != NO_NODE && is_vector(system, nodes, inputs)? {
                    let mut o = first(system, nodes, inputs)?;
                    while o != NO_NODE {
                        let mut p = first(system, nodes, o)?;
                        if symbol(system, nodes, p)?.is_some() {
                            p = next(system, nodes, p)?;
                        }
                        let mut cbuf = [0u8; 16];
                        if let Ok(Some(cl)) = bytes(system, nodes, p, &mut cbuf)
                            && (crate::typing::gnu::immediate_constraint(&cbuf[..cl])
                                || (cl == 1 && cbuf[0] == b'S'))
                        {
                            let expr = next(system, nodes, p)?;
                            if expr != NO_NODE && !self.is_literal_node(system, nodes, expr, 0)? {
                                return Ok(true);
                            }
                        }
                        o = next(system, nodes, o)?;
                    }
                }
                return Ok(false);
            }
            if h.is(b"switch") {
                let cond = child(system, nodes, index, 1)?;
                if symbol(system, nodes, cond)?.is_some() {
                    return Ok(true);
                }
            }
            if h.is(b"call") {
                let callee = child(system, nodes, index, 1)?;
                if let Some(s) = symbol(system, nodes, callee)?
                    && self.find_inline_template(&s).is_some()
                {
                    let mut arg = next(system, nodes, callee)?;
                    while arg != NO_NODE {
                        if !self.is_literal_node(system, nodes, arg, 0)? {
                            return Ok(true);
                        }
                        arg = next(system, nodes, arg)?;
                    }
                }
            }
        }
        let mut c = first(system, nodes, index)?;
        while c != NO_NODE {
            if self.needs_inline_template(system, nodes, c, depth + 1)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    pub fn node_mentions_symbol(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        target: &Name,
        depth: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE || depth > 96 {
            return Ok(true);
        }
        let n = get(system, nodes, index)?;
        if n.kind == Atom::Symbol {
            return Ok(match symbol(system, nodes, index)? {
                Some(s) => s == *target,
                None => false,
            });
        }
        if n.kind != Atom::List {
            return Ok(false);
        }
        let mut c = first(system, nodes, index)?;
        while c != NO_NODE {
            if self.node_mentions_symbol(system, nodes, c, target, depth + 1)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    pub fn symbolic_address(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<ShortName>, Fault> {
        match self.symbolic_address_offset(system, nodes, index)? {
            Some((sym, 0)) => Ok(Some(sym)),
            _ => Ok(None),
        }
    }

    pub fn symbolic_address_offset(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut index: u32,
    ) -> Result<Option<(ShortName, i128)>, Fault> {
        let mut depth = 0u32;
        let mut off: i128 = 0;
        while index != NO_NODE && depth < 16 {
            depth += 1;
            if is_head(system, nodes, index, b"cast")? {
                index = child(system, nodes, index, 2)?;
                continue;
            }
            if is_head(system, nodes, index, b"add")? || is_head(system, nodes, index, b"sub")? {
                let is_sub = is_head(system, nodes, index, b"sub")?;
                let a = child(system, nodes, index, 1)?;
                let b = next(system, nodes, a)?;
                if let Some(cv) = self.constant_value(system, nodes, b)? {
                    let ta = self.type_of(system, nodes, a)?;
                    let ta = self.decay(ta)?;
                    let step = if self.types.is_pointer(ta) {
                        let s = self.types.get(self.types.get(ta).inner).size;
                        if s == 0 { 1 } else { s as i128 }
                    } else {
                        1
                    };
                    off += if is_sub { -cv * step } else { cv * step };
                    index = a;
                    continue;
                }
                return Ok(None);
            }
            if is_head(system, nodes, index, b"addr-of")? {
                let mut inner = child(system, nodes, index, 1)?;
                let mut fdepth = 0u32;
                while inner != NO_NODE && fdepth < 16 {
                    fdepth += 1;
                    if is_head(system, nodes, inner, b"field")? {
                        let base = child(system, nodes, inner, 1)?;
                        let fname_node = next(system, nodes, base)?;
                        let bt = self.type_of(system, nodes, base)?;
                        let fsym = match symbol(system, nodes, fname_node)? {
                            Some(s) => s,
                            None => return Ok(None),
                        };
                        let fname = match Name::from(fsym.get()) {
                            Some(n) => n,
                            None => return Ok(None),
                        };
                        match self.field_offset(system, bt, &fname, 0)? {
                            Some((_, fo)) => {
                                off += fo as i128;
                                inner = base;
                                continue;
                            }
                            None => return Ok(None),
                        }
                    }
                    if is_head(system, nodes, inner, b"index")? {
                        let base = child(system, nodes, inner, 1)?;
                        let idx_node = next(system, nodes, base)?;
                        let idx_val = match self.constant_value(system, nodes, idx_node)? {
                            Some(v) => v,
                            None => return Ok(None),
                        };
                        let bt = self.type_of(system, nodes, base)?;
                        let elem = self.types.get(self.types.get(bt).inner).size;
                        off += idx_val * (if elem == 0 { 1 } else { elem as i128 });
                        inner = base;
                        continue;
                    }
                    if is_head(system, nodes, inner, b"deref")? {
                        index = child(system, nodes, inner, 1)?;
                        inner = NO_NODE;
                        break;
                    }
                    break;
                }
                if inner == NO_NODE {
                    continue;
                }
                if let Some(s) = symbol(system, nodes, inner)? {
                    if let Some(l) = self.local(&s) {
                        if l.is_static {
                            return Ok(Some((l.cap, off)));
                        }
                        return Ok(None);
                    }
                    if let Some(sn) = ShortName::from(s.get()) {
                        return Ok(Some((sn, off)));
                    }
                }
                return Ok(None);
            }
            if let Some(s) = symbol(system, nodes, index)? {
                if let Some(l) = self.local(&s) {
                    if !l.const_sym.is_empty() {
                        return Ok(Some((l.const_sym, l.const_sym_off + off)));
                    }
                    return Ok(None);
                }
                if let Some(e) = self.decls.find(system, &s)?
                    && (e.meaning == Meaning::Function || self.types.get(e.ty).kind == Kind::Array)
                    && let Some(sn) = ShortName::from(s.get())
                {
                    return Ok(Some((sn, off)));
                }
            }
            break;
        }
        Ok(None)
    }

    fn is_literal_node(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE || depth > 16 {
            return Ok(false);
        }
        let n = get(system, nodes, index)?;
        if n.kind == Atom::Integer || n.kind == Atom::Boolean {
            return Ok(true);
        }
        if n.kind == Atom::List
            && let Some(h) = head(system, nodes, index)?
        {
            if h.is(b"the") || h.is(b"cast") {
                let inner = child(system, nodes, index, 2)?;
                return self.is_literal_node(system, nodes, inner, depth + 1);
            }
            if h.is(b"neg") || h.is(b"not") || h.is(b"bit-not") {
                let inner = child(system, nodes, index, 1)?;
                return self.is_literal_node(system, nodes, inner, depth + 1);
            }
        }
        Ok(false)
    }
}
