// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod combine;
mod density;
mod peephole;
mod schedule;
mod tail_merge;
mod tidy;

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::printer::Printer;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::text::names::Names as LabelNames;
use cap_common::window::hash_index::{HashIndex, mix64};
use cap_common::window::output::Output;
use cap_common::window::store::Store;
use cap_common_riscv::encoding::registers::integer;

use crate::registers::{self, Class};
use crate::rules::Names;
use crate::trace::{Provenance, Trace};
use crate::tree::{self, Short};

const BOUND: usize = 8;
const CHANGED: u8 = 2;
const DELETED: u8 = 1;
const FORM: usize = 32;
const MATCHED: usize = 8;
const REACH: u64 = 4000;
const SCAN: u32 = 256;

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

struct Bindings {
    names: [Short; BOUND],
    registers: [u8; BOUND],
    nodes: [u32; BOUND],
    count: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Form {
    root: u32,
    flags: u8,
    start: u64,
    length: u64,
    lead: u64,
}

impl Assembly {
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

    fn can_fire(&self) -> bool {
        match self.bisect_limit {
            Some(limit) => self.fired < limit,
            None => true,
        }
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

    fn changed(&mut self, system: &mut System, i: u32) -> Result<(), Error> {
        let mut f = self.form(system, i)?;
        f.flags |= CHANGED;
        self.set_form(system, i, &f)
    }

    fn count(&self) -> u32 {
        self.forms.length() as u32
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

    fn deleted(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        Ok(self.form(system, i)?.flags & DELETED != 0)
    }

    pub fn finish(&mut self, system: &mut System) {
        self.nodes.finish(system);
        self.provenance.finish(system);
        self.forms.finish(system);
        self.text.finish(system);
        self.label_names.finish(system);
        self.label_index.finish(system);
    }

    fn following(&mut self, system: &mut System, i: u32) -> Result<u32, Error> {
        let mut k = i + 1;
        while k < self.count() && self.deleted(system, k)? {
            k += 1;
        }
        Ok(k)
    }

    fn form(&mut self, system: &mut System, i: u32) -> Result<Form, Error> {
        let mut b = [0u8; FORM];
        self.forms.get(system, i as u64, &mut b).map_err(window)?;
        Ok(Form::read(&b))
    }

    fn head(&mut self, system: &mut System, i: u32) -> Result<Short, Error> {
        let f = self.form(system, i)?;
        tree::head(system, &mut self.nodes, f.root)
    }

    fn is_directive(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        let h = self.head(system, i)?;
        Ok(h.length == 0 || h.bytes[0] == b'.')
    }

    fn is_instruction(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        Ok(!self.is_label(system, i)? && !self.is_directive(system, i)?)
    }

    fn is_label(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        Ok(self.head(system, i)?.get() == b"label")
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

    fn last_operand_node(&mut self, system: &mut System, i: u32) -> Result<u32, Error> {
        let f = self.form(system, i)?;
        Ok(self.nodes.get(system, f.root)?.last)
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

    fn operand(&mut self, system: &mut System, i: u32, k: u32) -> Result<u32, Error> {
        let f = self.form(system, i)?;
        tree::child(system, &mut self.nodes, f.root, k + 1)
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

    fn register(&mut self, system: &mut System, node: u32) -> Result<Option<u8>, Error> {
        if node == NO_NODE || self.nodes.get(system, node)?.kind != Kind::Symbol {
            return Ok(None);
        }
        let t = tree::text(system, &mut self.nodes, node)?;
        Ok(integer(t.get()))
    }

    fn root_id(&mut self, system: &mut System, i: u32) -> Result<u64, Error> {
        let f = self.form(system, i)?;
        Ok(self.nodes.get(system, f.root)?.id)
    }

    fn set_form(&mut self, system: &mut System, i: u32, f: &Form) -> Result<(), Error> {
        let mut b = [0u8; FORM];
        f.write(&mut b);
        self.forms.set(system, i as u64, &b).map_err(window)
    }

    pub fn tail(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let (start, length) = self.keep_source(system, nodes)?;
        self.tail_start = start;
        self.tail_length = length;
        Ok(())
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

impl Bindings {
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

    fn new() -> Bindings {
        Bindings {
            names: [Short::empty(); BOUND],
            registers: [0; BOUND],
            nodes: [NO_NODE; BOUND],
            count: 0,
        }
    }
}

impl Form {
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

    fn write(&self, b: &mut [u8; FORM]) {
        b[0..4].copy_from_slice(&self.root.to_le_bytes());
        b[4] = self.flags;
        b[8..16].copy_from_slice(&self.start.to_le_bytes());
        b[16..24].copy_from_slice(&self.length.to_le_bytes());
        b[24..32].copy_from_slice(&self.lead.to_le_bytes());
    }
}

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
}
