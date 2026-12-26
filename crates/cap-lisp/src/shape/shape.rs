// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

pub use cap_common::lisp::shape::{
    binding_key, binding_name, fault, get, is_const_def, is_map, is_vector, normalise_def,
};

pub fn binding_ghost(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<(u32, bool), Error> {
    if at == NO_NODE {
        return Ok((at, false));
    }
    let w = nodes.get(system, at)?;
    if w.kind == Kind::List
        && w.quote == cap_common::lisp::quote::Quote::Meta
        && w.children == 3
    {
        let meta_at = nodes.get(system, w.first)?.next;
        let meta = nodes.get(system, meta_at)?;
        if meta.kind == Kind::Symbol && nodes.is(system, &meta, b":ghost")? {
            return Ok((meta.next, true));
        }
        if is_map(&meta)
            && let Some(v) = get(system, nodes, meta_at, b":ghost")?
        {
            let vn = nodes.get(system, v)?;
            if nodes.is(system, &vn, b"true")? {
                return Ok((meta.next, true));
            }
        }
    }
    Ok((at, false))
}

pub fn binding_name_any(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
) -> Result<(u32, bool, bool), Error> {
    let (inner, ghost) = binding_ghost(system, nodes, at)?;
    if ghost {
        let mut mutable = false;
        let w = nodes.get(system, at)?;
        let meta_at = nodes.get(system, w.first)?.next;
        let meta = nodes.get(system, meta_at)?;
        if is_map(&meta)
            && let Some(v) = get(system, nodes, meta_at, b":mut")?
        {
            let vn = nodes.get(system, v)?;
            mutable = nodes.is(system, &vn, b"true")?;
        }
        return Ok((inner, mutable, true));
    }
    let (name_at, mutable) = binding_name(system, nodes, at)?;
    Ok((name_at, mutable, false))
}

pub fn attrs_position(head: &[u8]) -> Option<u32> {
    match head {
        b"ns" | b"declare" | b"defn" | b"record" | b"union" | b"enum" | b"variant" | b"def"
        | b"extern" | b"defmacro" | b"defalias" | b"namespace" | b"template" | b"declare-type"
        | b"trait" | b"vtable" | b"rtti-info" | b"defmacro-rules" | b"asm-section" => Some(2),
        b"asm-global" | b"asm-text" | b"impl" => Some(1),
        b"mmio-import" => Some(3),
        b"using" | b"using-namespace" | b"using-enum" => Some(2),
        b"namespace-alias" => Some(3),
        _ => None,
    }
}

pub fn insert_map(
    system: &mut System,
    nodes: &mut Nodes,
    parent: u32,
    after: u32,
) -> Result<u32, Error> {
    let p = nodes.get(system, parent)?;
    let at = if after == NO_NODE {
        p.start
    } else {
        nodes.get(system, after)?.start
    };
    let mut map = Node::new(Kind::List, NO_NODE, 0, at);
    map.bracket = Bracket::Curly;
    map.synthetic = true;
    let index = nodes.add(system, &map)?;
    let mut map = nodes.get(system, index)?;
    map.parent = parent;
    let mut p = nodes.get(system, parent)?;
    if after == NO_NODE {
        map.next = p.first;
        p.first = index;
        if p.last == NO_NODE {
            p.last = index;
        }
    } else {
        let mut a = nodes.get(system, after)?;
        map.next = a.next;
        a.next = index;
        nodes.set(system, after, &a)?;
        if p.last == after {
            p.last = index;
        }
    }
    p.children += 1;
    nodes.set(system, parent, &p)?;
    nodes.set(system, index, &map)?;
    Ok(index)
}

fn nth(system: &mut System, nodes: &mut Nodes, index: u32, n: u32) -> Result<u32, Error> {
    match nodes.child(system, index, n)? {
        Some(c) => Ok(c),
        None => Ok(NO_NODE),
    }
}

pub fn normalise(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    head: &[u8],
) -> Result<(), Error> {
    let k = match attrs_position(head) {
        Some(k) => k,
        None => return Ok(()),
    };
    if head == b"def" {
        normalise_def(system, nodes, root)?;
        if nodes.get(system, root)?.value & 1 != 0 {
            return Ok(());
        }
    }
    let before = nth(system, nodes, root, k - 1)?;
    if before == NO_NODE {
        return Ok(());
    }
    let here = nodes.get(system, before)?.next;
    let present = here != NO_NODE && is_map(&nodes.get(system, here)?);
    if !present {
        insert_map(system, nodes, root, before)?;
    }
    if head == b"record" {
        let fields = nth(system, nodes, root, 3)?;
        if fields != NO_NODE && is_vector(&nodes.get(system, fields)?) {
            fill_field_maps(system, nodes, fields)?;
        }
    }
    Ok(())
}

fn fill_field_maps(system: &mut System, nodes: &mut Nodes, fields: u32) -> Result<(), Error> {
    let mut at = nodes.get(system, fields)?.first;
    while at != NO_NODE {
        let name = nodes.get(system, at)?;
        if name.next == NO_NODE {
            return Ok(());
        }
        let ty = name.next;
        let after = nodes.get(system, ty)?.next;
        if after != NO_NODE && is_map(&nodes.get(system, after)?) {
            at = nodes.get(system, after)?.next;
        } else {
            insert_map(system, nodes, fields, ty)?;
            at = after;
        }
    }
    Ok(())
}

pub fn next_pair(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Error> {
    let second = nodes.get(system, index)?.next;
    if second == NO_NODE {
        return Ok(NO_NODE);
    }
    Ok(nodes.get(system, second)?.next)
}

pub fn next_field(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Error> {
    let ty = nodes.get(system, index)?.next;
    if ty == NO_NODE {
        return Ok(NO_NODE);
    }
    let after = nodes.get(system, ty)?.next;
    if after == NO_NODE {
        return Ok(NO_NODE);
    }
    if is_map(&nodes.get(system, after)?) {
        return Ok(nodes.get(system, after)?.next);
    }
    Ok(after)
}

pub fn pairs(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Error> {
    Ok(nodes.get(system, index)?.children / 2)
}

pub fn is_keyword(
    system: &mut System,
    nodes: &mut Nodes,
    node: &Node,
    word: &[u8],
) -> Result<bool, Error> {
    if node.kind != Kind::Symbol || node.text_length as usize != word.len() + 1 {
        return Ok(false);
    }
    let mut t = [0u8; NAME_BYTES];
    let n = nodes.text(system, node, &mut t)?;
    Ok(n == word.len() + 1 && t[0] == b':' && &t[1..n] == word)
}

pub fn is_extern_def(system: &mut System, nodes: &mut Nodes, root: u32) -> Result<bool, Error> {
    if is_const_def(system, nodes, root)? {
        return Ok(false);
    }
    let r = nodes.get(system, root)?;
    if r.first == NO_NODE {
        return Ok(false);
    }
    let name = nodes.get(system, r.first)?.next;
    if name == NO_NODE {
        return Ok(false);
    }
    let attrs = nodes.get(system, name)?.next;
    if attrs == NO_NODE || !is_map(&nodes.get(system, attrs)?) {
        return Ok(false);
    }
    let mut t = [0u8; NAME_BYTES];
    Ok(match attr_text(system, nodes, attrs, b":extern", &mut t)? {
        Some(4) => &t[..4] == b"true",
        _ => false,
    })
}

pub fn attr_text(
    system: &mut System,
    nodes: &mut Nodes,
    attrs: u32,
    key: &[u8],
    out: &mut [u8; NAME_BYTES],
) -> Result<Option<usize>, Error> {
    let v = match get(system, nodes, attrs, key)? {
        Some(v) => v,
        None => return Ok(None),
    };
    let node = nodes.get(system, v)?;
    let mut t = [0u8; NAME_BYTES];
    let n = nodes.text(system, &node, &mut t)?;
    let n = if n > NAME_BYTES { NAME_BYTES } else { n };
    let from = if node.kind == Kind::Symbol && n > 0 && t[0] == b':' {
        1
    } else {
        0
    };
    out[..n - from].copy_from_slice(&t[from..n]);
    Ok(Some(n - from))
}

pub fn add_entry(
    system: &mut System,
    nodes: &mut Nodes,
    map: u32,
    key: &[u8],
    value: u64,
) -> Result<(), Error> {
    let at = nodes.get(system, map)?.start;
    let mut k = Node::new(Kind::Symbol, map, 0, at);
    k.text = nodes.add_value(system, key)?;
    k.text_length = key.len() as u64;
    nodes.add(system, &k)?;
    let mut v = Node::new(Kind::Integer, map, 0, at);
    v.value = value as u128;
    nodes.add(system, &v)?;
    Ok(())
}

pub fn asm_parts(system: &mut System, nodes: &mut Nodes, head: u32) -> Result<(u32, u32), Error> {
    let first = nodes.get(system, head)?.next;
    if first == NO_NODE {
        return Ok((NO_NODE, NO_NODE));
    }
    let f = nodes.get(system, first)?;
    let (attrs, operands) = if is_map(&f) {
        (first, f.next)
    } else {
        (NO_NODE, first)
    };
    if operands == NO_NODE || !is_vector(&nodes.get(system, operands)?) {
        return Ok((attrs, NO_NODE));
    }
    Ok((attrs, operands))
}

pub fn import_parts(
    system: &mut System,
    nodes: &mut Nodes,
    name: u32,
) -> Result<(u32, u32), Error> {
    let after = nodes.get(system, name)?.next;
    if after == NO_NODE {
        return Ok((NO_NODE, NO_NODE));
    }
    let n = nodes.get(system, after)?;
    if is_keyword(system, nodes, &n, b"as")? && n.next != NO_NODE {
        let alias = n.next;
        return Ok((nodes.get(system, alias)?.next, alias));
    }
    Ok((after, NO_NODE))
}

pub const NAME: u64 = 260;
pub const NAME_BYTES: usize = NAME as usize;

pub const NESTING: u32 = 512;

pub fn too_deep(system: &mut System, nodes: &mut Nodes) -> Result<Option<u32>, Error> {
    let mut at = 0u32;
    let mut depth = 0u32;
    loop {
        let n = nodes.get(system, at)?;
        if n.kind == Kind::List && n.first != NO_NODE {
            depth += 1;
            if depth > NESTING {
                return Ok(Some(at));
            }
            at = n.first;
            continue;
        }
        loop {
            if at == 0 {
                return Ok(None);
            }
            let n = nodes.get(system, at)?;
            if n.next != NO_NODE {
                at = n.next;
                break;
            }
            at = n.parent;
            depth -= 1;
        }
    }
}

pub fn refuse_long_names(
    system: &mut System,
    nodes: &mut Nodes,
    report: &mut crate::report::Report,
) -> Result<bool, Error> {
    let mut refused = false;
    let mut i = 0;
    while i < nodes.length() {
        let n = nodes.get(system, i)?;
        if n.kind == Kind::Symbol && n.text_length > NAME {
            report.error(system, nodes, b"R010", i, b"a name longer than 260 bytes");
            refused = true;
        }
        i += 1;
    }
    if let Some(at) = too_deep(system, nodes)? {
        report.error(
            system,
            nodes,
            b"R010",
            at,
            b"lists nested deeper than 512 levels",
        );
        refused = true;
    }
    Ok(refused)
}
