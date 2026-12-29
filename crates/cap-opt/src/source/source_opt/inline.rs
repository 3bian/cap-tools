// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::form_index::{FormIndex, FormKind};
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::window::input::Input;

use crate::barriers;
use crate::fold;
use crate::rules;
use crate::trace::Provenance;
use crate::tree::{self, Short};

use super::{
    Alias, BODY, DONORS, Defun, Donor, Entry, LIBRARY, PARAMETERS, SourceOpt, max_inline_suffix,
    window,
};

impl SourceOpt {
    fn fresh(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: &Short,
    ) -> Result<Option<Short>, Error> {
        if !self.fresh_scanned {
            let max = max_inline_suffix(system, nodes, 0)?;
            if max > self.fresh {
                self.fresh = max;
            }
            self.fresh_scanned = true;
        }
        self.fresh += 1;
        let mut s = *p;
        let mut digits = [0u8; 20];
        let n = decimal(self.fresh, &mut digits);
        if !s.push(b"-inline") || !s.push(&digits[..n]) {
            return Ok(None);
        }
        Ok(Some(s))
    }

    pub(super) fn import(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let module = tree::child(system, nodes, 0, 1)?;
        if module == NO_NODE {
            return Ok(());
        }
        let ns = tree::text(system, nodes, module)?;
        let list = tree::next(system, nodes, module)?;
        if ns.length == 0 || list == NO_NODE || nodes.get(system, list)?.bracket != Bracket::Square
        {
            return Ok(());
        }
        let directory = self.directory;
        let mut at = nodes.get(system, list)?.first;
        while at != NO_NODE {
            let bare = tree::text(system, nodes, at)?;
            let mut qualified = ns;
            if bare.length > 0 && qualified.push(b"/") && qualified.push(bare.get()) {
                if self.alias_count < LIBRARY {
                    self.aliases[self.alias_count] = Alias { bare, qualified };
                    self.alias_count += 1;
                }
                self.functions
                    .add(system, &directory[..self.directory_length], bare.get())
                    .map_err(window)?;
                let mut e = 0;
                while e < self.count {
                    if self.entries[e].name.get() == qualified.get() && self.count < LIBRARY {
                        let mut alias = self.entries[e];
                        alias.name = bare;
                        self.entries[self.count] = alias;
                        self.count += 1;
                        break;
                    }
                    e += 1;
                }
            }
            at = tree::next(system, nodes, at)?;
        }
        Ok(())
    }

    pub(super) fn inline(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        index: u32,
        e: usize,
    ) -> Result<u32, Error> {
        let entry = self.entries[e];
        let call = nodes.get(system, index)?;
        if call.children as usize != entry.count + 1 {
            return Ok(index);
        }
        let mut rename = [(Short::empty(), Short::empty()); PARAMETERS];
        let mut i = 0;
        while i < entry.count {
            let fresh = match self.fresh(system, nodes, &entry.parameters[i])? {
                Some(f) => f,
                None => return Ok(index),
            };
            rename[i] = (entry.parameters[i], fresh);
            i += 1;
        }
        let d = self.library_defun(system, entry.root)?;
        let from = call.id;
        let is_unit = tree::text(system, &mut self.library, d.result)?.get() == b"unit";
        let empty: [(Short, Short); 0] = [];
        let (outer, l) = if is_unit {
            let l = tree::list(system, nodes, NO_NODE, Bracket::Round)?;
            let let_symbol = tree::symbol(system, nodes, l, b"let")?;
            provenance.made(system, nodes, l, rules::INLINE, from)?;
            provenance.made(system, nodes, let_symbol, rules::INLINE, from)?;
            (l, l)
        } else {
            let outer = tree::list(system, nodes, NO_NODE, Bracket::Round)?;
            let the = tree::symbol(system, nodes, outer, b"the")?;
            provenance.made(system, nodes, outer, rules::INLINE, from)?;
            provenance.made(system, nodes, the, rules::INLINE, from)?;
            let result = tree::copy(system, &mut self.library, d.result, nodes, outer, &empty)?;
            self.mark(system, nodes, provenance, result, from)?;
            let l = tree::list(system, nodes, outer, Bracket::Round)?;
            let let_symbol = tree::symbol(system, nodes, l, b"let")?;
            provenance.made(system, nodes, l, rules::INLINE, from)?;
            provenance.made(system, nodes, let_symbol, rules::INLINE, from)?;
            (outer, l)
        };
        let vector = tree::list(system, nodes, l, Bracket::Square)?;
        provenance.made(system, nodes, vector, rules::INLINE, from)?;
        let mut p = self.library.get(system, d.parameters)?.first;
        let mut argument = tree::next(system, nodes, call.first)?;
        i = 0;
        while i < entry.count {
            let ty = self.library.get(system, p)?.next;
            let following = tree::next(system, nodes, argument)?;
            let name = tree::symbol(system, nodes, vector, rename[i].1.get())?;
            provenance.made(system, nodes, name, rules::INLINE, from)?;
            let typed = tree::list(system, nodes, vector, Bracket::Round)?;
            let typed_the = tree::symbol(system, nodes, typed, b"the")?;
            provenance.made(system, nodes, typed, rules::INLINE, from)?;
            provenance.made(system, nodes, typed_the, rules::INLINE, from)?;
            let t = tree::copy(system, &mut self.library, ty, nodes, typed, &empty)?;
            self.mark(system, nodes, provenance, t, from)?;
            tree::append(system, nodes, typed, argument)?;
            argument = following;
            p = self.library.get(system, ty)?.next;
            i += 1;
        }
        let body = tree::copy(
            system,
            &mut self.library,
            d.body,
            nodes,
            l,
            &rename[..entry.count],
        )?;
        self.mark(system, nodes, provenance, body, from)?;
        provenance.fired(system, nodes, outer, rules::INLINE)?;
        tree::replace(system, nodes, index, outer)?;
        self.fired += 1;
        Ok(outer)
    }

    pub(super) fn keep(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        d: &Defun,
        name: &Short,
        comp: Option<Short>,
    ) -> Result<(), Error> {
        if self.count == LIBRARY || name.length == 0 || d.body == NO_NODE {
            return Ok(());
        }
        if tree::next(system, nodes, d.body)? != NO_NODE {
            return Ok(());
        }
        if d.attributes != NO_NODE && barriers::is_no_inline_attr(system, nodes, d.attributes)? {
            return Ok(());
        }
        let fn_comp = match barriers::attr_compartment(system, nodes, d.attributes)? {
            Some(c) => Some(c),
            None => comp,
        };
        let result = tree::text(system, nodes, d.result)?;
        if !fold::is_scalar_type(result.get()) && result.get() != b"unit" {
            return Ok(());
        }
        let mut entry = Entry {
            name: *name,
            root: 0,
            parameters: [Short::empty(); PARAMETERS],
            count: 0,
            compartment: match fn_comp {
                Some(c) => c,
                None => Short::empty(),
            },
            has_compartment: fn_comp.is_some(),
        };
        let mut at = nodes.get(system, d.parameters)?.first;
        while at != NO_NODE {
            let ty = tree::next(system, nodes, at)?;
            if ty == NO_NODE || entry.count == PARAMETERS {
                return Ok(());
            }
            let p = tree::text(system, nodes, at)?;
            if p.length == 0 || !self.parameter_type(system, nodes, ty)? {
                return Ok(());
            }
            entry.parameters[entry.count] = p;
            entry.count += 1;
            at = tree::next(system, nodes, ty)?;
        }
        if tree::size(system, nodes, d.body, BODY)? > BODY {
            return Ok(());
        }
        if !self.pure(system, nodes, d.body, &entry)? {
            return Ok(());
        }
        let empty: [(Short, Short); 0] = [];
        entry.root = tree::copy(system, nodes, 0, &mut self.library, NO_NODE, &empty)?;
        self.entries[self.count] = entry;
        self.count += 1;
        Ok(())
    }

    pub fn library(&mut self, system: &mut System, file: File) -> Result<(), Error> {
        self.library_with_compartment(system, file, None)
    }

    pub fn library_with_compartment(
        &mut self,
        system: &mut System,
        file: File,
        explicit_comp: Option<Short>,
    ) -> Result<(), Error> {
        if self.donor_count >= DONORS {
            return Ok(());
        }
        let directory = self.directory;
        let d = &directory[..self.directory_length];
        let mut input = match Input::new(system, file, None, 4) {
            Ok(i) => i,
            Err(e) => return Err(Error::Window(e)),
        };
        let mut fidx = match FormIndex::build_with_pages(system, &mut input, d, 4) {
            Ok(fi) => fi,
            Err(e) => {
                input.finish();
                return Err(Error::Window(e));
            }
        };
        let mut ns = Short::empty();
        let mut comp = explicit_comp;
        // Scan FormIndex entries (compact metadata, zero AST Nodes constructed for defns!).
        let count = fidx.count();
        let mut i = 0u64;
        let mut nbuf = [0u8; 64];
        while i < count {
            let entry = fidx.entry(system, i).map_err(window)?;
            if entry.kind == FormKind::Ns && ns.length == 0 {
                let nlen = fidx.name_bytes(system, &entry, &mut nbuf).map_err(window)?;
                let _ = ns.push(&nbuf[..nlen]);
                // Parse only the tiny `(ns ...)` header to check `:compartment`.
                let mut reader = Reader::new(input, 0, Limits::new());
                let mut tmp = Nodes::new(system, d, 2)?;
                FormIndex::seek_to_form(&mut reader.input, &entry);
                reader.position.offset = entry.byte_offset;
                if reader.run(system, &mut tmp)? {
                    let attr = tree::child(system, &mut tmp, 0, 2)?;
                    if let Some(c) = barriers::attr_compartment(system, &mut tmp, attr)? {
                        comp = Some(c);
                    }
                }
                tmp.finish(system);
                input = reader.input;
            } else if entry.kind == FormKind::Defn {
                let nlen = fidx.name_bytes(system, &entry, &mut nbuf).map_err(window)?;
                if nlen > 0 {
                    // Register both qualified `ns/name` and bare `name` so `known()` recognizes
                    // cross-language C/C++/Rust calls without pre-parsing the donor body!
                    if ns.length > 0 {
                        let mut qualified = ns;
                        if qualified.push(b"/") && qualified.push(&nbuf[..nlen]) {
                            self.functions
                                .add(system, d, qualified.get())
                                .map_err(window)?;
                        }
                    }
                    self.functions
                        .add(system, d, &nbuf[..nlen])
                        .map_err(window)?;
                }
            }
            i += 1;
        }
        input.finish();
        self.donors[self.donor_count] = Some(Donor {
            file,
            index: fidx,
            ns,
            compartment: match comp {
                Some(c) => c,
                None => Short::empty(),
            },
            has_compartment: comp.is_some(),
        });
        self.donor_count += 1;
        Ok(())
    }

    /// Seek directly to and parse ONLY the single requested `(defn ...)` from a donor
    /// library via `FormIndex` in O(1) pages, refusing sealed cross-compartment calls.
    pub(super) fn load_from_donors(
        &mut self,
        system: &mut System,
        call_name: &[u8],
    ) -> Result<Option<usize>, Error> {
        // Resolve any `(import ns [bare])` alias first.
        let mut target_name = Short::empty();
        let _ = target_name.push(call_name);
        let mut ai = 0;
        while ai < self.alias_count {
            if self.aliases[ai].bare.get() == call_name {
                target_name = self.aliases[ai].qualified;
                break;
            }
            ai += 1;
        }
        let target_bytes = target_name.get();
        let mut slash: Option<usize> = None;
        let mut s = 0;
        while s < target_bytes.len() {
            if target_bytes[s] == b'/' {
                slash = Some(s);
                break;
            }
            s += 1;
        }

        let directory = self.directory;
        let d = &directory[..self.directory_length];
        let mut di = 0;
        while di < self.donor_count {
            let lookup_res = match &mut self.donors[di] {
                Some(donor) => {
                    let donor_comp = if donor.has_compartment {
                        Some(donor.compartment)
                    } else {
                        None
                    };
                    if !barriers::same_compartment(self.compartment, donor_comp) {
                        None
                    } else {
                        let bare: Option<&[u8]> = match slash {
                            Some(pos) => {
                                if donor.ns.get() == &target_bytes[..pos] {
                                    Some(&target_bytes[pos + 1..])
                                } else {
                                    None
                                }
                            }
                            None => Some(target_bytes),
                        };
                        match bare {
                            Some(b) => match donor.index.lookup_kind(system, b, FormKind::Defn) {
                                Ok(Some(entry)) => Some((donor.file, entry, donor_comp)),
                                Ok(None) => None,
                                Err(e) => return Err(Error::Window(e)),
                            },
                            None => None,
                        }
                    }
                }
                None => None,
            };
            if let Some((file, entry, donor_comp)) = lookup_res {
                let input = match Input::new(system, file, None, 4) {
                    Ok(i) => i,
                    Err(e) => return Err(Error::Window(e)),
                };
                let mut reader = Reader::new(input, 0, Limits::new());
                let mut tmp = Nodes::new(system, d, 4)?;
                FormIndex::seek_to_form(&mut reader.input, &entry);
                reader.position.offset = entry.byte_offset;
                let parsed = reader.run(system, &mut tmp)?;
                self.donor_forms_parsed += 1;
                let mut added: Option<usize> = None;
                if parsed && let Some(defun) = self.defun(system, &mut tmp)? {
                    let mut cached_name = Short::empty();
                    let _ = cached_name.push(call_name);
                    let before = self.count;
                    self.keep(system, &mut tmp, &defun, &cached_name, donor_comp)?;
                    if self.count != before {
                        added = Some(before);
                    }
                }
                tmp.finish(system);
                reader.input.finish();
                return Ok(added);
            }
            di += 1;
        }
        Ok(None)
    }

    fn mark(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        index: u32,
        call: u64,
    ) -> Result<(), Error> {
        let n = nodes.get(system, index)?;
        provenance.inlined(system, nodes, index, n.id, call)?;
        let mut at = n.first;
        while at != NO_NODE {
            self.mark(system, nodes, provenance, at, call)?;
            at = nodes.get(system, at)?.next;
        }
        Ok(())
    }
}
