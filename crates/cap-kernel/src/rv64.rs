// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::window::input::Input;
use cap_common_elf::binding::Binding;
use cap_common_elf::reader::Reader;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;
use cap_common_riscv::encoding::word::decode;
use cap_common_riscv::flavour::Flavour;
use cap_common_riscv::semantics::{
    MAX_ARGS, MAX_LOCALS, SemKeyword, SemNode, SemOp, SemSection, SemanticsTable,
};
use cap_common_riscv::tables::Tables;
use cap_common_riscv::tables::set::Set;

use crate::check::{Context, MAX_HYPS, Reject, expect_close, read_token};
use crate::expr::{CmpOp, ConstVal, Expr, Exprs, MAX_NAME, skip_sexpr, skip_ws};

pub const MAX_CODE: usize = 4096;
pub const MAX_STACK_SLOTS: usize = 64;
pub const MAX_PATHS: usize = 64;
pub const MAX_STEPS: usize = 256;
pub const MAX_PARAMS: usize = 8;
pub const MAX_CUTS: usize = 8;
pub const MAX_CUT_REGS: usize = 8;
pub const MAX_CALLEES: usize = 8;
pub const MAX_CALLEE_CLAUSES: usize = 8;
const MAX_EVAL_DEPTH: usize = 24;

#[derive(Clone, Copy)]
pub struct CutPoint {
    pub pc: usize,
    pub regs: [(u8, u16); MAX_CUT_REGS],
    pub reg_count: usize,
    pub inv: u16,
}

impl CutPoint {
    pub fn empty() -> CutPoint {
        CutPoint {
            pc: 0,
            regs: [(0, 0); MAX_CUT_REGS],
            reg_count: 0,
            inv: crate::expr::NO_EXPR,
        }
    }
}

#[derive(Clone, Copy)]
pub struct CalleeContract {
    pub call_pc: usize,
    pub pre: [u16; MAX_CALLEE_CLAUSES],
    pub pre_count: usize,
    pub post: [u16; MAX_CALLEE_CLAUSES],
    pub post_count: usize,
    pub ret_var: u16,
}

impl CalleeContract {
    pub fn empty() -> CalleeContract {
        CalleeContract {
            call_pc: 0,
            pre: [0; MAX_CALLEE_CLAUSES],
            pre_count: 0,
            post: [0; MAX_CALLEE_CLAUSES],
            post_count: 0,
            ret_var: crate::expr::NO_EXPR,
        }
    }
}

const I32_MIN_VAL: i128 = -2_147_483_648;
const I32_MAX_VAL: i128 = 2_147_483_647;

const CALLEE_SAVED_RV64: [usize; 15] = [1, 3, 4, 8, 9, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27];
const CALLEE_SAVED_RV32E: [usize; 5] = [1, 3, 4, 8, 9];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TargetIsa {
    Rv64Imc,
    Rv64Imcy,
    Cheriot,
}

impl TargetIsa {
    pub fn cap_section(self) -> Option<SemSection> {
        match self {
            TargetIsa::Rv64Imc => None,
            TargetIsa::Rv64Imcy => Some(SemSection::Rvy),
            TargetIsa::Cheriot => Some(SemSection::Cheriot),
        }
    }

    pub fn elf_bits(self) -> u32 {
        match self {
            TargetIsa::Cheriot => 32,
            TargetIsa::Rv64Imc | TargetIsa::Rv64Imcy => 64,
        }
    }

    pub fn parse(tok: &[u8]) -> Option<TargetIsa> {
        if tok == b"rv64imc" || tok == b"rv64imac" {
            Some(TargetIsa::Rv64Imc)
        } else if tok == b"rv64imcy" || tok == b"rv64imacy" || tok == b"rvy" {
            Some(TargetIsa::Rv64Imcy)
        } else if tok == b"cheriot" || tok == b"rv32emc_xcheriot" {
            Some(TargetIsa::Cheriot)
        } else {
            None
        }
    }
}

pub const PERM_RVY_WRITE: u64 = 1 << 0;
pub const PERM_RVY_CAP: u64 = 1 << 5;
pub const PERM_RVY_READ: u64 = 1 << 18;

pub const PERM_CHERIOT_STORE: u64 = 1 << 2;
pub const PERM_CHERIOT_LOAD: u64 = 1 << 5;
pub const PERM_CHERIOT_CAP: u64 = 1 << 6;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CapAccess {
    Load,
    Store,
    LoadCap,
    StoreCap,
}

fn required_cap_perms(isa: TargetIsa, access: CapAccess) -> Option<u64> {
    match isa {
        TargetIsa::Rv64Imcy => Some(match access {
            CapAccess::Load => PERM_RVY_READ,
            CapAccess::Store => PERM_RVY_WRITE,
            CapAccess::LoadCap => PERM_RVY_READ | PERM_RVY_CAP,
            CapAccess::StoreCap => PERM_RVY_WRITE | PERM_RVY_CAP,
        }),
        TargetIsa::Cheriot => Some(match access {
            CapAccess::Load => PERM_CHERIOT_LOAD,
            CapAccess::Store => PERM_CHERIOT_STORE,
            CapAccess::LoadCap => PERM_CHERIOT_LOAD | PERM_CHERIOT_CAP,
            CapAccess::StoreCap => PERM_CHERIOT_STORE | PERM_CHERIOT_CAP,
        }),
        TargetIsa::Rv64Imc => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SymCap {
    pub addr: u16,
    pub base: u16,
    pub top: u16,
    pub perms: u16,
    pub tag: bool,
    pub sealed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CapParam {
    pub reg: u8,
    pub base: u16,
    pub top: u16,
    pub addr: u16,
    pub perms: u16,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SymVal {
    Unknown,
    Expr(u16),
    Sext32(u16),
    StackPtr(i64),
    CalleeSaved(u8),
    BoolCmp(CmpOp, u16, u16),
    Cap(SymCap),
    PcVal(usize),
}

#[derive(Clone, Copy)]
struct StackSlot {
    offset: i64,
    val: SymVal,
}

#[derive(Clone, Copy)]
struct PathState {
    pc: usize,
    steps: usize,
    regs: [SymVal; 32],
    stack: [StackSlot; MAX_STACK_SLOTS],
    stack_count: usize,
    hyps: [u16; MAX_HYPS],
    hyp_count: usize,
}

impl PathState {
    fn new(isa: TargetIsa) -> PathState {
        let mut regs = [SymVal::Unknown; 32];
        regs[0] = SymVal::Unknown;
        regs[2] = SymVal::StackPtr(0);
        let saved: &[usize] = match isa {
            TargetIsa::Cheriot => &CALLEE_SAVED_RV32E,
            TargetIsa::Rv64Imc | TargetIsa::Rv64Imcy => &CALLEE_SAVED_RV64,
        };
        let mut i = 0;
        while i < saved.len() {
            let r = saved[i];
            regs[r] = SymVal::CalleeSaved(r as u8);
            i += 1;
        }
        PathState {
            pc: 0,
            steps: 0,
            regs,
            stack: [StackSlot {
                offset: 0,
                val: SymVal::Unknown,
            }; MAX_STACK_SLOTS],
            stack_count: 0,
            hyps: [0u16; MAX_HYPS],
            hyp_count: 0,
        }
    }

    fn set_reg(&mut self, rd: usize, val: SymVal) {
        if rd != 0 && rd < 32 {
            self.regs[rd] = val;
        }
    }

    fn push_hyp(&mut self, h: u16) -> Result<(), Reject> {
        if self.hyp_count >= MAX_HYPS {
            return Err(Reject::CapacityExceeded);
        }
        self.hyps[self.hyp_count] = h;
        self.hyp_count += 1;
        Ok(())
    }

    fn store_stack(&mut self, off: i64, val: SymVal) -> Result<(), Reject> {
        let mut i = 0;
        while i < self.stack_count {
            if self.stack[i].offset == off {
                self.stack[i].val = val;
                return Ok(());
            }
            i += 1;
        }
        if self.stack_count >= MAX_STACK_SLOTS {
            return Err(Reject::CapacityExceeded);
        }
        self.stack[self.stack_count] = StackSlot { offset: off, val };
        self.stack_count += 1;
        Ok(())
    }

    fn load_stack(&self, off: i64) -> SymVal {
        let mut i = 0;
        while i < self.stack_count {
            if self.stack[i].offset == off {
                return self.stack[i].val;
            }
            i += 1;
        }
        SymVal::Unknown
    }

    fn promote_sext32(&mut self, exprs: &Exprs, e: u16) {
        let mut i = 1;
        while i < 32 {
            if let SymVal::Sext32(s) = self.regs[i]
                && exprs.same(s, e)
            {
                self.regs[i] = SymVal::Expr(e);
            }
            i += 1;
        }
        let mut k = 0;
        while k < self.stack_count {
            if let SymVal::Sext32(s) = self.stack[k].val
                && exprs.same(s, e)
            {
                self.stack[k].val = SymVal::Expr(e);
            }
            k += 1;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ObligationKind {
    TrapUnreachable,
    ReturnMatches,
    ReturnNoWrap,
    UnsignedNonNeg,
    NarrowRange,
    CapBounds,
    CutInvariant,
    CalleePre,
    ReturnValue,
}

#[derive(Clone, Copy)]
pub struct PathObligation {
    pub kind: ObligationKind,
    pub hyps: [u16; MAX_HYPS],
    pub hyp_count: usize,
    pub goal: u16,
}

pub struct Exploration {
    pub obligations: [PathObligation; MAX_PATHS * 2],
    pub count: usize,
    pub paths_explored: usize,
}

impl Exploration {
    pub fn new() -> Exploration {
        Exploration {
            obligations: [PathObligation {
                kind: ObligationKind::ReturnMatches,
                hyps: [0u16; MAX_HYPS],
                hyp_count: 0,
                goal: 0,
            }; MAX_PATHS * 2],
            count: 0,
            paths_explored: 0,
        }
    }

    fn push(&mut self, kind: ObligationKind, state: &PathState, goal: u16) -> Result<(), Reject> {
        if self.count >= self.obligations.len() {
            return Err(Reject::CapacityExceeded);
        }
        self.obligations[self.count] = PathObligation {
            kind,
            hyps: state.hyps,
            hyp_count: state.hyp_count,
            goal,
        };
        self.count += 1;
        Ok(())
    }
}

pub struct CodeBytes {
    pub bytes: [u8; MAX_CODE],
    pub len: usize,
}

impl CodeBytes {
    pub fn new() -> CodeBytes {
        CodeBytes {
            bytes: [0u8; MAX_CODE],
            len: 0,
        }
    }
}

pub fn load_target_set(system: &mut System, isa: TargetIsa, set: &mut Set) -> Result<(), Reject> {
    let dir = b"/tmp";
    let (flavour, triple): (Flavour, &[u8]) = match isa {
        TargetIsa::Rv64Imc => (Flavour::Plain, b"rv64imc"),
        TargetIsa::Rv64Imcy => (Flavour::Y, b"rv64imcy"),
        TargetIsa::Cheriot => (Flavour::Cheriot, b"rv32emc_xcheriot"),
    };
    if Tables::load(system, dir, flavour, set).is_err() {
        return Err(Reject::Rv64Failed);
    }
    let mut target = Target::new();
    if target.parse(b"--target", triple).is_err() {
        return Err(Reject::Rv64Failed);
    }
    if isa == TargetIsa::Rv64Imcy && target.parse(b"--allow-draft", b"y=0.9.10").is_err() {
        return Err(Reject::Rv64Failed);
    }
    if target.check(system, dir).is_err() {
        return Err(Reject::Rv64Failed);
    }
    if set.select(&target).is_err() {
        return Err(Reject::Rv64Failed);
    }
    if set.validate().is_err() {
        return Err(Reject::Rv64Failed);
    }
    Ok(())
}

pub fn load_rv64_set(system: &mut System, set: &mut Set) -> Result<(), Reject> {
    load_target_set(system, TargetIsa::Rv64Imc, set)
}

pub fn read_symbol_code(
    system: &mut System,
    obj_path: &[u8],
    sym_name: &[u8],
    out: &mut CodeBytes,
) -> Result<(), Reject> {
    read_symbol_code_for_isa(system, TargetIsa::Rv64Imc, obj_path, sym_name, out)
}

pub fn read_symbol_code_for_isa(
    system: &mut System,
    isa: TargetIsa,
    obj_path: &[u8],
    sym_name: &[u8],
    out: &mut CodeBytes,
) -> Result<(), Reject> {
    let fd = match system.open(obj_path, Access::Read) {
        Ok(f) => f,
        Err(_) => return Err(Reject::Rv64Failed),
    };
    let mut input = match Input::new(system, fd, None, 8) {
        Ok(w) => w,
        Err(_) => {
            system.close(fd);
            return Err(Reject::Rv64Failed);
        }
    };
    let res = read_symbol_code_inner(system, isa, &mut input, sym_name, out);
    system.close(fd);
    res
}

fn read_symbol_code_inner(
    system: &mut System,
    isa: TargetIsa,
    input: &mut Input,
    sym_name: &[u8],
    out: &mut CodeBytes,
) -> Result<(), Reject> {
    let reader = match Reader::new(system, input, 0) {
        Ok(r) => r,
        Err(_) => return Err(Reject::Rv64Failed),
    };
    let hdr = reader.header();
    if hdr.bits != isa.elf_bits() || hdr.machine != 243 {
        return Err(Reject::Rv64Failed);
    }
    let mut symtab_idx: Option<u32> = None;
    let mut s = 1u32;
    while s < hdr.section_count {
        let sec = match reader.section(system, input, s) {
            Ok(v) => v,
            Err(_) => return Err(Reject::Rv64Failed),
        };
        if sec.kind == SectionType::Symtab {
            symtab_idx = Some(s);
            break;
        }
        s += 1;
    }
    let symtab_i = match symtab_idx {
        Some(i) => i,
        None => return Err(Reject::Rv64Failed),
    };
    let symtab = match reader.section(system, input, symtab_i) {
        Ok(v) => v,
        Err(_) => return Err(Reject::Rv64Failed),
    };
    let strtab = match reader.section(system, input, symtab.link) {
        Ok(v) => v,
        Err(_) => return Err(Reject::Rv64Failed),
    };

    let mut syms = [Symbol::new(0, Binding::Local, 0, 0, 0); 32];
    let mut first = 0u64;
    let mut name_buf = [0u8; 256];
    let mut found: Option<Symbol> = None;
    loop {
        let n = match reader.symbols(system, input, &symtab, first, &mut syms) {
            Ok(k) => k,
            Err(_) => return Err(Reject::Rv64Failed),
        };
        if n == 0 {
            break;
        }
        let mut i = 0;
        while i < n {
            let sym = syms[i];
            if sym.name != 0
                && sym.section != 0
                && sym.size > 0
                && let Ok(len) = reader.name(system, input, &strtab, sym.name, &mut name_buf)
                && &name_buf[..len] == sym_name
            {
                found = Some(sym);
                break;
            }
            i += 1;
        }
        if found.is_some() {
            break;
        }
        first += n as u64;
    }

    let sym = match found {
        Some(s) => s,
        None => return Err(Reject::Rv64Failed),
    };
    let code_sec = match reader.section(system, input, sym.section) {
        Ok(v) => v,
        Err(_) => return Err(Reject::Rv64Failed),
    };
    if sym.size as usize > MAX_CODE || sym.value + sym.size > code_sec.size {
        return Err(Reject::Rv64Failed);
    }
    let len = sym.size as usize;
    if reader
        .bytes(
            system,
            input,
            code_sec.offset + sym.value,
            &mut out.bytes[..len],
        )
        .is_err()
    {
        return Err(Reject::Rv64Failed);
    }
    out.len = len;
    Ok(())
}

enum StepFlow {
    Continue,
    Jumped(usize),
    Returned,
    Trapped,
}

struct SymStep<'a> {
    sem: &'a SemanticsTable,
    isa: TargetIsa,
    code_len: usize,
    step_bytes: usize,
    operands: [i64; 8],
    locals: [SymVal; MAX_LOCALS],
    spec_expr: u16,
    flow: StepFlow,
}

pub fn explore_function(
    set: &Set,
    code: &[u8],
    exprs: &mut Exprs,
    params: &[u16],
    init_hyps: &[u16],
    spec_expr: u16,
    out: &mut Exploration,
) -> Result<(), Reject> {
    explore_function_isa(
        set,
        TargetIsa::Rv64Imc,
        code,
        exprs,
        params,
        &[],
        init_hyps,
        spec_expr,
        out,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn explore_function_isa(
    set: &Set,
    isa: TargetIsa,
    code: &[u8],
    exprs: &mut Exprs,
    params: &[u16],
    cap_params: &[CapParam],
    init_hyps: &[u16],
    spec_expr: u16,
    out: &mut Exploration,
) -> Result<(), Reject> {
    explore_function_ext(
        set,
        isa,
        code,
        exprs,
        params,
        cap_params,
        init_hyps,
        &[],
        &[],
        spec_expr,
        out,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn explore_function_ext(
    set: &Set,
    isa: TargetIsa,
    code: &[u8],
    exprs: &mut Exprs,
    params: &[u16],
    cap_params: &[CapParam],
    init_hyps: &[u16],
    cuts: &[CutPoint],
    callees: &[CalleeContract],
    spec_expr: u16,
    out: &mut Exploration,
) -> Result<(), Reject> {
    if code.is_empty()
        || params.len() > MAX_PARAMS
        || init_hyps.len() > MAX_HYPS
        || cuts.len() > MAX_CUTS
        || callees.len() > MAX_CALLEES
    {
        return Err(Reject::Rv64Failed);
    }
    let sem = match SemanticsTable::load_builtin() {
        Ok(t) => t,
        Err(_) => return Err(Reject::Rv64Failed),
    };

    out.count = 0;
    out.paths_explored = 0;

    let mut init = PathState::new(isa);
    let zero_e = exprs.int(0).ok_or(Reject::CapacityExceeded)?;
    init.regs[0] = SymVal::Expr(zero_e);
    let mut p = 0;
    while p < params.len() {
        init.regs[10 + p] = SymVal::Expr(params[p]);
        p += 1;
    }
    let mut cp = 0;
    while cp < cap_params.len() {
        let c = cap_params[cp];
        if (c.reg as usize) > 0 && (c.reg as usize) < 32 {
            init.regs[c.reg as usize] = SymVal::Cap(SymCap {
                addr: c.addr,
                base: c.base,
                top: c.top,
                perms: c.perms,
                tag: true,
                sealed: false,
            });
        }
        cp += 1;
    }
    let mut h = 0;
    while h < init_hyps.len() {
        init.push_hyp(init_hyps[h])?;
        h += 1;
    }

    let mut worklist = [PathState::new(isa); MAX_PATHS];
    worklist[0] = init;
    let mut wl_len = 1usize;

    let mut ci = 0;
    while ci < cuts.len() {
        if wl_len >= MAX_PATHS {
            return Err(Reject::CapacityExceeded);
        }
        let cut = cuts[ci];
        let mut cst = PathState::new(isa);
        cst.pc = cut.pc;
        cst.regs[0] = SymVal::Expr(zero_e);
        let mut cut_var_ids = [0u16; MAX_CUT_REGS];
        let mut cv_count = 0usize;
        let mut r = 0;
        while r < cut.reg_count {
            let (reg_num, v_expr) = cut.regs[r];
            if (reg_num as usize) > 0 && (reg_num as usize) < 32 {
                cst.regs[reg_num as usize] = SymVal::Expr(v_expr);
            }
            if let Some(Expr::Var(vid)) = exprs.get(v_expr) {
                cut_var_ids[cv_count] = vid;
                cv_count += 1;
            }
            r += 1;
        }
        let mut pp = 0;
        while pp < params.len() {
            let reg_idx = 10 + pp;
            let mut overwritten = false;
            let mut rr = 0;
            while rr < cut.reg_count {
                if cut.regs[rr].0 as usize == reg_idx {
                    overwritten = true;
                    break;
                }
                rr += 1;
            }
            if !overwritten {
                cst.regs[reg_idx] = SymVal::Expr(params[pp]);
            }
            pp += 1;
        }
        let mut hi = 0;
        while hi < init_hyps.len() {
            let mut mentions = false;
            let mut vi = 0;
            while vi < cv_count {
                if exprs.mentions_var(init_hyps[hi], cut_var_ids[vi]) {
                    mentions = true;
                    break;
                }
                vi += 1;
            }
            if !mentions {
                cst.push_hyp(init_hyps[hi])?;
            }
            hi += 1;
        }
        cst.push_hyp(cut.inv)?;
        worklist[wl_len] = cst;
        wl_len += 1;
        ci += 1;
    }

    while wl_len > 0 {
        wl_len -= 1;
        let mut st = worklist[wl_len];
        out.paths_explored += 1;
        if out.paths_explored > MAX_PATHS * 2 {
            return Err(Reject::Rv64Failed);
        }

        loop {
            if st.steps > 0 {
                let mut hit_cut = false;
                let mut k = 0;
                while k < cuts.len() {
                    if cuts[k].pc == st.pc {
                        emit_cut_obligation(isa, params, &cuts[k], &st, exprs, out)?;
                        hit_cut = true;
                        break;
                    }
                    k += 1;
                }
                if hit_cut {
                    break;
                }
            }

            if st.steps >= MAX_STEPS || st.pc + 2 > code.len() {
                return Err(Reject::Rv64Failed);
            }
            st.steps += 1;

            let lo = u16::from_le_bytes([code[st.pc], code[st.pc + 1]]) as u32;
            let wide = (lo & 3) == 3;
            let (word, step_bytes) = if wide {
                if st.pc + 4 > code.len() {
                    return Err(Reject::Rv64Failed);
                }
                let w = u32::from_le_bytes([
                    code[st.pc],
                    code[st.pc + 1],
                    code[st.pc + 2],
                    code[st.pc + 3],
                ]);
                (w, 4usize)
            } else {
                (lo, 2usize)
            };

            let dec = match decode(set, word) {
                Some(d) => d,
                None => return Err(Reject::Rv64Failed),
            };
            let name = set.rows[dec.row].name.get();

            if let Some(callee) = find_callee(callees, st.pc) {
                let call_len = call_instruction_len(set, code, st.pc, name, step_bytes)?;
                apply_callee_contract(callee, params, cap_params, &mut st, exprs, out)?;
                st.pc += call_len;
                continue;
            }

            let rule = match sem.lookup_any(name, isa.cap_section()) {
                Some(r) => r,
                None => return Err(Reject::Rv64Failed),
            };

            let mut ops = dec.values;
            if name == b"lui" || name == b"auipc" || name == b"auicgp" || name == b"auipcc" {
                ops[1] = ((ops[1] as u32) << 12) as i32 as i64;
            } else if name == b"sb"
                || name == b"sh"
                || name == b"sw"
                || name == b"sd"
                || name == b"c.sw"
                || name == b"c.sd"
                || name == b"sy"
                || name == b"c.sy"
                || name == b"sc"
                || name == b"c.sc"
                || name == b"c.csc"
            {
                let data = ops[0];
                let base = ops[1];
                ops[0] = base;
                ops[1] = data;
            }

            let mut step = SymStep {
                sem: &sem,
                isa,
                code_len: code.len(),
                step_bytes,
                operands: ops,
                locals: [SymVal::Unknown; MAX_LOCALS],
                spec_expr,
                flow: StepFlow::Continue,
            };

            sym_exec_node(
                &mut step,
                rule.body,
                &mut st,
                exprs,
                &mut worklist,
                &mut wl_len,
                out,
                0,
            )?;

            match step.flow {
                StepFlow::Continue => {
                    st.pc += step_bytes;
                }
                StepFlow::Jumped(next_pc) => {
                    st.pc = next_pc;
                }
                StepFlow::Returned | StepFlow::Trapped => {
                    break;
                }
            }
        }
    }

    if out.count == 0 {
        return Err(Reject::Rv64Failed);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn sym_exec_node(
    step: &mut SymStep,
    node_idx: u16,
    st: &mut PathState,
    exprs: &mut Exprs,
    worklist: &mut [PathState; MAX_PATHS],
    wl_len: &mut usize,
    out: &mut Exploration,
    depth: usize,
) -> Result<SymVal, Reject> {
    if depth >= MAX_EVAL_DEPTH {
        return Err(Reject::DepthExceeded);
    }
    let node = *step.sem.node(node_idx);
    match node {
        SemNode::Int(v) => {
            let e = exprs
                .int(v as i64 as i128)
                .ok_or(Reject::CapacityExceeded)?;
            Ok(SymVal::Expr(e))
        }
        SemNode::Bool(b) => {
            let e = exprs
                .int(if b { 1 } else { 0 })
                .ok_or(Reject::CapacityExceeded)?;
            Ok(SymVal::Expr(e))
        }
        SemNode::Keyword(_) => Ok(SymVal::Unknown),
        SemNode::Pc => Ok(SymVal::PcVal(st.pc)),
        SemNode::Pcc => Ok(SymVal::PcVal(st.pc)),
        SemNode::FixedReg(r) => {
            let e = exprs.int(r as i128).ok_or(Reject::CapacityExceeded)?;
            Ok(SymVal::Expr(e))
        }
        SemNode::Operand(i) => {
            let val = step.operands[i as usize];
            let e = exprs.int(val as i128).ok_or(Reject::CapacityExceeded)?;
            Ok(SymVal::Expr(e))
        }
        SemNode::Local(slot) => Ok(step.locals[slot as usize]),
        SemNode::Let { slot, value, body } => {
            let v = sym_exec_node(step, value, st, exprs, worklist, wl_len, out, depth + 1)?;
            let prev = step.locals[slot as usize];
            step.locals[slot as usize] = v;
            let res = sym_exec_node(step, body, st, exprs, worklist, wl_len, out, depth + 1);
            step.locals[slot as usize] = prev;
            res
        }
        SemNode::Seq { items, count } => {
            let mut last = SymVal::Unknown;
            let mut i = 0usize;
            while i < count as usize {
                last = sym_exec_node(step, items[i], st, exprs, worklist, wl_len, out, depth + 1)?;
                i += 1;
            }
            Ok(last)
        }
        SemNode::When { cond, body } => {
            sym_exec_when(
                step,
                cond,
                body,
                st,
                exprs,
                worklist,
                wl_len,
                out,
                depth + 1,
            )?;
            Ok(SymVal::Unknown)
        }
        SemNode::Call { op, args, count } => sym_exec_call(
            step,
            op,
            &args,
            count as usize,
            st,
            exprs,
            worklist,
            wl_len,
            out,
            depth + 1,
        ),
    }
}

fn eval_reg_idx(step: &SymStep, node_idx: u16) -> Result<usize, Reject> {
    match *step.sem.node(node_idx) {
        SemNode::FixedReg(r) if (r as usize) < 32 => Ok(r as usize),
        SemNode::Operand(i) => {
            let v = step.operands[i as usize];
            if (0..32).contains(&v) {
                Ok(v as usize)
            } else {
                Err(Reject::Rv64Failed)
            }
        }
        _ => Err(Reject::Rv64Failed),
    }
}

fn eval_const_i64(step: &SymStep, exprs: &Exprs, v: SymVal) -> Option<i64> {
    let _ = step;
    match v {
        SymVal::Expr(e) => match exprs.eval_const(e) {
            Some(ConstVal::Int(k)) if k >= i64::MIN as i128 && k <= i64::MAX as i128 => {
                Some(k as i64)
            }
            _ => None,
        },
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn sym_exec_when(
    step: &mut SymStep,
    cond_idx: u16,
    body_idx: u16,
    st: &mut PathState,
    exprs: &mut Exprs,
    worklist: &mut [PathState; MAX_PATHS],
    wl_len: &mut usize,
    out: &mut Exploration,
    depth: usize,
) -> Result<(), Reject> {
    let (op, a_node, b_node) = match *step.sem.node(cond_idx) {
        SemNode::Call { op, args, count: 2 } => (op, args[0], args[1]),
        _ => return Err(Reject::Rv64Failed),
    };
    let lhs = sym_exec_node(step, a_node, st, exprs, worklist, wl_len, out, depth + 1)?;
    let rhs = sym_exec_node(step, b_node, st, exprs, worklist, wl_len, out, depth + 1)?;

    let taken_pc = match *step.sem.node(body_idx) {
        SemNode::Call {
            op: SemOp::SetPc,
            args,
            count: 1,
        } => {
            let tv = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            match tv {
                SymVal::PcVal(pc) => pc,
                _ => return Err(Reject::Rv64Failed),
            }
        }
        _ => return Err(Reject::Rv64Failed),
    };
    let fall_pc = st.pc + step.step_bytes;

    let is_eq = op == SemOp::Eq64;
    let is_ne = op == SemOp::Ne64;

    if (is_eq || is_ne)
        && let Some(e) = match_sext32_pair(exprs, lhs, rhs)
    {
        let lo_c = exprs.int(I32_MIN_VAL).ok_or(Reject::CapacityExceeded)?;
        let hi_c = exprs.int(I32_MAX_VAL).ok_or(Reject::CapacityExceeded)?;
        let ge_lo = exprs
            .add(Expr::Cmp(CmpOp::Ge, e, lo_c))
            .ok_or(Reject::CapacityExceeded)?;
        let le_hi = exprs
            .add(Expr::Cmp(CmpOp::Le, e, hi_c))
            .ok_or(Reject::CapacityExceeded)?;
        let lt_lo = exprs
            .add(Expr::Cmp(CmpOp::Lt, e, lo_c))
            .ok_or(Reject::CapacityExceeded)?;
        let gt_hi = exprs
            .add(Expr::Cmp(CmpOp::Gt, e, hi_c))
            .ok_or(Reject::CapacityExceeded)?;

        let (in_range_pc, out_range_pc) = if is_ne {
            (fall_pc, taken_pc)
        } else {
            (taken_pc, fall_pc)
        };

        let mut st_lo = *st;
        st_lo.pc = out_range_pc;
        st_lo.push_hyp(lt_lo)?;
        if *wl_len >= MAX_PATHS {
            return Err(Reject::CapacityExceeded);
        }
        worklist[*wl_len] = st_lo;
        *wl_len += 1;

        let mut st_hi = *st;
        st_hi.pc = out_range_pc;
        st_hi.push_hyp(gt_hi)?;
        if *wl_len >= MAX_PATHS {
            return Err(Reject::CapacityExceeded);
        }
        worklist[*wl_len] = st_hi;
        *wl_len += 1;

        st.push_hyp(ge_lo)?;
        st.push_hyp(le_hi)?;
        st.promote_sext32(exprs, e);
        step.flow = StepFlow::Jumped(in_range_pc);
        return Ok(());
    }

    let branch_cond = if (is_eq || is_ne)
        && let Some((bop, ba, bb)) = match_bool_zero_val(exprs, lhs, rhs)
    {
        let eff = if is_eq { bop.negate() } else { bop };
        exprs
            .add(Expr::Cmp(eff, ba, bb))
            .ok_or(Reject::CapacityExceeded)?
    } else {
        let cmp_op = match op {
            SemOp::Eq64 => CmpOp::Eq,
            SemOp::Ne64 => CmpOp::Ne,
            SemOp::Lt64s | SemOp::Lt64u => CmpOp::Lt,
            SemOp::Ge64s | SemOp::Ge64u => CmpOp::Ge,
            _ => return Err(Reject::Rv64Failed),
        };
        let a = match sym_to_expr(lhs) {
            Some(x) => x,
            None => return Err(Reject::Rv64Failed),
        };
        let b = match sym_to_expr(rhs) {
            Some(x) => x,
            None => return Err(Reject::Rv64Failed),
        };
        if op == SemOp::Lt64u || op == SemOp::Ge64u {
            emit_unsigned_non_neg_obligations(st, exprs, a, b, out)?;
        }
        exprs
            .add(Expr::Cmp(cmp_op, a, b))
            .ok_or(Reject::CapacityExceeded)?
    };

    let not_cond = negate_cmp(exprs, branch_cond)?;
    let mut taken = *st;
    taken.pc = taken_pc;
    taken.push_hyp(branch_cond)?;
    if *wl_len >= MAX_PATHS {
        return Err(Reject::CapacityExceeded);
    }
    worklist[*wl_len] = taken;
    *wl_len += 1;

    st.push_hyp(not_cond)?;
    step.flow = StepFlow::Jumped(fall_pc);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn sym_exec_call(
    step: &mut SymStep,
    op: SemOp,
    args: &[u16; MAX_ARGS],
    count: usize,
    st: &mut PathState,
    exprs: &mut Exprs,
    worklist: &mut [PathState; MAX_PATHS],
    wl_len: &mut usize,
    out: &mut Exploration,
    depth: usize,
) -> Result<SymVal, Reject> {
    match op {
        SemOp::Nop | SemOp::Fence => Ok(SymVal::Unknown),
        SemOp::Trap => {
            if count == 1 && *step.sem.node(args[0]) == SemNode::Keyword(SemKeyword::Ebreak) {
                let fals = exprs.bool_lit(false).ok_or(Reject::CapacityExceeded)?;
                out.push(ObligationKind::TrapUnreachable, st, fals)?;
                step.flow = StepFlow::Trapped;
                return Ok(SymVal::Unknown);
            }
            Err(Reject::Rv64Failed)
        }
        SemOp::Reg | SemOp::Creg => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let r = eval_reg_idx(step, args[0])?;
            Ok(st.regs[r])
        }
        SemOp::Set | SemOp::Cset => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let rd = eval_reg_idx(step, args[0])?;
            if rd == 0 {
                return Ok(SymVal::Unknown);
            }
            if let SemNode::Call {
                op: SemOp::Add64,
                args: a,
                count: 2,
            } = *step.sem.node(args[1])
                && *step.sem.node(a[0]) == SemNode::Pc
            {
                return Err(Reject::Rv64Failed);
            }
            if let SemNode::Call {
                op: SemOp::CheriotLink,
                ..
            } = *step.sem.node(args[1])
            {
                return Err(Reject::Rv64Failed);
            }
            let val = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            st.set_reg(rd, val);
            Ok(SymVal::Unknown)
        }
        SemOp::SetPc | SemOp::SetPcc => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let target = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            match target {
                SymVal::PcVal(next_pc) => {
                    step.flow = StepFlow::Jumped(next_pc);
                    Ok(SymVal::Unknown)
                }
                SymVal::CalleeSaved(1) => {
                    check_return_abi_and_spec(step.isa, st, exprs, step.spec_expr, out)?;
                    step.flow = StepFlow::Returned;
                    Ok(SymVal::Unknown)
                }
                _ => Err(Reject::Rv64Failed),
            }
        }
        SemOp::CapJumpRel | SemOp::CheriotJumpRel => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let off_v = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            let off = match eval_const_i64(step, exprs, off_v) {
                Some(k) => k,
                None => return Err(Reject::Rv64Failed),
            };
            let next_pc = add_pc(st.pc, off, step.code_len)?;
            Ok(SymVal::PcVal(next_pc))
        }
        SemOp::CapJumpInd => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let target = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let imm_v = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            let imm = eval_const_i64(step, exprs, imm_v).unwrap_or(-1);
            if imm == 0 && target == SymVal::CalleeSaved(1) {
                Ok(SymVal::CalleeSaved(1))
            } else {
                Err(Reject::Rv64Failed)
            }
        }
        SemOp::CheriotJumpInd => {
            if count != 4 {
                return Err(Reject::Rv64Failed);
            }
            let target = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let imm_v = sym_exec_node(step, args[3], st, exprs, worklist, wl_len, out, depth + 1)?;
            let imm = eval_const_i64(step, exprs, imm_v).unwrap_or(-1);
            if imm == 0 && target == SymVal::CalleeSaved(1) {
                Ok(SymVal::CalleeSaved(1))
            } else {
                Err(Reject::Rv64Failed)
            }
        }
        SemOp::CheriotLink => Ok(SymVal::Unknown),
        SemOp::Add64 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            sym_add64(step, exprs, a, b)
        }
        SemOp::Add32 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match (sym_to_expr(a), sym_to_expr(b)) {
                (Some(ae), Some(be)) => {
                    if let Some(ConstVal::Int(0)) = exprs.eval_const(be) {
                        Ok(SymVal::Expr(ae))
                    } else if let Some(ConstVal::Int(0)) = exprs.eval_const(ae) {
                        Ok(SymVal::Expr(be))
                    } else {
                        Ok(SymVal::Expr(
                            exprs
                                .add(Expr::Add(ae, be))
                                .ok_or(Reject::CapacityExceeded)?,
                        ))
                    }
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::Sub64 | SemOp::Sub32 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match (sym_to_expr(a), sym_to_expr(b)) {
                (Some(ae), Some(be)) => Ok(SymVal::Expr(
                    exprs
                        .add(Expr::Sub(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                )),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::Mul64 | SemOp::Mul32 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match (sym_to_expr(a), sym_to_expr(b)) {
                (Some(ae), Some(be)) => Ok(SymVal::Expr(
                    exprs
                        .add(Expr::Mul(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                )),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::Sext32 => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let v = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let SemNode::Call {
                op: SemOp::Load32, ..
            } = *step.sem.node(args[0])
            {
                return Ok(v);
            }
            match v {
                SymVal::Expr(e) | SymVal::Sext32(e) => {
                    if let Some(ConstVal::Int(k)) = exprs.eval_const(e) {
                        let s = (k as i32) as i128;
                        return Ok(SymVal::Expr(exprs.int(s).ok_or(Reject::CapacityExceeded)?));
                    }
                    Ok(SymVal::Sext32(e))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::Sext8 | SemOp::Sext16 | SemOp::Zext8 | SemOp::Zext16 | SemOp::Zext32 => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let v = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let Some(e) = sym_val_expr(v) {
                let (lo, hi): (i128, i128) = match op {
                    SemOp::Sext8 => (-128, 127),
                    SemOp::Sext16 => (-32_768, 32_767),
                    SemOp::Zext8 => (0, 255),
                    SemOp::Zext16 => (0, 65_535),
                    _ => (0, 4_294_967_295),
                };
                let lo_c = exprs.int(lo).ok_or(Reject::CapacityExceeded)?;
                let hi_c = exprs.int(hi).ok_or(Reject::CapacityExceeded)?;
                let ge_lo = exprs
                    .add(Expr::Cmp(CmpOp::Ge, e, lo_c))
                    .ok_or(Reject::CapacityExceeded)?;
                let le_hi = exprs
                    .add(Expr::Cmp(CmpOp::Le, e, hi_c))
                    .ok_or(Reject::CapacityExceeded)?;
                out.push(ObligationKind::NarrowRange, st, ge_lo)?;
                out.push(ObligationKind::NarrowRange, st, le_hi)?;
                Ok(SymVal::Expr(e))
            } else {
                Ok(v)
            }
        }
        SemOp::Sll64 | SemOp::Sll32 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let (Some(ae), Some(sh)) = (sym_to_expr(a), eval_const_i64(step, exprs, b))
                && (0..63).contains(&sh)
            {
                let mc = exprs
                    .int(1i128 << (sh as u32))
                    .ok_or(Reject::CapacityExceeded)?;
                return Ok(SymVal::Expr(
                    exprs
                        .add(Expr::Mul(ae, mc))
                        .ok_or(Reject::CapacityExceeded)?,
                ));
            }
            if let (Some(ae), Some(be)) = (sym_to_expr(a), sym_to_expr(b)) {
                return Ok(SymVal::Expr(
                    exprs
                        .add(Expr::Shl(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                ));
            }
            Ok(SymVal::Unknown)
        }
        SemOp::Srl64 | SemOp::Srl32 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let (Some(ae), Some(be)) = (sym_to_expr(a), sym_to_expr(b)) {
                return Ok(SymVal::Expr(
                    exprs
                        .add(Expr::Shr(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                ));
            }
            Ok(SymVal::Unknown)
        }
        SemOp::Or64 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let (Some(ae), Some(be)) = (sym_to_expr(a), sym_to_expr(b)) {
                return Ok(SymVal::Expr(
                    exprs
                        .add(Expr::BitOr(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                ));
            }
            Ok(SymVal::Unknown)
        }
        SemOp::Slt | SemOp::Sltu => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match (sym_to_expr(a), sym_to_expr(b)) {
                (Some(ae), Some(be)) => {
                    if op == SemOp::Sltu {
                        emit_unsigned_non_neg_obligations(st, exprs, ae, be, out)?;
                    }
                    Ok(SymVal::BoolCmp(CmpOp::Lt, ae, be))
                }
                _ => {
                    if op == SemOp::Sltu {
                        Err(Reject::Rv64Failed)
                    } else {
                        Ok(SymVal::Unknown)
                    }
                }
            }
        }
        SemOp::Xor64 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let SymVal::BoolCmp(bop, ba, bb) = a
                && eval_const_i64(step, exprs, b) == Some(1)
            {
                return Ok(SymVal::BoolCmp(bop.negate(), ba, bb));
            }
            if let (Some(ae), Some(be)) = (sym_to_expr(a), sym_to_expr(b)) {
                return Ok(SymVal::Expr(
                    exprs
                        .add(Expr::BitXor(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                ));
            }
            Ok(SymVal::Unknown)
        }
        SemOp::And64 | SemOp::And32 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            if a == SymVal::CalleeSaved(1) && eval_const_i64(step, exprs, b) == Some(-2) {
                return Ok(SymVal::CalleeSaved(1));
            }
            if let (Some(ae), Some(mask)) = (sym_to_expr(a), eval_const_i64(step, exprs, b))
                && let Some(ConstVal::Int(av)) = exprs.eval_const(ae)
            {
                let res = (av as i64) & mask;
                return Ok(SymVal::Expr(
                    exprs.int(res as i128).ok_or(Reject::CapacityExceeded)?,
                ));
            }
            if let (Some(ae), Some(be)) = (sym_to_expr(a), sym_to_expr(b)) {
                return Ok(SymVal::Expr(
                    exprs
                        .add(Expr::BitAnd(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                ));
            }
            Ok(SymVal::Unknown)
        }
        SemOp::Load8 | SemOp::Load16 | SemOp::Load32 | SemOp::Load64 => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let width: i128 = match op {
                SemOp::Load8 => 1,
                SemOp::Load16 => 2,
                SemOp::Load32 => 4,
                _ => 8,
            };
            let addr = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            match addr {
                SymVal::StackPtr(sp_off) => Ok(st.load_stack(sp_off)),
                SymVal::Cap(cap) => {
                    emit_cap_mem_obligations(
                        step.isa,
                        st,
                        exprs,
                        &cap,
                        width,
                        CapAccess::Load,
                        out,
                    )?;
                    Ok(SymVal::Unknown)
                }
                _ => Err(Reject::Rv64Failed),
            }
        }
        SemOp::Store8 | SemOp::Store16 | SemOp::Store32 | SemOp::Store64 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let width: i128 = match op {
                SemOp::Store8 => 1,
                SemOp::Store16 => 2,
                SemOp::Store32 => 4,
                _ => 8,
            };
            let addr = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let data = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match addr {
                SymVal::StackPtr(sp_off) => {
                    st.store_stack(sp_off, data)?;
                    Ok(SymVal::Unknown)
                }
                SymVal::Cap(cap) => {
                    emit_cap_mem_obligations(
                        step.isa,
                        st,
                        exprs,
                        &cap,
                        width,
                        CapAccess::Store,
                        out,
                    )?;
                    Ok(SymVal::Unknown)
                }
                _ => Err(Reject::Rv64Failed),
            }
        }

        SemOp::CapIncAddr | SemOp::CheriotIncAddr => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let delta = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match cval {
                SymVal::StackPtr(sp_off) => {
                    if let Some(d) = eval_const_i64(step, exprs, delta) {
                        Ok(SymVal::StackPtr(sp_off + d))
                    } else {
                        Ok(SymVal::Unknown)
                    }
                }
                SymVal::Cap(mut cap) => {
                    if cap.sealed {
                        cap.tag = false;
                    }
                    if let Some(de) = sym_to_expr(delta) {
                        cap.addr = add_expr_opt(exprs, cap.addr, de)?;
                        Ok(SymVal::Cap(cap))
                    } else {
                        Ok(SymVal::Unknown)
                    }
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapSetAddr | SemOp::CheriotSetAddr => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let new_a = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match (cval, sym_to_expr(new_a)) {
                (SymVal::Cap(mut cap), Some(ae)) => {
                    if cap.sealed {
                        cap.tag = false;
                    }
                    cap.addr = ae;
                    Ok(SymVal::Cap(cap))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapDecodeBndsUimm9 => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let uval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let Some(u) = eval_const_i64(step, exprs, uval) {
                let raw = (u as u64) & 0x1ff;
                let mant = raw & 0x3f;
                let shift = (raw >> 6) & 0x7;
                let len = (mant << (shift * 3)) as i128;
                return Ok(SymVal::Expr(
                    exprs.int(len).ok_or(Reject::CapacityExceeded)?,
                ));
            }
            Ok(SymVal::Unknown)
        }
        SemOp::CapSetBoundsExact
        | SemOp::CapSetBoundsRound
        | SemOp::CapSetBoundsRoundDown
        | SemOp::CheriotSetBounds
        | SemOp::CheriotSetBoundsExact
        | SemOp::CheriotSetBoundsRoundDown => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let lval = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            let cap = match cval {
                SymVal::Cap(c) => c,
                _ => return Err(Reject::Rv64Failed),
            };
            let len_e = match sym_to_expr(lval) {
                Some(e) => e,
                None => return Err(Reject::Rv64Failed),
            };
            if !cap.tag || cap.sealed {
                return Err(Reject::Rv64Failed);
            }
            let zero = exprs.int(0).ok_or(Reject::CapacityExceeded)?;
            let new_base = cap.addr;
            let new_top = add_expr_opt(exprs, cap.addr, len_e)?;
            let ge_zero = exprs
                .add(Expr::Cmp(CmpOp::Ge, len_e, zero))
                .ok_or(Reject::CapacityExceeded)?;
            let ge_base = exprs
                .add(Expr::Cmp(CmpOp::Ge, new_base, cap.base))
                .ok_or(Reject::CapacityExceeded)?;
            let le_top = exprs
                .add(Expr::Cmp(CmpOp::Le, new_top, cap.top))
                .ok_or(Reject::CapacityExceeded)?;
            out.push(ObligationKind::CapBounds, st, ge_zero)?;
            out.push(ObligationKind::CapBounds, st, ge_base)?;
            out.push(ObligationKind::CapBounds, st, le_top)?;
            Ok(SymVal::Cap(SymCap {
                addr: new_base,
                base: new_base,
                top: new_top,
                perms: cap.perms,
                tag: true,
                sealed: false,
            }))
        }
        SemOp::CapClearPerms | SemOp::CheriotAndPerms => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let mask_v = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match cval {
                SymVal::Cap(mut cap) => {
                    if cap.sealed {
                        cap.tag = false;
                    }
                    if cap.perms != crate::expr::NO_EXPR
                        && let (Some(ConstVal::Int(p)), Some(m)) = (
                            exprs.eval_const(cap.perms),
                            eval_const_i64(step, exprs, mask_v),
                        )
                    {
                        let next_p = if op == SemOp::CapClearPerms {
                            (p as u64) & !(m as u64)
                        } else {
                            (p as u64) & (m as u64)
                        };
                        cap.perms = exprs.int(next_p as i128).ok_or(Reject::CapacityExceeded)?;
                    } else if cap.perms != crate::expr::NO_EXPR
                        && op == SemOp::CheriotAndPerms
                        && let Some(me) = sym_to_expr(mask_v)
                    {
                        cap.perms = exprs
                            .add(Expr::BitAnd(cap.perms, me))
                            .ok_or(Reject::CapacityExceeded)?;
                    } else if cap.perms != crate::expr::NO_EXPR
                        && op == SemOp::CapClearPerms
                        && let Some(m) = eval_const_i64(step, exprs, mask_v)
                    {
                        let keep = exprs
                            .int((!(m as u64)) as i128)
                            .ok_or(Reject::CapacityExceeded)?;
                        cap.perms = exprs
                            .add(Expr::BitAnd(cap.perms, keep))
                            .ok_or(Reject::CapacityExceeded)?;
                    } else {
                        cap.perms = crate::expr::NO_EXPR;
                    }
                    Ok(SymVal::Cap(cap))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapSealEntry => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            match cval {
                SymVal::Cap(mut cap) => {
                    if cap.tag && !cap.sealed {
                        cap.sealed = true;
                    } else {
                        cap.tag = false;
                    }
                    Ok(SymVal::Cap(cap))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CheriotSeal => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let auth = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match (cval, auth) {
                (SymVal::Cap(mut cap), SymVal::Cap(a)) => {
                    if cap.tag && !cap.sealed && a.tag && !a.sealed {
                        cap.sealed = true;
                    } else {
                        cap.tag = false;
                    }
                    Ok(SymVal::Cap(cap))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CheriotClearTag => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            match cval {
                SymVal::Cap(mut cap) => {
                    cap.tag = false;
                    Ok(SymVal::Cap(cap))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapBase | SemOp::CheriotBase => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            match sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)? {
                SymVal::Cap(cap) => Ok(SymVal::Expr(cap.base)),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapTop | SemOp::CheriotTop => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            match sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)? {
                SymVal::Cap(cap) => Ok(SymVal::Expr(cap.top)),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapLen | SemOp::CheriotLen => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            match sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)? {
                SymVal::Cap(cap) => Ok(SymVal::Expr(
                    exprs
                        .add(Expr::Sub(cap.top, cap.base))
                        .ok_or(Reject::CapacityExceeded)?,
                )),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapAddr | SemOp::CheriotAddr => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            match sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)? {
                SymVal::Cap(cap) => Ok(SymVal::Expr(cap.addr)),
                SymVal::PcVal(pc) => Ok(SymVal::Expr(
                    exprs.int(pc as i128).ok_or(Reject::CapacityExceeded)?,
                )),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapPerms | SemOp::CheriotPerms => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            match sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)? {
                SymVal::Cap(cap) if cap.perms != crate::expr::NO_EXPR => {
                    Ok(SymVal::Expr(cap.perms))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapTag | SemOp::CheriotTag => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            match sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)? {
                SymVal::Cap(cap) => Ok(SymVal::Expr(
                    exprs
                        .int(if cap.tag { 1 } else { 0 })
                        .ok_or(Reject::CapacityExceeded)?,
                )),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::LoadCapY | SemOp::LoadCapCheriot => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let width: i128 = if op == SemOp::LoadCapY { 16 } else { 8 };
            let base = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let imm = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            let off = match eval_const_i64(step, exprs, imm) {
                Some(k) => k,
                None => return Err(Reject::Rv64Failed),
            };
            match base {
                SymVal::StackPtr(sp_off) => Ok(st.load_stack(sp_off + off)),
                SymVal::Cap(mut cap) => {
                    let off_e = exprs.int(off as i128).ok_or(Reject::CapacityExceeded)?;
                    cap.addr = add_expr_opt(exprs, cap.addr, off_e)?;
                    emit_cap_mem_obligations(
                        step.isa,
                        st,
                        exprs,
                        &cap,
                        width,
                        CapAccess::LoadCap,
                        out,
                    )?;
                    Ok(SymVal::Unknown)
                }
                _ => Err(Reject::Rv64Failed),
            }
        }
        SemOp::StoreCapY | SemOp::StoreCapCheriot => {
            if count != 3 {
                return Err(Reject::Rv64Failed);
            }
            let width: i128 = if op == SemOp::StoreCapY { 16 } else { 8 };
            let base = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let imm = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            let data = sym_exec_node(step, args[2], st, exprs, worklist, wl_len, out, depth + 1)?;
            let off = match eval_const_i64(step, exprs, imm) {
                Some(k) => k,
                None => return Err(Reject::Rv64Failed),
            };
            match base {
                SymVal::StackPtr(sp_off) => {
                    st.store_stack(sp_off + off, data)?;
                    Ok(SymVal::Unknown)
                }
                SymVal::Cap(mut cap) => {
                    let off_e = exprs.int(off as i128).ok_or(Reject::CapacityExceeded)?;
                    cap.addr = add_expr_opt(exprs, cap.addr, off_e)?;
                    emit_cap_mem_obligations(
                        step.isa,
                        st,
                        exprs,
                        &cap,
                        width,
                        CapAccess::StoreCap,
                        out,
                    )?;
                    Ok(SymVal::Unknown)
                }
                _ => Err(Reject::Rv64Failed),
            }
        }
        _ => Err(Reject::Rv64Failed),
    }
}

fn sym_add64(step: &SymStep, exprs: &mut Exprs, a: SymVal, b: SymVal) -> Result<SymVal, Reject> {
    match (a, b) {
        (SymVal::PcVal(pc), other) | (other, SymVal::PcVal(pc)) => {
            let off = match eval_const_i64(step, exprs, other) {
                Some(k) => k,
                None => return Err(Reject::Rv64Failed),
            };
            Ok(SymVal::PcVal(add_pc(pc, off, step.code_len)?))
        }
        (SymVal::StackPtr(sp_off), other) | (other, SymVal::StackPtr(sp_off)) => {
            match eval_const_i64(step, exprs, other) {
                Some(imm) => Ok(SymVal::StackPtr(sp_off + imm)),
                None => Ok(SymVal::Unknown),
            }
        }
        (SymVal::Cap(mut cap), other) | (other, SymVal::Cap(mut cap)) => {
            if let Some(de) = sym_to_expr(other) {
                cap.addr = add_expr_opt(exprs, cap.addr, de)?;
                Ok(SymVal::Cap(cap))
            } else {
                Ok(SymVal::Unknown)
            }
        }
        (SymVal::Sext32(e), other) | (other, SymVal::Sext32(e))
            if eval_const_i64(step, exprs, other) == Some(0) =>
        {
            Ok(SymVal::Sext32(e))
        }
        (SymVal::CalleeSaved(r), other) | (other, SymVal::CalleeSaved(r))
            if eval_const_i64(step, exprs, other) == Some(0) =>
        {
            Ok(SymVal::CalleeSaved(r))
        }
        (SymVal::BoolCmp(op, x, y), other) | (other, SymVal::BoolCmp(op, x, y))
            if eval_const_i64(step, exprs, other) == Some(0) =>
        {
            Ok(SymVal::BoolCmp(op, x, y))
        }
        (SymVal::Expr(ae), SymVal::Expr(be)) => Ok(SymVal::Expr(add_expr_opt(exprs, ae, be)?)),
        _ => Ok(SymVal::Unknown),
    }
}

fn add_expr_opt(exprs: &mut Exprs, a: u16, b: u16) -> Result<u16, Reject> {
    if let Some(ConstVal::Int(0)) = exprs.eval_const(b) {
        return Ok(a);
    }
    if let Some(ConstVal::Int(0)) = exprs.eval_const(a) {
        return Ok(b);
    }
    if let (Some(ConstVal::Int(av)), Some(ConstVal::Int(bv))) =
        (exprs.eval_const(a), exprs.eval_const(b))
    {
        let sum = av.checked_add(bv).ok_or(Reject::Overflow)?;
        return exprs.int(sum).ok_or(Reject::CapacityExceeded);
    }
    exprs.add(Expr::Add(a, b)).ok_or(Reject::CapacityExceeded)
}

fn emit_cap_mem_obligations(
    isa: TargetIsa,
    st: &PathState,
    exprs: &mut Exprs,
    cap: &SymCap,
    width: i128,
    access: CapAccess,
    out: &mut Exploration,
) -> Result<(), Reject> {
    if !cap.tag || cap.sealed || cap.perms == crate::expr::NO_EXPR {
        return Err(Reject::Rv64Failed);
    }
    let req = required_cap_perms(isa, access).ok_or(Reject::Rv64Failed)?;
    match exprs.eval_const(cap.perms) {
        Some(ConstVal::Int(p)) if p >= 0 && ((p as u64) & req) == req => {}
        _ => return Err(Reject::Rv64Failed),
    }
    let w_e = exprs.int(width).ok_or(Reject::CapacityExceeded)?;
    let end_e = add_expr_opt(exprs, cap.addr, w_e)?;
    let ge_base = exprs
        .add(Expr::Cmp(CmpOp::Ge, cap.addr, cap.base))
        .ok_or(Reject::CapacityExceeded)?;
    let le_top = exprs
        .add(Expr::Cmp(CmpOp::Le, end_e, cap.top))
        .ok_or(Reject::CapacityExceeded)?;
    out.push(ObligationKind::CapBounds, st, ge_base)?;
    out.push(ObligationKind::CapBounds, st, le_top)?;
    Ok(())
}

fn check_return_abi_and_spec(
    isa: TargetIsa,
    st: &PathState,
    exprs: &mut Exprs,
    spec_expr: u16,
    out: &mut Exploration,
) -> Result<(), Reject> {
    if st.regs[2] != SymVal::StackPtr(0) {
        return Err(Reject::Rv64Failed);
    }
    let saved: &[usize] = match isa {
        TargetIsa::Cheriot => &CALLEE_SAVED_RV32E,
        TargetIsa::Rv64Imc | TargetIsa::Rv64Imcy => &CALLEE_SAVED_RV64,
    };
    let mut c = 0;
    while c < saved.len() {
        let r = saved[c];
        if st.regs[r] != SymVal::CalleeSaved(r as u8) {
            return Err(Reject::Rv64Failed);
        }
        c += 1;
    }
    match st.regs[10] {
        SymVal::Expr(ret_e) => {
            if spec_expr == crate::expr::NO_EXPR {
                out.push(ObligationKind::ReturnValue, st, ret_e)?;
            } else {
                let eq = exprs
                    .add(Expr::Cmp(CmpOp::Eq, ret_e, spec_expr))
                    .ok_or(Reject::CapacityExceeded)?;
                out.push(ObligationKind::ReturnMatches, st, eq)?;
            }
        }
        SymVal::Sext32(ret_e) => {
            if spec_expr == crate::expr::NO_EXPR {
                out.push(ObligationKind::ReturnValue, st, ret_e)?;
            } else {
                let lo_c = exprs.int(I32_MIN_VAL).ok_or(Reject::CapacityExceeded)?;
                let hi_c = exprs.int(I32_MAX_VAL).ok_or(Reject::CapacityExceeded)?;
                let ge_lo = exprs
                    .add(Expr::Cmp(CmpOp::Ge, ret_e, lo_c))
                    .ok_or(Reject::CapacityExceeded)?;
                let le_hi = exprs
                    .add(Expr::Cmp(CmpOp::Le, ret_e, hi_c))
                    .ok_or(Reject::CapacityExceeded)?;
                let eq = exprs
                    .add(Expr::Cmp(CmpOp::Eq, ret_e, spec_expr))
                    .ok_or(Reject::CapacityExceeded)?;
                out.push(ObligationKind::ReturnNoWrap, st, ge_lo)?;
                out.push(ObligationKind::ReturnNoWrap, st, le_hi)?;
                out.push(ObligationKind::ReturnMatches, st, eq)?;
            }
        }
        SymVal::Cap(cap) => {
            if spec_expr == crate::expr::NO_EXPR {
                out.push(ObligationKind::ReturnValue, st, cap.addr)?;
            } else {
                let eq = exprs
                    .add(Expr::Cmp(CmpOp::Eq, cap.addr, spec_expr))
                    .ok_or(Reject::CapacityExceeded)?;
                out.push(ObligationKind::ReturnMatches, st, eq)?;
            }
        }
        _ => return Err(Reject::Rv64Failed),
    }
    Ok(())
}

fn sym_to_expr(v: SymVal) -> Option<u16> {
    match v {
        SymVal::Expr(e) => Some(e),
        _ => None,
    }
}

fn match_sext32_pair(exprs: &Exprs, a: SymVal, b: SymVal) -> Option<u16> {
    match (a, b) {
        (SymVal::Expr(e1), SymVal::Sext32(e2)) if exprs.same(e1, e2) => Some(e1),
        (SymVal::Sext32(e2), SymVal::Expr(e1)) if exprs.same(e1, e2) => Some(e1),
        _ => None,
    }
}

fn match_bool_zero_val(exprs: &Exprs, a: SymVal, b: SymVal) -> Option<(CmpOp, u16, u16)> {
    if let SymVal::BoolCmp(op, x, y) = a
        && let SymVal::Expr(e) = b
        && exprs.eval_const(e) == Some(ConstVal::Int(0))
    {
        return Some((op, x, y));
    }
    if let SymVal::BoolCmp(op, x, y) = b
        && let SymVal::Expr(e) = a
        && exprs.eval_const(e) == Some(ConstVal::Int(0))
    {
        return Some((op, x, y));
    }
    None
}

fn sym_val_expr(v: SymVal) -> Option<u16> {
    match v {
        SymVal::Expr(e) => Some(e),
        SymVal::Sext32(e) => Some(e),
        _ => None,
    }
}

fn emit_unsigned_non_neg_obligations(
    st: &PathState,
    exprs: &mut Exprs,
    a: u16,
    b: u16,
    out: &mut Exploration,
) -> Result<(), Reject> {
    let zero = exprs.int(0).ok_or(Reject::CapacityExceeded)?;
    let a_ge0 = exprs
        .add(Expr::Cmp(CmpOp::Ge, a, zero))
        .ok_or(Reject::CapacityExceeded)?;
    let b_ge0 = exprs
        .add(Expr::Cmp(CmpOp::Ge, b, zero))
        .ok_or(Reject::CapacityExceeded)?;
    out.push(ObligationKind::UnsignedNonNeg, st, a_ge0)?;
    out.push(ObligationKind::UnsignedNonNeg, st, b_ge0)?;
    Ok(())
}

fn emit_cut_obligation(
    isa: TargetIsa,
    params: &[u16],
    cut: &CutPoint,
    st: &PathState,
    exprs: &mut Exprs,
    out: &mut Exploration,
) -> Result<(), Reject> {
    if st.regs[2] != SymVal::StackPtr(0) {
        return Err(Reject::Rv64Failed);
    }
    let saved: &[usize] = match isa {
        TargetIsa::Cheriot => &CALLEE_SAVED_RV32E,
        TargetIsa::Rv64Imc | TargetIsa::Rv64Imcy => &CALLEE_SAVED_RV64,
    };
    let mut c = 0;
    while c < saved.len() {
        let r = saved[c];
        let mut listed = false;
        let mut rr = 0;
        while rr < cut.reg_count {
            if cut.regs[rr].0 as usize == r {
                listed = true;
                break;
            }
            rr += 1;
        }
        if !listed && st.regs[r] != SymVal::CalleeSaved(r as u8) {
            return Err(Reject::Rv64Failed);
        }
        c += 1;
    }
    let mut pp = 0;
    while pp < params.len() {
        let reg_idx = 10 + pp;
        let mut listed = false;
        let mut rr = 0;
        while rr < cut.reg_count {
            if cut.regs[rr].0 as usize == reg_idx {
                listed = true;
                break;
            }
            rr += 1;
        }
        if !listed {
            match sym_val_expr(st.regs[reg_idx]) {
                Some(cur_e) if exprs.same(cur_e, params[pp]) => {}
                _ => return Err(Reject::Rv64Failed),
            }
        }
        pp += 1;
    }

    let mut vars = [0u16; MAX_CUT_REGS];
    let mut reps = [0u16; MAX_CUT_REGS];
    let mut n = 0usize;
    let mut i = 0;
    while i < cut.reg_count {
        let (reg_num, v_expr) = cut.regs[i];
        let vid = match exprs.get(v_expr) {
            Some(Expr::Var(id)) => id,
            _ => return Err(Reject::Rv64Failed),
        };
        let cur_expr = match sym_val_expr(st.regs[reg_num as usize]) {
            Some(e) => e,
            None => return Err(Reject::Rv64Failed),
        };
        vars[n] = vid;
        reps[n] = cur_expr;
        n += 1;
        i += 1;
    }
    let goal = exprs
        .subst_vars(cut.inv, &vars[..n], &reps[..n])
        .ok_or(Reject::CapacityExceeded)?;
    out.push(ObligationKind::CutInvariant, st, goal)
}

fn find_callee(callees: &[CalleeContract], pc: usize) -> Option<&CalleeContract> {
    let mut i = 0;
    while i < callees.len() {
        if callees[i].call_pc == pc {
            return Some(&callees[i]);
        }
        i += 1;
    }
    None
}

fn call_instruction_len(
    set: &Set,
    code: &[u8],
    pc: usize,
    name: &[u8],
    step_bytes: usize,
) -> Result<usize, Reject> {
    if name == b"jal" || name == b"c.jal" || name == b"jalr" || name == b"c.jalr" {
        return Ok(step_bytes);
    }
    if name == b"auipc" && pc + 8 <= code.len() {
        let w2 = u32::from_le_bytes([code[pc + 4], code[pc + 5], code[pc + 6], code[pc + 7]]);
        if let Some(dec2) = decode(set, w2)
            && set.rows[dec2.row].name.get() == b"jalr"
        {
            return Ok(8);
        }
    }
    Err(Reject::Rv64Failed)
}

fn callee_mentions_var(exprs: &Exprs, callee: &CalleeContract, vid: u16) -> bool {
    let mut i = 0;
    while i < callee.pre_count {
        if exprs.mentions_var(callee.pre[i], vid) {
            return true;
        }
        i += 1;
    }
    let mut j = 0;
    while j < callee.post_count {
        if exprs.mentions_var(callee.post[j], vid) {
            return true;
        }
        j += 1;
    }
    false
}

fn sym_val_mentions_var(exprs: &Exprs, v: SymVal, vid: u16) -> bool {
    match v {
        SymVal::Expr(e) | SymVal::Sext32(e) => exprs.mentions_var(e, vid),
        SymVal::BoolCmp(_, a, b) => exprs.mentions_var(a, vid) || exprs.mentions_var(b, vid),
        SymVal::Cap(c) => {
            exprs.mentions_var(c.addr, vid)
                || exprs.mentions_var(c.base, vid)
                || exprs.mentions_var(c.top, vid)
                || (c.perms != crate::expr::NO_EXPR && exprs.mentions_var(c.perms, vid))
        }
        SymVal::Unknown | SymVal::StackPtr(_) | SymVal::CalleeSaved(_) | SymVal::PcVal(_) => false,
    }
}

fn apply_callee_contract(
    callee: &CalleeContract,
    params: &[u16],
    cap_params: &[CapParam],
    st: &mut PathState,
    exprs: &mut Exprs,
    out: &mut Exploration,
) -> Result<(), Reject> {
    let ret_vid = match exprs.get(callee.ret_var) {
        Some(Expr::Var(id)) => id,
        _ => return Err(Reject::Rv64Failed),
    };
    let mut p = 0;
    while p < params.len() {
        if exprs.mentions_var(params[p], ret_vid) {
            return Err(Reject::Rv64Failed);
        }
        p += 1;
    }
    let mut cp = 0;
    while cp < cap_params.len() {
        let c = cap_params[cp];
        if exprs.mentions_var(c.addr, ret_vid)
            || exprs.mentions_var(c.base, ret_vid)
            || exprs.mentions_var(c.top, ret_vid)
            || exprs.mentions_var(c.perms, ret_vid)
        {
            return Err(Reject::Rv64Failed);
        }
        cp += 1;
    }
    let mut hi = 0;
    while hi < st.hyp_count {
        if exprs.mentions_var(st.hyps[hi], ret_vid) {
            return Err(Reject::Rv64Failed);
        }
        hi += 1;
    }
    let mut ri = 1;
    while ri < 32 {
        if sym_val_mentions_var(exprs, st.regs[ri], ret_vid) {
            return Err(Reject::Rv64Failed);
        }
        ri += 1;
    }
    let mut si = 0;
    while si < st.stack_count {
        if sym_val_mentions_var(exprs, st.stack[si].val, ret_vid) {
            return Err(Reject::Rv64Failed);
        }
        si += 1;
    }

    let mut arg_vars = [0u16; MAX_PARAMS];
    let mut arg_reps = [0u16; MAX_PARAMS];
    let mut argc = 0usize;
    let arg_names: [&[u8]; 8] = [
        b"arg0", b"arg1", b"arg2", b"arg3", b"arg4", b"arg5", b"arg6", b"arg7",
    ];
    let mut a = 0usize;
    while a < 8 {
        if let Some(vid) = exprs.find_var(arg_names[a]) {
            if vid == ret_vid {
                return Err(Reject::Rv64Failed);
            }
            let needed = callee_mentions_var(exprs, callee, vid);
            match sym_val_expr(st.regs[10 + a]) {
                Some(re) => {
                    arg_vars[argc] = vid;
                    arg_reps[argc] = re;
                    argc += 1;
                }
                None => {
                    if needed {
                        return Err(Reject::Rv64Failed);
                    }
                }
            }
        }
        a += 1;
    }
    let mut pi = 0;
    while pi < callee.pre_count {
        let pre_g = if argc > 0 {
            exprs
                .subst_vars(callee.pre[pi], &arg_vars[..argc], &arg_reps[..argc])
                .ok_or(Reject::CapacityExceeded)?
        } else {
            callee.pre[pi]
        };
        out.push(ObligationKind::CalleePre, st, pre_g)?;
        pi += 1;
    }
    st.regs[1] = SymVal::Unknown;
    let mut r = 5usize;
    while r <= 7 {
        st.regs[r] = SymVal::Unknown;
        r += 1;
    }
    let mut r2 = 10usize;
    while r2 <= 17 {
        st.regs[r2] = SymVal::Unknown;
        r2 += 1;
    }
    let mut r3 = 28usize;
    while r3 <= 31 {
        st.regs[r3] = SymVal::Unknown;
        r3 += 1;
    }
    st.regs[10] = SymVal::Expr(callee.ret_var);
    let mut qi = 0;
    while qi < callee.post_count {
        let post_h = if argc > 0 {
            exprs
                .subst_vars(callee.post[qi], &arg_vars[..argc], &arg_reps[..argc])
                .ok_or(Reject::CapacityExceeded)?
        } else {
            callee.post[qi]
        };
        st.push_hyp(post_h)?;
        qi += 1;
    }
    Ok(())
}

fn parse_cuts(
    exprs: &mut Exprs,
    src: &[u8],
    pos: &mut usize,
    out: &mut [CutPoint; MAX_CUTS],
    count: &mut usize,
) -> Result<(), Reject> {
    skip_ws(src, pos);
    if *pos >= src.len() || src[*pos] != b'[' {
        return Err(Reject::Syntax);
    }
    *pos += 1;
    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b']' {
            *pos += 1;
            break;
        }
        if src[*pos] != b'(' || *count >= MAX_CUTS {
            return Err(Reject::Syntax);
        }
        *pos += 1;
        let pc_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
        let pc_val = crate::expr::parse_i128(pc_tok).ok_or(Reject::Syntax)?;
        if pc_val < 0 || pc_val > usize::MAX as i128 {
            return Err(Reject::Syntax);
        }
        let mut cut = CutPoint::empty();
        cut.pc = pc_val as usize;
        skip_ws(src, pos);
        if *pos >= src.len() || src[*pos] != b'[' {
            return Err(Reject::Syntax);
        }
        *pos += 1;
        loop {
            skip_ws(src, pos);
            if *pos >= src.len() {
                return Err(Reject::Syntax);
            }
            if src[*pos] == b']' {
                *pos += 1;
                break;
            }
            if src[*pos] != b'(' || cut.reg_count >= MAX_CUT_REGS {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            let rtok = read_token(src, pos).ok_or(Reject::Syntax)?;
            let rval = crate::expr::parse_i128(rtok).ok_or(Reject::Syntax)?;
            if !(1..32).contains(&rval) {
                return Err(Reject::Syntax);
            }
            let vexpr = exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            expect_close(src, pos)?;
            cut.regs[cut.reg_count] = (rval as u8, vexpr);
            cut.reg_count += 1;
        }
        cut.inv = exprs.parse(src, pos).ok_or(Reject::Syntax)?;
        expect_close(src, pos)?;
        out[*count] = cut;
        *count += 1;
    }
    Ok(())
}

fn parse_callees(
    exprs: &mut Exprs,
    src: &[u8],
    pos: &mut usize,
    out: &mut [CalleeContract; MAX_CALLEES],
    count: &mut usize,
) -> Result<(), Reject> {
    skip_ws(src, pos);
    if *pos >= src.len() || src[*pos] != b'[' {
        return Err(Reject::Syntax);
    }
    *pos += 1;
    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b']' {
            *pos += 1;
            break;
        }
        if src[*pos] != b'(' || *count >= MAX_CALLEES {
            return Err(Reject::Syntax);
        }
        *pos += 1;
        let pc_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
        let pc_val = crate::expr::parse_i128(pc_tok).ok_or(Reject::Syntax)?;
        if pc_val < 0 || pc_val > usize::MAX as i128 {
            return Err(Reject::Syntax);
        }
        let mut c = CalleeContract::empty();
        c.call_pc = pc_val as usize;
        loop {
            skip_ws(src, pos);
            if *pos >= src.len() {
                return Err(Reject::Syntax);
            }
            if src[*pos] == b')' {
                *pos += 1;
                break;
            }
            let k = read_token(src, pos).ok_or(Reject::Syntax)?;
            if k == b":pre" || k == b":post" {
                let is_pre = k == b":pre";
                skip_ws(src, pos);
                if *pos >= src.len() || src[*pos] != b'[' {
                    return Err(Reject::Syntax);
                }
                *pos += 1;
                loop {
                    skip_ws(src, pos);
                    if *pos >= src.len() {
                        return Err(Reject::Syntax);
                    }
                    if src[*pos] == b']' {
                        *pos += 1;
                        break;
                    }
                    let e = exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                    if is_pre {
                        if c.pre_count >= MAX_CALLEE_CLAUSES {
                            return Err(Reject::CapacityExceeded);
                        }
                        c.pre[c.pre_count] = e;
                        c.pre_count += 1;
                    } else {
                        if c.post_count >= MAX_CALLEE_CLAUSES {
                            return Err(Reject::CapacityExceeded);
                        }
                        c.post[c.post_count] = e;
                        c.post_count += 1;
                    }
                }
            } else if k == b":ret" {
                c.ret_var = exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            } else {
                return Err(Reject::Syntax);
            }
        }
        if c.ret_var == crate::expr::NO_EXPR {
            return Err(Reject::Syntax);
        }
        out[*count] = c;
        *count += 1;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn explore_equiv_isa(
    set: &Set,
    isa: TargetIsa,
    before_code: &[u8],
    after_code: &[u8],
    exprs: &mut Exprs,
    params: &[u16],
    init_hyps: &[u16],
    cuts: &[CutPoint],
    callees: &[CalleeContract],
    out: &mut Exploration,
) -> Result<(), Reject> {
    let mut exp_before = Exploration::new();
    explore_function_ext(
        set,
        isa,
        before_code,
        exprs,
        params,
        &[],
        init_hyps,
        &[],
        callees,
        crate::expr::NO_EXPR,
        &mut exp_before,
    )?;

    let mut ret_conds = [crate::expr::NO_EXPR; MAX_PATHS];
    let mut ret_vals = [crate::expr::NO_EXPR; MAX_PATHS];
    let mut ret_count = 0usize;
    let mut trap_conds = [crate::expr::NO_EXPR; MAX_PATHS];
    let mut trap_count = 0usize;

    let mut i = 0;
    while i < exp_before.count {
        let ob = exp_before.obligations[i];
        if ob.kind == ObligationKind::ReturnValue {
            if ret_count >= MAX_PATHS {
                return Err(Reject::CapacityExceeded);
            }
            let path_cond = conjoin_slice(exprs, &ob.hyps[init_hyps.len()..ob.hyp_count])?;
            ret_conds[ret_count] = path_cond;
            ret_vals[ret_count] = ob.goal;
            ret_count += 1;
        } else if ob.kind == ObligationKind::TrapUnreachable {
            if trap_count >= MAX_PATHS {
                return Err(Reject::CapacityExceeded);
            }
            let path_cond = conjoin_slice(exprs, &ob.hyps[init_hyps.len()..ob.hyp_count])?;
            trap_conds[trap_count] = path_cond;
            trap_count += 1;
        }
        i += 1;
    }
    if ret_count == 0 {
        return Err(Reject::Rv64Failed);
    }

    let mut before_spec = ret_vals[ret_count - 1];
    let mut r = ret_count - 1;
    while r > 0 {
        r -= 1;
        before_spec = exprs
            .add(Expr::Ite(ret_conds[r], ret_vals[r], before_spec))
            .ok_or(Reject::CapacityExceeded)?;
    }

    explore_function_ext(
        set,
        isa,
        after_code,
        exprs,
        params,
        &[],
        init_hyps,
        cuts,
        callees,
        before_spec,
        out,
    )?;

    let mut j = 0;
    while j < exp_before.count {
        let ob = exp_before.obligations[j];
        if ob.kind == ObligationKind::UnsignedNonNeg || ob.kind == ObligationKind::NarrowRange {
            if out.count >= out.obligations.len() {
                return Err(Reject::CapacityExceeded);
            }
            out.obligations[out.count] = ob;
            out.count += 1;
        }
        j += 1;
    }

    if trap_count > 0 {
        let mut before_traps = trap_conds[0];
        let mut t = 1;
        while t < trap_count {
            before_traps = exprs
                .add(Expr::Or(before_traps, trap_conds[t]))
                .ok_or(Reject::CapacityExceeded)?;
            t += 1;
        }
        let mut k = 0;
        while k < out.count {
            if out.obligations[k].kind == ObligationKind::TrapUnreachable {
                out.obligations[k].goal = before_traps;
            }
            k += 1;
        }
    }
    Ok(())
}

fn conjoin_slice(exprs: &mut Exprs, hyps: &[u16]) -> Result<u16, Reject> {
    if hyps.is_empty() {
        return exprs.bool_lit(true).ok_or(Reject::CapacityExceeded);
    }
    let mut acc = hyps[0];
    let mut i = 1;
    while i < hyps.len() {
        acc = exprs
            .add(Expr::And(acc, hyps[i]))
            .ok_or(Reject::CapacityExceeded)?;
        i += 1;
    }
    Ok(acc)
}

pub fn check_rv64_equiv_form(
    system: &mut System,
    set: &Set,
    ctx: &mut Context,
    src: &[u8],
    pos: &mut usize,
) -> Result<(), Reject> {
    ctx.clear();
    let mut isa = TargetIsa::Rv64Imc;
    let mut before_path = [0u8; 512];
    let mut before_len = 0usize;
    let mut after_path = [0u8; 512];
    let mut after_len = 0usize;
    let mut sym_name = [0u8; MAX_NAME];
    let mut sym_len = 0usize;
    let mut params = [0u16; MAX_PARAMS];
    let mut param_count = 0usize;
    let mut init_hyps = [0u16; MAX_HYPS];
    let mut init_hyp_count = 0usize;
    let mut cuts = [CutPoint::empty(); MAX_CUTS];
    let mut cut_count = 0usize;
    let mut callees = [CalleeContract::empty(); MAX_CALLEES];
    let mut callee_count = 0usize;
    let mut proof_spans: [(usize, usize); MAX_PATHS * 2] = [(0, 0); MAX_PATHS * 2];
    let mut proof_count = 0usize;

    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b')' {
            *pos += 1;
            break;
        }
        let key = read_token(src, pos).ok_or(Reject::Syntax)?;
        if key == b":isa" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            isa = TargetIsa::parse(tok).ok_or(Reject::Syntax)?;
        } else if key == b":before" {
            before_len = read_string(src, pos, &mut before_path).ok_or(Reject::Syntax)?;
        } else if key == b":after" {
            after_len = read_string(src, pos, &mut after_path).ok_or(Reject::Syntax)?;
        } else if key == b":symbol" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            if tok.len() > MAX_NAME {
                return Err(Reject::Syntax);
            }
            let mut i = 0;
            while i < tok.len() {
                sym_name[i] = tok[i];
                i += 1;
            }
            sym_len = tok.len();
        } else if key == b":params" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if param_count >= MAX_PARAMS {
                    return Err(Reject::CapacityExceeded);
                }
                params[param_count] = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                param_count += 1;
            }
        } else if key == b":pre" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if init_hyp_count >= MAX_HYPS {
                    return Err(Reject::CapacityExceeded);
                }
                init_hyps[init_hyp_count] = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                init_hyp_count += 1;
            }
        } else if key == b":cuts" {
            parse_cuts(&mut ctx.exprs, src, pos, &mut cuts, &mut cut_count)?;
        } else if key == b":callees" {
            parse_callees(&mut ctx.exprs, src, pos, &mut callees, &mut callee_count)?;
        } else if key == b":deps" {
            skip_ws(src, pos);
            skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
        } else if key == b":proofs" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if proof_count >= proof_spans.len() {
                    return Err(Reject::CapacityExceeded);
                }
                let pstart = *pos;
                skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
                proof_spans[proof_count] = (pstart, *pos);
                proof_count += 1;
            }
        } else {
            return Err(Reject::Syntax);
        }
    }

    if before_len == 0 || after_len == 0 || sym_len == 0 {
        return Err(Reject::Syntax);
    }
    let mut before_code = CodeBytes::new();
    let mut after_code = CodeBytes::new();
    read_symbol_code_for_isa(
        system,
        isa,
        &before_path[..before_len],
        &sym_name[..sym_len],
        &mut before_code,
    )?;
    read_symbol_code_for_isa(
        system,
        isa,
        &after_path[..after_len],
        &sym_name[..sym_len],
        &mut after_code,
    )?;

    let mut exp = Exploration::new();
    if isa == TargetIsa::Rv64Imc {
        explore_equiv_isa(
            set,
            isa,
            &before_code.bytes[..before_code.len],
            &after_code.bytes[..after_code.len],
            &mut ctx.exprs,
            &params[..param_count],
            &init_hyps[..init_hyp_count],
            &cuts[..cut_count],
            &callees[..callee_count],
            &mut exp,
        )?;
    } else {
        let mut target_set = Set::new();
        load_target_set(system, isa, &mut target_set)?;
        explore_equiv_isa(
            &target_set,
            isa,
            &before_code.bytes[..before_code.len],
            &after_code.bytes[..after_code.len],
            &mut ctx.exprs,
            &params[..param_count],
            &init_hyps[..init_hyp_count],
            &cuts[..cut_count],
            &callees[..callee_count],
            &mut exp,
        )?;
    }

    if proof_count != exp.count {
        return Err(Reject::Rv64Failed);
    }
    let mut k = 0;
    while k < exp.count {
        let ob = exp.obligations[k];
        ctx.hyps = ob.hyps;
        ctx.hyp_count = ob.hyp_count;
        let (ps, pe) = proof_spans[k];
        ctx.verify(ob.goal, &src[ps..pe])?;
        k += 1;
    }
    Ok(())
}

fn negate_cmp(exprs: &mut Exprs, cond: u16) -> Result<u16, Reject> {
    match exprs.get(cond) {
        Some(Expr::Cmp(op, a, b)) => exprs
            .add(Expr::Cmp(op.negate(), a, b))
            .ok_or(Reject::CapacityExceeded),
        _ => exprs.add(Expr::Not(cond)).ok_or(Reject::CapacityExceeded),
    }
}

fn add_pc(pc: usize, off: i64, limit: usize) -> Result<usize, Reject> {
    let next = (pc as i64) + off;
    if next < 0 || (next as usize) >= limit || (next & 1) != 0 {
        return Err(Reject::Rv64Failed);
    }
    Ok(next as usize)
}

pub fn check_rv64_form(
    system: &mut System,
    set: &Set,
    ctx: &mut Context,
    src: &[u8],
    pos: &mut usize,
) -> Result<(), Reject> {
    ctx.clear();
    let mut isa = TargetIsa::Rv64Imc;
    let mut obj_path = [0u8; 512];
    let mut obj_len = 0usize;
    let mut sym_name = [0u8; MAX_NAME];
    let mut sym_len = 0usize;
    let mut params = [0u16; MAX_PARAMS];
    let mut param_count = 0usize;
    let mut cap_params = [CapParam {
        reg: 0,
        base: 0,
        top: 0,
        addr: 0,
        perms: 0,
    }; MAX_PARAMS];
    let mut cap_param_count = 0usize;
    let mut init_hyps = [0u16; MAX_HYPS];
    let mut init_hyp_count = 0usize;
    let mut cuts = [CutPoint::empty(); MAX_CUTS];
    let mut cut_count = 0usize;
    let mut callees = [CalleeContract::empty(); MAX_CALLEES];
    let mut callee_count = 0usize;
    let mut spec_expr: Option<u16> = None;
    let mut proof_spans: [(usize, usize); MAX_PATHS * 2] = [(0, 0); MAX_PATHS * 2];
    let mut proof_count = 0usize;

    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b')' {
            *pos += 1;
            break;
        }
        let key = read_token(src, pos).ok_or(Reject::Syntax)?;
        if key == b":isa" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            isa = TargetIsa::parse(tok).ok_or(Reject::Syntax)?;
        } else if key == b":object" {
            obj_len = read_string(src, pos, &mut obj_path).ok_or(Reject::Syntax)?;
        } else if key == b":symbol" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            if tok.len() > MAX_NAME {
                return Err(Reject::Syntax);
            }
            let mut i = 0;
            while i < tok.len() {
                sym_name[i] = tok[i];
                i += 1;
            }
            sym_len = tok.len();
        } else if key == b":params" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if param_count >= MAX_PARAMS {
                    return Err(Reject::CapacityExceeded);
                }
                let p = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                params[param_count] = p;
                param_count += 1;
            }
        } else if key == b":cap-params" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if src[*pos] != b'(' || cap_param_count >= MAX_PARAMS {
                    return Err(Reject::Syntax);
                }
                *pos += 1;
                let reg_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
                let reg_val = crate::expr::parse_i128(reg_tok).ok_or(Reject::Syntax)?;
                if !(1..32).contains(&reg_val) {
                    return Err(Reject::Syntax);
                }
                let base = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                let top = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                let addr = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                let perms = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                expect_close(src, pos)?;
                cap_params[cap_param_count] = CapParam {
                    reg: reg_val as u8,
                    base,
                    top,
                    addr,
                    perms,
                };
                cap_param_count += 1;
            }
        } else if key == b":pre" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if init_hyp_count >= MAX_HYPS {
                    return Err(Reject::CapacityExceeded);
                }
                let h = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                init_hyps[init_hyp_count] = h;
                init_hyp_count += 1;
            }
        } else if key == b":cuts" {
            parse_cuts(&mut ctx.exprs, src, pos, &mut cuts, &mut cut_count)?;
        } else if key == b":callees" {
            parse_callees(&mut ctx.exprs, src, pos, &mut callees, &mut callee_count)?;
        } else if key == b":spec" {
            let s = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            spec_expr = Some(s);
        } else if key == b":deps" {
            skip_ws(src, pos);
            skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
        } else if key == b":proofs" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if proof_count >= proof_spans.len() {
                    return Err(Reject::CapacityExceeded);
                }
                let pstart = *pos;
                skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
                let pend = *pos;
                proof_spans[proof_count] = (pstart, pend);
                proof_count += 1;
            }
        } else {
            return Err(Reject::Syntax);
        }
    }

    let spec = spec_expr.ok_or(Reject::Syntax)?;
    if obj_len == 0 || sym_len == 0 {
        return Err(Reject::Syntax);
    }

    let mut code = CodeBytes::new();
    read_symbol_code_for_isa(
        system,
        isa,
        &obj_path[..obj_len],
        &sym_name[..sym_len],
        &mut code,
    )?;

    let mut exp = Exploration::new();
    if isa == TargetIsa::Rv64Imc {
        explore_function_ext(
            set,
            isa,
            &code.bytes[..code.len],
            &mut ctx.exprs,
            &params[..param_count],
            &cap_params[..cap_param_count],
            &init_hyps[..init_hyp_count],
            &cuts[..cut_count],
            &callees[..callee_count],
            spec,
            &mut exp,
        )?;
    } else {
        let mut target_set = Set::new();
        load_target_set(system, isa, &mut target_set)?;
        explore_function_ext(
            &target_set,
            isa,
            &code.bytes[..code.len],
            &mut ctx.exprs,
            &params[..param_count],
            &cap_params[..cap_param_count],
            &init_hyps[..init_hyp_count],
            &cuts[..cut_count],
            &callees[..callee_count],
            spec,
            &mut exp,
        )?;
    }

    if proof_count != exp.count {
        return Err(Reject::Rv64Failed);
    }
    let mut k = 0;
    while k < exp.count {
        let ob = exp.obligations[k];
        ctx.hyps = ob.hyps;
        ctx.hyp_count = ob.hyp_count;
        let (ps, pe) = proof_spans[k];
        ctx.verify(ob.goal, &src[ps..pe])?;
        k += 1;
    }
    Ok(())
}

fn read_string(src: &[u8], pos: &mut usize, out: &mut [u8]) -> Option<usize> {
    skip_ws(src, pos);
    if *pos >= src.len() || src[*pos] != b'"' {
        return None;
    }
    *pos += 1;
    let mut len = 0usize;
    while *pos < src.len() {
        let b = src[*pos];
        if b == b'"' {
            *pos += 1;
            return Some(len);
        }
        if b == b'\\' && *pos + 1 < src.len() {
            *pos += 1;
        }
        if len >= out.len() {
            return None;
        }
        out[len] = src[*pos];
        len += 1;
        *pos += 1;
    }
    None
}

/// Verify an inline-assembly routine refinement certificate `(asm-refines ...)` directly
/// against `tables/semantics/riscv.lisp` (`PRV-008`, `:axioms 0`).
pub fn check_asm_refines_form(
    system: &mut System,
    set: &Set,
    ctx: &mut Context,
    src: &[u8],
    pos: &mut usize,
) -> Result<(), Reject> {
    ctx.clear();
    let mut isa = TargetIsa::Rv64Imc;
    let mut sym_len = 0usize;
    let mut code = CodeBytes::new();
    let mut params = [0u16; MAX_PARAMS];
    let mut param_count = 0usize;
    let mut init_hyps = [0u16; MAX_HYPS];
    let mut init_hyp_count = 0usize;
    let mut spec_expr: Option<u16> = None;
    let mut proof_spans: [(usize, usize); MAX_PATHS * 2] = [(0, 0); MAX_PATHS * 2];
    let mut proof_count = 0usize;

    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b')' {
            *pos += 1;
            break;
        }
        let key = read_token(src, pos).ok_or(Reject::Syntax)?;
        if key == b":isa" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            isa = TargetIsa::parse(tok).ok_or(Reject::Syntax)?;
        } else if key == b":symbol" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            if tok.is_empty() || tok.len() > MAX_NAME {
                return Err(Reject::Syntax);
            }
            sym_len = tok.len();
        } else if key == b":code" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
                let val = crate::expr::parse_i128(tok).ok_or(Reject::Syntax)?;
                if val < 0 || val > u32::MAX as i128 {
                    return Err(Reject::Syntax);
                }
                let w = val as u32;
                let width = if (w & 0x3) != 0x3 && w <= u16::MAX as u32 {
                    2usize
                } else {
                    4usize
                };
                if code.len + width > MAX_CODE {
                    return Err(Reject::CapacityExceeded);
                }
                code.bytes[code.len] = (w & 0xff) as u8;
                code.bytes[code.len + 1] = ((w >> 8) & 0xff) as u8;
                if width == 4 {
                    code.bytes[code.len + 2] = ((w >> 16) & 0xff) as u8;
                    code.bytes[code.len + 3] = ((w >> 24) & 0xff) as u8;
                }
                code.len += width;
            }
        } else if key == b":params" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if param_count >= MAX_PARAMS {
                    return Err(Reject::CapacityExceeded);
                }
                params[param_count] = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                param_count += 1;
            }
        } else if key == b":pre" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if init_hyp_count >= MAX_HYPS {
                    return Err(Reject::CapacityExceeded);
                }
                init_hyps[init_hyp_count] = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                init_hyp_count += 1;
            }
        } else if key == b":spec" {
            spec_expr = Some(ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?);
        } else if key == b":deps" {
            skip_ws(src, pos);
            skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
        } else if key == b":proofs" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if proof_count >= proof_spans.len() {
                    return Err(Reject::CapacityExceeded);
                }
                let pstart = *pos;
                skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
                let pend = *pos;
                proof_spans[proof_count] = (pstart, pend);
                proof_count += 1;
            }
        } else {
            return Err(Reject::Syntax);
        }
    }

    let spec = spec_expr.ok_or(Reject::Syntax)?;
    if sym_len == 0 || code.len == 0 {
        return Err(Reject::Syntax);
    }
    let mut exp = Exploration::new();
    if isa == TargetIsa::Rv64Imc {
        explore_function_ext(
            set,
            isa,
            &code.bytes[..code.len],
            &mut ctx.exprs,
            &params[..param_count],
            &[],
            &init_hyps[..init_hyp_count],
            &[],
            &[],
            spec,
            &mut exp,
        )?;
    } else {
        let mut target_set = Set::new();
        load_target_set(system, isa, &mut target_set)?;
        explore_function_ext(
            &target_set,
            isa,
            &code.bytes[..code.len],
            &mut ctx.exprs,
            &params[..param_count],
            &[],
            &init_hyps[..init_hyp_count],
            &[],
            &[],
            spec,
            &mut exp,
        )?;
    }
    if proof_count != exp.count {
        return Err(Reject::Rv64Failed);
    }
    let mut k = 0;
    while k < exp.count {
        let ob = exp.obligations[k];
        ctx.hyps = ob.hyps;
        ctx.hyp_count = ob.hyp_count;
        let (ps, pe) = proof_spans[k];
        ctx.verify(ob.goal, &src[ps..pe])?;
        k += 1;
    }
    Ok(())
}
