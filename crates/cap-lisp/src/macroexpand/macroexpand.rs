// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::quote::Quote;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::text::names::Names;
use cap_common::window::store::Store;

use crate::analyze::locals::Locals;
use crate::macroexpand::rules::RuleMacros;
use crate::shape::message::Message;
use crate::shape::shape::NAME_BYTES;
use crate::shape::word::{WORD, Word};
use cap_common::text::field::Field;
use cap_common::text::number::decimal;

pub const PARAMS: usize = 16;
pub const ARGS: usize = 256;
pub const ATOM: usize = 4096;
const BINDERS: usize = 32;

const MACRO: usize = 16 + PARAMS * (1 + WORD);
const RECORD: usize = 72;
const EXPANSION: usize = 2 + NAME_BYTES + 16;

const PLAIN: u8 = 0;
const UNQUOTE: u8 = 1;
const SPLICE: u8 = 2;

const FROM_TEMPLATE: u32 = 1 << 31;

pub struct Fault {
    pub code: &'static [u8],
    pub node: u32,
    pub message: Message,
}

fn fault(code: &'static [u8], node: u32, parts: &[&[u8]]) -> Option<Fault> {
    let mut message = Message::new();
    let mut i = 0;
    while i < parts.len() {
        message.put(parts[i]);
        i += 1;
    }
    Some(Fault {
        code,
        node,
        message,
    })
}

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
}

struct Definition {
    first: u64,
    count: u32,
    params: [Word; PARAMS],
    param_count: usize,
    body: bool,
}

struct Call {
    node: u32,
    args: [u32; ARGS],
    count: usize,
    id: u32,
}

pub struct Macros {
    names: Names,
    macros: Store,
    records: Store,
    text: Bytes,
    expansions: Store,
    map: Store,
    next_id: u64,
    pub limit: u32,
    rules: RuleMacros,
    directory: [u8; 1024],
    directory_length: usize,
}

impl Macros {
    pub fn new(system: &mut System, directory: &[u8], limit: u32) -> Result<Macros, Error> {
        let mut m = Macros {
            names: Names::new(system, directory, 2).map_err(window)?,
            macros: Store::new(system, directory, MACRO, 2).map_err(window)?,
            records: Store::new(system, directory, RECORD, 2).map_err(window)?,
            text: Bytes::new(system, directory, 2).map_err(window)?,
            expansions: Store::new(system, directory, EXPANSION, 2).map_err(window)?,
            map: Store::new(system, directory, 4, 2).map_err(window)?,
            next_id: 1 << 62,
            limit,
            rules: RuleMacros::new(system, directory)?,
            directory: [0; 1024],
            directory_length: 0,
        };
        let n = if directory.len() > 1024 {
            1024
        } else {
            directory.len()
        };
        m.directory[..n].copy_from_slice(&directory[..n]);
        m.directory_length = n;
        Ok(m)
    }

    pub fn finish(&mut self, system: &mut System) {
        self.names.finish(system);
        self.macros.finish(system);
        self.records.finish(system);
        self.text.finish(system);
        self.expansions.finish(system);
        self.map.finish(system);
        self.rules.finish(system);
    }

    pub fn clear(&mut self) {
        self.map.truncate(0);
    }

    pub fn expansion_count(&self) -> u64 {
        self.expansions.length()
    }

    fn mapped(&mut self, system: &mut System, index: u32) -> Result<u32, Error> {
        if index as u64 >= self.map.length() {
            return Ok(0);
        }
        let mut b = [0u8; 4];
        self.map.get(system, index as u64, &mut b).map_err(window)?;
        Ok(Field::get32(&b, 0))
    }

    fn set_map(&mut self, system: &mut System, index: u32, value: u32) -> Result<(), Error> {
        while self.map.length() <= index as u64 {
            self.map.add(system, &[0; 4]).map_err(window)?;
        }
        let mut b = [0u8; 4];
        Field::put32(&mut b, 0, value);
        self.map.set(system, index as u64, &b).map_err(window)
    }

    pub fn expansion_of(&mut self, system: &mut System, index: u32) -> Result<u32, Error> {
        Ok(self.mapped(system, index)? & !FROM_TEMPLATE)
    }

    pub fn is_macro(&mut self, system: &mut System, word: &[u8]) -> Result<bool, Error> {
        if self.names.find(system, word).map_err(window)?.is_some() {
            return Ok(true);
        }
        self.rules.is_rule_macro(system, word)
    }

    pub fn define_rules(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        form: u32,
    ) -> Result<Option<Fault>, Error> {
        self.rules.define(system, nodes, form)
    }

    pub fn chain(
        &mut self,
        system: &mut System,
        index: u32,
        out: &mut Message,
    ) -> Result<(), Error> {
        let mut id = self.expansion_of(system, index)?;
        let mut guard = 0;
        while id != 0 && guard < 8 {
            let mut b = [0u8; EXPANSION];
            self.expansions
                .get(system, (id - 1) as u64, &mut b)
                .map_err(window)?;
            let n = (b[0] as usize | (b[1] as usize) << 8).min(NAME_BYTES);
            let mut line = [0u8; 20];
            let mut column = [0u8; 20];
            let ll = decimal(Field::get32(&b, 2 + NAME_BYTES) as u64, &mut line);
            let cl = decimal(Field::get32(&b, 6 + NAME_BYTES) as u64, &mut column);
            out.put(b"; in `")
                .put(&b[2..2 + n])
                .put(b"` expanded at ")
                .put(&line[..ll])
                .put(b":")
                .put(&column[..cl]);
            id = Field::get32(&b, 10 + NAME_BYTES);
            guard += 1;
        }
        Ok(())
    }

    pub fn define(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        form: u32,
    ) -> Result<Option<Fault>, Error> {
        let root = nodes.get(system, form)?;
        let head = nodes.get(system, root.first)?;
        let name = nodes.get(system, head.next)?;
        let attrs = nodes.get(system, name.next)?;
        let params = nodes.get(system, attrs.next)?;
        let template = attrs.next;
        let template = nodes.get(system, template)?.next;
        let mut d = Definition {
            first: self.records.length(),
            count: 0,
            params: [Word::empty(); PARAMS],
            param_count: 0,
            body: false,
        };
        let mut at = params.first;
        while at != NO_NODE {
            let p = nodes.get(system, at)?;
            let mut t = [0u8; NAME_BYTES];
            let n = nodes.text(system, &p, &mut t)?;
            let n = if n > NAME_BYTES { NAME_BYTES } else { n };
            if &t[..n] == b"&" {
                d.body = true;
            } else {
                let w = match Word::new(&t[..n]) {
                    Some(w) => w,
                    None => {
                        return Ok(fault(
                            b"M002",
                            at,
                            &[b"a macro parameter name is at most 32 bytes"],
                        ));
                    }
                };
                if d.param_count == PARAMS {
                    return Ok(fault(
                        b"M002",
                        at,
                        &[b"a macro takes at most 16 parameters"],
                    ));
                }
                d.params[d.param_count] = w;
                d.param_count += 1;
            }
            at = p.next;
        }
        let t = nodes.get(system, template)?;
        let start = self.records.length();
        if t.kind == Kind::Symbol {
            let mut text = [0u8; NAME_BYTES];
            let n = nodes.text(system, &t, &mut text)?;
            let n = if n > NAME_BYTES { NAME_BYTES } else { n };
            match d.param(&text[..n]) {
                Some(p) => self.record(system, nodes, &t, UNQUOTE, p as u32)?,
                None => {
                    return Ok(fault(
                        b"M002",
                        template,
                        &[b"a template is a parameter or a quasiquoted form, `(...)"],
                    ));
                }
            }
        } else if t.kind == Kind::List && t.quote == Quote::Quasiquote && t.children == 2 {
            let datum = nodes.get(system, t.first)?.next;
            if let Some(f) = self.store(system, nodes, &d, datum)? {
                self.records.truncate(start);
                return Ok(Some(f));
            }
        } else {
            return Ok(fault(
                b"M002",
                template,
                &[b"a template is a parameter or a quasiquoted form, `(...)"],
            ));
        }
        d.count = (self.records.length() - start) as u32;
        self.name_macro(system, nodes, &name, &d)
    }

    fn name_macro(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Node,
        d: &Definition,
    ) -> Result<Option<Fault>, Error> {
        let mut text = [0u8; NAME_BYTES];
        let n = nodes.text(system, name, &mut text)?;
        let n = if n > NAME_BYTES { NAME_BYTES } else { n };
        let directory = self.directory;
        let index = self
            .names
            .add(system, &directory[..self.directory_length], &text[..n])
            .map_err(window)?
            .index() as u64;
        while self.macros.length() <= index {
            self.macros.add(system, &[0; MACRO]).map_err(window)?;
        }
        let mut b = [0u8; MACRO];
        Field::put64(&mut b, 0, d.first);
        Field::put32(&mut b, 8, d.count);
        b[12] = d.param_count as u8;
        b[13] = d.body as u8;
        let mut i = 0;
        while i < d.param_count {
            let w = d.params[i].get();
            let at = 16 + i * (1 + WORD);
            b[at] = w.len() as u8;
            b[at + 1..at + 1 + w.len()].copy_from_slice(w);
            i += 1;
        }
        self.macros.set(system, index, &b).map_err(window)?;
        Ok(None)
    }

    fn store(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        d: &Definition,
        index: u32,
    ) -> Result<Option<Fault>, Error> {
        let node = nodes.get(system, index)?;
        if node.kind == Kind::List
            && (node.quote == Quote::Unquote || node.quote == Quote::Splice)
            && node.children == 2
        {
            let inner = nodes.get(system, node.first)?.next;
            let v = nodes.get(system, inner)?;
            let mut text = [0u8; NAME_BYTES];
            let n = nodes.text(system, &v, &mut text)?;
            let n = if n > NAME_BYTES { NAME_BYTES } else { n };
            let p = if v.kind == Kind::Symbol {
                d.param(&text[..n])
            } else {
                None
            };
            let p = match p {
                Some(p) => p,
                None => {
                    return Ok(fault(
                        b"M005",
                        inner,
                        &[b"only a parameter of the macro may be unquoted"],
                    ));
                }
            };
            if node.quote == Quote::Splice && !(d.body && p == d.param_count - 1) {
                return Ok(fault(
                    b"M002",
                    index,
                    &[b"only the &body parameter may be spliced with ~@"],
                ));
            }
            let role = if node.quote == Quote::Splice {
                SPLICE
            } else {
                UNQUOTE
            };
            self.record(system, nodes, &node, role, p as u32)?;
            return Ok(None);
        }
        if node.kind == Kind::List && node.quote == Quote::Quasiquote {
            return Ok(fault(
                b"M002",
                index,
                &[b"a template may not hold another quasiquote"],
            ));
        }
        if node.kind != Kind::List && node.text_length as usize > ATOM {
            return Ok(fault(
                b"M002",
                index,
                &[b"an atom in a template is at most 4096 bytes"],
            ));
        }
        self.record(system, nodes, &node, PLAIN, 0)?;
        if node.kind == Kind::List {
            let mut at = node.first;
            while at != NO_NODE {
                if let Some(f) = self.store(system, nodes, d, at)? {
                    return Ok(Some(f));
                }
                at = nodes.get(system, at)?.next;
            }
        }
        Ok(None)
    }

    fn record(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        role: u8,
        param: u32,
    ) -> Result<(), Error> {
        let mut b = [0u8; RECORD];
        b[0] = node.kind.number();
        b[1] = node.quote.number();
        b[2] = node.negative as u8;
        b[3] = role;
        Field::put32(&mut b, 4, node.children);
        let mut offset = self.text.length();
        if role == PLAIN && node.kind != Kind::List && node.text_length > 0 {
            let mut i = 0;
            let mut chunk = [0u8; 256];
            let mut first = true;
            while i < node.text_length {
                let mut k = 0;
                while k < 256 && i < node.text_length {
                    chunk[k] = nodes.value(system, node, i)?;
                    k += 1;
                    i += 1;
                }
                let at = self.text.add(system, &chunk[..k]).map_err(window)?;
                if first {
                    offset = at;
                    first = false;
                }
            }
        }
        Field::put64(&mut b, 8, offset);
        Field::put32(
            &mut b,
            16,
            if role == PLAIN {
                node.text_length as u32
            } else {
                0
            },
        );
        Field::put32(&mut b, 20, param);
        b[24..40].copy_from_slice(&node.value.to_le_bytes());
        Field::put32(&mut b, 40, node.start.line);
        Field::put32(&mut b, 44, node.start.column);
        Field::put64(&mut b, 48, node.start.offset);
        Field::put64(&mut b, 56, node.length);
        b[70] = node.bracket.number();
        self.records.add(system, &b).map_err(window)?;
        Ok(())
    }

    fn definition(
        &mut self,
        system: &mut System,
        word: &[u8],
    ) -> Result<Option<Definition>, Error> {
        let index = match self.names.find(system, word).map_err(window)? {
            Some(n) => n.index() as u64,
            None => return Ok(None),
        };
        let mut b = [0u8; MACRO];
        self.macros.get(system, index, &mut b).map_err(window)?;
        let mut d = Definition {
            first: Field::get64(&b, 0),
            count: Field::get32(&b, 8),
            params: [Word::empty(); PARAMS],
            param_count: b[12] as usize,
            body: b[13] != 0,
        };
        let mut i = 0;
        while i < d.param_count {
            let at = 16 + i * (1 + WORD);
            let n = b[at] as usize;
            d.params[i] = match Word::new(&b[at + 1..at + 1 + n]) {
                Some(w) => w,
                None => Word::empty(),
            };
            i += 1;
        }
        Ok(Some(d))
    }

    pub fn expand(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        call: u32,
        name: &[u8],
        locals: &Locals,
    ) -> Result<Option<Fault>, Error> {
        let d = match self.definition(system, name)? {
            Some(d) => d,
            None => {
                if self.rules.is_rule_macro(system, name)? {
                    return self.rules.expand(system, nodes, call, name);
                }
                return Ok(None);
            }
        };
        let node = nodes.get(system, call)?;
        let mut c = Call {
            node: call,
            args: [NO_NODE; ARGS],
            count: 0,
            id: 0,
        };
        let mut at = nodes.get(system, node.first)?.next;
        while at != NO_NODE {
            if c.count == ARGS {
                return Ok(fault(
                    b"M001",
                    call,
                    &[b"a macro call passes at most 256 arguments"],
                ));
            }
            c.args[c.count] = at;
            c.count += 1;
            at = nodes.get(system, at)?.next;
        }
        let required = if d.body {
            d.param_count - 1
        } else {
            d.param_count
        };
        if c.count < required || (!d.body && c.count > required) {
            let mut want = [0u8; 20];
            let mut got = [0u8; 20];
            let wl = decimal(required as u64, &mut want);
            let gl = decimal(c.count as u64, &mut got);
            let more: &[u8] = if d.body { b" or more" } else { b"" };
            return Ok(fault(
                b"M001",
                call,
                &[
                    b"`",
                    name,
                    b"` takes ",
                    &want[..wl],
                    more,
                    b" arguments; this call passes ",
                    &got[..gl],
                ],
            ));
        }
        let parent = self.expansion_of(system, call)?;
        let depth = if parent == 0 {
            1
        } else {
            let mut b = [0u8; EXPANSION];
            self.expansions
                .get(system, (parent - 1) as u64, &mut b)
                .map_err(window)?;
            Field::get32(&b, 14 + NAME_BYTES) + 1
        };
        if depth > self.limit {
            let mut l = [0u8; 20];
            let n = decimal(self.limit as u64, &mut l);
            return Ok(fault(
                b"R010",
                call,
                &[b"macro expansion is nested deeper than ", &l[..n]],
            ));
        }
        let mut b = [0u8; EXPANSION];
        let n = name.len().min(NAME_BYTES);
        b[0] = n as u8;
        b[1] = (n >> 8) as u8;
        b[2..2 + n].copy_from_slice(&name[..n]);
        Field::put32(&mut b, 2 + NAME_BYTES, node.start.line);
        Field::put32(&mut b, 6 + NAME_BYTES, node.start.column);
        Field::put32(&mut b, 10 + NAME_BYTES, parent);
        Field::put32(&mut b, 14 + NAME_BYTES, depth);
        c.id = (self.expansions.add(system, &b).map_err(window)? + 1) as u32;
        let mut next = d.first;
        let root = self.instantiate(system, nodes, &d, &c, &mut next, NO_NODE)?;
        if let Some(f) = self.hygiene(system, nodes, root, &c, name, locals)? {
            return Ok(Some(f));
        }
        let r = nodes.get(system, root)?;
        let mut moved = node;
        moved.kind = r.kind;
        moved.quote = r.quote;
        moved.negative = r.negative;
        moved.synthetic = true;
        moved.first = r.first;
        moved.last = r.last;
        moved.children = r.children;
        moved.start = r.start;
        moved.length = r.length;
        moved.text = r.text;
        moved.text_length = r.text_length;
        moved.value = r.value;
        moved.id = r.id;
        nodes.set(system, call, &moved)?;
        let mut child = r.first;
        while child != NO_NODE {
            let mut k = nodes.get(system, child)?;
            k.parent = call;
            nodes.set(system, child, &k)?;
            child = k.next;
        }
        let tag = self.mapped(system, root)?;
        self.set_map(system, call, tag)?;
        Ok(None)
    }

    fn instantiate(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        d: &Definition,
        c: &Call,
        next: &mut u64,
        parent: u32,
    ) -> Result<u32, Error> {
        let mut b = [0u8; RECORD];
        self.records.get(system, *next, &mut b).map_err(window)?;
        *next += 1;
        let role = b[3];
        let param = Field::get32(&b, 20) as usize;
        if role == UNQUOTE {
            if d.body && param == d.param_count - 1 {
                let mut list = Node::new(Kind::List, parent, self.fresh(), Position::new());
                list.synthetic = true;
                let index = nodes.add(system, &list)?;
                self.set_map(system, index, FROM_TEMPLATE | c.id)?;
                let mut i = param;
                while i < c.count {
                    self.copy(system, nodes, c.args[i], index)?;
                    i += 1;
                }
                return Ok(index);
            }
            return self.copy(system, nodes, c.args[param], parent);
        }
        if role == SPLICE {
            let mut first = NO_NODE;
            let mut i = param;
            while i < c.count {
                let k = self.copy(system, nodes, c.args[i], parent)?;
                if first == NO_NODE {
                    first = k;
                }
                i += 1;
            }
            return Ok(first);
        }
        let mut node = Node::new(
            Kind::from_number(b[0]),
            parent,
            self.fresh(),
            Position {
                offset: Field::get64(&b, 48),
                line: Field::get32(&b, 40),
                column: Field::get32(&b, 44),
            },
        );
        node.quote = Quote::from_number(b[1]);
        node.negative = b[2] != 0;
        node.bracket = Bracket::from_number(b[70]);
        node.synthetic = true;
        node.length = Field::get64(&b, 56);
        let mut value = [0u8; 16];
        value.copy_from_slice(&b[24..40]);
        node.value = u128::from_le_bytes(value);
        let text_length = Field::get32(&b, 16) as u64;
        if text_length > 0 {
            let mut atom = [0u8; ATOM];
            let offset = Field::get64(&b, 8);
            let mut i = 0;
            while i < text_length {
                atom[i as usize] = self.text.get(system, offset + i).map_err(window)?;
                i += 1;
            }
            node.text = nodes.add_value(system, &atom[..text_length as usize])?;
            node.text_length = text_length;
        }
        let index = nodes.add(system, &node)?;
        self.set_map(system, index, FROM_TEMPLATE | c.id)?;
        let children = Field::get32(&b, 4);
        let mut k = 0;
        while k < children {
            self.instantiate(system, nodes, d, c, next, index)?;
            k += 1;
        }
        Ok(index)
    }

    fn fresh(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn copy(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        from: u32,
        parent: u32,
    ) -> Result<u32, Error> {
        let source = nodes.get(system, from)?;
        let mut node = source;
        node.parent = parent;
        node.first = NO_NODE;
        node.last = NO_NODE;
        node.next = NO_NODE;
        node.children = 0;
        let index = nodes.add(system, &node)?;
        let tag = self.mapped(system, from)?;
        self.set_map(system, index, tag)?;
        let mut at = source.first;
        while at != NO_NODE {
            self.copy(system, nodes, at, index)?;
            at = nodes.get(system, at)?.next;
        }
        Ok(index)
    }

    fn hygiene(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        root: u32,
        c: &Call,
        name: &[u8],
        locals: &Locals,
    ) -> Result<Option<Fault>, Error> {
        let mut binders = [Word::empty(); BINDERS];
        let mut count = 0;
        self.binders(system, nodes, root, c.id, &mut binders, &mut count)?;
        self.rename(system, nodes, root, c, name, &binders[..count], locals)
    }

    fn binders(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        id: u32,
        out: &mut [Word; BINDERS],
        count: &mut usize,
    ) -> Result<(), Error> {
        let node = nodes.get(system, index)?;
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(());
        }
        let head = nodes.get(system, node.first)?;
        if self.mapped(system, node.first)? == FROM_TEMPLATE | id
            && nodes.is(system, &head, b"if-some")?
            && head.next != NO_NODE
        {
            let b = nodes.get(system, head.next)?;
            if b.kind == Kind::List
                && b.first != NO_NODE
                && self.mapped(system, b.first)? == FROM_TEMPLATE | id
            {
                let n = nodes.get(system, b.first)?;
                let mut t = [0u8; NAME_BYTES];
                let l = nodes.text(system, &n, &mut t)?;
                let l = if l > NAME_BYTES { NAME_BYTES } else { l };
                if let Some(w) = Word::new(&t[..l])
                    && *count < BINDERS
                {
                    out[*count] = w;
                    *count += 1;
                }
            }
        }
        if self.mapped(system, node.first)? == FROM_TEMPLATE | id
            && nodes.is(system, &head, b"let")?
            && head.next != NO_NODE
        {
            let list = nodes.get(system, head.next)?;
            let mut at = if list.kind == Kind::List {
                list.first
            } else {
                NO_NODE
            };
            while at != NO_NODE {
                let (name_at, _) = crate::shape::shape::binding_name(system, nodes, at)?;
                if self.mapped(system, name_at)? == FROM_TEMPLATE | id {
                    let n = nodes.get(system, name_at)?;
                    let mut t = [0u8; NAME_BYTES];
                    let l = nodes.text(system, &n, &mut t)?;
                    let l = if l > NAME_BYTES { NAME_BYTES } else { l };
                    if let Some(w) = Word::new(&t[..l])
                        && *count < BINDERS
                    {
                        out[*count] = w;
                        *count += 1;
                    }
                }
                at = crate::shape::shape::next_pair(system, nodes, at)?;
            }
        }
        let mut at = node.first;
        while at != NO_NODE {
            self.binders(system, nodes, at, id, out, count)?;
            at = nodes.get(system, at)?.next;
        }
        Ok(())
    }

    fn rename(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        c: &Call,
        name: &[u8],
        binders: &[Word],
        locals: &Locals,
    ) -> Result<Option<Fault>, Error> {
        let node = nodes.get(system, index)?;
        if node.kind == Kind::Symbol && self.mapped(system, index)? == FROM_TEMPLATE | c.id {
            let mut t = [0u8; NAME_BYTES];
            let l = nodes.text(system, &node, &mut t)?;
            let l = if l > NAME_BYTES { NAME_BYTES } else { l };
            let word = &t[..l];
            if word == b"unsafe" {
                return Ok(fault(b"M004", c.node, &[b"macro `", name, b"` writes `unsafe` itself; only a caller's `unsafe` may pass through a macro"]));
            }
            let mut bound = l > 1 && word[l - 1] == b'#';
            let mut i = 0;
            while i < binders.len() {
                if binders[i].get() == word {
                    bound = true;
                }
                i += 1;
            }
            if bound {
                let mut renamed = [0u8; 96];
                renamed[..l].copy_from_slice(word);
                renamed[l] = b'~';
                let mut digits = [0u8; 20];
                let n = decimal(c.id as u64, &mut digits);
                renamed[l + 1..l + 1 + n].copy_from_slice(&digits[..n]);
                let mut k = node;
                k.text = nodes.add_value(system, &renamed[..l + 1 + n])?;
                k.text_length = (l + 1 + n) as u64;
                nodes.set(system, index, &k)?;
            } else if locals.has(word) {
                return Ok(fault(b"M003", c.node, &[b"`", word, b"` in macro `", name, b"` means the name where the macro was defined, but this call binds its own `", word, b"`"]));
            }
        }
        if node.kind == Kind::List {
            let mut at = node.first;
            while at != NO_NODE {
                if let Some(f) = self.rename(system, nodes, at, c, name, binders, locals)? {
                    return Ok(Some(f));
                }
                at = nodes.get(system, at)?.next;
            }
        }
        Ok(None)
    }
}

impl Definition {
    fn param(&self, word: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.param_count {
            if self.params[i].get() == word {
                return Some(i);
            }
            i += 1;
        }
        None
    }
}
