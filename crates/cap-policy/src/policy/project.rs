// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use super::ingest::scan_flags_in_subtree;
use super::lisp::{
    contains_bytes, ends_with, map_lookup, map_lookup_key_node, node_bool, node_int, node_is_sym,
    node_loc, node_sym, node_text,
};
use super::state::{
    AuditState, CompSource, Config, MAX_COMP_SOURCES, MAX_NAME, MAX_PATH, MAX_UNSAFE_REGIONS,
    MAX_VERDICTS, MsgBuf, Name, PathBuf, VerdictInfo,
};

pub(super) fn check_sources_for_asm(
    system: &mut System,
    nodes: &mut Nodes,
    sources_idx: u32,
    comp_name: &[u8],
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) {
    let n = match nodes.get(system, sources_idx) {
        Ok(v) => v,
        Err(_) => return,
    };
    if n.kind != Kind::List {
        return;
    }
    let mut c = n.first;
    while c != NO_NODE {
        let cn = match nodes.get(system, c) {
            Ok(v) => v,
            Err(_) => break,
        };
        let path_node = if cn.kind == Kind::List && cn.bracket == Bracket::Curly {
            map_lookup(system, nodes, c, b":path").unwrap_or(NO_NODE)
        } else {
            c
        };
        if path_node != NO_NODE {
            let mut pbuf = [0u8; MAX_PATH];
            if let Some(pl) = node_text(system, nodes, path_node, &mut pbuf) {
                let ps = &pbuf[..pl];
                if !comp_name.is_empty() && state.comp_source_count < MAX_COMP_SOURCES {
                    state.comp_sources[state.comp_source_count] = CompSource {
                        compartment: Name::from_slice(comp_name),
                        path: PathBuf::from_slice(ps),
                    };
                    state.comp_source_count += 1;
                }
                if ends_with(ps, b".S") || ends_with(ps, b".s") {
                    let loc = node_loc(system, nodes, path_node, file_idx);
                    let mut msg = MsgBuf::empty();
                    msg.put(b"assembly source `");
                    msg.put(ps);
                    msg.put(b"` in manifest");
                    state.emit(cfg, 4, loc, comp_name, msg);
                }
            }
        }
        c = cn.next;
    }
}

pub(super) fn classify_verdict_word(raw: &[u8], passing: &mut bool, failing: &mut bool) {
    let w = if !raw.is_empty() && raw[0] == b':' {
        &raw[1..]
    } else {
        raw
    };
    if w == b"proven" || w == b"pass" || w == b"passed" || w == b"ok" || w == b"valid" {
        *passing = true;
    } else if w == b"unproven"
        || w == b"violation"
        || w == b"fail"
        || w == b"failed"
        || w == b"rejected"
        || w == b"error"
    {
        *failing = true;
    }
}

pub(super) fn handle_compartment(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) {
    let name_node = match nodes.child(system, root, 1) {
        Ok(Some(v)) => v,
        _ => return,
    };
    let mut cbuf = [0u8; MAX_NAME];
    let clen = match node_text(system, nodes, name_node, &mut cbuf) {
        Some(l) => l,
        None => return,
    };
    let cname = &cbuf[..clen];
    let body = match nodes.child(system, root, 2) {
        Ok(Some(v)) => v,
        _ => return,
    };
    scan_flags_in_subtree(system, nodes, body, file_idx, cfg, state, 0);

    if let Some(srcs) = map_lookup(system, nodes, body, b":sources") {
        check_sources_for_asm(system, nodes, srcs, cname, file_idx, cfg, state);
    }

    if let Some((knode, budget_val)) = map_lookup_key_node(system, nodes, body, b":unsafe-regions")
        && let Some(b) = node_int(system, nodes, budget_val)
        && b >= 0
    {
        state.has_unsafe_budget = true;
        state.unsafe_budget = b as u64;
        state.budget_loc = node_loc(system, nodes, knode, file_idx);
    }

    let mut has_no_ambient = false;
    if let Some(defs) = map_lookup(system, nodes, body, b":defines")
        && list_has_define(system, nodes, defs, b"CHERIOT_NO_AMBIENT_MALLOC")
    {
        has_no_ambient = true;
    }
    if let Some(flags) = map_lookup(system, nodes, body, b":flags")
        && list_has_define(system, nodes, flags, b"CHERIOT_NO_AMBIENT_MALLOC")
    {
        has_no_ambient = true;
    }
    if let Some(v) = map_lookup(system, nodes, body, b":no-ambient-malloc")
        && node_bool(system, nodes, v) == Some(true)
    {
        has_no_ambient = true;
    }
    if let Some(v) = map_lookup(system, nodes, body, b":ambient-malloc")
        && node_bool(system, nodes, v) == Some(false)
    {
        has_no_ambient = true;
    }
    if !is_core_compartment(cname) && !has_no_ambient {
        let loc = node_loc(system, nodes, root, file_idx);
        let mut msg = MsgBuf::empty();
        msg.put(b"compartment `");
        msg.put(cname);
        msg.put(b"` lacks `-DCHERIOT_NO_AMBIENT_MALLOC`");
        state.emit(cfg, 9, loc, cname, msg);
    }

    if let Some((knode, mmio_val)) = map_lookup_key_node(system, nodes, body, b":mmio") {
        let empty_or_false = node_bool(system, nodes, mmio_val) == Some(false)
            || match nodes.get(system, mmio_val) {
                Ok(v) => v.kind == Kind::List && v.children == 0,
                Err(_) => false,
            };
        if !empty_or_false {
            let loc = node_loc(system, nodes, knode, file_idx);
            let mut msg = MsgBuf::empty();
            msg.put(b"compartment `");
            msg.put(cname);
            msg.put(b"` requests raw `:mmio` access");
            state.emit(cfg, 9, loc, cname, msg);
        }
    }
    if let Some((knode, dev_val)) = map_lookup_key_node(system, nodes, body, b":devices") {
        let empty_or_false = node_bool(system, nodes, dev_val) == Some(false)
            || match nodes.get(system, dev_val) {
                Ok(v) => v.kind == Kind::List && v.children == 0,
                Err(_) => false,
            };
        if !empty_or_false {
            let loc = node_loc(system, nodes, knode, file_idx);
            let mut msg = MsgBuf::empty();
            msg.put(b"compartment `");
            msg.put(cname);
            msg.put(b"` requests raw `:devices` access");
            state.emit(cfg, 9, loc, cname, msg);
        }
    }
    if let Some(shared) = map_lookup(system, nodes, body, b":shared-objects")
        && let Ok(sn) = nodes.get(system, shared)
        && sn.kind == Kind::List
    {
        let mut c = sn.first;
        while c != NO_NODE {
            if !is_readonly_shared_obj(system, nodes, c) {
                let loc = node_loc(system, nodes, c, file_idx);
                let mut msg = MsgBuf::empty();
                msg.put(b"compartment `");
                msg.put(cname);
                msg.put(b"` requests writable shared object");
                if let Some(on) = map_lookup(system, nodes, c, b":name") {
                    let mut obuf = [0u8; MAX_NAME];
                    if let Some(ol) = node_text(system, nodes, on, &mut obuf) {
                        msg.put(b" `");
                        msg.put(&obuf[..ol]);
                        msg.put(b"`");
                    }
                }
                state.emit(cfg, 9, loc, cname, msg);
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
    }
}

pub(super) fn handle_facts_form(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) {
    state.has_facts_input = true;
    let rel_node = match nodes.child(system, root, 1) {
        Ok(Some(v)) => v,
        _ => return,
    };
    let mut rbuf = [0u8; 64];
    let rlen = match node_sym(system, nodes, rel_node, &mut rbuf) {
        Some(l) => l,
        None => return,
    };
    let rel = &rbuf[..rlen];
    let mut cur = match nodes.get(system, rel_node) {
        Ok(v) => v.next,
        Err(_) => NO_NODE,
    };
    while cur != NO_NODE {
        if rel == b"verdict" {
            record_verdict_row(system, nodes, cur, state);
        } else if rel == b"unsafe_region" {
            record_unsafe_region_row(system, nodes, cur, state);
        } else if rel == b"compilation" {
            scan_flags_in_subtree(system, nodes, cur, file_idx, cfg, state, 0);
        }
        cur = match nodes.get(system, cur) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
    }
}

pub(super) fn handle_project_container(
    system: &mut System,
    nodes: &mut Nodes,
    root: u32,
    file_idx: usize,
    cfg: &Config,
    state: &mut AuditState,
) {
    scan_flags_in_subtree(system, nodes, root, file_idx, cfg, state, 0);
    let mut c = match nodes.get(system, root) {
        Ok(v) => v.first,
        Err(_) => NO_NODE,
    };
    while c != NO_NODE {
        if let Ok(cn) = nodes.get(system, c)
            && cn.kind == Kind::List
            && cn.bracket == Bracket::Curly
        {
            if let Some(srcs) = map_lookup(system, nodes, c, b":sources") {
                check_sources_for_asm(system, nodes, srcs, b"", file_idx, cfg, state);
            }
            if let Some((knode, budget_val)) =
                map_lookup_key_node(system, nodes, c, b":unsafe-regions")
                && let Some(b) = node_int(system, nodes, budget_val)
                && b >= 0
            {
                state.has_unsafe_budget = true;
                state.unsafe_budget = b as u64;
                state.budget_loc = node_loc(system, nodes, knode, file_idx);
            }
        }
        c = match nodes.get(system, c) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
    }
}

pub(super) fn is_core_compartment(name: &[u8]) -> bool {
    name == b"allocator"
        || name == b"scheduler"
        || name == b"switcher"
        || name == b"loader"
        || name == b"compartment_helpers"
        || name == b"core"
        || name == b"kernel"
}

pub(super) fn is_readonly_shared_obj(system: &mut System, nodes: &mut Nodes, obj_idx: u32) -> bool {
    let n = match nodes.get(system, obj_idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if n.kind != Kind::List || n.bracket != Bracket::Curly {
        return false;
    }
    if let Some(ro) = map_lookup(system, nodes, obj_idx, b":read-only")
        && node_bool(system, nodes, ro) == Some(true)
    {
        return true;
    }
    if let Some(ro) = map_lookup(system, nodes, obj_idx, b":readonly")
        && node_bool(system, nodes, ro) == Some(true)
    {
        return true;
    }
    if let Some(wr) = map_lookup(system, nodes, obj_idx, b":writable")
        && node_bool(system, nodes, wr) == Some(false)
    {
        return true;
    }
    if let Some(perm) = map_lookup(system, nodes, obj_idx, b":permissions") {
        if node_is_sym(system, nodes, perm, b":ro") || node_is_sym(system, nodes, perm, b":r") {
            return true;
        }
        if let Ok(pn) = nodes.get(system, perm)
            && pn.kind == Kind::List
            && pn.children == 1
            && let Ok(Some(p0)) = nodes.child(system, perm, 0)
            && (node_is_sym(system, nodes, p0, b":r") || node_is_sym(system, nodes, p0, b":ro"))
        {
            return true;
        }
    }
    false
}

pub(super) fn list_has_define(system: &mut System, nodes: &mut Nodes, list_idx: u32, needle: &[u8]) -> bool {
    let n = match nodes.get(system, list_idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if n.kind != Kind::List {
        return false;
    }
    let mut c = n.first;
    while c != NO_NODE {
        let mut buf = [0u8; 256];
        if let Some(l) = node_text(system, nodes, c, &mut buf)
            && contains_bytes(&buf[..l], needle)
        {
            return true;
        }
        c = match nodes.get(system, c) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
    }
    false
}

pub(super) fn record_unsafe_region_row(
    system: &mut System,
    nodes: &mut Nodes,
    row_idx: u32,
    state: &mut AuditState,
) {
    let mut fname = Name::empty();
    if let Ok(n) = nodes.get(system, row_idx)
        && n.kind == Kind::List
    {
        if n.bracket == Bracket::Curly {
            let mut fn_node = map_lookup(system, nodes, row_idx, b":function");
            if fn_node.is_none() {
                fn_node = map_lookup(system, nodes, row_idx, b":name");
            }
            if let Some(fn_node) = fn_node {
                let mut fbuf = [0u8; MAX_NAME];
                if let Some(l) = node_text(system, nodes, fn_node, &mut fbuf) {
                    fname = Name::from_slice(&fbuf[..l]);
                }
            }
        } else if n.bracket == Bracket::Square
            && let Ok(Some(c2)) = nodes.child(system, row_idx, 2)
        {
            let mut fbuf = [0u8; MAX_NAME];
            if let Some(l) = node_text(system, nodes, c2, &mut fbuf) {
                fname = Name::from_slice(&fbuf[..l]);
            }
        }
    }
    if state.unsafe_region_count < MAX_UNSAFE_REGIONS {
        state.unsafe_regions[state.unsafe_region_count] = fname;
        state.unsafe_region_count += 1;
    }
}

pub(super) fn record_verdict_row(
    system: &mut System,
    nodes: &mut Nodes,
    row_idx: u32,
    state: &mut AuditState,
) {
    let n = match nodes.get(system, row_idx) {
        Ok(v) => v,
        Err(_) => return,
    };
    if n.kind != Kind::List {
        return;
    }
    let mut fname = [0u8; MAX_NAME];
    let mut flen = 0usize;
    let mut passing = false;
    let mut failing = false;

    if n.bracket == Bracket::Curly {
        let mut fn_node = map_lookup(system, nodes, row_idx, b":function");
        if fn_node.is_none() {
            fn_node = map_lookup(system, nodes, row_idx, b":name");
        }
        if let Some(fn_node) = fn_node
            && let Some(l) = node_text(system, nodes, fn_node, &mut fname)
        {
            flen = l;
        }
        let mut sv = map_lookup(system, nodes, row_idx, b":verdict");
        if sv.is_none() {
            sv = map_lookup(system, nodes, row_idx, b":status");
        }
        if sv.is_none() {
            sv = map_lookup(system, nodes, row_idx, b":result");
        }
        if let Some(sv) = sv {
            let mut sbuf = [0u8; 32];
            if let Some(sl) = node_text(system, nodes, sv, &mut sbuf) {
                classify_verdict_word(&sbuf[..sl], &mut passing, &mut failing);
            }
        }
        if let Some(pv) = map_lookup(system, nodes, row_idx, b":pass")
            && let Some(b) = node_bool(system, nodes, pv)
        {
            if b {
                passing = true;
            } else {
                failing = true;
            }
        }
        if let Some(uv) = map_lookup(system, nodes, row_idx, b":unproved")
            && let Some(u) = node_int(system, nodes, uv)
            && u > 0
        {
            failing = true;
        }
        if !failing
            && let Some(pv) = map_lookup(system, nodes, row_idx, b":proved")
            && let Some(p) = node_int(system, nodes, pv)
            && p > 0
        {
            passing = true;
        }
    } else if n.bracket == Bracket::Square {
        if let Ok(Some(c2)) = nodes.child(system, row_idx, 2)
            && let Some(l) = node_text(system, nodes, c2, &mut fname)
        {
            flen = l;
        }
        if let Ok(Some(c4)) = nodes.child(system, row_idx, 4) {
            let mut sbuf = [0u8; 32];
            if let Some(sl) = node_text(system, nodes, c4, &mut sbuf) {
                classify_verdict_word(&sbuf[..sl], &mut passing, &mut failing);
            }
        } else if let Ok(Some(c1)) = nodes.child(system, row_idx, 1) {
            if let Ok(Some(c0)) = nodes.child(system, row_idx, 0)
                && flen == 0
                && let Some(l) = node_text(system, nodes, c0, &mut fname)
            {
                flen = l;
            }
            let mut sbuf = [0u8; 32];
            if let Some(sl) = node_text(system, nodes, c1, &mut sbuf) {
                classify_verdict_word(&sbuf[..sl], &mut passing, &mut failing);
            }
        }
    }

    if flen > 0 && state.verdict_count < MAX_VERDICTS {
        state.verdicts[state.verdict_count] = VerdictInfo {
            func: Name::from_slice(&fname[..flen]),
            passing,
            failing,
        };
        state.verdict_count += 1;
    }
}
