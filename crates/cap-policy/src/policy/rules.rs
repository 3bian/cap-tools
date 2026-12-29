// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;

use crate::error::{problem, report};
use crate::options::Options;

use super::lisp::{
    basename, ends_with, file_glob_match, map_lookup, node_bool, node_int, node_is_sym, node_sym,
    node_text, starts_with,
};
use super::state::{
    AuditState, Config, CustomRule, ExternInfo, FORBID_ASM, FORBID_AXIOM, FORBID_EXTERN,
    FORBID_IGNORE_SPATIAL, FORBID_IGNORE_TEMPORAL, FORBID_RAW_PTR, FORBID_UNSAFE, FuncInfo,
    Level, Loc, MAX_NAME, MAX_RULES, MsgBuf, Name, PAGES, REQ_NO_VACUOUS_POST, REQ_POST,
    REQ_PRE, REQ_PROOF, REQ_RV64, REQ_SATISFIABLE_PRE, REQ_TOTAL,
};

pub(super) fn cross_link_and_audit(cfg: &Config, state: &mut AuditState) {
    let mut fi = 0;
    while fi < state.func_count {
        if state.funcs[fi].compartment.len == 0 {
            let fpath = state.files[state.funcs[fi].loc.file_idx].slice();
            let fbase = basename(fpath);
            let mut ci = 0;
            while ci < state.comp_source_count {
                let cpath = state.comp_sources[ci].path.slice();
                if cpath == fpath || basename(cpath) == fbase {
                    state.funcs[fi].compartment = state.comp_sources[ci].compartment;
                    break;
                }
                ci += 1;
            }
        }
        fi += 1;
    }

    let mut ci = 0;
    while ci < state.call_count {
        let call = state.calls[ci];
        let mut ei = 0;
        while ei < state.extern_count {
            if state.externs[ei].name.slice() == call.callee.slice() {
                state.funcs[call.func_idx as usize].calls_extern = true;
                break;
            }
            ei += 1;
        }
        ci += 1;
    }

    fi = 0;
    while fi < state.func_count {
        let fname = state.funcs[fi].name;
        let fslice = fname.slice();

        let mut ti = 0;
        while ti < state.theorem_count {
            let thm = state.theorems[ti];
            if theorem_matches_func(thm.name.slice(), fslice) {
                if thm.has_proof {
                    state.funcs[fi].has_theorem = true;
                }
                if thm.has_axiom {
                    state.funcs[fi].has_axiom = true;
                }
            }
            ti += 1;
        }

        let mut ri = 0;
        while ri < state.refines_count {
            if state.refines[ri].slice() == fslice {
                state.funcs[fi].has_rv64_refines = true;
                break;
            }
            ri += 1;
        }

        let mut vi = 0;
        while vi < state.verdict_count {
            let v = state.verdicts[vi];
            if v.func.slice() == fslice {
                if v.passing {
                    state.funcs[fi].has_passing_verdict = true;
                }
                if v.failing {
                    state.funcs[fi].has_failing_verdict = true;
                }
            }
            vi += 1;
        }

        let mut ui = 0;
        while ui < state.unsafe_region_count {
            if state.unsafe_regions[ui].slice() == fslice {
                state.funcs[fi].facts_unsafe_count += 1;
            }
            ui += 1;
        }
        fi += 1;
    }

    fi = 0;
    while fi < state.func_count {
        let f = state.funcs[fi];
        let contracted = f.has_pre || f.has_post;
        if (state.has_proof_input || state.has_facts_input) && contracted && !f.has_proof() {
            let mut msg = MsgBuf::empty();
            msg.put(b"contracted function `");
            msg.put(f.name.slice());
            if f.has_failing_verdict {
                msg.put(b"` has a failing verification verdict");
            } else {
                msg.put(b"` has no passing theorem or verdict");
            }
            state.emit(cfg, 6, f.loc, f.name.slice(), msg);
        }
        if state.has_proof_input && contracted && f.has_theorem && !f.has_rv64_refines {
            let mut msg = MsgBuf::empty();
            msg.put(b"proved function `");
            msg.put(f.name.slice());
            msg.put(b"` lacks matching `rv64-refines` theorem");
            state.emit(cfg, 7, f.loc, f.name.slice(), msg);
        }
        fi += 1;
    }

    if state.has_unsafe_budget && (state.unsafe_region_count as u64) > state.unsafe_budget {
        let mut msg = MsgBuf::empty();
        msg.put(b"found ");
        msg.put_u64(state.unsafe_region_count as u64);
        msg.put(b" unsafe_region facts, exceeding `:unsafe-regions` budget of ");
        msg.put_u64(state.unsafe_budget);
        state.emit(cfg, 10, state.budget_loc, b"", msg);
    }

    // PRV-008: Suppress P005 inline-assembly warnings for routines covered by a verified
    // `(asm-refines :symbol NAME ...)` certificate while keeping unrefined `(asm ...)` flagged!
    let mut keep_n = 0usize;
    let mut fk = 0usize;
    while fk < state.finding_count {
        let f = state.findings[fk];
        let mut verified_asm = false;
        if f.code_idx == 4 && f.function.len > 0 {
            let mut ri = 0;
            while ri < state.refines_count {
                if state.refines[ri].slice() == f.function.slice() {
                    verified_asm = true;
                    break;
                }
                ri += 1;
            }
        }
        if !verified_asm {
            state.findings[keep_n] = f;
            keep_n += 1;
        }
        fk += 1;
    }
    state.finding_count = keep_n;

    evaluate_custom_rules(cfg, state);
}

pub(super) fn emit_policy_violation(
    state: &mut AuditState,
    level: Level,
    loc: Loc,
    rule_name: &[u8],
    func_name: &[u8],
    reason: &[u8],
) {
    let mut msg = MsgBuf::empty();
    msg.put(b"policy `");
    msg.put(rule_name);
    msg.put(b"`: `");
    msg.put(func_name);
    msg.put(b"` ");
    msg.put(reason);
    state.emit_with_level(11, level, loc, func_name, msg);
}

pub(super) fn evaluate_custom_rules(cfg: &Config, state: &mut AuditState) {
    let mut ri = 0;
    while ri < state.rule_count {
        let rule = state.rules[ri];
        let level = cfg.rule_level(rule.level);
        if level == Level::Off {
            ri += 1;
            continue;
        }
        let rname = rule.name;
        let mut fi = 0;
        while fi < state.func_count {
            let f = state.funcs[fi];
            let fpath = state.files[f.loc.file_idx];
            if !rule_matches_func(&rule, &f, fpath.slice()) {
                fi += 1;
                continue;
            }
            let fn_s = f.name.slice();
            if (rule.require_bits & REQ_PRE) != 0 && !f.has_pre {
                emit_policy_violation(state, level, f.loc, rname.slice(), fn_s, b"missing `:pre`");
            }
            if (rule.require_bits & REQ_POST) != 0 && !f.has_post {
                emit_policy_violation(state, level, f.loc, rname.slice(), fn_s, b"missing `:post`");
            }
            if (rule.require_bits & REQ_TOTAL) != 0 && !f.has_total {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"missing `:total true`",
                );
            }
            if (rule.require_bits & REQ_PROOF) != 0 && !f.has_proof() {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"missing passing proof",
                );
            }
            if (rule.require_bits & REQ_RV64) != 0 && !f.has_rv64_refines {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"missing `rv64-refines` theorem",
                );
            }
            if (rule.require_bits & REQ_NO_VACUOUS_POST) != 0 && f.vacuous_post {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"has vacuous `:post`",
                );
            }
            if (rule.require_bits & REQ_SATISFIABLE_PRE) != 0 && f.contradictory_pre {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"has unsatisfiable `:pre`",
                );
            }
            let total_unsafe = if f.unsafe_count > f.facts_unsafe_count {
                f.unsafe_count
            } else {
                f.facts_unsafe_count
            };
            if (rule.forbid_bits & FORBID_UNSAFE) != 0 && total_unsafe > 0 {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:unsafe`",
                );
            }
            if (rule.forbid_bits & FORBID_IGNORE_SPATIAL) != 0 && f.ignore_spatial {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:ignore-spatial`",
                );
            }
            if (rule.forbid_bits & FORBID_IGNORE_TEMPORAL) != 0 && f.ignore_temporal {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:ignore-temporal`",
                );
            }
            if (rule.forbid_bits & FORBID_AXIOM) != 0
                && (f.has_axiom || state.project_has_allow_axioms)
            {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:axiom`",
                );
            }
            if (rule.forbid_bits & FORBID_EXTERN) != 0 && f.calls_extern {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:extern`",
                );
            }
            if (rule.forbid_bits & FORBID_ASM) != 0 && f.has_asm {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:asm`",
                );
            }
            if (rule.forbid_bits & FORBID_RAW_PTR) != 0 && f.has_raw_ptr {
                emit_policy_violation(
                    state,
                    level,
                    f.loc,
                    rname.slice(),
                    fn_s,
                    b"uses forbidden `:raw-ptr`",
                );
            }
            if rule.has_max_unsafe && total_unsafe > rule.max_unsafe {
                let mut msg = MsgBuf::empty();
                msg.put(b"policy `");
                msg.put(rname.slice());
                msg.put(b"`: `");
                msg.put(fn_s);
                msg.put(b"` has ");
                msg.put_u64(total_unsafe as u64);
                msg.put(b" unsafe regions (max ");
                msg.put_u64(rule.max_unsafe as u64);
                msg.put(b")");
                state.emit_with_level(11, level, f.loc, fn_s, msg);
            }
            fi += 1;
        }

        if (rule.forbid_bits & FORBID_EXTERN) != 0 {
            let mut ei = 0;
            while ei < state.extern_count {
                let e = state.externs[ei];
                let epath = state.files[e.loc.file_idx];
                if rule_matches_extern(&rule, &e, epath.slice()) {
                    emit_policy_violation(
                        state,
                        level,
                        e.loc,
                        rname.slice(),
                        e.name.slice(),
                        b"declares forbidden `:extern`",
                    );
                }
                ei += 1;
            }
        }
        ri += 1;
    }
}

pub(super) fn load_rules_file(system: &mut System, o: &Options, path: &[u8], state: &mut AuditState) -> i32 {
    let fd = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let mut input = match Input::new(system, fd, None, PAGES) {
        Ok(i) => i,
        Err(_) => {
            system.close(fd);
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let temp = o.common.temp_dir(b".");
    let mut nodes = match Nodes::new(system, temp, PAGES) {
        Ok(n) => n,
        Err(_) => {
            input.finish();
            system.close(fd);
            return 1;
        }
    };
    let mut reader = Reader::new(input, 0, Limits::new());
    loop {
        let more = match reader.run(system, &mut nodes) {
            Ok(v) => v,
            Err(_) => {
                nodes.finish(system);
                reader.input.finish();
                system.close(fd);
                problem(
                    system,
                    &o.common,
                    b"C002",
                    &[b"malformed policy rules file `", path, b"`"],
                );
                return 2;
            }
        };
        if !more {
            break;
        }
        let head = match nodes.child(system, 0, 0) {
            Ok(Some(h)) => h,
            _ => continue,
        };
        if node_is_sym(system, &mut nodes, head, b"policy")
            && !parse_policy_rule(system, &mut nodes, 0, state)
        {
            nodes.finish(system);
            reader.input.finish();
            system.close(fd);
            problem(
                system,
                &o.common,
                b"C002",
                &[b"invalid `(policy ...)` rule in `", path, b"`"],
            );
            return 2;
        }
    }
    nodes.finish(system);
    reader.input.finish();
    system.close(fd);
    0
}

pub(super) fn parse_policy_rule(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    state: &mut AuditState,
) -> bool {
    let name_node = match nodes.child(system, root, 1) {
        Ok(Some(v)) => v,
        _ => return false,
    };
    let mut nbuf = [0u8; MAX_NAME];
    let nlen = match node_text(system, nodes, name_node, &mut nbuf) {
        Some(l) => l,
        None => return false,
    };
    let body = match nodes.child(system, root, 2) {
        Ok(Some(v)) => v,
        _ => return false,
    };
    let bn = match nodes.get(system, body) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if bn.kind != Kind::List || bn.bracket != Bracket::Curly {
        return false;
    }

    let mut rule = CustomRule::empty();
    rule.name = Name::from_slice(&nbuf[..nlen]);

    if let Some(m) = map_lookup(system, nodes, body, b":match") {
        if let Some(v) = map_lookup(system, nodes, m, b":name") {
            let mut b = [0u8; MAX_NAME];
            if let Some(l) = node_text(system, nodes, v, &mut b) {
                rule.match_name = Name::from_slice(&b[..l]);
            }
        }
        if let Some(v) = map_lookup(system, nodes, m, b":name-prefix") {
            let mut b = [0u8; MAX_NAME];
            if let Some(l) = node_text(system, nodes, v, &mut b) {
                rule.match_prefix = Name::from_slice(&b[..l]);
            }
        }
        if let Some(v) = map_lookup(system, nodes, m, b":name-suffix") {
            let mut b = [0u8; MAX_NAME];
            if let Some(l) = node_text(system, nodes, v, &mut b) {
                rule.match_suffix = Name::from_slice(&b[..l]);
            }
        }
        if let Some(v) = map_lookup(system, nodes, m, b":compartment") {
            let mut b = [0u8; MAX_NAME];
            if let Some(l) = node_text(system, nodes, v, &mut b) {
                rule.match_compartment = Name::from_slice(&b[..l]);
            }
        }
        if let Some(v) = map_lookup(system, nodes, m, b":file-glob") {
            let mut b = [0u8; MAX_NAME];
            if let Some(l) = node_text(system, nodes, v, &mut b) {
                rule.match_glob = Name::from_slice(&b[..l]);
            }
        }
        if let Some(v) = map_lookup(system, nodes, m, b":entry")
            && let Some(b) = node_bool(system, nodes, v)
        {
            rule.has_entry_filter = true;
            rule.entry_filter = b;
        }
        if let Some(v) = map_lookup(system, nodes, m, b":public")
            && let Some(b) = node_bool(system, nodes, v)
        {
            rule.has_public_filter = true;
            rule.public_filter = b;
        }
    }

    if let Some(req) = map_lookup(system, nodes, body, b":require") {
        if let Some(v) = map_lookup(system, nodes, req, b":pre")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_PRE;
        }
        if let Some(v) = map_lookup(system, nodes, req, b":post")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_POST;
        }
        if let Some(v) = map_lookup(system, nodes, req, b":total")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_TOTAL;
        }
        if let Some(v) = map_lookup(system, nodes, req, b":proof")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_PROOF;
        }
        if let Some(v) = map_lookup(system, nodes, req, b":rv64-refines")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_RV64;
        }
        if let Some(v) = map_lookup(system, nodes, req, b":no-vacuous-post")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_NO_VACUOUS_POST;
        }
        if let Some(v) = map_lookup(system, nodes, req, b":satisfiable-pre")
            && node_bool(system, nodes, v) == Some(true)
        {
            rule.require_bits |= REQ_SATISFIABLE_PRE;
        }
    }

    if let Some(forb) = map_lookup(system, nodes, body, b":forbid")
        && let Ok(fn_) = nodes.get(system, forb)
        && fn_.kind == Kind::List
    {
        let mut c = fn_.first;
        while c != NO_NODE {
            let mut kbuf = [0u8; 32];
            if let Some(kl) = node_sym(system, nodes, c, &mut kbuf) {
                let ks = &kbuf[..kl];
                if ks == b":unsafe" {
                    rule.forbid_bits |= FORBID_UNSAFE;
                } else if ks == b":ignore-spatial" {
                    rule.forbid_bits |= FORBID_IGNORE_SPATIAL;
                } else if ks == b":ignore-temporal" {
                    rule.forbid_bits |= FORBID_IGNORE_TEMPORAL;
                } else if ks == b":axiom" {
                    rule.forbid_bits |= FORBID_AXIOM;
                } else if ks == b":extern" {
                    rule.forbid_bits |= FORBID_EXTERN;
                } else if ks == b":asm" {
                    rule.forbid_bits |= FORBID_ASM;
                } else if ks == b":raw-ptr" {
                    rule.forbid_bits |= FORBID_RAW_PTR;
                }
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
    }

    if let Some(mv) = map_lookup(system, nodes, body, b":max-unsafe")
        && let Some(n) = node_int(system, nodes, mv)
        && n >= 0
    {
        rule.has_max_unsafe = true;
        rule.max_unsafe = n as u32;
    }

    if let Some(lv) = map_lookup(system, nodes, body, b":level") {
        let mut lbuf = [0u8; 32];
        if let Some(ll) = node_sym(system, nodes, lv, &mut lbuf) {
            match Level::parse(&lbuf[..ll]) {
                Some(l) => rule.level = l,
                None => return false,
            }
        } else {
            return false;
        }
    }

    if state.rule_count < MAX_RULES {
        state.rules[state.rule_count] = rule;
        state.rule_count += 1;
    }
    true
}

pub(super) fn rule_matches_extern(rule: &CustomRule, e: &ExternInfo, path: &[u8]) -> bool {
    if rule.has_entry_filter && rule.entry_filter {
        return false;
    }
    let ename = e.name.slice();
    if rule.match_name.len > 0 && ename != rule.match_name.slice() {
        return false;
    }
    if rule.match_prefix.len > 0 && !starts_with(ename, rule.match_prefix.slice()) {
        return false;
    }
    if rule.match_suffix.len > 0 && !ends_with(ename, rule.match_suffix.slice()) {
        return false;
    }
    if rule.match_compartment.len > 0 && e.compartment.slice() != rule.match_compartment.slice() {
        return false;
    }
    if rule.match_glob.len > 0 && !file_glob_match(rule.match_glob.slice(), path) {
        return false;
    }
    true
}

pub(super) fn rule_matches_func(rule: &CustomRule, f: &FuncInfo, path: &[u8]) -> bool {
    let fname = f.name.slice();
    if rule.match_name.len > 0 && fname != rule.match_name.slice() {
        return false;
    }
    if rule.match_prefix.len > 0 && !starts_with(fname, rule.match_prefix.slice()) {
        return false;
    }
    if rule.match_suffix.len > 0 && !ends_with(fname, rule.match_suffix.slice()) {
        return false;
    }
    if rule.match_compartment.len > 0 && f.compartment.slice() != rule.match_compartment.slice() {
        return false;
    }
    if rule.has_entry_filter && f.is_entry != rule.entry_filter {
        return false;
    }
    if rule.has_public_filter && f.is_public != rule.public_filter {
        return false;
    }
    if rule.match_glob.len > 0 && !file_glob_match(rule.match_glob.slice(), path) {
        return false;
    }
    true
}

pub(super) fn theorem_matches_func(thm: &[u8], func: &[u8]) -> bool {
    if thm == func {
        return true;
    }
    if thm.len() > func.len() && &thm[..func.len()] == func {
        let sep = thm[func.len()];
        if sep == b'.' || sep == b'-' {
            return true;
        }
    }
    false
}
