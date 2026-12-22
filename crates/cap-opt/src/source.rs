// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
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

use crate::fold;
use crate::rules;
use crate::trace::Provenance;
use crate::tree::{self, Short};

const LIBRARY: usize = 64;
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
}

pub struct SourceOpt {
    functions: Names,
    library: Nodes,
    entries: [Entry; LIBRARY],
    count: usize,
    fresh: u64,
    directory: [u8; 1024],
    directory_length: usize,
    pub fired: u64,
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
            }; LIBRARY],
            count: 0,
            fresh: 0,
            directory: [0; 1024],
            directory_length: 0,
            fired: 0,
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
        self.functions.finish(system);
        self.library.finish(system);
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
        let h = tree::head(system, nodes, 0)?;
        let h = h.get();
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
        self.keep(system, nodes, &d, &name_text)?;
        let before = self.fired;
        let mut at = d.body;
        while at != NO_NODE {
            let following = tree::next(system, nodes, at)?;
            self.expression(system, nodes, provenance, at)?;
            at = following;
        }
        self.body(system, nodes, provenance, 0, d.body)?;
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
    ) -> Result<(), Error> {
        if self.count == LIBRARY || name.length == 0 || d.body == NO_NODE {
            return Ok(());
        }
        if tree::next(system, nodes, d.body)? != NO_NODE {
            return Ok(());
        }
        if d.attributes != NO_NODE && tree::mentions(system, nodes, d.attributes, b":inline")? {
            return Ok(());
        }
        let result = tree::text(system, nodes, d.result)?;
        if !fold::is_scalar_type(result.get()) {
            return Ok(());
        }
        let mut entry = Entry {
            name: *name,
            root: 0,
            parameters: [Short::empty(); PARAMETERS],
            count: 0,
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

    pub fn library(&mut self, system: &mut System, file: File) -> Result<(), Error> {
        let directory = self.directory;
        let d = &directory[..self.directory_length];
        let input = match Input::new(system, file, None, 2) {
            Ok(i) => i,
            Err(e) => return Err(Error::Window(e)),
        };
        let mut reader = Reader::new(input, 0, Limits::new());
        let mut nodes = Nodes::new(system, d, 2)?;
        let mut ns = Short::empty();
        while reader.run(system, &mut nodes)? {
            let h = tree::head(system, &mut nodes, 0)?;
            if h.get() == b"ns" {
                let name = tree::child(system, &mut nodes, 0, 1)?;
                ns = tree::text(system, &mut nodes, name)?;
                continue;
            }
            if h.get() != b"defn" || ns.length == 0 {
                continue;
            }
            let name = tree::child(system, &mut nodes, 0, 1)?;
            let bare = tree::text(system, &mut nodes, name)?;
            let mut qualified = ns;
            if bare.length == 0 || !qualified.push(b"/") || !qualified.push(bare.get()) {
                continue;
            }
            let defun = match self.defun(system, &mut nodes)? {
                Some(defun) => defun,
                None => continue,
            };
            let before = self.count;
            self.keep(system, &mut nodes, &defun, &qualified)?;
            if self.count != before {
                self.functions
                    .add(system, d, qualified.get())
                    .map_err(window)?;
            }
        }
        nodes.finish(system);
        reader.input.finish();
        Ok(())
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
                let mut e = 0;
                while e < self.count {
                    if self.entries[e].name.get() == qualified.get() && self.count < LIBRARY {
                        let mut alias = self.entries[e];
                        alias.name = bare;
                        self.entries[self.count] = alias;
                        self.count += 1;
                        self.functions
                            .add(system, &directory[..self.directory_length], bare.get())
                            .map_err(window)?;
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
        if h.length == 0 || one_of(h.get(), &SKIP) || !self.known(system, h.get())? {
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
                return self.inline(system, nodes, provenance, index, e);
            }
            e += 1;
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
                if h.get() != b"loc" {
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
        let parent = nodes.get(system, vector)?.parent;
        let mut at = nodes.get(system, vector)?.first;
        while at != NO_NODE {
            let value = tree::next(system, nodes, at)?;
            if value == NO_NODE {
                break;
            }
            let following = tree::next(system, nodes, value)?;
            let (name_at, _) = cap_common::lisp::shape::binding_name(system, nodes, at)?;
            let name = tree::text(system, nodes, name_at)?;
            let mut used = false;
            if name.length == 0 || !fold::is_literal(system, nodes, value)? {
                used = true;
            }
            let mut later = following;
            while !used && later != NO_NODE {
                used = tree::mentions(system, nodes, later, name.get())?;
                later = tree::next(system, nodes, later)?;
            }
            let mut b = tree::next(system, nodes, vector)?;
            while !used && b != NO_NODE {
                used = tree::mentions(system, nodes, b, name.get())?;
                b = tree::next(system, nodes, b)?;
            }
            if !used {
                let id = nodes.get(system, at)?.id;
                tree::remove(system, nodes, at)?;
                tree::remove(system, nodes, value)?;
                provenance.link(system, nodes, parent, rules::DEAD_BINDING, id, Role::Merged)?;
                provenance.fired(system, nodes, parent, rules::DEAD_BINDING)?;
                self.fired += 1;
            }
            at = following;
        }
        Ok(())
    }

    fn fresh(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: &Short,
    ) -> Result<Option<Short>, Error> {
        loop {
            self.fresh += 1;
            let mut s = *p;
            let mut digits = [0u8; 20];
            let n = decimal(self.fresh, &mut digits);
            if !s.push(b"-inline") || !s.push(&digits[..n]) {
                return Ok(None);
            }
            if !tree::mentions(system, nodes, 0, s.get())? {
                return Ok(Some(s));
            }
        }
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
