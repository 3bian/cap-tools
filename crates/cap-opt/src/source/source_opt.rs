// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod gvn_sccp;
mod inline;
mod rewrite;
mod sroa_dse;

use cap_common::lisp::error::Error;
use cap_common::lisp::form_index::FormIndex;
use cap_common::lisp::forms;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::names::Names;

use crate::barriers;
use crate::fold;
use crate::scev;
use crate::trace::Provenance;
use crate::tree::{self, Short};

const BARRIERS: [&[u8]; 4] = [b"case", b"case-range", b"default", b"label"];

const BODY: u32 = 32;

const DONORS: usize = 16;

const EXITS: [&[u8]; 4] = [b"return", b"break", b"continue", b"unreachable"];

const LIBRARY: usize = 64;

const PARAMETERS: usize = 8;

const PURE: [&[u8]; 31] = [
    b"the",
    b"if",
    b"add.wrap",
    b"add.trap",
    b"add.sat",
    b"sub.wrap",
    b"sub.trap",
    b"sub.sat",
    b"mul.wrap",
    b"mul.trap",
    b"mul.sat",
    b"and",
    b"or",
    b"xor",
    b"not",
    b"eq",
    b"ne",
    b"lt",
    b"le",
    b"gt",
    b"ge",
    b"shl.mask",
    b"shr.mask",
    b"sar.mask",
    b"cast",
    b"cast.sat",
    b"cast.trap",
    b"cast.bits",
    b"begin",
    b"deref",
    b"field",
];

const SKIP: [&[u8]; 9] = [
    b"loc",
    b"asm",
    b"unsafe",
    b"quote",
    b"quasiquote",
    b"tagbody",
    b"defmacro",
    b"label-address",
    b"include-bytes",
];

#[derive(Clone, Copy)]
struct Alias {
    bare: Short,
    qualified: Short,
}

#[derive(Clone, Copy)]
struct Defun {
    attributes: u32,
    parameters: u32,
    result: u32,
    body: u32,
}

struct Donor {
    file: File,
    index: FormIndex,
    ns: Short,
    compartment: Short,
    has_compartment: bool,
}

#[derive(Clone, Copy)]
struct Entry {
    name: Short,
    root: u32,
    parameters: [Short; PARAMETERS],
    count: usize,
    compartment: Short,
    has_compartment: bool,
}

pub struct SourceOpt {
    functions: Names,
    library: Nodes,
    entries: [Entry; LIBRARY],
    count: usize,
    donors: [Option<Donor>; DONORS],
    donor_count: usize,
    aliases: [Alias; LIBRARY],
    alias_count: usize,
    fresh: u64,
    fresh_scanned: bool,
    directory: [u8; 1024],
    directory_length: usize,
    pub fired: u64,
    pub bisect_limit: Option<u64>,
    pub compartment: Option<Short>,
    pub donor_forms_parsed: u64,
}

impl SourceOpt {
    fn can_fire(&self) -> bool {
        match self.bisect_limit {
            Some(limit) => self.fired < limit,
            None => true,
        }
    }

    fn defun(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<Option<Defun>, Error> {
        let name = tree::child(system, nodes, 0, 1)?;
        let mut at = tree::next(system, nodes, name)?;
        let mut attributes = NO_NODE;
        if at != NO_NODE && nodes.get(system, at)?.bracket == Bracket::Curly {
            attributes = at;
            at = tree::next(system, nodes, at)?;
        }
        if at == NO_NODE || nodes.get(system, at)?.bracket != Bracket::Square {
            return Ok(None);
        }
        let parameters = at;
        let result = tree::next(system, nodes, parameters)?;
        if result == NO_NODE {
            return Ok(None);
        }
        Ok(Some(Defun {
            attributes,
            parameters,
            result,
            body: tree::next(system, nodes, result)?,
        }))
    }

    pub fn finish(&mut self, system: &mut System) {
        let mut i = 0;
        while i < self.donor_count {
            if let Some(d) = &mut self.donors[i] {
                d.index.finish(system);
            }
            self.donors[i] = None;
            i += 1;
        }
        self.functions.finish(system);
        self.library.finish(system);
    }

    pub fn form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
    ) -> Result<bool, Error> {
        if nodes.length() == 0 {
            return Ok(false);
        }
        self.fresh_scanned = false;
        let h = tree::head(system, nodes, 0)?;
        let h = h.get();
        if h == b"ns" {
            let attr = tree::child(system, nodes, 0, 2)?;
            if let Some(c) = barriers::attr_compartment(system, nodes, attr)? {
                self.compartment = Some(c);
            }
            return Ok(false);
        }
        if h == b"import" {
            self.import(system, nodes)?;
            return Ok(false);
        }
        if h != b"defn" && h != b"declare" && h != b"extern" {
            return Ok(false);
        }
        let name = tree::child(system, nodes, 0, 1)?;
        let name_text = tree::text(system, nodes, name)?;
        if name_text.length > 0 {
            let directory = self.directory;
            self.functions
                .add(system, &directory[..self.directory_length], name_text.get())
                .map_err(window)?;
        }
        if h != b"defn" {
            return Ok(false);
        }
        let d = match self.defun(system, nodes)? {
            Some(d) => d,
            None => return Ok(false),
        };
        let prev_comp = self.compartment;
        if let Some(fc) = barriers::attr_compartment(system, nodes, d.attributes)? {
            self.compartment = Some(fc);
        }
        let constant_time = barriers::is_constant_time_attr(system, nodes, d.attributes)?;
        self.keep(system, nodes, &d, &name_text, self.compartment)?;
        let before = self.fired;
        let mut at = d.body;
        while at != NO_NODE {
            let following = tree::next(system, nodes, at)?;
            self.expression(system, nodes, provenance, at)?;
            at = following;
        }
        self.body(system, nodes, provenance, 0, d.body)?;
        // Run capability-safe SROA/Mem2Reg and straight-line store-to-load forwarding / DSE.
        let body_start = tree::next(system, nodes, d.result)?;
        self.sroa_and_dse(system, nodes, provenance, 0, body_start, 0)?;
        // Run lexical-dominance GVN/CSE, branch-condition SCCP, and CT-safe CFG simplifications.
        let body_start = tree::next(system, nodes, d.result)?;
        self.gvn_sccp_cfg(system, nodes, provenance, body_start, constant_time)?;
        // Run CAP LISP Scalar Evolution (SCEV), trap-safe LICM, and capability-aware LSR (`OPTC-007`).
        let mut at = tree::next(system, nodes, d.result)?;
        while at != NO_NODE {
            let following = tree::next(system, nodes, at)?;
            let _ = scev::optimize_node(
                system,
                nodes,
                provenance,
                at,
                &mut self.fired,
                self.bisect_limit,
                0,
            )?;
            at = following;
        }
        self.compartment = prev_comp;
        Ok(self.fired != before)
    }

    fn known(&mut self, system: &mut System, word: &[u8]) -> Result<bool, Error> {
        if forms::group(word).is_some() {
            return Ok(true);
        }
        Ok(self.functions.find(system, word).map_err(window)?.is_some())
    }

    /// Index a donor LISP file using `FormIndex` (`COM-007`) so `--inline-from`
    /// seeks directly to only the requested `(defn ...)` forms in O(1) pages.
    fn library_defun(&mut self, system: &mut System, root: u32) -> Result<Defun, Error> {
        let l = &mut self.library;
        let name = tree::child(system, l, root, 1)?;
        let mut at = tree::next(system, l, name)?;
        if l.get(system, at)?.bracket == Bracket::Curly {
            at = tree::next(system, l, at)?;
        }
        let parameters = at;
        let result = tree::next(system, l, parameters)?;
        Ok(Defun {
            attributes: NO_NODE,
            parameters,
            result,
            body: tree::next(system, l, result)?,
        })
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<SourceOpt, Error> {
        let mut s = SourceOpt {
            functions: Names::new(system, directory, 2).map_err(window)?,
            library: Nodes::new(system, directory, 2)?,
            entries: [Entry {
                name: Short::empty(),
                root: 0,
                parameters: [Short::empty(); PARAMETERS],
                count: 0,
                compartment: Short::empty(),
                has_compartment: false,
            }; LIBRARY],
            count: 0,
            donors: [
                None, None, None, None, None, None, None, None, None, None, None, None, None, None,
                None, None,
            ],
            donor_count: 0,
            aliases: [Alias {
                bare: Short::empty(),
                qualified: Short::empty(),
            }; LIBRARY],
            alias_count: 0,
            fresh: 0,
            fresh_scanned: false,
            directory: [0; 1024],
            directory_length: 0,
            fired: 0,
            bisect_limit: None,
            compartment: None,
            donor_forms_parsed: 0,
        };
        let n = if directory.len() > 1024 {
            1024
        } else {
            directory.len()
        };
        s.directory[..n].copy_from_slice(&directory[..n]);
        s.directory_length = n;
        Ok(s)
    }

    fn parameter_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        ty: u32,
    ) -> Result<bool, Error> {
        let n = nodes.get(system, ty)?;
        if n.kind == Kind::Symbol {
            let t = tree::text(system, nodes, ty)?;
            return Ok(fold::is_scalar_type(t.get()));
        }
        if n.kind != Kind::List || n.bracket != Bracket::Round || n.children != 3 {
            return Ok(false);
        }
        if tree::head(system, nodes, ty)?.get() != b"lease" {
            return Ok(false);
        }
        let mode = tree::child(system, nodes, ty, 1)?;
        if tree::text(system, nodes, mode)?.get() != b"read" {
            return Ok(false);
        }
        let inner = tree::child(system, nodes, ty, 2)?;
        if nodes.get(system, inner)?.kind != Kind::Symbol {
            return Ok(false);
        }
        let t = tree::text(system, nodes, inner)?;
        Ok(fold::is_scalar_type(t.get()))
    }
}

fn inline_suffix(bytes: &[u8]) -> Option<u64> {
    let tag = b"-inline";
    if bytes.len() <= tag.len() {
        return None;
    }
    let mut i = 0;
    let mut best: Option<u64> = None;
    while i + tag.len() < bytes.len() {
        if &bytes[i..i + tag.len()] == tag {
            let mut j = i + tag.len();
            let mut v = 0u64;
            let mut valid = j < bytes.len();
            while j < bytes.len() {
                let c = bytes[j];
                if !c.is_ascii_digit() {
                    valid = false;
                    break;
                }
                v = v.saturating_mul(10).saturating_add((c - b'0') as u64);
                j += 1;
            }
            if valid {
                best = Some(v);
            }
        }
        i += 1;
    }
    best
}

fn mark_used_in(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    names: &[Short],
    used: &mut [bool],
    bloom: u64,
) -> Result<(), Error> {
    let n = nodes.get(system, node)?;
    if n.kind == Kind::Symbol {
        let t = tree::text(system, nodes, node)?;
        if (bloom & short_bit(&t)) != 0 {
            let mut k = 0;
            while k < names.len() {
                if !used[k] && names[k].get() == t.get() {
                    used[k] = true;
                }
                k += 1;
            }
        }
        return Ok(());
    }
    let mut at = n.first;
    while at != NO_NODE {
        mark_used_in(system, nodes, at, names, used, bloom)?;
        at = nodes.get(system, at)?.next;
    }
    Ok(())
}

fn max_inline_suffix(system: &mut System, nodes: &mut Nodes, node: u32) -> Result<u64, Error> {
    let n = nodes.get(system, node)?;
    let mut best = 0u64;
    if n.kind == Kind::Symbol {
        let t = tree::text(system, nodes, node)?;
        if let Some(v) = inline_suffix(t.get())
            && v > best
        {
            best = v;
        }
        return Ok(best);
    }
    let mut at = n.first;
    while at != NO_NODE {
        let sub = max_inline_suffix(system, nodes, at)?;
        if sub > best {
            best = sub;
        }
        at = nodes.get(system, at)?.next;
    }
    Ok(best)
}

fn short_bit(s: &Short) -> u64 {
    let bytes = s.get();
    let mut h: u32 = 2166136261;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u32;
        h = h.wrapping_mul(16777619);
        i += 1;
    }
    1u64.wrapping_shl(h & 63)
}

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
}
