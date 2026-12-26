// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::system::system::System;

pub const TEXT: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Short {
    pub bytes: [u8; TEXT],
    pub length: usize,
}

impl Short {
    pub const fn empty() -> Short {
        Short {
            bytes: [0; TEXT],
            length: 0,
        }
    }

    pub fn new(text: &[u8]) -> Option<Short> {
        if text.len() > TEXT {
            return None;
        }
        let mut s = Short::empty();
        s.bytes[..text.len()].copy_from_slice(text);
        s.length = text.len();
        Some(s)
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn push(&mut self, text: &[u8]) -> bool {
        if self.length + text.len() > TEXT {
            return false;
        }
        self.bytes[self.length..self.length + text.len()].copy_from_slice(text);
        self.length += text.len();
        true
    }
}

pub fn get(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Node, Error> {
    nodes.get(system, index)
}

pub fn text(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Short, Error> {
    let node = nodes.get(system, index)?;
    if node.kind == Kind::List || node.text_length as usize > TEXT {
        return Ok(Short::empty());
    }
    let mut s = Short::empty();
    s.length = nodes.text(system, &node, &mut s.bytes)?;
    Ok(s)
}

pub fn same_text(system: &mut System, nodes: &mut Nodes, a: u32, b: u32) -> Result<bool, Error> {
    if a == NO_NODE || b == NO_NODE {
        return Ok(false);
    }
    if a == b {
        return Ok(true);
    }
    let na = nodes.get(system, a)?;
    let nb = nodes.get(system, b)?;
    if na.kind == Kind::List
        || nb.kind == Kind::List
        || na.text_length != nb.text_length
        || na.text_length == 0
    {
        return Ok(false);
    }
    let len = na.text_length;
    let mut off = 0u64;
    let mut ba = [0u8; 64];
    let mut bb = [0u8; 64];
    while off < len {
        let want = if len - off > 64 {
            64
        } else {
            (len - off) as usize
        };
        nodes
            .values
            .copy(system, na.text + off, &mut ba[..want])
            .map_err(Error::Window)?;
        nodes
            .values
            .copy(system, nb.text + off, &mut bb[..want])
            .map_err(Error::Window)?;
        if ba[..want] != bb[..want] {
            return Ok(false);
        }
        off += want as u64;
    }
    Ok(true)
}

pub fn is_symbol(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    word: &[u8],
) -> Result<bool, Error> {
    if index == NO_NODE {
        return Ok(false);
    }
    let node = nodes.get(system, index)?;
    if node.kind != Kind::Symbol {
        return Ok(false);
    }
    nodes.is(system, &node, word)
}

pub fn head(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Short, Error> {
    let node = nodes.get(system, index)?;
    if node.kind != Kind::List || node.bracket != Bracket::Round || node.first == NO_NODE {
        return Ok(Short::empty());
    }
    let first = nodes.get(system, node.first)?;
    if first.kind != Kind::Symbol {
        return Ok(Short::empty());
    }
    text(system, nodes, node.first)
}

pub fn child(system: &mut System, nodes: &mut Nodes, index: u32, n: u32) -> Result<u32, Error> {
    match nodes.child(system, index, n)? {
        Some(c) => Ok(c),
        None => Ok(NO_NODE),
    }
}

pub fn next(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Error> {
    if index == NO_NODE {
        return Ok(NO_NODE);
    }
    Ok(nodes.get(system, index)?.next)
}

pub fn replace(system: &mut System, nodes: &mut Nodes, old: u32, new: u32) -> Result<(), Error> {
    let o = nodes.get(system, old)?;
    let mut n = nodes.get(system, new)?;
    n.parent = o.parent;
    n.next = o.next;
    nodes.set(system, new, &n)?;
    if o.parent == NO_NODE {
        return Ok(());
    }
    let mut parent = nodes.get(system, o.parent)?;
    if parent.first == old {
        parent.first = new;
    } else {
        let mut at = parent.first;
        while at != NO_NODE {
            let mut c = nodes.get(system, at)?;
            if c.next == old {
                c.next = new;
                nodes.set(system, at, &c)?;
                break;
            }
            at = c.next;
        }
    }
    if parent.last == old {
        parent.last = new;
    }
    nodes.set(system, o.parent, &parent)
}

pub fn remove(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<(), Error> {
    let o = nodes.get(system, index)?;
    if o.parent == NO_NODE {
        return Ok(());
    }
    let mut parent = nodes.get(system, o.parent)?;
    let mut previous = NO_NODE;
    if parent.first == index {
        parent.first = o.next;
    } else {
        let mut at = parent.first;
        while at != NO_NODE {
            let mut c = nodes.get(system, at)?;
            if c.next == index {
                c.next = o.next;
                nodes.set(system, at, &c)?;
                previous = at;
                break;
            }
            at = c.next;
        }
    }
    if parent.last == index {
        parent.last = previous;
    }
    parent.children -= 1;
    nodes.set(system, o.parent, &parent)
}

pub fn append(
    system: &mut System,
    nodes: &mut Nodes,
    parent: u32,
    child: u32,
) -> Result<(), Error> {
    let mut c = nodes.get(system, child)?;
    c.parent = parent;
    c.next = NO_NODE;
    nodes.set(system, child, &c)?;
    let mut p = nodes.get(system, parent)?;
    if p.last == NO_NODE {
        p.first = child;
    } else {
        let mut l = nodes.get(system, p.last)?;
        l.next = child;
        nodes.set(system, p.last, &l)?;
    }
    p.last = child;
    p.children += 1;
    nodes.set(system, parent, &p)
}

fn blank(kind: Kind, parent: u32) -> Node {
    let mut n = Node::new(kind, parent, 0, Position::new());
    n.synthetic = true;
    n
}

pub fn symbol(
    system: &mut System,
    nodes: &mut Nodes,
    parent: u32,
    word: &[u8],
) -> Result<u32, Error> {
    let mut n = blank(Kind::Symbol, parent);
    n.text = nodes.add_value(system, word)?;
    n.text_length = word.len() as u64;
    nodes.add(system, &n)
}

pub fn integer(
    system: &mut System,
    nodes: &mut Nodes,
    parent: u32,
    value: i128,
) -> Result<u32, Error> {
    let mut n = blank(Kind::Integer, parent);
    n.negative = value < 0;
    n.value = if value < 0 {
        (-value) as u128
    } else {
        value as u128
    };
    nodes.add(system, &n)
}

pub fn boolean(
    system: &mut System,
    nodes: &mut Nodes,
    parent: u32,
    value: bool,
) -> Result<u32, Error> {
    let mut n = blank(Kind::Boolean, parent);
    n.value = value as u128;
    nodes.add(system, &n)
}

pub fn list(
    system: &mut System,
    nodes: &mut Nodes,
    parent: u32,
    bracket: Bracket,
) -> Result<u32, Error> {
    let mut n = blank(Kind::List, parent);
    n.synthetic = false;
    n.bracket = bracket;
    nodes.add(system, &n)
}

pub fn copy_atom(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    parent: u32,
) -> Result<u32, Error> {
    let mut n = nodes.get(system, index)?;
    n.parent = parent;
    n.first = NO_NODE;
    n.last = NO_NODE;
    n.next = NO_NODE;
    n.children = 0;
    nodes.add(system, &n)
}

pub fn copy(
    system: &mut System,
    from: &mut Nodes,
    index: u32,
    to: &mut Nodes,
    parent: u32,
    rename: &[(Short, Short)],
) -> Result<u32, Error> {
    let n = from.get(system, index)?;
    let mut c = n;
    c.parent = parent;
    c.first = NO_NODE;
    c.last = NO_NODE;
    c.next = NO_NODE;
    c.children = 0;
    let mut renamed = false;
    if n.kind == Kind::Symbol && n.text_length as usize <= TEXT {
        let mut t = [0u8; TEXT];
        let l = from.text(system, &n, &mut t)?;
        let mut i = 0;
        while i < rename.len() {
            if rename[i].0.get() == &t[..l] {
                let w = rename[i].1;
                c.text = to.add_value(system, w.get())?;
                c.text_length = w.length as u64;
                renamed = true;
                break;
            }
            i += 1;
        }
    }
    if !renamed && n.text_length > 0 {
        let mut buffer = [0u8; 256];
        let mut at = 0;
        let mut start = 0;
        while at < n.text_length {
            let want = if n.text_length - at > 256 {
                256
            } else {
                (n.text_length - at) as usize
            };
            let got = match from.values.copy(system, n.text + at, &mut buffer[..want]) {
                Ok(g) => g,
                Err(e) => return Err(Error::Window(e)),
            };
            let s = to.add_value(system, &buffer[..got])?;
            if at == 0 {
                start = s;
            }
            if got == 0 {
                break;
            }
            at += got as u64;
        }
        c.text = start;
    }
    let made = to.add(system, &c)?;
    let mut at = n.first;
    while at != NO_NODE {
        copy(system, from, at, to, made, rename)?;
        at = from.get(system, at)?.next;
    }
    Ok(made)
}

pub fn size(system: &mut System, nodes: &mut Nodes, index: u32, limit: u32) -> Result<u32, Error> {
    let n = nodes.get(system, index)?;
    let mut total = 1;
    let mut at = n.first;
    while at != NO_NODE && total <= limit {
        total += size(system, nodes, at, limit)?;
        at = nodes.get(system, at)?.next;
    }
    Ok(total)
}

pub fn mentions(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    word: &[u8],
) -> Result<bool, Error> {
    let n = nodes.get(system, index)?;
    if n.kind == Kind::Symbol {
        return nodes.is(system, &n, word);
    }
    let mut at = n.first;
    while at != NO_NODE {
        if mentions(system, nodes, at, word)? {
            return Ok(true);
        }
        at = nodes.get(system, at)?.next;
    }
    Ok(false)
}
