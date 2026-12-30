// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::access;
use cap_common::lisp::form_stream::FormStream;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;

use crate::error::{Error, lisp};
use crate::text::{NAME, Name, SHORT_NAME, ShortName, Text};

pub fn binding_name(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<(u32, bool), Error> {
    cap_common::lisp::shape::binding_name(system, nodes, at).map_err(lisp)
}

pub fn canonical(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    out: &mut Text,
) -> Result<(), Error> {
    let n = get(system, nodes, index)?;
    match n.kind {
        Kind::Symbol => {
            let mut b = [0u8; 256];
            let k = match nodes.text(system, &n, &mut b) {
                Ok(k) => k,
                Err(e) => return Err(lisp(e)),
            };
            if k > b.len() {
                out.full = true;
                return Ok(());
            }
            out.put(&b[..k]);
            Ok(())
        }
        Kind::Integer => {
            if n.value > i64::MAX as u128 {
                out.full = true;
                return Ok(());
            }
            let v = n.value as i64;
            out.number(if n.negative { -v } else { v });
            Ok(())
        }
        Kind::List => {
            if let Some(h) = head(system, nodes, index)?
                && h.is(b"the")
            {
                let e = child(system, nodes, index, 2)?;
                if e != NO_NODE {
                    return canonical(system, nodes, e, out);
                }
            }
            out.put(&[n.bracket.open()]);
            let mut stream = FormStream::from_first(n.first);
            let mut first = true;
            while let Some(at) = stream.next_node(system, nodes).map_err(lisp)? {
                if !first {
                    out.put(b" ");
                }
                first = false;
                canonical(system, nodes, at, out)?;
            }
            out.put(&[n.bracket.close()]);
            Ok(())
        }
        _ => {
            out.full = true;
            Ok(())
        }
    }
}

pub fn child(system: &mut System, nodes: &mut Nodes, index: u32, n: u32) -> Result<u32, Error> {
    access::child(system, nodes, index, n).map_err(lisp)
}

pub fn end(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Position, Error> {
    let n = get(system, nodes, index)?;
    let mut p = n.start;
    let mut i = 0;
    while i < n.length {
        let b = match nodes.source_byte(system, n.start.offset + i) {
            Ok(b) => b,
            Err(e) => return Err(lisp(e)),
        };
        p = p.next(b);
        i += 1;
    }
    Ok(p)
}

pub fn get(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Node, Error> {
    access::get(system, nodes, index).map_err(lisp)
}

pub fn head(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Option<Name>, Error> {
    let mut stream = match FormStream::enter_list(system, nodes, index).map_err(lisp)? {
        Some(s) => s,
        None => return Ok(None),
    };
    let first = match stream.next_symbol(system, nodes).map_err(lisp)? {
        Some(f) => f,
        None => return Ok(None),
    };
    symbol(system, nodes, first)
}

pub fn head_length(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<usize, Error> {
    if index == NO_NODE {
        return Ok(0);
    }
    let n = get(system, nodes, index)?;
    if n.kind != Kind::List
        || n.bracket != cap_common::lisp::node::Bracket::Round
        || n.first == NO_NODE
    {
        return Ok(0);
    }
    let h = get(system, nodes, n.first)?;
    if h.kind != Kind::Symbol {
        return Ok(0);
    }
    Ok(h.text_length as usize)
}

pub fn headed(system: &mut System, nodes: &mut Nodes, at: u32, name: &[u8]) -> Result<bool, Error> {
    Ok(match head(system, nodes, at)? {
        Some(h) => h.is(name),
        None => false,
    })
}

pub fn inside(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Position, Error> {
    let n = get(system, nodes, index)?;
    Ok(n.start.next(b'{'))
}

pub fn integer(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Option<i64>, Error> {
    if index == NO_NODE {
        return Ok(None);
    }
    let n = get(system, nodes, index)?;
    if n.kind == Kind::Integer {
        if n.value > i64::MAX as u128 {
            return Ok(None);
        }
        let v = n.value as i64;
        return Ok(Some(if n.negative { -v } else { v }));
    }
    if let Some(h) = head(system, nodes, index)?
        && h.is(b"the")
    {
        let t = child(system, nodes, index, 2)?;
        return integer(system, nodes, t);
    }
    Ok(None)
}

pub fn is_map(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Error> {
    access::is_map(system, nodes, index).map_err(lisp)
}

pub fn is_vector(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Error> {
    access::is_vector(system, nodes, index).map_err(lisp)
}

pub fn lookup(system: &mut System, nodes: &mut Nodes, map: u32, key: &[u8]) -> Result<u32, Error> {
    access::lookup(system, nodes, map, key).map_err(lisp)
}

pub fn next(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Error> {
    access::next(system, nodes, index).map_err(lisp)
}

pub fn short_head(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
) -> Result<Option<ShortName>, Error> {
    let length = head_length(system, nodes, index)?;
    if length == 0 || length > SHORT_NAME {
        return Ok(None);
    }
    let first = get(system, nodes, index)?.first;
    let n = get(system, nodes, first)?;
    let mut name = ShortName::new();
    name.length = match nodes.text(system, &n, &mut name.bytes) {
        Ok(k) => k,
        Err(e) => return Err(lisp(e)),
    };
    Ok(Some(name))
}

pub fn source(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    out: &mut Text,
) -> Result<(), Error> {
    let n = get(system, nodes, index)?;
    if n.synthetic || n.length == 0 {
        return canonical(system, nodes, index, out);
    }
    let mut i = 0;
    while i < n.length {
        let b = match nodes.source_byte(system, n.start.offset + i) {
            Ok(b) => b,
            Err(e) => return Err(lisp(e)),
        };
        out.put(&[b]);
        i += 1;
    }
    Ok(())
}

pub fn span(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Span, Error> {
    let n = get(system, nodes, index)?;
    Ok(Span::new(0, n.start, n.length))
}

pub fn symbol(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Option<Name>, Error> {
    if index == NO_NODE {
        return Ok(None);
    }
    let n = get(system, nodes, index)?;
    if n.kind != Kind::Symbol || n.text_length as usize > NAME {
        return Ok(None);
    }
    let mut name = Name::new();
    name.length = match nodes.text(system, &n, &mut name.bytes) {
        Ok(k) => k,
        Err(e) => return Err(lisp(e)),
    };
    Ok(Some(name))
}
