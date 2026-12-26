// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::form_index::{FormIndex, FormKind};
use cap_common::lisp::forms;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::names::Names;
use cap_common::text::number::decimal;
use cap_common::text::words::one_of;
use cap_common::window::input::Input;

use crate::barriers;
use crate::fold;
use crate::rules;
use crate::scev;
use crate::trace::Provenance;
use crate::tree::{self, Short};

const LIBRARY: usize = 64;
const DONORS: usize = 16;
const PARAMETERS: usize = 8;
const BODY: u32 = 32;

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

const EXITS: [&[u8]; 4] = [b"return", b"break", b"continue", b"unreachable"];

const BARRIERS: [&[u8]; 4] = [b"case", b"case-range", b"default", b"label"];

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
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

struct Donor {
    file: File,
    index: FormIndex,
    ns: Short,
    compartment: Short,
    has_compartment: bool,
}

#[derive(Clone, Copy)]
struct Alias {
    bare: Short,
    qualified: Short,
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

#[derive(Clone, Copy)]
struct Defun {
    attributes: u32,
    parameters: u32,
    result: u32,
    body: u32,
}

impl SourceOpt {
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

    fn can_fire(&self) -> bool {
        match self.bisect_limit {
            Some(limit) => self.fired < limit,
            None => true,
        }
    }

    fn known(&mut self, system: &mut System, word: &[u8]) -> Result<bool, Error> {
        if forms::group(word).is_some() {
            return Ok(true);
        }
        Ok(self.functions.find(system, word).map_err(window)?.is_some())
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
        self.keep(system, nodes, &d, &name_text, self.compartment)?;
        let before = self.fired;
        let mut at = d.body;
        while at != NO_NODE {
            let following = tree::next(system, nodes, at)?;
            self.expression(system, nodes, provenance, at)?;
            at = following;
        }
        self.body(system, nodes, provenance, 0, d.body)?;
        // Run CAP LISP Scalar Evolution (SCEV) on counted non-wrapping loops (`OPTC-007`).
        let mut at = d.body;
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

    fn keep(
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
        if d.attributes != NO_NODE
            && (tree::mentions(system, nodes, d.attributes, b":inline")?
                || barriers::is_sealed_attr(system, nodes, d.attributes)?)
        {
            return Ok(());
        }
        let fn_comp = match barriers::attr_compartment(system, nodes, d.attributes)? {
            Some(c) => Some(c),
            None => comp,
        };
        let result = tree::text(system, nodes, d.result)?;
        if !fold::is_scalar_type(result.get()) {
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

    /// Index a donor LISP file using `FormIndex` (`COM-007`) so `--inline-from`
    /// seeks directly to only the requested `(defn ...)` forms in O(1) pages.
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
    fn load_from_donors(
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

    fn import(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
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

    fn pure(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        entry: &Entry,
    ) -> Result<bool, Error> {
        let n = nodes.get(system, index)?;
        match n.kind {
            Kind::Integer | Kind::Boolean => Ok(true),
            Kind::Symbol => {
                let t = tree::text(system, nodes, index)?;
                let mut i = 0;
                while i < entry.count {
                    if entry.parameters[i].get() == t.get() {
                        return Ok(true);
                    }
                    i += 1;
                }
                Ok(false)
            }
            Kind::List => {
                if n.bracket != Bracket::Round {
                    return Ok(false);
                }
                let h = tree::head(system, nodes, index)?;
                if !one_of(h.get(), &PURE) {
                    return Ok(false);
                }
                let typed = h.get() == b"the" || h.get().starts_with(b"cast");
                let named = h.get() == b"field";
                let mut at = tree::next(system, nodes, n.first)?;
                let mut position = 0;
                while at != NO_NODE {
                    let type_name = (typed && position == 0) || (named && position == 1);
                    if type_name {
                        if nodes.get(system, at)?.kind != Kind::Symbol {
                            return Ok(false);
                        }
                    } else if !self.pure(system, nodes, at, entry)? {
                        return Ok(false);
                    }
                    position += 1;
                    at = tree::next(system, nodes, at)?;
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        index: u32,
    ) -> Result<u32, Error> {
        let n = nodes.get(system, index)?;
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(index);
        }
        if n.bracket != Bracket::Round {
            let mut at = n.first;
            while at != NO_NODE {
                let following = tree::next(system, nodes, at)?;
                self.expression(system, nodes, provenance, at)?;
                at = following;
            }
            return Ok(index);
        }
        let h = tree::head(system, nodes, index)?;
        if h.length == 0 || one_of(h.get(), &SKIP) {
            return Ok(index);
        }
        // Treat `(with-region r0 ...)` as a hard lexical lifetime barrier (`OPTC-012`):
        // optimize expressions strictly inside the region without hoisting or crossing it.
        if h.get() == b"with-region" {
            let mut at = tree::child(system, nodes, index, 2)?;
            while at != NO_NODE {
                let following = tree::next(system, nodes, at)?;
                self.expression(system, nodes, provenance, at)?;
                at = following;
            }
            let first = tree::child(system, nodes, index, 2)?;
            self.body(system, nodes, provenance, index, first)?;
            return Ok(index);
        }
        // Volatile MMIO/scrub stores and DMA fences are non-reorderable, non-eliminable barriers.
        if barriers::is_volatile_or_fence(h.get()) {
            return Ok(index);
        }
        if !self.known(system, h.get())? {
            return Ok(index);
        }
        let mut at = tree::next(system, nodes, n.first)?;
        while at != NO_NODE {
            let following = tree::next(system, nodes, at)?;
            self.expression(system, nodes, provenance, at)?;
            at = following;
        }
        let head = h.get();
        if head == b"let" {
            let vector = tree::child(system, nodes, index, 1)?;
            if vector != NO_NODE && nodes.get(system, vector)?.bracket == Bracket::Square {
                self.bindings(system, nodes, provenance, vector)?;
                let first = tree::next(system, nodes, vector)?;
                self.body(system, nodes, provenance, index, first)?;
            }
        } else if head == b"begin" || head == b"loop" {
            let first = tree::child(system, nodes, index, 1)?;
            self.body(system, nodes, provenance, index, first)?;
        } else if head == b"while" {
            let first = tree::child(system, nodes, index, 2)?;
            self.body(system, nodes, provenance, index, first)?;
        } else if head == b"if" {
            return self.branch(system, nodes, provenance, index);
        }
        if !self.can_fire() {
            return Ok(index);
        }
        if fold::foldable(head) {
            let r = fold::fold(system, nodes, provenance, index, &h)?;
            if r != index {
                self.fired += 1;
            }
            return Ok(r);
        }
        let mut e = 0;
        while e < self.count {
            if self.entries[e].name.get() == head {
                let ecomp = if self.entries[e].has_compartment {
                    Some(self.entries[e].compartment)
                } else {
                    None
                };
                if barriers::same_compartment(self.compartment, ecomp) {
                    return self.inline(system, nodes, provenance, index, e);
                }
                return Ok(index);
            }
            e += 1;
        }
        if let Some(loaded) = self.load_from_donors(system, head)? {
            return self.inline(system, nodes, provenance, index, loaded);
        }
        Ok(index)
    }

    fn branch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        index: u32,
    ) -> Result<u32, Error> {
        if !self.can_fire() {
            return Ok(index);
        }
        let n = nodes.get(system, index)?;
        let condition = tree::child(system, nodes, index, 1)?;
        let taken = match fold::constant_condition(system, nodes, condition)? {
            Some(c) => c,
            None => return Ok(index),
        };
        let arm = if taken {
            tree::child(system, nodes, index, 2)?
        } else {
            tree::child(system, nodes, index, 3)?
        };
        if n.children != 4 {
            return Ok(index);
        }
        tree::replace(system, nodes, index, arm)?;
        provenance.link(system, nodes, arm, rules::DEAD_BRANCH, n.id, Role::Merged)?;
        provenance.fired(system, nodes, arm, rules::DEAD_BRANCH)?;
        self.fired += 1;
        Ok(arm)
    }

    fn body(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        list: u32,
        first: u32,
    ) -> Result<(), Error> {
        let mut at = first;
        let mut exited = NO_NODE;
        while at != NO_NODE {
            let following = tree::next(system, nodes, at)?;
            let h = tree::head(system, nodes, at)?;
            let id = nodes.get(system, at)?.id;
            if one_of(h.get(), &BARRIERS) {
                exited = NO_NODE;
            } else if exited != NO_NODE {
                if h.get() != b"loc" && self.can_fire() {
                    tree::remove(system, nodes, at)?;
                    provenance.link(
                        system,
                        nodes,
                        exited,
                        rules::DEAD_AFTER_EXIT,
                        id,
                        Role::Merged,
                    )?;
                    provenance.fired(system, nodes, exited, rules::DEAD_AFTER_EXIT)?;
                    self.fired += 1;
                }
            } else if (h.get() == b"if" || h.get() == b"while")
                && following != NO_NODE
                && self.can_fire()
                && self.never(system, nodes, at, h.get() == b"if")?
            {
                tree::remove(system, nodes, at)?;
                provenance.link(system, nodes, list, rules::DEAD_BRANCH, id, Role::Merged)?;
                provenance.fired(system, nodes, list, rules::DEAD_BRANCH)?;
                self.fired += 1;
            } else if one_of(h.get(), &EXITS) {
                exited = at;
            }
            at = following;
        }
        Ok(())
    }

    fn never(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        is_if: bool,
    ) -> Result<bool, Error> {
        let condition = tree::child(system, nodes, at, 1)?;
        if fold::constant_condition(system, nodes, condition)? != Some(false) {
            return Ok(false);
        }
        Ok(!is_if || nodes.get(system, at)?.children == 3)
    }

    fn bindings(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        vector: u32,
    ) -> Result<(), Error> {
        const BATCH: usize = 64;
        let parent = nodes.get(system, vector)?.parent;
        let mut scan_start = nodes.get(system, vector)?.first;
        while scan_start != NO_NODE {
            let mut at_nodes = [NO_NODE; BATCH];
            let mut val_nodes = [NO_NODE; BATCH];
            let mut names = [Short::empty(); BATCH];
            let mut used = [false; BATCH];
            let mut count = 0usize;
            let mut bloom = 0u64;
            let mut at = scan_start;
            while at != NO_NODE && count < BATCH {
                let value = tree::next(system, nodes, at)?;
                if value == NO_NODE {
                    at = NO_NODE;
                    break;
                }
                let following = tree::next(system, nodes, value)?;
                let (name_at, _) = cap_common::lisp::shape::binding_name(system, nodes, at)?;
                let name = tree::text(system, nodes, name_at)?;
                if name.length > 0 && fold::is_literal(system, nodes, value)? {
                    at_nodes[count] = at;
                    val_nodes[count] = value;
                    names[count] = name;
                    bloom |= short_bit(&name);
                    count += 1;
                }
                at = following;
            }
            let next_batch = at;
            if count > 0 {
                // Single pass over the let vector's binding expressions and body.
                let mut active = 0usize;
                let mut cur = scan_start;
                while cur != NO_NODE {
                    let value = tree::next(system, nodes, cur)?;
                    if value == NO_NODE {
                        break;
                    }
                    if active > 0 {
                        mark_used_in(
                            system,
                            nodes,
                            value,
                            &names[..active],
                            &mut used[..active],
                            bloom,
                        )?;
                    }
                    if active < count && cur == at_nodes[active] {
                        active += 1;
                    }
                    cur = tree::next(system, nodes, value)?;
                }
                let mut b = tree::next(system, nodes, vector)?;
                while b != NO_NODE {
                    mark_used_in(system, nodes, b, &names[..count], &mut used[..count], bloom)?;
                    b = tree::next(system, nodes, b)?;
                }
                let mut k = 0;
                while k < count {
                    if !used[k] && self.can_fire() {
                        let id = nodes.get(system, at_nodes[k])?.id;
                        tree::remove(system, nodes, at_nodes[k])?;
                        tree::remove(system, nodes, val_nodes[k])?;
                        provenance.link(
                            system,
                            nodes,
                            parent,
                            rules::DEAD_BINDING,
                            id,
                            Role::Merged,
                        )?;
                        provenance.fired(system, nodes, parent, rules::DEAD_BINDING)?;
                        self.fired += 1;
                    }
                    k += 1;
                }
            }
            scan_start = next_batch;
        }
        Ok(())
    }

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

    fn inline(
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
        let outer = tree::list(system, nodes, NO_NODE, Bracket::Round)?;
        let the = tree::symbol(system, nodes, outer, b"the")?;
        provenance.made(system, nodes, outer, rules::INLINE, from)?;
        provenance.made(system, nodes, the, rules::INLINE, from)?;
        let empty: [(Short, Short); 0] = [];
        let result = tree::copy(system, &mut self.library, d.result, nodes, outer, &empty)?;
        self.mark(system, nodes, provenance, result, from)?;
        let l = tree::list(system, nodes, outer, Bracket::Round)?;
        let let_symbol = tree::symbol(system, nodes, l, b"let")?;
        let vector = tree::list(system, nodes, l, Bracket::Square)?;
        provenance.made(system, nodes, l, rules::INLINE, from)?;
        provenance.made(system, nodes, let_symbol, rules::INLINE, from)?;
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
    1u64 << (h & 63)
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
