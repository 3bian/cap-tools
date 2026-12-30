// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::target::problem::Problem;

use super::bits::{Bits, Field};
use super::row::NONE;
use super::set::Set;

pub const SEARCH: u32 = 22;

const CHECKS: usize = 16;

#[derive(Clone, Copy)]
struct Check {
    operand: usize,
    bits: Bits,
}

struct Checks {
    list: [Check; CHECKS],
    count: usize,
    same: [(usize, usize); 4],
    same_count: usize,
}

impl Checks {
    fn new() -> Checks {
        Checks {
            list: [Check {
                operand: 0,
                bits: Bits::new(),
            }; CHECKS],
            count: 0,
            same: [(0, 0); 4],
            same_count: 0,
        }
    }
}

impl Set {
    pub fn decode(&self, word: u32, wide: bool) -> Option<usize> {
        let mut r = 0;
        while r < self.row_count {
            if self.decoding(r) && self.rows[r].wide == wide && self.rows[r].matches(word) {
                let mut checks = Checks::new();
                if self.gather(r, &mut checks).is_ok() && self.meets(&checks, word) {
                    return Some(r);
                }
            }
            r += 1;
        }
        None
    }

    pub fn example(&self, r: usize) -> Option<u32> {
        let row = &self.rows[r];
        let mut checks = Checks::new();
        if self.gather(r, &mut checks).is_err() {
            return None;
        }
        let free = self.searched(&checks) & !row.mask & if row.wide { u32::MAX } else { 0xffff };
        if free.count_ones() > SEARCH {
            return None;
        }
        let mut s = 0u32;
        loop {
            if self.meets(&checks, row.matched | s) {
                return Some(row.matched | s);
            }
            s = s.wrapping_sub(free) & free;
            if s == 0 {
                return None;
            }
        }
    }

    pub fn validate(&mut self) -> Result<(), Problem> {
        self.check_modified()?;
        self.resolve_aliases()?;
        self.check_overlap()
    }

    fn check_modified(&mut self) -> Result<(), Problem> {
        let mut i = 0;
        while i < self.modified_count {
            let (table, name) = self.modified[i];
            let mut found = false;
            let mut r = 0;
            while r < self.row_count {
                if self.rows[r].name == name {
                    found = true;
                    if let Some(t) = self.table(table.get())
                        && self.tables[t].usable
                        && self.rows[r].usable
                    {
                        self.rows[r].modified = true;
                    }
                }
                r += 1;
            }
            if !found && !self.partial {
                return Err(Problem::new(
                    b"E003",
                    &[
                        b"(modified ",
                        table.get(),
                        b" ...) names `",
                        name.get(),
                        b"`, which no table defines",
                    ],
                ));
            }
            i += 1;
        }
        Ok(())
    }

    fn check_overlap(&mut self) -> Result<(), Problem> {
        self.separated = 0;
        let mut a = 0;
        while a < self.row_count {
            if self.decoding(a) {
                let mut b = a + 1;
                while b < self.row_count {
                    if self.decoding(b) && self.pair(a, b)? {
                        self.separated += 1;
                    }
                    b += 1;
                }
            }
            a += 1;
        }
        Ok(())
    }

    fn decodable(&self, o: usize, v: u64, mask: u32) -> bool {
        let op = &self.operands[o];
        let mut i = 0;
        while i < op.not_count {
            if op.nots[i] as u64 == v {
                return false;
            }
            i += 1;
        }
        if op.signed || op.scale != 1 || (op.range.is_none() && op.value_count == 0) {
            return true;
        }
        let bits = mask.count_ones();
        let top = if bits >= 63 {
            i64::MAX
        } else {
            (1i64 << bits) - 1
        };
        let mut hi = op.limits().1;
        if op.value_count > 0 {
            hi = op.values[0];
            let mut k = 1;
            while k < op.value_count {
                if op.values[k] > hi {
                    hi = op.values[k];
                }
                k += 1;
            }
        }
        if hi > top {
            return true;
        }
        op.allows(v as i64)
    }

    fn decoding(&self, r: usize) -> bool {
        let row = &self.rows[r];
        row.usable && (!row.alias || row.decodes_as == NONE)
    }

    fn gather(&self, r: usize, checks: &mut Checks) -> Result<(), Problem> {
        let row = &self.rows[r];
        let first = checks.count;
        let mut i = 0;
        while i < row.operand_count {
            let o = row.operands[i] as usize;
            let part_of = self.operands[o].part_of;
            let whole = if part_of.is_empty() {
                o
            } else {
                match self.operand(part_of.get()) {
                    Some(w) => w,
                    None => o,
                }
            };
            let mut at = first;
            while at < checks.count && checks.list[at].operand != whole {
                at += 1;
            }
            if at == checks.count {
                if checks.count == CHECKS {
                    return Err(Problem::new(
                        b"E002",
                        &[b"row ", row.name.get(), b" has too many operands to check"],
                    ));
                }
                checks.list[at] = Check {
                    operand: whole,
                    bits: Bits::new(),
                };
                checks.count += 1;
            }
            let bits = self.operands[o].bits;
            let mut f = 0;
            while f < bits.count {
                let field: Field = bits.fields[f];
                checks.list[at].bits.add(field);
                f += 1;
            }
            i += 1;
        }
        let mut k = 0;
        while k < row.same_count {
            let (p, q) = row.same[k];
            let mut pi = first;
            while pi < checks.count && checks.list[pi].operand != p as usize {
                pi += 1;
            }
            let mut qi = first;
            while qi < checks.count && checks.list[qi].operand != q as usize {
                qi += 1;
            }
            if pi < checks.count && qi < checks.count && checks.same_count < checks.same.len() {
                checks.same[checks.same_count] = (pi, qi);
                checks.same_count += 1;
            }
            k += 1;
        }
        Ok(())
    }

    fn meets(&self, checks: &Checks, w: u32) -> bool {
        let mut i = 0;
        while i < checks.count {
            let c = &checks.list[i];
            if !self.decodable(c.operand, c.bits.get(w), c.bits.mask()) {
                return false;
            }
            i += 1;
        }
        i = 0;
        while i < checks.same_count {
            let (p, q) = checks.same[i];
            if checks.list[p].bits.get(w) != checks.list[q].bits.get(w) {
                return false;
            }
            i += 1;
        }
        true
    }

    fn pair(&self, a: usize, b: usize) -> Result<bool, Problem> {
        let x = &self.rows[a];
        let y = &self.rows[b];
        if x.wide != y.wide || (x.matched ^ y.matched) & x.mask & y.mask != 0 {
            return Ok(false);
        }
        if x.alias
            && y.alias
            && x.of_table == y.of_table
            && x.of_row == y.of_row
            && x.matched == y.matched
            && x.mask == y.mask
        {
            return Ok(false);
        }
        let fixed = x.mask | y.mask;
        let word = x.matched | y.matched;
        let mut checks = Checks::new();
        self.gather(a, &mut checks)?;
        self.gather(b, &mut checks)?;
        let width_mask = if x.wide { u32::MAX } else { 0xffff };
        let free = self.searched(&checks) & !fixed & width_mask;
        if free.count_ones() > SEARCH {
            return Err(self.problem(a, b, word, b"have too many constrained bits to check"));
        }
        let mut s = 0u32;
        loop {
            let w = word | s;
            if self.meets(&checks, w) {
                return Err(self.problem(a, b, w, b"both match"));
            }
            s = s.wrapping_sub(free) & free;
            if s == 0 {
                break;
            }
        }
        Ok(true)
    }

    fn problem(&self, a: usize, b: usize, word: u32, what: &[u8]) -> Problem {
        let mut h = [0u8; 10];
        let n = hex(word, self.rows[a].wide, &mut h);
        let ta = self.tables[self.rows[a].table as usize].name.get();
        let tb = self.tables[self.rows[b].table as usize].name.get();
        Problem::new(
            b"E002",
            &[
                b"rows ",
                ta,
                b"::",
                self.rows[a].name.get(),
                b" and ",
                tb,
                b"::",
                self.rows[b].name.get(),
                b" ",
                what,
                b" ",
                &h[..n],
            ],
        )
    }

    pub(crate) fn resolve_aliases(&mut self) -> Result<(), Problem> {
        let mut r = 0;
        while r < self.row_count {
            self.rows[r].decodes_as = NONE;
            if self.rows[r].alias {
                let of_table = self.rows[r].of_table;
                let of_row = self.rows[r].of_row;
                match self.find(of_table.get(), of_row.get()) {
                    Some(x) => {
                        let by = self.rows[x].replaced_by;
                        if by != NONE && by as usize != r {
                            self.rows[r].decodes_as = by;
                        } else if x != r && self.rows[x].usable {
                            self.rows[r].decodes_as = x as u16;
                        }
                    }
                    None => {
                        let t = self.rows[r].table as usize;
                        return Err(Problem::new(
                            b"E003",
                            &[
                                b"alias ",
                                self.tables[t].name.get(),
                                b"::",
                                self.rows[r].name.get(),
                                b" is {:of ",
                                of_table.get(),
                                b"::",
                                of_row.get(),
                                b"}, which no table defines",
                            ],
                        ));
                    }
                }
            }
            r += 1;
        }
        Ok(())
    }

    fn searched(&self, checks: &Checks) -> u32 {
        let mut bits = 0u32;
        let mut i = 0;
        while i < checks.count {
            let op = &self.operands[checks.list[i].operand];
            if op.not_count > 0 || op.range.is_some() || op.value_count > 0 {
                bits |= checks.list[i].bits.mask();
            }
            i += 1;
        }
        i = 0;
        while i < checks.same_count {
            let (p, q) = checks.same[i];
            bits |= checks.list[p].bits.mask() | checks.list[q].bits.mask();
            i += 1;
        }
        bits
    }
}

fn hex(value: u32, wide: bool, out: &mut [u8; 10]) -> usize {
    let digits = if wide { 8 } else { 4 };
    out[0] = b'#';
    out[1] = b'x';
    let mut i = 0;
    while i < digits {
        let d = ((value >> (4 * (digits - 1 - i))) & 15) as u8;
        out[2 + i] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
        i += 1;
    }
    2 + digits
}
