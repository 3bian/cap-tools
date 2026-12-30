// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Bounded local basic-block load-use latency scheduler (`rules::ASM_SCHEDULE`).
//! Strictly stays inside a single basic block, never crosses `barriers::is_asm_barrier`,
//! `barriers::is_capability_op`, labels, directives, branches, jumps, calls, or memory
//! accesses, and checks all RAW/WAR/WAW register dependencies before hoisting an
//! independent pure scalar ALU instruction into a load-use stall slot.

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::node::NO_NODE;
use cap_common::system::system::System;
use cap_common::text::words::one_of;

use crate::barriers;
use crate::registers::{self, Class};
use crate::rules;

use super::Assembly;

const LOAD_OPS: [&[u8]; 12] = [
    b"lb",
    b"lbu",
    b"lh",
    b"lhu",
    b"lw",
    b"lwu",
    b"ld",
    b"lc",
    b"ly",
    b"c.lw",
    b"c.ld",
    b"c.ly",
];

const PURE_ALU_OPS: [&[u8]; 25] = [
    b"add",
    b"addi",
    b"addw",
    b"addiw",
    b"sub",
    b"subw",
    b"and",
    b"andi",
    b"or",
    b"ori",
    b"xor",
    b"xori",
    b"sll",
    b"slli",
    b"srl",
    b"srli",
    b"sra",
    b"srai",
    b"slt",
    b"slti",
    b"sltu",
    b"sltiu",
    b"li",
    b"mv",
    b"lui",
];

const WINDOW: usize = 5;

impl Assembly {
    fn can_hoist_past(&mut self, system: &mut System, mid: u32, cand: u32) -> Result<bool, Error> {
        let mh = self.head(system, mid)?;
        let mw = mh.get();
        if barriers::is_asm_barrier(mw) || barriers::is_capability_op(mw) {
            return Ok(false);
        }
        let mclass = registers::class(mw);
        let m_dst = if mclass == Class::Write || mclass == Class::WriteLong {
            let op0 = self.operand(system, mid, 0)?;
            self.cap_or_int_register(system, op0)?
        } else if mclass == Class::Read {
            None
        } else {
            return Ok(false);
        };
        let c_op0 = self.operand(system, cand, 0)?;
        let c_dst = match self.cap_or_int_register(system, c_op0)? {
            Some(r) if r != 0 => r,
            _ => return Ok(false),
        };
        // WAW: `mid` and `cand` cannot write the same destination register.
        if m_dst == Some(c_dst) {
            return Ok(false);
        }
        // WAR: `mid` cannot read `c_dst`.
        if self.reads_any_reg(system, mid, mclass, c_dst)? {
            return Ok(false);
        }
        // RAW: `cand` cannot read `m_dst`.
        if let Some(md) = m_dst {
            if md != 0 && self.reads_any_reg(system, cand, Class::Write, md)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn is_load_insn(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        let h = self.head(system, i)?;
        Ok(one_of(h.get(), &LOAD_OPS))
    }

    fn is_pure_alu_insn(&mut self, system: &mut System, i: u32) -> Result<bool, Error> {
        let h = self.head(system, i)?;
        let hw = h.get();
        if !one_of(hw, &PURE_ALU_OPS) {
            return Ok(false);
        }
        // Never move instructions that touch `sp` (x2) to preserve frame unwind order.
        let op0 = self.operand(system, i, 0)?;
        if self.cap_or_int_register(system, op0)? == Some(2) {
            return Ok(false);
        }
        Ok(true)
    }

    fn reads_any_reg(
        &mut self,
        system: &mut System,
        i: u32,
        class: Class,
        r: u8,
    ) -> Result<bool, Error> {
        let f = self.form(system, i)?;
        let first = self.nodes.get(system, f.root)?.first;
        let mut at = self.nodes.get(system, first)?.next;
        let mut position = 0;
        while at != NO_NODE {
            let destination = position == 0 && (class == Class::Write || class == Class::WriteLong);
            if !destination && self.reads_node_reg(system, at, r)? {
                return Ok(true);
            }
            position += 1;
            at = self.nodes.get(system, at)?.next;
        }
        Ok(false)
    }

    fn reads_node_reg(&mut self, system: &mut System, node: u32, r: u8) -> Result<bool, Error> {
        let n = self.nodes.get(system, node)?;
        if n.kind != cap_common::lisp::kind::Kind::List {
            return Ok(self.cap_or_int_register(system, node)? == Some(r));
        }
        let mut at = n.first;
        while at != NO_NODE {
            if self.reads_node_reg(system, at, r)? {
                return Ok(true);
            }
            at = self.nodes.get(system, at)?.next;
        }
        Ok(false)
    }

    pub fn schedule(&mut self, system: &mut System) -> Result<(), Error> {
        let count = self.count();
        let mut i = 1u32;
        while i < count {
            if !self.can_fire() {
                break;
            }
            if self.deleted(system, i)?
                || !self.is_instruction(system, i)?
                || !self.is_load_insn(system, i)?
            {
                i += 1;
                continue;
            }
            let load_dst_node = self.operand(system, i, 0)?;
            let load_rd = match self.cap_or_int_register(system, load_dst_node)? {
                Some(r) if r != 0 => r,
                _ => {
                    i += 1;
                    continue;
                }
            };
            let use_idx = self.following(system, i)?;
            if use_idx >= count || !self.is_instruction(system, use_idx)? {
                i += 1;
                continue;
            }
            let uh = self.head(system, use_idx)?;
            let uw = uh.get();
            if barriers::is_asm_barrier(uw) || barriers::is_capability_op(uw) {
                i += 1;
                continue;
            }
            let uclass = registers::class(uw);
            if (uclass != Class::Write && uclass != Class::Read)
                || !self.reads_any_reg(system, use_idx, uclass, load_rd)?
            {
                i += 1;
                continue;
            }

            // Look ahead inside the same basic block for an independent pure ALU filler.
            let mut slot = [0u32; WINDOW];
            let mut slen = 0usize;
            let mut cur = use_idx;
            let mut filler: Option<usize> = None;
            while cur < count && slen < WINDOW {
                if !self.is_instruction(system, cur)? {
                    break;
                }
                let ch = self.head(system, cur)?;
                let cw = ch.get();
                if barriers::is_asm_barrier(cw) || barriers::is_capability_op(cw) {
                    break;
                }
                let cclass = registers::class(cw);
                if cclass != Class::Write && cclass != Class::Read {
                    break;
                }
                if slen > 0
                    && self.is_pure_alu_insn(system, cur)?
                    && !self.reads_any_reg(system, cur, Class::Write, load_rd)?
                {
                    let mut ok = true;
                    let mut m = 0;
                    while m < slen {
                        if !self.can_hoist_past(system, slot[m], cur)? {
                            ok = false;
                            break;
                        }
                        m += 1;
                    }
                    if ok {
                        slot[slen] = cur;
                        filler = Some(slen);
                        break;
                    }
                }
                slot[slen] = cur;
                slen += 1;
                cur = self.following(system, cur)?;
            }

            if let Some(pos) = filler {
                // Rotate `slot[pos]` ahead of `slot[0..pos]` (directly into the load-use slot).
                let moved = self.form(system, slot[pos])?;
                let moved_id = self.nodes.get(system, moved.root)?.id;
                let mut m = pos;
                while m > 0 {
                    let prev = self.form(system, slot[m - 1])?;
                    self.set_form(system, slot[m], &prev)?;
                    m -= 1;
                }
                self.set_form(system, slot[0], &moved)?;
                self.provenance.link(
                    system,
                    &mut self.nodes,
                    moved.root,
                    rules::ASM_SCHEDULE,
                    moved_id,
                    Role::Contributing,
                )?;
                self.provenance
                    .fired(system, &mut self.nodes, moved.root, rules::ASM_SCHEDULE)?;
                self.fired += 1;
                i = slot[pos] + 1;
                continue;
            }
            i += 1;
        }
        Ok(())
    }
}
