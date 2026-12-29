// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Universal symbolic soundness verifier for declarative `(combine-rule ...)` tables
//! against `tables/semantics/riscv.lisp`, emitting `cap-kernel`-verified `.proof.lisp`
//! certificates (`:axioms 0`, `OPTC-011`).

use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_kernel::check::read_token;
use cap_kernel::expr::{CmpOp, Expr, Exprs, MAX_NAME, parse_i128, skip_sexpr, skip_ws, write_bytes};
use cap_kernel::program::check_script;

use crate::solver::{ProofBuf, prove};

const MAX_BINDINGS: usize = 16;
const MAX_MATCH_INSNS: usize = 8;
const MAX_OPERANDS: usize = 4;

#[derive(Clone, Copy)]
struct InsnPat {
    op: Sym,
    args: [Sym; MAX_OPERANDS],
    argc: usize,
}

#[derive(Clone, Copy)]
struct Sym {
    bytes: [u8; MAX_NAME],
    len: usize,
}

struct SymEnv {
    names: [Sym; MAX_BINDINGS],
    exprs: [u16; MAX_BINDINGS],
    count: usize,
}

impl InsnPat {
    fn empty() -> InsnPat {
        InsnPat {
            op: Sym::empty(),
            args: [Sym::empty(); MAX_OPERANDS],
            argc: 0,
        }
    }
}

impl Sym {
    fn empty() -> Sym {
        Sym {
            bytes: [0u8; MAX_NAME],
            len: 0,
        }
    }

    fn from_slice(s: &[u8]) -> Sym {
        let mut out = Sym::empty();
        let n = if s.len() > MAX_NAME { MAX_NAME } else { s.len() };
        out.bytes[..n].copy_from_slice(&s[..n]);
        out.len = n;
        out
    }

    fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl SymEnv {
    fn get_or_var(&mut self, exprs: &mut Exprs, tok: &[u8]) -> Option<u16> {
        if let Some(n) = parse_i128(tok) {
            return exprs.int(n);
        }
        let mut i = 0;
        while i < self.count {
            if self.names[i].slice() == tok {
                return Some(self.exprs[i]);
            }
            i += 1;
        }
        // Strip leading `?` for clean kernel variable names.
        let clean = if !tok.is_empty() && tok[0] == b'?' {
            &tok[1..]
        } else {
            tok
        };
        let v = exprs.var(clean)?;
        if self.count < MAX_BINDINGS {
            self.names[self.count] = Sym::from_slice(tok);
            self.exprs[self.count] = v;
            self.count += 1;
        }
        Some(v)
    }

    fn new() -> SymEnv {
        SymEnv {
            names: [Sym::empty(); MAX_BINDINGS],
            exprs: [0u16; MAX_BINDINGS],
            count: 0,
        }
    }

    fn set(&mut self, name: &[u8], expr: u16) -> bool {
        let mut i = 0;
        while i < self.count {
            if self.names[i].slice() == name {
                self.exprs[i] = expr;
                return true;
            }
            i += 1;
        }
        if self.count >= MAX_BINDINGS {
            return false;
        }
        self.names[self.count] = Sym::from_slice(name);
        self.exprs[self.count] = expr;
        self.count += 1;
        true
    }
}

/// Verify every `(combine-rule ...)` in `src` universally against `tables/semantics/riscv.lisp`,
/// emitting kernel-checkable `.proof.lisp` theorems (`:axioms 0`) and re-checking each with
/// standalone `cap-kernel` (`OPTC-011`).
pub fn validate_combine_rules(
    system: &mut System,
    src: &[u8],
    emit_buf: &mut [u8],
    emit_len: &mut usize,
) -> (u32, u32) {
    let mut proved = 0u32;
    let mut failed = 0u32;
    let mut pos = 0usize;

    loop {
        skip_ws(src, &mut pos);
        if pos >= src.len() {
            break;
        }
        let form_start = pos;
        let mut form_end = pos;
        if skip_sexpr(src, &mut form_end).is_none() {
            failed += 1;
            break;
        }
        if src[form_start] != b'(' {
            pos = form_end;
            continue;
        }
        let mut p = form_start + 1;
        let head = match read_token(src, &mut p) {
            Some(h) => h,
            None => {
                pos = form_end;
                continue;
            }
        };
        if head != b"combine-rule" {
            pos = form_end;
            continue;
        }
        let rule_name = match read_token(src, &mut p) {
            Some(n) => n,
            None => {
                failed += 1;
                pos = form_end;
                continue;
            }
        };
        skip_ws(src, &mut p);
        if p >= form_end || src[p] != b'{' {
            failed += 1;
            pos = form_end;
            continue;
        }
        p += 1;
        let mut match_pats = [InsnPat::empty(); MAX_MATCH_INSNS];
        let mut match_count = 0usize;
        let mut emit_pat: Option<InsnPat> = None;
        let mut has_match = false;
        let mut has_emit = false;

        while p < form_end {
            skip_ws(src, &mut p);
            if p >= form_end || src[p] == b'}' {
                break;
            }
            let key = match read_token(src, &mut p) {
                Some(k) => k,
                None => break,
            };
            skip_ws(src, &mut p);
            if key == b":match" {
                has_match = true;
                if p < form_end && src[p] == b'[' {
                    p += 1;
                    while p < form_end {
                        skip_ws(src, &mut p);
                        if p >= form_end || src[p] == b']' {
                            p += 1;
                            break;
                        }
                        if match_count < MAX_MATCH_INSNS
                            && let Some(pat) = parse_insn_pat(src, &mut p)
                        {
                            match_pats[match_count] = pat;
                            match_count += 1;
                        } else {
                            break;
                        }
                    }
                }
            } else if key == b":emit" {
                has_emit = true;
                emit_pat = parse_insn_pat(src, &mut p);
            } else {
                let _ = skip_sexpr(src, &mut p);
            }
        }

        let mut rule_ok = false;
        if has_match && has_emit && match_count > 0 && let Some(ep) = emit_pat {
            let mut exprs = Exprs::new();
            let mut env_lhs = SymEnv::new();
            let mut lhs_dst = Sym::empty();
            let mut lhs_val = None;
            let mut ok_lhs = true;
            let mut mi = 0;
            while mi < match_count {
                match eval_insn_sem(&mut exprs, &mut env_lhs, &match_pats[mi]) {
                    Some((d, v)) => {
                        lhs_dst = d;
                        lhs_val = Some(v);
                    }
                    None => {
                        ok_lhs = false;
                        break;
                    }
                }
                mi += 1;
            }

            let mut env_rhs = SymEnv::new();
            let rhs_res = eval_insn_sem(&mut exprs, &mut env_rhs, &ep);
            if ok_lhs
                && let (Some(lv), Some((rhs_dst, rv))) = (lhs_val, rhs_res)
                && lhs_dst.slice() == rhs_dst.slice()
                && let Some(goal) = exprs.add(Expr::Cmp(CmpOp::Eq, lv, rv))
            {
                let mut pbuf = ProofBuf::new();
                if prove(&mut exprs, &[], goal, &mut pbuf) {
                    // Build standalone kernel theorem and verify with cap-kernel (`:axioms 0`)!
                    let mut cert = [0u8; 4096];
                    let mut cpos = 0usize;
                    let ok_fmt = write_bytes(b"(theorem rule-", &mut cert, &mut cpos)
                        && write_bytes(rule_name, &mut cert, &mut cpos)
                        && write_bytes(b" :hyps [] :goal ", &mut cert, &mut cpos)
                        && exprs.format(goal, &mut cert, &mut cpos)
                        && write_bytes(b" :proof ", &mut cert, &mut cpos)
                        && write_bytes(pbuf.slice(), &mut cert, &mut cpos)
                        && write_bytes(b")\n", &mut cert, &mut cpos);
                    if ok_fmt
                        && let Ok(stats) = check_script(system, &cert[..cpos], false)
                        && stats.axioms == 0
                    {
                        rule_ok = true;
                        let _ = write_bytes(&cert[..cpos], emit_buf, emit_len);
                    }
                }
            }
        }

        if rule_ok {
            proved += 1;
        } else {
            failed += 1;
            let _ = system.write(
                File::ERROR,
                b"error[V001]: combine-rule `",
            );
            let _ = system.write(File::ERROR, rule_name);
            let _ = system.write(
                File::ERROR,
                b"` failed symbolic soundness verification against RISC-V semantics\n",
            );
        }
        pos = form_end;
    }

    (proved, failed)
}

/// Evaluate one RISC-V instruction symbolically according to `tables/semantics/riscv.lisp`
/// and RV64 Zba/Zbb bitmanip semantics.
fn eval_insn_sem(exprs: &mut Exprs, env: &mut SymEnv, pat: &InsnPat) -> Option<(Sym, u16)> {
    let op = pat.op.slice();
    if pat.argc < 2 {
        return None;
    }
    let dst = pat.args[0];
    let val = if op == b"add" || op == b"addi" {
        if pat.argc != 3 {
            return None;
        }
        let a = env.get_or_var(exprs, pat.args[1].slice())?;
        let b = env.get_or_var(exprs, pat.args[2].slice())?;
        exprs.add(Expr::Add(a, b))?
    } else if op == b"sub" {
        if pat.argc != 3 {
            return None;
        }
        let a = env.get_or_var(exprs, pat.args[1].slice())?;
        let b = env.get_or_var(exprs, pat.args[2].slice())?;
        exprs.add(Expr::Sub(a, b))?
    } else if op == b"slli" || op == b"sll" {
        if pat.argc != 3 {
            return None;
        }
        let a = env.get_or_var(exprs, pat.args[1].slice())?;
        let b = env.get_or_var(exprs, pat.args[2].slice())?;
        exprs.add(Expr::Shl(a, b))?
    } else if op == b"srli" || op == b"srl" {
        if pat.argc != 3 {
            return None;
        }
        let a = env.get_or_var(exprs, pat.args[1].slice())?;
        let b = env.get_or_var(exprs, pat.args[2].slice())?;
        exprs.add(Expr::Shr(a, b))?
    } else if op == b"and" || op == b"andi" {
        if pat.argc != 3 {
            return None;
        }
        let a = env.get_or_var(exprs, pat.args[1].slice())?;
        let b = env.get_or_var(exprs, pat.args[2].slice())?;
        exprs.add(Expr::BitAnd(a, b))?
    } else if op == b"or" || op == b"ori" {
        if pat.argc != 3 {
            return None;
        }
        let a = env.get_or_var(exprs, pat.args[1].slice())?;
        let b = env.get_or_var(exprs, pat.args[2].slice())?;
        exprs.add(Expr::BitOr(a, b))?
    } else if op == b"xor" || op == b"xori" {
        if pat.argc != 3 {
            return None;
        }
        let a = env.get_or_var(exprs, pat.args[1].slice())?;
        let b = env.get_or_var(exprs, pat.args[2].slice())?;
        exprs.add(Expr::BitXor(a, b))?
    } else if op == b"sh1add" || op == b"sh2add" || op == b"sh3add" {
        // Zba: sh{1,2,3}add rd, rs1, rs2  ==>  rd = (rs1 << {1,2,3}) + rs2
        if pat.argc != 3 {
            return None;
        }
        let sh = if op == b"sh1add" {
            1
        } else if op == b"sh2add" {
            2
        } else {
            3
        };
        let a = env.get_or_var(exprs, pat.args[1].slice())?;
        let b = env.get_or_var(exprs, pat.args[2].slice())?;
        let sh_e = exprs.int(sh)?;
        let shifted = exprs.add(Expr::Shl(a, sh_e))?;
        exprs.add(Expr::Add(shifted, b))?
    } else if op == b"andn" {
        // Zbb: andn rd, rs1, rs2  ==>  rd = rs1 & (rs2 ^ -1)
        if pat.argc != 3 {
            return None;
        }
        let a = env.get_or_var(exprs, pat.args[1].slice())?;
        let b = env.get_or_var(exprs, pat.args[2].slice())?;
        let m1 = exprs.int(-1)?;
        let nb = exprs.add(Expr::BitXor(b, m1))?;
        exprs.add(Expr::BitAnd(a, nb))?
    } else if op == b"orn" {
        // Zbb: orn rd, rs1, rs2  ==>  rd = rs1 | (rs2 ^ -1)
        if pat.argc != 3 {
            return None;
        }
        let a = env.get_or_var(exprs, pat.args[1].slice())?;
        let b = env.get_or_var(exprs, pat.args[2].slice())?;
        let m1 = exprs.int(-1)?;
        let nb = exprs.add(Expr::BitXor(b, m1))?;
        exprs.add(Expr::BitOr(a, nb))?
    } else if op == b"xnor" {
        // Zbb: xnor rd, rs1, rs2  ==>  rd = (rs1 ^ rs2) ^ -1
        if pat.argc != 3 {
            return None;
        }
        let a = env.get_or_var(exprs, pat.args[1].slice())?;
        let b = env.get_or_var(exprs, pat.args[2].slice())?;
        let m1 = exprs.int(-1)?;
        let ab = exprs.add(Expr::BitXor(a, b))?;
        exprs.add(Expr::BitXor(ab, m1))?
    } else if op == b"zext.w" {
        // Zba (RV64): zext.w rd, rs1  ==>  rd = (rs1 << 32) >>u 32
        if pat.argc != 2 {
            return None;
        }
        let a = env.get_or_var(exprs, pat.args[1].slice())?;
        let c32 = exprs.int(32)?;
        let shl = exprs.add(Expr::Shl(a, c32))?;
        exprs.add(Expr::Shr(shl, c32))?
    } else {
        return None;
    };
    if !env.set(dst.slice(), val) {
        return None;
    }
    Some((dst, val))
}

fn parse_insn_pat(src: &[u8], pos: &mut usize) -> Option<InsnPat> {
    skip_ws(src, pos);
    if *pos >= src.len() || src[*pos] != b'(' {
        return None;
    }
    *pos += 1;
    let mut pat = InsnPat::empty();
    let op = read_token(src, pos)?;
    pat.op = Sym::from_slice(op);
    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return None;
        }
        if src[*pos] == b')' {
            *pos += 1;
            break;
        }
        let tok = read_token(src, pos)?;
        if pat.argc >= MAX_OPERANDS {
            return None;
        }
        pat.args[pat.argc] = Sym::from_slice(tok);
        pat.argc += 1;
    }
    Some(pat)
}
