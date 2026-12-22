// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::printer::Printer;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::window::output::Output;
use cap_common::window::store::Store;
use cap_lisp::emit::rules::{INTEGER, LIST, Rules};

use crate::registers::{self, Class};
use crate::rules::{self, Names};
use crate::trace::{Provenance, Trace};
use crate::tree::{self, Short};
use cap_common_riscv::encoding::registers::integer;
use cap_common_riscv::mnemonic::inverse_branch;

const FORM: usize = 32;
const DELETED: u8 = 1;
const CHANGED: u8 = 2;
const MATCHED: usize = 8;
const BOUND: usize = 8;
const SCAN: u32 = 256;
const REACH: u64 = 4000;

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Form {
    root: u32,
    flags: u8,
    start: u64,
    length: u64,
    lead: u64,
}

impl Form {
    fn write(&self, b: &mut [u8; FORM]) {
        b[0..4].copy_from_slice(&self.root.to_le_bytes());
        b[4] = self.flags;
        b[8..16].copy_from_slice(&self.start.to_le_bytes());
        b[16..24].copy_from_slice(&self.length.to_le_bytes());
        b[24..32].copy_from_slice(&self.lead.to_le_bytes());
    }

    fn read(b: &[u8; FORM]) -> Form {
        let mut r = [0u8; 4];
        r.copy_from_slice(&b[0..4]);
        let mut s = [0u8; 8];
        s.copy_from_slice(&b[8..16]);
        let mut l = [0u8; 8];
        l.copy_from_slice(&b[16..24]);
        let mut d = [0u8; 8];
        d.copy_from_slice(&b[24..32]);
        Form {
            root: u32::from_le_bytes(r),
            flags: b[4],
            start: u64::from_le_bytes(s),
            length: u64::from_le_bytes(l),
            lead: u64::from_le_bytes(d),
        }
    }
}

struct Bindings {
    names: [Short; BOUND],
    registers: [u8; BOUND],
    nodes: [u32; BOUND],
    count: usize,
}

impl Bindings {
    fn new() -> Bindings {
        Bindings {
            names: [Short::empty(); BOUND],
            registers: [0; BOUND],
            nodes: [NO_NODE; BOUND],
            count: 0,
        }
    }

    fn find(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.names[i].get() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }
}

pub struct Assembly {
    pub nodes: Nodes,
    pub provenance: Provenance,
    forms: Store,
    text: Bytes,
    tail_start: u64,
    tail_length: u64,
    pub fired: u64,
}

impl Assembly {
    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Assembly, Error> {
        Ok(Assembly {
            nodes: Nodes::new(system, directory, pages)?,
            provenance: Provenance::new(system, directory)?,
            forms: Store::new(system, directory, FORM, 2).map_err(window)?,
            text: Bytes::new(system, directory, pages).map_err(window)?,
            tail_start: 0,
            tail_length: 0,
            fired: 0,
        })
    }

    pub fn finish(&mut self, system: &mut System) {
        self.nodes.finish(system);
        self.provenance.finish(system);
        self.forms.finish(system);
        self.text.finish(system);
    }

    fn count(&self) -> u32 {
        self.forms.length() as u32
    }

    fn form(&mut self, system: &mut System, i: u32) -> Result<Form, Error> {
        let mut b = [0u8; FORM];
        self.forms.get(system, i as u64, &mut b).map_err(window)?;
        Ok(Form::read(&b))
    }

    fn set_form(&mut self, system: &mut System, i: u32, f: &Form) -> Result<(), Error> {
        let mut b = [0u8; FORM];
        f.write(&mut b);
        self.forms.set(system, i as u64, &b).map_err(window)
    }

    fn keep_source(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(u64, u64), Error> {
        let start = self.text.length();
        let length = nodes.source.length();
        let mut buffer = [0u8; 512];
        let mut at = 0;
        while at < length {
            let n = nodes.source.copy(system, at, &mut buffer).map_err(window)?;
            if n == 0 {
                break;
            }
            self.text.add(system, &buffer[..n]).map_err(window)?;
            at += n as u64;
        }
        Ok((start, length))
    }

    pub fn add(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let (start, length) = self.keep_source(system, nodes)?;
        let empty: [(Short, Short); 0] = [];
        let root_node = nodes.get(system, 0)?;
        let root = tree::copy(system, nodes, 0, &mut self.nodes, NO_NODE, &empty)?;
        let f = Form {
            root,
            flags: 0,
            start,
            length,
            lead: root_node.start.offset - nodes.origin,
        };
        let mut b = [0u8; FORM];
        f.write(&mut b);
        self.forms.add(system, &b).map_err(window)?;
        Ok(())
    }

    pub fn tail(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let (start, length) = self.keep_source(system, nodes)?;
        self.tail_start = start;
        self.tail_length = length;
        Ok(())
    }

    fn head(&mut self, system: &mut System, i: u32) -> Result<Short, Error> {
        let f = self.form(system, i)?;
        tree::head(system, &mut self.nodes, f.root)
    }

    fn deleted(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        Ok(self.form(system, i)?.flags & DELETED != 0)
    }

    fn delete(&mut self, system: &mut System, i: u32) -> Result<(), Error> {
        let mut f = self.form(system, i)?;
        f.flags |= DELETED;
        self.set_form(system, i, &f)
    }

    fn changed(&mut self, system: &mut System, i: u32) -> Result<(), Error> {
        let mut f = self.form(system, i)?;
        f.flags |= CHANGED;
        self.set_form(system, i, &f)
    }

    fn root_id(&mut self, system: &mut System, i: u32) -> Result<u64, Error> {
        let f = self.form(system, i)?;
        Ok(self.nodes.get(system, f.root)?.id)
    }

    fn is_label(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        Ok(self.head(system, i)?.get() == b"label")
    }

    fn is_directive(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        let h = self.head(system, i)?;
        Ok(h.length == 0 || h.bytes[0] == b'.')
    }

    fn is_instruction(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        Ok(!self.is_label(system, i)? && !self.is_directive(system, i)?)
    }

    fn following(&mut self, system: &mut System, i: u32) -> Result<u32, Error> {
        let mut k = i + 1;
        while k < self.count() && self.deleted(system, k)? {
            k += 1;
        }
        Ok(k)
    }

    fn operand(&mut self, system: &mut System, i: u32, k: u32) -> Result<u32, Error> {
        let f = self.form(system, i)?;
        tree::child(system, &mut self.nodes, f.root, k + 1)
    }

    fn last_operand(&mut self, system: &mut System, i: u32) -> Result<(u32, Short), Error> {
        let f = self.form(system, i)?;
        let last = self.nodes.get(system, f.root)?.last;
        Ok((last, tree::text(system, &mut self.nodes, last)?))
    }

    fn register(&mut self, system: &mut System, node: u32) -> Result<Option<u8>, Error> {
        if node == NO_NODE || self.nodes.get(system, node)?.kind != Kind::Symbol {
            return Ok(None);
        }
        let t = tree::text(system, &mut self.nodes, node)?;
        Ok(integer(t.get()))
    }

    fn names_register(&mut self, system: &mut System, node: u32, r: u8) -> Result<bool, Error> {
        let n = self.nodes.get(system, node)?;
        if n.kind != Kind::List {
            return Ok(self.register(system, node)? == Some(r));
        }
        let mut at = n.first;
        while at != NO_NODE {
            if self.names_register(system, at, r)? {
                return Ok(true);
            }
            at = self.nodes.get(system, at)?.next;
        }
        Ok(false)
    }

    fn reads(&mut self, system: &mut System, i: u32, class: Class, r: u8) -> Result<bool, Error> {
        let f = self.form(system, i)?;
        let first = self.nodes.get(system, f.root)?.first;
        let mut at = self.nodes.get(system, first)?.next;
        let mut position = 0;
        while at != NO_NODE {
            let destination = position == 0 && (class == Class::Write || class == Class::WriteLong);
            if !destination && self.names_register(system, at, r)? {
                return Ok(true);
            }
            position += 1;
            at = self.nodes.get(system, at)?.next;
        }
        Ok(false)
    }

    fn unconditional(&mut self, system: &mut System, i: u32) -> Result<(bool, bool), Error> {
        let h = self.head(system, i)?;
        let h = h.get();
        if h == b"j" || h == b"jr" || h == b"tail" {
            return Ok((true, false));
        }
        if h == b"ret" {
            return Ok((true, true));
        }
        if h == b"jal" || h == b"jalr" {
            let d = self.operand(system, i, 0)?;
            if self.register(system, d)? != Some(0) {
                return Ok((false, false));
            }
            if h == b"jal" {
                return Ok((true, false));
            }
            let base = self.operand(system, i, 1)?;
            let is_return = self.register(system, base)? == Some(1);
            return Ok((true, is_return));
        }
        Ok((false, false))
    }

    fn jump_label(&mut self, system: &mut System, i: u32) -> Result<Option<(u32, Short)>, Error> {
        let h = self.head(system, i)?;
        let h = h.get();
        let f = self.form(system, i)?;
        let children = self.nodes.get(system, f.root)?.children;
        if (h == b"j" && children == 2) || (h == b"jal" && children == 3) {
            if h == b"jal" {
                let d = self.operand(system, i, 0)?;
                if self.register(system, d)? != Some(0) {
                    return Ok(None);
                }
            }
            let (node, text) = self.last_operand(system, i)?;
            if self.nodes.get(system, node)?.kind == Kind::Symbol
                && self.register(system, node)?.is_none()
            {
                return Ok(Some((node, text)));
            }
        }
        Ok(None)
    }

    fn dead_from(
        &mut self,
        system: &mut System,
        start: u32,
        r: u8,
        budget: &mut u32,
    ) -> Result<bool, Error> {
        let mut k = start;
        while k < self.count() {
            if *budget == 0 {
                return Ok(false);
            }
            *budget -= 1;
            if self.deleted(system, k)? || self.is_label(system, k)? {
                k += 1;
                continue;
            }
            if self.is_directive(system, k)? {
                let h = self.head(system, k)?;
                if h.get() == b".loc" {
                    k += 1;
                    continue;
                }
                return Ok(false);
            }
            let h = self.head(system, k)?;
            let class = registers::class(h.get());
            match class {
                Class::Write | Class::WriteLong | Class::Read => {
                    if self.reads(system, k, class, r)? {
                        return Ok(false);
                    }
                    if class != Class::Read {
                        let d = self.operand(system, k, 0)?;
                        if self.register(system, d)? == Some(r) {
                            return Ok(true);
                        }
                    }
                }
                Class::Branch => {
                    if self.reads(system, k, class, r)? {
                        return Ok(false);
                    }
                    let (_, target) = self.last_operand(system, k)?;
                    let label = match self.label(system, target.get())? {
                        Some(l) => l,
                        None => return Ok(false),
                    };
                    if !self.dead_from(system, label, r, budget)? {
                        return Ok(false);
                    }
                }
                Class::Jump => {
                    if let Some((_, target)) = self.jump_label(system, k)? {
                        return match self.label(system, target.get())? {
                            Some(l) => self.dead_from(system, l, r, budget),
                            None => Ok(false),
                        };
                    }
                    let (_, is_return) = self.unconditional(system, k)?;
                    return Ok(is_return && registers::dead_at_return(r));
                }
                _ => return Ok(false),
            }
            k += 1;
        }
        Ok(false)
    }

    fn label(&mut self, system: &mut System, name: &[u8]) -> Result<Option<u32>, Error> {
        let mut found = None;
        let mut k = 0;
        while k < self.count() {
            if !self.deleted(system, k)? && self.is_label(system, k)? {
                let (_, t) = self.last_operand(system, k)?;
                if t.get() == name {
                    if found.is_some() {
                        return Ok(None);
                    }
                    found = Some(k);
                }
            }
            k += 1;
        }
        Ok(found)
    }

    pub fn combine(&mut self, system: &mut System, rules: &mut Rules) -> Result<(), Error> {
        let mut i = 0;
        while i < self.count() {
            if !self.deleted(system, i)? && self.is_instruction(system, i)? {
                let h = self.head(system, i)?;
                let mut key = Short::empty();
                if key.push(b"combine/") && key.push(h.get()) {
                    let mut r = rules.first(system, key.get())?;
                    while r != u32::MAX {
                        if self.try_row(system, rules, i, r)? {
                            break;
                        }
                        r = rules.rule(system, r)?.next;
                    }
                }
            }
            i += 1;
        }
        Ok(())
    }

    fn matches(
        &mut self,
        system: &mut System,
        rules: &mut Rules,
        record: u64,
        node: u32,
        bound: &mut Bindings,
    ) -> Result<Option<u64>, Error> {
        let r = rules.record(system, record)?;
        let n = self.nodes.get(system, node)?;
        if r.kind == LIST {
            if n.kind != Kind::List || n.bracket != Bracket::Round || n.children != r.children {
                return Ok(None);
            }
            let mut at = record + 1;
            let mut c = n.first;
            while c != NO_NODE {
                at = match self.matches(system, rules, at, c, bound)? {
                    Some(a) => a,
                    None => return Ok(None),
                };
                c = self.nodes.get(system, c)?.next;
            }
            return Ok(Some(record + r.size as u64));
        }
        if r.kind == INTEGER {
            if n.kind == Kind::Integer && n.value == r.value as u128 && n.negative == r.negative {
                return Ok(Some(record + 1));
            }
            return Ok(None);
        }
        let mut t = [0u8; 64];
        let tl = rules.text(system, &r, &mut t)?;
        let word = &t[..tl];
        if n.kind != Kind::Symbol {
            return Ok(None);
        }
        if tl > 1 && word[0] == b'?' {
            let reg = match self.register(system, node)? {
                Some(x) => x,
                None => return Ok(None),
            };
            match bound.find(word) {
                Some(b) => {
                    if bound.registers[b] != reg {
                        return Ok(None);
                    }
                }
                None => {
                    if bound.count == BOUND {
                        return Ok(None);
                    }
                    let name = match Short::new(word) {
                        Some(s) => s,
                        None => return Ok(None),
                    };
                    bound.names[bound.count] = name;
                    bound.registers[bound.count] = reg;
                    bound.nodes[bound.count] = node;
                    bound.count += 1;
                }
            }
            return Ok(Some(record + 1));
        }
        if self.nodes.is(system, &n, word)? {
            return Ok(Some(record + 1));
        }
        Ok(None)
    }

    fn try_row(
        &mut self,
        system: &mut System,
        rules: &mut Rules,
        i: u32,
        index: u32,
    ) -> Result<bool, Error> {
        let rule = rules.rule(system, index)?;
        let count = rule.pattern_count as usize;
        if count == 0 || count > MATCHED || rule.step_count != 1 {
            return Ok(false);
        }
        let mut forms = [0u32; MATCHED];
        let mut bound = Bindings::new();
        let mut record = rule.pattern;
        let mut k = i;
        let mut m = 0;
        while m < count {
            if k >= self.count() || !self.is_instruction(system, k)? {
                return Ok(false);
            }
            let f = self.form(system, k)?;
            record = match self.matches(system, rules, record, f.root, &mut bound)? {
                Some(r) => r,
                None => return Ok(false),
            };
            forms[m] = k;
            m += 1;
            k = self.following(system, k)?;
        }
        let after = k;
        let mut d = 0;
        while d < rule.any.count {
            let var = rule.any.words[d];
            let b = match bound.find(var.get()) {
                Some(b) => b,
                None => return Ok(false),
            };
            let t = bound.registers[b];
            if t == 0 || !self.read_only_as(system, rules, &rule, &forms[..count], var.get(), t)? {
                return Ok(false);
            }
            let mut budget = SCAN;
            if !self.rewritten(system, &forms[1..count], t)?
                && !self.dead_from(system, after, t, &mut budget)?
            {
                return Ok(false);
            }
            d += 1;
        }
        self.replace_row(system, rules, &rule, index, &forms[..count], &bound)?;
        Ok(true)
    }

    fn rewritten(&mut self, system: &mut System, forms: &[u32], t: u8) -> Result<bool, Error> {
        let mut m = 0;
        while m < forms.len() {
            let h = self.head(system, forms[m])?;
            if registers::class(h.get()) == Class::Write {
                let d = self.operand(system, forms[m], 0)?;
                if self.register(system, d)? == Some(t) {
                    return Ok(true);
                }
            }
            m += 1;
        }
        Ok(false)
    }

    fn read_only_as(
        &mut self,
        system: &mut System,
        rules: &mut Rules,
        rule: &cap_lisp::emit::rules::Rule,
        forms: &[u32],
        var: &[u8],
        t: u8,
    ) -> Result<bool, Error> {
        let mut defined = false;
        let mut record = rule.pattern;
        let mut m = 0;
        while m < forms.len() {
            let r = rules.record(system, record)?;
            let h = self.head(system, forms[m])?;
            if r.kind != LIST || registers::class(h.get()) != Class::Write {
                return Ok(false);
            }
            let f = self.form(system, forms[m])?;
            let first = self.nodes.get(system, f.root)?.first;
            let mut node = self.nodes.get(system, first)?.next;
            let mut at = record + 2;
            let mut position = 0;
            while node != NO_NODE {
                let rr = rules.record(system, at)?;
                let mut text = [0u8; 64];
                let tl = if rr.kind == LIST {
                    0
                } else {
                    rules.text(system, &rr, &mut text)?
                };
                let is_var = &text[..tl] == var;
                if position == 0 {
                    if is_var && !defined {
                        defined = true;
                        position += 1;
                        at += rr.size as u64;
                        node = self.nodes.get(system, node)?.next;
                        continue;
                    }
                } else if defined && !is_var && self.names_register(system, node, t)? {
                    return Ok(false);
                }
                position += 1;
                at += rr.size as u64;
                node = self.nodes.get(system, node)?.next;
            }
            record += r.size as u64;
            m += 1;
        }
        Ok(defined)
    }

    fn replace_row(
        &mut self,
        system: &mut System,
        rules: &mut Rules,
        rule: &cap_lisp::emit::rules::Rule,
        index: u32,
        forms: &[u32],
        bound: &Bindings,
    ) -> Result<(), Error> {
        let number = rules::COMBINE + index;
        let from = self.root_id(system, forms[0])?;
        let (root, _) = self.build(system, rules, rule.steps, NO_NODE, bound, number, from)?;
        let mut m = 1;
        while m < forms.len() {
            let id = self.root_id(system, forms[m])?;
            self.provenance
                .link(system, &mut self.nodes, root, number, id, Role::Merged)?;
            self.delete(system, forms[m])?;
            m += 1;
        }
        self.provenance
            .fired(system, &mut self.nodes, root, number)?;
        let mut f = self.form(system, forms[0])?;
        f.root = root;
        f.flags |= CHANGED;
        self.set_form(system, forms[0], &f)?;
        self.fired += 1;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        &mut self,
        system: &mut System,
        rules: &mut Rules,
        record: u64,
        parent: u32,
        bound: &Bindings,
        rule: u32,
        from: u64,
    ) -> Result<(u32, u64), Error> {
        let r = rules.record(system, record)?;
        if r.kind == LIST {
            let l = tree::list(system, &mut self.nodes, parent, Bracket::Round)?;
            self.provenance
                .made(system, &mut self.nodes, l, rule, from)?;
            let mut at = record + 1;
            let mut c = 0;
            while c < r.children {
                let (_, next) = self.build(system, rules, at, l, bound, rule, from)?;
                at = next;
                c += 1;
            }
            return Ok((l, record + r.size as u64));
        }
        if r.kind == INTEGER {
            let v = if r.negative {
                -(r.value as i128)
            } else {
                r.value as i128
            };
            let n = tree::integer(system, &mut self.nodes, parent, v)?;
            self.provenance
                .made(system, &mut self.nodes, n, rule, from)?;
            return Ok((n, record + 1));
        }
        let mut t = [0u8; 64];
        let tl = rules.text(system, &r, &mut t)?;
        let n = match bound.find(&t[..tl]) {
            Some(b) => tree::copy_atom(system, &mut self.nodes, bound.nodes[b], parent)?,
            None => {
                let n = tree::symbol(system, &mut self.nodes, parent, &t[..tl])?;
                self.provenance
                    .made(system, &mut self.nodes, n, rule, from)?;
                n
            }
        };
        Ok((n, record + 1))
    }

    fn label_follows(
        &mut self,
        system: &mut System,
        i: u32,
        name: &[u8],
    ) -> Result<Option<u32>, Error> {
        let mut k = self.following(system, i)?;
        while k < self.count() && self.is_label(system, k)? {
            let (_, t) = self.last_operand(system, k)?;
            if t.get() == name {
                return Ok(Some(k));
            }
            k = self.following(system, k)?;
        }
        Ok(None)
    }

    fn removed(
        &mut self,
        system: &mut System,
        kept: u32,
        removed: u32,
        rule: u32,
    ) -> Result<(), Error> {
        let id = self.root_id(system, removed)?;
        let f = self.form(system, kept)?;
        self.provenance
            .link(system, &mut self.nodes, f.root, rule, id, Role::Merged)?;
        self.provenance
            .fired(system, &mut self.nodes, f.root, rule)?;
        self.delete(system, removed)?;
        self.fired += 1;
        Ok(())
    }

    fn in_reach(&mut self, system: &mut System, i: u32, name: &[u8]) -> Result<bool, Error> {
        let found = match self.label(system, name)? {
            Some(f) => f,
            None => return Ok(false),
        };
        let (low, high) = if found < i { (found, i) } else { (i, found) };
        let mut bytes = 0;
        let mut k = low;
        while k <= high {
            if !self.deleted(system, k)? && !self.is_label(system, k)? {
                if self.is_directive(system, k)? {
                    return Ok(false);
                }
                let h = self.head(system, k)?;
                let h = h.get();
                let four = match registers::class(h) {
                    Class::Write | Class::Read | Class::Branch => true,
                    Class::Jump => h != b"call" && h != b"tail",
                    _ => false,
                };
                if !four {
                    return Ok(false);
                }
                bytes += 4;
                if bytes >= REACH {
                    return Ok(false);
                }
            }
            k += 1;
        }
        Ok(true)
    }

    pub fn tidy(&mut self, system: &mut System) -> Result<(), Error> {
        let mut i = 0;
        while i < self.count() {
            if self.deleted(system, i)? || !self.is_instruction(system, i)? {
                i += 1;
                continue;
            }
            if let Some((_, target)) = self.jump_label(system, i)?
                && let Some(label) = self.label_follows(system, i, target.get())?
            {
                self.removed(system, label, i, rules::JUMP_TO_NEXT)?;
                i += 1;
                continue;
            }
            let h = self.head(system, i)?;
            if let Some(inverse) = inverse_branch(h.get()) {
                let (target_node, target) = self.last_operand(system, i)?;
                if let Some(label) = self.label_follows(system, i, target.get())? {
                    self.removed(system, label, i, rules::BRANCH_TO_NEXT)?;
                    i += 1;
                    continue;
                }
                let j = self.following(system, i)?;
                if j < self.count()
                    && self.is_instruction(system, j)?
                    && let Some((jump_node, far)) = self.jump_label(system, j)?
                    && self.label_follows(system, j, target.get())?.is_some()
                    && self.in_reach(system, i, far.get())?
                {
                    self.invert(system, i, j, inverse, target_node, jump_node)?;
                }
            }
            i += 1;
        }
        Ok(())
    }

    fn invert(
        &mut self,
        system: &mut System,
        i: u32,
        j: u32,
        inverse: &[u8],
        target: u32,
        jump_target: u32,
    ) -> Result<(), Error> {
        let rule = rules::BRANCH_OVER_JUMP;
        let f = self.form(system, i)?;
        let branch = self.nodes.get(system, f.root)?;
        let head = tree::symbol(system, &mut self.nodes, NO_NODE, inverse)?;
        self.provenance
            .made(system, &mut self.nodes, head, rule, branch.id)?;
        tree::replace(system, &mut self.nodes, branch.first, head)?;
        let label = tree::copy_atom(system, &mut self.nodes, jump_target, NO_NODE)?;
        tree::replace(system, &mut self.nodes, target, label)?;
        let jump = self.root_id(system, j)?;
        self.provenance
            .link(system, &mut self.nodes, f.root, rule, jump, Role::Merged)?;
        self.provenance.link(
            system,
            &mut self.nodes,
            f.root,
            rule,
            branch.id,
            Role::Contributing,
        )?;
        self.provenance
            .fired(system, &mut self.nodes, f.root, rule)?;
        self.delete(system, j)?;
        self.changed(system, i)?;
        self.fired += 1;
        Ok(())
    }

    fn put(
        &mut self,
        system: &mut System,
        out: &mut Output,
        start: u64,
        length: u64,
    ) -> Result<(), Error> {
        let mut buffer = [0u8; 512];
        let mut at = 0;
        while at < length {
            let want = if length - at > 512 {
                512
            } else {
                (length - at) as usize
            };
            let n = self
                .text
                .copy(system, start + at, &mut buffer[..want])
                .map_err(window)?;
            if n == 0 {
                break;
            }
            out.write(system, &buffer[..n]).map_err(window)?;
            at += n as u64;
        }
        Ok(())
    }

    pub fn write(
        &mut self,
        system: &mut System,
        out: &mut Output,
        printer: &mut Printer,
        trace: &mut Option<Trace>,
        names: &mut Names,
    ) -> Result<(), Error> {
        let mut i = 0;
        while i < self.count() {
            let f = self.form(system, i)?;
            if f.flags & DELETED == 0 {
                if f.flags & CHANGED != 0 {
                    self.put(system, out, f.start, f.lead)?;
                    printer.datum(system, &mut self.nodes, f.root, out)?;
                } else {
                    self.put(system, out, f.start, f.length)?;
                }
                if let Some(t) = trace {
                    t.output(system, &mut self.nodes, &mut self.provenance, f.root, names)?;
                }
            }
            i += 1;
        }
        let (s, l) = (self.tail_start, self.tail_length);
        self.put(system, out, s, l)
    }
}
