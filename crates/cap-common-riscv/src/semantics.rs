// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod ref_state;
pub mod sem_error;
pub mod sem_keyword;
pub mod sem_node;
pub mod sem_op;
pub mod sem_rule;
pub mod sem_section;
pub mod semantics_table;
pub mod step_trap;

use crate::capability::cheriot::Capability as CheriotCap;
use crate::capability::y::{Capability as YCap, Permissions as YPermissions};
pub use crate::semantics::ref_state::RefState;
pub use crate::semantics::sem_error::SemError;
pub use crate::semantics::sem_keyword::SemKeyword;
pub use crate::semantics::sem_node::SemNode;
pub use crate::semantics::sem_op::SemOp;
pub use crate::semantics::sem_rule::SemRule;
pub use crate::semantics::sem_section::SemSection;
pub use crate::semantics::semantics_table::SemanticsTable;
pub use crate::semantics::step_trap::StepTrap;
use crate::tables::name::{NAME, Name};

pub const MAX_ARGS: usize = 4;
pub const MAX_LOCALS: usize = 8;
pub const MAX_NAME: usize = NAME;
pub const MAX_NODES: usize = 2048;
pub const MAX_OPS: usize = 6;
pub const MAX_RULES: usize = 256;
pub const MEM_WINDOW: usize = 256;
pub const SEMANTICS_TABLE: &[u8] = include_bytes!("../../../tables/semantics/riscv.lisp");
pub type SemExpr = SemNode;

const MAX_DEPTH: usize = 32;
const Y_ADDRESS_LIMIT: u128 = 1 << 64;

struct EvalCtx<'a> {
    section: SemSection,
    state: &'a mut RefState,
    operands: &'a [i64],
    locals: [Val; MAX_LOCALS],
    pc_written: bool,
}

struct LocalScope {
    names: [Name; MAX_LOCALS],
    count: usize,
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
}

#[derive(Clone, Copy)]
enum Val {
    Unit,
    Int(u64),
    Bool(bool),
    Keyword(SemKeyword),
    YCap(YCap),
    ChCap(CheriotCap),
}

impl LocalScope {
    fn empty() -> LocalScope {
        LocalScope {
            names: [Name::empty(); MAX_LOCALS],
            count: 0,
        }
    }

    fn find(&self, text: &[u8]) -> Option<u8> {
        let mut i = self.count;
        while i > 0 {
            i -= 1;
            if self.names[i].get() == text {
                return Some(i as u8);
            }
        }
        None
    }

    fn push(&mut self, name: Name) -> Result<u8, SemError> {
        if self.count >= MAX_LOCALS {
            return Err(SemError::TooManyLocals);
        }
        let slot = self.count as u8;
        self.names[self.count] = name;
        self.count += 1;
        Ok(slot)
    }
}

impl<'a> Parser<'a> {
    fn expect(&mut self, ch: u8) -> Result<(), SemError> {
        self.skip_ws();
        if self.pos >= self.src.len() {
            return Err(SemError::UnexpectedEof);
        }
        if self.src[self.pos] != ch {
            return Err(SemError::ExpectedChar(ch));
        }
        self.pos += 1;
        Ok(())
    }

    fn parse_expr(
        &mut self,
        table: &mut SemanticsTable,
        rule: &SemRule,
        locals: &mut LocalScope,
        depth: usize,
    ) -> Result<u16, SemError> {
        if depth >= MAX_DEPTH {
            return Err(SemError::DepthExceeded);
        }
        let b = match self.peek() {
            Some(b) => b,
            None => return Err(SemError::UnexpectedEof),
        };
        if b == b'(' {
            self.pos += 1;
            let head = self.read_atom()?;
            if head == b"let" {
                return self.parse_let(table, rule, locals, depth + 1);
            }
            if head == b"seq" {
                return self.parse_seq(table, rule, locals, depth + 1);
            }
            if head == b"when" {
                return self.parse_when(table, rule, locals, depth + 1);
            }
            let op = match SemOp::parse(head) {
                Some(o) => o,
                None => return Err(SemError::UnknownOperator),
            };
            let mut args = [0u16; MAX_ARGS];
            let mut count = 0usize;
            loop {
                match self.peek() {
                    None => return Err(SemError::UnexpectedEof),
                    Some(b')') => {
                        self.pos += 1;
                        break;
                    }
                    Some(_) => {
                        if count >= MAX_ARGS {
                            return Err(SemError::TooManyArgs);
                        }
                        args[count] = self.parse_expr(table, rule, locals, depth + 1)?;
                        count += 1;
                    }
                }
            }
            return table.alloc_node(SemNode::Call {
                op,
                args,
                count: count as u8,
            });
        }

        let atom = self.read_atom()?;
        let node = if atom.len() >= 2
            && (atom[0] == b'#' || atom[0] == b'0')
            && (atom[1] == b'x' || atom[1] == b'X')
        {
            let mut hex = &atom[2..];
            if !hex.is_empty() && hex[hex.len() - 1] == b'N' {
                hex = &hex[..hex.len() - 1];
            }
            SemNode::Int(parse_hex_u64(hex)?)
        } else if (atom[0] >= b'0' && atom[0] <= b'9')
            || (atom.len() >= 2 && atom[0] == b'-' && atom[1] >= b'0' && atom[1] <= b'9')
        {
            SemNode::Int(parse_dec_u64(atom)?)
        } else if atom == b"true" {
            SemNode::Bool(true)
        } else if atom == b"false" {
            SemNode::Bool(false)
        } else if atom[0] == b':' {
            match SemKeyword::parse(atom) {
                Some(kw) => SemNode::Keyword(kw),
                None => return Err(SemError::UnknownKeyword),
            }
        } else if atom == b"pc" {
            SemNode::Pc
        } else if atom == b"pcc" {
            SemNode::Pcc
        } else if let Some(slot) = locals.find(atom) {
            SemNode::Local(slot)
        } else if let Some(idx) = rule.operand_index(atom) {
            SemNode::Operand(idx as u8)
        } else if let Some(reg) = parse_fixed_reg(atom) {
            SemNode::FixedReg(reg)
        } else {
            return Err(SemError::UnknownSymbol);
        };
        table.alloc_node(node)
    }

    fn parse_file(&mut self, table: &mut SemanticsTable) -> Result<(), SemError> {
        let mut section: Option<SemSection> = None;
        while self.peek().is_some() {
            self.expect(b'(')?;
            let head = self.read_atom()?;
            if head == b"semantics" {
                let sec_atom = self.read_atom()?;
                let sec = match sec_atom {
                    b"rv64_imc" => SemSection::Rv64Imc,
                    b"rvy" => SemSection::Rvy,
                    b"cheriot" => SemSection::Cheriot,
                    _ => return Err(SemError::UnknownSection),
                };
                section = Some(sec);
                loop {
                    match self.peek() {
                        None => return Err(SemError::UnexpectedEof),
                        Some(b')') => {
                            self.pos += 1;
                            break;
                        }
                        Some(_) => self.skip_form(0)?,
                    }
                }
            } else if head == b"sem" {
                let sec = match section {
                    Some(s) => s,
                    None => return Err(SemError::MissingSection),
                };
                self.parse_sem_rule(table, sec)?;
            } else {
                return Err(SemError::UnexpectedForm);
            }
        }
        Ok(())
    }

    fn parse_let(
        &mut self,
        table: &mut SemanticsTable,
        rule: &SemRule,
        locals: &mut LocalScope,
        depth: usize,
    ) -> Result<u16, SemError> {
        self.expect(b'[')?;
        let saved_count = locals.count;
        let mut slots = [0u8; MAX_LOCALS];
        let mut vals = [0u16; MAX_LOCALS];
        let mut n = 0usize;
        loop {
            match self.peek() {
                None => return Err(SemError::UnexpectedEof),
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                Some(_) => {
                    if n >= MAX_LOCALS {
                        return Err(SemError::TooManyLocals);
                    }
                    let var_atom = self.read_atom()?;
                    let var_name = match Name::new(var_atom) {
                        Some(name) => name,
                        None => return Err(SemError::NameTooLong),
                    };
                    if self.peek() == Some(b']') {
                        return Err(SemError::BadLetBinding);
                    }
                    let val_node = self.parse_expr(table, rule, locals, depth + 1)?;
                    let slot = locals.push(var_name)?;
                    slots[n] = slot;
                    vals[n] = val_node;
                    n += 1;
                }
            }
        }
        let mut acc = self.parse_expr(table, rule, locals, depth + 1)?;
        self.expect(b')')?;
        locals.count = saved_count;

        let mut i = n;
        while i > 0 {
            i -= 1;
            acc = table.alloc_node(SemNode::Let {
                slot: slots[i],
                value: vals[i],
                body: acc,
            })?;
        }
        Ok(acc)
    }

    fn parse_sem_rule(
        &mut self,
        table: &mut SemanticsTable,
        section: SemSection,
    ) -> Result<(), SemError> {
        if table.rule_count >= MAX_RULES {
            return Err(SemError::TooManyRules);
        }
        let mnem_atom = self.read_atom()?;
        let name = match Name::new(mnem_atom) {
            Some(n) => n,
            None => return Err(SemError::NameTooLong),
        };
        let mut rule = SemRule::empty();
        rule.section = section;
        rule.name = name;

        self.expect(b'[')?;
        loop {
            match self.peek() {
                None => return Err(SemError::UnexpectedEof),
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                Some(_) => {
                    if rule.operand_count >= MAX_OPS {
                        return Err(SemError::TooManyOperands);
                    }
                    let op_atom = self.read_atom()?;
                    rule.operands[rule.operand_count] = match Name::new(op_atom) {
                        Some(n) => n,
                        None => return Err(SemError::NameTooLong),
                    };
                    rule.operand_count += 1;
                }
            }
        }

        let mut locals = LocalScope::empty();
        rule.body = self.parse_expr(table, &rule, &mut locals, 0)?;
        self.expect(b')')?;

        table.rules[table.rule_count] = rule;
        table.rule_count += 1;
        Ok(())
    }

    fn parse_seq(
        &mut self,
        table: &mut SemanticsTable,
        rule: &SemRule,
        locals: &mut LocalScope,
        depth: usize,
    ) -> Result<u16, SemError> {
        let mut items = [0u16; MAX_ARGS];
        let mut count = 0usize;
        loop {
            match self.peek() {
                None => return Err(SemError::UnexpectedEof),
                Some(b')') => {
                    self.pos += 1;
                    break;
                }
                Some(_) => {
                    if count >= MAX_ARGS {
                        return Err(SemError::TooManyArgs);
                    }
                    items[count] = self.parse_expr(table, rule, locals, depth + 1)?;
                    count += 1;
                }
            }
        }
        table.alloc_node(SemNode::Seq {
            items,
            count: count as u8,
        })
    }

    fn parse_when(
        &mut self,
        table: &mut SemanticsTable,
        rule: &SemRule,
        locals: &mut LocalScope,
        depth: usize,
    ) -> Result<u16, SemError> {
        let cond = self.parse_expr(table, rule, locals, depth + 1)?;
        let body = self.parse_expr(table, rule, locals, depth + 1)?;
        if self.peek() != Some(b')') {
            return Err(SemError::BadArity);
        }
        self.pos += 1;
        table.alloc_node(SemNode::When { cond, body })
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        if self.pos < self.src.len() {
            Some(self.src[self.pos])
        } else {
            None
        }
    }

    fn read_atom(&mut self) -> Result<&'a [u8], SemError> {
        self.skip_ws();
        if self.pos >= self.src.len() {
            return Err(SemError::UnexpectedEof);
        }
        let start = self.pos;
        while self.pos < self.src.len() && !is_delim(self.src[self.pos]) {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(SemError::ExpectedChar(self.src[self.pos]));
        }
        Ok(&self.src[start..self.pos])
    }

    fn skip_form(&mut self, depth: usize) -> Result<(), SemError> {
        if depth >= MAX_DEPTH {
            return Err(SemError::DepthExceeded);
        }
        let b = match self.peek() {
            Some(b) => b,
            None => return Err(SemError::UnexpectedEof),
        };
        if b == b'"' {
            return self.skip_string();
        }
        let close = match b {
            b'(' => b')',
            b'[' => b']',
            b'{' => b'}',
            _ => {
                let _ = self.read_atom()?;
                return Ok(());
            }
        };
        self.pos += 1;
        loop {
            match self.peek() {
                None => return Err(SemError::UnexpectedEof),
                Some(c) if c == close => {
                    self.pos += 1;
                    return Ok(());
                }
                Some(_) => self.skip_form(depth + 1)?,
            }
        }
    }

    fn skip_string(&mut self) -> Result<(), SemError> {
        self.expect(b'"')?;
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            self.pos += 1;
            if b == b'\\' && self.pos < self.src.len() {
                self.pos += 1;
            } else if b == b'"' {
                return Ok(());
            }
        }
        Err(SemError::UnterminatedString)
    }

    fn skip_ws(&mut self) {
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            if is_ws(b) {
                self.pos += 1;
            } else if b == b';' {
                while self.pos < self.src.len() && self.src[self.pos] != b'\n' {
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }
}

fn as_bool(v: Val) -> Result<bool, StepTrap> {
    match v {
        Val::Bool(b) => Ok(b),
        Val::Int(n) => Ok(n != 0),
        _ => Err(StepTrap::TypeError),
    }
}

fn as_ch(v: Val) -> Result<CheriotCap, StepTrap> {
    match v {
        Val::ChCap(c) => Ok(c),
        _ => Err(StepTrap::TypeError),
    }
}

fn as_int(v: Val) -> Result<u64, StepTrap> {
    match v {
        Val::Int(n) => Ok(n),
        _ => Err(StepTrap::TypeError),
    }
}

fn as_keyword(v: Val) -> Result<SemKeyword, StepTrap> {
    match v {
        Val::Keyword(k) => Ok(k),
        _ => Err(StepTrap::TypeError),
    }
}

fn as_y(v: Val) -> Result<YCap, StepTrap> {
    match v {
        Val::YCap(c) => Ok(c),
        _ => Err(StepTrap::TypeError),
    }
}

fn ch_check_auth(
    auth: CheriotCap,
    addr: u32,
    need_read: bool,
    need_write: bool,
    store_tag: bool,
) -> Result<(), StepTrap> {
    if !auth.tag {
        return Err(StepTrap::CapTag);
    }
    if auth.is_sealed() {
        return Err(StepTrap::CapSeal);
    }
    if (need_read && !auth.load)
        || (need_write && !auth.store)
        || (need_write && !auth.load_store_capability && store_tag)
    {
        return Err(StepTrap::CapPerm);
    }
    if !auth.in_bounds(addr, 8) {
        return Err(StepTrap::CapBounds);
    }
    if addr & 7 != 0 {
        return Err(StepTrap::Misaligned(u64::from(addr)));
    }
    Ok(())
}

fn ch_loaded_strip(mut loaded: CheriotCap, auth: CheriotCap) -> CheriotCap {
    if !auth.load_store_capability {
        loaded.tag = false;
    }
    if loaded.tag && !auth.load_global {
        loaded.global = false;
        if !loaded.is_sealed() {
            loaded.load_global = false;
        }
    }
    if loaded.tag && !auth.load_mutable && !loaded.is_sealed() {
        loaded.store = false;
        loaded.load_mutable = false;
    }
    loaded
}

fn ch_stored_strip(value: CheriotCap, auth: CheriotCap) -> CheriotCap {
    value.cleared_if(!auth.store_local && !value.global)
}

fn expect_arity(count: u8, expected: u8) -> Result<(), StepTrap> {
    if count == expected {
        Ok(())
    } else {
        Err(StepTrap::BadArity)
    }
}

fn is_delim(b: u8) -> bool {
    is_ws(b)
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b';'
        || b == b'"'
}

fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == b','
}

fn normalize_xlen(val: u64, xlen: u8) -> u64 {
    if xlen == 32 { val & 0xffff_ffff } else { val }
}

fn parse_dec_u64(text: &[u8]) -> Result<u64, SemError> {
    if text.is_empty() {
        return Err(SemError::InvalidInteger);
    }
    let (neg, digits) = if text[0] == b'-' {
        (true, &text[1..])
    } else {
        (false, text)
    };
    if digits.is_empty() {
        return Err(SemError::InvalidInteger);
    }
    let mut val = 0u64;
    let mut i = 0;
    while i < digits.len() {
        let b = digits[i];
        if b < b'0' || b > b'9' {
            return Err(SemError::InvalidInteger);
        }
        let d = (b - b'0') as u64;
        val = match val.checked_mul(10) {
            Some(v) => match v.checked_add(d) {
                Some(sum) => sum,
                None => return Err(SemError::InvalidInteger),
            },
            None => return Err(SemError::InvalidInteger),
        };
        i += 1;
    }
    if neg { Ok(val.wrapping_neg()) } else { Ok(val) }
}

fn parse_fixed_reg(text: &[u8]) -> Option<u8> {
    if text.len() < 2 || text.len() > 3 {
        return None;
    }
    let prefix = text[0];
    if prefix != b'x' && prefix != b'c' {
        return None;
    }
    let digits = &text[1..];
    if digits.len() == 2 && digits[0] == b'0' {
        return None;
    }
    let mut val = 0u8;
    let mut i = 0;
    while i < digits.len() {
        let b = digits[i];
        if b < b'0' || b > b'9' {
            return None;
        }
        val = val * 10 + (b - b'0');
        i += 1;
    }
    if val < 32 { Some(val) } else { None }
}

fn parse_hex_u64(digits: &[u8]) -> Result<u64, SemError> {
    if digits.is_empty() || digits.len() > 16 {
        return Err(SemError::InvalidInteger);
    }
    let mut val = 0u64;
    let mut i = 0;
    while i < digits.len() {
        let b = digits[i];
        let d = if b >= b'0' && b <= b'9' {
            (b - b'0') as u64
        } else if b >= b'a' && b <= b'f' {
            (b - b'a' + 10) as u64
        } else if b >= b'A' && b <= b'F' {
            (b - b'A' + 10) as u64
        } else {
            return Err(SemError::InvalidInteger);
        };
        val = (val << 4) | d;
        i += 1;
    }
    Ok(val)
}

fn y_check_auth(auth: YCap, addr: u64, need_read: bool, need_write: bool) -> Result<(), StepTrap> {
    if !auth.tag {
        return Err(StepTrap::CapTag);
    }
    if auth.is_malformed() || auth.is_sealed() {
        return Err(StepTrap::CapSeal);
    }
    let perms = auth.permissions();
    if (need_read && !perms.read) || (need_write && !perms.write) {
        return Err(StepTrap::CapPerm);
    }
    if !auth.in_bounds(addr, 16) {
        return Err(StepTrap::CapBounds);
    }
    if addr & 15 != 0 {
        return Err(StepTrap::Misaligned(addr));
    }
    Ok(())
}

fn y_clear_perms(source: YCap, mask: u64) -> YCap {
    let unpacked = YPermissions::unpack(source.packed_permissions() & !mask);
    let changed = source
        .with_permissions(unpacked.permissions)
        .with_level(unpacked.level)
        .with_software_permissions(unpacked.software);
    let modified = changed.permission_bits() != source.permission_bits()
        || changed.software_permissions() != source.software_permissions();
    changed.cleared_if((source.is_sealed() && modified) || source.is_malformed())
}

fn y_decode_bnds_uimm9(uimm9: u64) -> u64 {
    let immediate = (uimm9 as u32) & 0x1ff;
    let value = if immediate == 0 {
        0x1000
    } else if immediate >> 8 == 0 {
        immediate
    } else if immediate >> 5 == 0b1000 {
        (1 << 8) | ((immediate & 0xf) << 4) | (((immediate >> 4) & 1) << 3)
    } else {
        (((immediate >> 5) & 7) << 9) | ((immediate & 0x1f) << 4)
    };
    u64::from(value)
}

fn y_loaded_strip(loaded: YCap, authority: YCap) -> YCap {
    let auth_perms = authority.permissions();
    let mut loaded = loaded.cleared_if(!auth_perms.capability);
    if loaded.tag && !auth_perms.load_global {
        loaded = loaded.with_level(0);
    }
    if loaded.permissions_malformed() {
        return loaded;
    }
    let unsealed = loaded.tag && !loaded.is_sealed();
    let clear_mutable = unsealed && !auth_perms.load_mutable;
    let clear_global = unsealed && !auth_perms.load_global;
    if clear_mutable || clear_global {
        let mut perms = loaded.permissions();
        perms.write &= !clear_mutable;
        perms.load_mutable &= !clear_mutable;
        perms.load_global &= !clear_global;
        loaded = loaded.with_permissions(perms);
    }
    loaded
}

fn y_saturated(value: u128) -> u64 {
    if value >= Y_ADDRESS_LIMIT {
        u64::MAX
    } else {
        value as u64
    }
}

fn y_set_bounds(source: YCap, length: u64, exact: bool) -> YCap {
    let base = source.address;
    let top = u128::from(base) + u128::from(length);
    let inside = source.in_bounds_unwrapped(base, length);
    let result = source.set_bounds(base, top);
    let condition = !inside
        || (exact && !result.exact)
        || result.capability.is_malformed()
        || source.is_sealed();
    result.capability.cleared_if(condition)
}

fn y_set_bounds_round_down(source: YCap, length: u64) -> YCap {
    let base = source.address;
    let inside = source.in_bounds_unwrapped(base, length);
    let direct = source.set_bounds(base, u128::from(base) + u128::from(length));
    let changed = if direct.exact {
        direct.capability
    } else {
        let tz = base.trailing_zeros();
        let rounded_len: u64 = if tz < 3 {
            if length < 0x1000 { length } else { 0xfff }
        } else {
            let max_shift = tz.min(54);
            let leading = (length >> 13).leading_zeros() as i32 - 12;
            let exp = 52 - leading;
            let shift = if exp > 0 { (exp as u32) + 3 } else { 3 };
            if shift <= max_shift {
                let mask = !((1u64 << shift) - 1);
                length & mask
            } else {
                let max_len = 0x3ffu128 << max_shift;
                if max_len < u128::from(length) {
                    max_len as u64
                } else {
                    length
                }
            }
        };
        source
            .set_bounds(base, u128::from(base) + u128::from(rounded_len))
            .capability
    };
    let condition = !inside || changed.is_malformed() || source.is_sealed();
    changed.cleared_if(condition)
}

fn y_stored_strip(value: YCap, authority: YCap) -> YCap {
    let perms = authority.permissions();
    let value = value.cleared_if(!perms.capability);
    value.cleared_if(!perms.store_local && value.level() == 0)
}
