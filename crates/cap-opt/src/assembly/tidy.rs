// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::node::NO_NODE;
use cap_common::system::system::System;
use cap_common_riscv::mnemonic::inverse_branch;

use crate::registers::{self, Class};
use crate::rules;
use crate::tree;

use super::{Assembly, REACH};

impl Assembly {
    fn in_reach(&mut self, system: &mut System, i: u32, target_node: u32) -> Result<bool, Error> {
        if !self.is_four_byte_insn(system, i)? {
            return Ok(false);
        }
        if self.dup_labels {
            let found = match self.label(system, target_node)? {
                Some(f) => f,
                None => return Ok(false),
            };
            let (low, high) = if found < i { (found, i) } else { (i, found) };
            let mut bytes = 0;
            let mut k = low;
            while k <= high {
                if !self.deleted(system, k)? && !self.is_label(system, k)? {
                    if self.is_directive(system, k)? || !self.is_four_byte_insn(system, k)? {
                        return Ok(false);
                    }
                    bytes += 4;
                    if bytes >= REACH {
                        return Ok(false);
                    }
                }
                k += 1;
            }
            return Ok(true);
        }
        let count = self.count();
        // Forward scan bounded by REACH bytes and directive barriers; return on first hit.
        let mut bytes: u64 = 4;
        let mut k = i + 1;
        while k < count {
            if !self.deleted(system, k)? {
                if self.is_label(system, k)? {
                    let lbl = self.last_operand_node(system, k)?;
                    if tree::same_text(system, &mut self.nodes, lbl, target_node)? {
                        return Ok(true);
                    }
                } else {
                    if self.is_directive(system, k)? || !self.is_four_byte_insn(system, k)? {
                        break;
                    }
                    bytes += 4;
                    if bytes >= REACH {
                        break;
                    }
                }
            }
            k += 1;
        }
        // Backward scan bounded by REACH bytes and directive barriers; return on first hit.
        let mut bytes: u64 = 4;
        let mut k = i;
        while k > 0 {
            k -= 1;
            if !self.deleted(system, k)? {
                if self.is_label(system, k)? {
                    let lbl = self.last_operand_node(system, k)?;
                    if tree::same_text(system, &mut self.nodes, lbl, target_node)? {
                        return Ok(true);
                    }
                } else {
                    if self.is_directive(system, k)? || !self.is_four_byte_insn(system, k)? {
                        break;
                    }
                    bytes += 4;
                    if bytes >= REACH {
                        break;
                    }
                }
            }
        }
        Ok(false)
    }

    fn invert(
        &mut self,
        system: &mut System,
        i: u32,
        j: u32,
        inverse: &[u8],
        target: u32,
        jump_target: u32,
    ) -> Result<(), Error> {
        let rule = rules::BRANCH_OVER_JUMP;
        let f = self.form(system, i)?;
        let branch = self.nodes.get(system, f.root)?;
        let head = tree::symbol(system, &mut self.nodes, NO_NODE, inverse)?;
        self.provenance
            .made(system, &mut self.nodes, head, rule, branch.id)?;
        tree::replace(system, &mut self.nodes, branch.first, head)?;
        let label = tree::copy_atom(system, &mut self.nodes, jump_target, NO_NODE)?;
        tree::replace(system, &mut self.nodes, target, label)?;
        let jump = self.root_id(system, j)?;
        self.provenance
            .link(system, &mut self.nodes, f.root, rule, jump, Role::Merged)?;
        self.provenance.link(
            system,
            &mut self.nodes,
            f.root,
            rule,
            branch.id,
            Role::Contributing,
        )?;
        self.provenance
            .fired(system, &mut self.nodes, f.root, rule)?;
        self.delete(system, j)?;
        self.changed(system, i)?;
        self.fired += 1;
        Ok(())
    }

    fn is_four_byte_insn(&mut self, system: &mut System, k: u32) -> Result<bool, Error> {
        let h = self.head(system, k)?;
        let h = h.get();
        Ok(match registers::class(h) {
            Class::Write | Class::Read | Class::Branch => true,
            Class::Jump => h != b"call" && h != b"tail",
            _ => false,
        })
    }

    fn label_follows(
        &mut self,
        system: &mut System,
        i: u32,
        target_node: u32,
    ) -> Result<Option<u32>, Error> {
        let mut k = self.following(system, i)?;
        while k < self.count() && self.is_label(system, k)? {
            let lbl = self.last_operand_node(system, k)?;
            if tree::same_text(system, &mut self.nodes, lbl, target_node)? {
                return Ok(Some(k));
            }
            k = self.following(system, k)?;
        }
        Ok(None)
    }

    fn removed(
        &mut self,
        system: &mut System,
        kept: u32,
        removed: u32,
        rule: u32,
    ) -> Result<(), Error> {
        let id = self.root_id(system, removed)?;
        let f = self.form(system, kept)?;
        self.provenance
            .link(system, &mut self.nodes, f.root, rule, id, Role::Merged)?;
        self.provenance
            .fired(system, &mut self.nodes, f.root, rule)?;
        self.delete(system, removed)?;
        self.fired += 1;
        Ok(())
    }

    pub fn tidy(&mut self, system: &mut System) -> Result<(), Error> {
        let mut i = 0;
        while i < self.count() {
            if !self.can_fire() {
                break;
            }
            if self.deleted(system, i)? || !self.is_instruction(system, i)? {
                i += 1;
                continue;
            }
            if let Some(target_node) = self.jump_label(system, i)? {
                if let Some(label) = self.label_follows(system, i, target_node)? {
                    self.removed(system, label, i, rules::JUMP_TO_NEXT)?;
                    i += 1;
                    continue;
                }
                if let Some(lbl) = self.local_label(system, i, target_node)?
                    && let Some(next_i) = self.next_insn_in_block(system, lbl)?
                    && let Some(far_node) = self.jump_label(system, next_i)?
                    && !tree::same_text(system, &mut self.nodes, far_node, target_node)?
                {
                    let copy = tree::copy_atom(system, &mut self.nodes, far_node, NO_NODE)?;
                    tree::replace(system, &mut self.nodes, target_node, copy)?;
                    self.changed(system, i)?;
                    self.fired += 1;
                }
                i += 1;
                continue;
            }
            let h = self.head(system, i)?;
            if let Some(inverse) = inverse_branch(h.get()) {
                let target_node = self.last_operand_node(system, i)?;
                if let Some(label) = self.label_follows(system, i, target_node)? {
                    self.removed(system, label, i, rules::BRANCH_TO_NEXT)?;
                    i += 1;
                    continue;
                }
                let j = self.following(system, i)?;
                if j < self.count()
                    && self.is_instruction(system, j)?
                    && let Some(jump_node) = self.jump_label(system, j)?
                    && self.label_follows(system, j, target_node)?.is_some()
                    && self.in_reach(system, i, jump_node)?
                {
                    self.invert(system, i, j, inverse, target_node, jump_node)?;
                }
            }
            i += 1;
        }
        Ok(())
    }
}
