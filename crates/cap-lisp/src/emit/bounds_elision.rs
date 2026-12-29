// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Automatic IR-level static stack-bounds elision (`OPT-019` / `SPEC-OPT-03`,
//! `CheriBoundAllocas` parity with Mon CHERI / PoisonCap initialization-safety guard).
//!
//! For each pure-capability function, inspects local `let` bindings and parameters
//! directly over canonical CAP LISP `Nodes` to determine whether hardware bounds-setting
//! (`ybndsrw` / `csetboundsimm`) on stack-slot accesses can be safely elided:
//!
//! A local slot is eligible for static bounds elision iff ALL four conditions hold:
//! 1. Non-escaping (`!escapes`): never passed to `addr-of`, `borrow`, `borrow-mut`,
//!    `subslice`, `cast.ptr`, `pointer-add`, `pointer-sub`, or `asm`, and never shadowed.
//! 2. No dynamic indexing (`!dynamic_index`): every `(index slot k)` uses a
//!    compile-time non-negative integer constant `k`.
//! 3. Not subobject-narrowed (`!subobject_safe_field_addr`): never used as the root
//!    of a field address (`addr-of`/`borrow`/`borrow-mut` over `(field ...)`).
//! 4. Entry-block dominance initialization-safety guard
//!    (`!write_before_read || entry_block_dominates_init`): uninitialized locals
//!    (`(uninit)` / conditional-branch bindings) MUST retain hardware stack bounds
//!    so an uninitialized write-before-read path cannot leak stack provenance.

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::shape::shape::NAME_BYTES;
use crate::types::types::text;

const MAX_DEPTH: u32 = 128;
const MAX_SLOTS: usize = 64;

pub(crate) struct BoundsElision {
    names: [[u8; NAME_BYTES]; MAX_SLOTS],
    lengths: [usize; MAX_SLOTS],
    records: [SlotElision; MAX_SLOTS],
    count: usize,
    give_up: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct SlotElision {
    pub escapes: bool,
    pub dynamic_index: bool,
    pub subobject_safe_field_addr: bool,
    pub write_before_read: bool,
    pub entry_block_dominates_init: bool,
    pub bound_count: u8,
}

impl BoundsElision {
    pub(crate) fn can_elide(&self, name: &[u8]) -> bool {
        if self.give_up {
            return false;
        }
        match self.find(name) {
            Some(i) => self.records[i].can_elide(),
            None => false,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.count = 0;
        self.give_up = false;
    }

    fn ensure(&mut self, name: &[u8]) -> Option<usize> {
        if let Some(i) = self.find(name) {
            return Some(i);
        }
        if self.count == MAX_SLOTS || name.is_empty() || name.len() > NAME_BYTES {
            self.give_up = true;
            return None;
        }
        let idx = self.count;
        self.names[idx][..name.len()].copy_from_slice(name);
        self.lengths[idx] = name.len();
        self.records[idx] = SlotElision::empty();
        self.count += 1;
        Some(idx)
    }

    fn find(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if &self.names[i][..self.lengths[i]] == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn mark_root_dynamic_index(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
    ) -> Result<(), Error> {
        let mut name = [0u8; NAME_BYTES];
        let nl = root_symbol(system, nodes, at, &mut name)?;
        if nl > 0
            && let Some(i) = self.find(&name[..nl])
        {
            self.records[i].dynamic_index = true;
        }
        Ok(())
    }

    fn mark_root_escape(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        subobject_field: bool,
    ) -> Result<(), Error> {
        let mut name = [0u8; NAME_BYTES];
        let nl = root_symbol(system, nodes, at, &mut name)?;
        if nl > 0
            && let Some(i) = self.find(&name[..nl])
        {
            self.records[i].escapes = true;
            if subobject_field {
                self.records[i].subobject_safe_field_addr = true;
            }
        }
        Ok(())
    }

    /// Returns `true` when hardware stack bounds MUST NOT be elided even on direct
    /// reads/writes (dynamic array indexing or uninitialized write-before-read locals).
    pub(crate) fn must_bound(&self, name: &[u8]) -> bool {
        match self.find(name) {
            Some(i) => {
                let r = self.records[i];
                r.dynamic_index || (r.write_before_read && !r.entry_block_dominates_init)
            }
            None => false,
        }
    }

    pub(crate) fn new() -> BoundsElision {
        BoundsElision {
            names: [[0; NAME_BYTES]; MAX_SLOTS],
            lengths: [0; MAX_SLOTS],
            records: [SlotElision::empty(); MAX_SLOTS],
            count: 0,
            give_up: false,
        }
    }

    pub(crate) fn scan_function(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
        body: u32,
    ) -> Result<(), Error> {
        self.clear();
        let mut at = nodes.get(system, params)?.first;
        while at != NO_NODE {
            let pn = nodes.get(system, at)?;
            if pn.kind == Kind::Symbol {
                let mut t = [0u8; NAME_BYTES];
                let l = text(system, nodes, &pn, &mut t)?;
                if let Some(i) = self.ensure(&t[..l]) {
                    self.records[i].bound_count = self.records[i].bound_count.saturating_add(1);
                    self.records[i].entry_block_dominates_init = true;
                }
            }
            at = crate::shape::shape::next_field(system, nodes, at)?;
        }
        self.walk_seq(system, nodes, body, true, 0)
    }

    fn walk_expr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        in_entry: bool,
        depth: u32,
    ) -> Result<(), Error> {
        if at == NO_NODE || self.give_up {
            return Ok(());
        }
        if depth >= MAX_DEPTH {
            self.give_up = true;
            return Ok(());
        }
        let n = nodes.get(system, at)?;
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(());
        }
        let head = nodes.get(system, n.first)?;
        if head.kind != Kind::Symbol {
            return self.walk_seq(system, nodes, n.first, in_entry, depth + 1);
        }
        let mut hb = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut hb)?;
        let h = &hb[..hl];
        match h {
            b"asm" | b"asm-global" | b"asm-text" | b"tagbody" | b"go" => {
                self.give_up = true;
                return Ok(());
            }
            b"begin" => {
                return self.walk_seq(system, nodes, head.next, in_entry, depth + 1);
            }
            b"let" => {
                return self.walk_let(system, nodes, head.next, in_entry, depth + 1);
            }
            b"if" | b"if-some" | b"while" | b"loop" | b"switch" | b"try" | b"catch" | b"defer"
            | b"scope-exit" => {
                let first_arg = head.next;
                if first_arg != NO_NODE {
                    if h == b"if" {
                        // Condition executes in entry flow; branches do not.
                        self.walk_expr(system, nodes, first_arg, in_entry, depth + 1)?;
                        let then_arm = nodes.get(system, first_arg)?.next;
                        return self.walk_seq(system, nodes, then_arm, false, depth + 1);
                    }
                    return self.walk_seq(system, nodes, first_arg, false, depth + 1);
                }
                return Ok(());
            }
            b"addr-of" | b"borrow" | b"borrow-mut" | b"subslice" => {
                let target = head.next;
                if target != NO_NODE {
                    let is_field = is_headed(system, nodes, target, b"field")?;
                    self.mark_root_escape(system, nodes, target, is_field)?;
                    self.walk_expr(system, nodes, target, in_entry, depth + 1)?;
                }
                return Ok(());
            }
            b"index" => {
                let base = head.next;
                if base != NO_NODE {
                    let idx_node = nodes.get(system, base)?.next;
                    if idx_node != NO_NODE && !is_const_nonneg_int(system, nodes, idx_node)? {
                        self.mark_root_dynamic_index(system, nodes, base)?;
                    }
                    self.walk_expr(system, nodes, base, in_entry, depth + 1)?;
                    if idx_node != NO_NODE {
                        self.walk_expr(system, nodes, idx_node, in_entry, depth + 1)?;
                    }
                }
                return Ok(());
            }
            b"cast.ptr" | b"pointer-add" | b"pointer-sub" | b"reset!" | b"swap!"
            | b"compare-and-set!" | b"deref" => {
                if head.next != NO_NODE {
                    self.mark_root_escape(system, nodes, head.next, false)?;
                }
            }
            _ if (h.starts_with(b"atomic-") || h.starts_with(b"volatile-"))
                && head.next != NO_NODE =>
            {
                self.mark_root_escape(system, nodes, head.next, false)?;
            }
            _ => {}
        }
        self.walk_seq(system, nodes, head.next, in_entry, depth + 1)
    }

    fn walk_let(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        bindings_node: u32,
        in_entry: bool,
        depth: u32,
    ) -> Result<(), Error> {
        if bindings_node == NO_NODE {
            return Ok(());
        }
        let bn = nodes.get(system, bindings_node)?;
        if bn.kind != Kind::List {
            return self.walk_seq(system, nodes, bindings_node, in_entry, depth);
        }
        let mut at = bn.first;
        while at != NO_NODE && !self.give_up {
            let val_at = nodes.get(system, at)?.next;
            if val_at == NO_NODE {
                break;
            }
            let next_at = crate::shape::shape::next_pair(system, nodes, at)?;
            let (name_at, _) = crate::shape::shape::binding_name(system, nodes, at)?;
            let name_node = nodes.get(system, name_at)?;
            let mut var = [0u8; NAME_BYTES];
            let vl = if name_node.kind == Kind::Symbol {
                text(system, nodes, &name_node, &mut var)?
            } else {
                0
            };
            let uninit = is_uninit_expr(system, nodes, val_at)?;
            if vl > 0
                && let Some(i) = self.ensure(&var[..vl])
            {
                self.records[i].bound_count = self.records[i].bound_count.saturating_add(1);
                if uninit {
                    self.records[i].write_before_read = true;
                    self.records[i].entry_block_dominates_init = false;
                } else if in_entry {
                    self.records[i].entry_block_dominates_init = true;
                } else {
                    self.records[i].write_before_read = true;
                    self.records[i].entry_block_dominates_init = false;
                }
            }
            self.walk_expr(system, nodes, val_at, in_entry, depth + 1)?;
            at = next_at;
        }
        self.walk_seq(system, nodes, bn.next, in_entry, depth)
    }

    fn walk_seq(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut at: u32,
        in_entry: bool,
        depth: u32,
    ) -> Result<(), Error> {
        while at != NO_NODE && !self.give_up {
            self.walk_expr(system, nodes, at, in_entry, depth)?;
            at = nodes.get(system, at)?.next;
        }
        Ok(())
    }
}

impl SlotElision {
    /// Returns `true` iff eliding hardware stack bounds on this local is provably safe.
    pub fn can_elide(&self) -> bool {
        if self.bound_count != 1 {
            return false;
        }
        if self.escapes || self.dynamic_index || self.subobject_safe_field_addr {
            return false;
        }
        if self.write_before_read && !self.entry_block_dominates_init {
            return false;
        }
        true
    }

    const fn empty() -> SlotElision {
        SlotElision {
            escapes: false,
            dynamic_index: false,
            subobject_safe_field_addr: false,
            write_before_read: false,
            entry_block_dominates_init: false,
            bound_count: 0,
        }
    }
}

fn is_const_nonneg_int(system: &mut System, nodes: &mut Nodes, mut at: u32) -> Result<bool, Error> {
    let mut depth = 0;
    while depth < 4 && at != NO_NODE {
        let n = nodes.get(system, at)?;
        if n.kind == Kind::Integer && !n.negative && n.value <= u64::MAX as u128 {
            return Ok(true);
        }
        if n.kind == Kind::List && n.first != NO_NODE {
            let h = nodes.get(system, n.first)?;
            if nodes.is(system, &h, b"the")? && h.next != NO_NODE {
                at = nodes.get(system, h.next)?.next;
                depth += 1;
                continue;
            }
        }
        return Ok(false);
    }
    Ok(false)
}

fn is_headed(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    expected: &[u8],
) -> Result<bool, Error> {
    let n = nodes.get(system, at)?;
    if n.kind != Kind::List || n.first == NO_NODE {
        return Ok(false);
    }
    let h = nodes.get(system, n.first)?;
    nodes.is(system, &h, expected)
}

fn is_uninit_expr(system: &mut System, nodes: &mut Nodes, mut at: u32) -> Result<bool, Error> {
    let mut depth = 0;
    while depth < 4 && at != NO_NODE {
        let n = nodes.get(system, at)?;
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(false);
        }
        let h = nodes.get(system, n.first)?;
        if nodes.is(system, &h, b"uninit")? {
            return Ok(true);
        }
        if (nodes.is(system, &h, b"the")? || nodes.is(system, &h, b"meta")?) && h.next != NO_NODE {
            at = nodes.get(system, h.next)?.next;
            depth += 1;
            continue;
        }
        return Ok(false);
    }
    Ok(false)
}

fn root_symbol(
    system: &mut System,
    nodes: &mut Nodes,
    mut at: u32,
    out: &mut [u8; NAME_BYTES],
) -> Result<usize, Error> {
    let mut depth = 0;
    while depth < 16 && at != NO_NODE {
        let n = nodes.get(system, at)?;
        if n.kind == Kind::Symbol {
            return text(system, nodes, &n, out);
        }
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(0);
        }
        let h = nodes.get(system, n.first)?;
        let mut hb = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &h, &mut hb)?;
        match &hb[..hl] {
            b"field" | b"index" | b"subslice" => {
                at = h.next;
            }
            b"the" | b"cast" | b"meta" if h.next != NO_NODE => {
                at = nodes.get(system, h.next)?.next;
            }
            _ => return Ok(0),
        }
        depth += 1;
    }
    Ok(0)
}
