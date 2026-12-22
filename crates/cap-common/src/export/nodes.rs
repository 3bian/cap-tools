// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::language::Language;
use crate::lisp::access::{child, lookup, next};
use crate::lisp::error::Error;
use crate::lisp::kind::Kind;
use crate::lisp::node::NO_NODE;
use crate::lisp::nodes::Nodes;
use crate::lisp::shape;
use crate::system::system::System;

pub fn def_head(system: &mut System, nodes: &mut Nodes, root: u32) -> Result<&'static [u8], Error> {
    if shape::is_const_def(system, nodes, root)? {
        Ok(b"defconst")
    } else {
        Ok(b"defglobal")
    }
}

pub fn origin(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
) -> Result<Option<(Language, u32)>, Error> {
    let o = shape::form_key(system, nodes, at, b":origin")?;
    let from = lookup(system, nodes, o, b":from")?;
    let form = lookup(system, nodes, o, b":form")?;
    if from == NO_NODE || form == NO_NODE {
        return Ok(None);
    }
    let f = nodes.get(system, from)?;
    let mut word = [0u8; 8];
    let l = nodes.text(system, &f, &mut word)?;
    if f.kind != Kind::Symbol || l > word.len() || l < 2 || word[0] != b':' {
        return Ok(None);
    }
    match crate::export::lower::language(&word[1..l]) {
        Some(language) if nodes.get(system, form)?.kind == Kind::Symbol => {
            Ok(Some((language, form)))
        }
        _ => Ok(None),
    }
}

pub fn origin_span(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
) -> Result<Option<(u64, u64)>, Error> {
    let o = shape::form_key(system, nodes, at, b":origin")?;
    let v = lookup(system, nodes, o, b":at")?;
    if v == NO_NODE || !shape::is_vector(&nodes.get(system, v)?) {
        return Ok(None);
    }
    let s = child(system, nodes, v, 0)?;
    let e = if s == NO_NODE {
        NO_NODE
    } else {
        next(system, nodes, s)?
    };
    match (integer(system, nodes, s)?, integer(system, nodes, e)?) {
        (Some(s), Some(e)) => Ok(Some((s as u64, e as u64))),
        _ => Ok(None),
    }
}

pub fn integer(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<Option<u128>, Error> {
    if at == NO_NODE {
        return Ok(None);
    }
    let mut v = at;
    let n = nodes.get(system, at)?;
    if n.kind == Kind::List {
        if n.first == NO_NODE {
            return Ok(None);
        }
        let h = nodes.get(system, n.first)?;
        let t = child(system, nodes, at, 1)?;
        v = next(system, nodes, t)?;
        if !nodes.is(system, &h, b"the")? || v == NO_NODE || next(system, nodes, v)? != NO_NODE {
            return Ok(None);
        }
    }
    let x = nodes.get(system, v)?;
    if x.kind != Kind::Integer || x.negative {
        return Ok(None);
    }
    Ok(Some(x.value))
}
