// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Misleading-contract and pattern-variable constant-shadowing lints (`LNT-004`).
//!
//! - Reuses `W005` (`shadowed-var`) when a `match`/`case` pattern binding or contract
//!   binding shadows an in-scope constant (exact or case-insensitive match, e.g.,
//!   lowercase `limit` shadowing `LIMIT`).
//! - Reuses `W014` (`redundant-call` / misleading form) when a contract clause uses
//!   tautological (`:post [true]`, `:post [(= x x)]`), contradictory (`:pre [false]`),
//!   or misspelled contract keys (`:requires`, `:ensures`, `:assume`).

use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::access::Access;
use cap_common::system::system::System;

const MAX_CONSTS: usize = 64;
const MAX_FILE: usize = 131_072;
const MAX_FINDINGS: usize = 64;
const MAX_NAME: usize = 48;

#[derive(Clone, Copy)]
struct ConstName {
    bytes: [u8; MAX_NAME],
    len: usize,
}

#[derive(Clone, Copy)]
struct ContractFinding {
    code: [u8; 4],
    offset: usize,
    length: usize,
    detail: [u8; 160],
    detail_len: usize,
}

impl ConstName {
    fn empty() -> ConstName {
        ConstName {
            bytes: [0u8; MAX_NAME],
            len: 0,
        }
    }

    fn from_slice(s: &[u8]) -> ConstName {
        let mut out = ConstName::empty();
        let n = if s.len() > MAX_NAME { MAX_NAME } else { s.len() };
        out.bytes[..n].copy_from_slice(&s[..n]);
        out.len = n;
        out
    }

    fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl ContractFinding {
    fn empty() -> ContractFinding {
        ContractFinding {
            code: *b"W005",
            offset: 0,
            length: 1,
            detail: [0u8; 160],
            detail_len: 0,
        }
    }

    fn put(&mut self, s: &[u8]) {
        let mut i = 0;
        while i < s.len() && self.detail_len < self.detail.len() {
            self.detail[self.detail_len] = s[i];
            self.detail_len += 1;
            i += 1;
        }
    }
}

/// Run misleading-contract and pattern-variable constant-shadowing lints on a `.lisp` file (`LNT-004`).
pub fn check_file(
    system: &mut System,
    path: &[u8],
    codes: &Codes,
    reporter: &mut Reporter,
) -> i32 {
    let fd = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return 0,
    };
    let mut buf = [0u8; MAX_FILE];
    let mut len = 0usize;
    while len < buf.len() {
        match system.read(fd, &mut buf[len..]) {
            Ok(0) => break,
            Ok(n) => len += n,
            Err(_) => break,
        }
    }
    system.close(fd);
    let src = &buf[..len];

    // Pass 1: collect top-level `(def ^:const NAME ...)` / `(def NAME ...)` constants.
    let mut consts = [ConstName::empty(); MAX_CONSTS];
    let mut const_count = 0usize;
    let mut pos = 0usize;
    while pos < len {
        skip_ws(src, &mut pos);
        if pos >= len {
            break;
        }
        let fs = pos;
        let mut fe = pos;
        if skip_sexpr(src, &mut fe, 0).is_none() {
            break;
        }
        if src[fs] == b'(' {
            let mut p = fs + 1;
            if let Some(head) = read_tok(src, &mut p)
                && (head == b"def" || head == b"defconst")
            {
                skip_ws(src, &mut p);
                if p < fe && src[p] == b'^' {
                    p += 1;
                    let _ = skip_sexpr(src, &mut p, 0);
                }
                if let Some(cname) = read_tok(src, &mut p)
                    && const_count < MAX_CONSTS
                {
                    consts[const_count] = ConstName::from_slice(cname);
                    const_count += 1;
                }
            }
        }
        pos = fe;
    }

    // Pass 2: check `defn` contract maps and `match`/`case` arms for shadowing & misleading clauses.
    let mut findings = [ContractFinding::empty(); MAX_FINDINGS];
    let mut finding_count = 0usize;
    let mut pos = 0usize;
    while pos < len {
        skip_ws(src, &mut pos);
        if pos >= len {
            break;
        }
        let fs = pos;
        let mut fe = pos;
        if skip_sexpr(src, &mut fe, 0).is_none() {
            break;
        }
        if src[fs] == b'(' {
            let mut p = fs + 1;
            if let Some(head) = read_tok(src, &mut p)
                && head == b"defn"
            {
                let _fname = read_tok(src, &mut p);
                skip_ws(src, &mut p);
                if p < fe && src[p] == b'{' {
                    let ms = p;
                    if skip_sexpr(src, &mut p, 0).is_some() {
                        let me = p;
                        let mut mp = ms + 1;
                        while mp + 1 < me {
                            skip_ws(src, &mut mp);
                            if mp >= me || src[mp] == b'}' {
                                break;
                            }
                            let ks = mp;
                            let k = match read_tok(src, &mut mp) {
                                Some(k) => k,
                                None => break,
                            };
                            skip_ws(src, &mut mp);
                            let vs = mp;
                            if skip_sexpr(src, &mut mp, 0).is_none() {
                                break;
                            }
                            let ve = mp;
                            if k == b":pre" || k == b":post" {
                                check_contract_clauses(
                                    src,
                                    k,
                                    vs,
                                    ve,
                                    &consts,
                                    const_count,
                                    &mut findings,
                                    &mut finding_count,
                                );
                            } else if k == b":requires" || k == b":ensures" || k == b":assume" {
                                let mut f = ContractFinding::empty();
                                f.code = *b"W014";
                                f.offset = ks;
                                f.length = k.len();
                                f.put(b"misleading contract key `");
                                f.put(k);
                                f.put(b"`: use `:pre` / `:post` so cap-prove checks it");
                                push_finding(&mut findings, &mut finding_count, f);
                            }
                        }
                    }
                }
                // Skip params and return type, then scan body for `match`/`case` shadowing.
                let _ = skip_sexpr(src, &mut p, 0);
                let _ = skip_sexpr(src, &mut p, 0);
                scan_expr_matches(
                    src,
                    p,
                    fe - 1,
                    &consts,
                    const_count,
                    &mut findings,
                    &mut finding_count,
                    0,
                );
            }
        }
        pos = fe;
    }

    let mut i = 0;
    while i < finding_count {
        let f = findings[i];
        let at = pos_at(src, f.offset);
        if let Some(mut d) = Diagnostic::new(
            codes,
            Severity::Warning,
            &f.code,
            path,
            Span::new(0, at, f.length as u64),
        ) {
            d.detail(&f.detail[..f.detail_len]);
            reporter.report(system, &d, line_slice(src, f.offset));
        }
        i += 1;
    }
    0
}

fn ascii_lower(b: u8) -> u8 {
    if b.is_ascii_uppercase() { b + 32 } else { b }
}

#[allow(clippy::too_many_arguments)]
fn check_contract_clauses(
    src: &[u8],
    key: &[u8],
    vs: usize,
    ve: usize,
    consts: &[ConstName; MAX_CONSTS],
    const_count: usize,
    findings: &mut [ContractFinding; MAX_FINDINGS],
    finding_count: &mut usize,
) {
    // Check clauses inside `:pre [...]` / `:post [...]`
    if vs >= ve || src[vs] != b'[' {
        return;
    }
    let mut p = vs + 1;
    while p + 1 < ve {
        skip_ws(src, &mut p);
        if p >= ve || src[p] == b']' {
            break;
        }
        let cs = p;
        if skip_sexpr(src, &mut p, 0).is_none() {
            break;
        }
        let ce = p;
        let clause = &src[cs..ce];
        if key == b":post" && clause == b"true" {
            let mut f = ContractFinding::empty();
            f.code = *b"W014";
            f.offset = cs;
            f.length = ce - cs;
            f.put(b"misleading tautological `:post` clause `true` proves nothing");
            push_finding(findings, finding_count, f);
        } else if key == b":pre" && clause == b"false" {
            let mut f = ContractFinding::empty();
            f.code = *b"W014";
            f.offset = cs;
            f.length = ce - cs;
            f.put(b"misleading unsatisfiable `:pre` clause `false` makes contract vacuous");
            push_finding(findings, finding_count, f);
        } else if clause.len() >= 2 && clause[0] == b'(' {
            let mut cp = cs + 1;
            if let Some(op) = read_tok(src, &mut cp) {
                if (op == b"=" || op == b"eq" || op == b"==") && key == b":post" {
                    skip_ws(src, &mut cp);
                    let a1s = cp;
                    if skip_sexpr(src, &mut cp, 0).is_some() {
                        let a1e = cp;
                        skip_ws(src, &mut cp);
                        let a2s = cp;
                        if skip_sexpr(src, &mut cp, 0).is_some()
                            && src[a1s..a1e] == src[a2s..cp]
                        {
                            let mut f = ContractFinding::empty();
                            f.code = *b"W014";
                            f.offset = cs;
                            f.length = ce - cs;
                            f.put(b"misleading reflexive `:post` clause `(= x x)` is always true");
                            push_finding(findings, finding_count, f);
                        }
                    }
                } else if op == b"let" || op == b"forall" || op == b"exists" {
                    skip_ws(src, &mut cp);
                    if cp < ce && src[cp] == b'[' {
                        let bs = cp;
                        if skip_sexpr(src, &mut cp, 0).is_some() {
                            let mut bp = bs + 1;
                            while bp + 1 < cp {
                                skip_ws(src, &mut bp);
                                if bp >= cp || src[bp] == b']' {
                                    break;
                                }
                                let ts = bp;
                                if let Some(bname) = read_tok(src, &mut bp)
                                    && let Some(cname) =
                                        find_shadowed_const(consts, const_count, bname)
                                {
                                    let mut f = ContractFinding::empty();
                                    f.code = *b"W005";
                                    f.offset = ts;
                                    f.length = bname.len();
                                    f.put(b"contract binding `");
                                    f.put(bname);
                                    f.put(b"` shadows in-scope constant `");
                                    f.put(cname);
                                    f.put(b"`");
                                    push_finding(findings, finding_count, f);
                                }
                                let _ = skip_sexpr(src, &mut bp, 0);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn check_pattern_tokens(
    src: &[u8],
    pat_start: usize,
    pat_end: usize,
    consts: &[ConstName; MAX_CONSTS],
    const_count: usize,
    findings: &mut [ContractFinding; MAX_FINDINGS],
    finding_count: &mut usize,
) {
    let mut p = pat_start;
    while p < pat_end {
        skip_ws(src, &mut p);
        if p >= pat_end {
            break;
        }
        let b = src[p];
        if b == b'(' || b == b'[' || b == b'{' {
            // Inside constructor pattern `(Some x)` or vector `[x y]`, skip constructor head in `(`.
            let is_ctor = b == b'(';
            p += 1;
            if is_ctor {
                let _ = read_tok(src, &mut p);
            }
            continue;
        }
        if b == b')' || b == b']' || b == b'}' {
            p += 1;
            continue;
        }
        if b == b'"' {
            let _ = skip_sexpr(src, &mut p, 0);
            continue;
        }
        let ts = p;
        if let Some(tok) = read_tok(src, &mut p)
            && let Some(cname) = find_shadowed_const(consts, const_count, tok)
        {
            let mut f = ContractFinding::empty();
            f.code = *b"W005";
            f.offset = ts;
            f.length = tok.len();
            f.put(b"pattern binding `");
            f.put(tok);
            f.put(b"` shadows in-scope constant `");
            f.put(cname);
            f.put(b"`");
            push_finding(findings, finding_count, f);
        }
    }
}

fn eq_ignore_ascii_case(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if ascii_lower(a[i]) != ascii_lower(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

fn find_shadowed_const<'a>(
    consts: &'a [ConstName; MAX_CONSTS],
    count: usize,
    ident: &[u8],
) -> Option<&'a [u8]> {
    if !is_ident_binding(ident) {
        return None;
    }
    let mut i = 0;
    while i < count {
        if eq_ignore_ascii_case(consts[i].slice(), ident) {
            return Some(consts[i].slice());
        }
        i += 1;
    }
    None
}

fn is_delim(b: u8) -> bool {
    b == b' '
        || b == b'\t'
        || b == b'\r'
        || b == b'\n'
        || b == b','
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b';'
        || b == b'"'
}

fn is_ident_binding(tok: &[u8]) -> bool {
    !(tok.is_empty()
        || tok == b"_"
        || tok == b"true"
        || tok == b"false"
        || tok == b"nil"
        || tok[0] == b':'
        || tok[0].is_ascii_digit()
        || tok[0] == b'-')
}

fn line_slice(src: &[u8], offset: usize) -> &[u8] {
    let mut s = if offset < src.len() { offset } else { src.len() };
    while s > 0 && src[s - 1] != b'\n' {
        s -= 1;
    }
    let mut e = s;
    while e < src.len() && src[e] != b'\n' {
        e += 1;
    }
    &src[s..e]
}

fn pos_at(src: &[u8], offset: usize) -> Position {
    let mut p = Position::new();
    let lim = if offset < src.len() { offset } else { src.len() };
    let mut i = 0;
    while i < lim {
        p = p.next(src[i]);
        i += 1;
    }
    p
}

fn push_finding(out: &mut [ContractFinding; MAX_FINDINGS], count: &mut usize, f: ContractFinding) {
    if *count < MAX_FINDINGS {
        out[*count] = f;
        *count += 1;
    }
}

fn read_tok<'a>(src: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    skip_ws(src, pos);
    let start = *pos;
    while *pos < src.len() && !is_delim(src[*pos]) {
        *pos += 1;
    }
    if *pos == start {
        return None;
    }
    Some(&src[start..*pos])
}

#[allow(clippy::too_many_arguments)]
fn scan_expr_matches(
    src: &[u8],
    start: usize,
    end: usize,
    consts: &[ConstName; MAX_CONSTS],
    const_count: usize,
    findings: &mut [ContractFinding; MAX_FINDINGS],
    finding_count: &mut usize,
    depth: usize,
) {
    if depth >= 48 {
        return;
    }
    let mut pos = start;
    while pos < end {
        skip_ws(src, &mut pos);
        if pos >= end {
            break;
        }
        let fs = pos;
        let mut fe = pos;
        if skip_sexpr(src, &mut fe, 0).is_none() || fe > end {
            break;
        }
        if src[fs] == b'(' {
            let mut p = fs + 1;
            if let Some(head) = read_tok(src, &mut p) {
                if head == b"match" || head == b"case" {
                    // Skip scrutinee expression
                    let _ = skip_sexpr(src, &mut p, 0);
                    // Inspect each arm: either `[pat body]` or `pat body`
                    while p < fe {
                        skip_ws(src, &mut p);
                        if p >= fe || src[p] == b')' {
                            break;
                        }
                        if src[p] == b'[' {
                            let as_s = p;
                            if skip_sexpr(src, &mut p, 0).is_none() {
                                break;
                            }
                            let mut ap = as_s + 1;
                            skip_ws(src, &mut ap);
                            let pat_s = ap;
                            if skip_sexpr(src, &mut ap, 0).is_some() {
                                check_pattern_tokens(
                                    src,
                                    pat_s,
                                    ap,
                                    consts,
                                    const_count,
                                    findings,
                                    finding_count,
                                );
                                scan_expr_matches(
                                    src,
                                    ap,
                                    p - 1,
                                    consts,
                                    const_count,
                                    findings,
                                    finding_count,
                                    depth + 1,
                                );
                            }
                        } else {
                            let pat_s = p;
                            if skip_sexpr(src, &mut p, 0).is_none() {
                                break;
                            }
                            check_pattern_tokens(
                                src,
                                pat_s,
                                p,
                                consts,
                                const_count,
                                findings,
                                finding_count,
                            );
                            let body_s = p;
                            if skip_sexpr(src, &mut p, 0).is_some() {
                                scan_expr_matches(
                                    src,
                                    body_s,
                                    p,
                                    consts,
                                    const_count,
                                    findings,
                                    finding_count,
                                    depth + 1,
                                );
                            }
                        }
                    }
                    pos = fe;
                    continue;
                }
                scan_expr_matches(
                    src,
                    p,
                    fe - 1,
                    consts,
                    const_count,
                    findings,
                    finding_count,
                    depth + 1,
                );
            }
        }
        pos = fe;
    }
}

fn skip_sexpr(src: &[u8], pos: &mut usize, depth: usize) -> Option<()> {
    if depth >= 64 {
        return None;
    }
    skip_ws(src, pos);
    if *pos >= src.len() {
        return None;
    }
    let b = src[*pos];
    if b == b'(' || b == b'[' || b == b'{' {
        let close = match b {
            b'(' => b')',
            b'[' => b']',
            _ => b'}',
        };
        *pos += 1;
        loop {
            skip_ws(src, pos);
            if *pos >= src.len() {
                return None;
            }
            if src[*pos] == close {
                *pos += 1;
                return Some(());
            }
            skip_sexpr(src, pos, depth + 1)?;
        }
    } else if b == b'"' {
        *pos += 1;
        while *pos < src.len() {
            if src[*pos] == b'\\' && *pos + 1 < src.len() {
                *pos += 2;
            } else if src[*pos] == b'"' {
                *pos += 1;
                return Some(());
            } else {
                *pos += 1;
            }
        }
        None
    } else if b == b'^' {
        *pos += 1;
        skip_sexpr(src, pos, depth + 1)?;
        skip_sexpr(src, pos, depth + 1)
    } else {
        let s = *pos;
        while *pos < src.len() && !is_delim(src[*pos]) {
            *pos += 1;
        }
        if *pos == s { None } else { Some(()) }
    }
}

fn skip_ws(src: &[u8], pos: &mut usize) {
    while *pos < src.len() {
        let b = src[*pos];
        if b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == b',' {
            *pos += 1;
        } else if b == b';' {
            while *pos < src.len() && src[*pos] != b'\n' {
                *pos += 1;
            }
        } else {
            break;
        }
    }
}
