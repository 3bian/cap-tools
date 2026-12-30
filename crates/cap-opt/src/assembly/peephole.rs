// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::system::system::System;

use crate::barriers;
use crate::registers::{self, Class};
use crate::rules;
use crate::tree;

use super::{Assembly, CHANGED};

impl Assembly {
    fn dead_after(
        &mut self,
        system: &mut System,
        insn: u32,
        class: Class,
        r: u8,
        depth: u8,
    ) -> Result<bool, Error> {
        match class {
            Class::Branch => {
                if depth == 0 {
                    return Ok(false);
                }
                let target = self.last_operand_node(system, insn)?;
                let lbl = match self.local_label(system, insn, target)? {
                    Some(lbl) => lbl,
                    None => return Ok(false),
                };
                if !self.dead_local(system, lbl + 1, r, depth - 1)? {
                    return Ok(false);
                }
                self.dead_local(system, insn + 1, r, depth)
            }
            Class::Jump => self.dead_local(system, insn, r, depth),
            _ => self.dead_local(system, insn + 1, r, depth),
        }
    }

    fn dead_local(
        &mut self,
        system: &mut System,
        start: u32,
        r: u8,
        depth: u8,
    ) -> Result<bool, Error> {
        if r == 0 {
            return Ok(true);
        }
        let count = self.count();
        let mut k = start;
        let mut steps = 0u32;
        while k < count && steps < 48 {
            steps += 1;
            if self.deleted(system, k)? || self.is_label(system, k)? {
                k += 1;
                continue;
            }
            if self.is_directive(system, k)? {
                let h = self.head(system, k)?;
                if h.get() == b".loc" {
                    k += 1;
                    continue;
                }
                return Ok(false);
            }
            let h = self.head(system, k)?;
            let class = registers::class(h.get());
            match class {
                Class::Write | Class::WriteLong | Class::Read => {
                    if self.reads(system, k, class, r)? {
                        return Ok(false);
                    }
                    if class != Class::Read {
                        let d = self.operand(system, k, 0)?;
                        if self.register(system, d)? == Some(r) {
                            return Ok(true);
                        }
                    }
                }
                Class::Branch => {
                    if self.reads(system, k, class, r)? {
                        return Ok(false);
                    }
                    if depth == 0 {
                        return Ok(false);
                    }
                    let target = self.last_operand_node(system, k)?;
                    let lbl = match self.local_label(system, k, target)? {
                        Some(lbl) => lbl,
                        None => return Ok(false),
                    };
                    if !self.dead_local(system, lbl + 1, r, depth - 1)? {
                        return Ok(false);
                    }
                }
                Class::Jump => {
                    if let Some(target) = self.jump_label(system, k)? {
                        if depth == 0 {
                            return Ok(false);
                        }
                        let lbl = match self.local_label(system, k, target)? {
                            Some(lbl) => lbl,
                            None => return Ok(false),
                        };
                        return self.dead_local(system, lbl + 1, r, depth - 1);
                    }
                    let (_, is_return) = self.unconditional(system, k)?;
                    return Ok(is_return && registers::dead_at_return(r));
                }
                _ => return Ok(false),
            }
            k += 1;
        }
        Ok(false)
    }

    pub(super) fn int_literal(&mut self, system: &mut System, node: u32) -> Result<Option<i64>, Error> {
        if node == NO_NODE {
            return Ok(None);
        }
        let n = self.nodes.get(system, node)?;
        if n.kind != Kind::Integer || n.value > i64::MAX as u128 {
            return Ok(None);
        }
        let v = n.value as i64;
        Ok(Some(if n.negative { -v } else { v }))
    }

    fn is_cap_producer(op: &[u8]) -> bool {
        op == b"cmove"
            || op == b"cincaddr"
            || op == b"cincaddrimm"
            || op == b"csetaddr"
            || op == b"csetbounds"
            || op == b"csetboundsexact"
            || op == b"csetboundsimm"
            || op == b"csetboundsrndn"
            || op == b"csetoffset"
            || op == b"csethigh"
            || op == b"candperm"
            || op == b"ccleartag"
            || op == b"cseal"
            || op == b"cunseal"
            || op == b"csealentry"
            || op == b"lc"
            || op == b"clc"
            || op == b"auipcc"
            || op == b"cspecialr"
            || op == b"ymv"
            || op == b"yadd"
            || op == b"yaddi"
            || op == b"ysetaddr"
            || op == b"ybounds"
            || op == b"yboundsr"
            || op == b"yandperm"
            || op == b"ycleartag"
            || op == b"yseal"
            || op == b"yunseal"
            || op == b"ly"
            || op == b"auipy"
    }

    fn is_int_only_consumer(op: &[u8]) -> bool {
        op == b"add"
            || op == b"addi"
            || op == b"sub"
            || op == b"xor"
            || op == b"xori"
            || op == b"and"
            || op == b"andi"
            || op == b"or"
            || op == b"ori"
            || op == b"sll"
            || op == b"slli"
            || op == b"srl"
            || op == b"srli"
            || op == b"sra"
            || op == b"srai"
            || op == b"slt"
            || op == b"slti"
            || op == b"sltu"
            || op == b"sltiu"
            || op == b"addw"
            || op == b"addiw"
            || op == b"subw"
            || op == b"sllw"
            || op == b"slliw"
            || op == b"srlw"
            || op == b"srliw"
            || op == b"sraw"
            || op == b"sraiw"
            || op == b"mul"
            || op == b"mulh"
            || op == b"mulhu"
            || op == b"mulhsu"
            || op == b"div"
            || op == b"divu"
            || op == b"rem"
            || op == b"remu"
            || op == b"mulw"
            || op == b"divw"
            || op == b"divuw"
            || op == b"remw"
            || op == b"remuw"
            || op == b"mv"
            || op == b"neg"
            || op == b"not"
            || op == b"seqz"
            || op == b"snez"
            || op == b"sltz"
            || op == b"sgtz"
            || op == b"sext.w"
            || op == b"negw"
            || op == b"beq"
            || op == b"bne"
            || op == b"blt"
            || op == b"bge"
            || op == b"bltu"
            || op == b"bgeu"
            || op == b"beqz"
            || op == b"bnez"
    }

    fn is_int_producer(op: &[u8]) -> bool {
        Self::is_int_only_consumer(op)
            || op == b"lui"
            || op == b"lb"
            || op == b"lh"
            || op == b"lw"
            || op == b"ld"
            || op == b"lbu"
            || op == b"lhu"
            || op == b"lwu"
            || op == b"cgetaddr"
            || op == b"cgetbase"
            || op == b"cgetlen"
            || op == b"cgettag"
            || op == b"cgetperm"
            || op == b"cgettype"
            || op == b"cgettop"
            || op == b"cgethigh"
            || op == b"cgetflags"
            || op == b"ctestsubset"
            || op == b"cseqx"
            || op == b"cseteqx"
            || op == b"csub"
            || op == b"cram"
            || op == b"crrl"
            || op == b"yaddr"
            || op == b"ybase"
            || op == b"ylen"
            || op == b"ytag"
            || op == b"yperm"
            || op == b"ytype"
            || op == b"yhigh"
            || op == b"ytop"
            || op == b"ysubset"
            || op == b"yseq"
    }

    pub(super) fn local_label(
        &mut self,
        system: &mut System,
        from: u32,
        target_node: u32,
    ) -> Result<Option<u32>, Error> {
        if self.dup_labels {
            return Ok(None);
        }
        let count = self.count();
        let hi = if from + 64 < count { from + 64 } else { count };
        let mut k = from + 1;
        while k < hi {
            if !self.deleted(system, k)? && self.is_label(system, k)? {
                let lbl = self.last_operand_node(system, k)?;
                if tree::same_text(system, &mut self.nodes, lbl, target_node)? {
                    return Ok(Some(k));
                }
            }
            k += 1;
        }
        let lo = from.saturating_sub(64);
        let mut k = from;
        while k > lo {
            k -= 1;
            if !self.deleted(system, k)? && self.is_label(system, k)? {
                let lbl = self.last_operand_node(system, k)?;
                if tree::same_text(system, &mut self.nodes, lbl, target_node)? {
                    return Ok(Some(k));
                }
            }
        }
        Ok(None)
    }

    fn merge_forms(&mut self, system: &mut System, kept: u32, removed: u32) -> Result<(), Error> {
        let rule = rules::PEEPHOLE;
        let id_rem = self.root_id(system, removed)?;
        let f_kept = self.form(system, kept)?;
        self.provenance.link(
            system,
            &mut self.nodes,
            f_kept.root,
            rule,
            id_rem,
            Role::Merged,
        )?;
        self.provenance
            .fired(system, &mut self.nodes, f_kept.root, rule)?;
        self.delete(system, removed)?;
        self.changed(system, kept)?;
        self.fired += 1;
        Ok(())
    }

    pub(super) fn next_insn_in_block(&mut self, system: &mut System, i: u32) -> Result<Option<u32>, Error> {
        let count = self.count();
        let mut k = i + 1;
        while k < count {
            if self.deleted(system, k)? {
                k += 1;
                continue;
            }
            if self.is_label(system, k)? {
                return Ok(None);
            }
            if self.is_directive(system, k)? {
                let h = self.head(system, k)?;
                if h.get() == b".loc" {
                    k += 1;
                    continue;
                }
                return Ok(None);
            }
            return Ok(Some(k));
        }
        Ok(None)
    }

    fn operand_int(&mut self, system: &mut System, i: u32, k: u32) -> Result<Option<i64>, Error> {
        let op = self.operand(system, i, k)?;
        self.int_literal(system, op)
    }

    fn operand_reg(&mut self, system: &mut System, i: u32, k: u32) -> Result<Option<u8>, Error> {
        let op = self.operand(system, i, k)?;
        self.register(system, op)
    }

    pub fn peephole(&mut self, system: &mut System) -> Result<(), Error> {
        let mut pass = 0;
        while pass < 6 {
            if !self.peephole_once(system)? {
                break;
            }
            pass += 1;
        }
        Ok(())
    }

    fn peephole_once(&mut self, system: &mut System) -> Result<bool, Error> {
        let before = self.fired;
        let count = self.count();
        let mut i = 0u32;
        while i < count {
            if !self.can_fire() {
                break;
            }
            if self.deleted(system, i)? || !self.is_instruction(system, i)? {
                i += 1;
                continue;
            }
            let h1 = self.head(system, i)?;
            let op1 = h1.get();
            if barriers::is_asm_barrier(op1) {
                i += 1;
                continue;
            }
            let f1 = self.form(system, i)?;
            let c1 = self.nodes.get(system, f1.root)?.children;

            // 1. Tag-preserving self-move elimination: (cmove r r), (ymv r r), (cincaddrimm r r 0), (yaddi r r 0).
            // Never delete (addi r r 0) or (mv r r) because on CHERI targets they clear the capability tag bit.
            let is_self_nop = if (op1 == b"cincaddrimm" || op1 == b"yaddi") && c1 == 4 {
                let d = self.operand(system, i, 0)?;
                let s = self.operand(system, i, 1)?;
                let imm = self.operand(system, i, 2)?;
                self.register(system, d)? == self.register(system, s)?
                    && self.register(system, d)?.is_some()
                    && self.int_literal(system, imm)? == Some(0)
            } else if (op1 == b"cmove" || op1 == b"ymv") && c1 == 3 {
                let d = self.operand(system, i, 0)?;
                let s = self.operand(system, i, 1)?;
                self.register(system, d)? == self.register(system, s)?
                    && self.register(system, d)?.is_some()
            } else {
                false
            };
            if is_self_nop {
                self.delete(system, i)?;
                self.fired += 1;
                i += 1;
                continue;
            }

            // 1b. Simplify (xor|or d x zero) -> (addi d x 0)
            if (op1 == b"xor" || op1 == b"or") && c1 == 4 {
                let d1 = self.operand(system, i, 0)?;
                let a1 = self.operand(system, i, 1)?;
                let b1 = self.operand(system, i, 2)?;
                let ra = self.register(system, a1)?;
                let rb = self.register(system, b1)?;
                if ra == Some(0) || rb == Some(0) {
                    let x = if rb == Some(0) { a1 } else { b1 };
                    let rule = rules::PEEPHOLE;
                    let id1 = self.root_id(system, i)?;
                    let list = tree::list(system, &mut self.nodes, NO_NODE, Bracket::Round)?;
                    let head = tree::symbol(system, &mut self.nodes, list, b"addi")?;
                    let _ = tree::copy_atom(system, &mut self.nodes, d1, list)?;
                    let _ = tree::copy_atom(system, &mut self.nodes, x, list)?;
                    let z = tree::integer(system, &mut self.nodes, list, 0)?;
                    self.provenance
                        .made(system, &mut self.nodes, list, rule, id1)?;
                    self.provenance
                        .made(system, &mut self.nodes, head, rule, id1)?;
                    self.provenance
                        .made(system, &mut self.nodes, z, rule, id1)?;
                    self.provenance.link(
                        system,
                        &mut self.nodes,
                        list,
                        rule,
                        id1,
                        Role::Contributing,
                    )?;
                    self.provenance.fired(system, &mut self.nodes, list, rule)?;
                    let mut f = self.form(system, i)?;
                    f.root = list;
                    f.flags |= CHANGED;
                    self.set_form(system, i, &f)?;
                    self.fired += 1;
                    continue;
                }
            }

            // 1c. Intra-block constant-zero propagation: (addi t zero 0) used only by int consumers before overwrite
            if op1 == b"addi" && c1 == 4 {
                let t_node = self.operand(system, i, 0)?;
                let z_node = self.operand(system, i, 1)?;
                let k_node = self.operand(system, i, 2)?;
                if let (Some(t), Some(0), Some(0)) = (
                    self.register(system, t_node)?,
                    self.register(system, z_node)?,
                    self.int_literal(system, k_node)?,
                ) && t != 0
                {
                    let mut uses = [0u32; 8];
                    let mut use_count = 0usize;
                    let mut can_prop = false;
                    let mut cur = i;
                    let mut steps = 0u32;
                    while steps < 12 {
                        let nxt = match self.next_insn_in_block(system, cur)? {
                            Some(nxt) => nxt,
                            None => break,
                        };
                        cur = nxt;
                        steps += 1;
                        let nh = self.head(system, cur)?;
                        let nop = nh.get();
                        let nclass = registers::class(nop);
                        if self.reads(system, cur, nclass, t)? {
                            if !Self::is_int_only_consumer(nop) || use_count == uses.len() {
                                can_prop = false;
                                break;
                            }
                            uses[use_count] = cur;
                            use_count += 1;
                        }
                        if (nclass == Class::Write || nclass == Class::WriteLong)
                            && self.operand_reg(system, cur, 0)? == Some(t)
                        {
                            can_prop = use_count > 0;
                            break;
                        }
                        if nclass == Class::Unknown {
                            can_prop = false;
                            break;
                        }
                        if nclass == Class::Branch || nclass == Class::Jump {
                            if use_count > 0 && self.dead_after(system, cur, nclass, t, 2)? {
                                can_prop = true;
                            }
                            break;
                        }
                    }
                    if can_prop {
                        let mut u = 0usize;
                        while u < use_count {
                            let ui = uses[u];
                            let uf = self.form(system, ui)?;
                            let uh = self.head(system, ui)?;
                            let uclass = registers::class(uh.get());
                            let first_u = self.nodes.get(system, uf.root)?.first;
                            let mut at = self.nodes.get(system, first_u)?.next;
                            let mut pos = 0usize;
                            while at != NO_NODE {
                                let next = self.nodes.get(system, at)?.next;
                                let is_dst = pos == 0
                                    && (uclass == Class::Write || uclass == Class::WriteLong);
                                if !is_dst {
                                    let _ = self.replace_reg_in_node(system, at, t, z_node)?;
                                }
                                pos += 1;
                                at = next;
                            }
                            self.changed(system, ui)?;
                            u += 1;
                        }
                        self.delete(system, i)?;
                        self.fired += 1;
                        i += 1;
                        continue;
                    }
                }
            }

            let j = match self.next_insn_in_block(system, i)? {
                Some(j) => j,
                None => {
                    i += 1;
                    continue;
                }
            };
            let h2 = self.head(system, j)?;
            let op2 = h2.get();
            if barriers::is_asm_barrier(op2) {
                i += 1;
                continue;
            }
            let f2 = self.form(system, j)?;
            let c2 = self.nodes.get(system, f2.root)?.children;
            let class1 = registers::class(op1);
            let class2 = registers::class(op2);

            // 2. Immediate folding: (addi t zero K) followed by consumer reading t (t dead after j)
            if op1 == b"addi" && c1 == 4 {
                let t_node = self.operand(system, i, 0)?;
                let z_node = self.operand(system, i, 1)?;
                let k_node = self.operand(system, i, 2)?;
                if let (Some(t), Some(0), Some(k)) = (
                    self.register(system, t_node)?,
                    self.register(system, z_node)?,
                    self.int_literal(system, k_node)?,
                ) && t != 0
                {
                    let overwrites_t = (class2 == Class::Write || class2 == Class::WriteLong)
                        && self.operand_reg(system, j, 0)? == Some(t);
                    if (overwrites_t || self.dead_after(system, j, class2, t, 3)?)
                        && (-2048..=2047).contains(&k)
                    {
                        let mut folded = false;
                        if c2 == 4 && class2 == Class::Write {
                            let d2 = self.operand(system, j, 0)?;
                            let a2 = self.operand(system, j, 1)?;
                            let b2 = self.operand(system, j, 2)?;
                            let ra = self.register(system, a2)?;
                            let rb = self.register(system, b2)?;
                            if (op2 == b"add" || op2 == b"xor" || op2 == b"and" || op2 == b"or")
                                && (rb == Some(t) || ra == Some(t))
                                && ra != rb
                            {
                                let x = if rb == Some(t) { a2 } else { b2 };
                                let new_op: &[u8] = if op2 == b"add" {
                                    b"addi"
                                } else if op2 == b"xor" {
                                    if k == 0 { b"addi" } else { b"xori" }
                                } else if op2 == b"or" {
                                    if k == 0 { b"addi" } else { b"ori" }
                                } else {
                                    b"andi"
                                };
                                self.rewrite_imm_op(system, i, j, new_op, d2, x, k)?;
                                folded = true;
                            } else if op2 == b"sub"
                                && rb == Some(t)
                                && ra != Some(t)
                                && (-2047..=2048).contains(&k)
                            {
                                self.rewrite_imm_op(system, i, j, b"addi", d2, a2, -k)?;
                                folded = true;
                            } else if (op2 == b"slt" || op2 == b"sltu")
                                && rb == Some(t)
                                && ra != Some(t)
                            {
                                let new_op: &[u8] = if op2 == b"slt" { b"slti" } else { b"sltiu" };
                                self.rewrite_imm_op(system, i, j, new_op, d2, a2, k)?;
                                folded = true;
                            } else if op2 == b"cincaddr" && rb == Some(t) && ra != Some(t) {
                                self.rewrite_imm_op(system, i, j, b"cincaddrimm", d2, a2, k)?;
                                folded = true;
                            } else if op2 == b"yadd" && rb == Some(t) && ra != Some(t) {
                                self.rewrite_imm_op(system, i, j, b"yaddi", d2, a2, k)?;
                                folded = true;
                            }
                        } else if c2 == 4 && (op2 == b"beq" || op2 == b"bne") && k == 0 {
                            let a2 = self.operand(system, j, 0)?;
                            let b2 = self.operand(system, j, 1)?;
                            let lbl = self.operand(system, j, 2)?;
                            let ra = self.register(system, a2)?;
                            let rb = self.register(system, b2)?;
                            if (ra == Some(t) || rb == Some(t)) && ra != rb {
                                let x = if rb == Some(t) { a2 } else { b2 };
                                self.rewrite_branch(system, i, j, op2, x, z_node, lbl)?;
                                folded = true;
                            }
                        }
                        if folded {
                            i = j;
                            continue;
                        }
                    }
                }
            }

            // 3. Compare-to-branch folding: (sltu t zero x) / (sltiu t x 1) / (xor t x y) / (sub t x y) + (beq|bne t zero L)
            if c1 == 4 && c2 == 4 && (op2 == b"beq" || op2 == b"bne") {
                let t_node = self.operand(system, i, 0)?;
                let b_lhs = self.operand(system, j, 0)?;
                let b_rhs = self.operand(system, j, 1)?;
                let b_lbl = self.operand(system, j, 2)?;
                if let Some(t) = self.register(system, t_node)?
                    && t != 0
                {
                    let matches_branch = (self.register(system, b_lhs)? == Some(t)
                        && self.register(system, b_rhs)? == Some(0))
                        || (self.register(system, b_rhs)? == Some(t)
                            && self.register(system, b_lhs)? == Some(0));
                    if matches_branch && self.dead_after(system, j, class2, t, 3)? {
                        let a1 = self.operand(system, i, 1)?;
                        let b1 = self.operand(system, i, 2)?;
                        let mut folded = false;
                        if op1 == b"sltu" && self.register(system, a1)? == Some(0) {
                            self.rewrite_branch(system, i, j, op2, b1, a1, b_lbl)?;
                            folded = true;
                        } else if op1 == b"sltiu" && self.int_literal(system, b1)? == Some(1) {
                            let inv = if op2 == b"beq" { b"bne" } else { b"beq" };
                            let z = if self.register(system, b_rhs)? == Some(0) {
                                b_rhs
                            } else {
                                b_lhs
                            };
                            self.rewrite_branch(system, i, j, inv, a1, z, b_lbl)?;
                            folded = true;
                        } else if op1 == b"xor" || op1 == b"sub" {
                            self.rewrite_branch(system, i, j, op2, a1, b1, b_lbl)?;
                            folded = true;
                        }
                        if folded {
                            i = j;
                            continue;
                        }
                    }
                }
            }

            // 4. Source copy forwarding: (cmove|ymv|mv|addi0 t x) -> immediately-following consumer j when t dead after j
            let src_copy = if (op1 == b"cmove" || op1 == b"ymv") && c1 == 3 {
                let t = self.operand_reg(system, i, 0)?;
                let x_node = self.operand(system, i, 1)?;
                let x = self.register(system, x_node)?;
                match (t, x) {
                    (Some(t), Some(x)) if t != 0 && t != x => Some((t, x_node, true)),
                    _ => None,
                }
            } else if op1 == b"mv" && c1 == 3 {
                let t = self.operand_reg(system, i, 0)?;
                let x_node = self.operand(system, i, 1)?;
                let x = self.register(system, x_node)?;
                match (t, x) {
                    (Some(t), Some(x)) if t != 0 && t != x => Some((t, x_node, false)),
                    _ => None,
                }
            } else if op1 == b"addi" && c1 == 4 {
                let t = self.operand_reg(system, i, 0)?;
                let x_node = self.operand(system, i, 1)?;
                let x = self.register(system, x_node)?;
                let imm = self.operand_int(system, i, 2)?;
                match (t, x, imm) {
                    (Some(t), Some(x), Some(0)) if t != 0 && t != x => Some((t, x_node, false)),
                    _ => None,
                }
            } else {
                None
            };
            if let Some((t, x_node, is_cap_copy)) = src_copy {
                let can_forward = if is_cap_copy {
                    (class2 == Class::Write || class2 == Class::Read || class2 == Class::Branch)
                        && self.reads(system, j, class2, t)?
                } else {
                    Self::is_int_only_consumer(op2) && self.reads(system, j, class2, t)?
                };
                if can_forward {
                    let overwrites_t = (class2 == Class::Write || class2 == Class::WriteLong)
                        && self.operand_reg(system, j, 0)? == Some(t);
                    if overwrites_t || self.dead_after(system, j, class2, t, 3)? {
                        let first2 = self.nodes.get(system, f2.root)?.first;
                        let mut at = self.nodes.get(system, first2)?.next;
                        let mut pos = 0usize;
                        let mut did = false;
                        while at != NO_NODE {
                            let next = self.nodes.get(system, at)?.next;
                            let is_dst =
                                pos == 0 && (class2 == Class::Write || class2 == Class::WriteLong);
                            if !is_dst {
                                did |= self.replace_reg_in_node(system, at, t, x_node)?;
                            }
                            pos += 1;
                            at = next;
                        }
                        if did {
                            self.merge_forms(system, j, i)?;
                            i = j;
                            continue;
                        }
                    }
                }
            }

            // 5. Destination copy forwarding: i writes t, followed by j = (cmove|ymv|mv|addi0 d t) when t dead after j
            if class1 == Class::Write && c1 >= 2 {
                let t_node = self.operand(system, i, 0)?;
                if let Some(t) = self.register(system, t_node)?
                    && t != 0
                {
                    let dst_copy = if ((op2 == b"cmove" || op2 == b"ymv")
                        && c2 == 3
                        && Self::is_cap_producer(op1))
                        || (op2 == b"mv" && c2 == 3 && Self::is_int_producer(op1))
                    {
                        let d_node = self.operand(system, j, 0)?;
                        let s = self.operand_reg(system, j, 1)?;
                        if s == Some(t) && self.register(system, d_node)?.unwrap_or(0) != 0 {
                            Some(d_node)
                        } else {
                            None
                        }
                    } else if op2 == b"addi" && c2 == 4 && Self::is_int_producer(op1) {
                        let d_node = self.operand(system, j, 0)?;
                        let s = self.operand_reg(system, j, 1)?;
                        let imm = self.operand_int(system, j, 2)?;
                        if s == Some(t)
                            && imm == Some(0)
                            && self.register(system, d_node)?.unwrap_or(0) != 0
                        {
                            Some(d_node)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some(d_node) = dst_copy {
                        let d = self.register(system, d_node)?.unwrap_or(0);
                        if d == t || self.dead_local(system, j + 1, t, 3)? {
                            let copy = tree::copy_atom(system, &mut self.nodes, d_node, NO_NODE)?;
                            tree::replace(system, &mut self.nodes, t_node, copy)?;
                            self.merge_forms(system, i, j)?;
                            continue;
                        }
                    }
                }
            }

            i += 1;
        }
        Ok(self.fired != before)
    }

    fn replace_reg_in_node(
        &mut self,
        system: &mut System,
        node: u32,
        from: u8,
        to_node: u32,
    ) -> Result<bool, Error> {
        let n = self.nodes.get(system, node)?;
        if n.kind != Kind::List {
            if self.register(system, node)? == Some(from) {
                let copy = tree::copy_atom(system, &mut self.nodes, to_node, NO_NODE)?;
                tree::replace(system, &mut self.nodes, node, copy)?;
                return Ok(true);
            }
            return Ok(false);
        }
        let mut changed = false;
        let mut at = n.first;
        while at != NO_NODE {
            let next = self.nodes.get(system, at)?.next;
            changed |= self.replace_reg_in_node(system, at, from, to_node)?;
            at = next;
        }
        Ok(changed)
    }

    #[allow(clippy::too_many_arguments)]
    fn rewrite_branch(
        &mut self,
        system: &mut System,
        i1: u32,
        i2: u32,
        new_op: &[u8],
        lhs: u32,
        rhs: u32,
        target: u32,
    ) -> Result<(), Error> {
        let rule = rules::PEEPHOLE;
        let id1 = self.root_id(system, i1)?;
        let id2 = self.root_id(system, i2)?;
        let list = tree::list(system, &mut self.nodes, NO_NODE, Bracket::Round)?;
        let head = tree::symbol(system, &mut self.nodes, list, new_op)?;
        let _ = tree::copy_atom(system, &mut self.nodes, lhs, list)?;
        let _ = tree::copy_atom(system, &mut self.nodes, rhs, list)?;
        let _ = tree::copy_atom(system, &mut self.nodes, target, list)?;
        self.provenance
            .made(system, &mut self.nodes, list, rule, id2)?;
        self.provenance
            .made(system, &mut self.nodes, head, rule, id2)?;
        self.provenance
            .link(system, &mut self.nodes, list, rule, id1, Role::Merged)?;
        self.provenance
            .link(system, &mut self.nodes, list, rule, id2, Role::Contributing)?;
        self.provenance.fired(system, &mut self.nodes, list, rule)?;
        let mut f2 = self.form(system, i2)?;
        f2.root = list;
        f2.flags |= CHANGED;
        self.set_form(system, i2, &f2)?;
        self.delete(system, i1)?;
        self.fired += 1;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn rewrite_imm_op(
        &mut self,
        system: &mut System,
        i1: u32,
        i2: u32,
        new_op: &[u8],
        dst: u32,
        src: u32,
        imm: i64,
    ) -> Result<(), Error> {
        let rule = rules::PEEPHOLE;
        let id1 = self.root_id(system, i1)?;
        let id2 = self.root_id(system, i2)?;
        let list = tree::list(system, &mut self.nodes, NO_NODE, Bracket::Round)?;
        let head = tree::symbol(system, &mut self.nodes, list, new_op)?;
        let _ = tree::copy_atom(system, &mut self.nodes, dst, list)?;
        let _ = tree::copy_atom(system, &mut self.nodes, src, list)?;
        let imm_node = tree::integer(system, &mut self.nodes, list, imm as i128)?;
        self.provenance
            .made(system, &mut self.nodes, list, rule, id2)?;
        self.provenance
            .made(system, &mut self.nodes, head, rule, id2)?;
        self.provenance
            .made(system, &mut self.nodes, imm_node, rule, id1)?;
        self.provenance
            .link(system, &mut self.nodes, list, rule, id1, Role::Merged)?;
        self.provenance
            .link(system, &mut self.nodes, list, rule, id2, Role::Contributing)?;
        self.provenance.fired(system, &mut self.nodes, list, rule)?;
        let mut f2 = self.form(system, i2)?;
        f2.root = list;
        f2.flags |= CHANGED;
        self.set_form(system, i2, &f2)?;
        self.delete(system, i1)?;
        self.fired += 1;
        Ok(())
    }
}
