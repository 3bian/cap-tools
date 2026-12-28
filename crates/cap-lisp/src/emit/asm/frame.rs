// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number::align_up;

pub const SLOTS: usize = 2048;
pub const SLOT_NAME: usize = 80;

pub struct Frame {
    names: [[u8; SLOT_NAME]; SLOTS],
    lengths: [u8; SLOTS],
    offsets: [u64; SLOTS],
    sizes: [u32; SLOTS],
    aligns: [u16; SLOTS],
    is_param: [bool; SLOTS],
    first_use: [u32; SLOTS],
    last_use: [u32; SLOTS],
    scope_end: [u32; SLOTS],
    decl_depth: [u16; SLOTS],
    escaped: [bool; SLOTS],
    count: usize,
    named: u64,
    named_max: u64,
    scope_stack: [u64; 64],
    scope_depth: usize,
    scopes_disabled: bool,
    pub align: u64,
    pub integers: u32,
    pub capabilities: u32,
    pub vectors: u32,
    pub outgoing: u64,
    pub transfer: bool,
    pub callee: u32,
    pub float_callee: u32,
    pub has_call: bool,
    pub vararg_save: u64,
    pub dynamic_sp: bool,
    pub save_restore: bool,
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub ra: u64,
    pub s0: u64,
    pub save_ra: bool,
    pub callee: u64,
    pub float_callee: u64,
    pub named: u64,
    pub integers: u64,
    pub capabilities: u64,
    pub transfer: u64,
    pub size: u64,
    pub realigned: bool,
    pub dynamic_sp: bool,
    pub align: u64,
    pub millicode_id: u8,
    pub millicode_bytes: u64,
    pub extra_frame: u64,
}

impl Frame {
    pub fn new() -> Frame {
        Frame {
            names: [[0u8; SLOT_NAME]; SLOTS],
            lengths: [0u8; SLOTS],
            offsets: [0u64; SLOTS],
            sizes: [0u32; SLOTS],
            aligns: [1u16; SLOTS],
            is_param: [false; SLOTS],
            first_use: [u32::MAX; SLOTS],
            last_use: [0u32; SLOTS],
            scope_end: [u32::MAX; SLOTS],
            decl_depth: [0u16; SLOTS],
            escaped: [false; SLOTS],
            count: 0,
            named: 0,
            named_max: 0,
            scope_stack: [0; 64],
            scope_depth: 0,
            scopes_disabled: false,
            align: 1,
            integers: 0,
            capabilities: 0,
            vectors: 0,
            outgoing: 0,
            transfer: false,
            callee: 0,
            float_callee: 0,
            has_call: false,
            vararg_save: 0,
            dynamic_sp: false,
            save_restore: false,
        }
    }

    pub fn clear(&mut self) {
        self.count = 0;
        self.named = 0;
        self.named_max = 0;
        self.scope_depth = 0;
        self.scopes_disabled = false;
        self.align = 1;
        self.integers = 0;
        self.capabilities = 0;
        self.vectors = 0;
        self.outgoing = 0;
        self.transfer = false;
        self.callee = 0;
        self.float_callee = 0;
        self.has_call = false;
        self.vararg_save = 0;
        self.dynamic_sp = false;
        self.save_restore = false;
    }

    pub fn add(&mut self, name: &[u8], size: u64, align: u64, is_param: bool) -> bool {
        if self.find(name).is_some() {
            return true;
        }
        if name.len() > SLOT_NAME || self.count == SLOTS {
            return false;
        }
        let idx = self.count;
        self.names[idx][..name.len()].copy_from_slice(name);
        self.lengths[idx] = name.len() as u8;
        self.sizes[idx] = if size > u32::MAX as u64 {
            u32::MAX
        } else {
            size as u32
        };
        let a = if align == 0 { 1 } else { align };
        self.aligns[idx] = if a > u16::MAX as u64 {
            u16::MAX
        } else {
            a as u16
        };
        self.is_param[idx] = is_param;
        self.first_use[idx] = u32::MAX;
        self.last_use[idx] = 0;
        self.scope_end[idx] = u32::MAX;
        self.decl_depth[idx] = self.scope_depth as u16;
        self.escaped[idx] = false;
        self.count += 1;
        if size == 0 {
            self.offsets[idx] = 0;
            return true;
        }
        let at = align_up(self.named, a);
        self.offsets[idx] = at;
        self.named = at + size;
        if self.named > self.named_max {
            self.named_max = self.named;
        }
        if a > self.align {
            self.align = a;
        }
        true
    }

    pub fn named_max(&self) -> u64 {
        self.named_max
    }

    pub fn push_scope(&mut self) {
        if self.scopes_disabled {
            return;
        }
        if self.scope_depth < self.scope_stack.len() {
            self.scope_stack[self.scope_depth] = self.named;
        }
        self.scope_depth += 1;
    }

    pub fn pop_scope(&mut self, line: u32) {
        if self.scopes_disabled || self.scope_depth == 0 {
            return;
        }
        let closing = self.scope_depth as u16;
        let mut i = 0usize;
        while i < self.count {
            if !self.is_param[i] && self.decl_depth[i] == closing && self.scope_end[i] == u32::MAX {
                self.scope_end[i] = line;
            }
            i += 1;
        }
        self.scope_depth -= 1;
        if self.scope_depth < self.scope_stack.len() {
            self.named = self.scope_stack[self.scope_depth];
        }
    }

    pub fn disable_scopes(&mut self) {
        self.scopes_disabled = true;
        self.named = self.named_max;
    }

    pub fn note_use(&mut self, name: &[u8], line: u32, is_addr: bool) {
        let mut i = 0usize;
        while i < self.count {
            let n = self.lengths[i] as usize;
            if n == name.len() && &self.names[i][..n] == name {
                if line < self.first_use[i] {
                    self.first_use[i] = line;
                }
                if line > self.last_use[i] {
                    self.last_use[i] = line;
                }
                if is_addr {
                    self.escaped[i] = true;
                }
                return;
            }
            i += 1;
        }
    }

    pub fn find_index(&self, name: &[u8]) -> Option<u16> {
        let mut i = 0;
        while i < self.count {
            let n = self.lengths[i] as usize;
            if n == name.len() && &self.names[i][..n] == name {
                return Some(i as u16);
            }
            i += 1;
        }
        None
    }

    pub fn offset_of(&self, index: u16) -> u64 {
        let i = index as usize;
        if i < self.count { self.offsets[i] } else { 0 }
    }

    pub fn find(&self, name: &[u8]) -> Option<u64> {
        let mut i = 0;
        while i < self.count {
            let n = self.lengths[i] as usize;
            if n == name.len() && &self.names[i][..n] == name {
                return Some(self.offsets[i]);
            }
            i += 1;
        }
        None
    }

    pub fn pack_slots(&mut self, loops: &[(u32, u32)], max_line: u32) {
        if self.scopes_disabled || self.count == 0 {
            return;
        }
        let mut s_start = [0u32; SLOTS];
        let mut s_end = [0u32; SLOTS];
        let mut active = [false; SLOTS];
        let mut i = 0usize;
        while i < self.count {
            if self.sizes[i] == 0 {
                self.offsets[i] = 0;
            } else if self.is_param[i] {
                active[i] = true;
                s_start[i] = 0;
                s_end[i] = max_line;
            } else if self.first_use[i] <= self.last_use[i] {
                active[i] = true;
                let mut st = self.first_use[i];
                let mut en = if self.escaped[i] {
                    let se = if self.scope_end[i] == u32::MAX {
                        max_line
                    } else {
                        self.scope_end[i]
                    };
                    if self.last_use[i] > se {
                        self.last_use[i]
                    } else {
                        se
                    }
                } else {
                    self.last_use[i]
                };
                let mut round = 0u8;
                while round < 4 {
                    let mut changed = false;
                    let mut li = 0usize;
                    while li < loops.len() {
                        let (top, bot) = loops[li];
                        if st < top && en >= top && en < bot {
                            en = bot;
                            changed = true;
                        }
                        if st > top && st <= bot && en > bot {
                            st = top;
                            changed = true;
                        }
                        li += 1;
                    }
                    if !changed {
                        break;
                    }
                    round += 1;
                }
                s_start[i] = st;
                s_end[i] = en;
            } else {
                self.offsets[i] = 0;
            }
            i += 1;
        }

        let mut cur_param = 0u64;
        let mut new_align = 1u64;
        let mut order = [0u16; SLOTS];
        let mut norder = 0usize;
        i = 0;
        while i < self.count {
            if active[i] {
                let a = self.aligns[i] as u64;
                if a > new_align {
                    new_align = a;
                }
                if self.is_param[i] {
                    let at = align_up(cur_param, a);
                    self.offsets[i] = at;
                    cur_param = at + self.sizes[i] as u64;
                } else {
                    order[norder] = i as u16;
                    norder += 1;
                }
            }
            i += 1;
        }

        let mut oi = 1usize;
        while oi < norder {
            let key = order[oi];
            let kst = s_start[key as usize];
            let ksz = self.sizes[key as usize];
            let mut j = oi;
            while j > 0 {
                let prev = order[j - 1];
                let pst = s_start[prev as usize];
                let psz = self.sizes[prev as usize];
                if pst > kst || (pst == kst && psz < ksz) {
                    order[j] = prev;
                    j -= 1;
                } else {
                    break;
                }
            }
            order[j] = key;
            oi += 1;
        }

        let mut placed = [0u16; SLOTS];
        let mut nplaced = 0usize;
        let mut max_end = cur_param;
        oi = 0;
        while oi < norder {
            let si = order[oi] as usize;
            let sz = self.sizes[si] as u64;
            let al = self.aligns[si] as u64;
            let st = s_start[si];
            let en = s_end[si];
            let mut cand = align_up(cur_param, al);
            let mut guard = 0usize;
            while guard <= nplaced {
                let mut bumped = false;
                let mut pi = 0usize;
                while pi < nplaced {
                    let p = placed[pi] as usize;
                    if s_start[p] <= en && st <= s_end[p] {
                        let po = self.offsets[p];
                        let poe = po + self.sizes[p] as u64;
                        if cand < poe && cand + sz > po {
                            cand = align_up(poe, al);
                            bumped = true;
                            break;
                        }
                    }
                    pi += 1;
                }
                if !bumped {
                    break;
                }
                guard += 1;
            }
            self.offsets[si] = cand;
            if cand + sz > max_end {
                max_end = cand + sz;
            }
            placed[nplaced] = si as u16;
            nplaced += 1;
            oi += 1;
        }
        self.named = max_end;
        self.named_max = max_end;
        self.align = new_align;
    }

    pub fn size(&self, xlen: u64, cap: u64, saved: u64, flen: u64, entry: u64) -> Layout {
        if !self.has_call
            && self.named_max == 0
            && self.integers == 0
            && self.capabilities == 0
            && self.callee == 0
            && self.float_callee == 0
            && !self.transfer
            && self.outgoing == 0
            && self.vararg_save == 0
            && !self.dynamic_sp
        {
            return Layout {
                ra: 0,
                s0: 0,
                save_ra: false,
                callee: 0,
                float_callee: 0,
                named: 0,
                integers: 0,
                capabilities: 0,
                transfer: 0,
                size: 0,
                realigned: false,
                dynamic_sp: false,
                align: 1,
                millicode_id: u8::MAX,
                millicode_bytes: 0,
                extra_frame: 0,
            };
        }
        let mut align = self.align;
        if cap > align {
            align = cap;
        }
        let realigned = align > entry;
        let dynamic_sp = self.dynamic_sp && !realigned;
        let save_s0 = realigned || dynamic_sp;
        let save_ra = self.has_call;
        let callee_unit = if cap != 0 { cap } else { saved };
        let frame_align = if entry > 0 { entry } else { 16 };
        let callee_mask = if save_s0 {
            self.callee & !(1 << 11)
        } else {
            self.callee
        };
        if self.save_restore
            && save_ra
            && callee_mask != 0
            && !realigned
            && !dynamic_sp
            && !self.transfer
            && self.float_callee == 0
            && self.vararg_save == 0
        {
            let mut max_s: u8 = 0;
            if callee_mask & (1 << 11) != 0 {
                max_s = 0;
            }
            let mut k = 0usize;
            while k < 11 {
                if callee_mask & (1 << k) != 0 {
                    let s_idx = (k + 1) as u8;
                    if s_idx > max_s {
                        max_s = s_idx;
                    }
                }
                k += 1;
            }
            let millicode_bytes = align_up((max_s as u64 + 2) * callee_unit, frame_align);
            let region = self.align.max(1);
            let named = align_up(self.outgoing, region);
            let integers = align_up(named + self.named_max, xlen);
            let unit = if cap == 0 { xlen } else { cap };
            let capabilities = align_up(integers + self.integers as u64 * xlen, unit);
            let local_end = capabilities + self.capabilities as u64 * cap;
            let extra_frame = if local_end > 0 {
                align_up(local_end, frame_align)
            } else {
                0
            };
            let size = extra_frame + millicode_bytes;
            let ra = size - callee_unit;
            return Layout {
                ra,
                s0: 0,
                save_ra: true,
                callee: extra_frame,
                float_callee: extra_frame,
                named,
                integers,
                capabilities,
                transfer: local_end,
                size,
                realigned: false,
                dynamic_sp: false,
                align,
                millicode_id: max_s,
                millicode_bytes,
                extra_frame,
            };
        }
        let ra = align_up(self.outgoing, saved);
        let saves = (if save_ra { saved } else { 0 }) + (if save_s0 { saved } else { 0 });
        let s0 = if save_ra { ra + saved } else { ra };
        let region = if realigned && align > entry {
            align
        } else {
            self.align.max(1)
        };
        let callee = align_up(ra + saves, callee_unit);
        let after_callee = callee + callee_mask.count_ones() as u64 * callee_unit;
        let f_unit = if flen != 0 { flen } else { 8 };
        let float_callee = if self.float_callee != 0 {
            align_up(after_callee, f_unit)
        } else {
            after_callee
        };
        let after_float = float_callee + self.float_callee.count_ones() as u64 * f_unit;
        let named = align_up(after_float, region);
        let integers = align_up(named + self.named_max, xlen);
        let unit = if cap == 0 { xlen } else { cap };
        let capabilities = align_up(integers + self.integers as u64 * xlen, unit);
        let end = capabilities + self.capabilities as u64 * cap;
        let transfer = align_up(end, 8);
        let end = if self.transfer { transfer + 8 } else { end };
        let end = end + self.vararg_save;
        let mut size = align_up(end, frame_align);
        if realigned {
            size += align;
        }
        Layout {
            ra,
            s0,
            save_ra,
            callee,
            float_callee,
            named,
            integers,
            capabilities,
            transfer,
            size,
            realigned,
            dynamic_sp,
            align,
            millicode_id: u8::MAX,
            millicode_bytes: 0,
            extra_frame: 0,
        }
    }
}
