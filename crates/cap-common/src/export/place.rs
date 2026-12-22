// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::lisp::error::Error;
use crate::lisp::kind::Kind;
use crate::lisp::node::{Bracket, NO_NODE};
use crate::lisp::nodes::Nodes;
use crate::lisp::shape;
use crate::system::system::System;
use crate::text::datum::{element, head};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Name,
    Deref(u32),
    Field(u32, u32),
    Index(u32),
    Other,
}

pub fn step(system: &mut System, nodes: &mut Nodes, x: u32) -> Result<Place, Error> {
    if x == NO_NODE {
        return Ok(Place::Other);
    }
    let n = nodes.get(system, x)?;
    if n.kind == Kind::Symbol {
        return Ok(Place::Name);
    }
    if n.kind != Kind::List || n.first == NO_NODE {
        return Ok(Place::Other);
    }
    let h = nodes.get(system, n.first)?;
    if h.kind != Kind::Symbol {
        return Ok(Place::Other);
    }
    let inner = h.next;
    if nodes.is(system, &h, b"deref")? {
        return Ok(Place::Deref(inner));
    }
    if nodes.is(system, &h, b"index")? {
        return Ok(Place::Index(inner));
    }
    if nodes.is(system, &h, b"field")? {
        let name = if inner == NO_NODE {
            NO_NODE
        } else {
            nodes.get(system, inner)?.next
        };
        return Ok(Place::Field(inner, name));
    }
    Ok(Place::Other)
}

pub fn type_bits(t: &[u8], address: u32) -> u32 {
    match t {
        b"i8" | b"u8" | b"char" => 8,
        b"i16" | b"u16" => 16,
        b"i32" | b"u32" => 32,
        b"i64" | b"u64" | b"long-long" | b"unsigned-long-long" => 64,
        b"i128" | b"u128" => 128,
        b"isize" | b"usize" | b"long" | b"unsigned-long" => address,
        _ => 0,
    }
}

pub const TYPE: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Named {
    Local,
    Static,
    Field,
}

pub const ENTRIES: usize = 2048;
const BYTES: usize = 65536;

pub struct Types {
    bytes: [u8; BYTES],
    used: usize,
    named: [Named; ENTRIES],
    starts: [u32; ENTRIES],
    names: [u32; ENTRIES],
    types: [u32; ENTRIES],
    count: usize,
}

impl Types {
    pub fn new() -> Types {
        Types {
            bytes: [0; BYTES],
            used: 0,
            named: [Named::Local; ENTRIES],
            starts: [0; ENTRIES],
            names: [0; ENTRIES],
            types: [0; ENTRIES],
            count: 0,
        }
    }

    pub fn define(&mut self, named: Named, name: &[u8], ty: &[u8]) -> bool {
        if self.count == ENTRIES || self.used + name.len() + ty.len() > BYTES {
            return false;
        }
        let at = self.used;
        self.bytes[at..at + name.len()].copy_from_slice(name);
        self.bytes[at + name.len()..at + name.len() + ty.len()].copy_from_slice(ty);
        self.used += name.len() + ty.len();
        self.named[self.count] = named;
        self.starts[self.count] = at as u32;
        self.names[self.count] = name.len() as u32;
        self.types[self.count] = ty.len() as u32;
        self.count += 1;
        true
    }

    pub fn find(&self, named: Named, name: &[u8]) -> Option<&[u8]> {
        let mut i = self.count;
        while i > 0 {
            i -= 1;
            let at = self.starts[i] as usize;
            let n = self.names[i] as usize;
            if self.named[i] == named && &self.bytes[at..at + n] == name {
                return Some(&self.bytes[at + n..at + n + self.types[i] as usize]);
            }
        }
        None
    }

    pub fn field(&self, record: &[u8], field: &[u8]) -> Option<&[u8]> {
        let mut key = [0u8; 2 * TYPE + 1];
        let l = field_key(record, field, &mut key);
        if l == 0 {
            return None;
        }
        self.find(Named::Field, &key[..l])
    }

    pub fn mark(&self) -> usize {
        self.count
    }

    pub fn release(&mut self, mark: usize) {
        if mark < self.count {
            self.used = self.starts[mark] as usize;
            self.count = mark;
        }
    }

    pub fn note(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        root: u32,
    ) -> Result<bool, Error> {
        let r = nodes.get(system, root)?;
        if r.kind != Kind::List || r.first == NO_NODE {
            return Ok(true);
        }
        let h = nodes.get(system, r.first)?;
        let mut w = [0u8; 16];
        let wl = nodes.text(system, &h, &mut w)?;
        if h.kind != Kind::Symbol || wl > w.len() {
            return Ok(true);
        }
        let mut name = [0u8; TYPE];
        let mut ty = [0u8; TYPE];
        match &w[..wl] {
            b"record" | b"union" => {
                let nl = symbol_text(system, nodes, h.next, &mut name)?;
                let mut v = NO_NODE;
                let mut at = h.next;
                while at != NO_NODE {
                    let n = nodes.get(system, at)?;
                    if shape::is_vector(&n) {
                        v = at;
                    }
                    at = n.next;
                }
                if nl == 0 || v == NO_NODE {
                    return Ok(true);
                }
                let mut f = nodes.get(system, v)?.first;
                while f != NO_NODE {
                    let t = nodes.get(system, f)?.next;
                    if t == NO_NODE {
                        break;
                    }
                    let mut field = [0u8; TYPE];
                    let fl = symbol_text(system, nodes, f, &mut field)?;
                    let tl = type_text(system, nodes, t, &mut ty)?;
                    let mut key = [0u8; 2 * TYPE + 1];
                    let kl = field_key(&name[..nl], &field[..fl], &mut key);
                    if fl > 0
                        && tl > 0
                        && kl > 0
                        && !self.define(Named::Field, &key[..kl], &ty[..tl])
                    {
                        return Ok(false);
                    }
                    f = nodes.get(system, t)?.next;
                }
                Ok(true)
            }
            b"def" | b"defglobal" | b"defconst" => {
                let mut at = h.next;
                let mut nl = 0;
                while at != NO_NODE && nl == 0 {
                    let n = nodes.get(system, at)?;
                    let named = if n.kind == Kind::List && n.first != NO_NODE {
                        let mh = nodes.get(system, n.first)?;
                        if nodes.is(system, &mh, b"meta")? {
                            n.last
                        } else {
                            NO_NODE
                        }
                    } else {
                        at
                    };
                    nl = symbol_text(system, nodes, named, &mut name)?;
                    at = n.next;
                }
                while at != NO_NODE && shape::is_map(&nodes.get(system, at)?) {
                    at = nodes.get(system, at)?.next;
                }
                let tl = type_text(system, nodes, at, &mut ty)?;
                if nl == 0 || tl == 0 {
                    return Ok(true);
                }
                Ok(self.define(Named::Static, &name[..nl], &ty[..tl]))
            }
            _ => Ok(true),
        }
    }
}

fn field_key(record: &[u8], field: &[u8], out: &mut [u8]) -> usize {
    let f = if !field.is_empty() && field[0] == b':' {
        &field[1..]
    } else {
        field
    };
    let l = record.len() + 1 + f.len();
    if record.is_empty() || f.is_empty() || l > out.len() {
        return 0;
    }
    out[..record.len()].copy_from_slice(record);
    out[record.len()] = b'.';
    out[record.len() + 1..l].copy_from_slice(f);
    l
}

fn symbol_text(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    out: &mut [u8],
) -> Result<usize, Error> {
    if at == NO_NODE {
        return Ok(0);
    }
    let n = nodes.get(system, at)?;
    if n.kind != Kind::Symbol && n.kind != Kind::Integer {
        return Ok(0);
    }
    let l = nodes.text(system, &n, out)?;
    Ok(if l > out.len() { 0 } else { l })
}

pub fn type_text(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    out: &mut [u8],
) -> Result<usize, Error> {
    let mut length = 0;
    if !put_type(system, nodes, at, out, &mut length, 0)? {
        return Ok(0);
    }
    Ok(length)
}

fn put_type(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    out: &mut [u8],
    length: &mut usize,
    depth: u32,
) -> Result<bool, Error> {
    if at == NO_NODE || depth > 16 {
        return Ok(false);
    }
    let n = nodes.get(system, at)?;
    match n.kind {
        Kind::List => {
            let (open, close) = match n.bracket {
                Bracket::Round => (b'(', b')'),
                Bracket::Square => (b'[', b']'),
                _ => return Ok(false),
            };
            if *length >= out.len() {
                return Ok(false);
            }
            out[*length] = open;
            *length += 1;
            let mut c = n.first;
            let mut k = 0;
            while c != NO_NODE {
                if k > 0 {
                    if *length >= out.len() {
                        return Ok(false);
                    }
                    out[*length] = b' ';
                    *length += 1;
                }
                if !put_type(system, nodes, c, out, length, depth + 1)? {
                    return Ok(false);
                }
                c = nodes.get(system, c)?.next;
                k += 1;
            }
            if *length >= out.len() {
                return Ok(false);
            }
            out[*length] = close;
            *length += 1;
            Ok(true)
        }
        Kind::Symbol | Kind::Integer => {
            let l = nodes.text(system, &n, &mut out[*length..])?;
            if l == 0 || *length + l > out.len() {
                return Ok(false);
            }
            *length += l;
            Ok(true)
        }
        _ => Ok(false),
    }
}

pub fn integer_bits(
    system: &mut System,
    nodes: &mut Nodes,
    types: &Types,
    x: u32,
    address: u32,
) -> Result<u32, Error> {
    let mut t = [0u8; TYPE];
    let l = type_of(system, nodes, types, x, &mut t)?;
    Ok(type_bits(&t[..l], address))
}

pub fn type_of(
    system: &mut System,
    nodes: &mut Nodes,
    types: &Types,
    x: u32,
    out: &mut [u8],
) -> Result<usize, Error> {
    let mut depth = 0;
    type_at(system, nodes, types, x, out, &mut depth)
}

const LIMIT: u32 = 32;

fn type_at(
    system: &mut System,
    nodes: &mut Nodes,
    types: &Types,
    x: u32,
    out: &mut [u8],
    steps: &mut u32,
) -> Result<usize, Error> {
    let mut at = x;
    while at != NO_NODE && *steps < LIMIT {
        *steps += 1;
        let inner = shape::form_inner(system, nodes, at)?;
        let n = nodes.get(system, inner)?;
        if n.kind == Kind::Symbol {
            let mut name = [0u8; TYPE];
            let l = nodes.text(system, &n, &mut name)?;
            if l > TYPE {
                return Ok(0);
            }
            if let Some(t) = types.find(Named::Local, &name[..l]) {
                return Ok(copy(t, out));
            }
            match binding(system, nodes, inner, &name[..l])? {
                Bound::Value(v) => {
                    at = v;
                    continue;
                }
                Bound::Type(t) => return type_text(system, nodes, t, out),
                Bound::Other => return Ok(0),
                Bound::Free => {
                    return Ok(match types.find(Named::Static, &name[..l]) {
                        Some(t) => copy(t, out),
                        None => 0,
                    });
                }
            }
        }
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(0);
        }
        let h = nodes.get(system, n.first)?;
        if h.kind != Kind::Symbol {
            return Ok(0);
        }
        let mut word = [0u8; 16];
        let wl = nodes.text(system, &h, &mut word)?;
        if wl > word.len() {
            return Ok(0);
        }
        let w = &word[..wl];
        let a = h.next;
        if w == b"the" || w == b"cast" || w.starts_with(b"cast.") {
            return type_text(system, nodes, a, out);
        }
        if w == b"deref" || w == b"field" || w == b"index" {
            return place_step(system, nodes, types, inner, out, steps);
        }
        if !arithmetic(w) || a == NO_NODE {
            return Ok(0);
        }
        let first = nodes.get(system, a)?;
        at = if first.kind == Kind::Integer && !w.starts_with(b"sh") && !w.starts_with(b"sa") {
            first.next
        } else {
            a
        };
    }
    Ok(0)
}

fn place_step(
    system: &mut System,
    nodes: &mut Nodes,
    types: &Types,
    x: u32,
    out: &mut [u8],
    steps: &mut u32,
) -> Result<usize, Error> {
    let s = step(system, nodes, x)?;
    let inner = match s {
        Place::Deref(p) | Place::Index(p) | Place::Field(p, _) => p,
        _ => return Ok(0),
    };
    let mut of = [0u8; TYPE];
    let l = type_at(system, nodes, types, inner, &mut of, steps)?;
    if l == 0 {
        return Ok(0);
    }
    let t = through(&of[..l]);
    let (ha, hb) = head(t);
    let h = &t[ha..hb];
    match s {
        Place::Deref(_) if h == b"ptr" => Ok(element_into(t, 1, out)),
        Place::Deref(_) => Ok(copy(t, out)),
        Place::Index(_) if h == b"array" || h == b"slice" || h == b"slice-mut" || h == b"ptr" => {
            Ok(element_into(t, 1, out))
        }
        Place::Field(_, f) if f != NO_NODE => {
            let mut name = [0u8; TYPE];
            let nl = symbol_text(system, nodes, f, &mut name)?;
            Ok(match types.field(t, &name[..nl]) {
                Some(ft) => copy(ft, out),
                None => 0,
            })
        }
        _ => Ok(0),
    }
}

pub fn through(t: &[u8]) -> &[u8] {
    let mut at = t;
    let mut depth = 0;
    while depth < 16 {
        let (a, b) = head(at);
        if &at[a..b] != b"lease" {
            break;
        }
        match element(at, 2) {
            Some((x, y)) => at = &at[x..y],
            None => break,
        }
        depth += 1;
    }
    at
}

fn element_into(t: &[u8], k: usize, out: &mut [u8]) -> usize {
    match element(t, k) {
        Some((a, b)) => copy(&t[a..b], out),
        None => 0,
    }
}

fn copy(t: &[u8], out: &mut [u8]) -> usize {
    if t.len() > out.len() {
        return 0;
    }
    out[..t.len()].copy_from_slice(t);
    t.len()
}

fn arithmetic(w: &[u8]) -> bool {
    if w == b"and" || w == b"or" || w == b"xor" || w == b"not" || w == b"neg" {
        return true;
    }
    let mut dot = 0;
    while dot < w.len() && w[dot] != b'.' {
        dot += 1;
    }
    dot < w.len()
        && (&w[..dot] == b"add"
            || &w[..dot] == b"sub"
            || &w[..dot] == b"mul"
            || &w[..dot] == b"div"
            || &w[..dot] == b"rem"
            || &w[..dot] == b"shl"
            || &w[..dot] == b"shr"
            || &w[..dot] == b"sar")
}

enum Bound {
    Value(u32),
    Type(u32),
    Other,
    Free,
}

fn binding(system: &mut System, nodes: &mut Nodes, s: u32, name: &[u8]) -> Result<Bound, Error> {
    let mut inner = NO_NODE;
    let mut below = s;
    let mut p = nodes.get(system, s)?.parent;
    while p != NO_NODE {
        let pn = nodes.get(system, p)?;
        if pn.kind == Kind::List && pn.first != NO_NODE {
            let h = nodes.get(system, pn.first)?;
            let mut v = h.next;
            while v != NO_NODE && !shape::is_vector(&nodes.get(system, v)?) {
                v = nodes.get(system, v)?.next;
            }
            if v != NO_NODE {
                let limit = if below == v { inner } else { NO_NODE };
                let found = bound(system, nodes, v, name, limit)?;
                if found != NO_NODE {
                    if nodes.is(system, &h, b"let")? {
                        return Ok(Bound::Value(found));
                    }
                    if nodes.is(system, &h, b"defn")? || nodes.is(system, &h, b"fn")? {
                        return Ok(Bound::Type(found));
                    }
                    return Ok(Bound::Other);
                }
            }
        }
        inner = below;
        below = p;
        p = pn.parent;
    }
    Ok(Bound::Free)
}

fn bound(
    system: &mut System,
    nodes: &mut Nodes,
    v: u32,
    name: &[u8],
    limit: u32,
) -> Result<u32, Error> {
    let mut found = NO_NODE;
    let mut e = nodes.get(system, v)?.first;
    while e != NO_NODE && e != limit {
        let value = nodes.get(system, e)?.next;
        if value == limit {
            break;
        }
        let (n, _) = crate::lisp::shape::binding_name(system, nodes, e)?;
        if n != NO_NODE {
            let nn = nodes.get(system, n)?;
            if nn.kind == Kind::Symbol && nodes.is(system, &nn, name)? {
                found = value;
            }
        }
        if value == NO_NODE {
            break;
        }
        e = nodes.get(system, value)?.next;
    }
    Ok(found)
}
