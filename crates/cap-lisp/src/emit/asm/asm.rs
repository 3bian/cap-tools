// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod emit;
pub mod emitting;

#[path = "atomic.rs"]
pub(crate) mod atomic;

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::shape;
use cap_common::system::system::System;
use cap_common::window::output::Output;

pub use crate::emit::asm::asm::emit::Emit;
pub use crate::emit::asm::asm::emitting::Emitting;
use crate::shape::shape::NAME_BYTES;
use crate::types::key::Key;

use super::allocator::Virtual;
use super::allocator::virtual_register;
use super::class::Class;
use super::float::Fields;
use super::line::Line;

pub(crate) const CAP_REMAT_MAX: usize = 256;
const CHERICAP: &[u8] = b".capability";
const CHERICAP_READ_ONLY: &[u8] = b".capability-ro";
pub(crate) const COMPARTMENT_NAME: usize = 64;
const FAR_REACH: u64 = 4000;
const NCR_EDGES: usize = 2048;
const NCR_FUNCS: usize = 512;
const NCR_NONE: usize = usize::MAX;
const PARAMS: usize = 256;
const SECTION_OWN: u8 = 0xfe;

#[derive(Clone, Copy)]
pub(crate) struct Linkage {
    internal: bool,
    weak: bool,
    is_const: bool,
    naked: bool,
    no_instrument: bool,
    no_sanitize: bool,
    no_sanitize_cov: bool,
    no_patchable: bool,
    no_cap_relocs: bool,
    variadic: bool,
    align: u64,
    section: [u8; NAME_BYTES],
    section_length: usize,
    pub(crate) compartment: [u8; COMPARTMENT_NAME],
    pub(crate) compartment_length: usize,
    pub(crate) entry: bool,
    pub(crate) libcall: bool,
    pub(crate) callback: bool,
    pub(crate) interrupts: u8,
    pub(crate) min_stack: u64,
    pub(crate) mangled: [u8; NAME_BYTES],
    pub(crate) mangled_length: usize,
    pub(crate) sealed_key: [u8; NAME_BYTES],
    pub(crate) sealed_key_length: usize,
}

struct NoCapRelocs {
    hashes: [u64; NCR_FUNCS],
    private: [bool; NCR_FUNCS],
    flagged: [bool; NCR_FUNCS],
    func_count: usize,
    edge_caller: [u16; NCR_EDGES],
    edge_callee: [u64; NCR_EDGES],
    edge_count: usize,
    current: usize,
    active: bool,
}

#[derive(Clone, Copy)]
struct Param {
    at: u64,
    size: u64,
    align: u64,
    class: Class,
    fields: Fields,
}

impl Linkage {
    fn align_log(&self, least: u32) -> u32 {
        let mut log = 0u32;
        while log < 12 && (1u64 << log) < self.align {
            log += 1;
        }
        if log > least { log } else { least }
    }

    fn linkage(
        &self,
        e: &mut Emit,
        system: &mut System,
        out: &mut Output,
        name: &[u8],
    ) -> Result<(), Error> {
        if self.internal {
            Ok(())
        } else if self.weak {
            e.instruction(system, out, &[b".weak", name])
        } else {
            e.instruction(system, out, &[b".globl", name])
        }
    }

    pub(crate) fn new() -> Linkage {
        Linkage {
            internal: false,
            weak: false,
            is_const: false,
            naked: false,
            no_instrument: false,
            no_sanitize: false,
            no_sanitize_cov: false,
            no_patchable: false,
            no_cap_relocs: false,
            variadic: false,
            align: 0,
            section: [0; NAME_BYTES],
            section_length: 0,
            compartment: [0; COMPARTMENT_NAME],
            compartment_length: 0,
            mangled: [0; NAME_BYTES],
            mangled_length: 0,
            sealed_key: [0; NAME_BYTES],
            sealed_key_length: 0,
            entry: false,
            libcall: false,
            callback: false,
            interrupts: 0,
            min_stack: 0,
        }
    }

    pub(crate) fn read(
        system: &mut System,
        nodes: &mut Nodes,
        list: u32,
    ) -> Result<Linkage, Error> {
        let mut l = Linkage::new();
        if list == NO_NODE {
            return Ok(l);
        }
        let node = nodes.get(system, list)?;
        if !crate::shape::shape::is_map(&node) {
            return Ok(l);
        }
        let mut at = node.first;
        while at != NO_NODE {
            let key = nodes.get(system, at)?;
            if key.next == NO_NODE {
                break;
            }
            let mut k = [0u8; NAME_BYTES];
            let kl = nodes.text(system, &key, &mut k)?.min(NAME_BYTES);
            let v = nodes.get(system, key.next)?;
            at = v.next;
            let value = Some(v);
            let on = match value {
                None => true,
                Some(v) => {
                    let mut t = [0u8; NAME_BYTES];
                    let tl = nodes.text(system, &v, &mut t)?.min(NAME_BYTES);
                    &t[..tl] != b"false"
                }
            };
            match &k[..kl] {
                b":private" => l.internal = on,
                b":weak" => l.weak = on,
                b":cpp/inline" | b":cpp/in-class" | b":cpp/template" | b":cpp/made"
                | b":cpp/constexpr" => {
                    if on {
                        l.weak = true;
                    }
                }
                b":const" => l.is_const = on,
                b":naked" => l.naked = on,
                b":no-instrument" => l.no_instrument = on,
                b":no-sanitize" => l.no_sanitize = on,
                b":no-sanitize-cov" => l.no_sanitize_cov = on,
                b":no-patchable" => l.no_patchable = on,
                b":no-cap-relocs" => l.no_cap_relocs = on,
                b":variadic" => l.variadic = on,
                b":align" => {
                    if let Some(v) = value
                        && v.kind == Kind::Integer
                    {
                        l.align = v.value as u64;
                    }
                }
                b":section" => {
                    if let Some(v) = value {
                        l.section_length = nodes.text(system, &v, &mut l.section)?.min(NAME_BYTES);
                    }
                }
                b":compartment" => {
                    if let Some(v) = value {
                        let mut t = [0u8; NAME_BYTES];
                        let n = nodes.text(system, &v, &mut t)?.min(COMPARTMENT_NAME);
                        l.compartment[..n].copy_from_slice(&t[..n]);
                        l.compartment_length = n;
                    }
                }
                b":entry" => l.entry = on,
                b":libcall" => l.libcall = on,
                b":cpp/mangled" => {
                    if let Some(v) = value {
                        l.mangled_length = nodes.text(system, &v, &mut l.mangled)?.min(NAME_BYTES);
                    }
                }
                b":sealed-key" => {
                    if let Some(v) = value {
                        l.sealed_key_length =
                            nodes.text(system, &v, &mut l.sealed_key)?.min(NAME_BYTES);
                    }
                }
                b":callback" => l.callback = on,
                b":interrupts" => {
                    if let Some(v) = value {
                        if nodes.is(system, &v, b":enabled")? {
                            l.interrupts = 1;
                        } else if nodes.is(system, &v, b":disabled")? {
                            l.interrupts = 2;
                        }
                    }
                }
                b":min-stack" => {
                    if let Some(v) = value
                        && v.kind == Kind::Integer
                    {
                        l.min_stack = v.value as u64;
                    }
                }
                _ => {}
            }
        }
        Ok(l)
    }
}

impl NoCapRelocs {
    fn is_flagged(&self, name: &[u8]) -> bool {
        if !self.active {
            return false;
        }
        let h = fnv1a_name(name);
        let mut f = 0;
        while f < self.func_count {
            if self.hashes[f] == h && self.flagged[f] {
                return true;
            }
            f += 1;
        }
        false
    }

    fn new() -> NoCapRelocs {
        NoCapRelocs {
            hashes: [0; NCR_FUNCS],
            private: [false; NCR_FUNCS],
            flagged: [false; NCR_FUNCS],
            func_count: 0,
            edge_caller: [0; NCR_EDGES],
            edge_callee: [0; NCR_EDGES],
            edge_count: 0,
            current: NCR_NONE,
            active: false,
        }
    }

    fn record_edge(&mut self, callee: &[u8]) {
        if self.current != NCR_NONE && self.edge_count < NCR_EDGES {
            self.edge_caller[self.edge_count] = self.current as u16;
            self.edge_callee[self.edge_count] = fnv1a_name(callee);
            self.edge_count += 1;
        }
    }

    fn record_func(&mut self, name: &[u8], private: bool, no_cap_relocs: bool) {
        if self.func_count >= NCR_FUNCS {
            self.current = NCR_NONE;
            return;
        }
        let idx = self.func_count;
        self.hashes[idx] = fnv1a_name(name);
        self.private[idx] = private;
        self.flagged[idx] = no_cap_relocs;
        if no_cap_relocs {
            self.active = true;
        }
        self.func_count += 1;
        self.current = idx;
    }

    fn resolve(&mut self) {
        if !self.active {
            return;
        }
        let mut changed = true;
        while changed {
            changed = false;
            let mut e = 0;
            while e < self.edge_count {
                let caller = self.edge_caller[e] as usize;
                if caller < self.func_count && self.flagged[caller] {
                    let target = self.edge_callee[e];
                    let mut f = 0;
                    while f < self.func_count {
                        if self.hashes[f] == target && self.private[f] && !self.flagged[f] {
                            self.flagged[f] = true;
                            changed = true;
                        }
                        f += 1;
                    }
                }
                e += 1;
            }
        }
    }
}

fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.len() > hay.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn copy_list(line: &Line, e: usize, out: &mut Key) {
    let (open, close) = line.brackets(e);
    out.put(&[open]);
    let mut c = e + 1;
    let mut first = true;
    while !line.is_end(c) {
        if !first {
            out.put(b" ");
        }
        first = false;
        if line.is_list(c) {
            copy_list(line, c, out);
        } else if line.is_text(c) {
            out.put(b"\"").put(line.text(c)).put(b"\"");
        } else {
            out.put(line.text(c));
        }
        c = line.next(c);
    }
    out.put(&[close]);
}

fn fnv1a_name(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x100000001b3);
        i += 1;
    }
    h
}

fn map_true(system: &mut System, nodes: &mut Nodes, attrs: u32, key: &[u8]) -> Result<bool, Error> {
    if attrs == NO_NODE {
        return Ok(false);
    }
    let m = nodes.get(system, attrs)?;
    if !shape::is_map(&m) {
        return Ok(false);
    }
    let mut at = m.first;
    while at != NO_NODE {
        let k = nodes.get(system, at)?;
        if k.next == NO_NODE {
            break;
        }
        let v = nodes.get(system, k.next)?;
        if nodes.is(system, &k, key)? && nodes.is(system, &v, b"true")? {
            return Ok(true);
        }
        at = v.next;
    }
    Ok(false)
}

fn module_has(
    system: &mut System,
    nodes: &mut Nodes,
    key: &[u8],
    value: &[u8],
) -> Result<bool, Error> {
    let root = nodes.get(system, 0)?;
    let name = nodes.get(system, root.first)?.next;
    if name == NO_NODE {
        return Ok(false);
    }
    let attrs = nodes.get(system, name)?.next;
    if attrs == NO_NODE {
        return Ok(false);
    }
    let a = nodes.get(system, attrs)?;
    if !crate::shape::shape::is_map(&a) {
        return Ok(false);
    }
    let mut at = a.first;
    while at != NO_NODE {
        let k = nodes.get(system, at)?;
        if k.next == NO_NODE {
            break;
        }
        let v = nodes.get(system, k.next)?;
        if nodes.is(system, &k, key)? && nodes.is(system, &v, value)? {
            return Ok(true);
        }
        at = v.next;
    }
    Ok(false)
}

fn stage_is(system: &mut System, nodes: &mut Nodes, stage: &[u8]) -> Result<bool, Error> {
    module_has(system, nodes, b":stage", stage)
}

fn vector_name(text: &[u8], out: &mut Key) {
    match virtual_register(text) {
        Some(Virtual::Vector(n)) => {
            let r = if n == 0 { 0 } else { (n - 1) % 31 + 1 };
            out.put(b"v").number(r as u128, false);
        }
        _ => {
            out.put(text);
        }
    }
}
