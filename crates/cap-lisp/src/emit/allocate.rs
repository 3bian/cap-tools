// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::text::field::Field;
use cap_common::text::words::one_of;
use cap_common::window::hash_index::{DEFAULT_INDEX_PAGES, HashIndex, hash_bytes};
use cap_common::window::store::Store;
use cap_common_riscv::encoding::registers::{
    CALLEE_SAVED, FLOAT_CALLEE_SAVED, float_name, integer_name,
};
use cap_common_riscv::mnemonic::{is_branch, is_store};

const ABORT: [&[u8]; 6] = [
    b"jalr",
    b"jr",
    b"cjalr",
    b"cjr",
    b"label-address",
    b"tagbody",
];

const CALLER_REGS: [u8; 6] = [10, 11, 12, 13, 14, 5];

const CAP_BIT: u32 = 1 << 31;

const CAP_REMAT_NO: u32 = NON_FLOAT;

const CAP_REMAT_OK: u32 = FLOAT_SEEN;

const CAP_REMAT_SLOT_MAX: u32 = 255;

const FLOAT_DOUBLE: u32 = 32;

const FLOAT_SEEN: u32 = 8;

const FLOAT_SINGLE: u32 = 64;

const GC_ITEMS: usize = 4096;

const GC_TABLE: usize = 8192;

const GIVEN: u32 = 15;

const INTERVAL: usize = 12;

const IS_CALLER_ALLOC: u32 = 256;

const IS_FLOAT_ALLOC: u32 = 128;

const IS_SLOT_REMAP: u32 = 512;

const LABEL_JUMPS: [&[u8]; 3] = [b"jal", b"j", b"cjal"];

const LAST_REUSABLE: u32 = 1024;

const LINE: usize = 16384;

const MIN_ARG_MASK: u32 = 7 << MIN_ARG_SHIFT;

const MIN_ARG_SHIFT: u32 = 12;

const MOST: u32 = 1 << 20;

const NON_FLOAT: u32 = 16;

const OWN: [&[u8]; 19] = [
    b"param",
    b"slot",
    b"result",
    b"label",
    b"loc",
    b"call",
    b"return",
    b"return-address",
    b"va-start-ptr",
    b"cmpxchg.w",
    b"cmpxchg.d",
    b"cmpxchg.m",
    b"cmpxchg.y",
    b"cmpxchg.c",
    b"vnot.v",
    b"function",
    b"asm-operands",
    b"scope-push",
    b"scope-pop",
];

const OWNED: u32 = 2;

const REGALLOC_INTERVAL_CAP: u32 = 16384;

const REGALLOC_STEP_CAP: u64 = 2_000_000;

const SEEN: u32 = 1;

const SINGLE_CALL_ARG: u32 = 2048;

const SLOT_POOL: usize = 512;

const TOKENS: usize = 512;

const USED_FIRST: u32 = 4;

pub struct Allocate {
    text: Bytes,
    lines: Store,
    intervals: Store,
    cap_intervals: Store,
    labels: Store,
    label_index: HashIndex,
    jumps: Store,
    loops: Store,
    clobbers: [u32; 4096],
    clobber_count: usize,
    gc_hashes: [u64; GC_ITEMS],
    gc_head: [u32; GC_ITEMS],
    gc_live: [u8; GC_ITEMS],
    gc_table: [u16; GC_TABLE],
    gc_count: usize,
    gc_edges: Store,
    gc_enabled: bool,
    starts: Store,
    order: Store,
    registers: usize,
    xlen: u64,
    entry_align: u64,
    line: [u8; LINE],
    out: [u8; 65536],
    out_length: usize,
}

struct Tokens {
    start: [u16; TOKENS],
    end: [u16; TOKENS],
    count: usize,
}

impl Allocate {
    fn analyse(
        &mut self,
        system: &mut System,
        orig_max_int: u32,
        orig_max_cap: u32,
        init_caller_busy: [u64; 6],
    ) -> Result<bool, Error> {
        let w = Error::Window;
        self.intervals.truncate(0);
        self.cap_intervals.truncate(0);
        self.labels.truncate(0);
        self.jumps.truncate(0);
        self.loops.truncate(0);
        self.clobber_count = 0;
        let count = self.lines.length();
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        let mut most_int = 0u32;
        let mut most_cap = 0u32;
        let mut has_float_result = false;
        let mut has_asm = false;
        let mut has_dynamic_sp = false;
        let mut max_slot_align = 1u64;
        let mut prev_addr_tok = [0u8; 24];
        let mut prev_addr_len = 0usize;
        let mut i = 0u64;
        while i < count {
            let n = match self.load(system, i)? {
                Some(n) => n,
                None => return Ok(false),
            };
            let line = self.line;
            let line = &line[..n];
            tokens(line, &mut t);
            if t.count == 0 || t.count == TOKENS {
                if t.count == TOKENS {
                    return Ok(false);
                }
                i += 1;
                continue;
            }
            let head = &line[t.start[0] as usize..t.end[0] as usize];
            if one_of(head, &ABORT) {
                return Ok(false);
            }
            if head == b"asm-text" || head == b"asm-operands" {
                has_asm = true;
            }
            if t.count >= 2
                && &line[t.start[1] as usize..t.end[1] as usize] == b"sp"
                && (head == b"add"
                    || head == b"addi"
                    || head == b"sub"
                    || head == b"cincaddr"
                    || head == b"cincaddrimm"
                    || head == b"cmove"
                    || head == b"yadd"
                    || head == b"yaddi"
                    || head == b"ymv")
            {
                has_dynamic_sp = true;
            }
            if (head == b"slot" || head == b"param") && t.count >= 4 {
                let aw = &line[t.start[3] as usize..t.end[3] as usize];
                let mut a = 0u64;
                let mut ai = 0;
                let mut ok = !aw.is_empty();
                while ai < aw.len() {
                    if aw[ai].is_ascii_digit() {
                        a = a.saturating_mul(10).saturating_add((aw[ai] - b'0') as u64);
                    } else {
                        ok = false;
                        break;
                    }
                    ai += 1;
                }
                if ok && a > max_slot_align {
                    max_slot_align = a;
                }
            }
            if head == b"result" && t.count >= 2 {
                let rk = &line[t.start[1] as usize..t.end[1] as usize];
                if rk == b"float" || (rk == b"flat" && has_bytes(line, b"float")) {
                    has_float_result = true;
                }
            }
            if is_clobber_head(head) {
                if self.clobber_count >= self.clobbers.len() {
                    return Ok(false);
                }
                self.clobbers[self.clobber_count] = i as u32;
                self.clobber_count += 1;
            }
            let owned = one_of(head, &OWN) || head.starts_with(b".");
            let cheriot_pair_ok = self.xlen == 4 && self.registers <= 2;
            let ret_unowned = head == b"return"
                && !has_float_result
                && (t.count == 2 || (cheriot_pair_ok && t.count == 3));
            let mut call_arg_k = usize::MAX;
            let mut call_multi_args = false;
            let mut call_bracket_end = 0usize;
            let mut call_res_k = usize::MAX;
            let mut call_multi_res = false;
            if head == b"call" && t.count >= 2 {
                let mut bracket_end = line.len();
                let mut bi = t.end[1] as usize;
                while bi < line.len() {
                    if line[bi] == b']' {
                        bracket_end = bi;
                        break;
                    }
                    bi += 1;
                }
                call_bracket_end = bracket_end;
                let callee_word = &line[t.start[1] as usize..t.end[1] as usize];
                let direct_call = integer_register(callee_word).is_none()
                    && capability_register(callee_word).is_none();
                if direct_call && bracket_end < line.len() {
                    let mut bad_arg = false;
                    let mut arg_regs = 0usize;
                    let mut arg_idx = usize::MAX;
                    let mut ak = 2;
                    while ak < t.count && (t.start[ak] as usize) < bracket_end {
                        let aw = &line[t.start[ak] as usize..t.end[ak] as usize];
                        if aw == b"float" || aw == b"pair" || aw == b"va" {
                            bad_arg = true;
                        } else if integer_register(aw).is_some()
                            || capability_register(aw).is_some()
                        {
                            arg_regs += 1;
                            arg_idx = ak;
                        }
                        ak += 1;
                    }
                    if !bad_arg && arg_regs == 1 && arg_idx > 2 {
                        let prev =
                            &line[t.start[arg_idx - 1] as usize..t.end[arg_idx - 1] as usize];
                        if prev == b"int" || prev == b"cap" {
                            call_arg_k = arg_idx;
                        }
                    } else if !bad_arg && arg_regs > 1 {
                        call_multi_args = true;
                    }
                }
                if bracket_end < line.len() {
                    let mut bad_res = false;
                    let mut res_regs = 0usize;
                    let mut res_idx = usize::MAX;
                    let mut rk = 2;
                    while rk < t.count {
                        if (t.start[rk] as usize) > bracket_end {
                            let rw = &line[t.start[rk] as usize..t.end[rk] as usize];
                            if rw == b"float" || rw == b"pair" {
                                bad_res = true;
                            } else if integer_register(rw).is_some()
                                || capability_register(rw).is_some()
                            {
                                res_regs += 1;
                                res_idx = rk;
                            }
                        }
                        rk += 1;
                    }
                    if !bad_res && res_regs == 1 && res_idx > 2 {
                        let prev =
                            &line[t.start[res_idx - 1] as usize..t.end[res_idx - 1] as usize];
                        if prev == b"int" || prev == b"cap" {
                            call_res_k = res_idx;
                        }
                    } else if !bad_res && res_regs == 2 && cheriot_pair_ok {
                        call_multi_res = true;
                    }
                }
            }
            let mut record = [0u8; 16];
            if head == b"label" && t.count >= 2 {
                let mut lr = [0u8; 8];
                self.lines.get(system, i, &mut lr).map_err(w)?;
                Field::put32(&mut record, 0, i as u32);
                let off = Field::get32(&lr, 0) as u64 + t.start[1] as u64;
                record[4..12].copy_from_slice(&off.to_le_bytes());
                Field::put32(&mut record, 12, (t.end[1] - t.start[1]) as u32);
                self.labels.add(system, &record).map_err(w)?;
            }
            if (is_branch(head) || one_of(head, &LABEL_JUMPS)) && t.count >= 2 {
                let last = t.count - 1;
                let mut lr = [0u8; 8];
                self.lines.get(system, i, &mut lr).map_err(w)?;
                Field::put32(&mut record, 0, i as u32);
                let off = Field::get32(&lr, 0) as u64 + t.start[last] as u64;
                record[4..12].copy_from_slice(&off.to_le_bytes());
                Field::put32(&mut record, 12, (t.end[last] - t.start[last]) as u32);
                self.jumps.add(system, &record).map_err(w)?;
            }
            let defines = !owned && !is_store(head) && head != b"jal" && !head.starts_with(b"b");
            let fmv_kind = if t.count == 3 {
                is_float_move_head(head)
            } else {
                None
            };
            let mut k = 1;
            let mut multi_arg_pos = 0u32;
            let mut multi_res_pos = 0u32;
            while k < t.count {
                let word = &line[t.start[k] as usize..t.end[k] as usize];
                let is_multi_arg =
                    call_multi_args && k > 2 && (t.start[k] as usize) < call_bracket_end && {
                        let prev = &line[t.start[k - 1] as usize..t.end[k - 1] as usize];
                        prev == b"int" || prev == b"cap"
                    };
                let is_multi_res =
                    call_multi_res && k > 2 && (t.start[k] as usize) > call_bracket_end && {
                        let prev = &line[t.start[k - 1] as usize..t.end[k - 1] as usize];
                        prev == b"int" || prev == b"cap"
                    };
                let is_ret_second = ret_unowned && t.count == 3 && k == 2;
                let arg_min_g = if is_multi_arg {
                    let pos = if multi_arg_pos >= 5 { 5 } else { multi_arg_pos };
                    multi_arg_pos += 1;
                    pos
                } else if is_multi_res {
                    let pos = if multi_res_pos == 0 { 2 } else { 3 };
                    multi_res_pos += 1;
                    pos
                } else if is_ret_second {
                    1
                } else {
                    0
                };
                let tok_owned = owned
                    && !(ret_unowned && (k == 1 || (t.count == 3 && k == 2)))
                    && !(head == b"call"
                        && (k == call_arg_k || k == call_res_k || is_multi_arg || is_multi_res));
                let asm_out_def = head == b"asm-operands" && k >= 3 && {
                    let prev2 = &line[t.start[k - 2] as usize..t.end[k - 2] as usize];
                    let prev3 = &line[t.start[k - 3] as usize..t.end[k - 3] as usize];
                    prev3 == b"out" || prev2 == b"out"
                };
                let tok_defines = (defines && k == 1)
                    || (head == b"call" && (t.start[k] as usize) > call_bracket_end)
                    || asm_out_def;
                if let Some(v) = integer_register(word)
                    && v > 0
                    && v < MOST
                {
                    let mut r = self.interval(system, v)?;
                    let mut flags = Field::get32(&r, 8);
                    if flags & SEEN == 0 {
                        flags |= SEEN;
                        Field::put32(&mut r, 0, i as u32);
                        if !tok_defines || v > orig_max_int {
                            flags |= USED_FIRST;
                        }
                    }
                    Field::put32(&mut r, 4, i as u32);
                    if tok_owned {
                        flags |= OWNED;
                    }
                    if is_multi_arg || is_multi_res || is_ret_second {
                        let cur_min = (flags & MIN_ARG_MASK) >> MIN_ARG_SHIFT;
                        if arg_min_g > cur_min {
                            flags = (flags & !MIN_ARG_MASK) | (arg_min_g << MIN_ARG_SHIFT);
                        }
                    }
                    if head == b"call" && k == call_arg_k {
                        flags |= SINGLE_CALL_ARG;
                    } else {
                        flags &= !SINGLE_CALL_ARG;
                    }
                    if !tok_defines && is_reusable_use_op(head) {
                        flags |= LAST_REUSABLE;
                    } else {
                        flags &= !LAST_REUSABLE;
                    }
                    match fmv_kind {
                        Some(is_double) => {
                            flags |= FLOAT_SEEN;
                            flags |= if is_double {
                                FLOAT_DOUBLE
                            } else {
                                FLOAT_SINGLE
                            };
                        }
                        None => {
                            flags |= NON_FLOAT;
                        }
                    }
                    Field::put32(&mut r, 8, flags);
                    self.set_interval(system, v, &r)?;
                    if v > most_int {
                        most_int = v;
                    }
                } else if let Some(v) = capability_register(word)
                    && v > 0
                    && v < MOST
                {
                    let mut r = self.cap_interval(system, v)?;
                    let mut flags = Field::get32(&r, 8);
                    if flags & SEEN == 0 {
                        flags |= SEEN;
                        Field::put32(&mut r, 0, i as u32);
                        if !tok_defines || v > orig_max_cap {
                            flags |= USED_FIRST;
                        }
                    }
                    Field::put32(&mut r, 4, i as u32);
                    if tok_owned {
                        flags |= OWNED;
                    }
                    if is_multi_arg || is_multi_res || is_ret_second {
                        let cur_min = (flags & MIN_ARG_MASK) >> MIN_ARG_SHIFT;
                        if arg_min_g > cur_min {
                            flags = (flags & !MIN_ARG_MASK) | (arg_min_g << MIN_ARG_SHIFT);
                        }
                    }
                    if head == b"call" && k == call_arg_k {
                        flags |= SINGLE_CALL_ARG;
                    } else {
                        flags &= !SINGLE_CALL_ARG;
                    }
                    if !tok_defines && is_reusable_use_op(head) {
                        flags |= LAST_REUSABLE;
                    } else {
                        flags &= !LAST_REUSABLE;
                    }
                    if tok_defines {
                        let is_remat_def = if head == b"addr"
                            && k == 1
                            && t.count >= 4
                            && &line[t.start[2] as usize..t.end[2] as usize] == b"slot"
                        {
                            true
                        } else if head == b"csetboundsimm"
                            && k == 1
                            && t.count == 4
                            && prev_addr_len > 0
                            && line[t.start[2] as usize..t.end[2] as usize]
                                == prev_addr_tok[..prev_addr_len]
                        {
                            let iw = &line[t.start[3] as usize..t.end[3] as usize];
                            let mut iv = 0u64;
                            let mut ii = 0usize;
                            let mut iok = !iw.is_empty();
                            while ii < iw.len() {
                                if iw[ii].is_ascii_digit() {
                                    iv = iv
                                        .saturating_mul(10)
                                        .saturating_add((iw[ii] - b'0') as u64);
                                } else {
                                    iok = false;
                                    break;
                                }
                                ii += 1;
                            }
                            iok && iv <= 2047
                        } else {
                            false
                        };
                        if is_remat_def && (flags & (CAP_REMAT_OK | CAP_REMAT_NO) == 0) {
                            flags |= CAP_REMAT_OK;
                        } else {
                            flags = (flags & !CAP_REMAT_OK) | CAP_REMAT_NO;
                        }
                    }
                    Field::put32(&mut r, 8, flags);
                    self.set_cap_interval(system, v, &r)?;
                    if v > most_cap {
                        most_cap = v;
                    }
                }
                k += 1;
            }
            if head == b"addr"
                && t.count >= 4
                && &line[t.start[2] as usize..t.end[2] as usize] == b"slot"
            {
                let dst = &line[t.start[1] as usize..t.end[1] as usize];
                if dst.len() <= prev_addr_tok.len() {
                    prev_addr_tok[..dst.len()].copy_from_slice(dst);
                    prev_addr_len = dst.len();
                } else {
                    prev_addr_len = 0;
                }
            } else if head != b"loc" {
                prev_addr_len = 0;
            }
            i += 1;
        }
        if most_int.saturating_add(most_cap) > REGALLOC_INTERVAL_CAP {
            return Ok(false);
        }
        self.find_loops(system)?;
        let mut steps = 0u64;
        if !self.stretch(system, most_int, false, &mut steps)?
            || !self.stretch(system, most_cap, true, &mut steps)?
        {
            return Ok(false);
        }
        let max_s0_align = if self.entry_align < 8 {
            self.entry_align
        } else {
            8
        };
        self.scan(
            system,
            most_int,
            most_cap,
            count,
            has_asm,
            !has_dynamic_sp && max_slot_align <= max_s0_align,
            init_caller_busy,
            &mut steps,
        )?;
        Ok(true)
    }

    fn cap_interval(&mut self, system: &mut System, n: u32) -> Result<[u8; INTERVAL], Error> {
        let mut r = [0u8; INTERVAL];
        if (n as u64) < self.cap_intervals.length() {
            self.cap_intervals
                .get(system, n as u64, &mut r)
                .map_err(Error::Window)?;
        }
        Ok(r)
    }

    fn emit(&mut self, system: &mut System, output: File, bytes: &[u8]) -> Result<(), Error> {
        if self.out_length + bytes.len() > self.out.len() {
            self.flush(system, output)?;
        }
        if bytes.len() > self.out.len() {
            return match system.write(output, bytes) {
                Ok(()) => Ok(()),
                Err(e) => Err(Error::Window(cap_common::window::error::Error::System(e))),
            };
        }
        self.out[self.out_length..self.out_length + bytes.len()].copy_from_slice(bytes);
        self.out_length += bytes.len();
        Ok(())
    }

    fn find_loops(&mut self, system: &mut System) -> Result<(), Error> {
        let w = Error::Window;
        self.label_index.clear(system).map_err(w)?;
        let mut l = 0u64;
        while l < self.labels.length() {
            let mut lr = [0u8; 16];
            self.labels.get(system, l, &mut lr).map_err(w)?;
            let at = Field::get32(&lr, 0);
            let loff =
                u64::from_le_bytes([lr[4], lr[5], lr[6], lr[7], lr[8], lr[9], lr[10], lr[11]]);
            let llen = Field::get32(&lr, 12) as usize;
            if llen <= 256 {
                let mut b = [0u8; 256];
                self.text.copy(system, loff, &mut b[..llen]).map_err(w)?;
                let h = hash_bytes(&b[..llen]);
                self.label_index
                    .insert(system, h, l, at as u64)
                    .map_err(w)?;
            }
            l += 1;
        }
        let mut j = 0u64;
        while j < self.jumps.length() {
            let mut jr = [0u8; 16];
            self.jumps.get(system, j, &mut jr).map_err(w)?;
            let branch = Field::get32(&jr, 0);
            let joff =
                u64::from_le_bytes([jr[4], jr[5], jr[6], jr[7], jr[8], jr[9], jr[10], jr[11]]);
            let jlen = Field::get32(&jr, 12) as usize;
            if jlen <= 256 {
                let mut a = [0u8; 256];
                self.text.copy(system, joff, &mut a[..jlen]).map_err(w)?;
                let h = hash_bytes(&a[..jlen]);
                let mut probe = self.label_index.probe(h);
                while let Some((lbl_idx, at_val)) = self
                    .label_index
                    .probe_next(system, h, &mut probe)
                    .map_err(w)?
                {
                    let at = at_val as u32;
                    if at <= branch {
                        let mut lr = [0u8; 16];
                        self.labels.get(system, lbl_idx, &mut lr).map_err(w)?;
                        let loff = u64::from_le_bytes([
                            lr[4], lr[5], lr[6], lr[7], lr[8], lr[9], lr[10], lr[11],
                        ]);
                        let llen = Field::get32(&lr, 12) as usize;
                        if llen == jlen {
                            let mut b = [0u8; 256];
                            self.text.copy(system, loff, &mut b[..llen]).map_err(w)?;
                            if a[..jlen] == b[..llen] {
                                let mut loop_record = [0u8; 8];
                                Field::put32(&mut loop_record, 0, at);
                                Field::put32(&mut loop_record, 4, branch);
                                self.loops.add(system, &loop_record).map_err(w)?;
                            }
                        }
                    }
                }
            }
            j += 1;
        }
        Ok(())
    }

    pub fn finish(&mut self, system: &mut System) {
        self.text.finish(system);
        self.lines.finish(system);
        self.intervals.finish(system);
        self.cap_intervals.finish(system);
        self.labels.finish(system);
        self.label_index.finish(system);
        self.jumps.finish(system);
        self.loops.finish(system);
        self.gc_edges.finish(system);
        self.starts.finish(system);
        self.order.finish(system);
    }

    fn flush(&mut self, system: &mut System, output: File) -> Result<(), Error> {
        if self.out_length > 0 {
            let n = self.out_length;
            self.out_length = 0;
            if let Err(e) = system.write(output, &self.out[..n]) {
                return Err(Error::Window(cap_common::window::error::Error::System(e)));
            }
        }
        Ok(())
    }

    fn fold_slot_addrs(&mut self, system: &mut System) -> Result<(), Error> {
        const MAX_SLOTS: usize = 512;
        const SNAME: usize = 64;
        const VMAX: usize = 2048;
        let count = self.lines.length();
        let mut names = [[0u8; SNAME]; MAX_SLOTS];
        let mut lens = [0u8; MAX_SLOTS];
        let mut ssizes = [0u32; MAX_SLOTS];
        let mut scount = 0usize;

        let mut cap_defs = [0u16; VMAX];
        let mut def_kind = [0u8; VMAX];
        let mut def_slot = [u16::MAX; VMAX];
        let mut def_src = [0u16; VMAX];
        let mut def_off = [0u32; VMAX];
        let mut def_line = [u32::MAX; VMAX];

        if !self.fold_slot_addrs_scan(
            system,
            count,
            &mut names,
            &mut lens,
            &mut ssizes,
            &mut scount,
            &mut cap_defs,
            &mut def_kind,
            &mut def_slot,
            &mut def_src,
            &mut def_off,
            &mut def_line,
        )? || scount == 0
        {
            return Ok(());
        }

        let mut r_slot = [u16::MAX; VMAX];
        let mut r_off = [0u32; VMAX];
        let mut r_bnd = [u32::MAX; VMAX];
        if !Allocate::fold_slot_addrs_resolve(
            &ssizes,
            &cap_defs,
            &def_kind,
            &def_slot,
            &def_src,
            &def_off,
            &def_line,
            &mut r_slot,
            &mut r_off,
            &mut r_bnd,
        ) {
            return Ok(());
        }

        if !self.fold_slot_addrs_rewrite(
            system, count, &names, &lens, &ssizes, &r_slot, &r_off, &r_bnd,
        )? {
            return Ok(());
        }
        self.fold_slot_addrs_cleanup(
            system,
            count,
            scount,
            &names,
            &lens,
            &r_slot,
            &mut def_line,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn fold_slot_addrs_cleanup(
        &mut self,
        system: &mut System,
        count: u64,
        scount: usize,
        names: &[[u8; 64]; 512],
        lens: &[u8; 512],
        r_slot: &[u16; 2048],
        def_line: &mut [u32; 2048],
    ) -> Result<(), Error> {
        const MAX_SLOTS: usize = 512;
        const VMAX: usize = 2048;
        let w = Error::Window;
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        let mut dce_round = 0u8;
        while dce_round < 5 {
            let mut uses = [0u16; VMAX];
            let mut i = 0u64;
            while i < count {
                let mut record = [0u8; 8];
                self.lines.get(system, i, &mut record).map_err(w)?;
                let at = Field::get32(&record, 0) as u64;
                let n = (Field::get32(&record, 4) & !(1 << 31)) as usize;
                if n == 0 || n > LINE {
                    i += 1;
                    continue;
                }
                let mut line = [0u8; LINE];
                let n = self.text.copy(system, at, &mut line[..n]).map_err(w)?;
                tokens(&line[..n], &mut t);
                if t.count == 0 {
                    i += 1;
                    continue;
                }
                let head = &line[t.start[0] as usize..t.end[0] as usize];
                if head == b"loc" || head == b"label" || head == b"slot" || head == b"param" {
                    i += 1;
                    continue;
                }
                let skip_first = head == b"addr"
                    || head == b"csetboundsimm"
                    || head == b"cmove"
                    || head == b"cincaddrimm";
                let mut k = if skip_first { 2 } else { 1 };
                while k < t.count {
                    let tok = &line[t.start[k] as usize..t.end[k] as usize];
                    if let Some(bv) = capability_register(tok)
                        && (bv as usize) < VMAX
                    {
                        uses[bv as usize] = uses[bv as usize].saturating_add(1);
                    }
                    k += 1;
                }
                i += 1;
            }
            let mut deleted = false;
            let mut v = 1usize;
            while v < VMAX {
                if r_slot[v] != u16::MAX && uses[v] == 0 && def_line[v] != u32::MAX {
                    let z = [0u8; 8];
                    self.lines.set(system, def_line[v] as u64, &z).map_err(w)?;
                    def_line[v] = u32::MAX;
                    deleted = true;
                }
                v += 1;
            }
            if !deleted {
                break;
            }
            dce_round += 1;
        }

        // Same-block dead zero-store elimination: (sc zero (slot S OFF)) immediately
        // overwritten by (sc VAL (slot S OFF)) before any load/addr/call/control-flow.
        let mut z_line = [u32::MAX; MAX_SLOTS];
        let mut z_off = [0u32; MAX_SLOTS];
        let mut i = 0u64;
        while i < count {
            let mut record = [0u8; 8];
            self.lines.get(system, i, &mut record).map_err(w)?;
            let at = Field::get32(&record, 0) as u64;
            let n = (Field::get32(&record, 4) & !(1 << 31)) as usize;
            if n == 0 || n > LINE {
                i += 1;
                continue;
            }
            let mut line = [0u8; LINE];
            let n = self.text.copy(system, at, &mut line[..n]).map_err(w)?;
            tokens(&line[..n], &mut t);
            if t.count == 0 {
                i += 1;
                continue;
            }
            let head = &line[t.start[0] as usize..t.end[0] as usize];
            if head == b"loc" || head == b"scope-push" || head == b"scope-pop" {
                i += 1;
                continue;
            }
            if head == b"label"
                || head == b"call"
                || head == b"jal"
                || head == b"cjal"
                || head == b"return"
                || head == b"jump-table"
                || head == b"trap"
                || head.starts_with(b"b")
            {
                let mut si = 0usize;
                while si < scount {
                    z_line[si] = u32::MAX;
                    si += 1;
                }
                i += 1;
                continue;
            }
            if t.count == 5 && &line[t.start[2] as usize..t.end[2] as usize] == b"slot" {
                let sname = &line[t.start[3] as usize..t.end[3] as usize];
                let mut si = 0usize;
                while si < scount {
                    if lens[si] as usize == sname.len() && &names[si][..sname.len()] == sname {
                        let off = Allocate::parse_nonneg_u32(
                            &line[t.start[4] as usize..t.end[4] as usize],
                        );
                        if head == b"sc" && let Some(ov) = off {
                            let rw = &line[t.start[1] as usize..t.end[1] as usize];
                            if z_line[si] != u32::MAX && z_off[si] == ov {
                                let z = [0u8; 8];
                                self.lines.set(system, z_line[si] as u64, &z).map_err(w)?;
                                z_line[si] = u32::MAX;
                            }
                            if rw == b"zero" {
                                z_line[si] = i as u32;
                                z_off[si] = ov;
                            } else {
                                z_line[si] = u32::MAX;
                            }
                        } else {
                            z_line[si] = u32::MAX;
                        }
                        break;
                    }
                    si += 1;
                }
            }
            i += 1;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn fold_slot_addrs_resolve(
        ssizes: &[u32; 512],
        cap_defs: &[u16; 2048],
        def_kind: &[u8; 2048],
        def_slot: &[u16; 2048],
        def_src: &[u16; 2048],
        def_off: &[u32; 2048],
        def_line: &[u32; 2048],
        r_slot: &mut [u16; 2048],
        r_off: &mut [u32; 2048],
        r_bnd: &mut [u32; 2048],
    ) -> bool {
        const VMAX: usize = 2048;
        let mut any_resolved = false;
        let mut v = 1usize;
        while v < VMAX {
            if cap_defs[v] == 1 && def_kind[v] == 1 && def_slot[v] != u16::MAX {
                let si = def_slot[v] as usize;
                if ssizes[si] > 0 {
                    r_slot[v] = def_slot[v];
                    r_off[v] = def_off[v];
                    r_bnd[v] = u32::MAX;
                    any_resolved = true;
                }
            }
            v += 1;
        }
        if !any_resolved {
            return false;
        }
        let mut pass = 0u8;
        while pass < 6 {
            let mut progress = false;
            let mut v = 1usize;
            while v < VMAX {
                if cap_defs[v] == 1 && r_slot[v] == u16::MAX && def_kind[v] >= 2 {
                    let a = def_src[v] as usize;
                    if a < VMAX
                        && cap_defs[a] == 1
                        && r_slot[a] != u16::MAX
                        && def_line[a] < def_line[v]
                    {
                        if def_kind[v] == 2 {
                            r_slot[v] = r_slot[a];
                            r_off[v] = r_off[a];
                            r_bnd[v] = if def_off[v] < r_bnd[a] {
                                def_off[v]
                            } else {
                                r_bnd[a]
                            };
                            progress = true;
                        } else if def_kind[v] == 3 {
                            r_slot[v] = r_slot[a];
                            r_off[v] = r_off[a];
                            r_bnd[v] = r_bnd[a];
                            progress = true;
                        } else if def_kind[v] == 4 {
                            let delta = def_off[v];
                            if let Some(new_off) = r_off[a].checked_add(delta)
                                && (r_bnd[a] == u32::MAX || delta <= r_bnd[a])
                            {
                                r_slot[v] = r_slot[a];
                                r_off[v] = new_off;
                                r_bnd[v] = if r_bnd[a] == u32::MAX {
                                    u32::MAX
                                } else {
                                    r_bnd[a] - delta
                                };
                                progress = true;
                            }
                        }
                    }
                }
                v += 1;
            }
            if !progress {
                break;
            }
            pass += 1;
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn fold_slot_addrs_rewrite(
        &mut self,
        system: &mut System,
        count: u64,
        names: &[[u8; 64]; 512],
        lens: &[u8; 512],
        ssizes: &[u32; 512],
        r_slot: &[u16; 2048],
        r_off: &[u32; 2048],
        r_bnd: &[u32; 2048],
    ) -> Result<bool, Error> {
        const VMAX: usize = 2048;
        let w = Error::Window;
        let cap_size = (self.xlen * 2) as u32;
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        let mut rewrote = false;
        let mut i = 0u64;
        while i < count {
            let n = match self.load(system, i)? {
                Some(n) => n,
                None => return Ok(false),
            };
            let line = self.line;
            let line = &line[..n];
            tokens(line, &mut t);
            if t.count == 5 && &line[t.start[2] as usize..t.end[2] as usize] == b"mem" {
                let head = &line[t.start[0] as usize..t.end[0] as usize];
                let acc_sz = if head == b"lc" || head == b"sc" {
                    cap_size
                } else if head == b"ld" || head == b"sd" {
                    8
                } else if head == b"lw" || head == b"lwu" || head == b"sw" {
                    4
                } else if head == b"lh" || head == b"lhu" || head == b"sh" {
                    2
                } else if head == b"lb" || head == b"lbu" || head == b"sb" {
                    1
                } else {
                    0
                };
                if acc_sz > 0
                    && let Some(bv) = capability_register(
                        &line[t.start[3] as usize..t.end[3] as usize],
                    )
                    && (bv as usize) < VMAX
                    && r_slot[bv as usize] != u16::MAX
                    && let Some(off2) = Allocate::parse_nonneg_u32(
                        &line[t.start[4] as usize..t.end[4] as usize],
                    )
                {
                    let si = r_slot[bv as usize] as usize;
                    let total_off = r_off[bv as usize].saturating_add(off2);
                    let in_bnd = off2.saturating_add(acc_sz) <= r_bnd[bv as usize];
                    let in_slot = total_off.saturating_add(acc_sz) <= ssizes[si];
                    if in_bnd && in_slot {
                        let rw = &line[t.start[1] as usize..t.end[1] as usize];
                        let sname = &names[si][..lens[si] as usize];
                        let mut obuf = [0u8; 16];
                        let olen = cap_common::text::number::decimal(total_off as u64, &mut obuf);
                        let mut out = [0u8; LINE];
                        let mut ol = 0usize;
                        let need = 1 + head.len() + 1 + rw.len() + 7 + sname.len() + 1 + olen + 2;
                        if need <= LINE {
                            out[ol] = b'(';
                            ol += 1;
                            out[ol..ol + head.len()].copy_from_slice(head);
                            ol += head.len();
                            out[ol] = b' ';
                            ol += 1;
                            out[ol..ol + rw.len()].copy_from_slice(rw);
                            ol += rw.len();
                            out[ol..ol + 7].copy_from_slice(b" (slot ");
                            ol += 7;
                            out[ol..ol + sname.len()].copy_from_slice(sname);
                            ol += sname.len();
                            out[ol] = b' ';
                            ol += 1;
                            out[ol..ol + olen].copy_from_slice(&obuf[..olen]);
                            ol += olen;
                            out[ol..ol + 2].copy_from_slice(b"))");
                            ol += 2;
                            let new_at = self.text.length();
                            self.text.add(system, &out[..ol]).map_err(w)?;
                            let mut rec = [0u8; 8];
                            Field::put32(&mut rec, 0, new_at as u32);
                            Field::put32(&mut rec, 4, ol as u32);
                            self.lines.set(system, i, &rec).map_err(w)?;
                            rewrote = true;
                        }
                    }
                }
            }
            i += 1;
        }
        Ok(rewrote)
    }

    #[allow(clippy::too_many_arguments)]
    fn fold_slot_addrs_scan(
        &mut self,
        system: &mut System,
        count: u64,
        names: &mut [[u8; 64]; 512],
        lens: &mut [u8; 512],
        ssizes: &mut [u32; 512],
        scount: &mut usize,
        cap_defs: &mut [u16; 2048],
        def_kind: &mut [u8; 2048],
        def_slot: &mut [u16; 2048],
        def_src: &mut [u16; 2048],
        def_off: &mut [u32; 2048],
        def_line: &mut [u32; 2048],
    ) -> Result<bool, Error> {
        const MAX_SLOTS: usize = 512;
        const SNAME: usize = 64;
        const VMAX: usize = 2048;
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        let mut i = 0u64;
        while i < count {
            let n = match self.load(system, i)? {
                Some(n) => n,
                None => return Ok(false),
            };
            let line = self.line;
            let line = &line[..n];
            tokens(line, &mut t);
            if t.count == 0 || t.count == TOKENS {
                if t.count == TOKENS {
                    return Ok(false);
                }
                i += 1;
                continue;
            }
            let head = &line[t.start[0] as usize..t.end[0] as usize];
            if one_of(head, &ABORT) || head == b"asm-text" || head == b"asm-operands" {
                return Ok(false);
            }
            if t.count >= 2
                && &line[t.start[1] as usize..t.end[1] as usize] == b"sp"
                && (head == b"add"
                    || head == b"addi"
                    || head == b"sub"
                    || head == b"cincaddr"
                    || head == b"cincaddrimm"
                    || head == b"cmove"
                    || head == b"yadd"
                    || head == b"yaddi"
                    || head == b"ymv")
            {
                return Ok(false);
            }
            if (head == b"slot" || head == b"param") && t.count >= 4 {
                let sw = &line[t.start[1] as usize..t.end[1] as usize];
                let sz = match Allocate::parse_nonneg_u32(
                    &line[t.start[2] as usize..t.end[2] as usize],
                ) {
                    Some(v) => v,
                    None => 0,
                };
                if sw.len() <= SNAME {
                    let mut dup = false;
                    let mut si = 0;
                    while si < *scount {
                        if lens[si] as usize == sw.len() && &names[si][..sw.len()] == sw {
                            ssizes[si] = 0;
                            dup = true;
                            break;
                        }
                        si += 1;
                    }
                    if !dup && *scount < MAX_SLOTS {
                        names[*scount][..sw.len()].copy_from_slice(sw);
                        lens[*scount] = sw.len() as u8;
                        ssizes[*scount] = sz;
                        *scount += 1;
                    }
                }
                i += 1;
                continue;
            }
            if head == b"loc"
                || head == b"label"
                || head == b"function"
                || head == b"result"
                || head == b"scope-push"
                || head == b"scope-pop"
            {
                i += 1;
                continue;
            }
            if head == b"call" {
                let mut bracket_end = n;
                let mut bpos = 0usize;
                while bpos < n {
                    if line[bpos] == b']' {
                        bracket_end = bpos;
                        break;
                    }
                    bpos += 1;
                }
                let mut k = 1usize;
                while k < t.count {
                    let s = t.start[k] as usize;
                    if s > bracket_end {
                        let tok = &line[s..t.end[k] as usize];
                        if let Some(v) = capability_register(tok)
                            && (v as usize) < VMAX
                        {
                            cap_defs[v as usize] = cap_defs[v as usize].saturating_add(1);
                        }
                    }
                    k += 1;
                }
                i += 1;
                continue;
            }
            let is_ctrl = head == b"jal"
                || head == b"cjal"
                || head == b"return"
                || head == b"jump-table"
                || head == b"trap"
                || head.starts_with(b"b");
            let defines = !is_ctrl
                && head != b"sc"
                && head != b"sd"
                && head != b"sw"
                && head != b"sh"
                && head != b"sb"
                && head != b"sy"
                && head != b"fsd"
                && head != b"fsw";
            if defines && t.count >= 2 {
                let dtok = &line[t.start[1] as usize..t.end[1] as usize];
                if let Some(v) = capability_register(dtok)
                    && v > 0
                    && (v as usize) < VMAX
                {
                    let vi = v as usize;
                    cap_defs[vi] = cap_defs[vi].saturating_add(1);
                    if cap_defs[vi] == 1 {
                        if head == b"addr"
                            && t.count == 5
                            && &line[t.start[2] as usize..t.end[2] as usize] == b"slot"
                            && let Some(off) = Allocate::parse_nonneg_u32(
                                &line[t.start[4] as usize..t.end[4] as usize],
                            )
                        {
                            let sname = &line[t.start[3] as usize..t.end[3] as usize];
                            let mut si = 0usize;
                            while si < *scount {
                                if lens[si] as usize == sname.len()
                                    && &names[si][..sname.len()] == sname
                                {
                                    if ssizes[si] > 0 {
                                        def_kind[vi] = 1;
                                        def_slot[vi] = si as u16;
                                        def_off[vi] = off;
                                        def_line[vi] = i as u32;
                                    }
                                    break;
                                }
                                si += 1;
                            }
                        } else if head == b"csetboundsimm"
                            && t.count == 4
                            && let Some(a) = capability_register(
                                &line[t.start[2] as usize..t.end[2] as usize],
                            )
                            && a > 0
                            && (a as usize) < VMAX
                            && a != v
                            && let Some(imm) = Allocate::parse_nonneg_u32(
                                &line[t.start[3] as usize..t.end[3] as usize],
                            )
                        {
                            def_kind[vi] = 2;
                            def_src[vi] = a as u16;
                            def_off[vi] = imm;
                            def_line[vi] = i as u32;
                        } else if head == b"cmove"
                            && t.count == 3
                            && let Some(a) = capability_register(
                                &line[t.start[2] as usize..t.end[2] as usize],
                            )
                            && a > 0
                            && (a as usize) < VMAX
                            && a != v
                        {
                            def_kind[vi] = 3;
                            def_src[vi] = a as u16;
                            def_line[vi] = i as u32;
                        } else if head == b"cincaddrimm"
                            && t.count == 4
                            && let Some(a) = capability_register(
                                &line[t.start[2] as usize..t.end[2] as usize],
                            )
                            && a > 0
                            && (a as usize) < VMAX
                            && a != v
                            && let Some(delta) = Allocate::parse_nonneg_u32(
                                &line[t.start[3] as usize..t.end[3] as usize],
                            )
                        {
                            def_kind[vi] = 4;
                            def_src[vi] = a as u16;
                            def_off[vi] = delta;
                            def_line[vi] = i as u32;
                        }
                    }
                }
            }
            i += 1;
        }
        Ok(true)
    }

    fn gc_add_edge(&mut self, system: &mut System, from: usize, to_hash: u64) -> Result<(), Error> {
        let mut rec = [0u8; 12];
        rec[..8].copy_from_slice(&to_hash.to_le_bytes());
        Field::put32(&mut rec, 8, self.gc_head[from]);
        let idx = self.gc_edges.length() as u32;
        self.gc_edges.add(system, &rec).map_err(Error::Window)?;
        self.gc_head[from] = idx;
        Ok(())
    }

    fn gc_add_item(&mut self, h: u64, is_root: bool) -> Option<usize> {
        if let Some(id) = self.gc_find(h) {
            if is_root {
                self.gc_live[id] = 1;
            }
            return Some(id);
        }
        if self.gc_count >= GC_ITEMS {
            self.gc_enabled = false;
            return None;
        }
        let id = self.gc_count;
        self.gc_count += 1;
        self.gc_hashes[id] = h;
        self.gc_head[id] = u32::MAX;
        self.gc_live[id] = if is_root { 1 } else { 0 };
        let mask = GC_TABLE - 1;
        let mut idx = (h as usize) & mask;
        let mut step = 0;
        while step < GC_TABLE {
            if self.gc_table[idx] == 0 {
                self.gc_table[idx] = (id + 1) as u16;
                return Some(id);
            }
            idx = (idx + 1) & mask;
            step += 1;
        }
        self.gc_enabled = false;
        None
    }

    fn gc_find(&self, h: u64) -> Option<usize> {
        let mask = GC_TABLE - 1;
        let mut idx = (h as usize) & mask;
        let mut step = 0;
        while step < GC_TABLE {
            let e = self.gc_table[idx];
            if e == 0 {
                return None;
            }
            let id = (e - 1) as usize;
            if self.gc_hashes[id] == h {
                return Some(id);
            }
            idx = (idx + 1) & mask;
            step += 1;
        }
        None
    }

    fn gc_is_live(&self, name: &[u8]) -> bool {
        if !self.gc_enabled {
            return true;
        }
        match self.gc_find(fnv1a(name)) {
            Some(id) => self.gc_live[id] != 0,
            None => true,
        }
    }

    fn gc_scan_file(&mut self, system: &mut System, input: File) -> Result<(), Error> {
        self.gc_count = 0;
        self.gc_edges.truncate(0);
        let mut ti = 0;
        while ti < GC_TABLE {
            self.gc_table[ti] = 0;
            ti += 1;
        }
        self.gc_enabled = true;
        let mut chunk = [0u8; 4096];
        let mut length = 0usize;
        let mut cur_fn: Option<usize> = None;
        let mut cur_global: Option<usize> = None;
        let mut is_c_module = false;
        let mut root_refs = [0u64; 2048];
        let mut root_ref_count = 0usize;
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        loop {
            let n = match system.read(input, &mut chunk) {
                Ok(n) => n,
                Err(e) => return Err(Error::Window(cap_common::window::error::Error::System(e))),
            };
            let mut i = 0;
            while i < n {
                let b = chunk[i];
                i += 1;
                if b != b'\n' {
                    if length < LINE {
                        self.line[length] = b;
                        length += 1;
                    }
                    continue;
                }
                let line = self.line;
                let text = &line[..length];
                length = 0;
                if !self.gc_enabled || text.is_empty() {
                    continue;
                }
                tokens(text, &mut t);
                if t.count == 0 {
                    continue;
                }
                let head = &text[t.start[0] as usize..t.end[0] as usize];
                if head == b"ns" {
                    is_c_module =
                        has_bytes(text, b":language :c") || has_bytes(text, b":language :c++");
                } else if head == b"function" && t.count >= 2 {
                    let name = &text[t.start[1] as usize..t.end[1] as usize];
                    cur_global = None;
                    cur_fn =
                        self.gc_add_item(fnv1a(name), is_root_function(name, text, is_c_module));
                } else if head == b"end-function" {
                    cur_fn = None;
                } else if head == b"global" && t.count >= 2 {
                    let name = &text[t.start[1] as usize..t.end[1] as usize];
                    cur_fn = None;
                    cur_global = self.gc_add_item(fnv1a(name), is_root_global(name, text));
                } else if (head == b"address" || head == b"capability") && t.count >= 2 {
                    if let Some(g) = cur_global {
                        let tok1 = &text[t.start[1] as usize..t.end[1] as usize];
                        let sym = if tok1 == b"+" && t.count >= 3 {
                            &text[t.start[2] as usize..t.end[2] as usize]
                        } else {
                            tok1
                        };
                        self.gc_add_edge(system, g, fnv1a(sym))?;
                    }
                } else if head == b"part" && t.count >= 3 {
                    let sub = &text[t.start[1] as usize..t.end[1] as usize];
                    let arr = &text[t.start[2] as usize..t.end[2] as usize];
                    if let Some(sid) = self.gc_add_item(fnv1a(sub), false) {
                        self.gc_add_edge(system, sid, fnv1a(arr))?;
                    }
                } else if head == b"bytes" {
                } else if head == b"defalias" && t.count >= 3 {
                    cur_global = None;
                    let last = t.count - 1;
                    let tgt = &text[t.start[last] as usize..t.end[last] as usize];
                    if root_ref_count < root_refs.len() {
                        root_refs[root_ref_count] = fnv1a(tgt);
                        root_ref_count += 1;
                    }
                } else if head == b"asm-text" || head == b"asm-global" {
                    if cur_fn.is_none() {
                        cur_global = None;
                    }
                    let mut p = 0;
                    while p < text.len() {
                        if is_ident_byte(text[p]) {
                            let s = p;
                            while p < text.len() && is_ident_byte(text[p]) {
                                p += 1;
                            }
                            if p - s >= 2 {
                                let h = fnv1a(&text[s..p]);
                                if let Some(f) = cur_fn {
                                    self.gc_add_edge(system, f, h)?;
                                } else if root_ref_count < root_refs.len() {
                                    root_refs[root_ref_count] = h;
                                    root_ref_count += 1;
                                }
                            }
                        } else {
                            p += 1;
                        }
                    }
                } else if let Some(f) = cur_fn {
                    if head == b"call" && t.count >= 2 {
                        let sym = &text[t.start[1] as usize..t.end[1] as usize];
                        if !sym.starts_with(b"%") {
                            self.gc_add_edge(system, f, fnv1a(sym))?;
                        }
                    } else if head == b"addr" && t.count >= 4 {
                        let kind = &text[t.start[2] as usize..t.end[2] as usize];
                        if kind == b"global" || kind == b"function" || kind == b"entry" {
                            let sym = &text[t.start[3] as usize..t.end[3] as usize];
                            self.gc_add_edge(system, f, fnv1a(sym))?;
                        }
                    }
                } else {
                    cur_global = None;
                }
            }
            if n == 0 {
                break;
            }
        }
        if system.seek(input, 0).is_err() {
            self.gc_enabled = false;
            return Ok(());
        }
        if !self.gc_enabled || self.gc_count == 0 {
            self.gc_enabled = false;
            return Ok(());
        }
        let mut r = 0;
        while r < root_ref_count {
            if let Some(id) = self.gc_find(root_refs[r]) {
                self.gc_live[id] = 1;
            }
            r += 1;
        }
        let mut queue = [0u16; GC_ITEMS];
        let mut qh = 0usize;
        let mut qt = 0usize;
        let mut id = 0;
        while id < self.gc_count {
            if self.gc_live[id] != 0 {
                queue[qt] = id as u16;
                qt += 1;
            }
            id += 1;
        }
        if qt == 0 {
            self.gc_enabled = false;
            return Ok(());
        }
        while qh < qt {
            let u = queue[qh] as usize;
            qh += 1;
            let mut e = self.gc_head[u];
            while e != u32::MAX {
                let mut rec = [0u8; 12];
                self.gc_edges
                    .get(system, e as u64, &mut rec)
                    .map_err(Error::Window)?;
                let target_h = u64::from_le_bytes([
                    rec[0], rec[1], rec[2], rec[3], rec[4], rec[5], rec[6], rec[7],
                ]);
                let next_e = Field::get32(&rec, 8);
                if let Some(v) = self.gc_find(target_h)
                    && self.gc_live[v] == 0
                {
                    self.gc_live[v] = 1;
                    queue[qt] = v as u16;
                    qt += 1;
                }
                e = next_e;
            }
        }
        Ok(())
    }

    fn get_any_interval(
        &mut self,
        system: &mut System,
        cap: bool,
        n: u32,
    ) -> Result<[u8; INTERVAL], Error> {
        if cap {
            self.cap_interval(system, n)
        } else {
            self.interval(system, n)
        }
    }

    fn interval(&mut self, system: &mut System, n: u32) -> Result<[u8; INTERVAL], Error> {
        let mut r = [0u8; INTERVAL];
        if (n as u64) < self.intervals.length() {
            self.intervals
                .get(system, n as u64, &mut r)
                .map_err(Error::Window)?;
        }
        Ok(r)
    }

    fn load(&mut self, system: &mut System, i: u64) -> Result<Option<usize>, Error> {
        let mut record = [0u8; 8];
        self.lines
            .get(system, i, &mut record)
            .map_err(Error::Window)?;
        let at = Field::get32(&record, 0) as u64;
        let n = Field::get32(&record, 4);
        if n & (1 << 31) != 0 {
            return Ok(None);
        }
        let n = n as usize;
        let mut line = [0u8; LINE];
        self.text
            .copy(system, at, &mut line[..n])
            .map_err(Error::Window)?;
        self.line[..n].copy_from_slice(&line[..n]);
        Ok(Some(n))
    }

    pub fn new(
        system: &mut System,
        directory: &[u8],
        registers: usize,
        xlen: u64,
        entry_align: u64,
    ) -> Result<Allocate, Error> {
        let w = Error::Window;
        Ok(Allocate {
            text: Bytes::new(system, directory, 4).map_err(w)?,
            lines: Store::new(system, directory, 8, 2).map_err(w)?,
            intervals: Store::new(system, directory, INTERVAL, 4).map_err(w)?,
            cap_intervals: Store::new(system, directory, INTERVAL, 4).map_err(w)?,
            labels: Store::new(system, directory, 16, 2).map_err(w)?,
            label_index: HashIndex::new(system, directory, DEFAULT_INDEX_PAGES).map_err(w)?,
            jumps: Store::new(system, directory, 16, 2).map_err(w)?,
            loops: Store::new(system, directory, 8, 2).map_err(w)?,
            clobbers: [0; 4096],
            clobber_count: 0,
            gc_hashes: [0; GC_ITEMS],
            gc_head: [u32::MAX; GC_ITEMS],
            gc_live: [0; GC_ITEMS],
            gc_table: [0; GC_TABLE],
            gc_count: 0,
            gc_edges: Store::new(system, directory, 12, 2).map_err(w)?,
            gc_enabled: false,
            starts: Store::new(system, directory, 4, 2).map_err(w)?,
            order: Store::new(system, directory, 4, 2).map_err(w)?,
            registers: if registers > 11 { 11 } else { registers },
            xlen,
            entry_align,
            line: [0; LINE],
            out: [0; 65536],
            out_length: 0,
        })
    }

    fn one_line(
        &mut self,
        system: &mut System,
        output: File,
        length: usize,
        long: bool,
        inside: bool,
        newline: bool,
    ) -> Result<bool, Error> {
        let w = Error::Window;
        let line = self.line;
        let text = &line[..length];
        if !inside && !text.starts_with(b"(function ") {
            self.emit(system, output, text)?;
            if newline {
                self.emit(system, output, b"\n")?;
            }
            return Ok(false);
        }
        if !inside {
            self.text.clear();
            self.lines.truncate(0);
        }
        let mut record = [0u8; 8];
        let at = self.text.length();
        record[..4].copy_from_slice(&(at as u32).to_le_bytes());
        let mark: u32 = if long { 1 << 31 } else { 0 };
        Field::put32(&mut record, 4, length as u32 | mark);
        self.lines.add(system, &record).map_err(w)?;
        self.text.add(system, text).map_err(w)?;
        if text.starts_with(b"(end-function") {
            self.write_function(system, output, true)?;
            return Ok(false);
        }
        Ok(true)
    }

    fn parse_nonneg_u32(tok: &[u8]) -> Option<u32> {
        if tok.is_empty() {
            return None;
        }
        let mut v = 0u64;
        let mut i = 0usize;
        while i < tok.len() {
            let b = tok[i];
            if !b.is_ascii_digit() {
                return None;
            }
            v = v.saturating_mul(10).saturating_add((b - b'0') as u64);
            if v > u32::MAX as u64 {
                return None;
            }
            i += 1;
        }
        Some(v as u32)
    }

    fn promote_slots(&mut self, system: &mut System) -> Result<(u32, u32, [u64; 6]), Error> {
        const MAX_SLOTS: usize = 256;
        const SNAME: usize = 64;
        let no_promo = (u32::MAX, u32::MAX, [0u64; 6]);
        let cap_size = (self.xlen * 2) as u8;
        let count = self.lines.length();
        let mut names = [[0u8; SNAME]; MAX_SLOTS];
        let mut lens = [0u8; MAX_SLOTS];
        let mut sizes = [0u8; MAX_SLOTS];
        let mut kinds = [0u8; MAX_SLOTS];
        let mut kinds_hi = [0u8; MAX_SLOTS];
        let mut param_reg = [255u8; MAX_SLOTS];
        let mut param_cls = [0u8; MAX_SLOTS];
        let mut stores = [0u16; MAX_SLOTS];
        let mut loads = [0u16; MAX_SLOTS];
        let mut stores_hi = [0u16; MAX_SLOTS];
        let mut loads_hi = [0u16; MAX_SLOTS];
        let mut refs = [0u16; MAX_SLOTS];
        let mut decl_line = [0u32; MAX_SLOTS];
        let mut first_store = [u32::MAX; MAX_SLOTS];
        let mut first_load = [u32::MAX; MAX_SLOTS];
        let mut first_store_hi = [u32::MAX; MAX_SLOTS];
        let mut first_load_hi = [u32::MAX; MAX_SLOTS];
        let mut vregs = [0u32; MAX_SLOTS];
        let mut vregs_hi = [0u32; MAX_SLOTS];
        let mut scount = 0usize;
        let mut overflow = false;
        let mut allow_params = true;
        let mut param_stopped = false;
        let mut next_arg_reg = 0u8;
        let mut insert_at = 0u64;
        let mut max_int = 0u32;
        let mut max_cap = 0u32;
        let w = Error::Window;
        self.labels.truncate(0);
        self.jumps.truncate(0);
        self.loops.truncate(0);
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        let mut i = 0u64;
        while i < count {
            let n = match self.load(system, i)? {
                Some(n) => n,
                None => return Ok(no_promo),
            };
            let line = self.line;
            let line = &line[..n];
            tokens(line, &mut t);
            if t.count == 0 || t.count == TOKENS {
                if t.count == TOKENS {
                    return Ok(no_promo);
                }
                i += 1;
                continue;
            }
            let head = &line[t.start[0] as usize..t.end[0] as usize];
            if one_of(head, &ABORT) || head == b"asm-text" || head == b"asm-operands" {
                return Ok(no_promo);
            }
            if head == b"function"
                && (has_bytes(line, b":naked true") || has_bytes(line, b":variadic true"))
            {
                allow_params = false;
            }
            if head == b"va-start-ptr" {
                allow_params = false;
            }
            if head == b"label" && t.count >= 2 {
                let mut lr = [0u8; 8];
                let mut record = [0u8; 16];
                self.lines.get(system, i, &mut lr).map_err(w)?;
                Field::put32(&mut record, 0, i as u32);
                let off = Field::get32(&lr, 0) as u64 + t.start[1] as u64;
                record[4..12].copy_from_slice(&off.to_le_bytes());
                Field::put32(&mut record, 12, (t.end[1] - t.start[1]) as u32);
                self.labels.add(system, &record).map_err(w)?;
            }
            if (is_branch(head) || one_of(head, &LABEL_JUMPS)) && t.count >= 2 {
                let last = t.count - 1;
                let mut lr = [0u8; 8];
                let mut record = [0u8; 16];
                self.lines.get(system, i, &mut lr).map_err(w)?;
                Field::put32(&mut record, 0, i as u32);
                let off = Field::get32(&lr, 0) as u64 + t.start[last] as u64;
                record[4..12].copy_from_slice(&off.to_le_bytes());
                Field::put32(&mut record, 12, (t.end[last] - t.start[last]) as u32);
                self.jumps.add(system, &record).map_err(w)?;
            }
            if head == b"function" || head == b"param" || head == b"result" {
                insert_at = i + 1;
            }
            if (head == b"slot" || head == b"param") && t.count >= 4 {
                let sw = &line[t.start[1] as usize..t.end[1] as usize];
                let szw = &line[t.start[2] as usize..t.end[2] as usize];
                let mut preg = 255u8;
                let mut pcls = 0u8;
                let sz: u8 = if head == b"param" {
                    let cw = if t.count >= 5 {
                        &line[t.start[4] as usize..t.end[4] as usize]
                    } else {
                        b""
                    };
                    if !param_stopped && cw == b"int" {
                        let r = next_arg_reg;
                        next_arg_reg = next_arg_reg.saturating_add(1);
                        if r < 6 {
                            let s = if szw == b"1" {
                                1
                            } else if szw == b"4" && self.xlen == 4 {
                                4
                            } else if szw == b"8" && self.xlen == 8 {
                                8
                            } else {
                                0
                            };
                            if s != 0 {
                                preg = r;
                                pcls = 1;
                            }
                            s
                        } else {
                            param_stopped = true;
                            0
                        }
                    } else if !param_stopped && cw == b"cap" {
                        let r = next_arg_reg;
                        next_arg_reg = next_arg_reg.saturating_add(1);
                        if r < 6 {
                            let s = if (szw == b"8" && cap_size == 8)
                                || (szw == b"16" && cap_size == 16)
                            {
                                cap_size
                            } else {
                                0
                            };
                            if s != 0 {
                                preg = r;
                                pcls = 2;
                            }
                            s
                        } else {
                            param_stopped = true;
                            0
                        }
                    } else if cw == b"nothing" || cw == b"none" || cw == b"float" {
                        0
                    } else if !param_stopped && cw == b"flat" {
                        let first_r = next_arg_reg;
                        let mut field_cnt = 0u8;
                        let mut only_kind = 0u8;
                        let mut fk = 5;
                        while fk < t.count {
                            let fw = &line[t.start[fk] as usize..t.end[fk] as usize];
                            if fw == b"int" || fw == b"cap" || fw == b"float" {
                                field_cnt = field_cnt.saturating_add(1);
                                if fw == b"int" {
                                    only_kind = 1;
                                    next_arg_reg = next_arg_reg.saturating_add(1);
                                } else if fw == b"cap" {
                                    only_kind = 2;
                                    next_arg_reg = next_arg_reg.saturating_add(1);
                                } else {
                                    only_kind = 0;
                                }
                            }
                            fk += 1;
                        }
                        if next_arg_reg >= 6 {
                            param_stopped = true;
                        }
                        if field_cnt == 1
                            && first_r < 6
                            && t.count == 8
                            && &line[t.start[6] as usize..t.end[6] as usize] == b"0"
                        {
                            let fsz = &line[t.start[7] as usize..t.end[7] as usize];
                            if only_kind == 2
                                && ((szw == b"8" && fsz == b"8" && cap_size == 8)
                                    || (szw == b"16" && fsz == b"16" && cap_size == 16))
                            {
                                preg = first_r;
                                pcls = 2;
                                cap_size
                            } else if only_kind == 1
                                && ((szw == b"4" && fsz == b"4" && self.xlen == 4)
                                    || (szw == b"8" && fsz == b"8" && self.xlen == 8))
                            {
                                preg = first_r;
                                pcls = 1;
                                self.xlen as u8
                            } else {
                                0
                            }
                        } else {
                            0
                        }
                    } else {
                        param_stopped = true;
                        0
                    }
                } else if szw == b"1" {
                    1
                } else if szw == b"4" {
                    4
                } else if szw == b"8" {
                    8
                } else if szw == b"16" {
                    16
                } else {
                    0
                };
                if sw.len() <= SNAME {
                    let mut dup = false;
                    let mut si = 0;
                    while si < scount {
                        if lens[si] as usize == sw.len() && &names[si][..sw.len()] == sw {
                            kinds[si] = 255;
                            refs[si] = refs[si].saturating_add(1);
                            dup = true;
                            break;
                        }
                        si += 1;
                    }
                    if !dup {
                        if scount < MAX_SLOTS {
                            names[scount][..sw.len()].copy_from_slice(sw);
                            lens[scount] = sw.len() as u8;
                            sizes[scount] = sz;
                            param_reg[scount] = preg;
                            param_cls[scount] = pcls;
                            decl_line[scount] = i as u32;
                            if sz == 0 {
                                kinds[scount] = 255;
                            }
                            scount += 1;
                        } else {
                            overflow = true;
                        }
                    }
                }
            }
            let mut k = 1;
            while k < t.count {
                let w = &line[t.start[k] as usize..t.end[k] as usize];
                if let Some(v) = integer_register(w) {
                    if v > max_int {
                        max_int = v;
                    }
                } else if let Some(v) = capability_register(w)
                    && v > max_cap
                {
                    max_cap = v;
                }
                k += 1;
            }
            i += 1;
        }
        let orig_max_int = max_int;
        let orig_max_cap = max_cap;
        if scount == 0 || overflow {
            return Ok(no_promo);
        }
        self.find_loops(system)?;
        i = 0;
        while i < count {
            let n = match self.load(system, i)? {
                Some(n) => n,
                None => return Ok(no_promo),
            };
            let line = self.line;
            let line = &line[..n];
            tokens(line, &mut t);
            if t.count == 0 {
                i += 1;
                continue;
            }
            let head = &line[t.start[0] as usize..t.end[0] as usize];
            if head == b"label" || head == b"slot" || head == b"param" || head == b"loc" {
                i += 1;
                continue;
            }
            let mut k = 1;
            while k < t.count {
                let w = &line[t.start[k] as usize..t.end[k] as usize];
                if w == b"slot" && k + 1 < t.count {
                    let sname = &line[t.start[k + 1] as usize..t.end[k + 1] as usize];
                    let mut si = 0;
                    while si < scount {
                        if lens[si] as usize == sname.len() && &names[si][..sname.len()] == sname {
                            refs[si] = refs[si].saturating_add(1);
                            if kinds[si] != 255 && kinds_hi[si] != 255 {
                                let offw = if t.count == 5 && k == 2 {
                                    &line[t.start[4] as usize..t.end[4] as usize]
                                } else {
                                    b""
                                };
                                let is_off0 = t.count == 5 && k == 2 && offw == b"0";
                                let is_pair_hi = t.count == 5
                                    && k == 2
                                    && param_reg[si] == 255
                                    && ((sizes[si] == 16 && cap_size == 8 && offw == b"8")
                                        || (sizes[si] == 8 && self.xlen == 4 && offw == b"4"));
                                let ok_shape = is_off0 || is_pair_hi;
                                let rw = if ok_shape {
                                    &line[t.start[1] as usize..t.end[1] as usize]
                                } else {
                                    b""
                                };
                                let ok_int_load = ok_shape && integer_register(rw).is_some();
                                let ok_int_store =
                                    ok_shape && (integer_register(rw).is_some() || rw == b"zero");
                                let ok_cap_load = ok_shape && capability_register(rw).is_some();
                                let ok_cap_store = ok_shape
                                    && (capability_register(rw).is_some() || rw == b"zero");
                                let allow_int32 = self.xlen == 4
                                    && (sizes[si] == 4
                                        || (param_reg[si] == 255
                                            && (sizes[si] == 8 || (sizes[si] == 16 && cap_size == 8))));
                                let allow_cap = (sizes[si] == cap_size
                                    || (param_reg[si] == 255 && sizes[si] == 16 && cap_size == 8))
                                    && !(is_pair_hi && sizes[si] == 8);
                                let k_cur = if is_pair_hi {
                                    kinds_hi[si]
                                } else {
                                    kinds[si]
                                };
                                let mut matched_kind = 0u8;
                                let mut is_st = false;
                                if ((head == b"lw" && ok_int_load)
                                    || (head == b"sw" && ok_int_store))
                                    && allow_int32
                                    && (param_reg[si] == 255 || param_cls[si] == 1)
                                    && (k_cur == 0 || k_cur == 1)
                                {
                                    matched_kind = 1;
                                    is_st = head == b"sw";
                                } else if ((head == b"ld" && ok_int_load)
                                    || (head == b"sd" && ok_int_store))
                                    && is_off0
                                    && sizes[si] == 8
                                    && self.xlen == 8
                                    && (param_reg[si] == 255 || param_cls[si] == 1)
                                    && (k_cur == 0 || k_cur == 3)
                                {
                                    matched_kind = 3;
                                    is_st = head == b"sd";
                                } else if ((head == b"lbu" && ok_int_load)
                                    || (head == b"sb" && ok_int_store))
                                    && is_off0
                                    && sizes[si] == 1
                                    && (param_reg[si] == 255 || param_cls[si] == 1)
                                    && (k_cur == 0 || k_cur == 4)
                                {
                                    matched_kind = 4;
                                    is_st = head == b"sb";
                                } else if ((head == b"lc" && ok_cap_load)
                                    || (head == b"sc" && ok_cap_store))
                                    && allow_cap
                                    && (param_reg[si] == 255 || param_cls[si] == 2)
                                    && (k_cur == 0 || k_cur == 2)
                                {
                                    matched_kind = 2;
                                    is_st = head == b"sc";
                                }
                                if matched_kind != 0 {
                                    if is_pair_hi {
                                        kinds_hi[si] = matched_kind;
                                        if is_st {
                                            if stores_hi[si] == 0 {
                                                first_store_hi[si] = i as u32;
                                            }
                                            stores_hi[si] = stores_hi[si].saturating_add(1);
                                        } else {
                                            if loads_hi[si] == 0 {
                                                first_load_hi[si] = i as u32;
                                            }
                                            loads_hi[si] = loads_hi[si].saturating_add(1);
                                        }
                                    } else {
                                        kinds[si] = matched_kind;
                                        if is_st {
                                            if stores[si] == 0 {
                                                first_store[si] = i as u32;
                                            }
                                            stores[si] = stores[si].saturating_add(1);
                                        } else {
                                            if loads[si] == 0 {
                                                first_load[si] = i as u32;
                                            }
                                            loads[si] = loads[si].saturating_add(1);
                                        }
                                    }
                                    if sizes[si] == 8
                                        && self.xlen == 4
                                        && kinds[si] == 2
                                        && kinds_hi[si] != 0
                                    {
                                        kinds[si] = 255;
                                    }
                                } else {
                                    kinds[si] = 255;
                                }
                            }
                            break;
                        }
                        si += 1;
                    }
                }
                k += 1;
            }
            i += 1;
        }
        let mut promoted = 0usize;
        let mut param_copies: [usize; 6] = [usize::MAX; 6];
        let mut param_copy_count = 0usize;
        let mut unused_slots = 0usize;
        let mut si = 0;
        while si < scount {
            if param_reg[si] != 255 {
                if !allow_params || kinds[si] == 255 {
                    kinds[si] = 255;
                } else if loads[si] == 0 && stores[si] == 0 {
                    kinds[si] = 254;
                    unused_slots += 1;
                } else if kinds[si] == 1 || kinds[si] == 2 || kinds[si] == 3 || kinds[si] == 4 {
                    let ok = if kinds[si] == 2 {
                        max_cap += 1;
                        if max_cap < MOST {
                            vregs[si] = max_cap;
                            true
                        } else {
                            false
                        }
                    } else {
                        max_int += 1;
                        if max_int < MOST {
                            vregs[si] = max_int;
                            true
                        } else {
                            false
                        }
                    };
                    if ok {
                        param_copies[param_reg[si] as usize] = si;
                        param_copy_count += 1;
                        promoted += 1;
                    } else {
                        kinds[si] = 255;
                    }
                } else {
                    kinds[si] = 255;
                }
            } else if refs[si] == 0 {
                kinds[si] = 254;
                unused_slots += 1;
            } else if kinds[si] != 255
                && kinds_hi[si] != 255
                && (kinds[si] == 0 || (stores[si] == 1 && first_store[si] < first_load[si]))
                && (kinds_hi[si] == 0
                    || (stores_hi[si] == 1 && first_store_hi[si] < first_load_hi[si]))
                && (kinds[si] != 0 || kinds_hi[si] != 0)
            {
                let mut crosses_loop_head = false;
                let mut li = 0u64;
                while li < self.loops.length() {
                    let mut lr = [0u8; 8];
                    self.loops.get(system, li, &mut lr).map_err(w)?;
                    let top = Field::get32(&lr, 0);
                    if (kinds[si] != 0 && decl_line[si] < top && top <= first_store[si])
                        || (kinds_hi[si] != 0 && decl_line[si] < top && top <= first_store_hi[si])
                    {
                        crosses_loop_head = true;
                        break;
                    }
                    li += 1;
                }
                if !crosses_loop_head {
                    let mut ok = true;
                    if kinds[si] != 0 {
                        if kinds[si] == 2 {
                            max_cap += 1;
                            if max_cap < MOST {
                                vregs[si] = max_cap;
                            } else {
                                ok = false;
                            }
                        } else {
                            max_int += 1;
                            if max_int < MOST {
                                vregs[si] = max_int;
                            } else {
                                ok = false;
                            }
                        }
                    }
                    if ok && kinds_hi[si] != 0 {
                        if kinds_hi[si] == 2 {
                            max_cap += 1;
                            if max_cap < MOST {
                                vregs_hi[si] = max_cap;
                            } else {
                                ok = false;
                            }
                        } else {
                            max_int += 1;
                            if max_int < MOST {
                                vregs_hi[si] = max_int;
                            } else {
                                ok = false;
                            }
                        }
                    }
                    if ok {
                        promoted += 1;
                    } else {
                        vregs[si] = 0;
                        vregs_hi[si] = 0;
                        kinds[si] = 255;
                    }
                }
            }
            si += 1;
        }
        let ssa_max_int = max_int;
        let ssa_max_cap = max_cap;
        si = 0;
        while si < scount {
            if param_reg[si] == 255 && vregs[si] == 0 && vregs_hi[si] == 0 && kinds[si] != 254 {
                let lo_ok = kinds[si] == 0 || (kinds[si] <= 4 && stores[si] > 0);
                let hi_ok = kinds_hi[si] == 0 || (kinds_hi[si] <= 4 && stores_hi[si] > 0);
                if kinds[si] != 255
                    && kinds_hi[si] != 255
                    && lo_ok
                    && hi_ok
                    && (kinds[si] != 0 || kinds_hi[si] != 0)
                {
                    let mut ok = true;
                    if kinds[si] != 0 {
                        if kinds[si] == 2 {
                            max_cap += 1;
                            if max_cap < MOST {
                                vregs[si] = max_cap;
                            } else {
                                ok = false;
                            }
                        } else {
                            max_int += 1;
                            if max_int < MOST {
                                vregs[si] = max_int;
                            } else {
                                ok = false;
                            }
                        }
                    }
                    if ok && kinds_hi[si] != 0 {
                        if kinds_hi[si] == 2 {
                            max_cap += 1;
                            if max_cap < MOST {
                                vregs_hi[si] = max_cap;
                            } else {
                                ok = false;
                            }
                        } else {
                            max_int += 1;
                            if max_int < MOST {
                                vregs_hi[si] = max_int;
                            } else {
                                ok = false;
                            }
                        }
                    }
                    if ok {
                        promoted += 1;
                    } else {
                        vregs[si] = 0;
                        vregs_hi[si] = 0;
                        kinds[si] = 255;
                    }
                } else {
                    kinds[si] = 255;
                }
            }
            si += 1;
        }
        let _ = (orig_max_int, orig_max_cap);
        if promoted == 0 && unused_slots == 0 {
            return Ok(no_promo);
        }
        i = 0;
        while i < count {
            let n = match self.load(system, i)? {
                Some(n) => n,
                None => return Ok((ssa_max_int, ssa_max_cap, [0u64; 6])),
            };
            let line = self.line;
            let line = &line[..n];
            tokens(line, &mut t);
            if t.count == 0 {
                i += 1;
                continue;
            }
            let head = &line[t.start[0] as usize..t.end[0] as usize];
            if head == b"slot" && t.count >= 4 {
                let sw = &line[t.start[1] as usize..t.end[1] as usize];
                let mut si = 0;
                while si < scount {
                    if param_reg[si] == 255
                        && (vregs[si] != 0 || vregs_hi[si] != 0 || kinds[si] == 254)
                        && lens[si] as usize == sw.len()
                        && &names[si][..sw.len()] == sw
                    {
                        let mut rec = [0u8; 8];
                        self.lines.get(system, i, &mut rec).map_err(w)?;
                        Field::put32(&mut rec, 4, 0);
                        self.lines.set(system, i, &rec).map_err(w)?;
                        break;
                    }
                    si += 1;
                }
            } else if head == b"param" && t.count >= 5 {
                let sw = &line[t.start[1] as usize..t.end[1] as usize];
                let mut si = 0;
                while si < scount {
                    if param_reg[si] != 255
                        && (vregs[si] != 0 || kinds[si] == 254)
                        && lens[si] as usize == sw.len()
                        && &names[si][..sw.len()] == sw
                    {
                        let cw = &line[t.start[4] as usize..t.end[4] as usize];
                        let tail_start = if cw == b"flat" && t.start[4] > 0 {
                            t.start[4] as usize - 1
                        } else {
                            t.start[4] as usize
                        };
                        let tail = &line[tail_start..n];
                        let mut out = [0u8; 160];
                        let mut ol = 0usize;
                        let pfx = b"(param ";
                        out[ol..ol + pfx.len()].copy_from_slice(pfx);
                        ol += pfx.len();
                        out[ol..ol + sw.len()].copy_from_slice(sw);
                        ol += sw.len();
                        let mid = b" 0 0 ";
                        out[ol..ol + mid.len()].copy_from_slice(mid);
                        ol += mid.len();
                        if ol + tail.len() <= out.len() {
                            out[ol..ol + tail.len()].copy_from_slice(tail);
                            ol += tail.len();
                        }
                        let new_at = self.text.length();
                        self.text.add(system, &out[..ol]).map_err(w)?;
                        let mut rec = [0u8; 8];
                        Field::put32(&mut rec, 0, new_at as u32);
                        Field::put32(&mut rec, 4, ol as u32);
                        self.lines.set(system, i, &rec).map_err(w)?;
                        break;
                    }
                    si += 1;
                }
            } else if t.count == 5 && &line[t.start[2] as usize..t.end[2] as usize] == b"slot" {
                let sname = &line[t.start[3] as usize..t.end[3] as usize];
                let offw = &line[t.start[4] as usize..t.end[4] as usize];
                let mut si = 0;
                while si < scount {
                    if (vregs[si] != 0 || vregs_hi[si] != 0)
                        && lens[si] as usize == sname.len()
                        && &names[si][..sname.len()] == sname
                    {
                        let use_hi = offw != b"0";
                        let vr = if use_hi { vregs_hi[si] } else { vregs[si] };
                        let vk = if use_hi { kinds_hi[si] } else { kinds[si] };
                        if vr == 0 {
                            break;
                        }
                        let rw = &line[t.start[1] as usize..t.end[1] as usize];
                        let mut vbuf = [0u8; 16];
                        let vlen = format_slot(vk == 2, vr, &mut vbuf);
                        let mut out = [0u8; 128];
                        let mut ol = 0usize;
                        let is_store_op =
                            head == b"sw" || head == b"sd" || head == b"sc" || head == b"sb";
                        let is_byte_store = head == b"sb";
                        let op: &[u8] = if vk == 2 {
                            b"(cmove "
                        } else if is_byte_store {
                            b"(andi "
                        } else {
                            b"(addi "
                        };
                        out[ol..ol + op.len()].copy_from_slice(op);
                        ol += op.len();
                        if is_store_op {
                            out[ol..ol + vlen].copy_from_slice(&vbuf[..vlen]);
                            ol += vlen;
                            out[ol] = b' ';
                            ol += 1;
                            out[ol..ol + rw.len()].copy_from_slice(rw);
                            ol += rw.len();
                        } else {
                            out[ol..ol + rw.len()].copy_from_slice(rw);
                            ol += rw.len();
                            out[ol] = b' ';
                            ol += 1;
                            out[ol..ol + vlen].copy_from_slice(&vbuf[..vlen]);
                            ol += vlen;
                        }
                        if is_byte_store {
                            out[ol..ol + 5].copy_from_slice(b" 255)");
                            ol += 5;
                        } else if vk != 2 {
                            out[ol..ol + 3].copy_from_slice(b" 0)");
                            ol += 3;
                        } else {
                            out[ol] = b')';
                            ol += 1;
                        }
                        let new_at = self.text.length();
                        self.text.add(system, &out[..ol]).map_err(w)?;
                        let mut rec = [0u8; 8];
                        Field::put32(&mut rec, 0, new_at as u32);
                        Field::put32(&mut rec, 4, ol as u32);
                        self.lines.set(system, i, &rec).map_err(w)?;
                        break;
                    }
                    si += 1;
                }
            }
            i += 1;
        }
        let mut init_caller_busy = [0u64; 6];
        if param_copy_count > 0 {
            let zero = [0u8; 8];
            let mut k = 0usize;
            while k < param_copy_count {
                self.lines.add(system, &zero).map_err(w)?;
                k += 1;
            }
            let shift = param_copy_count as u64;
            let mut j = count;
            while j > insert_at {
                j -= 1;
                let mut rec = [0u8; 8];
                self.lines.get(system, j, &mut rec).map_err(w)?;
                self.lines.set(system, j + shift, &rec).map_err(w)?;
            }
            let mut pos = insert_at;
            let mut r = 6usize;
            while r > 0 {
                r -= 1;
                let si = param_copies[r];
                if si == usize::MAX {
                    continue;
                }
                if r < 5 {
                    init_caller_busy[r] = pos;
                }
                let mut vbuf = [0u8; 16];
                let vlen = format_slot(kinds[si] == 2, vregs[si], &mut vbuf);
                let aname = integer_name(10 + r as u8);
                let mut out = [0u8; 64];
                let mut ol = 0usize;
                let op: &[u8] = if kinds[si] == 2 {
                    b"(cmove "
                } else if kinds[si] == 4 {
                    b"(andi "
                } else {
                    b"(addi "
                };
                out[ol..ol + op.len()].copy_from_slice(op);
                ol += op.len();
                out[ol..ol + vlen].copy_from_slice(&vbuf[..vlen]);
                ol += vlen;
                out[ol] = b' ';
                ol += 1;
                out[ol..ol + aname.len()].copy_from_slice(aname);
                ol += aname.len();
                if kinds[si] == 4 {
                    out[ol..ol + 5].copy_from_slice(b" 255)");
                    ol += 5;
                } else if kinds[si] != 2 {
                    out[ol..ol + 3].copy_from_slice(b" 0)");
                    ol += 3;
                } else {
                    out[ol] = b')';
                    ol += 1;
                }
                let new_at = self.text.length();
                self.text.add(system, &out[..ol]).map_err(w)?;
                let mut rec = [0u8; 8];
                Field::put32(&mut rec, 0, new_at as u32);
                Field::put32(&mut rec, 4, ol as u32);
                self.lines.set(system, pos, &rec).map_err(w)?;
                pos += 1;
            }
        }
        Ok((ssa_max_int, ssa_max_cap, init_caller_busy))
    }

    fn propagate_copies(&mut self, system: &mut System) -> Result<(), Error> {
        const COPY_MAX: usize = 2048;
        let w = Error::Window;
        let count = self.lines.length();
        let mut int_defs = [0u16; COPY_MAX];
        let mut cap_defs = [0u16; COPY_MAX];
        let mut int_def_line = [0u32; COPY_MAX];
        let mut cap_def_line = [0u32; COPY_MAX];
        let mut int_def_bb = [0u32; COPY_MAX];
        let mut cap_def_bb = [0u32; COPY_MAX];
        let mut int_first_use = [u32::MAX; COPY_MAX];
        let mut cap_first_use = [u32::MAX; COPY_MAX];
        let mut int_copy_src = [0u32; COPY_MAX];
        let mut cap_copy_src = [0u32; COPY_MAX];
        let mut int_copy_line = [u32::MAX; COPY_MAX];
        let mut cap_copy_line = [u32::MAX; COPY_MAX];
        let mut bb = 0u32;
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        let mut i = 0u64;
        while i < count {
            let mut record = [0u8; 8];
            self.lines.get(system, i, &mut record).map_err(w)?;
            let at = Field::get32(&record, 0) as u64;
            let n = (Field::get32(&record, 4) & !(1 << 31)) as usize;
            if n == 0 || n > LINE {
                i += 1;
                continue;
            }
            let mut line = [0u8; LINE];
            let n = self.text.copy(system, at, &mut line[..n]).map_err(w)?;
            tokens(&line[..n], &mut t);
            if t.count == 0 {
                i += 1;
                continue;
            }
            let head = &line[t.start[0] as usize..t.end[0] as usize];
            if head == b"loc" {
                i += 1;
                continue;
            }
            if head == b"label" {
                bb = bb.saturating_add(1);
                i += 1;
                continue;
            }
            let li = i as u32;
            let is_ctrl = head == b"jal"
                || head == b"cjal"
                || head == b"jalr"
                || head == b"cjalr"
                || head == b"cjr"
                || head == b"jr"
                || head == b"return"
                || head == b"jump-table"
                || head == b"trap"
                || head.starts_with(b"b");
            if head == b"call" {
                let mut bracket_end = n;
                let mut bpos = 0usize;
                while bpos < n {
                    if line[bpos] == b']' {
                        bracket_end = bpos;
                        break;
                    }
                    bpos += 1;
                }
                let mut k = 1usize;
                while k < t.count {
                    let s = t.start[k] as usize;
                    let e = t.end[k] as usize;
                    let tok = &line[s..e];
                    if s > bracket_end {
                        if let Some(v) = integer_register(tok)
                            && (v as usize) < COPY_MAX
                        {
                            let vi = v as usize;
                            int_defs[vi] = int_defs[vi].saturating_add(1);
                            int_def_line[vi] = li;
                            int_def_bb[vi] = bb;
                        } else if let Some(v) = capability_register(tok)
                            && (v as usize) < COPY_MAX
                        {
                            let vi = v as usize;
                            cap_defs[vi] = cap_defs[vi].saturating_add(1);
                            cap_def_line[vi] = li;
                            cap_def_bb[vi] = bb;
                        }
                    } else if let Some(v) = integer_register(tok)
                        && (v as usize) < COPY_MAX
                    {
                        if li < int_first_use[v as usize] {
                            int_first_use[v as usize] = li;
                        }
                    } else if let Some(v) = capability_register(tok)
                        && (v as usize) < COPY_MAX
                        && li < cap_first_use[v as usize]
                    {
                        cap_first_use[v as usize] = li;
                    }
                    k += 1;
                }
            } else if head == b"asm-text" || head == b"asm-operands" {
                let mut k = 1usize;
                while k < t.count {
                    let tok = &line[t.start[k] as usize..t.end[k] as usize];
                    if let Some(v) = integer_register(tok)
                        && (v as usize) < COPY_MAX
                    {
                        let vi = v as usize;
                        int_defs[vi] = int_defs[vi].saturating_add(2);
                        if li < int_first_use[vi] {
                            int_first_use[vi] = li;
                        }
                    } else if let Some(v) = capability_register(tok)
                        && (v as usize) < COPY_MAX
                    {
                        let vi = v as usize;
                        cap_defs[vi] = cap_defs[vi].saturating_add(2);
                        if li < cap_first_use[vi] {
                            cap_first_use[vi] = li;
                        }
                    }
                    k += 1;
                }
            } else if is_ctrl
                || head == b"sc"
                || head == b"sd"
                || head == b"sw"
                || head == b"sh"
                || head == b"sb"
                || head == b"sy"
                || head == b"fsd"
                || head == b"fsw"
                || head == b"param"
                || head == b"slot"
                || head == b"result"
                || head == b"scope-push"
                || head == b"scope-pop"
            {
                let mut k = 1usize;
                while k < t.count {
                    let tok = &line[t.start[k] as usize..t.end[k] as usize];
                    if let Some(v) = integer_register(tok)
                        && (v as usize) < COPY_MAX
                    {
                        if li < int_first_use[v as usize] {
                            int_first_use[v as usize] = li;
                        }
                    } else if let Some(v) = capability_register(tok)
                        && (v as usize) < COPY_MAX
                        && li < cap_first_use[v as usize]
                    {
                        cap_first_use[v as usize] = li;
                    }
                    k += 1;
                }
                if is_ctrl {
                    bb = bb.saturating_add(1);
                }
            } else if t.count >= 2 {
                let dtok = &line[t.start[1] as usize..t.end[1] as usize];
                let mut k = 2usize;
                while k < t.count {
                    let tok = &line[t.start[k] as usize..t.end[k] as usize];
                    if let Some(v) = integer_register(tok)
                        && (v as usize) < COPY_MAX
                    {
                        if li < int_first_use[v as usize] {
                            int_first_use[v as usize] = li;
                        }
                    } else if let Some(v) = capability_register(tok)
                        && (v as usize) < COPY_MAX
                        && li < cap_first_use[v as usize]
                    {
                        cap_first_use[v as usize] = li;
                    }
                    k += 1;
                }
                if head == b"cmove" && t.count == 3 {
                    let stok = &line[t.start[2] as usize..t.end[2] as usize];
                    if let (Some(bv), Some(av)) =
                        (capability_register(dtok), capability_register(stok))
                        && bv != av
                        && (bv as usize) < COPY_MAX
                        && (av as usize) < COPY_MAX
                        && cap_defs[bv as usize] == 0
                        && cap_defs[av as usize] == 1
                    {
                        cap_copy_src[bv as usize] = av;
                        cap_copy_line[bv as usize] = li;
                    }
                } else if head == b"addi" && t.count == 4 {
                    let stok = &line[t.start[2] as usize..t.end[2] as usize];
                    let itok = &line[t.start[3] as usize..t.end[3] as usize];
                    if itok == b"0"
                        && let (Some(bv), Some(av)) =
                            (integer_register(dtok), integer_register(stok))
                        && bv != av
                        && (bv as usize) < COPY_MAX
                        && (av as usize) < COPY_MAX
                        && int_defs[bv as usize] == 0
                        && int_defs[av as usize] == 1
                    {
                        int_copy_src[bv as usize] = av;
                        int_copy_line[bv as usize] = li;
                    }
                }
                if let Some(v) = integer_register(dtok)
                    && (v as usize) < COPY_MAX
                {
                    let vi = v as usize;
                    int_defs[vi] = int_defs[vi].saturating_add(1);
                    int_def_line[vi] = li;
                    int_def_bb[vi] = bb;
                } else if let Some(v) = capability_register(dtok)
                    && (v as usize) < COPY_MAX
                {
                    let vi = v as usize;
                    cap_defs[vi] = cap_defs[vi].saturating_add(1);
                    cap_def_line[vi] = li;
                    cap_def_bb[vi] = bb;
                }
            }
            i += 1;
        }

        let mut int_map = [0u32; COPY_MAX];
        let mut cap_map = [0u32; COPY_MAX];
        let mut any = false;
        let mut v = 1usize;
        while v < COPY_MAX {
            if int_defs[v] == 1 && int_copy_src[v] != 0 {
                let s = int_copy_src[v] as usize;
                let entry_ok = int_def_bb[s] == 0 && int_def_line[s] < int_def_line[v];
                let same_bb_ok = int_def_bb[s] == int_def_bb[v]
                    && int_def_line[s] < int_def_line[v]
                    && int_first_use[v] > int_def_line[v];
                if int_defs[s] == 1 && (entry_ok || same_bb_ok) {
                    int_map[v] = s as u32;
                    any = true;
                }
            }
            if cap_defs[v] == 1 && cap_copy_src[v] != 0 {
                let s = cap_copy_src[v] as usize;
                let entry_ok = cap_def_bb[s] == 0 && cap_def_line[s] < cap_def_line[v];
                let same_bb_ok = cap_def_bb[s] == cap_def_bb[v]
                    && cap_def_line[s] < cap_def_line[v]
                    && cap_first_use[v] > cap_def_line[v];
                if cap_defs[s] == 1 && (entry_ok || same_bb_ok) {
                    cap_map[v] = s as u32;
                    any = true;
                }
            }
            v += 1;
        }
        if !any {
            return Ok(());
        }
        let mut pass = 0u8;
        while pass < 8 {
            let mut r = 1usize;
            while r < COPY_MAX {
                let m = int_map[r] as usize;
                if m != 0 && int_map[m] != 0 && int_map[m] as usize != r {
                    int_map[r] = int_map[m];
                }
                let cm = cap_map[r] as usize;
                if cm != 0 && cap_map[cm] != 0 && cap_map[cm] as usize != r {
                    cap_map[r] = cap_map[cm];
                }
                r += 1;
            }
            pass += 1;
        }

        i = 0;
        while i < count {
            let mut record = [0u8; 8];
            self.lines.get(system, i, &mut record).map_err(w)?;
            let at = Field::get32(&record, 0) as u64;
            let raw_len = Field::get32(&record, 4);
            let hi_flag = raw_len & (1 << 31);
            let n = (raw_len & !(1 << 31)) as usize;
            if n == 0 || n > LINE {
                i += 1;
                continue;
            }
            let mut line = [0u8; LINE];
            let n = self.text.copy(system, at, &mut line[..n]).map_err(w)?;
            tokens(&line[..n], &mut t);
            if t.count >= 2 {
                let head = &line[t.start[0] as usize..t.end[0] as usize];
                let dtok = &line[t.start[1] as usize..t.end[1] as usize];
                let drop = if head == b"cmove" && t.count == 3 {
                    match capability_register(dtok) {
                        Some(bv) if (bv as usize) < COPY_MAX => {
                            cap_map[bv as usize] != 0 && cap_copy_line[bv as usize] == i as u32
                        }
                        _ => false,
                    }
                } else if head == b"addi" && t.count == 4 {
                    match integer_register(dtok) {
                        Some(bv) if (bv as usize) < COPY_MAX => {
                            int_map[bv as usize] != 0 && int_copy_line[bv as usize] == i as u32
                        }
                        _ => false,
                    }
                } else {
                    false
                };
                if drop {
                    let mut z = [0u8; 8];
                    Field::put32(&mut z, 0, 0);
                    Field::put32(&mut z, 4, 0);
                    self.lines.set(system, i, &z).map_err(w)?;
                    i += 1;
                    continue;
                }
            }
            let mut changed = false;
            let mut k = 0usize;
            while k < t.count {
                let tok = &line[t.start[k] as usize..t.end[k] as usize];
                if let Some(v) = integer_register(tok)
                    && (v as usize) < COPY_MAX
                    && int_map[v as usize] != 0
                {
                    changed = true;
                    break;
                }
                if let Some(v) = capability_register(tok)
                    && (v as usize) < COPY_MAX
                    && cap_map[v as usize] != 0
                {
                    changed = true;
                    break;
                }
                k += 1;
            }
            if changed {
                let mut out = [0u8; LINE];
                let mut ol = 0usize;
                let mut from = 0usize;
                let mut k = 0usize;
                while k < t.count {
                    let s = t.start[k] as usize;
                    let e = t.end[k] as usize;
                    let tok = &line[s..e];
                    let rep = if let Some(v) = integer_register(tok)
                        && (v as usize) < COPY_MAX
                        && int_map[v as usize] != 0
                    {
                        Some((false, int_map[v as usize]))
                    } else if let Some(v) = capability_register(tok)
                        && (v as usize) < COPY_MAX
                        && cap_map[v as usize] != 0
                    {
                        Some((true, cap_map[v as usize]))
                    } else {
                        None
                    };
                    if let Some((is_cap, target)) = rep {
                        let pre = s - from;
                        let mut vbuf = [0u8; 16];
                        let vlen = format_slot(is_cap, target, &mut vbuf);
                        if ol + pre + vlen <= LINE {
                            out[ol..ol + pre].copy_from_slice(&line[from..s]);
                            ol += pre;
                            out[ol..ol + vlen].copy_from_slice(&vbuf[..vlen]);
                            ol += vlen;
                            from = e;
                        }
                    }
                    k += 1;
                }
                let tail = n - from;
                if ol + tail <= LINE {
                    out[ol..ol + tail].copy_from_slice(&line[from..n]);
                    ol += tail;
                    let new_at = self.text.length();
                    self.text.add(system, &out[..ol]).map_err(w)?;
                    let mut rec = [0u8; 8];
                    Field::put32(&mut rec, 0, new_at as u32);
                    Field::put32(&mut rec, 4, (ol as u32) | hi_flag);
                    self.lines.set(system, i, &rec).map_err(w)?;
                }
            }
            i += 1;
        }
        Ok(())
    }

    fn rematerialise_constants(
        &mut self,
        system: &mut System,
        orig_max_int: u32,
        init_caller_busy: &mut [u64; 6],
    ) -> Result<Option<u32>, Error> {
        const MAX_V: usize = 1024;
        const MAX_OUT_LINES: usize = 3072;
        let w = Error::Window;
        let count = self.lines.length();
        let iv_len = self.intervals.length() as usize;
        if count == 0 || count as usize > 2048 || iv_len <= 1 {
            return Ok(None);
        }
        let max_v = if iv_len < MAX_V { iv_len } else { MAX_V };
        let mut any_spilled = false;
        let mut vi = 1usize;
        while vi < max_v {
            let r = self.interval(system, vi as u32)?;
            let fl = Field::get32(&r, 8);
            if fl & IS_SLOT_REMAP != 0 && fl & OWNED == 0 {
                any_spilled = true;
            }
            vi += 1;
        }
        if !any_spilled {
            return Ok(None);
        }

        let mut def_count = [0u16; MAX_V];
        let mut use_count = [0u16; MAX_V];
        let mut const_def_line = [u32::MAX; MAX_V];
        let mut bad = [false; MAX_V];
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        let mut i = 0u64;
        while i < count {
            let n = match self.load(system, i)? {
                Some(n) => n,
                None => return Ok(None),
            };
            let line = self.line;
            let line = &line[..n];
            tokens(line, &mut t);
            if t.count == 0 || t.count == TOKENS {
                i += 1;
                continue;
            }
            let head = &line[t.start[0] as usize..t.end[0] as usize];
            let defines = !one_of(head, &OWN)
                && !head.starts_with(b".")
                && !is_branch(head)
                && !is_store(head)
                && head != b"jal"
                && head != b"j"
                && head != b"cjal"
                && head != b"ret"
                && head != b"fence"
                && head != b"fence.i"
                && head != b"ebreak"
                && head != b"ecall";
            let mut call_bracket_end = line.len();
            if head == b"call" && t.count >= 2 {
                let mut bi = t.end[1] as usize;
                while bi < line.len() {
                    if line[bi] == b']' {
                        call_bracket_end = bi;
                        break;
                    }
                    bi += 1;
                }
            }
            let is_cheap_const_line = if head == b"li" && t.count == 3 {
                is_int_literal(&line[t.start[2] as usize..t.end[2] as usize])
            } else if head == b"lui" && t.count == 3 {
                is_int_literal(&line[t.start[2] as usize..t.end[2] as usize])
            } else if head == b"addi" && t.count == 4 {
                let src = &line[t.start[2] as usize..t.end[2] as usize];
                (src == b"zero" || src == b"x0")
                    && is_int_literal(&line[t.start[3] as usize..t.end[3] as usize])
            } else {
                false
            };

            let mut k = 1usize;
            while k < t.count {
                let word = &line[t.start[k] as usize..t.end[k] as usize];
                if let Some(v) = integer_register(word)
                    && (v as usize) < max_v
                    && v > 0
                {
                    let idx = v as usize;
                    let tok_defines = (defines && k == 1)
                        || (head == b"call" && (t.start[k] as usize) > call_bracket_end);
                    if head == b"asm-text" || head == b"asm-operands" {
                        bad[idx] = true;
                    }
                    if tok_defines {
                        def_count[idx] = def_count[idx].saturating_add(1);
                        if is_cheap_const_line && k == 1 && def_count[idx] == 1 {
                            const_def_line[idx] = i as u32;
                        } else {
                            const_def_line[idx] = u32::MAX;
                        }
                    } else {
                        use_count[idx] = use_count[idx].saturating_add(1);
                    }
                }
                k += 1;
            }
            i += 1;
        }

        let mut selected = [false; MAX_V];
        let mut sel_count = 0usize;
        let mut v = 1usize;
        while v < max_v {
            if def_count[v] == 1
                && !bad[v]
                && const_def_line[v] != u32::MAX
                && use_count[v] >= 1
                && use_count[v] <= 6
            {
                let r = self.interval(system, v as u32)?;
                let first = Field::get32(&r, 0);
                let last = Field::get32(&r, 4);
                let fl = Field::get32(&r, 8);
                let clean = (fl & (OWNED | USED_FIRST | IS_FLOAT_ALLOC)) == 0;
                let spilled = (fl & IS_SLOT_REMAP) != 0;
                let lowreg_under_spill = self.registers <= 2
                    && any_spilled
                    && last.saturating_sub(first) > 2
                    && use_count[v] <= 4;
                if clean && (spilled || lowreg_under_spill) {
                    selected[v] = true;
                    sel_count += 1;
                }
            }
            v += 1;
        }
        if sel_count == 0 {
            return Ok(None);
        }

        let mut recs = [[0u8; 8]; MAX_OUT_LINES];
        let mut out_count = 0usize;
        let mut next_v = (iv_len as u32).max(1);
        if orig_max_int != u32::MAX && orig_max_int >= next_v {
            next_v = orig_max_int + 1;
        }
        let mut scratch_line = [0u8; LINE];
        let mut def_buf = [0u8; LINE];
        let mut rewrite_buf = [0u8; LINE];

        let mut i = 0u64;
        while i < count {
            let mut orig_rec = [0u8; 8];
            self.lines.get(system, i, &mut orig_rec).map_err(w)?;
            let at = Field::get32(&orig_rec, 0) as u64;
            let raw_len = Field::get32(&orig_rec, 4);
            let hi_flag = raw_len & (1 << 31);
            let n = (raw_len & !(1 << 31)) as usize;
            if n == 0 || n > LINE {
                if out_count >= MAX_OUT_LINES {
                    return Ok(None);
                }
                recs[out_count] = orig_rec;
                out_count += 1;
                i += 1;
                continue;
            }
            let got = self.text.copy(system, at, &mut scratch_line[..n]).map_err(w)?;
            tokens(&scratch_line[..got], &mut t);
            // Drop original definition lines of selected rematerialised constants.
            let mut drop_line = false;
            if t.count >= 2 {
                let w1 = &scratch_line[t.start[1] as usize..t.end[1] as usize];
                if let Some(dv) = integer_register(w1)
                    && (dv as usize) < max_v
                    && selected[dv as usize]
                    && const_def_line[dv as usize] == i as u32
                {
                    drop_line = true;
                }
            }
            if drop_line {
                i += 1;
                continue;
            }

            // Find up to 4 distinct selected constants used on this line.
            let mut used_v = [0u32; 4];
            let mut fresh_v = [0u32; 4];
            let mut ucnt = 0usize;
            let mut overflow_uses = false;
            let mut k = 1usize;
            while k < t.count {
                let wd = &scratch_line[t.start[k] as usize..t.end[k] as usize];
                if let Some(uv) = integer_register(wd)
                    && (uv as usize) < max_v
                    && selected[uv as usize]
                {
                    let mut seen = false;
                    let mut ui = 0;
                    while ui < ucnt {
                        if used_v[ui] == uv {
                            seen = true;
                            break;
                        }
                        ui += 1;
                    }
                    if !seen {
                        if ucnt >= 4 {
                            overflow_uses = true;
                            break;
                        }
                        used_v[ucnt] = uv;
                        fresh_v[ucnt] = next_v;
                        next_v += 1;
                        ucnt += 1;
                    }
                }
                k += 1;
            }
            if overflow_uses {
                return Ok(None);
            }

            if ucnt == 0 {
                if out_count >= MAX_OUT_LINES {
                    return Ok(None);
                }
                recs[out_count] = orig_rec;
                out_count += 1;
                i += 1;
                continue;
            }

            // Emit `(li/addi/lui %fresh ...)` right before this use line for each used constant.
            let mut ui = 0usize;
            while ui < ucnt {
                let uv = used_v[ui];
                let fv = fresh_v[ui];
                let dl = const_def_line[uv as usize] as u64;
                let mut drec = [0u8; 8];
                self.lines.get(system, dl, &mut drec).map_err(w)?;
                let dat = Field::get32(&drec, 0) as u64;
                let dlen = (Field::get32(&drec, 4) & !(1 << 31)) as usize;
                if dlen == 0 || dlen > LINE {
                    return Ok(None);
                }
                let dgot = self.text.copy(system, dat, &mut def_buf[..dlen]).map_err(w)?;
                let mut dt = Tokens {
                    start: [0; TOKENS],
                    end: [0; TOKENS],
                    count: 0,
                };
                tokens(&def_buf[..dgot], &mut dt);
                if dt.count < 2 {
                    return Ok(None);
                }
                let s1 = dt.start[1] as usize;
                let e1 = dt.end[1] as usize;
                let mut fbuf = [0u8; 16];
                let flen = format_slot(false, fv, &mut fbuf);
                let new_len = s1 + flen + (dgot - e1);
                if new_len > LINE || out_count >= MAX_OUT_LINES {
                    return Ok(None);
                }
                rewrite_buf[..s1].copy_from_slice(&def_buf[..s1]);
                rewrite_buf[s1..s1 + flen].copy_from_slice(&fbuf[..flen]);
                rewrite_buf[s1 + flen..new_len].copy_from_slice(&def_buf[e1..dgot]);
                let new_at = self.text.length();
                self.text.add(system, &rewrite_buf[..new_len]).map_err(w)?;
                let mut nrec = [0u8; 8];
                Field::put32(&mut nrec, 0, new_at as u32);
                Field::put32(&mut nrec, 4, new_len as u32);
                recs[out_count] = nrec;
                out_count += 1;
                ui += 1;
            }

            // Rewrite this use line replacing each `used_v[ui]` with `fresh_v[ui]`.
            let mut rl = 0usize;
            let mut from = 0usize;
            let mut k2 = 0usize;
            while k2 < t.count {
                let s = t.start[k2] as usize;
                let e = t.end[k2] as usize;
                if let Some(uv) = integer_register(&scratch_line[s..e]) {
                    let mut rep: Option<u32> = None;
                    let mut ui = 0;
                    while ui < ucnt {
                        if used_v[ui] == uv {
                            rep = Some(fresh_v[ui]);
                            break;
                        }
                        ui += 1;
                    }
                    if let Some(fv) = rep {
                        let gap = s - from;
                        let mut fbuf = [0u8; 16];
                        let flen = format_slot(false, fv, &mut fbuf);
                        if rl + gap + flen > LINE {
                            return Ok(None);
                        }
                        rewrite_buf[rl..rl + gap].copy_from_slice(&scratch_line[from..s]);
                        rl += gap;
                        rewrite_buf[rl..rl + flen].copy_from_slice(&fbuf[..flen]);
                        rl += flen;
                        from = e;
                    }
                }
                k2 += 1;
            }
            let tail = got - from;
            if rl + tail > LINE || out_count >= MAX_OUT_LINES {
                return Ok(None);
            }
            rewrite_buf[rl..rl + tail].copy_from_slice(&scratch_line[from..got]);
            rl += tail;
            let new_at = self.text.length();
            self.text.add(system, &rewrite_buf[..rl]).map_err(w)?;
            let mut nrec = [0u8; 8];
            Field::put32(&mut nrec, 0, new_at as u32);
            Field::put32(&mut nrec, 4, (rl as u32) | hi_flag);
            recs[out_count] = nrec;
            out_count += 1;
            i += 1;
        }

        // Commit rewritten line table.
        let growth = (out_count as u64).saturating_sub(count);
        if growth > 0 {
            let mut ri = 0usize;
            while ri < 6 {
                if init_caller_busy[ri] > 0 {
                    init_caller_busy[ri] = init_caller_busy[ri].saturating_add(growth);
                }
                ri += 1;
            }
        }
        self.lines.truncate(0);
        let mut oi = 0usize;
        while oi < out_count {
            self.lines.add(system, &recs[oi]).map_err(w)?;
            oi += 1;
        }
        let next_orig = if orig_max_int == u32::MAX {
            u32::MAX
        } else {
            next_v.saturating_sub(1)
        };
        Ok(Some(next_orig))
    }

    pub fn run(&mut self, system: &mut System, input: File, output: File) -> Result<(), Error> {
        self.gc_scan_file(system, input)?;
        let mut chunk = [0u8; 4096];
        let mut length = 0usize;
        let mut long = false;
        let mut inside = false;
        let mut skipping_fn = false;
        let mut skipping_global = false;
        loop {
            let n = match system.read(input, &mut chunk) {
                Ok(n) => n,
                Err(e) => return Err(Error::Window(cap_common::window::error::Error::System(e))),
            };
            let mut i = 0;
            while i < n {
                let b = chunk[i];
                i += 1;
                if b != b'\n' {
                    if length < LINE {
                        self.line[length] = b;
                        length += 1;
                    } else {
                        long = true;
                    }
                    continue;
                }
                if skipping_fn {
                    if self.line[..length].starts_with(b"(end-function") {
                        skipping_fn = false;
                    }
                    length = 0;
                    long = false;
                    continue;
                }
                if !inside && self.gc_enabled {
                    let text = &self.line[..length];
                    if text.starts_with(b"(function ") {
                        skipping_global = false;
                        let mut t = Tokens {
                            start: [0; TOKENS],
                            end: [0; TOKENS],
                            count: 0,
                        };
                        tokens(text, &mut t);
                        if t.count >= 2
                            && !self.gc_is_live(&text[t.start[1] as usize..t.end[1] as usize])
                        {
                            skipping_fn = true;
                            length = 0;
                            long = false;
                            continue;
                        }
                    } else if text.starts_with(b"(global ") {
                        let mut t = Tokens {
                            start: [0; TOKENS],
                            end: [0; TOKENS],
                            count: 0,
                        };
                        tokens(text, &mut t);
                        if t.count >= 2
                            && !self.gc_is_live(&text[t.start[1] as usize..t.end[1] as usize])
                        {
                            skipping_global = true;
                            length = 0;
                            long = false;
                            continue;
                        }
                        skipping_global = false;
                    } else if skipping_global
                        && (text.starts_with(b"(bytes ")
                            || text.starts_with(b"(address ")
                            || text.starts_with(b"(capability ")
                            || text.starts_with(b"(part "))
                    {
                        length = 0;
                        long = false;
                        continue;
                    } else {
                        skipping_global = false;
                    }
                }
                inside = self.one_line(system, output, length, long, inside, true)?;
                length = 0;
                long = false;
            }
            if n == 0 {
                break;
            }
        }
        if length > 0 && !skipping_fn && !skipping_global {
            inside = self.one_line(system, output, length, long, inside, false)?;
        }
        if inside {
            self.write_function(system, output, false)?;
        }
        self.flush(system, output)
    }

    #[allow(clippy::too_many_arguments)]
    fn scan(
        &mut self,
        system: &mut System,
        most_int: u32,
        most_cap: u32,
        lines: u64,
        has_asm: bool,
        allow_s0: bool,
        init_caller_busy: [u64; 6],
        steps: &mut u64,
    ) -> Result<(), Error> {
        let w = Error::Window;
        self.starts.truncate(0);
        self.order.truncate(0);
        let zero = [0u8; 4];
        let mut i = 0;
        while i <= lines {
            self.starts.add(system, &zero).map_err(w)?;
            i += 1;
        }
        let mut wanted = 0u32;
        let mut v = 1;
        while v <= most_int {
            let r = self.interval(system, v)?;
            let flags = Field::get32(&r, 8);
            if flags & SEEN != 0 {
                let first = Field::get32(&r, 0) as u64;
                let mut c = [0u8; 4];
                self.starts.get(system, first, &mut c).map_err(w)?;
                let k = Field::get32(&c, 0) + 1;
                Field::put32(&mut c, 0, k);
                self.starts.set(system, first, &c).map_err(w)?;
                wanted += 1;
            }
            v += 1;
        }
        v = 1;
        while v <= most_cap {
            let r = self.cap_interval(system, v)?;
            let flags = Field::get32(&r, 8);
            if flags & SEEN != 0 {
                let first = Field::get32(&r, 0) as u64;
                let mut c = [0u8; 4];
                self.starts.get(system, first, &mut c).map_err(w)?;
                let k = Field::get32(&c, 0) + 1;
                Field::put32(&mut c, 0, k);
                self.starts.set(system, first, &c).map_err(w)?;
                wanted += 1;
            }
            v += 1;
        }
        let mut sum = 0u32;
        i = 0;
        while i <= lines {
            let mut c = [0u8; 4];
            self.starts.get(system, i, &mut c).map_err(w)?;
            let k = Field::get32(&c, 0);
            Field::put32(&mut c, 0, sum);
            self.starts.set(system, i, &c).map_err(w)?;
            sum += k;
            i += 1;
        }
        let mut k = 0;
        while k < wanted {
            self.order.add(system, &zero).map_err(w)?;
            k += 1;
        }
        v = 1;
        while v <= most_int {
            let r = self.interval(system, v)?;
            let flags = Field::get32(&r, 8);
            if flags & SEEN != 0 {
                let first = Field::get32(&r, 0) as u64;
                let mut c = [0u8; 4];
                self.starts.get(system, first, &mut c).map_err(w)?;
                let slot = Field::get32(&c, 0);
                let mut o = [0u8; 4];
                Field::put32(&mut o, 0, v);
                self.order.set(system, slot as u64, &o).map_err(w)?;
                Field::put32(&mut c, 0, slot + 1);
                self.starts.set(system, first, &c).map_err(w)?;
            }
            v += 1;
        }
        v = 1;
        while v <= most_cap {
            let r = self.cap_interval(system, v)?;
            let flags = Field::get32(&r, 8);
            if flags & SEEN != 0 {
                let first = Field::get32(&r, 0) as u64;
                let mut c = [0u8; 4];
                self.starts.get(system, first, &mut c).map_err(w)?;
                let slot = Field::get32(&c, 0);
                let mut o = [0u8; 4];
                Field::put32(&mut o, 0, v | CAP_BIT);
                self.order.set(system, slot as u64, &o).map_err(w)?;
                Field::put32(&mut c, 0, slot + 1);
                self.starts.set(system, first, &c).map_err(w)?;
            }
            v += 1;
        }
        let mut caller_busy = init_caller_busy;
        let mut caller_reusable_at = [u64::MAX; 6];
        let mut int_busy = [0u64; 12];
        let max_callee = if allow_s0 {
            self.registers + 1
        } else {
            self.registers
        };
        let mut flt_busy = [0u64; 12];
        let mut int_slot_busy = [0u64; SLOT_POOL];
        let mut cap_slot_busy = [0u64; SLOT_POOL];
        let mut next_int_slot = SLOT_POOL as u32;
        let mut next_cap_slot = SLOT_POOL as u32;
        let mut max_real_cap_slot = 0u32;
        let mut remat_vregs = [0u32; 192];
        let mut remat_count = 0usize;
        let clobber_len = self.clobber_count;
        let mut clobber_cursor = 0usize;
        k = 0;
        while k < wanted {
            let mut o = [0u8; 4];
            self.order.get(system, k as u64, &mut o).map_err(w)?;
            let raw = Field::get32(&o, 0);
            let is_cap = raw & CAP_BIT != 0;
            let v = raw & !CAP_BIT;
            let mut r = self.get_any_interval(system, is_cap, v)?;
            let first = Field::get32(&r, 0) as u64;
            let last = Field::get32(&r, 4) as u64;
            let flags = Field::get32(&r, 8);
            while clobber_cursor < clobber_len && (self.clobbers[clobber_cursor] as u64) <= first {
                clobber_cursor += 1;
            }
            let crosses_clobber =
                clobber_cursor < clobber_len && (self.clobbers[clobber_cursor] as u64) < last;
            let is_cap_remat = allow_s0
                && self.xlen == 4
                && self.registers <= 2
                && is_cap
                && (flags & CAP_REMAT_OK != 0)
                && (flags & CAP_REMAT_NO == 0)
                && remat_count < remat_vregs.len();
            let mut assigned = false;
            *steps += 1;
            if *steps < REGALLOC_STEP_CAP && flags & OWNED == 0 {
                if !has_asm && !is_cap && is_float_only(flags) {
                    let mut g = 0;
                    while g < 12 {
                        if flt_busy[g] <= first {
                            break;
                        }
                        g += 1;
                    }
                    if g < 12 {
                        flt_busy[g] = last + 1;
                        let new_flags = flags | IS_FLOAT_ALLOC | ((g as u32 + 1) << GIVEN);
                        Field::put32(&mut r, 8, new_flags);
                        self.set_interval(system, v, &r)?;
                        assigned = true;
                    }
                }
                if !assigned && !crosses_clobber {
                    let start_g = ((flags & MIN_ARG_MASK) >> MIN_ARG_SHIFT) as usize;
                    let mut g = start_g;
                    while g < 6 {
                        if caller_busy[g] <= first {
                            break;
                        }
                        g += 1;
                    }
                    if g == 6 && self.xlen == 4 && self.registers <= 2 {
                        g = start_g;
                        while g < 6 {
                            if caller_reusable_at[g] == first {
                                break;
                            }
                            g += 1;
                        }
                    }
                    if g < 6 {
                        caller_busy[g] = if (flags & USED_FIRST == 0)
                            && first < last
                            && g == 0
                            && (flags & SINGLE_CALL_ARG != 0)
                        {
                            last
                        } else {
                            last + 1
                        };
                        caller_reusable_at[g] = if (flags & USED_FIRST == 0)
                            && first < last
                            && (flags & LAST_REUSABLE != 0)
                        {
                            last
                        } else {
                            u64::MAX
                        };
                        let new_flags = flags | IS_CALLER_ALLOC | ((g as u32 + 1) << GIVEN);
                        Field::put32(&mut r, 8, new_flags);
                        self.set_any_interval(system, is_cap, v, &r)?;
                        assigned = true;
                    }
                }
                if !assigned && !has_asm && !is_cap_remat {
                    let mut g = 0;
                    while g < max_callee {
                        if int_busy[g] <= first {
                            break;
                        }
                        g += 1;
                    }
                    if g < max_callee {
                        int_busy[g] = last + 1;
                        let new_flags = flags | ((g as u32 + 1) << GIVEN);
                        Field::put32(&mut r, 8, new_flags);
                        self.set_any_interval(system, is_cap, v, &r)?;
                        assigned = true;
                    }
                }
            }
            if !assigned {
                if is_cap_remat {
                    remat_vregs[remat_count] = v;
                    remat_count += 1;
                } else {
                    let pool = if is_cap {
                        &mut cap_slot_busy
                    } else {
                        &mut int_slot_busy
                    };
                    let mut s = 0;
                    while s < SLOT_POOL {
                        let free = if pool[s] == 0 {
                            true
                        } else if flags & USED_FIRST != 0 {
                            pool[s] < first
                        } else {
                            pool[s] <= first
                        };
                        if free {
                            break;
                        }
                        s += 1;
                    }
                    let slot_num = if s < SLOT_POOL {
                        pool[s] = if first < last { last } else { last + 1 };
                        s as u32 + 1
                    } else if is_cap {
                        next_cap_slot += 1;
                        next_cap_slot
                    } else {
                        next_int_slot += 1;
                        next_int_slot
                    };
                    if is_cap && slot_num > max_real_cap_slot {
                        max_real_cap_slot = slot_num;
                    }
                    let new_flags = flags | IS_SLOT_REMAP | (slot_num << GIVEN);
                    Field::put32(&mut r, 8, new_flags);
                    self.set_any_interval(system, is_cap, v, &r)?;
                }
            }
            k += 1;
        }
        let mut next_remat_slot = max_real_cap_slot + 1;
        let mut ri = 0usize;
        while ri < remat_count {
            let v = remat_vregs[ri];
            let mut r = self.cap_interval(system, v)?;
            let first = Field::get32(&r, 0) as u64;
            let last = Field::get32(&r, 4) as u64;
            let flags = Field::get32(&r, 8);
            let slot_num = if next_remat_slot <= CAP_REMAT_SLOT_MAX {
                let s = next_remat_slot;
                next_remat_slot += 1;
                s
            } else {
                let mut s = 0;
                while s < SLOT_POOL {
                    let free = if cap_slot_busy[s] == 0 {
                        true
                    } else if flags & USED_FIRST != 0 {
                        cap_slot_busy[s] < first
                    } else {
                        cap_slot_busy[s] <= first
                    };
                    if free {
                        break;
                    }
                    s += 1;
                }
                if s < SLOT_POOL {
                    cap_slot_busy[s] = if first < last { last } else { last + 1 };
                    s as u32 + 1
                } else {
                    next_cap_slot += 1;
                    next_cap_slot
                }
            };
            let new_flags = flags | IS_SLOT_REMAP | (slot_num << GIVEN);
            Field::put32(&mut r, 8, new_flags);
            self.set_cap_interval(system, v, &r)?;
            ri += 1;
        }
        Ok(())
    }

    fn set_any_interval(
        &mut self,
        system: &mut System,
        cap: bool,
        n: u32,
        r: &[u8; INTERVAL],
    ) -> Result<(), Error> {
        if cap {
            self.set_cap_interval(system, n, r)
        } else {
            self.set_interval(system, n, r)
        }
    }

    fn set_cap_interval(
        &mut self,
        system: &mut System,
        n: u32,
        r: &[u8; INTERVAL],
    ) -> Result<(), Error> {
        let zero = [0u8; INTERVAL];
        while self.cap_intervals.length() <= n as u64 {
            self.cap_intervals
                .add(system, &zero)
                .map_err(Error::Window)?;
        }
        self.cap_intervals
            .set(system, n as u64, r)
            .map_err(Error::Window)
    }

    fn set_interval(
        &mut self,
        system: &mut System,
        n: u32,
        r: &[u8; INTERVAL],
    ) -> Result<(), Error> {
        let zero = [0u8; INTERVAL];
        while self.intervals.length() <= n as u64 {
            self.intervals.add(system, &zero).map_err(Error::Window)?;
        }
        self.intervals
            .set(system, n as u64, r)
            .map_err(Error::Window)
    }

    fn stretch(
        &mut self,
        system: &mut System,
        most: u32,
        cap: bool,
        steps: &mut u64,
    ) -> Result<bool, Error> {
        let w = Error::Window;
        let mut changed = true;
        let mut rounds = 0;
        while changed && rounds < 64 {
            changed = false;
            rounds += 1;
            let mut v = 1;
            while v <= most {
                let mut r = self.get_any_interval(system, cap, v)?;
                let flags = Field::get32(&r, 8);
                if flags & SEEN == 0 {
                    v += 1;
                    continue;
                }
                let mut first = Field::get32(&r, 0);
                let mut last = Field::get32(&r, 4);
                let mut l = 0;
                while l < self.loops.length() {
                    *steps += 1;
                    if *steps >= REGALLOC_STEP_CAP {
                        return Ok(false);
                    }
                    let mut lr = [0u8; 8];
                    self.loops.get(system, l, &mut lr).map_err(w)?;
                    let top = Field::get32(&lr, 0);
                    let bottom = Field::get32(&lr, 4);
                    let meets = first <= bottom && last >= top;
                    let inside = first >= top && last <= bottom;
                    if meets && (!inside || flags & USED_FIRST != 0) {
                        if top < first {
                            first = top;
                            changed = true;
                        }
                        if bottom > last {
                            last = bottom;
                            changed = true;
                            Field::put32(&mut r, 8, flags & !LAST_REUSABLE);
                        }
                    }
                    l += 1;
                }
                Field::put32(&mut r, 0, first);
                Field::put32(&mut r, 4, last);
                self.set_any_interval(system, cap, v, &r)?;
                v += 1;
            }
        }
        Ok(!changed)
    }

    fn write_function(
        &mut self,
        system: &mut System,
        output: File,
        allocate: bool,
    ) -> Result<(), Error> {
        let (orig_max_int, orig_max_cap, mut init_caller_busy) = if allocate && self.registers > 0 {
            if self.xlen == 4 && self.registers <= 2 {
                self.fold_slot_addrs(system)?;
                let (mi1, mc1, icb1) = self.promote_slots(system)?;
                self.propagate_copies(system)?;
                self.fold_slot_addrs(system)?;
                let before_r2 = self.lines.length();
                let (mi2, mc2, icb2) = self.promote_slots(system)?;
                let shift_r2 = self.lines.length().saturating_sub(before_r2);
                self.propagate_copies(system)?;
                let mut icb = icb1;
                let mut ri = 0usize;
                while ri < 6 {
                    if icb[ri] > 0 {
                        icb[ri] += shift_r2;
                    }
                    if icb2[ri] > icb[ri] {
                        icb[ri] = icb2[ri];
                    }
                    ri += 1;
                }
                let mi = if mi2 != u32::MAX { mi2 } else { mi1 };
                let mc = if mc2 != u32::MAX { mc2 } else { mc1 };
                (mi, mc, icb)
            } else {
                self.promote_slots(system)?
            }
        } else {
            (u32::MAX, u32::MAX, [0u64; 6])
        };
        let mut given = allocate
            && self.registers > 0
            && self.analyse(system, orig_max_int, orig_max_cap, init_caller_busy)?;
        if given
            && let Some(new_max_int) =
                self.rematerialise_constants(system, orig_max_int, &mut init_caller_busy)?
        {
            given = self.analyse(system, new_max_int, orig_max_cap, init_caller_busy)?;
        }
        let count = self.lines.length();
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        let mut i = 0;
        while i < count {
            let mut record = [0u8; 8];
            self.lines
                .get(system, i, &mut record)
                .map_err(Error::Window)?;
            let at = Field::get32(&record, 0) as u64;
            let n = (Field::get32(&record, 4) & !(1 << 31)) as usize;
            if n == 0 {
                i += 1;
                continue;
            }
            let mut line = [0u8; LINE];
            let n = self
                .text
                .copy(system, at, &mut line[..n.min(LINE)])
                .map_err(Error::Window)?;
            if !given {
                self.emit(system, output, &line[..n])?;
                self.emit(system, output, b"\n")?;
                i += 1;
                continue;
            }
            tokens(&line[..n], &mut t);
            if t.count == 3 {
                let head = &line[t.start[0] as usize..t.end[0] as usize];
                let t1 = &line[t.start[1] as usize..t.end[1] as usize];
                let t2 = &line[t.start[2] as usize..t.end[2] as usize];
                if head == b"fmv.x.d" || head == b"fmv.x.w" {
                    if let Some(v) = integer_register(t1) {
                        let r = self.interval(system, v)?;
                        let flags = Field::get32(&r, 8);
                        if flags & IS_FLOAT_ALLOC != 0 && flags >> GIVEN != 0 {
                            let fname =
                                float_name(FLOAT_CALLEE_SAVED[((flags >> GIVEN) - 1) as usize]);
                            let op: &[u8] = if head == b"fmv.x.d" {
                                b"(fsgnj.d "
                            } else {
                                b"(fsgnj.s "
                            };
                            self.emit(system, output, op)?;
                            self.emit(system, output, fname)?;
                            self.emit(system, output, b" ")?;
                            self.emit(system, output, t2)?;
                            self.emit(system, output, b" ")?;
                            self.emit(system, output, t2)?;
                            self.emit(system, output, b")\n")?;
                            i += 1;
                            continue;
                        }
                    }
                } else if (head == b"fmv.d.x" || head == b"fmv.w.x")
                    && let Some(v) = integer_register(t2)
                {
                    let r = self.interval(system, v)?;
                    let flags = Field::get32(&r, 8);
                    if flags & IS_FLOAT_ALLOC != 0 && flags >> GIVEN != 0 {
                        let fname = float_name(FLOAT_CALLEE_SAVED[((flags >> GIVEN) - 1) as usize]);
                        let op: &[u8] = if head == b"fmv.d.x" {
                            b"(fsgnj.d "
                        } else {
                            b"(fsgnj.s "
                        };
                        self.emit(system, output, op)?;
                        self.emit(system, output, t1)?;
                        self.emit(system, output, b" ")?;
                        self.emit(system, output, fname)?;
                        self.emit(system, output, b" ")?;
                        self.emit(system, output, fname)?;
                        self.emit(system, output, b")\n")?;
                        i += 1;
                        continue;
                    }
                }
            }
            let mut from = 0usize;
            let mut k = 0;
            while k < t.count {
                let s = t.start[k] as usize;
                let e = t.end[k] as usize;
                if let Some(v) = integer_register(&line[s..e]) {
                    let r = self.interval(system, v)?;
                    let flags = Field::get32(&r, 8);
                    let given = flags >> GIVEN;
                    if flags & IS_FLOAT_ALLOC == 0 && given != 0 {
                        self.emit(system, output, &line[from..s])?;
                        if flags & IS_SLOT_REMAP != 0 {
                            let mut buf = [0u8; 16];
                            let n = format_slot(false, given, &mut buf);
                            self.emit(system, output, &buf[..n])?;
                        } else if flags & IS_CALLER_ALLOC != 0 {
                            let name = integer_name(CALLER_REGS[(given - 1) as usize]);
                            self.emit(system, output, name)?;
                        } else {
                            let idx = (given - 1) as usize;
                            let reg = if idx < self.registers {
                                CALLEE_SAVED[idx]
                            } else {
                                8
                            };
                            let name = integer_name(reg);
                            self.emit(system, output, name)?;
                        }
                        from = e;
                    }
                } else if let Some(v) = capability_register(&line[s..e]) {
                    let r = self.cap_interval(system, v)?;
                    let flags = Field::get32(&r, 8);
                    let given = flags >> GIVEN;
                    if given != 0 {
                        self.emit(system, output, &line[from..s])?;
                        if flags & IS_SLOT_REMAP != 0 {
                            let mut buf = [0u8; 16];
                            let n = format_slot(true, given, &mut buf);
                            self.emit(system, output, &buf[..n])?;
                        } else if flags & IS_CALLER_ALLOC != 0 {
                            let name = integer_name(CALLER_REGS[(given - 1) as usize]);
                            self.emit(system, output, name)?;
                        } else {
                            let idx = (given - 1) as usize;
                            let reg = if idx < self.registers {
                                CALLEE_SAVED[idx]
                            } else {
                                8
                            };
                            let name = integer_name(reg);
                            self.emit(system, output, name)?;
                        }
                        from = e;
                    }
                }
                k += 1;
            }
            self.emit(system, output, &line[from..n])?;
            self.emit(system, output, b"\n")?;
            i += 1;
        }
        Ok(())
    }
}

fn capability_register(word: &[u8]) -> Option<u32> {
    if word.len() < 3 || word.len() > 9 || word[0] != b'%' || word[1] != b'c' {
        return None;
    }
    let mut n = 0u32;
    let mut i = 2;
    while i < word.len() {
        if !word[i].is_ascii_digit() {
            return None;
        }
        n = n * 10 + (word[i] - b'0') as u32;
        i += 1;
    }
    Some(n)
}

fn delimiter(b: u8) -> bool {
    b == b' '
        || b == b'\t'
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b','
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    h | 1
}

fn format_slot(cap: bool, n: u32, buf: &mut [u8; 16]) -> usize {
    let mut i = 0;
    buf[i] = b'%';
    i += 1;
    if cap {
        buf[i] = b'c';
        i += 1;
    }
    let mut digits = [0u8; 10];
    let mut d = 0;
    let mut v = n;
    if v == 0 {
        digits[0] = b'0';
        d = 1;
    } else {
        while v > 0 {
            digits[d] = b'0' + (v % 10) as u8;
            v /= 10;
            d += 1;
        }
    }
    while d > 0 {
        d -= 1;
        buf[i] = digits[d];
        i += 1;
    }
    i
}

fn has_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let last = hay.len() - needle.len();
    let mut i = 0;
    while i <= last {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn integer_register(word: &[u8]) -> Option<u32> {
    if word.len() < 2 || word.len() > 8 || word[0] != b'%' {
        return None;
    }
    let mut n = 0u32;
    let mut i = 1;
    while i < word.len() {
        if !word[i].is_ascii_digit() {
            return None;
        }
        n = n * 10 + (word[i] - b'0') as u32;
        i += 1;
    }
    Some(n)
}

fn is_clobber_head(head: &[u8]) -> bool {
    head == b"call"
        || head == b"return"
        || head == b"param"
        || head == b"asm-text"
        || head == b"asm-operands"
        || head.starts_with(b"cmpxchg")
        || head.starts_with(b"amo")
        || head.starts_with(b"lr.")
        || head.starts_with(b"sc.")
}

fn is_float_move_head(head: &[u8]) -> Option<bool> {
    match head {
        b"fmv.x.d" | b"fmv.d.x" => Some(true),
        b"fmv.x.w" | b"fmv.w.x" => Some(false),
        _ => None,
    }
}

fn is_float_only(flags: u32) -> bool {
    flags & SEEN != 0
        && flags & OWNED == 0
        && flags & FLOAT_SEEN != 0
        && flags & NON_FLOAT == 0
        && ((flags & FLOAT_DOUBLE != 0) != (flags & FLOAT_SINGLE != 0))
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'$'
}

fn is_int_literal(word: &[u8]) -> bool {
    if word.is_empty() {
        return false;
    }
    let bytes = if word[0] == b'-' { &word[1..] } else { word };
    if bytes.is_empty() {
        return false;
    }
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            return false;
        }
        i += 1;
    }
    true
}

fn is_reusable_use_op(head: &[u8]) -> bool {
    one_of(
        head,
        &[
            b"add",
            b"sub",
            b"and",
            b"or",
            b"xor",
            b"sll",
            b"srl",
            b"sra",
            b"slt",
            b"sltu",
            b"mul",
            b"div",
            b"divu",
            b"rem",
            b"remu",
            b"addi",
            b"andi",
            b"ori",
            b"xori",
            b"slli",
            b"srli",
            b"srai",
            b"slti",
            b"sltiu",
            b"cincaddr",
            b"cincaddrimm",
            b"csetbounds",
            b"csetboundsimm",
            b"cmove",
        ],
    )
}

fn is_root_function(name: &[u8], line: &[u8], keep_c_always_inline: bool) -> bool {
    if has_bytes(line, b":entry true")
        || has_bytes(line, b":libcall")
        || has_bytes(line, b":export true")
        || has_bytes(line, b":constructor")
        || has_bytes(line, b":destructor")
        || has_bytes(line, b":interrupt")
        || has_bytes(line, b":naked true")
        || has_bytes(line, b":used true")
    {
        return true;
    }
    if has_bytes(line, b":private true")
        || has_bytes(line, b":visibility :internal")
        || (!keep_c_always_inline
            && (has_bytes(line, b":inline :always")
                || has_bytes(line, b":inline :hint")
                || has_bytes(line, b":inline true")))
        || has_bytes(line, b":cpp/in-class true")
        || has_bytes(line, b":cpp/template true")
        || name.starts_with(b"_ZN12_GLOBAL__N_")
        || name.starts_with(b"_ZNK12_GLOBAL__N_")
        || has_bytes(name, b"__cap_lambda_")
    {
        return false;
    }
    true
}

fn is_root_global(name: &[u8], line: &[u8]) -> bool {
    if has_bytes(line, b":section ")
        || has_bytes(line, b":export true")
        || has_bytes(line, b":init-array")
        || has_bytes(line, b":used true")
        || name.starts_with(b"__default_")
        || name.starts_with(b"__export")
    {
        return true;
    }
    if has_bytes(line, b":private true")
        || name.starts_with(b"_ZN12_GLOBAL__N_")
        || name.starts_with(b"_ZNK12_GLOBAL__N_")
        || name.starts_with(b"str.")
    {
        return false;
    }
    true
}

fn tokens(line: &[u8], t: &mut Tokens) {
    t.count = 0;
    let mut i = 0;
    while i < line.len() {
        let b = line[i];
        if b == b';' {
            return;
        }
        if b == b'"' {
            i += 1;
            while i < line.len() && line[i] != b'"' {
                if line[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        if delimiter(b) {
            i += 1;
            continue;
        }
        let s = i;
        while i < line.len() && !delimiter(line[i]) && line[i] != b'"' {
            i += 1;
        }
        if t.count < TOKENS {
            t.start[t.count] = s as u16;
            t.end[t.count] = i as u16;
            t.count += 1;
        }
    }
}
