// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod bad;

use cap_common::lisp::builtin::Builtin;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::Bracket;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::node::Node;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

pub use crate::shape::forms::bad::Bad;
use crate::shape::shape::NAME_BYTES;

use super::message::Message;
use super::part::Part;
use super::shape;
use super::word::Word;

pub const EXPRESSIONS: usize = 320;
pub const FORMS: usize = 64;
pub const PARTS: usize = 6;

const TABLE: &[u8] = include_bytes!("../../../../tables/language/forms.lisp");

pub struct Forms {
    names: [Word; FORMS],
    shapes: [Message; FORMS],
    parts: [[Part; PARTS]; FORMS],
    part_counts: [usize; FORMS],
    count: usize,
    expressions: [Word; EXPRESSIONS],
    groups: [Word; EXPRESSIONS],
    expression_count: usize,
}

impl Forms {
    fn attributes(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        node: &Node,
    ) -> Result<Option<Bad>, Error> {
        if !shape::is_map(node) {
            return Ok(bad(
                index,
                &[b"expected an attribute map {:key value, ...}"],
            ));
        }
        if let Some(at) = shape::fault(system, nodes, index)? {
            return Ok(bad(
                at,
                &[b"an attribute key is a keyword, once, with a value"],
            ));
        }
        let mut at = node.first;
        while at != NO_NODE {
            let key = nodes.get(system, at)?;
            let mut t = [0u8; NAME_BYTES];
            let (ok, public) = match symbol(system, nodes, &key, &mut t)? {
                Some(s) => (s.len() > 1 && s[0] == b':', s == b":pub"),
                None => (false, false),
            };
            if !ok {
                return Ok(bad(at, &[b"an attribute key is a keyword"]));
            }
            if public {
                return Ok(bad(
                    at,
                    &[b"`:pub` is retired: names are public unless {:private true}"],
                ));
            }
            at = shape::next_pair(system, nodes, at)?;
        }
        Ok(None)
    }

    pub fn check(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        form: usize,
        root: u32,
    ) -> Result<Option<Bad>, Error> {
        shape::normalise(system, nodes, root, self.name(form))?;
        match self.parts_hold(system, nodes, form, root)? {
            None => Ok(None),
            Some(mut b) => {
                b.message.put(b"; the form is ").put(self.shape(form));
                Ok(Some(b))
            }
        }
    }

    pub fn expression(&self, name: &[u8]) -> Option<&[u8]> {
        let mut i = 0;
        while i < self.expression_count {
            if self.expressions[i].get() == name {
                return Some(self.groups[i].get());
            }
            i += 1;
        }
        match name {
            b"with-region" | b"region-alloc" => Some(b"region"),
            b"ghost" | b"old" | b"new" => Some(b"ghost"),
            b"with-provider" | b"fail" | b"handle" => Some(b"effect"),
            b"spawn" => Some(b"concurrency"),
            _ => None,
        }
    }

    pub fn expression_count(&self) -> usize {
        self.expression_count
    }

    pub fn form(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.names[i].get() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn form_count(&self) -> usize {
        self.count
    }

    pub fn name(&self, form: usize) -> &[u8] {
        self.names[form].get()
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<Forms, Error> {
        let mut forms = Forms {
            names: [Word::empty(); FORMS],
            shapes: [Message::new(); FORMS],
            parts: [[Part::Name; PARTS]; FORMS],
            part_counts: [0; FORMS],
            count: 0,
            expressions: [Word::empty(); EXPRESSIONS],
            groups: [Word::empty(); EXPRESSIONS],
            expression_count: 0,
        };
        let mut reader = Builtin::open(system, directory, TABLE)?;
        let mut nodes = Nodes::new(system, directory, 2)?;
        let result = forms.read(system, &mut reader, &mut nodes);
        nodes.finish(system);
        reader.input.finish();
        system.close(reader.input.source());
        result?;
        Ok(forms)
    }

    fn pair(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        what: &[u8],
    ) -> Result<Option<Bad>, Error> {
        let raw_next = nodes.get(system, index)?.next;
        let (name_at, _) = if what == b"field" {
            shape::binding_ghost(system, nodes, index)?
        } else {
            (index, false)
        };
        let name = nodes.get(system, name_at)?;
        let positional = what == b"field" && name.kind == Kind::Integer;
        if name.kind != Kind::Symbol && !positional {
            return Ok(bad(index, &[b"a ", what, b" name is a symbol"]));
        }
        if what == b"field" && name.kind == Kind::Symbol {
            let mut t = [0u8; NAME_BYTES];
            let n = nodes.text(system, &name, &mut t)?;
            let n = if n > NAME_BYTES { NAME_BYTES } else { n };
            let mut digits = n > 1 && t[0] == b'_';
            let mut i = 1;
            while digits && i < n {
                digits = t[i].is_ascii_digit();
                i += 1;
            }
            if digits {
                return Ok(bad(
                    index,
                    &[
                        b"positional fields are numbered, [0 T, 1 T], and selected .0, .1; not `",
                        &t[..n],
                        b"`",
                    ],
                ));
            }
        }
        if raw_next == NO_NODE {
            let mut text = [0u8; NAME_BYTES];
            let n = nodes.text(system, &name, &mut text)?;
            let n = if n > NAME_BYTES { NAME_BYTES } else { n };
            return Ok(bad(
                index,
                &[
                    what,
                    b" `",
                    &text[..n],
                    b"` has no type; write ",
                    &text[..n],
                    b" TYPE",
                ],
            ));
        }
        let ty = nodes.get(system, raw_next)?;
        if ty.kind != Kind::Symbol && !Forms::round(&ty) {
            return Ok(bad(
                raw_next,
                &[b"a ", what, b" type is a symbol or a list"],
            ));
        }
        Ok(None)
    }

    fn pairs(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        node: &Node,
        what: &[u8],
        part: Part,
    ) -> Result<Option<Bad>, Error> {
        if !shape::is_vector(node) {
            return Ok(bad(index, &[b"expected ", part.describe()]));
        }
        let mut at = node.first;
        while at != NO_NODE {
            if let Some(b) = Forms::pair(system, nodes, at, what)? {
                return Ok(Some(b));
            }
            at = if part == Part::Params {
                shape::next_field(system, nodes, at)?
            } else {
                shape::next_pair(system, nodes, at)?
            };
        }
        Ok(None)
    }

    fn part(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        part: Part,
        index: u32,
        node: &Node,
    ) -> Result<Option<Bad>, Error> {
        let mut text = [0u8; NAME_BYTES];
        match part {
            Part::Name => {
                if symbol(system, nodes, node, &mut text)?.is_none() {
                    return Ok(bad(index, &[b"expected ", part.describe()]));
                }
            }
            Part::Names => {
                if !shape::is_vector(node) {
                    return Ok(bad(index, &[b"expected ", part.describe()]));
                }
                let mut at = node.first;
                while at != NO_NODE {
                    let e = nodes.get(system, at)?;
                    if e.kind != Kind::Symbol {
                        return Ok(bad(at, &[b"expected a name in the vector"]));
                    }
                    at = e.next;
                }
            }
            Part::Attrs => return Forms::attributes(system, nodes, index, node),
            Part::Params => return Forms::pairs(system, nodes, index, node, b"parameter", part),
            Part::Type => {
                if node.kind != Kind::Symbol && !Forms::round(node) {
                    return Ok(bad(index, &[b"expected ", part.describe()]));
                }
            }
            Part::Expr | Part::Body | Part::Template => {}
            Part::Fields | Part::Members => {
                if !shape::is_vector(node) {
                    return Ok(bad(index, &[b"expected ", part.describe()]));
                }
                let kind_word: &[u8] = match part {
                    Part::Members => b"member",
                    _ => b"field",
                };
                let mut at = node.first;
                while at != NO_NODE {
                    if let Some(b) = Forms::pair(system, nodes, at, kind_word)? {
                        return Ok(Some(b));
                    }
                    let ty = nodes.get(system, at)?.next;
                    let after = nodes.get(system, ty)?.next;
                    if after != NO_NODE {
                        let a = nodes.get(system, after)?;
                        if shape::is_map(&a) {
                            if let Some(b) = Forms::attributes(system, nodes, after, &a)? {
                                return Ok(Some(b));
                            }
                            at = a.next;
                            continue;
                        }
                    }
                    at = after;
                }
            }
            Part::Cases => {
                if !shape::is_vector(node) || !node.children.is_multiple_of(2) {
                    return Ok(bad(index, &[b"expected ", part.describe()]));
                }
                let mut at = node.first;
                while at != NO_NODE {
                    if nodes.get(system, at)?.kind != Kind::Symbol {
                        return Ok(bad(at, &[b"a case name is a symbol"]));
                    }
                    at = shape::next_pair(system, nodes, at)?;
                }
            }
            Part::Alternatives => {
                if !shape::is_vector(node) || !node.children.is_multiple_of(2) {
                    return Ok(bad(index, &[b"expected ", part.describe()]));
                }
                let mut at = node.first;
                while at != NO_NODE {
                    let name = nodes.get(system, at)?;
                    if name.kind != Kind::Symbol {
                        return Ok(bad(at, &[b"an alternative name is a symbol"]));
                    }
                    let fields = nodes.get(system, name.next)?;
                    if let Some(b) =
                        Forms::pairs(system, nodes, name.next, &fields, b"field", part)?
                    {
                        return Ok(Some(b));
                    }
                    at = fields.next;
                }
            }
            Part::MacroParams => {
                if !shape::is_vector(node) {
                    return Ok(bad(index, &[b"expected ", part.describe()]));
                }
                let mut at = node.first;
                while at != NO_NODE {
                    let p = nodes.get(system, at)?;
                    let mut t = [0u8; NAME_BYTES];
                    match symbol(system, nodes, &p, &mut t)? {
                        None => return Ok(bad(at, &[b"a macro parameter is a symbol"])),
                        Some(b"&body") => {
                            return Ok(bad(at, &[b"`&body` is written `&` now: [a b & rest]"]));
                        }
                        Some(b"&") => {
                            let rest = p.next;
                            if rest == NO_NODE
                                || nodes.get(system, rest)?.next != NO_NODE
                                || nodes.get(system, rest)?.kind != Kind::Symbol
                            {
                                return Ok(bad(at, &[b"& is followed by exactly one name"]));
                            }
                            break;
                        }
                        Some(_) => {}
                    }
                    at = p.next;
                }
            }
            Part::Clauses => {
                if !Forms::round(node) || node.children == 0 {
                    return Ok(bad(index, &[b"a clause is (requirement forms...)"]));
                }
                let first = nodes.get(system, node.first)?;
                if nodes.is(system, &first, b"else")? && node.next != NO_NODE {
                    return Ok(bad(index, &[b"the else clause comes last"]));
                }
            }
            Part::Asm => {
                if !Forms::round(node) {
                    return Ok(bad(index, &[b"an assembly form is a list"]));
                }
            }
            Part::Text => {
                if node.kind != Kind::Text {
                    return Ok(bad(index, &[b"expected ", part.describe()]));
                }
            }
            Part::Integer => {
                if node.kind != Kind::Integer {
                    return Ok(bad(index, &[b"expected ", part.describe()]));
                }
            }
        }
        Ok(None)
    }

    fn parts_hold(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        form: usize,
        root: u32,
    ) -> Result<Option<Bad>, Error> {
        let r = nodes.get(system, root)?;
        let head = nodes.get(system, r.first)?;
        let mut at = head.next;
        let mut k = 0;
        let count = self.part_counts[form];
        while k < count {
            let part = self.parts[form][k];
            if part.rest() {
                while at != NO_NODE {
                    let node = nodes.get(system, at)?;
                    if let Some(b) = self.part(system, nodes, part, at, &node)? {
                        return Ok(Some(b));
                    }
                    at = node.next;
                }
                return Ok(None);
            }
            if at == NO_NODE {
                return Ok(bad(
                    root,
                    &[self.name(form), b": missing ", part.describe()],
                ));
            }
            let mut node = nodes.get(system, at)?;
            if part == Part::Names && self.name(form) == b"import" {
                let mut t = [0u8; NAME_BYTES];
                if symbol(system, nodes, &node, &mut t)? == Some(b":as") {
                    let alias = node.next;
                    let mut a = [0u8; NAME_BYTES];
                    let mut named = false;
                    if alias != NO_NODE {
                        let an = nodes.get(system, alias)?;
                        if let Some(w) = symbol(system, nodes, &an, &mut a)? {
                            named = w[0] != b':';
                        }
                    }
                    if !named {
                        return Ok(bad(
                            at,
                            &[b"import: `:as` is followed by the module's alias"],
                        ));
                    }
                    at = nodes.get(system, alias)?.next;
                    if at == NO_NODE {
                        return Ok(bad(root, &[b"import: missing ", part.describe()]));
                    }
                    node = nodes.get(system, at)?;
                }
            }
            if part == Part::MacroParams
                && node.next == NO_NODE
                && node.kind == Kind::List
                && node.bracket == Bracket::Round
                && node.first != NO_NODE
            {
                let mut t = [0u8; NAME_BYTES];
                let h = nodes.get(system, node.first)?;
                if symbol(system, nodes, &h, &mut t)? == Some(b"syntax-rules") {
                    return Ok(bad(
                        at,
                        &[b"defmacro: `syntax-rules` is gone; write Clojure's (defmacro name [params] `template) with ~ and ~@"],
                    ));
                }
            }
            if let Some(b) = self.part(system, nodes, part, at, &node)? {
                return Ok(Some(b));
            }
            at = node.next;
            k += 1;
        }
        if at != NO_NODE {
            return Ok(bad(at, &[self.name(form), b": unexpected extra element"]));
        }
        Ok(None)
    }

    fn read(
        &mut self,
        system: &mut System,
        reader: &mut cap_common::lisp::reader::Reader,
        nodes: &mut Nodes,
    ) -> Result<(), Error> {
        while reader.run(system, nodes)? {
            let root = nodes.get(system, 0)?;
            let head = nodes.get(system, root.first)?;
            let name = nodes.get(system, head.next)?;
            let mut h = [0u8; NAME_BYTES];
            let mut n = [0u8; NAME_BYTES];
            let hl = nodes.text(system, &head, &mut h)?;
            let nl = nodes.text(system, &name, &mut n)?;
            let word = match Word::new(&n[..nl]) {
                Some(w) => w,
                None => return Err(Error::BadToken),
            };
            match &h[..hl] {
                b"form" => {
                    if self.count == FORMS {
                        return Err(Error::BadToken);
                    }
                    let list = nodes.get(system, name.next)?;
                    let mut at = list.first;
                    let mut k = 0;
                    while at != NO_NODE {
                        let p = nodes.get(system, at)?;
                        let mut t = [0u8; NAME_BYTES];
                        let tl = nodes.text(system, &p, &mut t)?;
                        match Part::parse(&t[..tl]) {
                            Some(part) if k < PARTS => self.parts[self.count][k] = part,
                            _ => return Err(Error::BadToken),
                        }
                        k += 1;
                        at = p.next;
                    }
                    let shape_at = list.next;
                    if shape_at != NO_NODE {
                        let sh = nodes.get(system, shape_at)?;
                        let mut t = [0u8; 256];
                        let tl = nodes.text(system, &sh, &mut t)?;
                        let tl = if tl > 256 { 256 } else { tl };
                        self.shapes[self.count].put(&t[..tl]);
                    }
                    self.names[self.count] = word;
                    self.part_counts[self.count] = k;
                    self.count += 1;
                }
                b"expression" => {
                    if self.expression_count == EXPRESSIONS {
                        return Err(Error::BadToken);
                    }
                    let group = nodes.get(system, name.next)?;
                    let mut g = [0u8; NAME_BYTES];
                    let gl = nodes.text(system, &group, &mut g)?;
                    self.expressions[self.expression_count] = word;
                    self.groups[self.expression_count] = match Word::new(&g[..gl]) {
                        Some(w) => w,
                        None => return Err(Error::BadToken),
                    };
                    self.expression_count += 1;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn round(node: &Node) -> bool {
        node.kind == Kind::List && node.bracket == Bracket::Round
    }

    pub fn shape(&self, form: usize) -> &[u8] {
        self.shapes[form].get()
    }
}

fn bad(node: u32, parts: &[&[u8]]) -> Option<Bad> {
    let mut message = Message::new();
    let mut i = 0;
    while i < parts.len() {
        message.put(parts[i]);
        i += 1;
    }
    Some(Bad { node, message })
}

pub fn renamed(head: &[u8]) -> Option<&'static [u8]> {
    match head {
        b"defun" => Some(b"defn"),
        b"module" => Some(b"ns"),
        b"defconst" => Some(b"def ^:const"),
        b"defglobal" => Some(b"def"),
        b"cast.i2f" | b"cast.f2i.sat" => Some(b"cast"),
        b"cast.f2i.trap" => Some(b"cast.trap"),
        b"let-mut" => Some(b"(let [^:mut x v])"),
        _ => None,
    }
}

pub fn renamed_message(old: &[u8], new: &[u8]) -> Message {
    let mut m = Message::new();
    m.put(b"`")
        .put(old)
        .put(b"` is written `")
        .put(new)
        .put(b"` now");
    m
}

fn symbol<'a>(
    system: &mut System,
    nodes: &mut Nodes,
    node: &Node,
    out: &'a mut [u8; NAME_BYTES],
) -> Result<Option<&'a [u8]>, Error> {
    if node.kind != Kind::Symbol {
        return Ok(None);
    }
    let n = nodes.text(system, node, out)?;
    if n > NAME_BYTES {
        return Ok(None);
    }
    Ok(Some(&out[..n]))
}
