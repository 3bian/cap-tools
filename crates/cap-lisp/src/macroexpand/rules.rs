// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod rule_macros;

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::Bracket;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::node::Node;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::quote::Quote;
use cap_common::system::system::System;

use crate::macroexpand::macroexpand::Fault;
pub use crate::macroexpand::rules::rule_macros::RuleMacros;
use crate::shape::message::Message;
use crate::shape::shape::NAME_BYTES;
use crate::shape::word::Word;

pub const FRAGMENTS: [&[u8]; 13] = [
    b":expr",
    b":ty",
    b":ident",
    b":pat",
    b":stmt",
    b":block",
    b":item",
    b":tt",
    b":path",
    b":meta",
    b":vis",
    b":lifetime",
    b":literal",
];

pub const REP_NONE: u8 = 0;

pub const REP_OPT: u8 = 3;

pub const REP_PLUS: u8 = 2;

pub const REP_STAR: u8 = 1;

const CLAUSE_REC: usize = 20;
const MAX_BINDINGS: usize = 64;
const MAX_CLAUSES: usize = 32;
const MAX_REP_ITEMS: usize = 64;

struct Bindings {
    names: [Word; MAX_BINDINGS],
    repeated: [bool; MAX_BINDINGS],
    values: [u32; MAX_BINDINGS],
    counts: [usize; MAX_BINDINGS],
    count: usize,
    items: [u32; MAX_BINDINGS * 4],
    item_count: usize,
}

impl Bindings {
    fn bind_many(&mut self, name: &[u8], nodes_list: &[u32]) -> bool {
        if self.count >= MAX_BINDINGS {
            return false;
        }
        if self.item_count + nodes_list.len() > self.items.len() {
            return false;
        }
        let w = match Word::new(name) {
            Some(w) => w,
            None => return false,
        };
        let start = self.item_count;
        let mut i = 0;
        while i < nodes_list.len() {
            self.items[self.item_count] = nodes_list[i];
            self.item_count += 1;
            i += 1;
        }
        self.names[self.count] = w;
        self.repeated[self.count] = true;
        self.values[self.count] = start as u32;
        self.counts[self.count] = nodes_list.len();
        self.count += 1;
        true
    }

    fn bind_one(&mut self, name: &[u8], node: u32) -> bool {
        if self.count >= MAX_BINDINGS {
            return false;
        }
        let w = match Word::new(name) {
            Some(w) => w,
            None => return false,
        };
        self.names[self.count] = w;
        self.repeated[self.count] = false;
        self.values[self.count] = node;
        self.counts[self.count] = 1;
        self.count += 1;
        true
    }

    fn find(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.names[i].get() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn new() -> Bindings {
        Bindings {
            names: [Word::empty(); MAX_BINDINGS],
            repeated: [false; MAX_BINDINGS],
            values: [NO_NODE; MAX_BINDINGS],
            counts: [0; MAX_BINDINGS],
            count: 0,
            items: [NO_NODE; MAX_BINDINGS * 4],
            item_count: 0,
        }
    }
}

fn check_no_smuggled_unsafe(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
) -> Result<Option<Fault>, Error> {
    let n = nodes.get(system, at)?;
    if n.kind == Kind::Symbol && nodes.is(system, &n, b"unsafe")? {
        return Ok(fault(
            b"M004",
            at,
            &[b"a defmacro-rules template cannot introduce `unsafe`"],
        ));
    }
    if n.kind == Kind::List {
        let mut child = n.first;
        while child != NO_NODE {
            if let Some(f) = check_no_smuggled_unsafe(system, nodes, child)? {
                return Ok(Some(f));
            }
            child = nodes.get(system, child)?.next;
        }
    }
    Ok(None)
}

fn clone_subtree(
    system: &mut System,
    nodes: &mut Nodes,
    src: u32,
    parent: u32,
) -> Result<u32, Error> {
    let s = nodes.get(system, src)?;
    let mut copy = s;
    copy.parent = parent;
    copy.next = NO_NODE;
    copy.first = NO_NODE;
    copy.last = NO_NODE;
    copy.children = 0;
    copy.synthetic = true;
    let idx = nodes.add(system, &copy)?;
    if s.kind == Kind::List {
        let mut c = s.first;
        while c != NO_NODE {
            clone_subtree(system, nodes, c, idx)?;
            c = nodes.get(system, c)?.next;
        }
    }
    Ok(idx)
}

fn copy_from_nodes(
    system: &mut System,
    src_nodes: &mut Nodes,
    src: u32,
    dst_nodes: &mut Nodes,
    parent: u32,
) -> Result<u32, Error> {
    let s = src_nodes.get(system, src)?;
    let mut copy = s;
    copy.parent = parent;
    copy.next = NO_NODE;
    copy.first = NO_NODE;
    copy.last = NO_NODE;
    copy.children = 0;
    copy.synthetic = true;
    if s.kind != Kind::List {
        let mut tb = [0u8; 4096];
        let n = src_nodes.text(system, &s, &mut tb)?;
        let capped = if n > tb.len() { tb.len() } else { n };
        copy.text = dst_nodes.add_value(system, &tb[..capped])?;
        copy.text_length = capped as u64;
    }
    let idx = dst_nodes.add(system, &copy)?;
    if s.kind == Kind::List {
        let mut c = s.first;
        while c != NO_NODE {
            copy_from_nodes(system, src_nodes, c, dst_nodes, idx)?;
            c = src_nodes.get(system, c)?.next;
        }
    }
    Ok(idx)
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

fn instantiate_template(
    system: &mut System,
    nodes: &mut Nodes,
    tmpl: u32,
    binds: &Bindings,
    parent: u32,
    expansion_id: u32,
) -> Result<u32, Error> {
    let tn = nodes.get(system, tmpl)?;
    if tn.kind == Kind::Symbol {
        let mut tb = [0u8; NAME_BYTES];
        let tl = nodes.text(system, &tn, &mut tb)?.min(NAME_BYTES);
        if tl > 1
            && tb[0] == b'$'
            && let Some(idx) = binds.find(&tb[..tl])
            && !binds.repeated[idx]
        {
            return clone_subtree(system, nodes, binds.values[idx], parent);
        }
        if tl > 1 && tb[tl - 1] == b'#' {
            let mut renamed = [0u8; NAME_BYTES + 16];
            let mut n = 0usize;
            while n < tl {
                renamed[n] = tb[n];
                n += 1;
            }
            renamed[n] = b'~';
            n += 1;
            let mut num = [0u8; 20];
            let nl = cap_common::text::number::decimal(expansion_id as u64, &mut num);
            let mut k = 0;
            while k < nl && n < renamed.len() {
                renamed[n] = num[k];
                n += 1;
                k += 1;
            }
            return make_symbol(system, nodes, &renamed[..n], parent);
        }
        return clone_subtree(system, nodes, tmpl, parent);
    }
    if tn.kind != Kind::List {
        return clone_subtree(system, nodes, tmpl, parent);
    }
    let list_idx = make_list(system, nodes, tn.bracket, tn.quote, parent)?;
    let mut child = tn.first;
    while child != NO_NODE {
        let cn = nodes.get(system, child)?;
        if cn.kind == Kind::List && cn.first != NO_NODE {
            let h = nodes.get(system, cn.first)?;
            let mut hb = [0u8; NAME_BYTES];
            let hl = if h.kind == Kind::Symbol {
                nodes.text(system, &h, &mut hb)?.min(NAME_BYTES)
            } else {
                0
            };
            if rep_kind(&hb[..hl]) != REP_NONE {
                let mut body = h.next;
                if body != NO_NODE {
                    let bn = nodes.get(system, body)?;
                    if bn.kind == Kind::Symbol {
                        let mut bb = [0u8; NAME_BYTES];
                        let bl = nodes.text(system, &bn, &mut bb)?.min(NAME_BYTES);
                        if let Some(idx) = binds.find(&bb[..bl])
                            && binds.repeated[idx]
                        {
                            let start = binds.values[idx] as usize;
                            let cnt = binds.counts[idx];
                            let mut k = 0usize;
                            while k < cnt {
                                clone_subtree(system, nodes, binds.items[start + k], list_idx)?;
                                k += 1;
                            }
                        }
                    } else {
                        while body != NO_NODE {
                            instantiate_template(
                                system,
                                nodes,
                                body,
                                binds,
                                list_idx,
                                expansion_id,
                            )?;
                            body = nodes.get(system, body)?.next;
                        }
                    }
                }
                child = cn.next;
                continue;
            }
        }
        instantiate_template(system, nodes, child, binds, list_idx, expansion_id)?;
        child = cn.next;
    }
    Ok(list_idx)
}

fn is_capture(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    out: &mut [u8; NAME_BYTES],
) -> Result<usize, Error> {
    let n = nodes.get(system, at)?;
    if n.kind != Kind::List || n.children != 2 || n.first == NO_NODE {
        return Ok(0);
    }
    let h = nodes.get(system, n.first)?;
    if h.kind != Kind::Symbol {
        return Ok(0);
    }
    let hl = nodes.text(system, &h, out)?.min(NAME_BYTES);
    if hl > 1 && out[0] == b'$' && rep_kind(&out[..hl]) == REP_NONE {
        return Ok(hl);
    }
    Ok(0)
}

pub fn is_fragment(word: &[u8]) -> bool {
    let mut i = 0;
    while i < FRAGMENTS.len() {
        if FRAGMENTS[i] == word {
            return true;
        }
        i += 1;
    }
    false
}

fn make_list(
    system: &mut System,
    nodes: &mut Nodes,
    bracket: Bracket,
    quote: Quote,
    parent: u32,
) -> Result<u32, Error> {
    let mut n = Node::new(Kind::List, parent, 0, Position::new());
    n.bracket = bracket;
    n.quote = quote;
    n.synthetic = true;
    nodes.add(system, &n)
}

fn make_symbol(
    system: &mut System,
    nodes: &mut Nodes,
    text: &[u8],
    parent: u32,
) -> Result<u32, Error> {
    let mut n = Node::new(Kind::Symbol, parent, 0, Position::new());
    n.synthetic = true;
    let off = nodes.add_value(system, text)?;
    n.text = off;
    n.text_length = text.len() as u64;
    nodes.add(system, &n)
}

fn match_clause_pattern(
    system: &mut System,
    nodes: &mut Nodes,
    pat: u32,
    args: &[u32],
    binds: &mut Bindings,
) -> Result<bool, Error> {
    let pn = nodes.get(system, pat)?;
    if pn.kind != Kind::List {
        return Ok(false);
    }
    let mut pat_items = [NO_NODE; 64];
    let mut pat_count = 0usize;
    let mut c = pn.first;
    while c != NO_NODE && pat_count < pat_items.len() {
        pat_items[pat_count] = c;
        pat_count += 1;
        c = nodes.get(system, c)?.next;
    }
    match_seq(system, nodes, &pat_items[..pat_count], args, binds)
}

fn match_one(
    system: &mut System,
    nodes: &mut Nodes,
    pat: u32,
    arg: u32,
    binds: &mut Bindings,
) -> Result<bool, Error> {
    let mut cap = [0u8; NAME_BYTES];
    let cap_len = is_capture(system, nodes, pat, &mut cap)?;
    if cap_len > 0 {
        return Ok(binds.bind_one(&cap[..cap_len], arg));
    }
    let pn = nodes.get(system, pat)?;
    let an = nodes.get(system, arg)?;
    if pn.kind != an.kind {
        return Ok(false);
    }
    if pn.kind == Kind::List {
        let mut pc = [NO_NODE; 64];
        let mut p_len = 0usize;
        let mut c = pn.first;
        while c != NO_NODE && p_len < pc.len() {
            pc[p_len] = c;
            p_len += 1;
            c = nodes.get(system, c)?.next;
        }
        let mut ac = [NO_NODE; 64];
        let mut a_len = 0usize;
        let mut c = an.first;
        while c != NO_NODE && a_len < ac.len() {
            ac[a_len] = c;
            a_len += 1;
            c = nodes.get(system, c)?.next;
        }
        return match_seq(system, nodes, &pc[..p_len], &ac[..a_len], binds);
    }
    let mut pt = [0u8; NAME_BYTES];
    let mut at = [0u8; NAME_BYTES];
    let pl = nodes.text(system, &pn, &mut pt)?.min(NAME_BYTES);
    let al = nodes.text(system, &an, &mut at)?.min(NAME_BYTES);
    Ok(pt[..pl] == at[..al])
}

fn match_seq(
    system: &mut System,
    nodes: &mut Nodes,
    pats: &[u32],
    args: &[u32],
    binds: &mut Bindings,
) -> Result<bool, Error> {
    let mut pi = 0usize;
    let mut ai = 0usize;
    while pi < pats.len() {
        let p = pats[pi];
        let pn = nodes.get(system, p)?;
        if pn.kind == Kind::List && pn.first != NO_NODE {
            let h = nodes.get(system, pn.first)?;
            let mut hb = [0u8; NAME_BYTES];
            let hl = if h.kind == Kind::Symbol {
                nodes.text(system, &h, &mut hb)?.min(NAME_BYTES)
            } else {
                0
            };
            let rk = rep_kind(&hb[..hl]);
            if rk != REP_NONE {
                let inner = h.next;
                let mut cap = [0u8; NAME_BYTES];
                let cap_len = if inner != NO_NODE {
                    is_capture(system, nodes, inner, &mut cap)?
                } else {
                    0
                };
                let rest_pats = pats.len() - (pi + 1);
                let take_end = if args.len() >= rest_pats {
                    args.len() - rest_pats
                } else {
                    return Ok(false);
                };
                if take_end < ai {
                    return Ok(false);
                }
                let matched = take_end - ai;
                if rk == REP_PLUS && matched == 0 {
                    return Ok(false);
                }
                if rk == REP_OPT && matched > 1 {
                    return Ok(false);
                }
                if cap_len > 0 {
                    let mut slice = [NO_NODE; MAX_REP_ITEMS];
                    let mut k = 0usize;
                    while k < matched && k < MAX_REP_ITEMS {
                        slice[k] = args[ai + k];
                        k += 1;
                    }
                    if !binds.bind_many(&cap[..cap_len], &slice[..k]) {
                        return Ok(false);
                    }
                }
                ai = take_end;
                pi += 1;
                continue;
            }
        }
        if ai >= args.len() {
            return Ok(false);
        }
        if !match_one(system, nodes, p, args[ai], binds)? {
            return Ok(false);
        }
        pi += 1;
        ai += 1;
    }
    Ok(ai == args.len())
}

fn parse_snippet(
    system: &mut System,
    directory: &[u8],
    bytes: &[u8],
    nodes: &mut Nodes,
) -> Result<u32, Error> {
    let mut reader = cap_common::lisp::builtin::Builtin::open(system, directory, bytes)?;
    let mut tmp = Nodes::new(system, directory, 2)?;
    let ok = reader.run(system, &mut tmp)?;
    reader.input.finish();
    system.close(reader.input.source());
    let root = if ok && tmp.length() > 0 {
        copy_from_nodes(system, &mut tmp, 0, nodes, NO_NODE)?
    } else {
        NO_NODE
    };
    tmp.finish(system);
    Ok(root)
}

fn rep_kind(word: &[u8]) -> u8 {
    if word == b"$*" {
        REP_STAR
    } else if word == b"$+" {
        REP_PLUS
    } else if word == b"$?" {
        REP_OPT
    } else {
        REP_NONE
    }
}

fn serialize_node(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    out: &mut [u8],
    pos: usize,
) -> Result<usize, Error> {
    let n = nodes.get(system, at)?;
    let mut p = pos;
    if n.kind == Kind::List {
        let (open, close) = match n.bracket {
            Bracket::Square => (b'[', b']'),
            Bracket::Curly => (b'{', b'}'),
            Bracket::Round => (b'(', b')'),
        };
        if p < out.len() {
            out[p] = open;
            p += 1;
        }
        let mut c = n.first;
        let mut first = true;
        while c != NO_NODE {
            if !first && p < out.len() {
                out[p] = b' ';
                p += 1;
            }
            first = false;
            p = serialize_node(system, nodes, c, out, p)?;
            c = nodes.get(system, c)?.next;
        }
        if p < out.len() {
            out[p] = close;
            p += 1;
        }
        return Ok(p);
    }
    if n.kind == Kind::Integer {
        if n.negative && p < out.len() {
            out[p] = b'-';
            p += 1;
        }
        let mut num = [0u8; 40];
        let nl = cap_common::text::number::decimal_wide(n.value, &mut num);
        let mut k = 0;
        while k < nl && p < out.len() {
            out[p] = num[k];
            p += 1;
            k += 1;
        }
        return Ok(p);
    }
    if n.kind == Kind::Boolean {
        let word: &[u8] = if n.value != 0 { b"true" } else { b"false" };
        let mut k = 0;
        while k < word.len() && p < out.len() {
            out[p] = word[k];
            p += 1;
            k += 1;
        }
        return Ok(p);
    }
    let mut tb = [0u8; 256];
    let tl = nodes.text(system, &n, &mut tb)?.min(256);
    if n.kind == Kind::Text {
        if p < out.len() {
            out[p] = b'"';
            p += 1;
        }
        let mut k = 0;
        while k < tl && p < out.len() {
            out[p] = tb[k];
            p += 1;
            k += 1;
        }
        if p < out.len() {
            out[p] = b'"';
            p += 1;
        }
    } else {
        let mut k = 0;
        while k < tl && p < out.len() {
            out[p] = tb[k];
            p += 1;
            k += 1;
        }
    }
    Ok(p)
}

fn validate_pattern(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
) -> Result<Option<Fault>, Error> {
    let n = nodes.get(system, at)?;
    if n.kind != Kind::List {
        return Ok(None);
    }
    if n.first == NO_NODE {
        return Ok(None);
    }
    let h = nodes.get(system, n.first)?;
    let mut hb = [0u8; NAME_BYTES];
    let hl = if h.kind == Kind::Symbol {
        nodes.text(system, &h, &mut hb)?.min(NAME_BYTES)
    } else {
        0
    };
    let head = &hb[..hl];
    if hl > 1 && head[0] == b'$' && head != b"$*" && head != b"$+" && head != b"$?" {
        if n.children != 2 {
            return Ok(fault(
                b"M002",
                at,
                &[b"a fragment capture is ($name :fragment)"],
            ));
        }
        let frag = nodes.get(system, h.next)?;
        let mut fb = [0u8; NAME_BYTES];
        let fl = nodes.text(system, &frag, &mut fb)?.min(NAME_BYTES);
        if !is_fragment(&fb[..fl]) {
            return Ok(fault(
                b"M002",
                h.next,
                &[b"unknown macro_rules fragment specifier `", &fb[..fl], b"`"],
            ));
        }
        return Ok(None);
    }
    let mut child = n.first;
    while child != NO_NODE {
        if let Some(f) = validate_pattern(system, nodes, child)? {
            return Ok(Some(f));
        }
        child = nodes.get(system, child)?.next;
    }
    Ok(None)
}

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
}
