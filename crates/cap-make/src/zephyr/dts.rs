// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::text::words::copy;
use crate::plan::Operation;
use crate::print::Out;
use crate::problem::Problems;
use crate::resolve::Resolved;
use crate::value::{NONE, Shape, Stop, Store};
use super::kconfig::{
    int_key, is_alnum, open_write, strip_colon, to_token, to_upper_token,
};

const ID_BUF: usize = 160;
const MAX_COMPATS: usize = 64;
const MAX_DTS_NODES: usize = 64;

fn dts_full_name(path: &[u8]) -> &[u8] {
    if path == b"/" {
        return b"/";
    }
    let mut i = path.len();
    while i > 0 {
        i -= 1;
        if path[i] == b'/' {
            return &path[i + 1..];
        }
    }
    path
}

fn dts_node_id(path: &[u8], out: &mut [u8; ID_BUF]) -> usize {
    let mut n = copy(out, b"DT_N");
    if path == b"/" {
        return n;
    }
    let mut i = 0;
    while i < path.len() && n + 4 < ID_BUF {
        if path[i] == b'/' {
            n += copy(&mut out[n..], b"_S_");
        } else if is_alnum(path[i]) {
            out[n] = path[i];
            n += 1;
        } else {
            out[n] = b'_';
            n += 1;
        }
        i += 1;
    }
    n
}

fn dts_parent_path(path: &[u8]) -> &[u8] {
    if path == b"/" || path.is_empty() {
        return b"";
    }
    let mut i = path.len();
    while i > 0 {
        i -= 1;
        if path[i] == b'/' {
            return if i == 0 { b"/" } else { &path[..i] };
        }
    }
    b""
}

fn dts_status(store: &Store, node: u32) -> &[u8] {
    let s = store.lookup(node, b":status");
    if s != NONE && store.shape(s) == Shape::Text {
        store.text(s)
    } else {
        b"okay"
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_child_foreach(
    system: &mut System,
    out: &mut Out,
    nid: &[u8],
    ids: &[[u8; ID_BUF]; MAX_DTS_NODES],
    id_lens: &[usize; MAX_DTS_NODES],
    children: &[usize; MAX_DTS_NODES],
    ch_count: usize,
    okay_only: bool,
    store: &Store,
    nodes: &[u32; MAX_DTS_NODES],
) {
    let base: &[u8] = if okay_only {
        b"_FOREACH_CHILD_STATUS_OKAY"
    } else {
        b"_FOREACH_CHILD"
    };
    let forms: [(&[u8], bool, bool); 4] = [
        (b"(fn)", false, false),
        (b"_SEP(fn, sep)", true, false),
        (b"_VARGS(fn, ...)", false, true),
        (b"_SEP_VARGS(fn, sep, ...)", true, true),
    ];
    let mut fi = 0;
    while fi < forms.len() {
        out.put(system, b"#define ");
        out.put(system, nid);
        out.put(system, base);
        out.put(system, forms[fi].0);
        let mut emitted = 0usize;
        let mut k = 0;
        while k < ch_count {
            let cidx = children[k];
            if !okay_only || dts_status(store, nodes[cidx]) == b"okay" {
                if emitted > 0 && forms[fi].1 {
                    out.put(system, b" DT_DEBRACKET_INTERNAL sep");
                }
                out.put(system, b" fn(");
                out.put(system, &ids[cidx][..id_lens[cidx]]);
                if forms[fi].2 {
                    out.put(system, b", __VA_ARGS__)");
                } else {
                    out.put(system, b")");
                }
                emitted += 1;
            }
            k += 1;
        }
        out.put(system, b"\n");
        fi += 1;
    }
}

fn emit_define(system: &mut System, out: &mut Out, prefix: &[u8], suffix: &[u8], value: &[u8]) {
    out.put(system, b"#define ");
    out.put(system, prefix);
    out.put(system, suffix);
    out.put(system, b" ");
    out.put(system, value);
    out.put(system, b"\n");
}

fn emit_define_num(system: &mut System, out: &mut Out, prefix: &[u8], suffix: &[u8], val: u64) {
    let mut nb = [0u8; 24];
    let nn = decimal(val, &mut nb);
    emit_define(system, out, prefix, suffix, &nb[..nn]);
}

fn emit_int_array_prop(
    system: &mut System,
    out: &mut Out,
    store: &Store,
    node_id: &[u8],
    prop_tok: &[u8],
    vec: u32,
) {
    let mut pref = [0u8; 224];
    let mut pl = copy(&mut pref, node_id);
    pl += copy(&mut pref[pl..], b"_P_");
    pl += copy(&mut pref[pl..], prop_tok);
    let p = &pref[..pl];

    out.put(system, b"#define ");
    out.put(system, p);
    out.put(system, b" {");
    let mut e = store.first(vec);
    let mut count = 0u64;
    while e != NONE {
        if count > 0 {
            out.put(system, b", ");
        }
        if store.get(e).negative {
            out.put(system, b"-");
        }
        out.number(system, store.get(e).value);
        count += 1;
        e = store.next(e);
    }
    out.put(system, b"}\n");

    let mut e = store.first(vec);
    let mut idx = 0u64;
    while e != NONE {
        let mut idx_buf = [0u8; 32];
        let mut il = copy(&mut idx_buf, b"_IDX_");
        il += decimal(idx, &mut idx_buf[il..]);
        let mut ip = [0u8; 256];
        let mut ipl = copy(&mut ip, p);
        ipl += copy(&mut ip[ipl..], &idx_buf[..il]);
        let ip = &ip[..ipl];
        emit_define(system, out, ip, b"_EXISTS", b"1");
        out.put(system, b"#define ");
        out.put(system, ip);
        out.put(system, b" ");
        if store.get(e).negative {
            out.put(system, b"-");
        }
        out.number(system, store.get(e).value);
        out.put(system, b"\n");
        idx += 1;
        e = store.next(e);
    }
    emit_define_num(system, out, p, b"_LEN", count);
    emit_define(system, out, p, b"_EXISTS", b"1");
}

fn emit_string_array_prop(
    system: &mut System,
    out: &mut Out,
    store: &Store,
    node_id: &[u8],
    prop_tok: &[u8],
    vec: u32,
) {
    let mut pref = [0u8; 224];
    let mut pl = copy(&mut pref, node_id);
    pl += copy(&mut pref[pl..], b"_P_");
    pl += copy(&mut pref[pl..], prop_tok);
    let p = &pref[..pl];

    out.put(system, b"#define ");
    out.put(system, p);
    out.put(system, b" {");
    let mut e = store.first(vec);
    let mut count = 0u64;
    while e != NONE {
        if count > 0 {
            out.put(system, b", ");
        }
        out.string(system, store.text(e));
        count += 1;
        e = store.next(e);
    }
    out.put(system, b"}\n");

    let mut e = store.first(vec);
    let mut idx = 0u64;
    while e != NONE {
        let val = store.text(e);
        let mut idx_buf = [0u8; 32];
        let mut il = copy(&mut idx_buf, b"_IDX_");
        il += decimal(idx, &mut idx_buf[il..]);
        let mut ip = [0u8; 256];
        let mut ipl = copy(&mut ip, p);
        ipl += copy(&mut ip[ipl..], &idx_buf[..il]);
        let ip = &ip[..ipl];
        let mut tok = [0u8; 128];
        let tl = to_token(val, &mut tok);
        let mut utok = [0u8; 128];
        let ul = to_upper_token(val, &mut utok);

        emit_define(system, out, ip, b"_EXISTS", b"1");
        out.put(system, b"#define ");
        out.put(system, ip);
        out.put(system, b" ");
        out.string(system, val);
        out.put(system, b"\n");
        emit_define(system, out, ip, b"_STRING_UNQUOTED", val);
        emit_define(system, out, ip, b"_STRING_TOKEN", &tok[..tl]);
        emit_define(system, out, ip, b"_STRING_UPPER_TOKEN", &utok[..ul]);
        idx += 1;
        e = store.next(e);
    }

    let variants: [(&[u8], &[u8], bool, bool); 4] = [
        (b"_FOREACH_PROP_ELEM(fn)", b"", false, false),
        (b"_FOREACH_PROP_ELEM_SEP(fn, sep)", b"", true, false),
        (
            b"_FOREACH_PROP_ELEM_VARGS(fn, ...)",
            b", __VA_ARGS__",
            false,
            true,
        ),
        (
            b"_FOREACH_PROP_ELEM_SEP_VARGS(fn, sep, ...)",
            b", __VA_ARGS__",
            true,
            true,
        ),
    ];
    let mut vi = 0;
    while vi < variants.len() {
        out.put(system, b"#define ");
        out.put(system, p);
        out.put(system, variants[vi].0);
        let mut k = 0u64;
        while k < count {
            if k > 0 && variants[vi].2 {
                out.put(system, b" DT_DEBRACKET_INTERNAL sep");
            }
            out.put(system, b" fn(");
            out.put(system, node_id);
            out.put(system, b", ");
            out.put(system, prop_tok);
            out.put(system, b", ");
            out.number(system, k);
            if variants[vi].3 {
                out.put(system, variants[vi].1);
            }
            out.put(system, b")");
            k += 1;
        }
        out.put(system, b"\n");
        vi += 1;
    }
    emit_define_num(system, out, p, b"_LEN", count);
    emit_define(system, out, p, b"_EXISTS", b"1");
}

fn emit_string_prop(
    system: &mut System,
    out: &mut Out,
    node_id: &[u8],
    prop_tok: &[u8],
    val: &[u8],
) {
    let mut pref = [0u8; 224];
    let mut pl = copy(&mut pref, node_id);
    pl += copy(&mut pref[pl..], b"_P_");
    pl += copy(&mut pref[pl..], prop_tok);
    let p = &pref[..pl];
    let mut tok = [0u8; 128];
    let tl = to_token(val, &mut tok);
    let mut utok = [0u8; 128];
    let ul = to_upper_token(val, &mut utok);

    out.put(system, b"#define ");
    out.put(system, p);
    out.put(system, b" ");
    out.string(system, val);
    out.put(system, b"\n");
    emit_define(system, out, p, b"_STRING_UNQUOTED", val);
    emit_define(system, out, p, b"_STRING_TOKEN", &tok[..tl]);
    emit_define(system, out, p, b"_STRING_UPPER_TOKEN", &utok[..ul]);
    out.put(system, b"#define ");
    out.put(system, p);
    out.put(system, b"_IDX_0 ");
    out.string(system, val);
    out.put(system, b"\n");
    emit_define(system, out, p, b"_IDX_0_EXISTS", b"1");
    emit_define(system, out, p, b"_IDX_0_STRING_UNQUOTED", val);
    emit_define(system, out, p, b"_IDX_0_STRING_TOKEN", &tok[..tl]);
    emit_define(system, out, p, b"_IDX_0_STRING_UPPER_TOKEN", &utok[..ul]);
    out.put(system, b"#define ");
    out.put(system, p);
    out.put(system, b"_IDX_0_ENUM_VAL_");
    out.put(system, &tok[..tl]);
    out.put(system, b"_EXISTS 1\n");
    out.put(system, b"#define ");
    out.put(system, p);
    out.put(system, b"_FOREACH_PROP_ELEM(fn) fn(");
    out.put(system, node_id);
    out.put(system, b", ");
    out.put(system, prop_tok);
    out.put(system, b", 0)\n");
    out.put(system, b"#define ");
    out.put(system, p);
    out.put(system, b"_FOREACH_PROP_ELEM_SEP(fn, sep) fn(");
    out.put(system, node_id);
    out.put(system, b", ");
    out.put(system, prop_tok);
    out.put(system, b", 0)\n");
    out.put(system, b"#define ");
    out.put(system, p);
    out.put(system, b"_FOREACH_PROP_ELEM_VARGS(fn, ...) fn(");
    out.put(system, node_id);
    out.put(system, b", ");
    out.put(system, prop_tok);
    out.put(system, b", 0, __VA_ARGS__)\n");
    out.put(system, b"#define ");
    out.put(system, p);
    out.put(system, b"_FOREACH_PROP_ELEM_SEP_VARGS(fn, sep, ...) fn(");
    out.put(system, node_id);
    out.put(system, b", ");
    out.put(system, prop_tok);
    out.put(system, b", 0, __VA_ARGS__)\n");
    emit_define(system, out, p, b"_LEN", b"1");
    emit_define(system, out, p, b"_EXISTS", b"1");
}

fn find_dts_node(
    store: &Store,
    nodes: &[u32; MAX_DTS_NODES],
    count: usize,
    target: &[u8],
) -> Option<usize> {
    let mut i = 0;
    while i < count {
        let p = store.lookup(nodes[i], b":path");
        if p != NONE && store.text(p) == target {
            return Some(i);
        }
        let lbl = store.lookup(nodes[i], b":label");
        if lbl != NONE && store.text(lbl) == target {
            return Some(i);
        }
        let lbls = store.lookup(nodes[i], b":labels");
        if lbls != NONE {
            let mut e = store.first(lbls);
            while e != NONE {
                if store.text(e) == target {
                    return Some(i);
                }
                e = store.next(e);
            }
        }
        i += 1;
    }
    None
}

pub(super) fn generate_dts(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    resolved: &Resolved,
    op: &Operation,
) -> Result<bool, Stop> {
    let path = op.outputs.get(0);
    let dts = if resolved.board != NONE {
        store.lookup(Resolved::body(store, resolved.board), b":dts")
    } else {
        NONE
    };
    let file = match open_write(system, store, problems, op, path) {
        Some(f) => f,
        None => return Ok(false),
    };
    let mut out = Out::new(file);
    out.put(
        system,
        b"/* Generated by cap-make from board :dts (Cap LISP devicetree). */\n",
    );
    out.put(
        system,
        b"#define DT_DEBRACKET_INTERNAL(...) __VA_ARGS__\n\n",
    );

    if dts == NONE {
        out.flush(system);
        let ok = !out.failed;
        system.close(file);
        return Ok(ok);
    }

    let mut nodes = [NONE; MAX_DTS_NODES];
    let mut count = 0usize;
    let list = store.lookup(dts, b":nodes");
    if list != NONE {
        let mut e = store.first(list);
        while e != NONE {
            if count >= MAX_DTS_NODES {
                system.close(file);
                return Err(Stop::Full);
            }
            nodes[count] = e;
            count += 1;
            e = store.next(e);
        }
    }

    let mut ids = [[0u8; ID_BUF]; MAX_DTS_NODES];
    let mut id_lens = [0usize; MAX_DTS_NODES];
    let mut i = 0;
    while i < count {
        let p = store.lookup(nodes[i], b":path");
        let pt = if p != NONE { store.text(p) } else { b"/" };
        id_lens[i] = dts_node_id(pt, &mut ids[i]);
        i += 1;
    }

    let mut compats = [[0u8; 96]; MAX_COMPATS];
    let mut compat_lens = [0usize; MAX_COMPATS];
    let mut compat_nodes = [[0usize; MAX_DTS_NODES]; MAX_COMPATS];
    let mut compat_counts = [0usize; MAX_COMPATS];
    let mut compat_total = 0usize;

    let mut i = 0;
    while i < count {
        let node = nodes[i];
        let pnode = store.lookup(node, b":path");
        let npath = if pnode != NONE {
            store.text(pnode)
        } else {
            b"/"
        };
        let nid = &ids[i][..id_lens[i]];
        let fname = dts_full_name(npath);
        let status = dts_status(store, node);
        let is_okay = status == b"okay";

        out.put(system, b"/* Node ");
        out.number(system, i as u64);
        out.put(system, b": ");
        out.put(system, npath);
        out.put(system, b" */\n");

        out.put(system, b"#define ");
        out.put(system, nid);
        out.put(system, b"_PATH ");
        out.string(system, npath);
        out.put(system, b"\n");

        out.put(system, b"#define ");
        out.put(system, nid);
        out.put(system, b"_FULL_NAME ");
        out.string(system, fname);
        out.put(system, b"\n");
        emit_define(system, &mut out, nid, b"_FULL_NAME_UNQUOTED", fname);
        let mut ftok = [0u8; 128];
        let ftl = to_token(fname, &mut ftok);
        let mut futok = [0u8; 128];
        let ful = to_upper_token(fname, &mut futok);
        emit_define(system, &mut out, nid, b"_FULL_NAME_TOKEN", &ftok[..ftl]);
        emit_define(
            system,
            &mut out,
            nid,
            b"_FULL_NAME_UPPER_TOKEN",
            &futok[..ful],
        );

        let ppath = dts_parent_path(npath);
        if !ppath.is_empty()
            && let Some(pidx) = find_dts_node(store, &nodes, count, ppath)
        {
            emit_define(
                system,
                &mut out,
                nid,
                b"_PARENT",
                &ids[pidx][..id_lens[pidx]],
            );
            let mut cidx = 0u64;
            let mut k = 0;
            while k < i {
                let kp = store.lookup(nodes[k], b":path");
                if kp != NONE && dts_parent_path(store.text(kp)) == ppath {
                    cidx += 1;
                }
                k += 1;
            }
            emit_define_num(system, &mut out, nid, b"_CHILD_IDX", cidx);
        }

        let mut lcnt = 0u64;
        let lbl = store.lookup(node, b":label");
        let lbls = store.lookup(node, b":labels");
        if lbl != NONE {
            lcnt += 1;
        }
        if lbls != NONE {
            let mut e = store.first(lbls);
            while e != NONE {
                lcnt += 1;
                e = store.next(e);
            }
        }
        emit_define_num(system, &mut out, nid, b"_NODELABEL_NUM", lcnt);
        out.put(system, b"#define ");
        out.put(system, nid);
        out.put(system, b"_FOREACH_NODELABEL(fn)");
        if lbl != NONE {
            out.put(system, b" fn(");
            out.put(system, store.text(lbl));
            out.put(system, b")");
        }
        if lbls != NONE {
            let mut e = store.first(lbls);
            while e != NONE {
                out.put(system, b" fn(");
                out.put(system, store.text(e));
                out.put(system, b")");
                e = store.next(e);
            }
        }
        out.put(system, b"\n#define ");
        out.put(system, nid);
        out.put(system, b"_FOREACH_NODELABEL_VARGS(fn, ...)");
        if lbl != NONE {
            out.put(system, b" fn(");
            out.put(system, store.text(lbl));
            out.put(system, b", __VA_ARGS__)");
        }
        if lbls != NONE {
            let mut e = store.first(lbls);
            while e != NONE {
                out.put(system, b" fn(");
                out.put(system, store.text(e));
                out.put(system, b", __VA_ARGS__)");
                e = store.next(e);
            }
        }
        out.put(system, b"\n");

        out.put(system, b"#define ");
        out.put(system, nid);
        out.put(system, b"_FOREACH_ANCESTOR(fn)");
        let mut cur = dts_parent_path(npath);
        while !cur.is_empty() {
            if let Some(aidx) = find_dts_node(store, &nodes, count, cur) {
                out.put(system, b" fn(");
                out.put(system, &ids[aidx][..id_lens[aidx]]);
                out.put(system, b")");
            }
            cur = dts_parent_path(cur);
        }
        out.put(system, b"\n");

        let mut children = [0usize; MAX_DTS_NODES];
        let mut ch_count = 0usize;
        let mut ch_okay = 0usize;
        let mut k = 0;
        while k < count {
            if k != i {
                let kp = store.lookup(nodes[k], b":path");
                if kp != NONE && dts_parent_path(store.text(kp)) == npath {
                    children[ch_count] = k;
                    ch_count += 1;
                    if dts_status(store, nodes[k]) == b"okay" {
                        ch_okay += 1;
                    }
                }
            }
            k += 1;
        }
        emit_define_num(system, &mut out, nid, b"_CHILD_NUM", ch_count as u64);
        emit_define_num(
            system,
            &mut out,
            nid,
            b"_CHILD_NUM_STATUS_OKAY",
            ch_okay as u64,
        );
        emit_child_foreach(
            system, &mut out, nid, &ids, &id_lens, &children, ch_count, false, store, &nodes,
        );
        emit_child_foreach(
            system, &mut out, nid, &ids, &id_lens, &children, ch_count, true, store, &nodes,
        );

        emit_define_num(system, &mut out, nid, b"_ORD", i as u64);
        let mut ord_s = [b'0'; 5];
        let mut tmp = [0u8; 20];
        let tn = decimal(i as u64, &mut tmp);
        let start = 5usize.saturating_sub(tn);
        let mut oi = 0;
        while oi < tn && start + oi < 5 {
            ord_s[start + oi] = tmp[oi];
            oi += 1;
        }
        emit_define(system, &mut out, nid, b"_ORD_STR_SORTABLE", &ord_s);

        out.put(system, b"#define ");
        out.put(system, nid);
        out.put(system, b"_REQUIRES_ORDS");
        if !ppath.is_empty()
            && let Some(pidx) = find_dts_node(store, &nodes, count, ppath)
        {
            out.put(system, b" ");
            out.number(system, pidx as u64);
            out.put(system, b",");
        }
        let reqs = store.lookup(node, b":requires");
        if reqs != NONE {
            let mut e = store.first(reqs);
            while e != NONE {
                if let Some(ridx) = find_dts_node(store, &nodes, count, store.text(e)) {
                    out.put(system, b" ");
                    out.number(system, ridx as u64);
                    out.put(system, b",");
                }
                e = store.next(e);
            }
        }
        out.put(system, b"\n");

        emit_define(system, &mut out, nid, b"_EXISTS", b"1");
        if lbl != NONE {
            let mut ltok = [0u8; 128];
            let ltl = to_token(store.text(lbl), &mut ltok);
            emit_define(system, &mut out, b"DT_N_NODELABEL_", &ltok[..ltl], nid);
        }
        if lbls != NONE {
            let mut e = store.first(lbls);
            while e != NONE {
                let mut ltok = [0u8; 128];
                let ltl = to_token(store.text(e), &mut ltok);
                emit_define(system, &mut out, b"DT_N_NODELABEL_", &ltok[..ltl], nid);
                e = store.next(e);
            }
        }

        let comp = store.lookup(node, b":compatible");
        if comp != NONE {
            let mut e = store.first(comp);
            while e != NONE {
                let mut ctok = [0u8; 96];
                let ctl = to_token(store.text(e), &mut ctok);
                let mut msuf = [0u8; 128];
                let mut ml = copy(&mut msuf, b"_COMPAT_MATCHES_");
                ml += copy(&mut msuf[ml..], &ctok[..ctl]);
                emit_define(system, &mut out, nid, &msuf[..ml], b"1");

                if is_okay {
                    let mut found = None;
                    let mut ci = 0;
                    while ci < compat_total {
                        if compat_lens[ci] == ctl && compats[ci][..ctl] == ctok[..ctl] {
                            found = Some(ci);
                            break;
                        }
                        ci += 1;
                    }
                    let ci = match found {
                        Some(x) => x,
                        None => {
                            let x = compat_total;
                            if x < MAX_COMPATS {
                                compats[x][..ctl].copy_from_slice(&ctok[..ctl]);
                                compat_lens[x] = ctl;
                                compat_total += 1;
                            }
                            x
                        }
                    };
                    if ci < MAX_COMPATS {
                        let inst = compat_counts[ci];
                        if inst < MAX_DTS_NODES {
                            compat_nodes[ci][inst] = i;
                            compat_counts[ci] += 1;
                        }
                        let mut ipref = [0u8; 160];
                        let mut ipl = copy(&mut ipref, b"DT_N_INST_");
                        ipl += decimal(inst as u64, &mut ipref[ipl..]);
                        ipl += copy(&mut ipref[ipl..], b"_");
                        ipl += copy(&mut ipref[ipl..], &ctok[..ctl]);
                        emit_define(system, &mut out, &ipref[..ipl], b"", nid);
                    }
                }
                e = store.next(e);
            }
            emit_string_array_prop(system, &mut out, store, nid, b"compatible", comp);
        }

        let mut ssuf = [0u8; 64];
        let mut sl = copy(&mut ssuf, b"_STATUS_");
        sl += copy(&mut ssuf[sl..], status);
        emit_define(system, &mut out, nid, &ssuf[..sl], b"1");
        emit_string_prop(system, &mut out, nid, b"status", status);

        let reg = store.lookup(node, b":reg");
        let reg_names = store.lookup(node, b":reg-names");
        let mut reg_vals = [0u64; 32];
        let mut reg_len = 0usize;
        if reg != NONE {
            let mut e = store.first(reg);
            while e != NONE && reg_len < 32 {
                reg_vals[reg_len] = store.get(e).value;
                reg_len += 1;
                e = store.next(e);
            }
        }
        let pairs = reg_len / 2;
        emit_define_num(system, &mut out, nid, b"_REG_NUM", pairs as u64);
        let mut rn = if reg_names != NONE {
            store.first(reg_names)
        } else {
            NONE
        };
        let mut pi = 0usize;
        while pi < pairs {
            let addr = reg_vals[pi * 2];
            let sz = reg_vals[pi * 2 + 1];
            let mut rpref = [0u8; 224];
            let mut rl = copy(&mut rpref, nid);
            rl += copy(&mut rpref[rl..], b"_REG_IDX_");
            rl += decimal(pi as u64, &mut rpref[rl..]);
            emit_define(system, &mut out, &rpref[..rl], b"_EXISTS", b"1");
            emit_define_num(system, &mut out, &rpref[..rl], b"_VAL_ADDRESS", addr);
            emit_define_num(system, &mut out, &rpref[..rl], b"_VAL_SIZE", sz);
            if rn != NONE {
                let mut ntok = [0u8; 64];
                let ntl = to_token(store.text(rn), &mut ntok);
                let mut npref = [0u8; 224];
                let mut nl = copy(&mut npref, nid);
                nl += copy(&mut npref[nl..], b"_REG_NAME_");
                nl += copy(&mut npref[nl..], &ntok[..ntl]);
                emit_define(system, &mut out, &npref[..nl], b"_EXISTS", b"1");
                emit_define_num(system, &mut out, &npref[..nl], b"_VAL_ADDRESS", addr);
                emit_define_num(system, &mut out, &npref[..nl], b"_VAL_SIZE", sz);
                rn = store.next(rn);
            }
            pi += 1;
        }
        if reg != NONE {
            emit_int_array_prop(system, &mut out, store, nid, b"reg", reg);
        }
        if reg_names != NONE {
            emit_string_array_prop(system, &mut out, store, nid, b"reg_names", reg_names);
        }

        emit_define(system, &mut out, nid, b"_RANGES_NUM", b"0");
        emit_define(system, &mut out, nid, b"_FOREACH_RANGE(fn)", b"");
        emit_define(system, &mut out, nid, b"_PINCTRL_NUM", b"0");

        let irqs = store.lookup(node, b":interrupts");
        let irq_lvl_node = store.lookup(node, b":irq-level");
        let mut irq_cnt = 0u64;
        if irqs != NONE {
            let mut e = store.first(irqs);
            while e != NONE {
                irq_cnt += 1;
                e = store.next(e);
            }
        }
        emit_define_num(system, &mut out, nid, b"_IRQ_NUM", irq_cnt);
        let irq_lvl = if irq_lvl_node != NONE {
            store.get(irq_lvl_node).value
        } else if irq_cnt > 0 {
            1
        } else {
            0
        };
        emit_define_num(system, &mut out, nid, b"_IRQ_LEVEL", irq_lvl);
        if irqs != NONE {
            let mut e = store.first(irqs);
            let mut idx = 0u64;
            let mut flat = [0u64; 64];
            let mut flat_n = 0usize;
            while e != NONE {
                let irq_v = int_key(store, e, b":irq", 0);
                let prio_node = store.lookup(e, b":priority");
                let ctrl_node = store.lookup(e, b":controller");
                let mut ipref = [0u8; 224];
                let mut il = copy(&mut ipref, nid);
                il += copy(&mut ipref[il..], b"_IRQ_IDX_");
                il += decimal(idx, &mut ipref[il..]);
                emit_define(system, &mut out, &ipref[..il], b"_EXISTS", b"1");
                emit_define_num(system, &mut out, &ipref[..il], b"_VAL_irq", irq_v);
                emit_define(system, &mut out, &ipref[..il], b"_VAL_irq_EXISTS", b"1");
                if flat_n < 64 {
                    flat[flat_n] = irq_v;
                    flat_n += 1;
                }
                if prio_node != NONE {
                    let pv = store.get(prio_node).value;
                    emit_define_num(system, &mut out, &ipref[..il], b"_VAL_priority", pv);
                    emit_define(
                        system,
                        &mut out,
                        &ipref[..il],
                        b"_VAL_priority_EXISTS",
                        b"1",
                    );
                    if flat_n < 64 {
                        flat[flat_n] = pv;
                        flat_n += 1;
                    }
                }
                if ctrl_node != NONE
                    && let Some(cidx) = find_dts_node(store, &nodes, count, store.text(ctrl_node))
                {
                    emit_define(
                        system,
                        &mut out,
                        &ipref[..il],
                        b"_CONTROLLER",
                        &ids[cidx][..id_lens[cidx]],
                    );
                }
                idx += 1;
                e = store.next(e);
            }
            let mut pbuf = [0u8; 224];
            let mut pl = copy(&mut pbuf, nid);
            pl += copy(&mut pbuf[pl..], b"_P_interrupts");
            out.put(system, b"#define ");
            out.put(system, &pbuf[..pl]);
            out.put(system, b" {");
            let mut fi = 0;
            while fi < flat_n {
                if fi > 0 {
                    out.put(system, b", ");
                }
                out.number(system, flat[fi]);
                fi += 1;
            }
            out.put(system, b"}\n");
            let mut fi = 0;
            while fi < flat_n {
                let mut ib = [0u8; 240];
                let mut ibl = copy(&mut ib, &pbuf[..pl]);
                ibl += copy(&mut ib[ibl..], b"_IDX_");
                ibl += decimal(fi as u64, &mut ib[ibl..]);
                emit_define(system, &mut out, &ib[..ibl], b"_EXISTS", b"1");
                emit_define_num(system, &mut out, &ib[..ibl], b"", flat[fi]);
                fi += 1;
            }
            emit_define_num(system, &mut out, &pbuf[..pl], b"_LEN", flat_n as u64);
            emit_define(system, &mut out, &pbuf[..pl], b"_EXISTS", b"1");
        }

        let iparent = store.lookup(node, b":interrupt-parent");
        if iparent != NONE
            && let Some(cidx) = find_dts_node(store, &nodes, count, store.text(iparent))
        {
            let cid = &ids[cidx][..id_lens[cidx]];
            let mut pbuf = [0u8; 224];
            let mut pl = copy(&mut pbuf, nid);
            pl += copy(&mut pbuf[pl..], b"_P_interrupt_parent");
            let p = &pbuf[..pl];
            emit_define(system, &mut out, p, b"", cid);
            emit_define(system, &mut out, p, b"_IDX_0", cid);
            emit_define(system, &mut out, p, b"_IDX_0_PH", cid);
            emit_define(system, &mut out, p, b"_IDX_0_EXISTS", b"1");
            emit_define(system, &mut out, p, b"_LEN", b"1");
            emit_define(system, &mut out, p, b"_EXISTS", b"1");
        }

        let props = store.lookup(node, b":props");
        let mut saw_deferred = false;
        let mut saw_wakeup = false;
        let mut saw_pm_auto = false;
        if props != NONE {
            let mut k = store.first(props);
            while k != NONE {
                let v = store.next(k);
                if v == NONE {
                    break;
                }
                let raw_k = strip_colon(store.text(k));
                let mut ptok = [0u8; 96];
                let ptl = to_token(raw_k, &mut ptok);
                let pt = &ptok[..ptl];
                if pt == b"zephyr_deferred_init" {
                    saw_deferred = true;
                } else if pt == b"wakeup_source" {
                    saw_wakeup = true;
                } else if pt == b"zephyr_pm_device_runtime_auto" {
                    saw_pm_auto = true;
                }
                match store.shape(v) {
                    Shape::Integer => {
                        let mut pbuf = [0u8; 224];
                        let mut pl = copy(&mut pbuf, nid);
                        pl += copy(&mut pbuf[pl..], b"_P_");
                        pl += copy(&mut pbuf[pl..], pt);
                        out.put(system, b"#define ");
                        out.put(system, &pbuf[..pl]);
                        out.put(system, b" ");
                        if store.get(v).negative {
                            out.put(system, b"-");
                        }
                        out.number(system, store.get(v).value);
                        out.put(system, b"\n");
                        emit_define(system, &mut out, &pbuf[..pl], b"_EXISTS", b"1");
                    }
                    Shape::Boolean => {
                        let mut pbuf = [0u8; 224];
                        let mut pl = copy(&mut pbuf, nid);
                        pl += copy(&mut pbuf[pl..], b"_P_");
                        pl += copy(&mut pbuf[pl..], pt);
                        emit_define(
                            system,
                            &mut out,
                            &pbuf[..pl],
                            b"",
                            if store.get(v).value != 0 { b"1" } else { b"0" },
                        );
                        emit_define(system, &mut out, &pbuf[..pl], b"_EXISTS", b"1");
                    }
                    Shape::Text => {
                        emit_string_prop(system, &mut out, nid, pt, store.text(v));
                    }
                    Shape::Vector => {
                        let first = store.first(v);
                        if first != NONE && store.shape(first) == Shape::Text {
                            emit_string_array_prop(system, &mut out, store, nid, pt, v);
                        } else {
                            emit_int_array_prop(system, &mut out, store, nid, pt, v);
                        }
                    }
                    _ => {}
                }
                k = store.next(v);
            }
        }
        if !saw_deferred {
            emit_define(system, &mut out, nid, b"_P_zephyr_deferred_init", b"0");
            emit_define(
                system,
                &mut out,
                nid,
                b"_P_zephyr_deferred_init_EXISTS",
                b"1",
            );
        }
        if !saw_wakeup {
            emit_define(system, &mut out, nid, b"_P_wakeup_source", b"0");
            emit_define(system, &mut out, nid, b"_P_wakeup_source_EXISTS", b"1");
        }
        if !saw_pm_auto {
            emit_define(
                system,
                &mut out,
                nid,
                b"_P_zephyr_pm_device_runtime_auto",
                b"0",
            );
            emit_define(
                system,
                &mut out,
                nid,
                b"_P_zephyr_pm_device_runtime_auto_EXISTS",
                b"1",
            );
        }
        out.put(system, b"\n");
        i += 1;
    }

    let chosen = store.lookup(dts, b":chosen");
    if chosen != NONE {
        let mut k = store.first(chosen);
        while k != NONE {
            let v = store.next(k);
            if v == NONE {
                break;
            }
            let mut ctok = [0u8; 96];
            let ctl = to_token(strip_colon(store.text(k)), &mut ctok);
            if let Some(tidx) = find_dts_node(store, &nodes, count, store.text(v)) {
                let mut pref = [0u8; 128];
                let mut pl = copy(&mut pref, b"DT_CHOSEN_");
                pl += copy(&mut pref[pl..], &ctok[..ctl]);
                emit_define(
                    system,
                    &mut out,
                    &pref[..pl],
                    b"",
                    &ids[tidx][..id_lens[tidx]],
                );
                emit_define(system, &mut out, &pref[..pl], b"_EXISTS", b"1");
            }
            k = store.next(v);
        }
        out.put(system, b"\n");
    }

    out.put(system, b"#define DT_FOREACH_HELPER(fn)");
    let mut i = 0;
    while i < count {
        out.put(system, b" fn(");
        out.put(system, &ids[i][..id_lens[i]]);
        out.put(system, b")");
        i += 1;
    }
    out.put(system, b"\n#define DT_FOREACH_OKAY_HELPER(fn)");
    let mut i = 0;
    while i < count {
        if dts_status(store, nodes[i]) == b"okay" {
            out.put(system, b" fn(");
            out.put(system, &ids[i][..id_lens[i]]);
            out.put(system, b")");
        }
        i += 1;
    }
    out.put(system, b"\n#define DT_FOREACH_VARGS_HELPER(fn, ...)");
    let mut i = 0;
    while i < count {
        out.put(system, b" fn(");
        out.put(system, &ids[i][..id_lens[i]]);
        out.put(system, b", __VA_ARGS__)");
        i += 1;
    }
    out.put(system, b"\n#define DT_FOREACH_OKAY_VARGS_HELPER(fn, ...)");
    let mut i = 0;
    while i < count {
        if dts_status(store, nodes[i]) == b"okay" {
            out.put(system, b" fn(");
            out.put(system, &ids[i][..id_lens[i]]);
            out.put(system, b", __VA_ARGS__)");
        }
        i += 1;
    }
    out.put(system, b"\n\n");

    let mut ci = 0;
    while ci < compat_total {
        let ct = &compats[ci][..compat_lens[ci]];
        let cnt = compat_counts[ci];

        out.put(system, b"#define DT_COMPAT_HAS_OKAY_");
        out.put(system, ct);
        out.put(system, b" 1\n");

        out.put(system, b"#define DT_FOREACH_OKAY_");
        out.put(system, ct);
        out.put(system, b"(fn)");
        let mut k = 0;
        while k < cnt {
            let nidx = compat_nodes[ci][k];
            out.put(system, b" fn(");
            out.put(system, &ids[nidx][..id_lens[nidx]]);
            out.put(system, b")");
            k += 1;
        }
        out.put(system, b"\n#define DT_FOREACH_OKAY_VARGS_");
        out.put(system, ct);
        out.put(system, b"(fn, ...)");
        let mut k = 0;
        while k < cnt {
            let nidx = compat_nodes[ci][k];
            out.put(system, b" fn(");
            out.put(system, &ids[nidx][..id_lens[nidx]]);
            out.put(system, b", __VA_ARGS__)");
            k += 1;
        }
        out.put(system, b"\n#define DT_FOREACH_OKAY_INST_");
        out.put(system, ct);
        out.put(system, b"(fn)");
        let mut k = 0;
        while k < cnt {
            out.put(system, b" fn(");
            out.number(system, k as u64);
            out.put(system, b")");
            k += 1;
        }
        out.put(system, b"\n#define DT_FOREACH_OKAY_INST_VARGS_");
        out.put(system, ct);
        out.put(system, b"(fn, ...)");
        let mut k = 0;
        while k < cnt {
            out.put(system, b" fn(");
            out.number(system, k as u64);
            out.put(system, b", __VA_ARGS__)");
            k += 1;
        }
        out.put(system, b"\n");
        ci += 1;
    }

    out.flush(system);
    let ok = !out.failed;
    system.close(file);
    Ok(ok)
}
