// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::access;
use cap_common::lisp::form_stream::FormStream;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_infer::text::{NAME, Name};

use crate::typing::fault::Fault;

pub fn binding_key(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    key: &[u8],
) -> Result<u32, Fault> {
    cap_common::lisp::shape::binding_key(system, nodes, at, key).map_err(lisp)
}

pub fn binding_name(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<(u32, bool), Fault> {
    cap_common::lisp::shape::binding_name(system, nodes, at).map_err(lisp)
}

pub fn bytes(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    out: &mut [u8],
) -> Result<Option<usize>, Fault> {
    let n = get(system, nodes, index)?;
    if n.kind != Kind::Text && n.kind != Kind::Bytes {
        return Ok(None);
    }
    if n.text_length as usize > out.len() {
        return Err(Fault::new(b"R010", b"a string longer than 4096 bytes"));
    }
    match nodes.text(system, &n, out) {
        Ok(k) => Ok(Some(k)),
        Err(e) => Err(lisp(e)),
    }
}

pub fn child(system: &mut System, nodes: &mut Nodes, index: u32, n: u32) -> Result<u32, Fault> {
    access::child(system, nodes, index, n).map_err(lisp)
}

pub fn children(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Fault> {
    access::children(system, nodes, index).map_err(lisp)
}

pub fn enter_form(
    system: &mut System,
    nodes: &mut Nodes,
    form: u32,
    word: &[u8],
) -> Result<Option<FormStream>, Fault> {
    FormStream::enter_form(system, nodes, form, word).map_err(lisp)
}

pub fn enter_list(
    system: &mut System,
    nodes: &mut Nodes,
    form: u32,
) -> Result<Option<FormStream>, Fault> {
    FormStream::enter_list(system, nodes, form).map_err(lisp)
}

pub fn first(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Fault> {
    access::first(system, nodes, index).map_err(lisp)
}

pub fn form_key_is(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    key: &[u8],
    value: &[u8],
) -> Result<bool, Fault> {
    cap_common::lisp::shape::form_key_is(system, nodes, at, key, value).map_err(lisp)
}

pub fn get(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Node, Fault> {
    access::get(system, nodes, index).map_err(lisp)
}

pub fn head(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Option<Name>, Fault> {
    if index == NO_NODE {
        return Ok(None);
    }
    let n = get(system, nodes, index)?;
    if n.kind != Kind::List || n.bracket != Bracket::Round {
        return Ok(None);
    }
    symbol(system, nodes, n.first)
}

pub fn is_head(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    word: &[u8],
) -> Result<bool, Fault> {
    Ok(match head(system, nodes, index)? {
        Some(h) => h.is(word),
        None => false,
    })
}

pub fn is_map(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Fault> {
    access::is_map(system, nodes, index).map_err(lisp)
}

pub fn is_mut_let(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Fault> {
    let mut s = match enter_form(system, nodes, index, b"let")? {
        Some(s) => s,
        None => return Ok(false),
    };
    let v = match s.next_vector(system, nodes).map_err(lisp)? {
        Some(v) => v,
        None => return Ok(false),
    };
    let f = first(system, nodes, v)?;
    Ok(binding_name(system, nodes, f)?.1)
}

pub fn is_vector(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Fault> {
    access::is_vector(system, nodes, index).map_err(lisp)
}

pub fn lisp(e: cap_common::lisp::error::Error) -> Fault {
    Fault::new(e.code().as_bytes(), b"cannot read the LISP")
}

pub fn literal(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Option<i128>, Fault> {
    if index == NO_NODE {
        return Ok(None);
    }
    let n = get(system, nodes, index)?;
    if n.kind != Kind::Integer || n.value > i128::MAX as u128 {
        return Ok(None);
    }
    let v = n.value as i128;
    Ok(Some(if n.negative { -v } else { v }))
}

pub fn lookup(system: &mut System, nodes: &mut Nodes, map: u32, key: &[u8]) -> Result<u32, Fault> {
    access::lookup(system, nodes, map, key).map_err(lisp)
}

pub fn next(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Fault> {
    access::next(system, nodes, index).map_err(lisp)
}

pub fn symbol(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Option<Name>, Fault> {
    if index == NO_NODE {
        return Ok(None);
    }
    let n = get(system, nodes, index)?;
    if n.kind != Kind::Symbol {
        return Ok(None);
    }
    if n.text_length as usize > NAME {
        return Err(Fault::new(b"R010", b"a name longer than 260 bytes"));
    }
    let mut name = Name::new();
    name.length = match nodes.text(system, &n, &mut name.bytes) {
        Ok(k) => k,
        Err(e) => return Err(lisp(e)),
    };
    Ok(Some(name))
}
