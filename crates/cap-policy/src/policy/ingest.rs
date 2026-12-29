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
    contains_bytes, ends_with, is_semantic_contra, is_syntactic_contra, is_vacuous_post,
    list_kw_lookup, map_lookup, map_lookup_key_node, node_bool, node_is_sym, node_loc,
    node_mentions_sym, node_sym, node_text,
};
use super::project::{
    handle_compartment, handle_facts_form, handle_project_container, record_unsafe_region_row,
    record_verdict_row,
};
use super::state::{
    AuditState, CallSite, Config, ExternInfo, FuncInfo, MAX_CALLS, MAX_EXTERNS, MAX_FUNCS,
    MAX_NAME, MAX_REFINES, MAX_THEOREMS, MsgBuf, Name, PAGES, TheoremInfo,
};

pub(super) fn handle_defn(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    file_idx: usize,
    file_compartment: &Name,
    cfg: &Config,
    state: &mut AuditState,
) {
    let name_node = match nodes.child(system, root, 1) {
        Ok(Some(v)) => v,
        _ => return,
    };
    let mut nbuf = [0u8; MAX_NAME];
    let nlen = match node_sym(system, nodes, name_node, &mut nbuf) {
        Some(l) => l,
        None => return,
    };
    let fname = &nbuf[..nlen];
    if state.func_count >= MAX_FUNCS {
        return;
    }
    let func_idx = state.func_count;
    let mut info = FuncInfo::empty();
    info.name = Name::from_slice(fname);
    info.compartment = *file_compartment;
    info.loc = node_loc(system, nodes, root, file_idx);

    let mut cur = match nodes.get(system, name_node) {
        Ok(v) => v.next,
        Err(_) => NO_NODE,
    };
    let mut attr_map = NO_NODE;
    if cur != NO_NODE
        && let Ok(cn) = nodes.get(system, cur)
        && cn.kind == Kind::List
        && cn.bracket == Bracket::Curly
    {
        attr_map = cur;
        cur = cn.next;
    }

    let mut pre_nodes = [NO_NODE; 16];
    let mut pre_count = 0usize;
    let mut pre_loc = info.loc;
    let mut post_nodes = [NO_NODE; 16];
    let mut post_count = 0usize;
    let mut post_loc = info.loc;

    if attr_map != NO_NODE {
        if let Some(ev) = map_lookup(system, nodes, attr_map, b":entry")
            && node_bool(system, nodes, ev) == Some(true)
        {
            info.is_entry = true;
        }
        if let Some(pv) = map_lookup(system, nodes, attr_map, b":private")
            && node_bool(system, nodes, pv) == Some(true)
        {
            info.is_private = true;
            info.is_public = false;
        }
        if let Some(vv) = map_lookup(system, nodes, attr_map, b":visibility")
            && node_is_sym(system, nodes, vv, b":private")
        {
            info.is_private = true;
            info.is_public = false;
        }
        if let Some(tv) = map_lookup(system, nodes, attr_map, b":total")
            && node_bool(system, nodes, tv) == Some(true)
        {
            info.has_total = true;
        }
        if let Some(cv) = map_lookup(system, nodes, attr_map, b":compartment") {
            let mut cbuf = [0u8; MAX_NAME];
            if let Some(cl) = node_text(system, nodes, cv, &mut cbuf) {
                info.compartment = Name::from_slice(&cbuf[..cl]);
            }
        }
        if let Some((knode, pre_val)) = map_lookup_key_node(system, nodes, attr_map, b":pre") {
            info.has_pre = true;
            pre_loc = node_loc(system, nodes, knode, file_idx);
            if let Ok(pn) = nodes.get(system, pre_val) {
                if pn.kind == Kind::List && pn.bracket == Bracket::Square {
                    let mut c = pn.first;
                    while c != NO_NODE && pre_count < pre_nodes.len() {
                        pre_nodes[pre_count] = c;
                        pre_count += 1;
                        c = match nodes.get(system, c) {
                            Ok(v) => v.next,
                            Err(_) => NO_NODE,
                        };
                    }
                } else {
                    pre_nodes[0] = pre_val;
                    pre_count = 1;
                }
            }
        }
        if let Some((knode, post_val)) = map_lookup_key_node(system, nodes, attr_map, b":post") {
            info.has_post = true;
            post_loc = node_loc(system, nodes, knode, file_idx);
            if let Ok(pn) = nodes.get(system, post_val) {
                if pn.kind == Kind::List && pn.bracket == Bracket::Square {
                    let mut c = pn.first;
                    while c != NO_NODE && post_count < post_nodes.len() {
                        post_nodes[post_count] = c;
                        post_count += 1;
                        c = match nodes.get(system, c) {
                            Ok(v) => v.next,
                            Err(_) => NO_NODE,
                        };
                    }
                } else {
                    post_nodes[0] = post_val;
                    post_count = 1;
                }
            }
        }
    }

    let mut pi = 0;
    while pi < post_count {
        if is_vacuous_post(system, nodes, post_nodes[pi], 0) {
            info.vacuous_post = true;
            let loc = node_loc(system, nodes, post_nodes[pi], file_idx);
            let mut msg = MsgBuf::empty();
            msg.put(b"vacuous `:post` contract on `");
            msg.put(fname);
            msg.put(b"`");
            state.emit(cfg, 0, loc, fname, msg);
            let _ = post_loc;
            break;
        }
        pi += 1;
    }

    let mut syn_contra = false;
    pi = 0;
    while pi < pre_count {
        if is_syntactic_contra(system, nodes, pre_nodes[pi], 0) {
            syn_contra = true;
            info.contradictory_pre = true;
            let loc = node_loc(system, nodes, pre_nodes[pi], file_idx);
            let mut msg = MsgBuf::empty();
            msg.put(b"syntactically contradictory `:pre` contract on `");
            msg.put(fname);
            msg.put(b"`");
            state.emit(cfg, 1, loc, fname, msg);
            break;
        }
        pi += 1;
    }
    if !syn_contra
        && cfg.semantic
        && pre_count > 0
        && is_semantic_contra(system, nodes, &pre_nodes, pre_count)
    {
        info.contradictory_pre = true;
        let mut msg = MsgBuf::empty();
        msg.put(b"semantically unsatisfiable `:pre` contract on `");
        msg.put(fname);
        msg.put(b"`");
        state.emit(cfg, 1, pre_loc, fname, msg);
    }

    if info.is_entry && !info.has_pre && !info.has_post {
        let mut msg = MsgBuf::empty();
        msg.put(b"entry point `");
        msg.put(fname);
        msg.put(b"` lacks `:pre` or `:post` contract");
        state.emit(cfg, 5, info.loc, fname, msg);
    }

    let mut params_node = NO_NODE;
    if cur != NO_NODE
        && let Ok(cn) = nodes.get(system, cur)
        && cn.kind == Kind::List
        && cn.bracket == Bracket::Square
    {
        params_node = cur;
        cur = cn.next;
    }

    if params_node != NO_NODE
        && let Ok(pn) = nodes.get(system, params_node)
    {
        let mut pc = pn.first;
        while pc != NO_NODE {
            let pnode = match nodes.get(system, pc) {
                Ok(v) => v,
                Err(_) => break,
            };
            if pnode.kind == Kind::List && pnode.bracket == Bracket::Curly {
                pc = pnode.next;
                continue;
            }
            if pnode.kind != Kind::Symbol {
                pc = pnode.next;
                continue;
            }
            let mut pnbuf = [0u8; MAX_NAME];
            let pnlen = node_sym(system, nodes, pc, &mut pnbuf).unwrap_or(0);
            let pname = &pnbuf[..pnlen];
            let ty_idx = pnode.next;
            if ty_idx == NO_NODE {
                break;
            }
            let ty_node = match nodes.get(system, ty_idx) {
                Ok(v) => v,
                Err(_) => break,
            };
            let mut next_pc = ty_node.next;
            let mut has_counted_by = false;
            if next_pc != NO_NODE
                && let Ok(mn) = nodes.get(system, next_pc)
                && mn.kind == Kind::List
                && mn.bracket == Bracket::Curly
            {
                if map_lookup(system, nodes, next_pc, b":counted-by").is_some()
                    || map_lookup(system, nodes, next_pc, b":bounds").is_some()
                {
                    has_counted_by = true;
                }
                next_pc = mn.next;
            }
            if is_raw_ptr_type(system, nodes, ty_idx) {
                info.has_raw_ptr = true;
                if info.is_entry && !has_counted_by {
                    let mut mentioned = false;
                    let mut k = 0;
                    while k < pre_count {
                        if node_mentions_sym(system, nodes, pre_nodes[k], pname, 0) {
                            mentioned = true;
                            break;
                        }
                        k += 1;
                    }
                    if !mentioned {
                        let ploc = node_loc(system, nodes, pc, file_idx);
                        let mut msg = MsgBuf::empty();
                        msg.put(b"entry point `");
                        msg.put(fname);
                        msg.put(b"` has unbounded raw pointer parameter `");
                        msg.put(pname);
                        msg.put(b"`");
                        state.emit(cfg, 8, ploc, fname, msg);
                    }
                }
            }
            pc = next_pc;
        }
    }

    state.funcs[func_idx] = info;
    state.func_count += 1;

    if cur != NO_NODE
        && let Ok(ret_node) = nodes.get(system, cur)
    {
        cur = ret_node.next;
    }
    while cur != NO_NODE {
        walk_body(system, nodes, cur, file_idx, func_idx, fname, cfg, state, 0);
        cur = match nodes.get(system, cur) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
    }
}

pub(super) fn handle_rv64_refines(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) {
    state.has_proof_input = true;
    let mut sym_name = Name::empty();
    if let Some(sn) = list_kw_lookup(system, nodes, root, b":symbol") {
        let mut sbuf = [0u8; MAX_NAME];
        if let Some(sl) = node_text(system, nodes, sn, &mut sbuf) {
            sym_name = Name::from_slice(&sbuf[..sl]);
        }
    } else if let Ok(Some(c1)) = nodes.child(system, root, 1) {
        let mut sbuf = [0u8; MAX_NAME];
        if let Some(sl) = node_text(system, nodes, c1, &mut sbuf)
            && sl > 0
            && sbuf[0] != b':'
        {
            sym_name = Name::from_slice(&sbuf[..sl]);
        }
    }
    let mut found_axiom = false;
    scan_proof_for_axioms(
        system,
        nodes,
        root,
        file_idx,
        sym_name.slice(),
        cfg,
        state,
        &mut found_axiom,
        0,
    );
    if sym_name.len > 0 && state.refines_count < MAX_REFINES {
        state.refines[state.refines_count] = sym_name;
        state.refines_count += 1;
    }
}

pub(super) fn handle_theorem(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) {
    state.has_proof_input = true;
    let name_node = match nodes.child(system, root, 1) {
        Ok(Some(v)) => v,
        _ => return,
    };
    let mut tbuf = [0u8; MAX_NAME];
    let tlen = match node_text(system, nodes, name_node, &mut tbuf) {
        Some(l) => l,
        None => return,
    };
    let tname = &tbuf[..tlen];
    let proof_node = list_kw_lookup(system, nodes, root, b":proof");
    let mut found_axiom = false;
    scan_proof_for_axioms(
        system,
        nodes,
        root,
        file_idx,
        tname,
        cfg,
        state,
        &mut found_axiom,
        0,
    );
    if state.theorem_count < MAX_THEOREMS {
        state.theorems[state.theorem_count] = TheoremInfo {
            name: Name::from_slice(tname),
            has_axiom: found_axiom,
            has_proof: proof_node.is_some(),
        };
        state.theorem_count += 1;
    }
}

pub(super) fn is_raw_ptr_type(system: &mut System, nodes: &mut Nodes, ty_idx: u32) -> bool {
    if ty_idx == NO_NODE {
        return false;
    }
    let n = match nodes.get(system, ty_idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.children == 0 {
        return false;
    }
    let head = match nodes.child(system, ty_idx, 0) {
        Ok(Some(h)) => h,
        _ => return false,
    };
    node_is_sym(system, nodes, head, b"ptr")
}

pub(super) fn process_input_file(
    system: &mut System,
    o: &Options,
    path: &[u8],
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) -> bool {
    if ends_with(path, b".proof.lisp") {
        state.has_proof_input = true;
    } else if ends_with(path, b".facts") {
        state.has_facts_input = true;
    }
    let fd = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            report(system, &o.common, b"C006", path);
            return false;
        }
    };
    let mut input = match Input::new(system, fd, None, PAGES) {
        Ok(i) => i,
        Err(_) => {
            system.close(fd);
            report(system, &o.common, b"C006", path);
            return false;
        }
    };
    let temp = o.common.temp_dir(b".");
    let mut nodes = match Nodes::new(system, temp, PAGES) {
        Ok(n) => n,
        Err(_) => {
            input.finish();
            system.close(fd);
            return false;
        }
    };
    let mut reader = Reader::new(input, file_idx as u32, Limits::new());
    let mut file_compartment = Name::empty();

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
                    &[b"syntax error while reading `", path, b"`"],
                );
                return false;
            }
        };
        if !more {
            break;
        }
        let root = match nodes.get(system, 0) {
            Ok(r) => r,
            Err(_) => continue,
        };
        if root.kind != Kind::List || root.bracket != Bracket::Round || root.children == 0 {
            continue;
        }
        let head = match nodes.child(system, 0, 0) {
            Ok(Some(h)) => h,
            _ => continue,
        };
        let mut hbuf = [0u8; 64];
        let hlen = match node_sym(system, &mut nodes, head, &mut hbuf) {
            Some(l) => l,
            None => continue,
        };
        let hs = &hbuf[..hlen];
        if hs == b"ns" {
            let mut c = match nodes.get(system, head) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
            while c != NO_NODE {
                if let Some(cv) = map_lookup(system, &mut nodes, c, b":compartment") {
                    let mut cbuf = [0u8; MAX_NAME];
                    if let Some(cl) = node_text(system, &mut nodes, cv, &mut cbuf) {
                        file_compartment = Name::from_slice(&cbuf[..cl]);
                    }
                }
                c = match nodes.get(system, c) {
                    Ok(v) => v.next,
                    Err(_) => NO_NODE,
                };
            }
        } else if hs == b"defn" {
            handle_defn(
                system,
                &mut nodes,
                0,
                file_idx,
                &file_compartment,
                cfg,
                state,
            );
        } else if hs == b"extern" {
            let mut ebuf = [0u8; MAX_NAME];
            let elen = match nodes.child(system, 0, 1) {
                Ok(Some(en)) => node_sym(system, &mut nodes, en, &mut ebuf).unwrap_or(0),
                _ => 0,
            };
            let ename = &ebuf[..elen];
            let loc = node_loc(system, &mut nodes, 0, file_idx);
            if elen > 0 && state.extern_count < MAX_EXTERNS {
                state.externs[state.extern_count] = ExternInfo {
                    name: Name::from_slice(ename),
                    compartment: file_compartment,
                    loc,
                };
                state.extern_count += 1;
            }
            let mut msg = MsgBuf::empty();
            msg.put(b"unverified FFI declaration `(extern ");
            msg.put(ename);
            msg.put(b" ...)`");
            state.emit(cfg, 4, loc, ename, msg);
        } else if hs == b"asm" || hs == b"asm-global" || hs == b"asm-text" {
            let loc = node_loc(system, &mut nodes, 0, file_idx);
            let mut msg = MsgBuf::empty();
            msg.put(b"unverified assembly form `(");
            msg.put(hs);
            msg.put(b" ...)`");
            state.emit(cfg, 4, loc, b"", msg);
        } else if hs == b"theorem" {
            handle_theorem(system, &mut nodes, 0, file_idx, cfg, state);
        } else if hs == b"rv64-refines" || hs == b"rv64-equiv" || hs == b"asm-refines" {
            handle_rv64_refines(system, &mut nodes, 0, file_idx, cfg, state);
        } else if hs == b"asm-fn" {
            let loc = node_loc(system, &mut nodes, 0, file_idx);
            let sym_node = nodes.child(system, 0, 1).ok().flatten().unwrap_or(NO_NODE);
            let mut sbuf = [0u8; MAX_NAME];
            let slen = if sym_node != NO_NODE {
                node_text(system, &mut nodes, sym_node, &mut sbuf).unwrap_or(0)
            } else {
                0
            };
            let sname = &sbuf[..slen];
            if state.func_count < MAX_FUNCS {
                let mut f = FuncInfo::empty();
                f.name = Name::from_slice(sname);
                f.loc = loc;
                f.has_asm = true;
                state.funcs[state.func_count] = f;
                state.func_count += 1;
            }
            let mut msg = MsgBuf::empty();
            msg.put(b"inline assembly `(asm-fn ");
            msg.put(sname);
            msg.put(b" ...)` lacks verified `(asm-refines ...)` certificate");
            state.emit(cfg, 4, loc, sname, msg);
        } else if hs == b"facts" {
            handle_facts_form(system, &mut nodes, 0, file_idx, cfg, state);
        } else if hs == b"verdict" {
            state.has_facts_input = true;
            if let Ok(Some(c1)) = nodes.child(system, 0, 1) {
                record_verdict_row(system, &mut nodes, c1, state);
            }
        } else if hs == b"unsafe_region" {
            state.has_facts_input = true;
            let row = nodes.child(system, 0, 1).ok().flatten().unwrap_or(NO_NODE);
            record_unsafe_region_row(system, &mut nodes, row, state);
        } else if hs == b"compilation" || hs == b"file" || hs == b"origin" || hs == b"relation" {
            state.has_facts_input = true;
            if hs == b"compilation" {
                scan_flags_in_subtree(system, &mut nodes, 0, file_idx, cfg, state, 0);
            }
        } else if hs == b"compartment" {
            handle_compartment(system, &mut nodes, 0, file_idx, cfg, state);
        } else if hs == b"project"
            || hs == b"workspace"
            || hs == b"firmware"
            || hs == b"library"
            || hs == b"board"
            || hs == b"sdk"
        {
            handle_project_container(system, &mut nodes, 0, file_idx, cfg, state);
        }
    }

    nodes.finish(system);
    reader.input.finish();
    system.close(fd);
    true
}

pub(super) fn scan_flags_in_subtree(
    system: &mut System,
    nodes: &mut Nodes,
    idx: u32,
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
    depth: u32,
) {
    if depth > 64 || idx == NO_NODE {
        return;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return,
    };
    if n.kind == Kind::Text || n.kind == Kind::Symbol {
        let mut buf = [0u8; 512];
        if let Ok(len) = nodes.text(system, &n, &mut buf) {
            let take = if len > buf.len() { buf.len() } else { len };
            let s = &buf[..take];
            if contains_bytes(s, b"--allow-axioms") {
                state.project_has_allow_axioms = true;
                let loc = node_loc(system, nodes, idx, file_idx);
                let mut msg = MsgBuf::empty();
                msg.put(b"`--allow-axioms` flag enables unchecked proof axioms");
                state.emit(cfg, 2, loc, b"", msg);
            }
            if contains_bytes(s, b"--ignore-temporal") {
                let loc = node_loc(system, nodes, idx, file_idx);
                let mut msg = MsgBuf::empty();
                msg.put(b"`--ignore-temporal` suppresses temporal safety checks");
                state.emit(cfg, 3, loc, b"", msg);
            }
            if contains_bytes(s, b"--ignore-spatial") {
                let loc = node_loc(system, nodes, idx, file_idx);
                let mut msg = MsgBuf::empty();
                msg.put(b"`--ignore-spatial` suppresses spatial safety checks");
                state.emit(cfg, 3, loc, b"", msg);
            }
        }
        return;
    }
    if n.kind == Kind::List {
        let mut c = n.first;
        while c != NO_NODE {
            scan_flags_in_subtree(system, nodes, c, file_idx, cfg, state, depth + 1);
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
    }
}

pub(super) fn scan_ignore_flags(
    system: &mut System,
    nodes: &mut Nodes,
    val_idx: u32,
    ignore_spatial: &mut bool,
    ignore_temporal: &mut bool,
) {
    let n = match nodes.get(system, val_idx) {
        Ok(v) => v,
        Err(_) => return,
    };
    if n.kind == Kind::Symbol {
        let mut buf = [0u8; 32];
        if let Some(l) = node_sym(system, nodes, val_idx, &mut buf) {
            let s = &buf[..l];
            if s == b":spatial" || s == b"spatial" || s == b":all" {
                *ignore_spatial = true;
            }
            if s == b":temporal" || s == b"temporal" || s == b":all" {
                *ignore_temporal = true;
            }
        }
    } else if n.kind == Kind::List {
        let mut c = n.first;
        while c != NO_NODE {
            scan_ignore_flags(system, nodes, c, ignore_spatial, ignore_temporal);
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn scan_proof_for_axioms(
    system: &mut System,
    nodes: &mut Nodes,
    idx: u32,
    file_idx: usize,
    thm_name: &[u8],
    cfg: &Config,
    state: &mut AuditState,
    found_axiom: &mut bool,
    depth: u32,
) {
    if depth > 96 || idx == NO_NODE {
        return;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return,
    };
    if n.kind != Kind::List {
        return;
    }
    if n.bracket == Bracket::Round
        && n.children > 0
        && let Ok(Some(head)) = nodes.child(system, idx, 0)
        && node_is_sym(system, nodes, head, b"axiom")
    {
        *found_axiom = true;
        let loc = node_loc(system, nodes, idx, file_idx);
        let mut msg = MsgBuf::empty();
        msg.put(b"unchecked `(axiom ...)` proof step in `");
        msg.put(thm_name);
        msg.put(b"`");
        state.emit(cfg, 2, loc, thm_name, msg);
        return;
    }
    let mut c = n.first;
    while c != NO_NODE {
        scan_proof_for_axioms(
            system,
            nodes,
            c,
            file_idx,
            thm_name,
            cfg,
            state,
            found_axiom,
            depth + 1,
        );
        c = match nodes.get(system, c) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn walk_body(
    system: &mut System,
    nodes: &mut Nodes,
    idx: u32,
    file_idx: usize,
    func_idx: usize,
    func_name: &[u8],
    cfg: &Config,
    state: &mut AuditState,
    depth: u32,
) {
    if depth > 96 || idx == NO_NODE {
        return;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return,
    };
    if n.kind != Kind::List {
        return;
    }
    if n.bracket == Bracket::Round && n.children > 0 {
        let head = match nodes.child(system, idx, 0) {
            Ok(Some(h)) => h,
            _ => NO_NODE,
        };
        let mut hbuf = [0u8; 64];
        if let Some(hl) = node_sym(system, nodes, head, &mut hbuf) {
            let hs = &hbuf[..hl];
            if hs == b"unsafe" {
                state.funcs[func_idx].unsafe_count += 1;
                if let Ok(Some(arg1)) = nodes.child(system, idx, 1)
                    && let Some(ig_val) = map_lookup(system, nodes, arg1, b":ignore")
                {
                    let mut ig_sp = false;
                    let mut ig_tp = false;
                    scan_ignore_flags(system, nodes, ig_val, &mut ig_sp, &mut ig_tp);
                    if ig_sp {
                        state.funcs[func_idx].ignore_spatial = true;
                    }
                    if ig_tp {
                        state.funcs[func_idx].ignore_temporal = true;
                    }
                    let loc = node_loc(system, nodes, idx, file_idx);
                    let mut msg = MsgBuf::empty();
                    msg.put(b"`(unsafe {:ignore ...})` in `");
                    msg.put(func_name);
                    msg.put(b"`");
                    state.emit(cfg, 3, loc, func_name, msg);
                }
            } else if hs == b"asm" || hs == b"asm-global" || hs == b"asm-text" {
                state.funcs[func_idx].has_asm = true;
                let loc = node_loc(system, nodes, idx, file_idx);
                let mut msg = MsgBuf::empty();
                msg.put(b"inline assembly `(");
                msg.put(hs);
                msg.put(b" ...)` in `");
                msg.put(func_name);
                msg.put(b"`");
                state.emit(cfg, 4, loc, func_name, msg);
            } else if hs == b"extern" {
                state.funcs[func_idx].calls_extern = true;
                let loc = node_loc(system, nodes, idx, file_idx);
                let mut msg = MsgBuf::empty();
                msg.put(b"`(extern ...)` inside `");
                msg.put(func_name);
                msg.put(b"`");
                state.emit(cfg, 4, loc, func_name, msg);
            } else if state.call_count < MAX_CALLS {
                state.calls[state.call_count] = CallSite {
                    func_idx: func_idx as u16,
                    callee: Name::from_slice(hs),
                };
                state.call_count += 1;
            }
        }
    }
    let mut c = n.first;
    while c != NO_NODE {
        walk_body(
            system,
            nodes,
            c,
            file_idx,
            func_idx,
            func_name,
            cfg,
            state,
            depth + 1,
        );
        c = match nodes.get(system, c) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
    }
}
