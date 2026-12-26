// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_kernel::check::MAX_HYPS;
use cap_kernel::expr::{
    CmpOp, Expr, Exprs, MAX_NAME, NO_EXPR, parse_i128, skip_sexpr, skip_ws, write_bytes, write_i128,
};

pub const MAX_FUNCS: usize = 32;
pub const MAX_PARAMS: usize = 8;
pub const MAX_VCS: usize = 64;
pub const MAX_UNSAFE_SPANS: usize = 32;
pub const MAX_TRAP_SPANS: usize = 32;
pub const MAX_LOCALS: usize = 32;
pub const MAX_PRE_POST: usize = 16;
pub const MAX_LOOP_VARS: usize = 8;

#[derive(Clone, Copy)]
pub struct LoopInfo {
    pub active: bool,
    pub vars: [u16; MAX_LOOP_VARS],
    pub inits: [u16; MAX_LOOP_VARS],
    pub nexts: [u16; MAX_LOOP_VARS],
    pub var_count: usize,
    pub cond: u16,
    pub inv: u16,
    pub pre_hyps: [u16; MAX_HYPS],
    pub pre_hyp_count: usize,
}

impl LoopInfo {
    pub fn empty() -> LoopInfo {
        LoopInfo {
            active: false,
            vars: [0u16; MAX_LOOP_VARS],
            inits: [0u16; MAX_LOOP_VARS],
            nexts: [0u16; MAX_LOOP_VARS],
            var_count: 0,
            cond: NO_EXPR,
            inv: NO_EXPR,
            pre_hyps: [0u16; MAX_HYPS],
            pre_hyp_count: 0,
        }
    }
}

pub const EFF_MEM: u8 = 1;
pub const EFF_IO: u8 = 2;
pub const EFF_MMIO: u8 = 4;
pub const EFF_CSR: u8 = 8;
pub const EFF_UNSAFE: u8 = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VcKind {
    Postcondition,
    NoTrap,
    Termination,
    Bounds,
    Invariant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrapOp {
    Add,
    Sub,
    Mul,
}

impl TrapOp {
    pub fn wrap_name(self) -> &'static [u8] {
        match self {
            TrapOp::Add => b"add.wrap",
            TrapOp::Sub => b"sub.wrap",
            TrapOp::Mul => b"mul.wrap",
        }
    }
}

#[derive(Clone, Copy)]
pub struct TrapSpan {
    pub head_start: usize,
    pub head_end: usize,
    pub op: TrapOp,
    pub vc_count: usize,
    pub proved_count: usize,
}

impl TrapSpan {
    pub fn empty() -> TrapSpan {
        TrapSpan {
            head_start: 0,
            head_end: 0,
            op: TrapOp::Add,
            vc_count: 0,
            proved_count: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Vc {
    pub name: [u8; 96],
    pub name_len: usize,
    pub kind: VcKind,
    pub hyps: [u16; MAX_HYPS],
    pub hyp_count: usize,
    pub goal: u16,
    pub unsafe_site: i16,
    pub trap_site: i16,
    pub use_loop_induct: bool,
}

impl Vc {
    pub fn empty() -> Vc {
        Vc {
            name: [0u8; 96],
            name_len: 0,
            kind: VcKind::Postcondition,
            hyps: [0u16; MAX_HYPS],
            hyp_count: 0,
            goal: NO_EXPR,
            unsafe_site: -1,
            trap_site: -1,
            use_loop_induct: false,
        }
    }

    pub fn name_slice(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}

#[derive(Clone, Copy)]
pub struct UnsafeSpan {
    pub outer_start: usize,
    pub outer_end: usize,
    pub inner_start: usize,
    pub inner_end: usize,
    pub vc_count: usize,
    pub proved_count: usize,
}

impl UnsafeSpan {
    pub fn empty() -> UnsafeSpan {
        UnsafeSpan {
            outer_start: 0,
            outer_end: 0,
            inner_start: 0,
            inner_end: 0,
            vc_count: 0,
            proved_count: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Param {
    pub name: [u8; MAX_NAME],
    pub name_len: usize,
    pub var_expr: u16,
    pub bounds: Option<(i128, i128)>,
    pub array_len: Option<i128>,
}

impl Param {
    pub fn empty() -> Param {
        Param {
            name: [0u8; MAX_NAME],
            name_len: 0,
            var_expr: NO_EXPR,
            bounds: None,
            array_len: None,
        }
    }

    pub fn name_slice(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}

#[derive(Clone, Copy)]
struct LocalBind {
    name: [u8; MAX_NAME],
    name_len: usize,
    expr: u16,
    array_len: Option<i128>,
}

impl LocalBind {
    fn empty() -> LocalBind {
        LocalBind {
            name: [0u8; MAX_NAME],
            name_len: 0,
            expr: NO_EXPR,
            array_len: None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct DefnSpan {
    pub start: usize,
    pub end: usize,
    pub name: [u8; MAX_NAME],
    pub name_len: usize,
    pub has_contracts: bool,
    pub has_unproven_verdict: bool,
    pub verdict_start: usize,
    pub verdict_end: usize,
}

impl DefnSpan {
    pub fn empty() -> DefnSpan {
        DefnSpan {
            start: 0,
            end: 0,
            name: [0u8; MAX_NAME],
            name_len: 0,
            has_contracts: false,
            has_unproven_verdict: false,
            verdict_start: 0,
            verdict_end: 0,
        }
    }

    pub fn name_slice(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}

pub struct FuncAnalysis {
    pub name: [u8; MAX_NAME],
    pub name_len: usize,
    pub exprs: Exprs,
    pub params: [Param; MAX_PARAMS],
    pub param_count: usize,
    pub ret_bounds: Option<(i128, i128)>,
    pub total: bool,
    pub has_contracts: bool,
    pub missing_decreases: bool,
    pub malformed_contract: bool,
    pub effect_violation: bool,
    pub has_effects_decl: bool,
    pub allowed_effects: u8,
    pub observed_effects: u8,
    pub is_recursive: bool,
    pub pre_hyps: [u16; MAX_HYPS],
    pub pre_hyp_count: usize,
    pub spec_expr: u16,
    pub vcs: [Vc; MAX_VCS],
    pub vc_count: usize,
    pub unsafe_spans: [UnsafeSpan; MAX_UNSAFE_SPANS],
    pub unsafe_count: usize,
    pub trap_spans: [TrapSpan; MAX_TRAP_SPANS],
    pub trap_count: usize,
    pub loop_info: LoopInfo,
}

impl FuncAnalysis {
    pub fn new() -> FuncAnalysis {
        FuncAnalysis {
            name: [0u8; MAX_NAME],
            name_len: 0,
            exprs: Exprs::new(),
            params: [Param::empty(); MAX_PARAMS],
            param_count: 0,
            ret_bounds: None,
            total: false,
            has_contracts: false,
            missing_decreases: false,
            malformed_contract: false,
            effect_violation: false,
            has_effects_decl: false,
            allowed_effects: 0,
            observed_effects: 0,
            is_recursive: false,
            pre_hyps: [0u16; MAX_HYPS],
            pre_hyp_count: 0,
            spec_expr: NO_EXPR,
            vcs: [Vc::empty(); MAX_VCS],
            vc_count: 0,
            unsafe_spans: [UnsafeSpan::empty(); MAX_UNSAFE_SPANS],
            unsafe_count: 0,
            trap_spans: [TrapSpan::empty(); MAX_TRAP_SPANS],
            trap_count: 0,
            loop_info: LoopInfo::empty(),
        }
    }

    pub fn name_slice(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}

pub fn scan_defns(src: &[u8], out: &mut [DefnSpan; MAX_FUNCS]) -> usize {
    let mut count = 0usize;
    let mut pos = 0usize;
    loop {
        skip_ws(src, &mut pos);
        if pos >= src.len() {
            break;
        }
        let form_start = pos;
        if src[pos] != b'(' {
            if skip_sexpr(src, &mut pos).is_none() {
                break;
            }
            continue;
        }
        let mut p = pos + 1;
        let head = match read_sym(src, &mut p) {
            Some(h) => h,
            None => {
                if skip_sexpr(src, &mut pos).is_none() {
                    break;
                }
                continue;
            }
        };
        if skip_sexpr(src, &mut pos).is_none() {
            break;
        }
        let form_end = pos;
        if head == b"defn" && count < MAX_FUNCS {
            let mut span = DefnSpan::empty();
            span.start = form_start;
            span.end = form_end;
            if let Some(nm) = read_sym(src, &mut p) {
                let take = if nm.len() > MAX_NAME {
                    MAX_NAME
                } else {
                    nm.len()
                };
                let mut i = 0;
                while i < take {
                    span.name[i] = nm[i];
                    i += 1;
                }
                span.name_len = take;
            }
            skip_ws(src, &mut p);
            if p < form_end && src[p] == b'{' {
                inspect_attr_map(src, p, form_end, &mut span);
            }
            out[count] = span;
            count += 1;
        }
    }
    count
}

fn inspect_attr_map(src: &[u8], start: usize, limit: usize, span: &mut DefnSpan) {
    let mut p = start + 1;
    while p < limit {
        skip_ws(src, &mut p);
        if p >= limit || src[p] == b'}' {
            break;
        }
        let key = match read_sym(src, &mut p) {
            Some(k) => k,
            None => break,
        };
        skip_ws(src, &mut p);
        let val_start = p;
        if skip_sexpr(src, &mut p).is_none() {
            break;
        }
        let val_end = p;
        if key == b":pre"
            || key == b":post"
            || key == b":total"
            || key == b":decreases"
            || key == b":invariant"
            || key == b":effects"
        {
            span.has_contracts = true;
        }
        if key == b":verdict" && &src[val_start..val_end] == b":unproven" {
            span.has_unproven_verdict = true;
            span.verdict_start = val_start;
            span.verdict_end = val_end;
        }
    }
}

pub fn analyze_defn(src: &[u8], span: &DefnSpan, out: &mut FuncAnalysis) -> bool {
    *out = FuncAnalysis::new();
    let mut i = 0;
    while i < span.name_len {
        out.name[i] = span.name[i];
        i += 1;
    }
    out.name_len = span.name_len;

    let mut pos = span.start;
    skip_ws(src, &mut pos);
    if pos >= span.end || src[pos] != b'(' {
        return false;
    }
    pos += 1;
    let head = match read_sym(src, &mut pos) {
        Some(h) => h,
        None => return false,
    };
    if head != b"defn" {
        return false;
    }
    let _fname = match read_sym(src, &mut pos) {
        Some(n) => n,
        None => return false,
    };

    let mut pre_spans = [(0usize, 0usize); MAX_PRE_POST];
    let mut pre_count = 0usize;
    let mut post_spans = [(0usize, 0usize); MAX_PRE_POST];
    let mut post_count = 0usize;
    let mut inv_spans = [(0usize, 0usize); MAX_PRE_POST];
    let mut inv_count = 0usize;
    let mut loop_inv_span: Option<(usize, usize)> = None;
    let mut dec_span: Option<(usize, usize)> = None;

    skip_ws(src, &mut pos);
    if pos < span.end && src[pos] == b'{' {
        pos += 1;
        while pos < span.end {
            skip_ws(src, &mut pos);
            if pos >= span.end {
                out.malformed_contract = true;
                return false;
            }
            if src[pos] == b'}' {
                pos += 1;
                break;
            }
            let key = match read_sym(src, &mut pos) {
                Some(k) => k,
                None => {
                    out.malformed_contract = true;
                    return false;
                }
            };
            skip_ws(src, &mut pos);
            if key == b":total" {
                let v = match read_sym(src, &mut pos) {
                    Some(t) => t,
                    None => {
                        out.malformed_contract = true;
                        return false;
                    }
                };
                if v == b"true" {
                    out.total = true;
                    out.has_contracts = true;
                }
            } else if key == b":decreases" {
                let vs = pos;
                if skip_sexpr(src, &mut pos).is_none() {
                    out.malformed_contract = true;
                    return false;
                }
                dec_span = Some((vs, pos));
                out.has_contracts = true;
            } else if key == b":loop-invariant" {
                let vs = pos;
                if skip_sexpr(src, &mut pos).is_none() {
                    out.malformed_contract = true;
                    return false;
                }
                loop_inv_span = Some((vs, pos));
                out.has_contracts = true;
            } else if key == b":effects" {
                out.has_contracts = true;
                out.has_effects_decl = true;
                if pos < span.end && src[pos] == b'[' {
                    pos += 1;
                    loop {
                        skip_ws(src, &mut pos);
                        if pos >= span.end {
                            out.malformed_contract = true;
                            return false;
                        }
                        if src[pos] == b']' {
                            pos += 1;
                            break;
                        }
                        let eff = match read_sym(src, &mut pos) {
                            Some(e) => e,
                            None => {
                                out.malformed_contract = true;
                                return false;
                            }
                        };
                        match parse_effect_bit(eff) {
                            Some(bits) => out.allowed_effects |= bits,
                            None => {
                                out.malformed_contract = true;
                                return false;
                            }
                        }
                    }
                } else {
                    let eff = match read_sym(src, &mut pos) {
                        Some(e) => e,
                        None => {
                            out.malformed_contract = true;
                            return false;
                        }
                    };
                    match parse_effect_bit(eff) {
                        Some(bits) => out.allowed_effects |= bits,
                        None => {
                            out.malformed_contract = true;
                            return false;
                        }
                    }
                }
            } else if key == b":pre" || key == b":post" || key == b":invariant" {
                let is_pre = key == b":pre";
                let is_inv = key == b":invariant";
                out.has_contracts = true;
                if pos < span.end && src[pos] == b'[' {
                    pos += 1;
                    loop {
                        skip_ws(src, &mut pos);
                        if pos >= span.end {
                            out.malformed_contract = true;
                            return false;
                        }
                        if src[pos] == b']' {
                            pos += 1;
                            break;
                        }
                        let es = pos;
                        if skip_sexpr(src, &mut pos).is_none() {
                            out.malformed_contract = true;
                            return false;
                        }
                        let ee = pos;
                        if is_pre && pre_count < MAX_PRE_POST {
                            pre_spans[pre_count] = (es, ee);
                            pre_count += 1;
                        } else if is_inv && inv_count < MAX_PRE_POST {
                            inv_spans[inv_count] = (es, ee);
                            inv_count += 1;
                        } else if !is_pre && !is_inv && post_count < MAX_PRE_POST {
                            post_spans[post_count] = (es, ee);
                            post_count += 1;
                        }
                    }
                } else {
                    let es = pos;
                    if skip_sexpr(src, &mut pos).is_none() {
                        out.malformed_contract = true;
                        return false;
                    }
                    let ee = pos;
                    if is_pre && pre_count < MAX_PRE_POST {
                        pre_spans[pre_count] = (es, ee);
                        pre_count += 1;
                    } else if is_inv && inv_count < MAX_PRE_POST {
                        inv_spans[inv_count] = (es, ee);
                        inv_count += 1;
                    } else if !is_pre && !is_inv && post_count < MAX_PRE_POST {
                        post_spans[post_count] = (es, ee);
                        post_count += 1;
                    }
                }
            } else if skip_sexpr(src, &mut pos).is_none() {
                return false;
            }
        }
    }

    skip_ws(src, &mut pos);
    if pos >= span.end || src[pos] != b'[' {
        return false;
    }
    pos += 1;
    loop {
        skip_ws(src, &mut pos);
        if pos >= span.end {
            return false;
        }
        if src[pos] == b']' {
            pos += 1;
            break;
        }
        if src[pos] == b'^' {
            pos += 1;
            if skip_sexpr(src, &mut pos).is_none() {
                return false;
            }
            skip_ws(src, &mut pos);
        }
        let pname = match read_sym(src, &mut pos) {
            Some(n) => n,
            None => return false,
        };
        skip_ws(src, &mut pos);
        let tstart = pos;
        if skip_sexpr(src, &mut pos).is_none() {
            return false;
        }
        let tend = pos;
        if out.param_count < MAX_PARAMS {
            let mut prm = Param::empty();
            let take = if pname.len() > MAX_NAME {
                MAX_NAME
            } else {
                pname.len()
            };
            let mut k = 0;
            while k < take {
                prm.name[k] = pname[k];
                k += 1;
            }
            prm.name_len = take;
            prm.var_expr = match out.exprs.var(&prm.name[..take]) {
                Some(v) => v,
                None => return false,
            };
            let ty_bytes = &src[tstart..tend];
            prm.bounds = int_type_bounds(ty_bytes);
            prm.array_len = array_type_len(ty_bytes);
            out.params[out.param_count] = prm;
            out.param_count += 1;
        }
    }

    skip_ws(src, &mut pos);
    let rstart = pos;
    if skip_sexpr(src, &mut pos).is_none() {
        return false;
    }
    out.ret_bounds = int_type_bounds(&src[rstart..pos]);

    let mut p = 0;
    while p < out.param_count {
        if let Some((lo, hi)) = out.params[p].bounds {
            let v = out.params[p].var_expr;
            if let (Some(lc), Some(hc)) = (out.exprs.int(lo), out.exprs.int(hi)) {
                if let Some(ge) = out.exprs.add(Expr::Cmp(CmpOp::Ge, v, lc))
                    && out.pre_hyp_count < MAX_HYPS
                {
                    out.pre_hyps[out.pre_hyp_count] = ge;
                    out.pre_hyp_count += 1;
                }
                if let Some(le) = out.exprs.add(Expr::Cmp(CmpOp::Le, v, hc))
                    && out.pre_hyp_count < MAX_HYPS
                {
                    out.pre_hyps[out.pre_hyp_count] = le;
                    out.pre_hyp_count += 1;
                }
            }
        }
        p += 1;
    }

    let mut pr = 0;
    while pr < pre_count {
        let (s, e) = pre_spans[pr];
        let mut ep = 0usize;
        match out.exprs.parse(&src[s..e], &mut ep) {
            Some(expr_id) => {
                if out.pre_hyp_count < MAX_HYPS {
                    out.pre_hyps[out.pre_hyp_count] = expr_id;
                    out.pre_hyp_count += 1;
                }
            }
            None => {
                out.malformed_contract = true;
                return false;
            }
        }
        pr += 1;
    }

    let mut iv = 0;
    while iv < inv_count {
        let (s, e) = inv_spans[iv];
        let mut ep = 0usize;
        match out.exprs.parse(&src[s..e], &mut ep) {
            Some(expr_id) => {
                if out.pre_hyp_count < MAX_HYPS {
                    out.pre_hyps[out.pre_hyp_count] = expr_id;
                    out.pre_hyp_count += 1;
                }
            }
            None => {
                out.malformed_contract = true;
                return false;
            }
        }
        iv += 1;
    }

    let dec_expr = match dec_span {
        Some((s, e)) => {
            let mut ep = 0usize;
            match out.exprs.parse(&src[s..e], &mut ep) {
                Some(id) => Some(id),
                None => {
                    out.malformed_contract = true;
                    return false;
                }
            }
        }
        None => None,
    };

    if let Some(m) = dec_expr
        && let Some(zero) = out.exprs.int(0)
        && let Some(ge0) = out.exprs.add(Expr::Cmp(CmpOp::Ge, m, zero))
    {
        push_vc(
            out,
            VcKind::Termination,
            b"decreases.nonneg",
            &out.pre_hyps.clone(),
            out.pre_hyp_count,
            ge0,
            -1,
            -1,
        );
    }

    let mut walker = BodyWalker {
        limit: span.end,
        out,
        dec_expr,
        defn_loop_inv: loop_inv_span,
        locals: [LocalBind::empty(); MAX_LOCALS],
        local_count: 0,
        path_hyps: [0u16; MAX_HYPS],
        path_hyp_count: 0,
        current_unsafe: -1,
        unsafe_align: 0,
    };
    let mut h = 0;
    while h < walker.out.pre_hyp_count {
        walker.path_hyps[h] = walker.out.pre_hyps[h];
        h += 1;
    }
    walker.path_hyp_count = walker.out.pre_hyp_count;

    let mut body_val = NO_EXPR;
    loop {
        skip_ws(src, &mut pos);
        if pos >= span.end || src[pos] == b')' {
            break;
        }
        if let Some(v) = walker.walk_expr(src, &mut pos) {
            body_val = v;
        }
    }

    let final_spec = body_val;
    walker.out.spec_expr = final_spec;

    if walker.out.total && walker.out.is_recursive && dec_expr.is_none() {
        walker.out.missing_decreases = true;
    }
    if walker.out.has_effects_decl
        && (walker.out.observed_effects & !walker.out.allowed_effects) != 0
    {
        walker.out.effect_violation = true;
    }

    if post_count > 0 || inv_count > 0 {
        let res_var = match out.exprs.var(b"result") {
            Some(v) => v,
            None => return false,
        };
        let res_var_id = match out.exprs.get(res_var) {
            Some(Expr::Var(id)) => id,
            _ => return false,
        };
        let use_loop = out.loop_info.active && final_spec != NO_EXPR;
        let eq_res = if final_spec != NO_EXPR {
            match out.exprs.add(Expr::Cmp(CmpOp::Eq, res_var, final_spec)) {
                Some(e) => Some(e),
                None => return false,
            }
        } else {
            None
        };
        let mut hyps = [0u16; MAX_HYPS];
        let mut hc = 0usize;
        if use_loop {
            while hc < out.loop_info.pre_hyp_count {
                hyps[hc] = out.loop_info.pre_hyps[hc];
                hc += 1;
            }
        } else {
            while hc < out.pre_hyp_count {
                hyps[hc] = out.pre_hyps[hc];
                hc += 1;
            }
            if let Some(eq) = eq_res
                && hc < MAX_HYPS
            {
                hyps[hc] = eq;
                hc += 1;
            }
        }
        let mut k = 0;
        while k < post_count {
            let (s, e) = post_spans[k];
            let mut ep = 0usize;
            match out.exprs.parse(&src[s..e], &mut ep) {
                Some(raw_goal) => {
                    let goal = if use_loop {
                        match out.exprs.subst_var(raw_goal, res_var_id, final_spec) {
                            Some(g) => g,
                            None => raw_goal,
                        }
                    } else {
                        raw_goal
                    };
                    let mut tag = [0u8; 32];
                    let mut tpos = 0usize;
                    let _ = write_bytes(b"post.", &mut tag, &mut tpos);
                    let _ = write_i128(k as i128, &mut tag, &mut tpos);
                    push_vc(
                        out,
                        VcKind::Postcondition,
                        &tag[..tpos],
                        &hyps,
                        hc,
                        goal,
                        -1,
                        -1,
                    );
                    if use_loop && out.vc_count > 0 {
                        out.vcs[out.vc_count - 1].use_loop_induct = true;
                    }
                }
                None => {
                    out.malformed_contract = true;
                    return false;
                }
            }
            k += 1;
        }
        let mut iv2 = 0;
        while iv2 < inv_count {
            let (s, e) = inv_spans[iv2];
            let mut ep = 0usize;
            if let Some(raw_goal) = out.exprs.parse(&src[s..e], &mut ep) {
                let goal = if use_loop {
                    match out.exprs.subst_var(raw_goal, res_var_id, final_spec) {
                        Some(g) => g,
                        None => raw_goal,
                    }
                } else {
                    raw_goal
                };
                let mut tag = [0u8; 32];
                let mut tpos = 0usize;
                let _ = write_bytes(b"inv.", &mut tag, &mut tpos);
                let _ = write_i128(iv2 as i128, &mut tag, &mut tpos);
                push_vc(
                    out,
                    VcKind::Invariant,
                    &tag[..tpos],
                    &hyps,
                    hc,
                    goal,
                    -1,
                    -1,
                );
                if use_loop && out.vc_count > 0 {
                    out.vcs[out.vc_count - 1].use_loop_induct = true;
                }
            }
            iv2 += 1;
        }
    }

    true
}

struct BodyWalker<'a> {
    limit: usize,
    out: &'a mut FuncAnalysis,
    dec_expr: Option<u16>,
    defn_loop_inv: Option<(usize, usize)>,
    locals: [LocalBind; MAX_LOCALS],
    local_count: usize,
    path_hyps: [u16; MAX_HYPS],
    path_hyp_count: usize,
    current_unsafe: i16,
    unsafe_align: i128,
}

impl<'a> BodyWalker<'a> {
    fn lookup_var(&mut self, name: &[u8]) -> Option<u16> {
        let mut i = self.local_count;
        while i > 0 {
            i -= 1;
            if &self.locals[i].name[..self.locals[i].name_len] == name {
                return Some(self.locals[i].expr);
            }
        }
        let mut p = 0;
        while p < self.out.param_count {
            if self.out.params[p].name_slice() == name {
                return Some(self.out.params[p].var_expr);
            }
            p += 1;
        }
        self.out.exprs.var(name)
    }

    fn lookup_array_len(&self, name: &[u8]) -> Option<i128> {
        let mut i = self.local_count;
        while i > 0 {
            i -= 1;
            if &self.locals[i].name[..self.locals[i].name_len] == name {
                return self.locals[i].array_len;
            }
        }
        let mut p = 0;
        while p < self.out.param_count {
            if self.out.params[p].name_slice() == name {
                return self.out.params[p].array_len;
            }
            p += 1;
        }
        None
    }

    fn walk_expr(&mut self, src: &[u8], pos: &mut usize) -> Option<u16> {
        skip_ws(src, pos);
        if *pos >= self.limit {
            return None;
        }
        let start = *pos;
        if src[*pos] != b'(' {
            let tok = read_sym(src, pos)?;
            if tok == b"true" {
                return self.out.exprs.bool_lit(true);
            }
            if tok == b"false" {
                return self.out.exprs.bool_lit(false);
            }
            if let Some(n) = parse_i128(tok) {
                return self.out.exprs.int(n);
            }
            return self.lookup_var(tok);
        }

        let mut end = start;
        skip_sexpr(src, &mut end)?;
        *pos = start + 1;
        skip_ws(src, pos);
        let head_start = *pos;
        let head = read_sym(src, pos)?;
        let head_end = *pos;

        if head == b"set!" || head == b"cap-alloc" || head == b"cap-free" {
            self.out.observed_effects |= EFF_MEM;
        } else if head == b"vreset!" || head.starts_with(b"mmio") {
            self.out.observed_effects |= EFF_MMIO;
        } else if head.starts_with(b"csr") {
            self.out.observed_effects |= EFF_CSR;
        } else if head == b"asm" {
            self.out.observed_effects |= EFF_MMIO | EFF_CSR;
        } else if head == b"ecall"
            || head.starts_with(b"rust/System.")
            || head.starts_with(b"__cap_")
        {
            self.out.observed_effects |= EFF_IO;
        } else if head == b"unsafe" {
            self.out.observed_effects |= EFF_UNSAFE;
        }

        if head == b"loc" {
            *pos = end;
            return None;
        }

        if head == b"return" {
            let v = self.walk_expr(src, pos);
            *pos = end;
            return v;
        }

        if head == b"the" || head == b"cast" {
            skip_ws(src, pos);
            let _ = skip_sexpr(src, pos);
            let v = self.walk_expr(src, pos);
            *pos = end;
            return v;
        }

        if head == b"begin" || head == b"do" {
            let mut last = None;
            while *pos < end - 1 {
                skip_ws(src, pos);
                if *pos >= end - 1 || src[*pos] == b')' {
                    break;
                }
                if let Some(v) = self.walk_expr(src, pos) {
                    last = Some(v);
                }
            }
            *pos = end;
            return last;
        }

        if head == b"unsafe" {
            return self.walk_unsafe(src, pos, start, end);
        }

        if head == b"set!" {
            return self.walk_set(src, pos, end);
        }

        if head == b"while" {
            return self.walk_while(src, pos, end);
        }

        if head == b"deref"
            || head == b"deref-aligned"
            || head == b"subslice"
            || head == b"copy-bytes"
        {
            return self.walk_memory_op(head, src, pos, end);
        }

        if head == b"and.bits"
            || head == b"band"
            || head == b"bitand"
            || head == b"or.bits"
            || head == b"bor"
            || head == b"bitor"
            || head == b"xor"
            || head == b"bxor"
            || head == b"bitxor"
            || head == b"shl"
            || head == b"shl.mask"
            || head == b"shl.trap"
            || head == b"shl.wrap"
            || head == b"shr"
            || head == b"shr.mask"
            || head == b"shr.trap"
            || head == b"shr.wrap"
            || head == b"shr.u"
        {
            return self.walk_bitwise(head, src, pos, end);
        }

        if head == b"let" {
            let saved_locals = self.local_count;
            skip_ws(src, pos);
            if *pos < end && src[*pos] == b'[' {
                *pos += 1;
                while *pos < end {
                    skip_ws(src, pos);
                    if *pos >= end || src[*pos] == b']' {
                        if *pos < end {
                            *pos += 1;
                        }
                        break;
                    }
                    if src[*pos] == b'^' {
                        *pos += 1;
                        let _ = skip_sexpr(src, pos);
                        skip_ws(src, pos);
                    }
                    let bname = match read_sym(src, pos) {
                        Some(n) => n,
                        None => break,
                    };
                    let bval = self.walk_expr(src, pos);
                    if let Some(ev) = bval
                        && self.local_count < MAX_LOCALS
                    {
                        let mut lb = LocalBind::empty();
                        let take = if bname.len() > MAX_NAME {
                            MAX_NAME
                        } else {
                            bname.len()
                        };
                        let mut k = 0;
                        while k < take {
                            lb.name[k] = bname[k];
                            k += 1;
                        }
                        lb.name_len = take;
                        lb.expr = ev;
                        self.locals[self.local_count] = lb;
                        self.local_count += 1;
                    }
                }
            }
            let mut last = None;
            while *pos < end - 1 {
                skip_ws(src, pos);
                if *pos >= end - 1 || src[*pos] == b')' {
                    break;
                }
                if let Some(v) = self.walk_expr(src, pos) {
                    last = Some(v);
                }
            }
            self.local_count = saved_locals;
            *pos = end;
            return last;
        }

        if head == b"if" {
            let cond = self.walk_expr(src, pos)?;
            let saved_h = self.path_hyp_count;
            if self.path_hyp_count < MAX_HYPS {
                self.path_hyps[self.path_hyp_count] = cond;
                self.path_hyp_count += 1;
            }
            let then_v = self.walk_expr(src, pos);
            self.path_hyp_count = saved_h;

            skip_ws(src, pos);
            let else_v = if *pos < end - 1 && src[*pos] != b')' {
                if let Some(not_c) = self.out.exprs.add(Expr::Not(cond))
                    && self.path_hyp_count < MAX_HYPS
                {
                    self.path_hyps[self.path_hyp_count] = not_c;
                    self.path_hyp_count += 1;
                }
                let ev = self.walk_expr(src, pos);
                self.path_hyp_count = saved_h;
                ev
            } else {
                None
            };
            *pos = end;
            if let (Some(tv), Some(ev)) = (then_v, else_v) {
                return self.out.exprs.add(Expr::Ite(cond, tv, ev));
            }
            return then_v;
        }

        if head == b"index" || head == b"get" || head == b"at" {
            skip_ws(src, pos);
            let arr_start = *pos;
            let _ = skip_sexpr(src, pos);
            let arr_tok = &src[arr_start..*pos];
            let idx_v = self.walk_expr(src, pos);
            if let Some(iv) = idx_v {
                if let Some(zero) = self.out.exprs.int(0)
                    && let Some(ge0) = self.out.exprs.add(Expr::Cmp(CmpOp::Ge, iv, zero))
                {
                    self.emit_vc(VcKind::Bounds, b"bounds.lo", ge0);
                }
                if let Some(n) = self.lookup_array_len(arr_tok) {
                    if let Some(nc) = self.out.exprs.int(n)
                        && let Some(ltn) = self.out.exprs.add(Expr::Cmp(CmpOp::Lt, iv, nc))
                    {
                        self.emit_vc(VcKind::Bounds, b"bounds.hi", ltn);
                    }
                } else if let Some(len_var) = self.find_len_param()
                    && let Some(ltn) = self.out.exprs.add(Expr::Cmp(CmpOp::Lt, iv, len_var))
                {
                    self.emit_vc(VcKind::Bounds, b"bounds.hi", ltn);
                }
            }
            *pos = end;
            return None;
        }

        if head == b"add.trap"
            || head == b"sub.trap"
            || head == b"mul.trap"
            || head == b"add"
            || head == b"sub"
            || head == b"mul"
            || head == b"add.wrap"
            || head == b"sub.wrap"
            || head == b"mul.wrap"
            || head == b"+"
            || head == b"-"
            || head == b"*"
        {
            let a = self.walk_expr(src, pos)?;
            let b = self.walk_expr(src, pos)?;
            *pos = end;
            let res = if head == b"add.trap"
                || head == b"add"
                || head == b"add.wrap"
                || head == b"+"
            {
                self.out.exprs.add(Expr::Add(a, b))?
            } else if head == b"sub.trap" || head == b"sub" || head == b"sub.wrap" || head == b"-" {
                self.out.exprs.add(Expr::Sub(a, b))?
            } else {
                self.out.exprs.add(Expr::Mul(a, b))?
            };
            let trap_op = if head == b"add.trap" {
                Some(TrapOp::Add)
            } else if head == b"sub.trap" {
                Some(TrapOp::Sub)
            } else if head == b"mul.trap" {
                Some(TrapOp::Mul)
            } else {
                None
            };
            if let Some(top) = trap_op
                && (self.out.total || self.out.has_contracts)
                && let Some((lo, hi)) = self.out.ret_bounds
                && let (Some(lc), Some(hc)) = (self.out.exprs.int(lo), self.out.exprs.int(hi))
            {
                let mut trap_idx: i16 = -1;
                if self.out.trap_count < MAX_TRAP_SPANS {
                    let ti = self.out.trap_count;
                    self.out.trap_spans[ti] = TrapSpan {
                        head_start,
                        head_end,
                        op: top,
                        vc_count: 0,
                        proved_count: 0,
                    };
                    self.out.trap_count += 1;
                    trap_idx = ti as i16;
                }
                if let Some(ge) = self.out.exprs.add(Expr::Cmp(CmpOp::Ge, res, lc)) {
                    self.emit_vc_with_trap(VcKind::NoTrap, b"trap.lo", ge, trap_idx);
                }
                if let Some(le) = self.out.exprs.add(Expr::Cmp(CmpOp::Le, res, hc)) {
                    self.emit_vc_with_trap(VcKind::NoTrap, b"trap.hi", le, trap_idx);
                }
            }
            return Some(res);
        }

        if head == b"div.trap" || head == b"rem.trap" || head == b"div" || head == b"rem" {
            let _a = self.walk_expr(src, pos)?;
            let b = self.walk_expr(src, pos)?;
            *pos = end;
            if (self.out.total || self.out.has_contracts)
                && let Some(zero) = self.out.exprs.int(0)
                && let Some(ne0) = self.out.exprs.add(Expr::Cmp(CmpOp::Ne, b, zero))
            {
                self.emit_vc(VcKind::NoTrap, b"trap.div0", ne0);
            }
            return None;
        }

        if head == b"not" {
            let a = self.walk_expr(src, pos)?;
            *pos = end;
            return self.out.exprs.add(Expr::Not(a));
        }

        if head == b"and" || head == b"or" {
            let a = self.walk_expr(src, pos)?;
            let b = self.walk_expr(src, pos)?;
            *pos = end;
            return if head == b"and" {
                self.out.exprs.add(Expr::And(a, b))
            } else {
                self.out.exprs.add(Expr::Or(a, b))
            };
        }

        let cmp = match head {
            b"=" | b"==" | b"eq" => Some(CmpOp::Eq),
            b"!=" | b"ne" => Some(CmpOp::Ne),
            b"<" | b"lt" | b"lt.u" => Some(CmpOp::Lt),
            b"<=" | b"le" | b"le.u" => Some(CmpOp::Le),
            b">" | b"gt" | b"gt.u" => Some(CmpOp::Gt),
            b">=" | b"ge" | b"ge.u" => Some(CmpOp::Ge),
            _ => None,
        };
        if let Some(op) = cmp {
            let a = self.walk_expr(src, pos)?;
            let b = self.walk_expr(src, pos)?;
            *pos = end;
            return self.out.exprs.add(Expr::Cmp(op, a, b));
        }

        if head == self.out.name_slice() {
            self.out.is_recursive = true;
            let mut args = [NO_EXPR; MAX_PARAMS];
            let mut argc = 0usize;
            while *pos < end - 1 && argc < MAX_PARAMS {
                skip_ws(src, pos);
                if *pos >= end - 1 || src[*pos] == b')' {
                    break;
                }
                if let Some(av) = self.walk_expr(src, pos) {
                    args[argc] = av;
                    argc += 1;
                }
            }
            if let Some(m) = self.dec_expr
                && argc == self.out.param_count
            {
                let mut m_next = m;
                let mut k = 0;
                while k < argc {
                    if let Some(Expr::Var(vid)) = self.out.exprs.get(self.out.params[k].var_expr)
                        && let Some(sub) = self.out.exprs.subst_var(m_next, vid, args[k])
                    {
                        m_next = sub;
                    }
                    k += 1;
                }
                if let Some(zero) = self.out.exprs.int(0)
                    && let Some(ge0) = self.out.exprs.add(Expr::Cmp(CmpOp::Ge, m_next, zero))
                {
                    self.emit_vc(VcKind::Termination, b"decreases.call_nonneg", ge0);
                }
                if let Some(lt_m) = self.out.exprs.add(Expr::Cmp(CmpOp::Lt, m_next, m)) {
                    self.emit_vc(VcKind::Termination, b"decreases.step", lt_m);
                }
            }
            *pos = end;
            return None;
        }

        while *pos < end - 1 {
            skip_ws(src, pos);
            if *pos >= end - 1 || src[*pos] == b')' {
                break;
            }
            let _ = self.walk_expr(src, pos);
        }
        *pos = end;
        None
    }

    fn find_len_param(&self) -> Option<u16> {
        let mut i = 0;
        while i < self.out.param_count {
            let nm = self.out.params[i].name_slice();
            if nm == b"len" || nm == b"n" || nm == b"count" || nm == b"size" {
                return Some(self.out.params[i].var_expr);
            }
            i += 1;
        }
        None
    }

    fn emit_vc(&mut self, kind: VcKind, suffix: &[u8], goal: u16) {
        self.emit_vc_with_trap(kind, suffix, goal, -1);
    }

    fn bind_local(&mut self, name: &[u8], expr: u16) {
        let mut i = self.local_count;
        while i > 0 {
            i -= 1;
            if &self.locals[i].name[..self.locals[i].name_len] == name {
                self.locals[i].expr = expr;
                return;
            }
        }
        if self.local_count < MAX_LOCALS {
            let mut lb = LocalBind::empty();
            let take = if name.len() > MAX_NAME {
                MAX_NAME
            } else {
                name.len()
            };
            let mut k = 0;
            while k < take {
                lb.name[k] = name[k];
                k += 1;
            }
            lb.name_len = take;
            lb.expr = expr;
            self.locals[self.local_count] = lb;
            self.local_count += 1;
        }
    }

    fn walk_set(&mut self, src: &[u8], pos: &mut usize, end: usize) -> Option<u16> {
        skip_ws(src, pos);
        if *pos < end
            && src[*pos] != b'('
            && let Some(vname) = read_sym(src, pos)
        {
            let rhs = self.walk_expr(src, pos);
            if let Some(rv) = rhs {
                self.bind_local(vname, rv);
            }
            *pos = end;
            return rhs;
        }
        let _ = skip_sexpr(src, pos);
        let rhs = self.walk_expr(src, pos);
        *pos = end;
        rhs
    }

    fn walk_unsafe(
        &mut self,
        src: &[u8],
        pos: &mut usize,
        start: usize,
        end: usize,
    ) -> Option<u16> {
        skip_ws(src, pos);
        let mut is_upgradable = false;
        let mut align_req: i128 = 0;
        if *pos < end && src[*pos] == b'{' {
            let ms = *pos;
            let _ = skip_sexpr(src, pos);
            let map_bytes = &src[ms..*pos];
            if contains_bytes(map_bytes, b":ignore")
                && (contains_bytes(map_bytes, b":spatial")
                    || contains_bytes(map_bytes, b":aliasing")
                    || contains_bytes(map_bytes, b":alignment"))
            {
                is_upgradable = true;
            }
            if let Some(al) = parse_map_int(map_bytes, b":align") {
                align_req = al;
            }
        }
        skip_ws(src, pos);
        let inner_start = *pos;
        let mut inner_end = inner_start;
        let _ = skip_sexpr(src, &mut inner_end);

        let prev_unsafe = self.current_unsafe;
        let prev_align = self.unsafe_align;
        if align_req > 0 {
            self.unsafe_align = align_req;
        }
        if is_upgradable && self.out.unsafe_count < MAX_UNSAFE_SPANS {
            let idx = self.out.unsafe_count;
            self.out.unsafe_spans[idx] = UnsafeSpan {
                outer_start: start,
                outer_end: end,
                inner_start,
                inner_end,
                vc_count: 0,
                proved_count: 0,
            };
            self.out.unsafe_count += 1;
            self.current_unsafe = idx as i16;
        }
        let val = self.walk_expr(src, pos);
        self.current_unsafe = prev_unsafe;
        self.unsafe_align = prev_align;
        *pos = end;
        val
    }

    fn walk_bitwise(
        &mut self,
        head: &[u8],
        src: &[u8],
        pos: &mut usize,
        end: usize,
    ) -> Option<u16> {
        let a = self.walk_expr(src, pos)?;
        let b = self.walk_expr(src, pos)?;
        *pos = end;
        if (head == b"shl.trap" || head == b"shr.trap")
            && (self.out.total || self.out.has_contracts)
            && let (Some(zero), Some(lim)) = (self.out.exprs.int(0), self.out.exprs.int(64))
        {
            if let Some(ge0) = self.out.exprs.add(Expr::Cmp(CmpOp::Ge, b, zero)) {
                self.emit_vc(VcKind::NoTrap, b"shift.lo", ge0);
            }
            if let Some(lt64) = self.out.exprs.add(Expr::Cmp(CmpOp::Lt, b, lim)) {
                self.emit_vc(VcKind::NoTrap, b"shift.hi", lt64);
            }
        }
        if head == b"and.bits" || head == b"band" || head == b"bitand" {
            self.out.exprs.add(Expr::BitAnd(a, b))
        } else if head == b"or.bits" || head == b"bor" || head == b"bitor" {
            self.out.exprs.add(Expr::BitOr(a, b))
        } else if head == b"xor" || head == b"bxor" || head == b"bitxor" {
            self.out.exprs.add(Expr::BitXor(a, b))
        } else if head == b"shl"
            || head == b"shl.mask"
            || head == b"shl.trap"
            || head == b"shl.wrap"
        {
            self.out.exprs.add(Expr::Shl(a, b))
        } else {
            self.out.exprs.add(Expr::Shr(a, b))
        }
    }

    fn walk_memory_op(
        &mut self,
        head: &[u8],
        src: &[u8],
        pos: &mut usize,
        end: usize,
    ) -> Option<u16> {
        if head == b"deref" || head == b"deref-aligned" {
            let addr = self.walk_expr(src, pos);
            let mut align = self.unsafe_align;
            if head == b"deref-aligned" {
                skip_ws(src, pos);
                if let Some(at) = read_sym(src, pos)
                    && let Some(n) = parse_i128(at)
                {
                    align = n;
                }
            }
            if let Some(av) = addr {
                if align > 1
                    && (align & (align - 1)) == 0
                    && let (Some(mask), Some(zero)) =
                        (self.out.exprs.int(align - 1), self.out.exprs.int(0))
                    && let Some(rem) = self.out.exprs.add(Expr::BitAnd(av, mask))
                    && let Some(eq0) = self.out.exprs.add(Expr::Cmp(CmpOp::Eq, rem, zero))
                {
                    self.emit_vc(VcKind::Bounds, b"unsafe.align", eq0);
                }
                if let (Some(base), Some(top)) = (
                    self.find_named_param(b"base"),
                    self.find_named_param(b"top"),
                ) {
                    let width = if align > 0 { align } else { 1 };
                    if let Some(ge_b) = self.out.exprs.add(Expr::Cmp(CmpOp::Ge, av, base)) {
                        self.emit_vc(VcKind::Bounds, b"unsafe.deref.lo", ge_b);
                    }
                    if let Some(wc) = self.out.exprs.int(width)
                        && let Some(end_addr) = self.out.exprs.add(Expr::Add(av, wc))
                        && let Some(le_t) = self.out.exprs.add(Expr::Cmp(CmpOp::Le, end_addr, top))
                    {
                        self.emit_vc(VcKind::Bounds, b"unsafe.deref.hi", le_t);
                    }
                }
            }
            *pos = end;
            return None;
        }
        if head == b"subslice" {
            skip_ws(src, pos);
            let arr_start = *pos;
            let _ = skip_sexpr(src, pos);
            let arr_tok = &src[arr_start..*pos];
            let off_v = self.walk_expr(src, pos);
            let len_v = self.walk_expr(src, pos);
            if let (Some(ov), Some(lv)) = (off_v, len_v) {
                if let Some(zero) = self.out.exprs.int(0) {
                    if let Some(ge0) = self.out.exprs.add(Expr::Cmp(CmpOp::Ge, ov, zero)) {
                        self.emit_vc(VcKind::Bounds, b"subslice.off", ge0);
                    }
                    if let Some(ge1) = self.out.exprs.add(Expr::Cmp(CmpOp::Ge, lv, zero)) {
                        self.emit_vc(VcKind::Bounds, b"subslice.len", ge1);
                    }
                }
                if let Some(end_idx) = self.out.exprs.add(Expr::Add(ov, lv)) {
                    if let Some(n) = self.lookup_array_len(arr_tok) {
                        if let Some(nc) = self.out.exprs.int(n)
                            && let Some(le_n) =
                                self.out.exprs.add(Expr::Cmp(CmpOp::Le, end_idx, nc))
                        {
                            self.emit_vc(VcKind::Bounds, b"subslice.hi", le_n);
                        }
                    } else if let Some(len_param) = self.find_len_param()
                        && let Some(le_n) =
                            self.out.exprs.add(Expr::Cmp(CmpOp::Le, end_idx, len_param))
                    {
                        self.emit_vc(VcKind::Bounds, b"subslice.hi", le_n);
                    }
                }
            }
            *pos = end;
            return None;
        }
        let dst = self.walk_expr(src, pos);
        let src_ptr = self.walk_expr(src, pos);
        let n = self.walk_expr(src, pos);
        if let (Some(dv), Some(sv), Some(nv)) = (dst, src_ptr, n) {
            if let Some(zero) = self.out.exprs.int(0)
                && let Some(ge0) = self.out.exprs.add(Expr::Cmp(CmpOp::Ge, nv, zero))
            {
                self.emit_vc(VcKind::Bounds, b"copy.nonneg", ge0);
            }
            if let (Some(d_end), Some(s_end)) = (
                self.out.exprs.add(Expr::Add(dv, nv)),
                self.out.exprs.add(Expr::Add(sv, nv)),
            ) && let (Some(c1), Some(c2)) = (
                self.out.exprs.add(Expr::Cmp(CmpOp::Le, d_end, sv)),
                self.out.exprs.add(Expr::Cmp(CmpOp::Le, s_end, dv)),
            ) && let Some(disjoint) = self.out.exprs.add(Expr::Or(c1, c2))
            {
                self.emit_vc(VcKind::Bounds, b"copy.disjoint", disjoint);
            }
        }
        *pos = end;
        None
    }

    fn find_named_param(&self, target: &[u8]) -> Option<u16> {
        let mut i = 0;
        while i < self.out.param_count {
            if self.out.params[i].name_slice() == target {
                return Some(self.out.params[i].var_expr);
            }
            i += 1;
        }
        None
    }

    fn walk_while(&mut self, src: &[u8], pos: &mut usize, end: usize) -> Option<u16> {
        skip_ws(src, pos);
        let mut inv_span: Option<(usize, usize)> = self.defn_loop_inv;
        let mut dec_span: Option<(usize, usize)> = None;
        if *pos < end && src[*pos] == b'{' {
            let map_start = *pos + 1;
            let mut map_end = *pos;
            if skip_sexpr(src, &mut map_end).is_some() {
                let mut mp = map_start;
                while mp < map_end - 1 {
                    skip_ws(src, &mut mp);
                    if mp >= map_end - 1 || src[mp] == b'}' {
                        break;
                    }
                    let key = match read_sym(src, &mut mp) {
                        Some(k) => k,
                        None => break,
                    };
                    skip_ws(src, &mut mp);
                    let vs = mp;
                    if skip_sexpr(src, &mut mp).is_none() {
                        break;
                    }
                    if key == b":invariant" {
                        inv_span = Some((vs, mp));
                    } else if key == b":decreases" {
                        dec_span = Some((vs, mp));
                    }
                }
                *pos = map_end;
            }
        }

        skip_ws(src, pos);
        let cond_start = *pos;
        if skip_sexpr(src, pos).is_none() {
            *pos = end;
            return None;
        }
        let cond_end = *pos;
        let body_start = *pos;

        let mut mut_names = [[0u8; MAX_NAME]; MAX_LOOP_VARS];
        let mut mut_lens = [0usize; MAX_LOOP_VARS];
        let mut mut_count = 0usize;
        collect_mutated_vars(
            src,
            body_start,
            end,
            &mut mut_names,
            &mut mut_lens,
            &mut mut_count,
        );

        let mut var_ids = [0u16; MAX_LOOP_VARS];
        let mut var_exprs = [NO_EXPR; MAX_LOOP_VARS];
        let mut init_exprs = [NO_EXPR; MAX_LOOP_VARS];
        let mut k = 0;
        while k < mut_count {
            let nm = &mut_names[k][..mut_lens[k]];
            let init_v = match self.lookup_var(nm) {
                Some(e) => e,
                None => {
                    *pos = end;
                    return None;
                }
            };
            let v_expr = match self.out.exprs.var(nm) {
                Some(v) => v,
                None => {
                    *pos = end;
                    return None;
                }
            };
            let vid = match self.out.exprs.get(v_expr) {
                Some(Expr::Var(id)) => id,
                _ => {
                    *pos = end;
                    return None;
                }
            };
            var_ids[k] = vid;
            var_exprs[k] = v_expr;
            init_exprs[k] = init_v;
            k += 1;
        }

        let inv_expr = match inv_span {
            Some((s, e)) => {
                let mut ep = 0usize;
                self.out.exprs.parse(&src[s..e], &mut ep)
            }
            None => None,
        };
        let dec_expr = match dec_span {
            Some((s, e)) => {
                let mut ep = 0usize;
                self.out.exprs.parse(&src[s..e], &mut ep)
            }
            None => None,
        };

        let inv = match inv_expr {
            Some(iv) => iv,
            None => {
                let mut k2 = 0;
                while k2 < mut_count {
                    self.bind_local(&mut_names[k2][..mut_lens[k2]], var_exprs[k2]);
                    k2 += 1;
                }
                let mut bp = body_start;
                while bp < end - 1 {
                    skip_ws(src, &mut bp);
                    if bp >= end - 1 || src[bp] == b')' {
                        break;
                    }
                    let _ = self.walk_expr(src, &mut bp);
                }
                *pos = end;
                return None;
            }
        };

        let pre_hyps = self.path_hyps;
        let pre_hyp_count = self.path_hyp_count;

        if let Some(inv_base) =
            self.out
                .exprs
                .subst_vars(inv, &var_ids[..mut_count], &init_exprs[..mut_count])
        {
            self.emit_vc(VcKind::Invariant, b"loop.base", inv_base);
        }

        let mut frame = [0u16; MAX_HYPS];
        let mut frame_count = 0usize;
        let mut hi = 0;
        while hi < pre_hyp_count {
            let mut mentions = false;
            let mut vi = 0;
            while vi < mut_count {
                if self.out.exprs.mentions_var(pre_hyps[hi], var_ids[vi]) {
                    mentions = true;
                    break;
                }
                vi += 1;
            }
            if !mentions && frame_count < MAX_HYPS {
                frame[frame_count] = pre_hyps[hi];
                frame_count += 1;
            }
            hi += 1;
        }

        let mut k2 = 0;
        while k2 < mut_count {
            self.bind_local(&mut_names[k2][..mut_lens[k2]], var_exprs[k2]);
            k2 += 1;
        }

        let mut cp = cond_start;
        let cond = match self.walk_expr(src, &mut cp) {
            Some(c) if cp <= cond_end => c,
            _ => {
                *pos = end;
                return None;
            }
        };

        self.path_hyps = frame;
        self.path_hyp_count = frame_count;
        if self.path_hyp_count < MAX_HYPS {
            self.path_hyps[self.path_hyp_count] = inv;
            self.path_hyp_count += 1;
        }
        if self.path_hyp_count < MAX_HYPS {
            self.path_hyps[self.path_hyp_count] = cond;
            self.path_hyp_count += 1;
        }

        let mut bp = body_start;
        while bp < end - 1 {
            skip_ws(src, &mut bp);
            if bp >= end - 1 || src[bp] == b')' {
                break;
            }
            let _ = self.walk_expr(src, &mut bp);
        }

        let mut next_exprs = [NO_EXPR; MAX_LOOP_VARS];
        let mut k3 = 0;
        while k3 < mut_count {
            let nm = &mut_names[k3][..mut_lens[k3]];
            next_exprs[k3] = match self.lookup_var(nm) {
                Some(e) => e,
                None => var_exprs[k3],
            };
            k3 += 1;
        }

        if let Some(inv_next) =
            self.out
                .exprs
                .subst_vars(inv, &var_ids[..mut_count], &next_exprs[..mut_count])
        {
            self.emit_vc(VcKind::Invariant, b"loop.step", inv_next);
        }

        if let Some(m) = dec_expr {
            if let Some(zero) = self.out.exprs.int(0)
                && let Some(ge0) = self.out.exprs.add(Expr::Cmp(CmpOp::Ge, m, zero))
            {
                self.emit_vc(VcKind::Termination, b"loop.dec.nonneg", ge0);
            }
            if let Some(m_next) =
                self.out
                    .exprs
                    .subst_vars(m, &var_ids[..mut_count], &next_exprs[..mut_count])
                && let Some(lt_m) = self.out.exprs.add(Expr::Cmp(CmpOp::Lt, m_next, m))
            {
                self.emit_vc(VcKind::Termination, b"loop.dec.step", lt_m);
            }
        }

        let mut info = LoopInfo::empty();
        info.active = true;
        info.var_count = mut_count;
        let mut k4 = 0;
        while k4 < mut_count {
            info.vars[k4] = var_ids[k4];
            info.inits[k4] = init_exprs[k4];
            info.nexts[k4] = next_exprs[k4];
            k4 += 1;
        }
        info.cond = cond;
        info.inv = inv;
        info.pre_hyps = pre_hyps;
        info.pre_hyp_count = pre_hyp_count;
        self.out.loop_info = info;

        let mut k5 = 0;
        while k5 < mut_count {
            self.bind_local(&mut_names[k5][..mut_lens[k5]], var_exprs[k5]);
            k5 += 1;
        }
        self.path_hyps = frame;
        self.path_hyp_count = frame_count;
        if self.path_hyp_count < MAX_HYPS {
            self.path_hyps[self.path_hyp_count] = inv;
            self.path_hyp_count += 1;
        }
        if let Some(not_c) = self.out.exprs.add(Expr::Not(cond))
            && self.path_hyp_count < MAX_HYPS
        {
            self.path_hyps[self.path_hyp_count] = not_c;
            self.path_hyp_count += 1;
        }
        *pos = end;
        None
    }

    fn emit_vc_with_trap(&mut self, kind: VcKind, suffix: &[u8], goal: u16, trap_site: i16) {
        let site = self.current_unsafe;
        if site >= 0 {
            self.out.unsafe_spans[site as usize].vc_count += 1;
        }
        if trap_site >= 0 {
            self.out.trap_spans[trap_site as usize].vc_count += 1;
        }
        let hyps = self.path_hyps;
        let hc = self.path_hyp_count;
        push_vc(self.out, kind, suffix, &hyps, hc, goal, site, trap_site);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_vc(
    out: &mut FuncAnalysis,
    kind: VcKind,
    suffix: &[u8],
    hyps: &[u16; MAX_HYPS],
    hyp_count: usize,
    goal: u16,
    unsafe_site: i16,
    trap_site: i16,
) {
    if out.vc_count >= MAX_VCS {
        return;
    }
    let idx = out.vc_count;
    let mut vc = Vc::empty();
    let mut np = 0usize;
    let _ = write_bytes(out.name_slice(), &mut vc.name, &mut np);
    let _ = write_bytes(b".", &mut vc.name, &mut np);
    let _ = write_bytes(suffix, &mut vc.name, &mut np);
    let _ = write_bytes(b".", &mut vc.name, &mut np);
    let _ = write_i128(idx as i128, &mut vc.name, &mut np);
    vc.name_len = np;
    vc.kind = kind;
    vc.hyps = *hyps;
    vc.hyp_count = hyp_count;
    vc.goal = goal;
    vc.unsafe_site = unsafe_site;
    vc.trap_site = trap_site;
    out.vcs[idx] = vc;
    out.vc_count += 1;
}

fn parse_effect_bit(tok: &[u8]) -> Option<u8> {
    if tok == b":pure" {
        Some(0)
    } else if tok == b":mem" {
        Some(EFF_MEM)
    } else if tok == b":io" {
        Some(EFF_IO)
    } else if tok == b":mmio" {
        Some(EFF_MMIO)
    } else if tok == b":csr" {
        Some(EFF_CSR)
    } else if tok == b":unsafe" {
        Some(EFF_UNSAFE)
    } else {
        None
    }
}

fn int_type_bounds(ty: &[u8]) -> Option<(i128, i128)> {
    match ty {
        b"i8" => Some((-128, 127)),
        b"u8" => Some((0, 255)),
        b"i16" => Some((-32_768, 32_767)),
        b"u16" => Some((0, 65_535)),
        b"i32" => Some((-2_147_483_648, 2_147_483_647)),
        b"u32" => Some((0, 4_294_967_295)),
        b"i64" | b"isize" => Some((-9_223_372_036_854_775_808, 9_223_372_036_854_775_807)),
        b"u64" | b"usize" => Some((0, 18_446_744_073_709_551_615)),
        _ => None,
    }
}

fn array_type_len(ty: &[u8]) -> Option<i128> {
    let mut i = 0usize;
    while i + 6 < ty.len() {
        if &ty[i..i + 6] == b"(array" {
            let mut p = i + 6;
            skip_ws(ty, &mut p);
            skip_sexpr(ty, &mut p)?;
            skip_ws(ty, &mut p);
            let nstart = p;
            skip_sexpr(ty, &mut p)?;
            return parse_i128(&ty[nstart..p]);
        }
        i += 1;
    }
    None
}

fn read_sym<'a>(src: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    skip_ws(src, pos);
    let start = *pos;
    while *pos < src.len() && !cap_kernel::expr::is_delim(src[*pos]) {
        *pos += 1;
    }
    if *pos == start {
        return None;
    }
    Some(&src[start..*pos])
}

fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn collect_mutated_vars(
    src: &[u8],
    start: usize,
    end: usize,
    names: &mut [[u8; MAX_NAME]; MAX_LOOP_VARS],
    lens: &mut [usize; MAX_LOOP_VARS],
    count: &mut usize,
) {
    let mut p = start;
    while p < end {
        skip_ws(src, &mut p);
        if p >= end || src[p] == b')' {
            break;
        }
        if src[p] == b'(' {
            let mut inner = p + 1;
            if let Some(h) = read_sym(src, &mut inner)
                && h == b"set!"
            {
                skip_ws(src, &mut inner);
                if inner < end
                    && src[inner] != b'('
                    && let Some(vn) = read_sym(src, &mut inner)
                {
                    let take = if vn.len() > MAX_NAME {
                        MAX_NAME
                    } else {
                        vn.len()
                    };
                    let mut dup = false;
                    let mut j = 0;
                    while j < *count {
                        if lens[j] == take && names[j][..take] == vn[..take] {
                            dup = true;
                            break;
                        }
                        j += 1;
                    }
                    if !dup && *count < MAX_LOOP_VARS {
                        let mut k = 0;
                        while k < take {
                            names[*count][k] = vn[k];
                            k += 1;
                        }
                        lens[*count] = take;
                        *count += 1;
                    }
                }
            }
            let mut form_end = p;
            if skip_sexpr(src, &mut form_end).is_some() && form_end > p + 1 {
                collect_mutated_vars(src, p + 1, form_end - 1, names, lens, count);
                p = form_end;
            } else {
                p += 1;
            }
        } else if skip_sexpr(src, &mut p).is_none() {
            break;
        }
    }
}

fn parse_map_int(map_bytes: &[u8], key: &[u8]) -> Option<i128> {
    let mut p = 0usize;
    while p + key.len() < map_bytes.len() {
        if &map_bytes[p..p + key.len()] == key {
            p += key.len();
            let tok = read_sym(map_bytes, &mut p)?;
            return parse_i128(tok);
        }
        p += 1;
    }
    None
}
