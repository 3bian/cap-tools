// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Constant-time-safe assembly tail merging / cross-jumping (`rules::TAIL_MERGE`,
//! `OPT-009`). Merges duplicate unconditional return/jump tails into a branch to
//! an existing labeled tail while skipping `:constant-time` / `ct_` functions,
//! `barriers::is_asm_barrier`, and `barriers::is_capability_op` instructions.

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::system::system::System;

use crate::barriers;
use crate::registers::{self, Class};
use crate::rules;
use crate::tree;

use super::Assembly;

const MAX_TAIL_CANDIDATES: usize = 64;

#[derive(Clone, Copy)]
struct TailBlock {
    label_form: u32,
    label_node: u32,
    insn_form: u32,
    term_form: u32,
    func_id: u32,
}

impl Assembly {
    fn is_ct_function_marker(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        let h = self.head(system, i)?;
        let hw = h.get();
        if hw == b".constant_time" || hw == b".cap_constant_time" || hw == b"constant-time" {
            return Ok(true);
        }
        if self.is_label(system, i)? {
            let lbl = self.last_operand_node(system, i)?;
            let t = tree::text(system, &mut self.nodes, lbl)?;
            let w = t.get();
            if w.starts_with(b"ct_") || contains_bytes(w, b"constant_time") {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn is_func_boundary(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        let h = self.head(system, i)?;
        let hw = h.get();
        if hw == b".globl"
            || hw == b".global"
            || hw == b".type"
            || hw == b".size"
            || hw == b"function"
            || hw == b"end-function"
        {
            return Ok(true);
        }
        if self.is_label(system, i)? {
            let lbl = self.last_operand_node(system, i)?;
            let t = tree::text(system, &mut self.nodes, lbl)?;
            let w = t.get();
            // Non-local labels (not starting with `.L`) start a new function region.
            if !w.is_empty() && w[0] != b'.' {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn is_mergeable_tail_insn(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        if !self.is_instruction(system, i)? {
            return Ok(false);
        }
        let h = self.head(system, i)?;
        let hw = h.get();
        if barriers::is_asm_barrier(hw) || barriers::is_capability_op(hw) {
            return Ok(false);
        }
        match registers::class(hw) {
            Class::Write | Class::WriteLong | Class::Read => Ok(true),
            _ => Ok(false),
        }
    }

    fn same_asm_form(&mut self, system: &mut System, a: u32, b: u32) -> Result<bool, Error> {
        let ra = self.form(system, a)?.root;
        let rb = self.form(system, b)?.root;
        self.same_asm_node(system, ra, rb, 0)
    }

    fn same_asm_node(
        &mut self,
        system: &mut System,
        a: u32,
        b: u32,
        depth: u32,
    ) -> Result<bool, Error> {
        if depth > 16 {
            return Ok(false);
        }
        let na = self.nodes.get(system, a)?;
        let nb = self.nodes.get(system, b)?;
        if na.kind != nb.kind || na.bracket != nb.bracket || na.children != nb.children {
            return Ok(false);
        }
        match na.kind {
            Kind::Integer => Ok(na.value == nb.value && na.negative == nb.negative),
            Kind::Boolean => Ok(na.value == nb.value),
            Kind::Symbol | Kind::Text => tree::same_text(system, &mut self.nodes, a, b),
            Kind::List => {
                let mut ca = na.first;
                let mut cb = nb.first;
                while ca != NO_NODE && cb != NO_NODE {
                    if !self.same_asm_node(system, ca, cb, depth + 1)? {
                        return Ok(false);
                    }
                    ca = self.nodes.get(system, ca)?.next;
                    cb = self.nodes.get(system, cb)?.next;
                }
                Ok(ca == NO_NODE && cb == NO_NODE)
            }
            _ => Ok(false),
        }
    }

    pub fn tail_merge(&mut self, system: &mut System) -> Result<(), Error> {
        let count = self.count();
        let mut tails = [TailBlock {
            label_form: 0,
            label_node: NO_NODE,
            insn_form: 0,
            term_form: 0,
            func_id: 0,
        }; MAX_TAIL_CANDIDATES];
        let mut tail_count = 0usize;

        let mut func_id = 0u32;
        let mut in_ct_func = false;
        let mut i = 0u32;
        while i < count {
            if self.deleted(system, i)? {
                i += 1;
                continue;
            }
            if self.is_func_boundary(system, i)? {
                func_id += 1;
                in_ct_func = false;
            }
            if self.is_ct_function_marker(system, i)? {
                in_ct_func = true;
            }
            if !in_ct_func && self.is_label(system, i)? && tail_count < MAX_TAIL_CANDIDATES {
                let i1 = self.following(system, i)?;
                if i1 < count && self.is_mergeable_tail_insn(system, i1)? {
                    let i2 = self.following(system, i1)?;
                    if i2 < count && self.is_instruction(system, i2)? {
                        let (_, is_ret) = self.unconditional(system, i2)?;
                        let is_jump = self.jump_label(system, i2)?.is_some();
                        if is_ret || is_jump {
                            let lbl_node = self.last_operand_node(system, i)?;
                            tails[tail_count] = TailBlock {
                                label_form: i,
                                label_node: lbl_node,
                                insn_form: i1,
                                term_form: i2,
                                func_id,
                            };
                            tail_count += 1;
                        }
                    }
                }
            }
            i += 1;
        }

        if tail_count == 0 {
            return Ok(());
        }

        // Scan for duplicate tails in the same non-constant-time function and cross-jump.
        func_id = 0;
        in_ct_func = false;
        let mut k = 0u32;
        while k < count {
            if !self.can_fire() {
                break;
            }
            if self.deleted(system, k)? {
                k += 1;
                continue;
            }
            if self.is_func_boundary(system, k)? {
                func_id += 1;
                in_ct_func = false;
            }
            if self.is_ct_function_marker(system, k)? {
                in_ct_func = true;
            }
            if in_ct_func || !self.is_mergeable_tail_insn(system, k)? {
                k += 1;
                continue;
            }
            let term = self.following(system, k)?;
            if term >= count || !self.is_instruction(system, term)? {
                k += 1;
                continue;
            }
            let (_, is_ret) = self.unconditional(system, term)?;
            let is_jump = self.jump_label(system, term)?.is_some();
            if !is_ret && !is_jump {
                k += 1;
                continue;
            }
            let mut matched: Option<TailBlock> = None;
            let mut ti = 0;
            while ti < tail_count {
                let tb = tails[ti];
                if tb.func_id == func_id
                    && tb.insn_form != k
                    && !self.deleted(system, tb.label_form)?
                    && !self.deleted(system, tb.insn_form)?
                    && !self.deleted(system, tb.term_form)?
                    && self.same_asm_form(system, k, tb.insn_form)?
                    && self.same_asm_form(system, term, tb.term_form)?
                {
                    matched = Some(tb);
                    break;
                }
                ti += 1;
            }
            if let Some(tb) = matched {
                let orig_k = self.root_id(system, k)?;
                let orig_t = self.root_id(system, term)?;
                let new_jump = tree::list(system, &mut self.nodes, NO_NODE, Bracket::Round)?;
                let _ = tree::symbol(system, &mut self.nodes, new_jump, b"j")?;
                let _ = tree::copy_atom(system, &mut self.nodes, tb.label_node, new_jump)?;
                let mut fk = self.form(system, k)?;
                fk.root = new_jump;
                self.set_form(system, k, &fk)?;
                self.changed(system, k)?;
                self.delete(system, term)?;
                self.provenance
                    .made(system, &mut self.nodes, new_jump, rules::TAIL_MERGE, orig_k)?;
                self.provenance.link(
                    system,
                    &mut self.nodes,
                    new_jump,
                    rules::TAIL_MERGE,
                    orig_t,
                    Role::Merged,
                )?;
                self.provenance
                    .fired(system, &mut self.nodes, new_jump, rules::TAIL_MERGE)?;
                self.fired += 1;
            }
            k += 1;
        }
        Ok(())
    }
}

fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}
