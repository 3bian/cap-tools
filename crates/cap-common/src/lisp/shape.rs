// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;

use super::error::Error;
use super::kind::Kind;
use super::node::{Bracket, NO_NODE, Node};
use super::nodes::Nodes;
use super::quote::Quote;

pub fn is_map(node: &Node) -> bool {
    node.kind == Kind::List && node.bracket == Bracket::Curly
}

pub fn is_vector(node: &Node) -> bool {
    node.kind == Kind::List && node.bracket == Bracket::Square
}

pub fn get(
    system: &mut System,
    nodes: &mut Nodes,
    map: u32,
    key: &[u8],
) -> Result<Option<u32>, Error> {
    let m = nodes.get(system, map)?;
    if !is_map(&m) {
        return Ok(None);
    }
    let mut at = m.first;
    let mut text = [0u8; 64];
    while at != NO_NODE {
        let k = nodes.get(system, at)?;
        if k.next == NO_NODE {
            return Ok(None);
        }
        if k.kind == Kind::Symbol && k.text_length as usize == key.len() {
            let n = nodes.text(system, &k, &mut text)?;
            if &text[..n] == key {
                return Ok(Some(k.next));
            }
        }
        at = nodes.get(system, k.next)?.next;
    }
    Ok(None)
}

pub fn is_private(system: &mut System, nodes: &mut Nodes, attrs: u32) -> Result<bool, Error> {
    if attrs == NO_NODE {
        return Ok(false);
    }
    match get(system, nodes, attrs, b":private")? {
        Some(v) => {
            let n = nodes.get(system, v)?;
            nodes.is(system, &n, b"true")
        }
        None => Ok(false),
    }
}

pub fn fault(system: &mut System, nodes: &mut Nodes, map: u32) -> Result<Option<u32>, Error> {
    let m = nodes.get(system, map)?;
    let mut at = m.first;
    let mut text = [0u8; 64];
    let mut other = [0u8; 64];
    while at != NO_NODE {
        let k = nodes.get(system, at)?;
        if k.next == NO_NODE || k.kind != Kind::Symbol {
            return Ok(Some(at));
        }
        let n = nodes.text(system, &k, &mut text)?;
        let mut before = m.first;
        while before != at {
            let b = nodes.get(system, before)?;
            if b.kind == k.kind && b.text_length == k.text_length {
                let o = nodes.text(system, &b, &mut other)?;
                if o == n && other[..o] == text[..n] {
                    return Ok(Some(at));
                }
            }
            before = nodes.get(system, b.next)?.next;
        }
        at = nodes.get(system, k.next)?.next;
    }
    Ok(None)
}

#[derive(Clone, Copy)]
pub struct Attribute {
    pub key: [u8; 32],
    pub key_length: usize,
    pub first: u32,
    pub count: u32,
    pub node: u32,
}

impl Attribute {
    pub fn key(&self) -> &[u8] {
        &self.key[..self.key_length]
    }
}

#[derive(Clone, Copy)]
pub struct Attributes {
    at: u32,
    key: u32,
}

impl Attributes {
    pub fn new(at: u32) -> Attributes {
        Attributes { at, key: NO_NODE }
    }

    pub fn next(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<Attribute>, Error> {
        loop {
            if self.key != NO_NODE {
                let k = nodes.get(system, self.key)?;
                let mut a = Attribute {
                    key: [0; 32],
                    key_length: 0,
                    first: NO_NODE,
                    count: 0,
                    node: self.key,
                };
                if k.next == NO_NODE {
                    self.key = NO_NODE;
                    return Ok(Some(a));
                }
                let v = nodes.get(system, k.next)?;
                self.key = v.next;
                if k.kind == Kind::Symbol && k.text_length as usize <= a.key.len() {
                    a.key_length = nodes.text(system, &k, &mut a.key)?;
                }
                a.node = k.next;
                if is_vector(&v) {
                    a.first = v.first;
                    a.count = v.children;
                } else if v.kind != Kind::Boolean {
                    a.first = k.next;
                    a.count = 1;
                }
                return Ok(Some(a));
            }
            if self.at == NO_NODE {
                return Ok(None);
            }
            let n = nodes.get(system, self.at)?;
            let here = self.at;
            self.at = n.next;
            if is_map(&n) {
                self.key = n.first;
                continue;
            }
            return Ok(Some(Attribute {
                key: [0; 32],
                key_length: 0,
                first: NO_NODE,
                count: 0,
                node: here,
            }));
        }
    }
}

fn is_constant(system: &mut System, nodes: &mut Nodes, m: &Node) -> Result<bool, Error> {
    if m.kind == Kind::Symbol {
        return nodes.is(system, m, b":const");
    }
    if !is_map(m) {
        return Ok(false);
    }
    let mut at = m.first;
    while at != NO_NODE {
        let k = nodes.get(system, at)?;
        if k.next == NO_NODE {
            break;
        }
        let v = nodes.get(system, k.next)?;
        if nodes.is(system, &k, b":const")? && nodes.is(system, &v, b"true")? {
            return Ok(true);
        }
        at = v.next;
    }
    Ok(false)
}

pub fn normalise_def(system: &mut System, nodes: &mut Nodes, root: u32) -> Result<(), Error> {
    let mut r = nodes.get(system, root)?;
    if r.kind != Kind::List || r.value != 0 || r.first == NO_NODE {
        return Ok(());
    }
    let mut head = nodes.get(system, r.first)?;
    let w_at = head.next;
    if w_at == NO_NODE {
        return Ok(());
    }
    let w = nodes.get(system, w_at)?;
    if w.kind != Kind::List || w.quote != Quote::Meta || w.children != 3 {
        return Ok(());
    }
    let meta_at = nodes.get(system, w.first)?.next;
    let mut meta = nodes.get(system, meta_at)?;
    let name_at = meta.next;
    let mut name = nodes.get(system, name_at)?;
    let constant = is_constant(system, nodes, &meta)?;
    name.parent = root;
    name.next = w.next;
    head.next = name_at;
    let mut last = if r.last == w_at { name_at } else { r.last };
    let mut extra = 0;
    if !constant {
        let attrs_at = if is_map(&meta) {
            meta.parent = root;
            meta.next = w.next;
            nodes.set(system, meta_at, &meta)?;
            meta_at
        } else if meta.kind == Kind::Symbol {
            let mut map = Node::new(Kind::List, NO_NODE, 0, meta.start);
            map.bracket = Bracket::Curly;
            map.synthetic = true;
            let map_at = nodes.add(system, &map)?;
            let mut key = meta;
            key.parent = map_at;
            key.next = NO_NODE;
            key.synthetic = true;
            let key_at = nodes.add(system, &key)?;
            let mut yes = Node::new(Kind::Boolean, map_at, 0, meta.start);
            yes.synthetic = true;
            yes.value = 1;
            yes.text = nodes.add_value(system, b"true")?;
            yes.text_length = 4;
            let yes_at = nodes.add(system, &yes)?;
            let mut key = nodes.get(system, key_at)?;
            key.next = yes_at;
            nodes.set(system, key_at, &key)?;
            let mut map = nodes.get(system, map_at)?;
            map.parent = root;
            map.next = w.next;
            nodes.set(system, map_at, &map)?;
            map_at
        } else {
            NO_NODE
        };
        if attrs_at == NO_NODE {
            return Ok(());
        }
        name.next = attrs_at;
        if r.last == w_at {
            last = attrs_at;
        }
        extra = 1;
    }
    nodes.set(system, name_at, &name)?;
    nodes.set(system, r.first, &head)?;
    r.last = last;
    r.children += extra;
    r.value = ((w_at as u128 + 1) << 1) | constant as u128;
    nodes.set(system, root, &r)?;
    Ok(())
}

pub fn is_const_def(system: &mut System, nodes: &mut Nodes, root: u32) -> Result<bool, Error> {
    normalise_def(system, nodes, root)?;
    Ok(nodes.get(system, root)?.value & 1 != 0)
}

pub fn binding_name(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<(u32, bool), Error> {
    let meta_at = binding_meta(system, nodes, at)?;
    if meta_at == NO_NODE {
        return Ok((at, false));
    }
    let meta = nodes.get(system, meta_at)?;
    if meta.kind == Kind::Symbol {
        return Ok((meta.next, true));
    }
    let mutable = match get(system, nodes, meta_at, b":mut")? {
        Some(v) => {
            let n = nodes.get(system, v)?;
            nodes.is(system, &n, b"true")?
        }
        None => false,
    };
    Ok((meta.next, mutable))
}

pub fn binding_meta(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<u32, Error> {
    if at == NO_NODE {
        return Ok(NO_NODE);
    }
    let w = nodes.get(system, at)?;
    if w.kind != Kind::List || w.quote != Quote::Meta || w.children != 3 {
        return Ok(NO_NODE);
    }
    let meta_at = nodes.get(system, w.first)?.next;
    let meta = nodes.get(system, meta_at)?;
    if meta.kind == Kind::Symbol {
        return Ok(if nodes.is(system, &meta, b":mut")? {
            meta_at
        } else {
            NO_NODE
        });
    }
    if !meta_keys_kept(system, nodes, meta_at, true)? {
        return Ok(NO_NODE);
    }
    Ok(meta_at)
}

pub fn meta_keys_kept(
    system: &mut System,
    nodes: &mut Nodes,
    meta_at: u32,
    binding: bool,
) -> Result<bool, Error> {
    let meta = nodes.get(system, meta_at)?;
    if !is_map(&meta) || fault(system, nodes, meta_at)?.is_some() {
        return Ok(false);
    }
    let mut k = meta.first;
    let mut text = [0u8; 64];
    while k != NO_NODE {
        let key = nodes.get(system, k)?;
        let v = nodes.get(system, key.next)?;
        let n = nodes.text(system, &key, &mut text)?;
        let word = &text[..n];
        if binding && (word == b":mut" || word == b":restrict") {
            if !nodes.is(system, &v, b"true")? && !nodes.is(system, &v, b"false")? {
                return Ok(false);
            }
        } else if !binding && word == b":origin" {
            if !is_origin(system, nodes, key.next)? {
                return Ok(false);
            }
        } else if key.kind != Kind::Symbol
            || word.len() < 2
            || word[0] != b':'
            || !has_slash(&word[1..])
        {
            return Ok(false);
        }
        k = v.next;
    }
    Ok(true)
}

fn is_origin(system: &mut System, nodes: &mut Nodes, map_at: u32) -> Result<bool, Error> {
    let map = nodes.get(system, map_at)?;
    if !is_map(&map) || map.children != 4 {
        return Ok(false);
    }
    let mut k = map.first;
    while k != NO_NODE {
        let key = nodes.get(system, k)?;
        let v = nodes.get(system, key.next)?;
        if key.kind != Kind::Symbol || v.kind != Kind::Symbol {
            return Ok(false);
        }
        if !nodes.is(system, &key, b":from")? && !nodes.is(system, &key, b":form")? {
            return Ok(false);
        }
        k = v.next;
    }
    Ok(true)
}

pub const FORM_META: u128 = 1 << 127;

pub fn form_meta_wrapper(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<u32, Error> {
    if at == NO_NODE {
        return Ok(NO_NODE);
    }
    let w = nodes.get(system, at)?;
    if w.kind != Kind::List || w.quote != Quote::Meta || w.children != 3 {
        return Ok(NO_NODE);
    }
    let meta_at = nodes.get(system, w.first)?.next;
    let meta = nodes.get(system, meta_at)?;
    let form = nodes.get(system, meta.next)?;
    if !is_map(&meta) || form.kind != Kind::List || form.bracket != Bracket::Round {
        return Ok(NO_NODE);
    }
    Ok(meta_at)
}

pub fn form_inner(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<u32, Error> {
    let meta = form_meta_wrapper(system, nodes, at)?;
    if meta == NO_NODE {
        return Ok(at);
    }
    Ok(nodes.get(system, meta)?.next)
}

pub fn fold_form_meta(system: &mut System, nodes: &mut Nodes, w_at: u32) -> Result<u32, Error> {
    let w = nodes.get(system, w_at)?;
    if w.parent == NO_NODE {
        return Ok(w_at);
    }
    let meta_at = nodes.get(system, w.first)?.next;
    let form_at = nodes.get(system, meta_at)?.next;
    let mut parent = nodes.get(system, w.parent)?;
    if parent.first == w_at {
        parent.first = form_at;
    } else {
        let mut at = parent.first;
        while at != NO_NODE {
            let mut n = nodes.get(system, at)?;
            if n.next == w_at {
                n.next = form_at;
                nodes.set(system, at, &n)?;
                break;
            }
            at = n.next;
        }
    }
    if parent.last == w_at {
        parent.last = form_at;
    }
    nodes.set(system, w.parent, &parent)?;
    let mut form = nodes.get(system, form_at)?;
    form.parent = w.parent;
    form.next = w.next;
    form.value = FORM_META | (w_at as u128 + 1);
    nodes.set(system, form_at, &form)?;
    Ok(form_at)
}

pub fn form_meta(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<u32, Error> {
    if at == NO_NODE {
        return Ok(NO_NODE);
    }
    let n = nodes.get(system, at)?;
    if n.kind == Kind::List && n.value & FORM_META != 0 {
        let w_at = ((n.value & !FORM_META) - 1) as u32;
        let w = nodes.get(system, w_at)?;
        return Ok(nodes.get(system, w.first)?.next);
    }
    form_meta_wrapper(system, nodes, at)
}

pub fn form_key(system: &mut System, nodes: &mut Nodes, at: u32, key: &[u8]) -> Result<u32, Error> {
    let meta = form_meta(system, nodes, at)?;
    if meta == NO_NODE {
        return Ok(NO_NODE);
    }
    Ok(match get(system, nodes, meta, key)? {
        Some(v) => v,
        None => NO_NODE,
    })
}

pub fn form_key_is(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    key: &[u8],
    value: &[u8],
) -> Result<bool, Error> {
    let v = form_key(system, nodes, at, key)?;
    if v == NO_NODE {
        return Ok(false);
    }
    let n = nodes.get(system, v)?;
    nodes.is(system, &n, value)
}

pub fn binding_key(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    key: &[u8],
) -> Result<u32, Error> {
    let meta = binding_meta(system, nodes, at)?;
    if meta == NO_NODE {
        return Ok(NO_NODE);
    }
    Ok(match get(system, nodes, meta, key)? {
        Some(v) => v,
        None => NO_NODE,
    })
}

fn has_slash(word: &[u8]) -> bool {
    let mut i = 1;
    while i + 1 < word.len() {
        if word[i] == b'/' {
            return true;
        }
        i += 1;
    }
    false
}
