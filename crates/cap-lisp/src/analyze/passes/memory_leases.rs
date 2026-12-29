// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::analyze::analyze::{Check, text};
use crate::shape::shape::NAME_BYTES;
use crate::types::info::UNKNOWN;

use super::{DEREF, HOLDER, NONE, READ, SUBSET, USE, WRITE};

impl Check {
    pub(super) fn flow_access(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        h: &[u8],
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        let a = nodes.get(system, node.first)?.next;
        if a == NO_NODE {
            return Ok(NONE);
        }
        let (mut place, mut ty) = self.flow_place(system, nodes, a)?;
        if self.wrapped(system, ty)?.is_none() && self.shape(system, ty)?.is_some() {
            place.push(DEREF);
            ty = self.types.info(system, ty)?.element;
        }
        if self.shape(system, ty)?.is_some() {
            ty = self.types.info(system, ty)?.element;
        } else {
            ty = UNKNOWN;
        }
        let swap = h == b"swap!" || h == b"swap-vals!" || h == b"vswap!";
        let mut stored = NONE;
        let mut at = nodes.get(system, a)?.next;
        if swap && at != NO_NODE {
            at = nodes.get(system, at)?.next;
        }
        while at != NO_NODE {
            let next = nodes.get(system, at)?.next;
            let v = self.flow(system, nodes, at)?;
            if next == NO_NODE && !swap {
                stored = v;
            } else if v != NONE {
                self.leases.emit(system, USE, v, 0, at)?;
            }
            at = next;
        }
        let pid = self.leases.add_place(system, &place)?;
        if h != b"reset!" && h != b"vreset!" {
            self.leases.emit(system, READ, pid, 0, index)?;
        }
        if h[0] == b'v' {
            self.through_read(system, &place, ty, index)?;
        }
        if (h == b"vreset!" || h == b"reset!")
            && place.root != NONE
            && !place.through_deref()
            && place.length == 0
        {
            self.leases
                .emit(system, super::ASSIGN, place.root, 0, index)?;
        }
        self.leases.emit(system, WRITE, pid, 0, index)?;
        if stored != NONE && place.root != NONE {
            let flags = self.leases.local_flags(system, place.root)?;
            if flags & HOLDER != 0 {
                self.leases
                    .emit(system, SUBSET, stored, place.root, index)?;
            }
        }
        Ok(NONE)
    }

    pub(super) fn flow_go_indirect(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        let e = nodes.get(system, node.first)?.next;
        if e == NO_NODE {
            return Ok(NONE);
        }
        let v = self.flow(system, nodes, e)?;
        if v != NONE {
            self.leases.emit(system, USE, v, 0, e)?;
        }
        let from = self.leases.current;
        let mut i = self.leases.tag_count;
        while i > 0 {
            i -= 1;
            let (word, point, mark) = self.leases.tags[i];
            let mut w = [0u8; NAME_BYTES];
            let wl = self.leases.name_of(system, word, &mut w)?;
            if self.takes_address(system, nodes, 0, &w[..wl], 0)? {
                self.leases.current = from;
                self.leases.kill_scope(system, mark, index)?;
                let c = self.leases.current;
                self.leases.edge(system, c, point)?;
            }
        }
        self.leases.current = NONE;
        Ok(NONE)
    }

    fn takes_address(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        name: &[u8],
        depth: usize,
    ) -> Result<bool, Error> {
        let n = nodes.get(system, at)?;
        if n.kind != Kind::List || n.first == NO_NODE || depth == 64 {
            return Ok(false);
        }
        let head = nodes.get(system, n.first)?;
        if head.kind == Kind::Symbol
            && nodes.is(system, &head, b"label-address")?
            && head.next != NO_NODE
        {
            let tag = nodes.get(system, head.next)?;
            let mut t = [0u8; NAME_BYTES];
            let l = text(system, nodes, &tag, &mut t)?;
            return Ok(&t[..l] == name);
        }
        let mut c = n.first;
        while c != NO_NODE {
            if self.takes_address(system, nodes, c, name, depth + 1)? {
                return Ok(true);
            }
            c = nodes.get(system, c)?.next;
        }
        Ok(false)
    }
}
