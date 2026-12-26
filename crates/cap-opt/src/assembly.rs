// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::printer::Printer;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::text::bytes::Bytes;
use cap_common::text::names::Names as LabelNames;
use cap_common::window::hash_index::{HashIndex, mix64};
use cap_common::window::output::Output;
use cap_common::window::store::Store;
use cap_lisp::emit::rules::{INTEGER, LIST, Rules};

use crate::barriers;
use crate::density;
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
    label_names: LabelNames,
    label_index: HashIndex,
    dup_labels: bool,
    directory: [u8; 1024],
    directory_length: usize,
    tail_start: u64,
    tail_length: u64,
    pub fired: u64,
    pub bisect_limit: Option<u64>,
}

impl Assembly {
    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Assembly, Error> {
        let mut dir = [0u8; 1024];
        let dn = if directory.len() > 1024 {
            1024
        } else {
            directory.len()
        };
        dir[..dn].copy_from_slice(&directory[..dn]);
        let idx_pages = if pages > 16 { 16 } else { pages };
        Ok(Assembly {
            nodes: Nodes::new(system, directory, pages)?,
            provenance: Provenance::new(system, directory)?,
            forms: Store::new(system, directory, FORM, pages).map_err(window)?,
            text: Bytes::new(system, directory, pages).map_err(window)?,
            label_names: LabelNames::new(system, directory, pages).map_err(window)?,
            label_index: HashIndex::new(system, directory, idx_pages).map_err(window)?,
            dup_labels: false,
            directory: dir,
            directory_length: dn,
            tail_start: 0,
            tail_length: 0,
            fired: 0,
            bisect_limit: None,
        })
    }

    pub fn finish(&mut self, system: &mut System) {
        self.nodes.finish(system);
        self.provenance.finish(system);
        self.forms.finish(system);
        self.text.finish(system);
        self.label_names.finish(system);
        self.label_index.finish(system);
    }

    fn can_fire(&self) -> bool {
        match self.bisect_limit {
            Some(limit) => self.fired < limit,
            None => true,
        }
    }

    fn node_text_hash(&mut self, system: &mut System, node: u32) -> Result<u64, Error> {
        let n = self.nodes.get(system, node)?;
        let len = n.text_length as usize;
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut buf = [0u8; 128];
        let mut at = 0usize;
        while at < len {
            let rem = len - at;
            let chunk = if rem < buf.len() { rem } else { buf.len() };
            let got = self
                .nodes
                .values
                .copy(system, n.text + at as u64, &mut buf[..chunk])
                .map_err(window)?;
            if got == 0 {
                break;
            }
            let mut i = 0;
            while i < got {
                h ^= buf[i] as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
                i += 1;
            }
            at += got;
        }
        Ok(mix64(h))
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
        let form_idx = self.forms.add(system, &b).map_err(window)?;
        if tree::head(system, &mut self.nodes, root)?.get() == b"label" {
            let last = self.nodes.get(system, root)?.last;
            let h = self.node_text_hash(system, last)?;
            self.label_index
                .insert(system, h, form_idx, form_idx)
                .map_err(window)?;
            if !self.dup_labels {
                let lnode = self.nodes.get(system, last)?;
                let len = lnode.text_length as usize;
                if len > 256 {
                    self.dup_labels = true;
                } else if len > 0 {
                    let mut lbuf = [0u8; 256];
                    self.nodes
                        .values
                        .copy(system, lnode.text, &mut lbuf[..len])
                        .map_err(window)?;
                    if self
                        .label_names
                        .find(system, &lbuf[..len])
                        .map_err(window)?
                        .is_some()
                    {
                        self.dup_labels = true;
                    } else {
                        let dir = self.directory;
                        self.label_names
                            .add(system, &dir[..self.directory_length], &lbuf[..len])
                            .map_err(window)?;
                    }
                }
            }
        }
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
        if f.flags & DELETED == 0 && self.is_label(system, i)? {
            let last = self.last_operand_node(system, i)?;
            let h = self.node_text_hash(system, last)?;
            let _ = self.label_index.remove(system, h, i as u64).map_err(window)?;
        }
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

    fn last_operand_node(&mut self, system: &mut System, i: u32) -> Result<u32, Error> {
        let f = self.form(system, i)?;
        Ok(self.nodes.get(system, f.root)?.last)
    }

    fn cap_or_int_register(&mut self, system: &mut System, node: u32) -> Result<Option<u8>, Error> {
        if node == NO_NODE || self.nodes.get(system, node)?.kind != Kind::Symbol {
            return Ok(None);
        }
        let t = tree::text(system, &mut self.nodes, node)?;
        let w = t.get();
        if let Some(r) = integer(w) {
            return Ok(Some(r));
        }
        if w.len() >= 2 && w[0] == b'c' {
            return Ok(integer(&w[1..]));
        }
        Ok(None)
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
        if h == b"j"
            || h == b"jr"
            || h == b"tail"
            || h == b"cj"
            || h == b"cjr"
            || h == b"yj"
            || h == b"yjr"
        {
            return Ok((true, false));
        }
        if h == b"ret" || h == b"cret" || h == b"yret" {
            return Ok((true, true));
        }
        if h == b"jal"
            || h == b"jalr"
            || h == b"cjal"
            || h == b"cjalr"
            || h == b"yjal"
            || h == b"yjalr"
        {
            let d = self.operand(system, i, 0)?;
            if self.register(system, d)? != Some(0) {
                return Ok((false, false));
            }
            if h == b"jal" || h == b"cjal" || h == b"yjal" {
                return Ok((true, false));
            }
            let base = self.operand(system, i, 1)?;
            let is_return = self.register(system, base)? == Some(1);
            return Ok((true, is_return));
        }
        Ok((false, false))
    }

    fn jump_label(&mut self, system: &mut System, i: u32) -> Result<Option<u32>, Error> {
        let h = self.head(system, i)?;
        let h = h.get();
        let f = self.form(system, i)?;
        let children = self.nodes.get(system, f.root)?.children;
        let is_short = (h == b"j" || h == b"cj" || h == b"yj") && children == 2;
        let is_long = (h == b"jal" || h == b"cjal" || h == b"yjal") && children == 3;
        if is_short || is_long {
            if is_long {
                let d = self.operand(system, i, 0)?;
                if self.register(system, d)? != Some(0) {
                    return Ok(None);
                }
            }
            let node = self.last_operand_node(system, i)?;
            if self.nodes.get(system, node)?.kind == Kind::Symbol
                && self.register(system, node)?.is_none()
            {
                return Ok(Some(node));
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
                    let target = self.last_operand_node(system, k)?;
                    let label = match self.label(system, target)? {
                        Some(l) => l,
                        None => return Ok(false),
                    };
                    if !self.dead_from(system, label, r, budget)? {
                        return Ok(false);
                    }
                }
                Class::Jump => {
                    if let Some(target) = self.jump_label(system, k)? {
                        return match self.label(system, target)? {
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

    fn label(&mut self, system: &mut System, target_node: u32) -> Result<Option<u32>, Error> {
        let h = self.node_text_hash(system, target_node)?;
        let mut probe = self.label_index.probe(h);
        let mut found: Option<u32> = None;
        while let Some((_, idx)) = self
            .label_index
            .probe_next(system, h, &mut probe)
            .map_err(window)?
        {
            let k = idx as u32;
            if !self.deleted(system, k)? && self.is_label(system, k)? {
                let lbl = self.last_operand_node(system, k)?;
                if tree::same_text(system, &mut self.nodes, lbl, target_node)? {
                    if found.is_some() {
                        return Ok(None);
                    }
                    found = Some(k);
                }
            }
        }
        Ok(found)
    }

    pub fn combine(&mut self, system: &mut System, rules: &mut Rules) -> Result<(), Error> {
        let mut i = 0;
        while i < self.count() {
            if !self.can_fire() {
                break;
            }
            if !self.deleted(system, i)? && self.is_instruction(system, i)? {
                let h = self.head(system, i)?;
                let mut key = Short::empty();
                if key.push(b"combine/") && key.push(h.get()) {
                    let mut r = rules.first(system, key.get())?;
                    while r != u32::MAX {
                        if !self.can_fire() {
                            break;
                        }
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
        target_node: u32,
    ) -> Result<Option<u32>, Error> {
        let mut k = self.following(system, i)?;
        while k < self.count() && self.is_label(system, k)? {
            let lbl = self.last_operand_node(system, k)?;
            if tree::same_text(system, &mut self.nodes, lbl, target_node)? {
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

    fn is_four_byte_insn(&mut self, system: &mut System, k: u32) -> Result<bool, Error> {
        let h = self.head(system, k)?;
        let h = h.get();
        Ok(match registers::class(h) {
            Class::Write | Class::Read | Class::Branch => true,
            Class::Jump => h != b"call" && h != b"tail",
            _ => false,
        })
    }

    fn in_reach(&mut self, system: &mut System, i: u32, target_node: u32) -> Result<bool, Error> {
        if !self.is_four_byte_insn(system, i)? {
            return Ok(false);
        }
        if self.dup_labels {
            let found = match self.label(system, target_node)? {
                Some(f) => f,
                None => return Ok(false),
            };
            let (low, high) = if found < i { (found, i) } else { (i, found) };
            let mut bytes = 0;
            let mut k = low;
            while k <= high {
                if !self.deleted(system, k)? && !self.is_label(system, k)? {
                    if self.is_directive(system, k)? || !self.is_four_byte_insn(system, k)? {
                        return Ok(false);
                    }
                    bytes += 4;
                    if bytes >= REACH {
                        return Ok(false);
                    }
                }
                k += 1;
            }
            return Ok(true);
        }
        let count = self.count();
        // Forward scan bounded by REACH bytes and directive barriers; return on first hit.
        let mut bytes: u64 = 4;
        let mut k = i + 1;
        while k < count {
            if !self.deleted(system, k)? {
                if self.is_label(system, k)? {
                    let lbl = self.last_operand_node(system, k)?;
                    if tree::same_text(system, &mut self.nodes, lbl, target_node)? {
                        return Ok(true);
                    }
                } else {
                    if self.is_directive(system, k)? || !self.is_four_byte_insn(system, k)? {
                        break;
                    }
                    bytes += 4;
                    if bytes >= REACH {
                        break;
                    }
                }
            }
            k += 1;
        }
        // Backward scan bounded by REACH bytes and directive barriers; return on first hit.
        let mut bytes: u64 = 4;
        let mut k = i;
        while k > 0 {
            k -= 1;
            if !self.deleted(system, k)? {
                if self.is_label(system, k)? {
                    let lbl = self.last_operand_node(system, k)?;
                    if tree::same_text(system, &mut self.nodes, lbl, target_node)? {
                        return Ok(true);
                    }
                } else {
                    if self.is_directive(system, k)? || !self.is_four_byte_insn(system, k)? {
                        break;
                    }
                    bytes += 4;
                    if bytes >= REACH {
                        break;
                    }
                }
            }
        }
        Ok(false)
    }

    fn operand_reg(&mut self, system: &mut System, i: u32, k: u32) -> Result<Option<u8>, Error> {
        let op = self.operand(system, i, k)?;
        self.register(system, op)
    }

    fn operand_int(&mut self, system: &mut System, i: u32, k: u32) -> Result<Option<i64>, Error> {
        let op = self.operand(system, i, k)?;
        self.int_literal(system, op)
    }

    fn int_literal(&mut self, system: &mut System, node: u32) -> Result<Option<i64>, Error> {
        if node == NO_NODE {
            return Ok(None);
        }
        let n = self.nodes.get(system, node)?;
        if n.kind != Kind::Integer || n.value > i64::MAX as u128 {
            return Ok(None);
        }
        let v = n.value as i64;
        Ok(Some(if n.negative { -v } else { v }))
    }

    fn local_label(
        &mut self,
        system: &mut System,
        from: u32,
        target_node: u32,
    ) -> Result<Option<u32>, Error> {
        if self.dup_labels {
            return Ok(None);
        }
        let count = self.count();
        let hi = if from + 64 < count { from + 64 } else { count };
        let mut k = from + 1;
        while k < hi {
            if !self.deleted(system, k)? && self.is_label(system, k)? {
                let lbl = self.last_operand_node(system, k)?;
                if tree::same_text(system, &mut self.nodes, lbl, target_node)? {
                    return Ok(Some(k));
                }
            }
            k += 1;
        }
        let lo = from.saturating_sub(64);
        let mut k = from;
        while k > lo {
            k -= 1;
            if !self.deleted(system, k)? && self.is_label(system, k)? {
                let lbl = self.last_operand_node(system, k)?;
                if tree::same_text(system, &mut self.nodes, lbl, target_node)? {
                    return Ok(Some(k));
                }
            }
        }
        Ok(None)
    }

    fn dead_local(
        &mut self,
        system: &mut System,
        start: u32,
        r: u8,
        depth: u8,
    ) -> Result<bool, Error> {
        if r == 0 {
            return Ok(true);
        }
        let count = self.count();
        let mut k = start;
        let mut steps = 0u32;
        while k < count && steps < 48 {
            steps += 1;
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
                    if depth == 0 {
                        return Ok(false);
                    }
                    let target = self.last_operand_node(system, k)?;
                    let Some(lbl) = self.local_label(system, k, target)? else {
                        return Ok(false);
                    };
                    if !self.dead_local(system, lbl + 1, r, depth - 1)? {
                        return Ok(false);
                    }
                }
                Class::Jump => {
                    if let Some(target) = self.jump_label(system, k)? {
                        if depth == 0 {
                            return Ok(false);
                        }
                        let Some(lbl) = self.local_label(system, k, target)? else {
                            return Ok(false);
                        };
                        return self.dead_local(system, lbl + 1, r, depth - 1);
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

    fn dead_after(
        &mut self,
        system: &mut System,
        insn: u32,
        class: Class,
        r: u8,
        depth: u8,
    ) -> Result<bool, Error> {
        match class {
            Class::Branch => {
                if depth == 0 {
                    return Ok(false);
                }
                let target = self.last_operand_node(system, insn)?;
                let Some(lbl) = self.local_label(system, insn, target)? else {
                    return Ok(false);
                };
                if !self.dead_local(system, lbl + 1, r, depth - 1)? {
                    return Ok(false);
                }
                self.dead_local(system, insn + 1, r, depth)
            }
            Class::Jump => self.dead_local(system, insn, r, depth),
            _ => self.dead_local(system, insn + 1, r, depth),
        }
    }

    fn replace_reg_in_node(
        &mut self,
        system: &mut System,
        node: u32,
        from: u8,
        to_node: u32,
    ) -> Result<bool, Error> {
        let n = self.nodes.get(system, node)?;
        if n.kind != Kind::List {
            if self.register(system, node)? == Some(from) {
                let copy = tree::copy_atom(system, &mut self.nodes, to_node, NO_NODE)?;
                tree::replace(system, &mut self.nodes, node, copy)?;
                return Ok(true);
            }
            return Ok(false);
        }
        let mut changed = false;
        let mut at = n.first;
        while at != NO_NODE {
            let next = self.nodes.get(system, at)?.next;
            changed |= self.replace_reg_in_node(system, at, from, to_node)?;
            at = next;
        }
        Ok(changed)
    }

    fn is_int_only_consumer(op: &[u8]) -> bool {
        op == b"add"
            || op == b"addi"
            || op == b"sub"
            || op == b"xor"
            || op == b"xori"
            || op == b"and"
            || op == b"andi"
            || op == b"or"
            || op == b"ori"
            || op == b"sll"
            || op == b"slli"
            || op == b"srl"
            || op == b"srli"
            || op == b"sra"
            || op == b"srai"
            || op == b"slt"
            || op == b"slti"
            || op == b"sltu"
            || op == b"sltiu"
            || op == b"addw"
            || op == b"addiw"
            || op == b"subw"
            || op == b"sllw"
            || op == b"slliw"
            || op == b"srlw"
            || op == b"srliw"
            || op == b"sraw"
            || op == b"sraiw"
            || op == b"mul"
            || op == b"mulh"
            || op == b"mulhu"
            || op == b"mulhsu"
            || op == b"div"
            || op == b"divu"
            || op == b"rem"
            || op == b"remu"
            || op == b"mulw"
            || op == b"divw"
            || op == b"divuw"
            || op == b"remw"
            || op == b"remuw"
            || op == b"mv"
            || op == b"neg"
            || op == b"not"
            || op == b"seqz"
            || op == b"snez"
            || op == b"sltz"
            || op == b"sgtz"
            || op == b"sext.w"
            || op == b"negw"
            || op == b"beq"
            || op == b"bne"
            || op == b"blt"
            || op == b"bge"
            || op == b"bltu"
            || op == b"bgeu"
            || op == b"beqz"
            || op == b"bnez"
    }

    fn is_int_producer(op: &[u8]) -> bool {
        Self::is_int_only_consumer(op)
            || op == b"lui"
            || op == b"lb"
            || op == b"lh"
            || op == b"lw"
            || op == b"ld"
            || op == b"lbu"
            || op == b"lhu"
            || op == b"lwu"
            || op == b"cgetaddr"
            || op == b"cgetbase"
            || op == b"cgetlen"
            || op == b"cgettag"
            || op == b"cgetperm"
            || op == b"cgettype"
            || op == b"cgettop"
            || op == b"cgethigh"
            || op == b"cgetflags"
            || op == b"ctestsubset"
            || op == b"cseqx"
            || op == b"cseteqx"
            || op == b"csub"
            || op == b"cram"
            || op == b"crrl"
            || op == b"yaddr"
            || op == b"ybase"
            || op == b"ylen"
            || op == b"ytag"
            || op == b"yperm"
            || op == b"ytype"
            || op == b"yhigh"
            || op == b"ytop"
            || op == b"ysubset"
            || op == b"yseq"
    }

    fn is_cap_producer(op: &[u8]) -> bool {
        op == b"cmove"
            || op == b"cincaddr"
            || op == b"cincaddrimm"
            || op == b"csetaddr"
            || op == b"csetbounds"
            || op == b"csetboundsexact"
            || op == b"csetboundsimm"
            || op == b"csetboundsrndn"
            || op == b"csetoffset"
            || op == b"csethigh"
            || op == b"candperm"
            || op == b"ccleartag"
            || op == b"cseal"
            || op == b"cunseal"
            || op == b"csealentry"
            || op == b"lc"
            || op == b"clc"
            || op == b"auipcc"
            || op == b"cspecialr"
            || op == b"ymv"
            || op == b"yadd"
            || op == b"yaddi"
            || op == b"ysetaddr"
            || op == b"ybounds"
            || op == b"yboundsr"
            || op == b"yandperm"
            || op == b"ycleartag"
            || op == b"yseal"
            || op == b"yunseal"
            || op == b"ly"
            || op == b"auipy"
    }

    #[allow(clippy::too_many_arguments)]
    fn rewrite_imm_op(
        &mut self,
        system: &mut System,
        i1: u32,
        i2: u32,
        new_op: &[u8],
        dst: u32,
        src: u32,
        imm: i64,
    ) -> Result<(), Error> {
        let rule = rules::PEEPHOLE;
        let id1 = self.root_id(system, i1)?;
        let id2 = self.root_id(system, i2)?;
        let list = tree::list(system, &mut self.nodes, NO_NODE, Bracket::Round)?;
        let head = tree::symbol(system, &mut self.nodes, list, new_op)?;
        let _ = tree::copy_atom(system, &mut self.nodes, dst, list)?;
        let _ = tree::copy_atom(system, &mut self.nodes, src, list)?;
        let imm_node = tree::integer(system, &mut self.nodes, list, imm as i128)?;
        self.provenance
            .made(system, &mut self.nodes, list, rule, id2)?;
        self.provenance
            .made(system, &mut self.nodes, head, rule, id2)?;
        self.provenance
            .made(system, &mut self.nodes, imm_node, rule, id1)?;
        self.provenance
            .link(system, &mut self.nodes, list, rule, id1, Role::Merged)?;
        self.provenance
            .link(system, &mut self.nodes, list, rule, id2, Role::Contributing)?;
        self.provenance.fired(system, &mut self.nodes, list, rule)?;
        let mut f2 = self.form(system, i2)?;
        f2.root = list;
        f2.flags |= CHANGED;
        self.set_form(system, i2, &f2)?;
        self.delete(system, i1)?;
        self.fired += 1;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn rewrite_branch(
        &mut self,
        system: &mut System,
        i1: u32,
        i2: u32,
        new_op: &[u8],
        lhs: u32,
        rhs: u32,
        target: u32,
    ) -> Result<(), Error> {
        let rule = rules::PEEPHOLE;
        let id1 = self.root_id(system, i1)?;
        let id2 = self.root_id(system, i2)?;
        let list = tree::list(system, &mut self.nodes, NO_NODE, Bracket::Round)?;
        let head = tree::symbol(system, &mut self.nodes, list, new_op)?;
        let _ = tree::copy_atom(system, &mut self.nodes, lhs, list)?;
        let _ = tree::copy_atom(system, &mut self.nodes, rhs, list)?;
        let _ = tree::copy_atom(system, &mut self.nodes, target, list)?;
        self.provenance
            .made(system, &mut self.nodes, list, rule, id2)?;
        self.provenance
            .made(system, &mut self.nodes, head, rule, id2)?;
        self.provenance
            .link(system, &mut self.nodes, list, rule, id1, Role::Merged)?;
        self.provenance
            .link(system, &mut self.nodes, list, rule, id2, Role::Contributing)?;
        self.provenance.fired(system, &mut self.nodes, list, rule)?;
        let mut f2 = self.form(system, i2)?;
        f2.root = list;
        f2.flags |= CHANGED;
        self.set_form(system, i2, &f2)?;
        self.delete(system, i1)?;
        self.fired += 1;
        Ok(())
    }

    fn merge_forms(&mut self, system: &mut System, kept: u32, removed: u32) -> Result<(), Error> {
        let rule = rules::PEEPHOLE;
        let id_rem = self.root_id(system, removed)?;
        let f_kept = self.form(system, kept)?;
        self.provenance.link(
            system,
            &mut self.nodes,
            f_kept.root,
            rule,
            id_rem,
            Role::Merged,
        )?;
        self.provenance
            .fired(system, &mut self.nodes, f_kept.root, rule)?;
        self.delete(system, removed)?;
        self.changed(system, kept)?;
        self.fired += 1;
        Ok(())
    }

    fn next_insn_in_block(&mut self, system: &mut System, i: u32) -> Result<Option<u32>, Error> {
        let count = self.count();
        let mut k = i + 1;
        while k < count {
            if self.deleted(system, k)? {
                k += 1;
                continue;
            }
            if self.is_label(system, k)? {
                return Ok(None);
            }
            if self.is_directive(system, k)? {
                let h = self.head(system, k)?;
                if h.get() == b".loc" {
                    k += 1;
                    continue;
                }
                return Ok(None);
            }
            return Ok(Some(k));
        }
        Ok(None)
    }

    fn peephole_once(&mut self, system: &mut System) -> Result<bool, Error> {
        let before = self.fired;
        let count = self.count();
        let mut i = 0u32;
        while i < count {
            if !self.can_fire() {
                break;
            }
            if self.deleted(system, i)? || !self.is_instruction(system, i)? {
                i += 1;
                continue;
            }
            let h1 = self.head(system, i)?;
            let op1 = h1.get();
            if barriers::is_asm_barrier(op1) {
                i += 1;
                continue;
            }
            let f1 = self.form(system, i)?;
            let c1 = self.nodes.get(system, f1.root)?.children;

            // 1. Tag-preserving self-move elimination: (cmove r r), (ymv r r), (cincaddrimm r r 0), (yaddi r r 0).
            // Never delete (addi r r 0) or (mv r r) because on CHERI targets they clear the capability tag bit.
            let is_self_nop = if (op1 == b"cincaddrimm" || op1 == b"yaddi") && c1 == 4 {
                let d = self.operand(system, i, 0)?;
                let s = self.operand(system, i, 1)?;
                let imm = self.operand(system, i, 2)?;
                self.register(system, d)? == self.register(system, s)?
                    && self.register(system, d)?.is_some()
                    && self.int_literal(system, imm)? == Some(0)
            } else if (op1 == b"cmove" || op1 == b"ymv") && c1 == 3 {
                let d = self.operand(system, i, 0)?;
                let s = self.operand(system, i, 1)?;
                self.register(system, d)? == self.register(system, s)?
                    && self.register(system, d)?.is_some()
            } else {
                false
            };
            if is_self_nop {
                self.delete(system, i)?;
                self.fired += 1;
                i += 1;
                continue;
            }

            // 1b. Simplify (xor|or d x zero) -> (addi d x 0)
            if (op1 == b"xor" || op1 == b"or") && c1 == 4 {
                let d1 = self.operand(system, i, 0)?;
                let a1 = self.operand(system, i, 1)?;
                let b1 = self.operand(system, i, 2)?;
                let ra = self.register(system, a1)?;
                let rb = self.register(system, b1)?;
                if ra == Some(0) || rb == Some(0) {
                    let x = if rb == Some(0) { a1 } else { b1 };
                    let rule = rules::PEEPHOLE;
                    let id1 = self.root_id(system, i)?;
                    let list = tree::list(system, &mut self.nodes, NO_NODE, Bracket::Round)?;
                    let head = tree::symbol(system, &mut self.nodes, list, b"addi")?;
                    let _ = tree::copy_atom(system, &mut self.nodes, d1, list)?;
                    let _ = tree::copy_atom(system, &mut self.nodes, x, list)?;
                    let z = tree::integer(system, &mut self.nodes, list, 0)?;
                    self.provenance
                        .made(system, &mut self.nodes, list, rule, id1)?;
                    self.provenance
                        .made(system, &mut self.nodes, head, rule, id1)?;
                    self.provenance
                        .made(system, &mut self.nodes, z, rule, id1)?;
                    self.provenance.link(
                        system,
                        &mut self.nodes,
                        list,
                        rule,
                        id1,
                        Role::Contributing,
                    )?;
                    self.provenance.fired(system, &mut self.nodes, list, rule)?;
                    let mut f = self.form(system, i)?;
                    f.root = list;
                    f.flags |= CHANGED;
                    self.set_form(system, i, &f)?;
                    self.fired += 1;
                    continue;
                }
            }

            // 1c. Intra-block constant-zero propagation: (addi t zero 0) used only by int consumers before overwrite
            if op1 == b"addi" && c1 == 4 {
                let t_node = self.operand(system, i, 0)?;
                let z_node = self.operand(system, i, 1)?;
                let k_node = self.operand(system, i, 2)?;
                if let (Some(t), Some(0), Some(0)) = (
                    self.register(system, t_node)?,
                    self.register(system, z_node)?,
                    self.int_literal(system, k_node)?,
                ) && t != 0
                {
                    let mut uses = [0u32; 8];
                    let mut use_count = 0usize;
                    let mut can_prop = false;
                    let mut cur = i;
                    let mut steps = 0u32;
                    while steps < 12 {
                        let Some(nxt) = self.next_insn_in_block(system, cur)? else {
                            break;
                        };
                        cur = nxt;
                        steps += 1;
                        let nh = self.head(system, cur)?;
                        let nop = nh.get();
                        let nclass = registers::class(nop);
                        if self.reads(system, cur, nclass, t)? {
                            if !Self::is_int_only_consumer(nop) || use_count == uses.len() {
                                can_prop = false;
                                break;
                            }
                            uses[use_count] = cur;
                            use_count += 1;
                        }
                        if (nclass == Class::Write || nclass == Class::WriteLong)
                            && self.operand_reg(system, cur, 0)? == Some(t)
                        {
                            can_prop = use_count > 0;
                            break;
                        }
                        if nclass == Class::Unknown {
                            can_prop = false;
                            break;
                        }
                        if nclass == Class::Branch || nclass == Class::Jump {
                            if use_count > 0 && self.dead_after(system, cur, nclass, t, 2)? {
                                can_prop = true;
                            }
                            break;
                        }
                    }
                    if can_prop {
                        let mut u = 0usize;
                        while u < use_count {
                            let ui = uses[u];
                            let uf = self.form(system, ui)?;
                            let uh = self.head(system, ui)?;
                            let uclass = registers::class(uh.get());
                            let first_u = self.nodes.get(system, uf.root)?.first;
                            let mut at = self.nodes.get(system, first_u)?.next;
                            let mut pos = 0usize;
                            while at != NO_NODE {
                                let next = self.nodes.get(system, at)?.next;
                                let is_dst = pos == 0
                                    && (uclass == Class::Write || uclass == Class::WriteLong);
                                if !is_dst {
                                    let _ = self.replace_reg_in_node(system, at, t, z_node)?;
                                }
                                pos += 1;
                                at = next;
                            }
                            self.changed(system, ui)?;
                            u += 1;
                        }
                        self.delete(system, i)?;
                        self.fired += 1;
                        i += 1;
                        continue;
                    }
                }
            }

            let Some(j) = self.next_insn_in_block(system, i)? else {
                i += 1;
                continue;
            };
            let h2 = self.head(system, j)?;
            let op2 = h2.get();
            if barriers::is_asm_barrier(op2) {
                i += 1;
                continue;
            }
            let f2 = self.form(system, j)?;
            let c2 = self.nodes.get(system, f2.root)?.children;
            let class1 = registers::class(op1);
            let class2 = registers::class(op2);

            // 2. Immediate folding: (addi t zero K) followed by consumer reading t (t dead after j)
            if op1 == b"addi" && c1 == 4 {
                let t_node = self.operand(system, i, 0)?;
                let z_node = self.operand(system, i, 1)?;
                let k_node = self.operand(system, i, 2)?;
                if let (Some(t), Some(0), Some(k)) = (
                    self.register(system, t_node)?,
                    self.register(system, z_node)?,
                    self.int_literal(system, k_node)?,
                ) && t != 0
                {
                    let overwrites_t = (class2 == Class::Write || class2 == Class::WriteLong)
                        && self.operand_reg(system, j, 0)? == Some(t);
                    if (overwrites_t || self.dead_after(system, j, class2, t, 3)?)
                        && (-2048..=2047).contains(&k)
                    {
                        let mut folded = false;
                        if c2 == 4 && class2 == Class::Write {
                            let d2 = self.operand(system, j, 0)?;
                            let a2 = self.operand(system, j, 1)?;
                            let b2 = self.operand(system, j, 2)?;
                            let ra = self.register(system, a2)?;
                            let rb = self.register(system, b2)?;
                            if (op2 == b"add" || op2 == b"xor" || op2 == b"and" || op2 == b"or")
                                && (rb == Some(t) || ra == Some(t))
                                && ra != rb
                            {
                                let x = if rb == Some(t) { a2 } else { b2 };
                                let new_op: &[u8] = if op2 == b"add" {
                                    b"addi"
                                } else if op2 == b"xor" {
                                    if k == 0 { b"addi" } else { b"xori" }
                                } else if op2 == b"or" {
                                    if k == 0 { b"addi" } else { b"ori" }
                                } else {
                                    b"andi"
                                };
                                self.rewrite_imm_op(system, i, j, new_op, d2, x, k)?;
                                folded = true;
                            } else if op2 == b"sub"
                                && rb == Some(t)
                                && ra != Some(t)
                                && (-2047..=2048).contains(&k)
                            {
                                self.rewrite_imm_op(system, i, j, b"addi", d2, a2, -k)?;
                                folded = true;
                            } else if (op2 == b"slt" || op2 == b"sltu")
                                && rb == Some(t)
                                && ra != Some(t)
                            {
                                let new_op: &[u8] = if op2 == b"slt" { b"slti" } else { b"sltiu" };
                                self.rewrite_imm_op(system, i, j, new_op, d2, a2, k)?;
                                folded = true;
                            } else if op2 == b"cincaddr" && rb == Some(t) && ra != Some(t) {
                                self.rewrite_imm_op(system, i, j, b"cincaddrimm", d2, a2, k)?;
                                folded = true;
                            } else if op2 == b"yadd" && rb == Some(t) && ra != Some(t) {
                                self.rewrite_imm_op(system, i, j, b"yaddi", d2, a2, k)?;
                                folded = true;
                            }
                        } else if c2 == 4 && (op2 == b"beq" || op2 == b"bne") && k == 0 {
                            let a2 = self.operand(system, j, 0)?;
                            let b2 = self.operand(system, j, 1)?;
                            let lbl = self.operand(system, j, 2)?;
                            let ra = self.register(system, a2)?;
                            let rb = self.register(system, b2)?;
                            if (ra == Some(t) || rb == Some(t)) && ra != rb {
                                let x = if rb == Some(t) { a2 } else { b2 };
                                self.rewrite_branch(system, i, j, op2, x, z_node, lbl)?;
                                folded = true;
                            }
                        }
                        if folded {
                            i = j;
                            continue;
                        }
                    }
                }
            }

            // 3. Compare-to-branch folding: (sltu t zero x) / (sltiu t x 1) / (xor t x y) / (sub t x y) + (beq|bne t zero L)
            if c1 == 4 && c2 == 4 && (op2 == b"beq" || op2 == b"bne") {
                let t_node = self.operand(system, i, 0)?;
                let b_lhs = self.operand(system, j, 0)?;
                let b_rhs = self.operand(system, j, 1)?;
                let b_lbl = self.operand(system, j, 2)?;
                if let Some(t) = self.register(system, t_node)?
                    && t != 0
                {
                    let matches_branch = (self.register(system, b_lhs)? == Some(t)
                        && self.register(system, b_rhs)? == Some(0))
                        || (self.register(system, b_rhs)? == Some(t)
                            && self.register(system, b_lhs)? == Some(0));
                    if matches_branch && self.dead_after(system, j, class2, t, 3)? {
                        let a1 = self.operand(system, i, 1)?;
                        let b1 = self.operand(system, i, 2)?;
                        let mut folded = false;
                        if op1 == b"sltu" && self.register(system, a1)? == Some(0) {
                            self.rewrite_branch(system, i, j, op2, b1, a1, b_lbl)?;
                            folded = true;
                        } else if op1 == b"sltiu" && self.int_literal(system, b1)? == Some(1) {
                            let inv = if op2 == b"beq" { b"bne" } else { b"beq" };
                            let z = if self.register(system, b_rhs)? == Some(0) {
                                b_rhs
                            } else {
                                b_lhs
                            };
                            self.rewrite_branch(system, i, j, inv, a1, z, b_lbl)?;
                            folded = true;
                        } else if op1 == b"xor" || op1 == b"sub" {
                            self.rewrite_branch(system, i, j, op2, a1, b1, b_lbl)?;
                            folded = true;
                        }
                        if folded {
                            i = j;
                            continue;
                        }
                    }
                }
            }

            // 4. Source copy forwarding: (cmove|ymv|mv|addi0 t x) -> immediately-following consumer j when t dead after j
            let src_copy = if (op1 == b"cmove" || op1 == b"ymv") && c1 == 3 {
                let t = self.operand_reg(system, i, 0)?;
                let x_node = self.operand(system, i, 1)?;
                let x = self.register(system, x_node)?;
                match (t, x) {
                    (Some(t), Some(x)) if t != 0 && t != x => Some((t, x_node, true)),
                    _ => None,
                }
            } else if op1 == b"mv" && c1 == 3 {
                let t = self.operand_reg(system, i, 0)?;
                let x_node = self.operand(system, i, 1)?;
                let x = self.register(system, x_node)?;
                match (t, x) {
                    (Some(t), Some(x)) if t != 0 && t != x => Some((t, x_node, false)),
                    _ => None,
                }
            } else if op1 == b"addi" && c1 == 4 {
                let t = self.operand_reg(system, i, 0)?;
                let x_node = self.operand(system, i, 1)?;
                let x = self.register(system, x_node)?;
                let imm = self.operand_int(system, i, 2)?;
                match (t, x, imm) {
                    (Some(t), Some(x), Some(0)) if t != 0 && t != x => Some((t, x_node, false)),
                    _ => None,
                }
            } else {
                None
            };
            if let Some((t, x_node, is_cap_copy)) = src_copy {
                let can_forward = if is_cap_copy {
                    (class2 == Class::Write || class2 == Class::Read || class2 == Class::Branch)
                        && self.reads(system, j, class2, t)?
                } else {
                    Self::is_int_only_consumer(op2) && self.reads(system, j, class2, t)?
                };
                if can_forward {
                    let overwrites_t = (class2 == Class::Write || class2 == Class::WriteLong)
                        && self.operand_reg(system, j, 0)? == Some(t);
                    if overwrites_t || self.dead_after(system, j, class2, t, 3)? {
                        let first2 = self.nodes.get(system, f2.root)?.first;
                        let mut at = self.nodes.get(system, first2)?.next;
                        let mut pos = 0usize;
                        let mut did = false;
                        while at != NO_NODE {
                            let next = self.nodes.get(system, at)?.next;
                            let is_dst =
                                pos == 0 && (class2 == Class::Write || class2 == Class::WriteLong);
                            if !is_dst {
                                did |= self.replace_reg_in_node(system, at, t, x_node)?;
                            }
                            pos += 1;
                            at = next;
                        }
                        if did {
                            self.merge_forms(system, j, i)?;
                            i = j;
                            continue;
                        }
                    }
                }
            }

            // 5. Destination copy forwarding: i writes t, followed by j = (cmove|ymv|mv|addi0 d t) when t dead after j
            if class1 == Class::Write && c1 >= 2 {
                let t_node = self.operand(system, i, 0)?;
                if let Some(t) = self.register(system, t_node)?
                    && t != 0
                {
                    let dst_copy = if ((op2 == b"cmove" || op2 == b"ymv")
                        && c2 == 3
                        && Self::is_cap_producer(op1))
                        || (op2 == b"mv" && c2 == 3 && Self::is_int_producer(op1))
                    {
                        let d_node = self.operand(system, j, 0)?;
                        let s = self.operand_reg(system, j, 1)?;
                        if s == Some(t) && self.register(system, d_node)?.unwrap_or(0) != 0 {
                            Some(d_node)
                        } else {
                            None
                        }
                    } else if op2 == b"addi" && c2 == 4 && Self::is_int_producer(op1) {
                        let d_node = self.operand(system, j, 0)?;
                        let s = self.operand_reg(system, j, 1)?;
                        let imm = self.operand_int(system, j, 2)?;
                        if s == Some(t)
                            && imm == Some(0)
                            && self.register(system, d_node)?.unwrap_or(0) != 0
                        {
                            Some(d_node)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some(d_node) = dst_copy {
                        let d = self.register(system, d_node)?.unwrap_or(0);
                        if d == t || self.dead_local(system, j + 1, t, 3)? {
                            let copy = tree::copy_atom(system, &mut self.nodes, d_node, NO_NODE)?;
                            tree::replace(system, &mut self.nodes, t_node, copy)?;
                            self.merge_forms(system, i, j)?;
                            continue;
                        }
                    }
                }
            }

            i += 1;
        }
        Ok(self.fired != before)
    }

    pub fn peephole(&mut self, system: &mut System) -> Result<(), Error> {
        let mut pass = 0;
        while pass < 6 {
            if !self.peephole_once(system)? {
                break;
            }
            pass += 1;
        }
        Ok(())
    }

    pub fn tidy(&mut self, system: &mut System) -> Result<(), Error> {
        let mut i = 0;
        while i < self.count() {
            if !self.can_fire() {
                break;
            }
            if self.deleted(system, i)? || !self.is_instruction(system, i)? {
                i += 1;
                continue;
            }
            if let Some(target_node) = self.jump_label(system, i)? {
                if let Some(label) = self.label_follows(system, i, target_node)? {
                    self.removed(system, label, i, rules::JUMP_TO_NEXT)?;
                    i += 1;
                    continue;
                }
                if let Some(lbl) = self.local_label(system, i, target_node)?
                    && let Some(next_i) = self.next_insn_in_block(system, lbl)?
                    && let Some(far_node) = self.jump_label(system, next_i)?
                    && !tree::same_text(system, &mut self.nodes, far_node, target_node)?
                {
                    let copy = tree::copy_atom(system, &mut self.nodes, far_node, NO_NODE)?;
                    tree::replace(system, &mut self.nodes, target_node, copy)?;
                    self.changed(system, i)?;
                    self.fired += 1;
                }
                i += 1;
                continue;
            }
            let h = self.head(system, i)?;
            if let Some(inverse) = inverse_branch(h.get()) {
                let target_node = self.last_operand_node(system, i)?;
                if let Some(label) = self.label_follows(system, i, target_node)? {
                    self.removed(system, label, i, rules::BRANCH_TO_NEXT)?;
                    i += 1;
                    continue;
                }
                let j = self.following(system, i)?;
                if j < self.count()
                    && self.is_instruction(system, j)?
                    && let Some(jump_node) = self.jump_label(system, j)?
                    && self.label_follows(system, j, target_node)?.is_some()
                    && self.in_reach(system, i, jump_node)?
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

    /// Select compressed `C` / `Zcy` / CHERIoT 16-bit instructions where representable
    /// while preserving natural capability alignment and provenance (`OPTC-008`, `OPTC-005`).
    pub fn compress(&mut self, system: &mut System, target: &Target) -> Result<(), Error> {
        let count = self.count();
        let mut i = 0u32;
        while i < count {
            if !self.can_fire() {
                break;
            }
            if self.deleted(system, i)? || !self.is_instruction(system, i)? {
                i += 1;
                continue;
            }
            let h = self.head(system, i)?;
            let op = h.get();
            if barriers::is_asm_barrier(op) {
                i += 1;
                continue;
            }
            let f = self.form(system, i)?;
            let children = self.nodes.get(system, f.root)?.children;
            let op0 = if children >= 2 {
                self.operand(system, i, 0)?
            } else {
                NO_NODE
            };
            let op1 = if children >= 3 {
                self.operand(system, i, 1)?
            } else {
                NO_NODE
            };
            let op2 = if children >= 4 {
                self.operand(system, i, 2)?
            } else {
                NO_NODE
            };
            let r0 = if op0 != NO_NODE {
                self.cap_or_int_register(system, op0)?
            } else {
                None
            };
            let r1 = if op1 != NO_NODE {
                self.cap_or_int_register(system, op1)?
            } else {
                None
            };
            let r2 = if op2 != NO_NODE {
                self.cap_or_int_register(system, op2)?
            } else {
                None
            };
            let imm = if op2 != NO_NODE {
                self.int_literal(system, op2)?
            } else if op1 != NO_NODE {
                self.int_literal(system, op1)?
            } else {
                None
            };
            let mut mem_base: Option<u8> = None;
            let mut mem_off: Option<i64> = None;
            let mut mem_base_node = NO_NODE;
            let mut mem_off_node = NO_NODE;
            if op1 != NO_NODE
                && self.nodes.get(system, op1)?.kind == Kind::List
                && tree::head(system, &mut self.nodes, op1)?.get() == b"mem"
            {
                let bnode = tree::child(system, &mut self.nodes, op1, 1)?;
                let onode = tree::child(system, &mut self.nodes, op1, 2)?;
                mem_base = self.cap_or_int_register(system, bnode)?;
                mem_off = self.int_literal(system, onode)?;
                mem_base_node = bnode;
                mem_off_node = onode;
            }
            if let Some(cf) =
                density::select_compressed(target, op, r0, r1, r2, imm, mem_base, mem_off)
            {
                let orig_id = self.root_id(system, i)?;
                let rule = rules::COMPRESS;
                let list = tree::list(system, &mut self.nodes, NO_NODE, Bracket::Round)?;
                let head = tree::symbol(system, &mut self.nodes, list, cf.op)?;
                self.provenance
                    .made(system, &mut self.nodes, list, rule, orig_id)?;
                self.provenance
                    .made(system, &mut self.nodes, head, rule, orig_id)?;
                let ops = [op0, op1, op2];
                let mut k = 0;
                while k < cf.keep_count {
                    let src = ops[cf.keep[k]];
                    let _ = tree::copy_atom(system, &mut self.nodes, src, list)?;
                    k += 1;
                }
                if (cf.mem_sp_imm || cf.mem_reg_imm)
                    && mem_base_node != NO_NODE
                    && mem_off_node != NO_NODE
                {
                    let mem = tree::list(system, &mut self.nodes, list, Bracket::Round)?;
                    let msym = tree::symbol(system, &mut self.nodes, mem, b"mem")?;
                    self.provenance
                        .made(system, &mut self.nodes, mem, rule, orig_id)?;
                    self.provenance
                        .made(system, &mut self.nodes, msym, rule, orig_id)?;
                    let _ = tree::copy_atom(system, &mut self.nodes, mem_base_node, mem)?;
                    let _ = tree::copy_atom(system, &mut self.nodes, mem_off_node, mem)?;
                }
                self.provenance.link(
                    system,
                    &mut self.nodes,
                    list,
                    rule,
                    orig_id,
                    Role::Contributing,
                )?;
                self.provenance
                    .fired(system, &mut self.nodes, list, rule)?;
                let mut f_new = self.form(system, i)?;
                f_new.root = list;
                f_new.flags |= CHANGED;
                self.set_form(system, i, &f_new)?;
                self.fired += 1;
            }
            i += 1;
        }
        Ok(())
    }

    /// Merge duplicate read-only `.rodata` scalar/string constants while preserving
    /// natural capability alignment (`OPTC-008`, `OPTC-005`) and skipping writable/MMIO sections.
    pub fn merge_rodata_constants(
        &mut self,
        system: &mut System,
        target: &Target,
    ) -> Result<(), Error> {
        let dir = self.directory;
        let d = &dir[..self.directory_length];
        let mut const_index = HashIndex::new(system, d, 4).map_err(window)?;
        let cap_align = density::natural_cap_align(target);
        let count = self.count();
        let mut in_rodata = false;
        let mut cur_align = 1u64;
        let mut i = 0u32;
        while i < count {
            if !self.can_fire() {
                break;
            }
            if self.deleted(system, i)? {
                i += 1;
                continue;
            }
            let h = self.head(system, i)?;
            let hw = h.get();
            if hw == b".section" {
                let sec_node = self.operand(system, i, 0)?;
                let sec = tree::text(system, &mut self.nodes, sec_node)?;
                in_rodata = density::is_mergeable_rodata_section(sec.get());
                cur_align = 1;
                i += 1;
                continue;
            }
            if hw == b".text" || hw == b".data" || hw == b".bss" {
                in_rodata = false;
                cur_align = 1;
                i += 1;
                continue;
            }
            if hw == b".align" || hw == b".p2align" || hw == b".balign" {
                let a_node = self.operand(system, i, 0)?;
                if let Some(a) = self.int_literal(system, a_node)?
                    && a > 0
                {
                    let aligned = if hw == b".balign" {
                        a as u64
                    } else if a < 16 {
                        1u64 << (a as u32)
                    } else {
                        cap_align
                    };
                    if aligned > cur_align {
                        cur_align = aligned;
                    }
                }
                i += 1;
                continue;
            }
            if in_rodata && self.is_label(system, i)? {
                let next_i = self.following(system, i)?;
                if next_i < count && !self.deleted(system, next_i)? {
                    let dh = self.head(system, next_i)?;
                    if density::is_const_data_directive(dh.get()) {
                        let df = self.form(system, next_i)?;
                        let dn = self.nodes.get(system, df.root)?;
                        if dn.children == 2 {
                            let val_node = self.operand(system, next_i, 0)?;
                            let vn = self.nodes.get(system, val_node)?;
                            // Only merge literal integer/text payloads (never symbol relocations!).
                            if vn.kind == Kind::Integer || vn.kind == Kind::Text {
                                let vh = self.node_text_hash(system, val_node)?;
                                let key_h = mix64(
                                    vh ^ cap_common::window::hash_index::hash_bytes(dh.get())
                                        ^ cur_align.wrapping_mul(0x9e37_79b9_7f4a_7c15),
                                );
                                let mut probe = const_index.probe(key_h);
                                let mut matched_label: Option<u32> = None;
                                while let Some((_, prev_lbl_form)) = const_index
                                    .probe_next(system, key_h, &mut probe)
                                    .map_err(window)?
                                {
                                    let pl = prev_lbl_form as u32;
                                    let pd = self.following(system, pl)?;
                                    if pd < count
                                        && !self.deleted(system, pd)?
                                        && self.head(system, pd)?.get() == dh.get()
                                    {
                                        let pv = self.operand(system, pd, 0)?;
                                        if tree::same_text(system, &mut self.nodes, pv, val_node)? {
                                            matched_label = Some(pl);
                                            break;
                                        }
                                    }
                                }
                                if let Some(canon_form) = matched_label {
                                    let dup_lbl = self.last_operand_node(system, i)?;
                                    let canon_lbl = self.last_operand_node(system, canon_form)?;
                                    self.rewrite_symbol_refs(system, dup_lbl, canon_lbl)?;
                                    let id_dup = self.root_id(system, i)?;
                                    let cf = self.form(system, canon_form)?;
                                    self.provenance.link(
                                        system,
                                        &mut self.nodes,
                                        cf.root,
                                        rules::CONST_MERGE,
                                        id_dup,
                                        Role::Merged,
                                    )?;
                                    self.provenance.fired(
                                        system,
                                        &mut self.nodes,
                                        cf.root,
                                        rules::CONST_MERGE,
                                    )?;
                                    self.delete(system, i)?;
                                    self.delete(system, next_i)?;
                                    self.fired += 1;
                                    i = next_i + 1;
                                    continue;
                                } else {
                                    let _ = const_index.insert(
                                        system,
                                        key_h,
                                        i as u64,
                                        i as u64,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            i += 1;
        }
        const_index.finish(system);
        Ok(())
    }

    fn rewrite_symbol_refs(
        &mut self,
        system: &mut System,
        old_lbl: u32,
        new_lbl: u32,
    ) -> Result<(), Error> {
        let count = self.count();
        let mut k = 0u32;
        while k < count {
            if !self.deleted(system, k)? && !self.is_label(system, k)? {
                let f = self.form(system, k)?;
                if self.replace_label_in_tree(system, f.root, old_lbl, new_lbl)? {
                    self.changed(system, k)?;
                }
            }
            k += 1;
        }
        Ok(())
    }

    fn replace_label_in_tree(
        &mut self,
        system: &mut System,
        node: u32,
        old_lbl: u32,
        new_lbl: u32,
    ) -> Result<bool, Error> {
        let n = self.nodes.get(system, node)?;
        if n.kind == Kind::Symbol {
            if tree::same_text(system, &mut self.nodes, node, old_lbl)? {
                let rep = tree::copy_atom(system, &mut self.nodes, new_lbl, NO_NODE)?;
                tree::replace(system, &mut self.nodes, node, rep)?;
                return Ok(true);
            }
            return Ok(false);
        }
        let mut changed = false;
        let mut at = n.first;
        while at != NO_NODE {
            let next = self.nodes.get(system, at)?.next;
            if self.replace_label_in_tree(system, at, old_lbl, new_lbl)? {
                changed = true;
            }
            at = next;
        }
        Ok(changed)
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
