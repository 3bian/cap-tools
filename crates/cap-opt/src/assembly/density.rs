// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::window::hash_index::{HashIndex, mix64};

use crate::barriers;
use crate::density;
use crate::rules;
use crate::tree;

use super::{Assembly, CHANGED, window};

impl Assembly {
    pub fn compress(&mut self, system: &mut System, target: &Target) -> Result<(), Error> {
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
            let h = self.head(system, i)?;
            let op = h.get();
            if barriers::is_asm_barrier(op) {
                i += 1;
                continue;
            }
            let f = self.form(system, i)?;
            let children = self.nodes.get(system, f.root)?.children;
            let op0 = if children >= 2 {
                self.operand(system, i, 0)?
            } else {
                NO_NODE
            };
            let op1 = if children >= 3 {
                self.operand(system, i, 1)?
            } else {
                NO_NODE
            };
            let op2 = if children >= 4 {
                self.operand(system, i, 2)?
            } else {
                NO_NODE
            };
            let r0 = if op0 != NO_NODE {
                self.cap_or_int_register(system, op0)?
            } else {
                None
            };
            let r1 = if op1 != NO_NODE {
                self.cap_or_int_register(system, op1)?
            } else {
                None
            };
            let r2 = if op2 != NO_NODE {
                self.cap_or_int_register(system, op2)?
            } else {
                None
            };
            let imm = if op2 != NO_NODE {
                self.int_literal(system, op2)?
            } else if op1 != NO_NODE {
                self.int_literal(system, op1)?
            } else {
                None
            };
            let mut mem_base: Option<u8> = None;
            let mut mem_off: Option<i64> = None;
            let mut mem_base_node = NO_NODE;
            let mut mem_off_node = NO_NODE;
            if op1 != NO_NODE
                && self.nodes.get(system, op1)?.kind == Kind::List
                && tree::head(system, &mut self.nodes, op1)?.get() == b"mem"
            {
                let bnode = tree::child(system, &mut self.nodes, op1, 1)?;
                let onode = tree::child(system, &mut self.nodes, op1, 2)?;
                mem_base = self.cap_or_int_register(system, bnode)?;
                mem_off = self.int_literal(system, onode)?;
                mem_base_node = bnode;
                mem_off_node = onode;
            }
            if let Some(cf) =
                density::select_compressed(target, op, r0, r1, r2, imm, mem_base, mem_off)
            {
                let orig_id = self.root_id(system, i)?;
                let rule = rules::COMPRESS;
                let list = tree::list(system, &mut self.nodes, NO_NODE, Bracket::Round)?;
                let head = tree::symbol(system, &mut self.nodes, list, cf.op)?;
                self.provenance
                    .made(system, &mut self.nodes, list, rule, orig_id)?;
                self.provenance
                    .made(system, &mut self.nodes, head, rule, orig_id)?;
                let ops = [op0, op1, op2];
                let mut k = 0;
                while k < cf.keep_count {
                    let src = ops[cf.keep[k]];
                    let _ = tree::copy_atom(system, &mut self.nodes, src, list)?;
                    k += 1;
                }
                if (cf.mem_sp_imm || cf.mem_reg_imm)
                    && mem_base_node != NO_NODE
                    && mem_off_node != NO_NODE
                {
                    let mem = tree::list(system, &mut self.nodes, list, Bracket::Round)?;
                    let msym = tree::symbol(system, &mut self.nodes, mem, b"mem")?;
                    self.provenance
                        .made(system, &mut self.nodes, mem, rule, orig_id)?;
                    self.provenance
                        .made(system, &mut self.nodes, msym, rule, orig_id)?;
                    let _ = tree::copy_atom(system, &mut self.nodes, mem_base_node, mem)?;
                    let _ = tree::copy_atom(system, &mut self.nodes, mem_off_node, mem)?;
                }
                self.provenance.link(
                    system,
                    &mut self.nodes,
                    list,
                    rule,
                    orig_id,
                    Role::Contributing,
                )?;
                self.provenance
                    .fired(system, &mut self.nodes, list, rule)?;
                let mut f_new = self.form(system, i)?;
                f_new.root = list;
                f_new.flags |= CHANGED;
                self.set_form(system, i, &f_new)?;
                self.fired += 1;
            }
            i += 1;
        }
        Ok(())
    }

    /// Merge duplicate read-only `.rodata` scalar/string constants while preserving
    /// natural capability alignment (`OPTC-008`, `OPTC-005`) and skipping writable/MMIO sections.
    pub fn merge_rodata_constants(
        &mut self,
        system: &mut System,
        target: &Target,
    ) -> Result<(), Error> {
        let dir = self.directory;
        let d = &dir[..self.directory_length];
        let mut const_index = HashIndex::new(system, d, 4).map_err(window)?;
        let cap_align = density::natural_cap_align(target);
        let count = self.count();
        let mut in_rodata = false;
        let mut cur_align = 1u64;
        let mut i = 0u32;
        while i < count {
            if !self.can_fire() {
                break;
            }
            if self.deleted(system, i)? {
                i += 1;
                continue;
            }
            let h = self.head(system, i)?;
            let hw = h.get();
            if hw == b".section" {
                let sec_node = self.operand(system, i, 0)?;
                let sec = tree::text(system, &mut self.nodes, sec_node)?;
                in_rodata = density::is_mergeable_rodata_section(sec.get());
                cur_align = 1;
                i += 1;
                continue;
            }
            if hw == b".text" || hw == b".data" || hw == b".bss" {
                in_rodata = false;
                cur_align = 1;
                i += 1;
                continue;
            }
            if hw == b".align" || hw == b".p2align" || hw == b".balign" {
                let a_node = self.operand(system, i, 0)?;
                if let Some(a) = self.int_literal(system, a_node)?
                    && a > 0
                {
                    let aligned = if hw == b".balign" {
                        a as u64
                    } else if a < 16 {
                        1u64.wrapping_shl(a as u32)
                    } else {
                        cap_align
                    };
                    if aligned > cur_align {
                        cur_align = aligned;
                    }
                }
                i += 1;
                continue;
            }
            if in_rodata && self.is_label(system, i)? {
                let next_i = self.following(system, i)?;
                if next_i < count && !self.deleted(system, next_i)? {
                    let dh = self.head(system, next_i)?;
                    if density::is_const_data_directive(dh.get()) {
                        let df = self.form(system, next_i)?;
                        let dn = self.nodes.get(system, df.root)?;
                        if dn.children == 2 {
                            let val_node = self.operand(system, next_i, 0)?;
                            let vn = self.nodes.get(system, val_node)?;
                            // Only merge literal integer/text payloads (never symbol relocations!).
                            if vn.kind == Kind::Integer || vn.kind == Kind::Text {
                                let vh = self.node_text_hash(system, val_node)?;
                                let key_h = mix64(
                                    vh ^ cap_common::window::hash_index::hash_bytes(dh.get())
                                        ^ cur_align.wrapping_mul(0x9e37_79b9_7f4a_7c15),
                                );
                                let mut probe = const_index.probe(key_h);
                                let mut matched_label: Option<u32> = None;
                                while let Some((_, prev_lbl_form)) = const_index
                                    .probe_next(system, key_h, &mut probe)
                                    .map_err(window)?
                                {
                                    let pl = prev_lbl_form as u32;
                                    let pd = self.following(system, pl)?;
                                    if pd < count
                                        && !self.deleted(system, pd)?
                                        && self.head(system, pd)?.get() == dh.get()
                                    {
                                        let pv = self.operand(system, pd, 0)?;
                                        if tree::same_text(system, &mut self.nodes, pv, val_node)? {
                                            matched_label = Some(pl);
                                            break;
                                        }
                                    }
                                }
                                if let Some(canon_form) = matched_label {
                                    let dup_lbl = self.last_operand_node(system, i)?;
                                    let canon_lbl = self.last_operand_node(system, canon_form)?;
                                    self.rewrite_symbol_refs(system, dup_lbl, canon_lbl)?;
                                    let id_dup = self.root_id(system, i)?;
                                    let cf = self.form(system, canon_form)?;
                                    self.provenance.link(
                                        system,
                                        &mut self.nodes,
                                        cf.root,
                                        rules::CONST_MERGE,
                                        id_dup,
                                        Role::Merged,
                                    )?;
                                    self.provenance.fired(
                                        system,
                                        &mut self.nodes,
                                        cf.root,
                                        rules::CONST_MERGE,
                                    )?;
                                    self.delete(system, i)?;
                                    self.delete(system, next_i)?;
                                    self.fired += 1;
                                    i = next_i + 1;
                                    continue;
                                } else {
                                    let _ = const_index.insert(
                                        system,
                                        key_h,
                                        i as u64,
                                        i as u64,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            i += 1;
        }
        const_index.finish(system);
        Ok(())
    }

    fn replace_label_in_tree(
        &mut self,
        system: &mut System,
        node: u32,
        old_lbl: u32,
        new_lbl: u32,
    ) -> Result<bool, Error> {
        let n = self.nodes.get(system, node)?;
        if n.kind == Kind::Symbol {
            if tree::same_text(system, &mut self.nodes, node, old_lbl)? {
                let rep = tree::copy_atom(system, &mut self.nodes, new_lbl, NO_NODE)?;
                tree::replace(system, &mut self.nodes, node, rep)?;
                return Ok(true);
            }
            return Ok(false);
        }
        let mut changed = false;
        let mut at = n.first;
        while at != NO_NODE {
            let next = self.nodes.get(system, at)?.next;
            if self.replace_label_in_tree(system, at, old_lbl, new_lbl)? {
                changed = true;
            }
            at = next;
        }
        Ok(changed)
    }

    fn rewrite_symbol_refs(
        &mut self,
        system: &mut System,
        old_lbl: u32,
        new_lbl: u32,
    ) -> Result<(), Error> {
        let count = self.count();
        let mut k = 0u32;
        while k < count {
            if !self.deleted(system, k)? && !self.is_label(system, k)? {
                let f = self.form(system, k)?;
                if self.replace_label_in_tree(system, f.root, old_lbl, new_lbl)? {
                    self.changed(system, k)?;
                }
            }
            k += 1;
        }
        Ok(())
    }
}
