// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::tables::operand::Class;
use crate::tables::row::Row;
use crate::tables::set::Set;

pub const SLOTS: usize = 8;

pub const SP: u16 = u16::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Value,
    Base,
    Offset,
}

#[derive(Clone, Copy)]
pub struct Slot {
    pub operand: u16,
    pub role: Role,
    pub optional: bool,
    pub default: i64,
}

#[derive(Clone, Copy)]
pub struct Order {
    pub slots: [Slot; SLOTS],
    pub count: usize,
    pub memory: bool,
    pub no_offset: bool,
}

const EMPTY: Slot = Slot {
    operand: SP,
    role: Role::Value,
    optional: false,
    default: 0,
};

pub fn whole(set: &Set, o: usize) -> usize {
    let p = set.operands[o].part_of;
    if p.is_empty() {
        return o;
    }
    match set.operand(p.get()) {
        Some(w) => w,
        None => o,
    }
}

pub(crate) fn destination(name: &[u8]) -> bool {
    name.starts_with(b"rd")
        || name.starts_with(b"fd")
        || name.starts_with(b"cd")
        || name == b"vd"
        || name == b"vs3"
        || name == b"p_rd_p"
        || name.starts_with(b"zvt_mtd")
}

fn flag(name: &[u8]) -> Option<i64> {
    match name {
        b"vm" => Some(1),
        b"rm" => Some(7),
        b"aq" | b"rl" | b"aqrl" | b"nf" => Some(0),
        _ => None,
    }
}

fn base(name: &[u8]) -> bool {
    name == b"rs1" || name == b"rs1_p" || name == b"cs1" || name == b"cs1_n0" || name == b"cs1_p"
}

pub fn class_in(set: &Set, r: usize, o: usize) -> Class {
    let op = &set.operands[o];
    let row = &set.rows[r];
    if op.class == Class::Integer && row.wide && row.matched & 0x7f == 0x57 {
        let funct3 = (row.matched >> 12) & 7;
        let n = op.name.get();
        if (funct3 == 5 && n == b"rs1") || (funct3 == 1 && n == b"rd") {
            return Class::Float;
        }
    }
    op.class
}

fn multiply_add(name: &[u8]) -> bool {
    if name.is_empty() || name[0] != b'v' {
        return false;
    }
    let mut end = 0;
    while end < name.len() && name[end] != b'.' {
        end += 1;
    }
    let base = &name[..end];
    base.ends_with(b"macc")
        || base.ends_with(b"maccu")
        || base.ends_with(b"maccsu")
        || base.ends_with(b"maccus")
        || base.ends_with(b"msac")
        || base.ends_with(b"madd")
        || base.ends_with(b"msub")
        || base.ends_with(b"maccbf16")
}

fn vector(name: &[u8]) -> bool {
    name == b"vd"
        || name == b"vs1"
        || name == b"vs2"
        || name == b"vs3"
        || name == b"vs2x8"
        || name == b"vm"
}

fn memory(set: &Set, row: &Row, w: &[usize]) -> bool {
    let name = row.name.get();
    let mut i = 0;
    while i < w.len() {
        let n = set.operands[w[i]].name.get();
        if (!row.wide && n.starts_with(b"c_uimm")) || n == b"cs1_n0" {
            return true;
        }
        i += 1;
    }
    if !row.wide {
        return false;
    }
    if name.starts_with(b"hlv")
        || name.starts_with(b"hsv")
        || name.starts_with(b"prefetch.")
        || name.starts_with(b"cbo.")
    {
        return true;
    }
    let major = row.matched & 0x7f;
    major == 0x03 || major == 0x07 || major == 0x23 || major == 0x27 || major == 0x2f
}

struct Builder {
    order: Order,
    used: [bool; SLOTS],
}

impl Builder {
    fn add(&mut self, operand: u16, role: Role) {
        if self.order.count < SLOTS {
            self.order.slots[self.order.count] = Slot {
                operand,
                role,
                optional: false,
                default: 0,
            };
            self.order.count += 1;
        }
    }

    fn take(&mut self, w: &[usize], i: usize, role: Role) {
        if !self.used[i] {
            self.used[i] = true;
            self.add(w[i] as u16, role);
        }
    }
}

pub fn of(set: &Set, r: usize) -> Order {
    let row = &set.rows[r];
    let mut w = [0usize; SLOTS];
    let mut count = 0;
    let mut i = 0;
    while i < row.operand_count {
        let x = whole(set, row.operands[i] as usize);
        let mut seen = false;
        let mut j = 0;
        while j < count {
            if w[j] == x {
                seen = true;
            }
            j += 1;
        }
        if !seen && count < SLOTS {
            w[count] = x;
            count += 1;
        }
        i += 1;
    }
    let w = &w[..count];
    let mut b = Builder {
        order: Order {
            slots: [EMPTY; SLOTS],
            count: 0,
            memory: memory(set, row, w),
            no_offset: true,
        },
        used: [false; SLOTS],
    };
    let name = row.name.get();
    if name.starts_with(b"fence") || name.starts_with(b"pause") {
        fence(set, w, &mut b);
        return b.order;
    }
    let mut is_vector = false;
    i = 0;
    while i < count {
        if vector(set.operands[w[i]].name.get()) {
            is_vector = true;
        }
        i += 1;
    }
    let last = if count > 0 {
        set.operands[w[count - 1]].name.get()
    } else {
        b""
    };
    let first = if count > 0 {
        set.operands[w[0]].name.get()
    } else {
        b""
    };
    let by_bits =
        count >= 2 && (destination(last) || first == b"vm" || first == b"nf" || is_vector);
    i = 0;
    while i < count {
        let nm = set.operands[w[i]].name.get();
        if destination(nm) {
            b.take(w, i, Role::Value);
        }
        i += 1;
    }
    i = 0;
    while i < count {
        let c = set.operands[w[i]].class;
        if c == Class::Csr || c == Class::Special {
            b.take(w, i, Role::Value);
        }
        i += 1;
    }
    let memory = b.order.memory;
    if by_bits {
        if memory {
            i = 0;
            while i < count {
                if base(set.operands[w[i]].name.get()) {
                    b.take(w, i, Role::Base);
                }
                i += 1;
            }
        }
        if is_vector {
            if multiply_add(name) {
                i = count;
                while i > 0 {
                    i -= 1;
                    if flag(set.operands[w[i]].name.get()).is_none() {
                        b.take(w, i, Role::Value);
                    }
                }
            } else {
                i = 0;
                while i < count {
                    let nm = set.operands[w[i]].name.get();
                    if (nm == b"vs2" || nm == b"vs2x8") && flag(nm).is_none() {
                        b.take(w, i, Role::Value);
                    }
                    i += 1;
                }
                i = 0;
                while i < count {
                    if flag(set.operands[w[i]].name.get()).is_none() {
                        b.take(w, i, Role::Value);
                    }
                    i += 1;
                }
            }
        } else {
            i = count;
            while i > 0 {
                i -= 1;
                if flag(set.operands[w[i]].name.get()).is_none() {
                    b.take(w, i, Role::Value);
                }
            }
        }
    } else if memory {
        let mut has_base = false;
        i = 0;
        while i < count {
            let o = &set.operands[w[i]];
            if base(o.name.get()) {
                has_base = true;
            } else if o.class.register() && flag(o.name.get()).is_none() {
                b.take(w, i, Role::Value);
            }
            i += 1;
        }
        i = 0;
        while i < count {
            if base(set.operands[w[i]].name.get()) {
                b.take(w, i, Role::Base);
            }
            i += 1;
        }
        if !has_base {
            b.add(SP, Role::Base);
        }
        i = 0;
        while i < count {
            let o = &set.operands[w[i]];
            if !o.class.register() && flag(o.name.get()).is_none() && !b.used[i] {
                b.take(w, i, Role::Offset);
                b.order.no_offset = false;
            }
            i += 1;
        }
    } else {
        i = 0;
        while i < count {
            let o = &set.operands[w[i]];
            if o.class.register() && flag(o.name.get()).is_none() {
                b.take(w, i, Role::Value);
            }
            i += 1;
        }
        i = 0;
        while i < count {
            let o = &set.operands[w[i]];
            if flag(o.name.get()).is_none() && !b.used[i] {
                let nm = o.name.get();
                if nm == b"c_nzimm10" || nm == b"c_nzuimm10" {
                    b.add(SP, Role::Value);
                }
                b.take(w, i, Role::Value);
            }
            i += 1;
        }
    }
    i = 0;
    while i < count {
        if set.operands[w[i]].name.get() == b"vm" {
            b.take(w, i, Role::Value);
        }
        i += 1;
    }
    i = 0;
    while i < count {
        if flag(set.operands[w[i]].name.get()).is_some() {
            b.take(w, i, Role::Value);
        }
        i += 1;
    }
    let mut k = 0;
    while k < b.order.count {
        let s = b.order.slots[k];
        if s.operand != SP
            && let Some(d) = flag(set.operands[s.operand as usize].name.get())
        {
            b.order.slots[k].optional = true;
            b.order.slots[k].default = d;
        }
        k += 1;
    }
    if name == b"sfence.vma" {
        k = 0;
        while k < b.order.count {
            b.order.slots[k].optional = true;
            b.order.slots[k].default = 0;
            k += 1;
        }
    }
    b.order
}

fn fence(set: &Set, w: &[usize], b: &mut Builder) {
    let mut i = 0;
    while i < w.len() {
        let nm = set.operands[w[i]].name.get();
        if nm == b"pred" || nm == b"succ" {
            b.take(w, i, Role::Value);
        }
        i += 1;
    }
    i = 0;
    while i < w.len() {
        b.take(w, i, Role::Value);
        i += 1;
    }
    let mut k = 0;
    while k < b.order.count {
        let nm = set.operands[b.order.slots[k].operand as usize].name.get();
        b.order.slots[k].optional = true;
        b.order.slots[k].default = if nm == b"pred" || nm == b"succ" {
            15
        } else {
            0
        };
        k += 1;
    }
}
