// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::text::words::one_of;

use crate::analyze::analyze::{Check, text};
use crate::shape::shape::NAME_BYTES;

use super::fills::{bare, head, is_name};

const BELOW: u8 = 1;

const DEPTH: usize = 16;

const GONE: u8 = 3;

const NOTHING: u8 = 0;

const OPAQUE: [&[u8]; 12] = [
    b"switch",
    b"case",
    b"default",
    b"fallthrough",
    b"tagbody",
    b"go",
    b"go-indirect",
    b"label-address",
    b"return-address",
    b"if-some",
    b"?",
    b"subslice",
];

const PLACES: [&[u8]; 18] = [
    b"addr-of",
    b"borrow",
    b"borrow-mut",
    b"move",
    b"forget",
    b"copy",
    b"reset!",
    b"reset-vals!",
    b"swap!",
    b"swap-vals!",
    b"compare-and-set!",
    b"compare-and-set-vals!",
    b"vreset!",
    b"vswap!",
    b"copy-bytes",
    b"copy-caps",
    b"cap-free",
    b"asm",
];

const UP_TO: u8 = 2;

struct Prefix {
    b: [u8; NAME_BYTES],
    b_length: usize,
    k: [u8; NAME_BYTES],
    k_length: usize,
    live: bool,
    bound: u32,
    failed: bool,
    frames: [(u8, u8); DEPTH],
    depth: usize,
}

impl Check {
    fn assigns(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: &Prefix,
        index: u32,
    ) -> Result<bool, Error> {
        let n = nodes.get(system, index)?;
        if n.kind != Kind::List {
            return Ok(false);
        }
        let mut h = [0u8; NAME_BYTES];
        let l = head(system, nodes, index, &mut h)?;
        if &h[..l] == b"set!" && n.first != NO_NODE {
            let target = nodes.get(system, n.first)?.next;
            if is_name(system, nodes, target, p.k())? {
                return Ok(true);
            }
        }
        let mut at = n.first;
        while at != NO_NODE {
            if self.assigns(system, nodes, p, at)? {
                return Ok(true);
            }
            at = nodes.get(system, at)?.next;
        }
        Ok(false)
    }

    fn counter(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: &mut Prefix,
        index: u32,
    ) -> Result<bool, Error> {
        let n = nodes.get(system, index)?;
        if n.kind != Kind::List {
            return Ok(false);
        }
        let mut h = [0u8; NAME_BYTES];
        let l = head(system, nodes, index, &mut h)?;
        if &h[..l] == b"set!" && n.children == 3 {
            let target = nodes.get(system, n.first)?.next;
            if let Some(k) = self.indexes_b(system, nodes, p, target)? {
                let kn = nodes.get(system, k)?;
                if kn.kind == Kind::Symbol {
                    p.k_length = text(system, nodes, &kn, &mut p.k)?.min(NAME_BYTES);
                    return Ok(true);
                }
            }
        }
        let mut at = n.first;
        while at != NO_NODE {
            if self.counter(system, nodes, p, at)? {
                return Ok(true);
            }
            at = nodes.get(system, at)?.next;
        }
        Ok(false)
    }

    fn indexes_b(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: &Prefix,
        index: u32,
    ) -> Result<Option<u32>, Error> {
        let mut h = [0u8; NAME_BYTES];
        let l = head(system, nodes, index, &mut h)?;
        let n = nodes.get(system, index)?;
        if &h[..l] != b"index" || n.children != 3 {
            return Ok(None);
        }
        let base = nodes.get(system, n.first)?.next;
        if is_name(system, nodes, base, p.b())? {
            Ok(Some(n.last))
        } else {
            Ok(None)
        }
    }

    fn prefix_bind(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: &mut Prefix,
        at: u32,
        value: u32,
        s: u8,
    ) -> Result<u8, Error> {
        let mut s = self.prefix_walk(system, nodes, p, value, s)?;
        if is_name(system, nodes, at, p.b())? {
            p.failed = true;
        }
        if is_name(system, nodes, at, p.k())? {
            p.bound += 1;
            p.live = true;
            if s != GONE {
                s = if self.amount(system, nodes, value)? == Some(0) {
                    BELOW
                } else {
                    NOTHING
                };
            }
        }
        Ok(s)
    }

    fn prefix_loop(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: &mut Prefix,
        index: u32,
        test: bool,
        entry: u8,
    ) -> Result<u8, Error> {
        if entry == GONE {
            return Ok(GONE);
        }
        if p.depth == DEPTH {
            p.failed = true;
            return Ok(NOTHING);
        }
        let n = nodes.get(system, index)?;
        let first = nodes.get(system, n.first)?.next;
        let mut top = entry;
        let mut rounds = 0;
        loop {
            p.frames[p.depth] = (GONE, GONE);
            p.depth += 1;
            let mut s = top;
            let mut exit = GONE;
            let mut at = first;
            if test && at != NO_NODE {
                s = self.prefix_walk(system, nodes, p, at, s)?;
                exit = s;
                at = nodes.get(system, at)?.next;
            }
            s = self.prefix_walk_from(system, nodes, p, at, s)?;
            p.depth -= 1;
            let (out, back) = p.frames[p.depth];
            let next = meet(entry, meet(s, back));
            rounds += 1;
            if next == top {
                return Ok(meet(exit, out));
            }
            if rounds > 8 {
                p.failed = true;
                return Ok(NOTHING);
            }
            top = next;
        }
    }

    pub(super) fn prefix_proof(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        binding: u32,
        name: &[u8],
    ) -> Result<bool, Error> {
        let mut p = Prefix {
            b: [0; NAME_BYTES],
            b_length: name.len().min(NAME_BYTES),
            k: [0; NAME_BYTES],
            k_length: 0,
            live: false,
            bound: 0,
            failed: false,
            frames: [(GONE, GONE); DEPTH],
            depth: 0,
        };
        p.b[..p.b_length].copy_from_slice(&name[..p.b_length]);
        let value = nodes.get(system, binding)?.next;
        let after = nodes.get(system, value)?.next;
        let vector = nodes.get(system, binding)?.parent;
        let body = nodes.get(system, vector)?.next;
        let mut found = false;
        let mut at = after;
        while at != NO_NODE && !found {
            found = self.counter(system, nodes, &mut p, at)?;
            at = nodes.get(system, at)?.next;
        }
        let mut at = body;
        while at != NO_NODE && !found {
            found = self.counter(system, nodes, &mut p, at)?;
            at = nodes.get(system, at)?.next;
        }
        if !found {
            return Ok(false);
        }
        let mut s = NOTHING;
        let mut at = after;
        while at != NO_NODE {
            let v = nodes.get(system, at)?.next;
            if v == NO_NODE {
                break;
            }
            s = self.prefix_bind(system, nodes, &mut p, at, v, s)?;
            at = nodes.get(system, v)?.next;
        }
        let mut at = body;
        while at != NO_NODE {
            s = self.prefix_walk(system, nodes, &mut p, at, s)?;
            at = nodes.get(system, at)?.next;
        }
        Ok(!p.failed && p.bound == 1)
    }

    fn prefix_set(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: &mut Prefix,
        target: u32,
        value: u32,
        s: u8,
    ) -> Result<u8, Error> {
        if is_name(system, nodes, target, p.k())? {
            let s = self.prefix_walk(system, nodes, p, value, s)?;
            if s == GONE || !p.live {
                return Ok(s);
            }
            return self.step(system, nodes, p, value, s);
        }
        if let Some(j) = self.indexes_b(system, nodes, p, target)? {
            let s = self.prefix_walk(system, nodes, p, j, s)?;
            if self.assigns(system, nodes, p, value)? {
                p.failed = true;
            }
            let s = self.prefix_walk(system, nodes, p, value, s)?;
            if s != GONE && p.live && is_name(system, nodes, j, p.k())? && s == BELOW {
                return Ok(UP_TO);
            }
            return Ok(s);
        }
        let s = self.prefix_walk(system, nodes, p, target, s)?;
        self.prefix_walk(system, nodes, p, value, s)
    }

    fn prefix_walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: &mut Prefix,
        index: u32,
        s: u8,
    ) -> Result<u8, Error> {
        if p.failed {
            return Ok(NOTHING);
        }
        let n = nodes.get(system, index)?;
        if n.kind == Kind::Symbol {
            if is_name(system, nodes, index, p.b())? {
                p.failed = true;
            }
            return Ok(s);
        }
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(s);
        }
        let mut hw = [0u8; NAME_BYTES];
        let hl = head(system, nodes, index, &mut hw)?;
        let h = &hw[..hl];
        let first = nodes.get(system, n.first)?.next;
        match h {
            b"loc" => return Ok(s),
            b"if" => {
                if first == NO_NODE {
                    return Ok(s);
                }
                let s = self.prefix_walk(system, nodes, p, first, s)?;
                let then = nodes.get(system, first)?.next;
                if then == NO_NODE {
                    return Ok(s);
                }
                let a = self.prefix_walk(system, nodes, p, then, s)?;
                let other = nodes.get(system, then)?.next;
                let b = if other == NO_NODE {
                    s
                } else {
                    self.prefix_walk(system, nodes, p, other, s)?
                };
                return Ok(meet(a, b));
            }
            b"while" | b"loop" => {
                return self.prefix_loop(system, nodes, p, index, h == b"while", s);
            }
            b"break" | b"continue" => {
                let s = self.prefix_walk_from(system, nodes, p, first, s)?;
                if p.depth > 0 && s != GONE {
                    let f = &mut p.frames[p.depth - 1];
                    if h == b"break" {
                        f.0 = meet(f.0, s);
                    } else {
                        f.1 = meet(f.1, s);
                    }
                }
                return Ok(GONE);
            }
            b"return" | b"unreachable" | b"trap" => {
                self.prefix_walk_from(system, nodes, p, first, s)?;
                return Ok(GONE);
            }
            b"let" => {
                if first == NO_NODE {
                    return Ok(s);
                }
                let v = nodes.get(system, first)?;
                let mut s = s;
                let mut binds_k = false;
                if crate::shape::shape::is_vector(&v) {
                    let mut at = v.first;
                    while at != NO_NODE {
                        let value = nodes.get(system, at)?.next;
                        if value == NO_NODE {
                            break;
                        }
                        let (name, _) = crate::shape::shape::binding_name(system, nodes, at)?;
                        binds_k |= is_name(system, nodes, name, p.k())?;
                        s = self.prefix_bind(system, nodes, p, name, value, s)?;
                        at = nodes.get(system, value)?.next;
                    }
                }
                s = self.prefix_walk_from(system, nodes, p, v.next, s)?;
                if binds_k {
                    p.live = false;
                    if s != GONE {
                        s = NOTHING;
                    }
                }
                return Ok(s);
            }
            b"set!" if n.children == 3 => {
                return self.prefix_set(system, nodes, p, first, n.last, s);
            }
            b"subslice" if n.children == 4 && is_name(system, nodes, first, p.b())? => {
                let zero = nodes.get(system, first)?.next;
                let end = n.last;
                let s = self.prefix_walk(system, nodes, p, zero, s)?;
                let s = self.prefix_walk(system, nodes, p, end, s)?;
                let end = bare(system, nodes, end)?;
                let shown = p.live
                    && s >= BELOW
                    && self.amount(system, nodes, zero)? == Some(0)
                    && is_name(system, nodes, end, p.k())?;
                if s != GONE && !shown {
                    p.failed = true;
                }
                return Ok(s);
            }
            b"index" if n.children == 3 && is_name(system, nodes, first, p.b())? => {
                let j = n.last;
                let s = self.prefix_walk(system, nodes, p, j, s)?;
                if s != GONE && !self.read_shown(system, nodes, p, j, s)? {
                    p.failed = true;
                }
                return Ok(s);
            }
            _ => {}
        }
        if one_of(h, &PLACES)
            && (mentions(system, nodes, index, p.b(), false)?
                || mentions(system, nodes, index, p.k(), false)?)
        {
            p.failed = true;
            return Ok(s);
        }
        if one_of(h, &OPAQUE) {
            if mentions(system, nodes, index, p.b(), true)?
                || mentions(system, nodes, index, p.k(), false)?
            {
                p.failed = true;
            }
            return Ok(s);
        }
        self.prefix_walk_from(system, nodes, p, first, s)
    }

    fn prefix_walk_from(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: &mut Prefix,
        mut at: u32,
        mut s: u8,
    ) -> Result<u8, Error> {
        while at != NO_NODE {
            s = self.prefix_walk(system, nodes, p, at, s)?;
            at = nodes.get(system, at)?.next;
        }
        Ok(s)
    }

    fn read_shown(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: &Prefix,
        j: u32,
        s: u8,
    ) -> Result<bool, Error> {
        if !p.live {
            return Ok(false);
        }
        let mut v = bare(system, nodes, j)?;
        let mut hw = [0u8; NAME_BYTES];
        loop {
            let hl = head(system, nodes, v, &mut hw)?;
            if &hw[..hl] != b"begin" {
                break;
            }
            let n = nodes.get(system, v)?;
            if n.last == NO_NODE || n.children < 2 {
                return Ok(false);
            }
            v = bare(system, nodes, n.last)?;
        }
        if is_name(system, nodes, v, p.k())? {
            return Ok(s == UP_TO);
        }
        let hl = head(system, nodes, v, &mut hw)?;
        let n = nodes.get(system, v)?;
        if (&hw[..hl] == b"sub" || &hw[..hl] == b"sub.trap") && n.children == 3 {
            let x = nodes.get(system, n.first)?.next;
            if is_name(system, nodes, x, p.k())? {
                return Ok(match self.amount(system, nodes, n.last)? {
                    Some(c) => c >= 1 && s >= BELOW,
                    None => false,
                });
            }
        }
        Ok(false)
    }

    fn step(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        p: &mut Prefix,
        value: u32,
        s: u8,
    ) -> Result<u8, Error> {
        if self.amount(system, nodes, value)? == Some(0) {
            return Ok(BELOW);
        }
        let v = bare(system, nodes, value)?;
        let mut hw = [0u8; NAME_BYTES];
        let hl = head(system, nodes, v, &mut hw)?;
        let h = &hw[..hl];
        let n = nodes.get(system, v)?;
        if n.kind != Kind::List || n.children != 3 {
            return Ok(NOTHING);
        }
        let x = nodes.get(system, n.first)?.next;
        let y = n.last;
        if h == b"add" || h.starts_with(b"add.") {
            let one = (is_name(system, nodes, x, p.k())?
                && self.amount(system, nodes, y)? == Some(1))
                || (is_name(system, nodes, y, p.k())? && self.amount(system, nodes, x)? == Some(1));
            return Ok(if one && s == UP_TO { BELOW } else { NOTHING });
        }
        if (h == b"sub" || h == b"sub.trap") && is_name(system, nodes, x, p.k())? {
            return Ok(match self.amount(system, nodes, y)? {
                Some(c) if c >= 1 && s >= BELOW => UP_TO,
                _ => NOTHING,
            });
        }
        Ok(NOTHING)
    }
}

impl Prefix {
    fn b(&self) -> &[u8] {
        &self.b[..self.b_length]
    }

    fn k(&self) -> &[u8] {
        &self.k[..self.k_length]
    }
}

fn meet(a: u8, b: u8) -> u8 {
    if a < b { a } else { b }
}

fn mentions(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    name: &[u8],
    jumps: bool,
) -> Result<bool, Error> {
    let n = nodes.get(system, index)?;
    if n.kind == Kind::Symbol {
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &n, &mut t)?;
        return Ok(&t[..l] == name
            || (jumps && (&t[..l] == b"break" || &t[..l] == b"continue" || &t[..l] == b"go")));
    }
    if n.kind != Kind::List {
        return Ok(false);
    }
    let mut at = n.first;
    while at != NO_NODE {
        if mentions(system, nodes, at, name, jumps)? {
            return Ok(true);
        }
        at = nodes.get(system, at)?.next;
    }
    Ok(false)
}
