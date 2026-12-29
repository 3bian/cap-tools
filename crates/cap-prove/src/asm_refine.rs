// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Inline-assembly routine (`(asm-fn ...)` / `(defn {:asm true} ... (asm ...))`)
//! refinement verification against `tables/semantics/riscv.lisp`, emitting
//! `cap-kernel`-verified `(asm-refines ...)` certificates (`:axioms 0`, `PRV-008`).

use cap_common::system::system::System;
use cap_common_riscv::tables::set::Set;
use cap_kernel::check::{Context, MAX_HYPS, read_token};
use cap_kernel::expr::{Exprs, MAX_NAME, parse_i128, skip_sexpr, skip_ws, write_bytes};
use cap_kernel::rv64::{
    CodeBytes, Exploration, MAX_PARAMS, TargetIsa, check_asm_refines_form, explore_function_isa,
};

use crate::solver::{ProofBuf, prove};

const MAX_CERT: usize = 16_384;
const MAX_WORDS: usize = 64;

/// Scan source for `(defn NAME {:asm true, :pre [...], :spec EXPR} [params...] ret (asm [0x... ...]))`
/// or `(asm-fn NAME {:pre [...], :spec EXPR} [params...] [0x... ...])` and verify each against
/// `tables/semantics/riscv.lisp`, emitting `(asm-refines ...)` certificates checked by `cap-kernel`.
pub fn prove_asm_routines(
    system: &mut System,
    set: &Set,
    isa: TargetIsa,
    src: &[u8],
    only_prefix: &[u8],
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
        if head != b"asm-fn" && head != b"defn" {
            pos = form_end;
            continue;
        }
        let sym = match read_token(src, &mut p) {
            Some(s) => s,
            None => {
                pos = form_end;
                continue;
            }
        };
        if !only_prefix.is_empty() && !sym.starts_with(only_prefix) {
            pos = form_end;
            continue;
        }
        skip_ws(src, &mut p);
        if p >= form_end || src[p] != b'{' {
            pos = form_end;
            continue;
        }
        let map_start = p;
        if skip_sexpr(src, &mut p).is_none() {
            pos = form_end;
            continue;
        }
        let map_end = p;

        // Parse attribute map: require `:asm true` (for `defn`) or `head == b"asm-fn"`, plus `:spec`.
        let mut is_asm = head == b"asm-fn";
        let mut exprs = Exprs::new();
        let mut pre_hyps = [0u16; MAX_HYPS];
        let mut pre_count = 0usize;
        let mut spec_span: Option<(usize, usize)> = None;
        let mut pre_spans = [(0usize, 0usize); 16];
        let mut pre_span_count = 0usize;

        let mut mp = map_start + 1;
        while mp + 1 < map_end {
            skip_ws(src, &mut mp);
            if mp >= map_end || src[mp] == b'}' {
                break;
            }
            let key = match read_token(src, &mut mp) {
                Some(k) => k,
                None => break,
            };
            skip_ws(src, &mut mp);
            let vs = mp;
            if skip_sexpr(src, &mut mp).is_none() {
                break;
            }
            let ve = mp;
            if key == b":asm" && &src[vs..ve] == b"true" {
                is_asm = true;
            } else if key == b":spec" {
                spec_span = Some((vs, ve));
            } else if key == b":pre" && src[vs] == b'[' {
                let mut pp = vs + 1;
                while pp + 1 < ve && pre_span_count < 16 {
                    skip_ws(src, &mut pp);
                    if pp >= ve || src[pp] == b']' {
                        break;
                    }
                    let ps = pp;
                    if skip_sexpr(src, &mut pp).is_none() {
                        break;
                    }
                    pre_spans[pre_span_count] = (ps, pp);
                    pre_span_count += 1;
                }
            }
        }
        if !is_asm {
            pos = form_end;
            continue;
        }

        // Parse parameter vector `[x i64 y i64]` or `[x y]`
        let mut params = [0u16; MAX_PARAMS];
        let mut param_count = 0usize;
        skip_ws(src, &mut p);
        if p < form_end && src[p] == b'[' {
            let vs = p;
            if skip_sexpr(src, &mut p).is_some() {
                let ve = p;
                let mut vp = vs + 1;
                while vp + 1 < ve && param_count < MAX_PARAMS {
                    skip_ws(src, &mut vp);
                    if vp >= ve || src[vp] == b']' {
                        break;
                    }
                    if let Some(pn) = read_token(src, &mut vp)
                        && pn.len() <= MAX_NAME
                        && let Some(v) = exprs.var(pn)
                    {
                        params[param_count] = v;
                        param_count += 1;
                        // Skip optional type token if `defn`.
                        if head == b"defn" {
                            let _ = skip_sexpr(src, &mut vp);
                        }
                    } else {
                        break;
                    }
                }
            }
        }
        if head == b"defn" {
            // Skip return type.
            let _ = skip_sexpr(src, &mut p);
        }

        // Find `:code` words inside `(asm [0x... ...])` or `[0x... ...]`
        let mut words = [0u32; MAX_WORDS];
        let mut word_count = 0usize;
        skip_ws(src, &mut p);
        if p < form_end && src[p] == b'(' {
            let mut ap = p + 1;
            if let Some(ah) = read_token(src, &mut ap)
                && ah == b"asm"
            {
                p = ap;
            }
        }
        skip_ws(src, &mut p);
        if p < form_end && src[p] == b'[' {
            p += 1;
            while p < form_end && word_count < MAX_WORDS {
                skip_ws(src, &mut p);
                if p >= form_end || src[p] == b']' {
                    break;
                }
                if let Some(tok) = read_token(src, &mut p)
                    && let Some(v) = parse_i128(tok)
                    && (0..=u32::MAX as i128).contains(&v)
                {
                    words[word_count] = v as u32;
                    word_count += 1;
                } else {
                    break;
                }
            }
        }

        let mut ok = false;
        if let Some((ss, _se)) = spec_span
            && word_count > 0
        {
            let mut ok_parse = true;
            let mut pi = 0;
            while pi < pre_span_count && pre_count < MAX_HYPS {
                let mut pp = pre_spans[pi].0;
                match exprs.parse(src, &mut pp) {
                    Some(e) => {
                        pre_hyps[pre_count] = e;
                        pre_count += 1;
                    }
                    None => {
                        ok_parse = false;
                        break;
                    }
                }
                pi += 1;
            }
            let mut sp_pos = ss;
            let spec_opt = if ok_parse {
                exprs.parse(src, &mut sp_pos)
            } else {
                None
            };
            if let Some(spec_expr) = spec_opt {
                let mut code = CodeBytes::new();
                let mut wi = 0;
                while wi < word_count {
                    let w = words[wi];
                    let width = if (w & 0x3) != 0x3 && w <= u16::MAX as u32 {
                        2
                    } else {
                        4
                    };
                    if code.len + width <= code.bytes.len() {
                        code.bytes[code.len] = (w & 0xff) as u8;
                        code.bytes[code.len + 1] = ((w >> 8) & 0xff) as u8;
                        if width == 4 {
                            code.bytes[code.len + 2] = ((w >> 16) & 0xff) as u8;
                            code.bytes[code.len + 3] = ((w >> 24) & 0xff) as u8;
                        }
                        code.len += width;
                    }
                    wi += 1;
                }
                let mut exp = Exploration::new();
                if explore_function_isa(
                    set,
                    isa,
                    &code.bytes[..code.len],
                    &mut exprs,
                    &params[..param_count],
                    &[],
                    &pre_hyps[..pre_count],
                    spec_expr,
                    &mut exp,
                )
                .is_ok()
                {
                    let isa_name: &[u8] = match isa {
                        TargetIsa::Rv64Imc => b"rv64imc",
                        TargetIsa::Rv64Imcy => b"rv64imcy",
                        TargetIsa::Cheriot => b"cheriot",
                    };
                    let mut cert = [0u8; MAX_CERT];
                    let mut cpos = 0usize;
                    let mut built = write_bytes(b"(asm-refines :isa ", &mut cert, &mut cpos)
                        && write_bytes(isa_name, &mut cert, &mut cpos)
                        && write_bytes(b" :symbol ", &mut cert, &mut cpos)
                        && write_bytes(sym, &mut cert, &mut cpos)
                        && write_bytes(b" :code [", &mut cert, &mut cpos);
                    let mut wi2 = 0;
                    while wi2 < word_count && built {
                        if wi2 > 0 {
                            built = write_bytes(b" ", &mut cert, &mut cpos);
                        }
                        built = built && hex_u32(words[wi2], &mut cert, &mut cpos);
                        wi2 += 1;
                    }
                    built = built && write_bytes(b"] :params [", &mut cert, &mut cpos);
                    let mut k = 0;
                    while k < param_count && built {
                        if k > 0 {
                            built = write_bytes(b" ", &mut cert, &mut cpos);
                        }
                        built = built && exprs.format(params[k], &mut cert, &mut cpos);
                        k += 1;
                    }
                    built = built && write_bytes(b"] :pre [", &mut cert, &mut cpos);
                    let mut h = 0;
                    while h < pre_count && built {
                        if h > 0 {
                            built = write_bytes(b" ", &mut cert, &mut cpos);
                        }
                        built = built && exprs.format(pre_hyps[h], &mut cert, &mut cpos);
                        h += 1;
                    }
                    built = built
                        && write_bytes(b"] :spec ", &mut cert, &mut cpos)
                        && exprs.format(spec_expr, &mut cert, &mut cpos)
                        && write_bytes(b" :proofs [", &mut cert, &mut cpos);

                    let mut pbuf = ProofBuf::new();
                    let mut oi = 0;
                    while oi < exp.count && built {
                        let ob = exp.obligations[oi];
                        if !prove(&mut exprs, &ob.hyps[..ob.hyp_count], ob.goal, &mut pbuf) {
                            built = false;
                            break;
                        }
                        if oi > 0 {
                            built = write_bytes(b" ", &mut cert, &mut cpos);
                        }
                        built = built && write_bytes(pbuf.slice(), &mut cert, &mut cpos);
                        oi += 1;
                    }
                    built = built && write_bytes(b"])\n", &mut cert, &mut cpos);
                    if built {
                        let mut kpos = 12usize; // right after `(asm-refines`
                        let mut kctx = Context::new();
                        if check_asm_refines_form(system, set, &mut kctx, &cert[..cpos], &mut kpos)
                            .is_ok()
                            && kctx.axioms_used == 0
                        {
                            ok = true;
                            let _ = write_bytes(&cert[..cpos], emit_buf, emit_len);
                        }
                    }
                }
            }
        }

        if ok {
            proved += 1;
        } else {
            failed += 1;
        }
        pos = form_end;
    }
    (proved, failed)
}

fn hex_u32(val: u32, out: &mut [u8], pos: &mut usize) -> bool {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    if !write_bytes(b"0x", out, pos) {
        return false;
    }
    let mut shift = 28i32;
    while shift >= 0 {
        let nib = ((val >> shift) & 0xf) as usize;
        if !write_bytes(&HEX[nib..nib + 1], out, pos) {
            return false;
        }
        shift -= 4;
    }
    true
}
