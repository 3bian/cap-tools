// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::text::words::one_of;

use crate::barriers;
use crate::fold;
use crate::rules;
use crate::trace::Provenance;
use crate::tree::{self, Short};

use super::{BARRIERS, EXITS, Entry, PURE, SKIP, SourceOpt, mark_used_in, short_bit};

impl SourceOpt {
    fn bindings(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        vector: u32,
    ) -> Result<(), Error> {
        const BATCH: usize = 64;
        let parent = nodes.get(system, vector)?.parent;
        let mut scan_start = nodes.get(system, vector)?.first;
        while scan_start != NO_NODE {
            let mut at_nodes = [NO_NODE; BATCH];
            let mut val_nodes = [NO_NODE; BATCH];
            let mut names = [Short::empty(); BATCH];
            let mut used = [false; BATCH];
            let mut count = 0usize;
            let mut bloom = 0u64;
            let mut at = scan_start;
            while at != NO_NODE && count < BATCH {
                let value = tree::next(system, nodes, at)?;
                if value == NO_NODE {
                    at = NO_NODE;
                    break;
                }
                let following = tree::next(system, nodes, value)?;
                let (name_at, _) = cap_common::lisp::shape::binding_name(system, nodes, at)?;
                let name = tree::text(system, nodes, name_at)?;
                if name.length > 0 && fold::is_literal(system, nodes, value)? {
                    at_nodes[count] = at;
                    val_nodes[count] = value;
                    names[count] = name;
                    bloom |= short_bit(&name);
                    count += 1;
                }
                at = following;
            }
            let next_batch = at;
            if count > 0 {
                // Single pass over the let vector's binding expressions and body.
                let mut active = 0usize;
                let mut cur = scan_start;
                while cur != NO_NODE {
                    let value = tree::next(system, nodes, cur)?;
                    if value == NO_NODE {
                        break;
                    }
                    if active > 0 {
                        mark_used_in(
                            system,
                            nodes,
                            value,
                            &names[..active],
                            &mut used[..active],
                            bloom,
                        )?;
                    }
                    if active < count && cur == at_nodes[active] {
                        active += 1;
                    }
                    cur = tree::next(system, nodes, value)?;
                }
                let mut b = tree::next(system, nodes, vector)?;
                while b != NO_NODE {
                    mark_used_in(system, nodes, b, &names[..count], &mut used[..count], bloom)?;
                    b = tree::next(system, nodes, b)?;
                }
                let mut k = 0;
                while k < count {
                    if !used[k] && self.can_fire() {
                        let id = nodes.get(system, at_nodes[k])?.id;
                        tree::remove(system, nodes, at_nodes[k])?;
                        tree::remove(system, nodes, val_nodes[k])?;
                        provenance.link(
                            system,
                            nodes,
                            parent,
                            rules::DEAD_BINDING,
                            id,
                            Role::Merged,
                        )?;
                        provenance.fired(system, nodes, parent, rules::DEAD_BINDING)?;
                        self.fired += 1;
                    }
                    k += 1;
                }
            }
            scan_start = next_batch;
        }
        Ok(())
    }

    pub(super) fn body(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        list: u32,
        first: u32,
    ) -> Result<(), Error> {
        let mut at = first;
        let mut exited = NO_NODE;
        while at != NO_NODE {
            let following = tree::next(system, nodes, at)?;
            let h = tree::head(system, nodes, at)?;
            let id = nodes.get(system, at)?.id;
            if one_of(h.get(), &BARRIERS) {
                exited = NO_NODE;
            } else if exited != NO_NODE {
                if h.get() != b"loc" && self.can_fire() {
                    tree::remove(system, nodes, at)?;
                    provenance.link(
                        system,
                        nodes,
                        exited,
                        rules::DEAD_AFTER_EXIT,
                        id,
                        Role::Merged,
                    )?;
                    provenance.fired(system, nodes, exited, rules::DEAD_AFTER_EXIT)?;
                    self.fired += 1;
                }
            } else if (h.get() == b"if" || h.get() == b"while")
                && following != NO_NODE
                && self.can_fire()
                && self.never(system, nodes, at, h.get() == b"if")?
            {
                tree::remove(system, nodes, at)?;
                provenance.link(system, nodes, list, rules::DEAD_BRANCH, id, Role::Merged)?;
                provenance.fired(system, nodes, list, rules::DEAD_BRANCH)?;
                self.fired += 1;
            } else if one_of(h.get(), &EXITS) {
                exited = at;
            }
            at = following;
        }
        Ok(())
    }

    fn branch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        index: u32,
    ) -> Result<u32, Error> {
        if !self.can_fire() {
            return Ok(index);
        }
        let n = nodes.get(system, index)?;
        let condition = tree::child(system, nodes, index, 1)?;
        let taken = match fold::constant_condition(system, nodes, condition)? {
            Some(c) => c,
            None => return Ok(index),
        };
        let arm = if taken {
            tree::child(system, nodes, index, 2)?
        } else {
            tree::child(system, nodes, index, 3)?
        };
        if n.children != 4 {
            return Ok(index);
        }
        tree::replace(system, nodes, index, arm)?;
        provenance.link(system, nodes, arm, rules::DEAD_BRANCH, n.id, Role::Merged)?;
        provenance.fired(system, nodes, arm, rules::DEAD_BRANCH)?;
        self.fired += 1;
        Ok(arm)
    }

    pub(super) fn expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        index: u32,
    ) -> Result<u32, Error> {
        let n = nodes.get(system, index)?;
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(index);
        }
        if n.bracket != Bracket::Round {
            let mut at = n.first;
            while at != NO_NODE {
                let following = tree::next(system, nodes, at)?;
                self.expression(system, nodes, provenance, at)?;
                at = following;
            }
            return Ok(index);
        }
        let h = tree::head(system, nodes, index)?;
        if h.length == 0 || one_of(h.get(), &SKIP) {
            return Ok(index);
        }
        // Treat `(with-region r0 ...)` as a hard lexical lifetime barrier (`OPTC-012`):
        // optimize expressions strictly inside the region without hoisting or crossing it.
        if h.get() == b"with-region" {
            let mut at = tree::child(system, nodes, index, 2)?;
            while at != NO_NODE {
                let following = tree::next(system, nodes, at)?;
                self.expression(system, nodes, provenance, at)?;
                at = following;
            }
            let first = tree::child(system, nodes, index, 2)?;
            self.body(system, nodes, provenance, index, first)?;
            return Ok(index);
        }
        // Volatile MMIO/scrub stores and DMA fences are non-reorderable, non-eliminable barriers.
        if barriers::is_volatile_or_fence(h.get()) {
            return Ok(index);
        }
        if !self.known(system, h.get())? {
            return Ok(index);
        }
        let mut at = tree::next(system, nodes, n.first)?;
        while at != NO_NODE {
            let following = tree::next(system, nodes, at)?;
            self.expression(system, nodes, provenance, at)?;
            at = following;
        }
        let head = h.get();
        if head == b"let" {
            let vector = tree::child(system, nodes, index, 1)?;
            if vector != NO_NODE && nodes.get(system, vector)?.bracket == Bracket::Square {
                self.bindings(system, nodes, provenance, vector)?;
                let first = tree::next(system, nodes, vector)?;
                self.body(system, nodes, provenance, index, first)?;
            }
        } else if head == b"begin" || head == b"loop" {
            let first = tree::child(system, nodes, index, 1)?;
            self.body(system, nodes, provenance, index, first)?;
        } else if head == b"while" {
            let first = tree::child(system, nodes, index, 2)?;
            self.body(system, nodes, provenance, index, first)?;
        } else if head == b"if" {
            return self.branch(system, nodes, provenance, index);
        }
        if !self.can_fire() {
            return Ok(index);
        }
        if fold::foldable(head) {
            let r = fold::fold(system, nodes, provenance, index, &h)?;
            if r != index {
                self.fired += 1;
            }
            return Ok(r);
        }
        let mut e = 0;
        while e < self.count {
            if self.entries[e].name.get() == head {
                let ecomp = if self.entries[e].has_compartment {
                    Some(self.entries[e].compartment)
                } else {
                    None
                };
                if barriers::same_compartment(self.compartment, ecomp) {
                    return self.inline(system, nodes, provenance, index, e);
                }
                return Ok(index);
            }
            e += 1;
        }
        if let Some(loaded) = self.load_from_donors(system, head)? {
            return self.inline(system, nodes, provenance, index, loaded);
        }
        Ok(index)
    }

    fn never(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        is_if: bool,
    ) -> Result<bool, Error> {
        let condition = tree::child(system, nodes, at, 1)?;
        if fold::constant_condition(system, nodes, condition)? != Some(false) {
            return Ok(false);
        }
        Ok(!is_if || nodes.get(system, at)?.children == 3)
    }

    pub(super) fn pure(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        entry: &Entry,
    ) -> Result<bool, Error> {
        let n = nodes.get(system, index)?;
        match n.kind {
            Kind::Integer | Kind::Boolean => Ok(true),
            Kind::Symbol => {
                let t = tree::text(system, nodes, index)?;
                let mut i = 0;
                while i < entry.count {
                    if entry.parameters[i].get() == t.get() {
                        return Ok(true);
                    }
                    i += 1;
                }
                Ok(false)
            }
            Kind::List => {
                if n.bracket != Bracket::Round {
                    return Ok(false);
                }
                let h = tree::head(system, nodes, index)?;
                if !one_of(h.get(), &PURE) {
                    return Ok(false);
                }
                let typed = h.get() == b"the" || h.get().starts_with(b"cast");
                let named = h.get() == b"field";
                let mut at = tree::next(system, nodes, n.first)?;
                let mut position = 0;
                while at != NO_NODE {
                    let type_name = (typed && position == 0) || (named && position == 1);
                    if type_name {
                        if nodes.get(system, at)?.kind != Kind::Symbol {
                            return Ok(false);
                        }
                    } else if !self.pure(system, nodes, at, entry)? {
                        return Ok(false);
                    }
                    position += 1;
                    at = tree::next(system, nodes, at)?;
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
