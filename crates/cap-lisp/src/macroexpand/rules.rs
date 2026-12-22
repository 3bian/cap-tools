// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::quote::Quote;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::text::names::Names;
use cap_common::window::arena::{Arena, BytePool};

use crate::macroexpand::macroexpand::Fault;
use crate::shape::message::Message;
use crate::shape::shape::{self, NAME_BYTES};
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

pub const REP_NONE: u8 = 0;
pub const REP_STAR: u8 = 1;
pub const REP_PLUS: u8 = 2;
pub const REP_OPT: u8 = 3;

const MAX_CLAUSES: usize = 32;
const MAX_BINDINGS: usize = 64;
const MAX_REP_ITEMS: usize = 64;

const CLAUSE_REC: usize = 20;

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
}

pub struct RuleMacros {
    names: Names,
    clauses: Option<Arena>,
    pool: Option<BytePool>,
    directory: [u8; 1024],
    directory_length: usize,
    expansions: u32,
}

impl RuleMacros {
    pub fn new(system: &mut System, directory: &[u8]) -> Result<RuleMacros, Error> {
        let mut dir = [0u8; 1024];
        let n = if directory.len() > 1024 {
            1024
        } else {
            directory.len()
        };
        dir[..n].copy_from_slice(&directory[..n]);
        Ok(RuleMacros {
            names: Names::new(system, directory, 2).map_err(window)?,
            clauses: Arena::new(CLAUSE_REC, 16),
            pool: BytePool::new(8192),
            directory: dir,
            directory_length: n,
            expansions: 0,
        })
    }

    pub fn finish(&mut self, system: &mut System) {
        self.names.finish(system);
        if let Some(mut a) = self.clauses {
            a.free();
            self.clauses = None;
        }
        if let Some(mut p) = self.pool {
            p.free();
            self.pool = None;
        }
    }

    pub fn is_rule_macro(&mut self, system: &mut System, word: &[u8]) -> Result<bool, Error> {
        Ok(self.names.find(system, word).map_err(window)?.is_some())
    }

    pub fn define(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        form: u32,
    ) -> Result<Option<Fault>, Error> {
        let root = nodes.get(system, form)?;
        let head = nodes.get(system, root.first)?;
        let name_at = head.next;
        if name_at == NO_NODE {
            return Ok(fault(b"M002", form, &[b"defmacro-rules needs a name"]));
        }
        let name_node = nodes.get(system, name_at)?;
        let mut name_buf = [0u8; NAME_BYTES];
        let name_len = nodes
            .text(system, &name_node, &mut name_buf)?
            .min(NAME_BYTES);

        let mut clauses_at = name_node.next;
        if clauses_at != NO_NODE {
            let maybe_attrs = nodes.get(system, clauses_at)?;
            if shape::is_map(&maybe_attrs) {
                clauses_at = maybe_attrs.next;
            }
        }
        if clauses_at == NO_NODE {
            return Ok(fault(
                b"M002",
                form,
                &[b"defmacro-rules needs a vector of [pattern template] clauses"],
            ));
        }
        let clauses_node = nodes.get(system, clauses_at)?;
        if !shape::is_vector(&clauses_node) || clauses_node.children == 0 {
            return Ok(fault(
                b"M002",
                clauses_at,
                &[b"defmacro-rules clauses must be a non-empty vector [[pattern template] ...]"],
            ));
        }

        let mut count = 0usize;
        let mut at = clauses_node.first;
        while at != NO_NODE {
            if count >= MAX_CLAUSES {
                return Ok(fault(
                    b"M002",
                    at,
                    &[b"defmacro-rules allows at most 32 clauses"],
                ));
            }
            let cl = nodes.get(system, at)?;
            if !shape::is_vector(&cl) || cl.children != 2 {
                return Ok(fault(
                    b"M002",
                    at,
                    &[b"each defmacro-rules clause must be [pattern template]"],
                ));
            }
            let pat = cl.first;
            let tmpl = nodes.get(system, pat)?.next;
            if let Some(f) = validate_pattern(system, nodes, pat)? {
                return Ok(Some(f));
            }
            if let Some(f) = check_no_smuggled_unsafe(system, nodes, tmpl)? {
                return Ok(Some(f));
            }
            count += 1;
            at = cl.next;
        }

        let dir = self.directory;
        let macro_id = self
            .names
            .add(system, &dir[..self.directory_length], &name_buf[..name_len])
            .map_err(window)?
            .index();

        let mut at = clauses_node.first;
        while at != NO_NODE {
            let cl = nodes.get(system, at)?;
            let pat = cl.first;
            let tmpl = nodes.get(system, pat)?.next;
            let mut pat_bytes = [0u8; 4096];
            let pat_len = serialize_node(system, nodes, pat, &mut pat_bytes, 0)?;
            let mut tmpl_bytes = [0u8; 4096];
            let tmpl_len = serialize_node(system, nodes, tmpl, &mut tmpl_bytes, 0)?;
            if let (Some(mut pool), Some(mut arena)) = (self.pool, self.clauses) {
                let po = match pool.append(&pat_bytes[..pat_len]) {
                    Some(o) => o as u32,
                    None => return Ok(fault(b"R010", at, &[b"defmacro-rules pool exhausted"])),
                };
                let to = match pool.append(&tmpl_bytes[..tmpl_len]) {
                    Some(o) => o as u32,
                    None => return Ok(fault(b"R010", at, &[b"defmacro-rules pool exhausted"])),
                };
                let mut rec = [0u8; CLAUSE_REC];
                Field::put32(&mut rec, 0, macro_id);
                Field::put32(&mut rec, 4, po);
                Field::put32(&mut rec, 8, pat_len as u32);
                Field::put32(&mut rec, 12, to);
                Field::put32(&mut rec, 16, tmpl_len as u32);
                if arena.push(&rec).is_none() {
                    return Ok(fault(b"R010", at, &[b"defmacro-rules arena exhausted"]));
                }
                self.pool = Some(pool);
                self.clauses = Some(arena);
            }
            at = cl.next;
        }
        Ok(None)
    }

    pub fn expand(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        call: u32,
        name: &[u8],
    ) -> Result<Option<Fault>, Error> {
        let macro_id = match self.names.find(system, name).map_err(window)? {
            Some(id) => id.index(),
            None => return Ok(None),
        };
        let arena = match self.clauses {
            Some(a) => a,
            None => return Ok(None),
        };
        let pool = match self.pool {
            Some(p) => p,
            None => return Ok(None),
        };

        let call_node = nodes.get(system, call)?;
        let mut args = [NO_NODE; 64];
        let mut arg_count = 0usize;
        let mut at = nodes.get(system, call_node.first)?.next;
        while at != NO_NODE && arg_count < args.len() {
            args[arg_count] = at;
            arg_count += 1;
            at = nodes.get(system, at)?.next;
        }

        let mut i = 0usize;
        while i < arena.length() {
            let mut rec = [0u8; CLAUSE_REC];
            if !arena.get(i, &mut rec) {
                break;
            }
            if Field::get32(&rec, 0) != macro_id {
                i += 1;
                continue;
            }
            let pat_off = Field::get32(&rec, 4) as usize;
            let pat_len = Field::get32(&rec, 8) as usize;
            let tmpl_off = Field::get32(&rec, 12) as usize;
            let tmpl_len = Field::get32(&rec, 16) as usize;
            let mut pat_buf = [0u8; 4096];
            let mut tmpl_buf = [0u8; 4096];
            let pl = pool.read(pat_off, pat_len, &mut pat_buf);
            let tl = pool.read(tmpl_off, tmpl_len, &mut tmpl_buf);

            let dir = self.directory;
            let pat_root =
                parse_snippet(system, &dir[..self.directory_length], &pat_buf[..pl], nodes)?;
            let mut binds = Bindings::new();
            if pat_root != NO_NODE
                && match_clause_pattern(system, nodes, pat_root, &args[..arg_count], &mut binds)?
            {
                self.expansions += 1;
                let tmpl_root = parse_snippet(
                    system,
                    &dir[..self.directory_length],
                    &tmpl_buf[..tl],
                    nodes,
                )?;
                if tmpl_root == NO_NODE {
                    return Ok(fault(b"M002", call, &[b"bad defmacro-rules template"]));
                }
                let built = instantiate_template(
                    system,
                    nodes,
                    tmpl_root,
                    &binds,
                    NO_NODE,
                    self.expansions,
                )?;
                let built_node = nodes.get(system, built)?;
                let mut moved = call_node;
                moved.kind = built_node.kind;
                moved.bracket = built_node.bracket;
                moved.quote = built_node.quote;
                moved.negative = built_node.negative;
                moved.synthetic = true;
                moved.first = built_node.first;
                moved.last = built_node.last;
                moved.children = built_node.children;
                moved.start = built_node.start;
                moved.length = built_node.length;
                moved.text = built_node.text;
                moved.text_length = built_node.text_length;
                moved.value = built_node.value;
                moved.id = built_node.id;
                nodes.set(system, call, &moved)?;
                let mut child = built_node.first;
                while child != NO_NODE {
                    let mut c = nodes.get(system, child)?;
                    c.parent = call;
                    nodes.set(system, child, &c)?;
                    child = c.next;
                }
                return Ok(None);
            }
            i += 1;
        }
        Ok(fault(
            b"M001",
            call,
            &[b"no defmacro-rules clause matches `", name, b"`"],
        ))
    }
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
