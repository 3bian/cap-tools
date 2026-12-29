// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::system::system::System;
use cap_kernel::check::MAX_HYPS;
use cap_kernel::expr::Exprs;
use cap_prove::solver::{ProofBuf, prove};

use super::state::{Loc, MAX_EXPR_BUF};

pub(super) fn basename(path: &[u8]) -> &[u8] {
    let mut i = path.len();
    while i > 0 {
        i -= 1;
        if path[i] == b'/' || path[i] == b'\\' {
            return &path[i + 1..];
        }
    }
    path
}

pub(super) fn collect_pre_hyps(
    system: &mut System,
    nodes: &mut Nodes,
    idx: u32,
    exprs: &mut Exprs,
    hyps: &mut [u16; MAX_HYPS],
    hcount: &mut usize,
    depth: u32,
) {
    if depth > 24 || idx == NO_NODE || *hcount >= MAX_HYPS {
        return;
    }
    if let Ok(n) = nodes.get(system, idx)
        && n.kind == Kind::List
        && n.bracket == Bracket::Round
        && n.children >= 2
        && let Ok(Some(head)) = nodes.child(system, idx, 0)
        && node_is_sym(system, nodes, head, b"and")
    {
        let mut c = match nodes.get(system, head) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
        while c != NO_NODE && *hcount < MAX_HYPS {
            collect_pre_hyps(system, nodes, c, exprs, hyps, hcount, depth + 1);
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
        return;
    }
    let mut buf = [0u8; MAX_EXPR_BUF];
    let mut pos = 0usize;
    if !serialize_expr(system, nodes, idx, &mut buf, &mut pos, 0) {
        return;
    }
    let mut p = 0usize;
    if let Some(eid) = exprs.parse(&buf[..pos], &mut p)
        && *hcount < MAX_HYPS
    {
        hyps[*hcount] = eid;
        *hcount += 1;
    }
}

pub(super) fn contains_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let limit = hay.len() - needle.len();
    let mut i = 0;
    while i <= limit {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

pub(super) fn ends_with(s: &[u8], suffix: &[u8]) -> bool {
    s.len() >= suffix.len() && &s[s.len() - suffix.len()..] == suffix
}

pub(super) fn file_glob_match(pattern: &[u8], path: &[u8]) -> bool {
    if glob_match(pattern, path) {
        return true;
    }
    if !contains_bytes(pattern, b"/") {
        return glob_match(pattern, basename(path));
    }
    false
}

pub(super) fn glob_match(pattern: &[u8], text: &[u8]) -> bool {
    let mut pi = 0usize;
    let mut ti = 0usize;
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;
    while ti < text.len() {
        if pi < pattern.len() && (pattern[pi] == b'?' || pattern[pi] == text[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pattern.len() && pattern[pi] == b'*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < pattern.len() && pattern[pi] == b'*' {
        pi += 1;
    }
    pi == pattern.len()
}

pub(super) fn is_semantic_contra(
    system: &mut System,
    nodes: &mut Nodes,
    pre_nodes: &[u32],
    pre_count: usize,
) -> bool {
    if pre_count == 0 {
        return false;
    }
    let mut exprs = Exprs::new();
    let mut hyps = [0u16; MAX_HYPS];
    let mut hcount = 0usize;
    let mut i = 0;
    while i < pre_count {
        collect_pre_hyps(
            system,
            nodes,
            pre_nodes[i],
            &mut exprs,
            &mut hyps,
            &mut hcount,
            0,
        );
        i += 1;
    }
    if hcount == 0 {
        return false;
    }
    let false_id = match exprs.bool_lit(false) {
        Some(f) => f,
        None => return false,
    };
    let mut proof = ProofBuf::new();
    prove(&mut exprs, &hyps[..hcount], false_id, &mut proof)
}

pub(super) fn is_syntactic_contra(system: &mut System, nodes: &mut Nodes, idx: u32, depth: u32) -> bool {
    if depth > 32 || idx == NO_NODE {
        return false;
    }
    if let Some(b) = node_bool(system, nodes, idx) {
        return !b;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.children == 0 {
        return false;
    }
    let head = match nodes.child(system, idx, 0) {
        Ok(Some(h)) => h,
        _ => return false,
    };
    let mut op = [0u8; 32];
    let opl = match node_sym(system, nodes, head, &mut op) {
        Some(l) => l,
        None => return false,
    };
    let op_s = &op[..opl];
    if op_s == b"and" {
        let mut c = match nodes.get(system, head) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
        while c != NO_NODE {
            if is_syntactic_contra(system, nodes, c, depth + 1) {
                return true;
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
        return false;
    }
    if op_s == b"or" && n.children >= 2 {
        let mut c = match nodes.get(system, head) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
        while c != NO_NODE {
            if !is_syntactic_contra(system, nodes, c, depth + 1) {
                return false;
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
        return true;
    }
    if op_s == b"not" && n.children == 2 {
        let arg = match nodes.child(system, idx, 1) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        return is_vacuous_post(system, nodes, arg, depth + 1);
    }
    if n.children == 3 {
        let a = match nodes.child(system, idx, 1) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        let b = match nodes.child(system, idx, 2) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        if (op_s == b"!="
            || op_s == b"ne"
            || op_s == b"<"
            || op_s == b"lt"
            || op_s == b"lt.u"
            || op_s == b">"
            || op_s == b"gt"
            || op_s == b"gt.u")
            && nodes_equal(system, nodes, a, b, 0)
        {
            return true;
        }
        if let (Some(va), Some(vb)) = (node_int(system, nodes, a), node_int(system, nodes, b)) {
            if op_s == b"=" || op_s == b"==" || op_s == b"eq" {
                return va != vb;
            }
            if op_s == b"!=" || op_s == b"ne" {
                return va == vb;
            }
            if op_s == b"<" || op_s == b"lt" || op_s == b"lt.u" {
                return va >= vb;
            }
            if op_s == b"<=" || op_s == b"le" || op_s == b"le.u" {
                return va > vb;
            }
            if op_s == b">" || op_s == b"gt" || op_s == b"gt.u" {
                return va <= vb;
            }
            if op_s == b">=" || op_s == b"ge" || op_s == b"ge.u" {
                return va < vb;
            }
        }
    }
    false
}

pub(super) fn is_vacuous_post(system: &mut System, nodes: &mut Nodes, idx: u32, depth: u32) -> bool {
    if depth > 32 || idx == NO_NODE {
        return false;
    }
    if let Some(b) = node_bool(system, nodes, idx) {
        return b;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.children == 0 {
        return false;
    }
    let head = match nodes.child(system, idx, 0) {
        Ok(Some(h)) => h,
        _ => return false,
    };
    let mut op = [0u8; 32];
    let opl = match node_sym(system, nodes, head, &mut op) {
        Some(l) => l,
        None => return false,
    };
    let op_s = &op[..opl];
    if op_s == b"or" {
        let mut c = match nodes.get(system, head) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
        while c != NO_NODE {
            if is_vacuous_post(system, nodes, c, depth + 1) {
                return true;
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
        return false;
    }
    if op_s == b"and" && n.children >= 2 {
        let mut c = match nodes.get(system, head) {
            Ok(v) => v.next,
            Err(_) => NO_NODE,
        };
        while c != NO_NODE {
            if !is_vacuous_post(system, nodes, c, depth + 1) {
                return false;
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
        }
        return true;
    }
    if op_s == b"not" && n.children == 2 {
        let arg = match nodes.child(system, idx, 1) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        return is_syntactic_contra(system, nodes, arg, depth + 1);
    }
    if (op_s == b"=>" || op_s == b"implies") && n.children == 3 {
        let a = match nodes.child(system, idx, 1) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        let b = match nodes.child(system, idx, 2) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        return is_vacuous_post(system, nodes, b, depth + 1) || nodes_equal(system, nodes, a, b, 0);
    }
    if n.children == 3 {
        let a = match nodes.child(system, idx, 1) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        let b = match nodes.child(system, idx, 2) {
            Ok(Some(v)) => v,
            _ => return false,
        };
        if (op_s == b"="
            || op_s == b"=="
            || op_s == b"eq"
            || op_s == b"<="
            || op_s == b"le"
            || op_s == b"le.u"
            || op_s == b">="
            || op_s == b"ge"
            || op_s == b"ge.u")
            && nodes_equal(system, nodes, a, b, 0)
        {
            return true;
        }
        if let (Some(va), Some(vb)) = (node_int(system, nodes, a), node_int(system, nodes, b)) {
            if op_s == b"=" || op_s == b"==" || op_s == b"eq" {
                return va == vb;
            }
            if op_s == b"!=" || op_s == b"ne" {
                return va != vb;
            }
            if op_s == b"<" || op_s == b"lt" || op_s == b"lt.u" {
                return va < vb;
            }
            if op_s == b"<=" || op_s == b"le" || op_s == b"le.u" {
                return va <= vb;
            }
            if op_s == b">" || op_s == b"gt" || op_s == b"gt.u" {
                return va > vb;
            }
            if op_s == b">=" || op_s == b"ge" || op_s == b"ge.u" {
                return va >= vb;
            }
        }
    }
    false
}

pub(super) fn list_kw_lookup(
    system: &mut System,
    nodes: &mut Nodes,
    list_idx: u32,
    key: &[u8],
) -> Option<u32> {
    if list_idx == NO_NODE {
        return None;
    }
    let l = nodes.get(system, list_idx).ok()?;
    if l.kind != Kind::List {
        return None;
    }
    let mut cur = l.first;
    while cur != NO_NODE {
        let n = nodes.get(system, cur).ok()?;
        if n.kind == Kind::Symbol && nodes.is(system, &n, key).unwrap_or(false) {
            if n.next != NO_NODE {
                return Some(n.next);
            }
            return None;
        }
        cur = n.next;
    }
    None
}

pub(super) fn map_lookup(system: &mut System, nodes: &mut Nodes, map_idx: u32, key: &[u8]) -> Option<u32> {
    if map_idx == NO_NODE {
        return None;
    }
    let m = nodes.get(system, map_idx).ok()?;
    if m.kind != Kind::List || m.bracket != Bracket::Curly {
        return None;
    }
    let mut cur = m.first;
    while cur != NO_NODE {
        let kn = nodes.get(system, cur).ok()?;
        let val = kn.next;
        if val == NO_NODE {
            break;
        }
        if kn.kind == Kind::Symbol && nodes.is(system, &kn, key).unwrap_or(false) {
            return Some(val);
        }
        let vn = nodes.get(system, val).ok()?;
        cur = vn.next;
    }
    None
}

pub(super) fn map_lookup_key_node(
    system: &mut System,
    nodes: &mut Nodes,
    map_idx: u32,
    key: &[u8],
) -> Option<(u32, u32)> {
    if map_idx == NO_NODE {
        return None;
    }
    let m = nodes.get(system, map_idx).ok()?;
    if m.kind != Kind::List || m.bracket != Bracket::Curly {
        return None;
    }
    let mut cur = m.first;
    while cur != NO_NODE {
        let kn = nodes.get(system, cur).ok()?;
        let val = kn.next;
        if val == NO_NODE {
            break;
        }
        if kn.kind == Kind::Symbol && nodes.is(system, &kn, key).unwrap_or(false) {
            return Some((cur, val));
        }
        let vn = nodes.get(system, val).ok()?;
        cur = vn.next;
    }
    None
}

pub(super) fn node_bool(system: &mut System, nodes: &mut Nodes, idx: u32) -> Option<bool> {
    if idx == NO_NODE {
        return None;
    }
    let node = nodes.get(system, idx).ok()?;
    if node.kind == Kind::Boolean {
        return Some(node.value != 0);
    }
    if node.kind == Kind::Symbol {
        if nodes.is(system, &node, b"true").unwrap_or(false) {
            return Some(true);
        }
        if nodes.is(system, &node, b"false").unwrap_or(false) {
            return Some(false);
        }
    }
    None
}

pub(super) fn node_int(system: &mut System, nodes: &mut Nodes, idx: u32) -> Option<i128> {
    if idx == NO_NODE {
        return None;
    }
    let node = nodes.get(system, idx).ok()?;
    if node.kind == Kind::Integer {
        if node.negative {
            if node.value > (i128::MAX as u128) + 1 {
                return None;
            }
            if node.value == (i128::MAX as u128) + 1 {
                return Some(i128::MIN);
            }
            return Some(-(node.value as i128));
        }
        if node.value > i128::MAX as u128 {
            return None;
        }
        return Some(node.value as i128);
    }
    if node.kind == Kind::List && node.bracket == Bracket::Round {
        let head = nodes.child(system, idx, 0).ok()??;
        if node_is_sym(system, nodes, head, b"the") && node.children == 3 {
            let val = nodes.child(system, idx, 2).ok()??;
            return node_int(system, nodes, val);
        }
        if (node_is_sym(system, nodes, head, b"-") || node_is_sym(system, nodes, head, b"neg"))
            && node.children == 2
        {
            let val = nodes.child(system, idx, 1).ok()??;
            return node_int(system, nodes, val)?.checked_neg();
        }
    }
    None
}

pub(super) fn node_is_sym(system: &mut System, nodes: &mut Nodes, idx: u32, word: &[u8]) -> bool {
    if idx == NO_NODE {
        return false;
    }
    let node = match nodes.get(system, idx) {
        Ok(n) => n,
        Err(_) => return false,
    };
    if node.kind != Kind::Symbol {
        return false;
    }
    nodes.is(system, &node, word).unwrap_or_default()
}

pub(super) fn node_loc(system: &mut System, nodes: &mut Nodes, idx: u32, file_idx: usize) -> Loc {
    match nodes.get(system, idx) {
        Ok(n) => Loc {
            file_idx,
            pos: n.start,
            length: if n.length == 0 { 1 } else { n.length },
        },
        Err(_) => Loc {
            file_idx,
            pos: Position::new(),
            length: 1,
        },
    }
}

pub(super) fn node_mentions_sym(
    system: &mut System,
    nodes: &mut Nodes,
    idx: u32,
    target: &[u8],
    depth: u32,
) -> bool {
    if depth > 48 || idx == NO_NODE {
        return false;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    if n.kind == Kind::Symbol {
        return nodes.is(system, &n, target).unwrap_or(false);
    }
    if n.kind == Kind::List {
        let mut c = n.first;
        while c != NO_NODE {
            if node_mentions_sym(system, nodes, c, target, depth + 1) {
                return true;
            }
            c = match nodes.get(system, c) {
                Ok(v) => v.next,
                Err(_) => break,
            };
        }
    }
    false
}

pub(super) fn node_sym(system: &mut System, nodes: &mut Nodes, idx: u32, out: &mut [u8]) -> Option<usize> {
    if idx == NO_NODE {
        return None;
    }
    let node = nodes.get(system, idx).ok()?;
    if node.kind != Kind::Symbol {
        return None;
    }
    let n = nodes.text(system, &node, out).ok()?;
    let take = if n > out.len() { out.len() } else { n };
    Some(take)
}

pub(super) fn node_text(system: &mut System, nodes: &mut Nodes, idx: u32, out: &mut [u8]) -> Option<usize> {
    if idx == NO_NODE {
        return None;
    }
    let node = nodes.get(system, idx).ok()?;
    if node.kind != Kind::Symbol && node.kind != Kind::Text {
        return None;
    }
    let n = nodes.text(system, &node, out).ok()?;
    let take = if n > out.len() { out.len() } else { n };
    Some(take)
}

pub(super) fn nodes_equal(system: &mut System, nodes: &mut Nodes, a: u32, b: u32, depth: u32) -> bool {
    if depth > 32 || a == NO_NODE || b == NO_NODE {
        return false;
    }
    let na = match nodes.get(system, a) {
        Ok(n) => n,
        Err(_) => return false,
    };
    let nb = match nodes.get(system, b) {
        Ok(n) => n,
        Err(_) => return false,
    };
    if na.kind != nb.kind {
        return false;
    }
    match na.kind {
        Kind::Boolean => na.value == nb.value,
        Kind::Integer => na.negative == nb.negative && na.value == nb.value,
        Kind::Symbol | Kind::Text | Kind::Decimal => {
            if na.text_length != nb.text_length {
                return false;
            }
            let mut ba = [0u8; 256];
            let mut bb = [0u8; 256];
            if na.text_length as usize > ba.len() {
                return false;
            }
            let la = match nodes.text(system, &na, &mut ba) {
                Ok(v) => v,
                Err(_) => return false,
            };
            let lb = match nodes.text(system, &nb, &mut bb) {
                Ok(v) => v,
                Err(_) => return false,
            };
            la == lb && ba[..la] == bb[..lb]
        }
        Kind::List => {
            if na.bracket != nb.bracket || na.children != nb.children {
                return false;
            }
            let mut ca = na.first;
            let mut cb = nb.first;
            while ca != NO_NODE && cb != NO_NODE {
                if !nodes_equal(system, nodes, ca, cb, depth + 1) {
                    return false;
                }
                ca = match nodes.get(system, ca) {
                    Ok(n) => n.next,
                    Err(_) => return false,
                };
                cb = match nodes.get(system, cb) {
                    Ok(n) => n.next,
                    Err(_) => return false,
                };
            }
            ca == NO_NODE && cb == NO_NODE
        }
        _ => false,
    }
}

pub(super) fn normalize_op(op: &[u8]) -> &[u8] {
    if op == b"eq" || op == b"==" {
        b"="
    } else if op == b"ne" {
        b"!="
    } else if op == b"lt" || op == b"lt.u" {
        b"<"
    } else if op == b"le" || op == b"le.u" {
        b"<="
    } else if op == b"gt" || op == b"gt.u" {
        b">"
    } else if op == b"ge" || op == b"ge.u" {
        b">="
    } else if op == b"add" || op == b"add.trap" || op == b"add.wrap" {
        b"+"
    } else if op == b"sub" || op == b"sub.trap" || op == b"sub.wrap" {
        b"-"
    } else if op == b"mul" || op == b"mul.trap" || op == b"mul.wrap" {
        b"*"
    } else if op == b"implies" {
        b"=>"
    } else {
        op
    }
}

pub(super) fn push_bytes(out: &mut [u8], pos: &mut usize, s: &[u8]) -> bool {
    if *pos + s.len() > out.len() {
        return false;
    }
    out[*pos..*pos + s.len()].copy_from_slice(s);
    *pos += s.len();
    true
}

pub(super) fn push_i128(out: &mut [u8], pos: &mut usize, n: i128) -> bool {
    if n < 0 {
        if !push_bytes(out, pos, b"-") {
            return false;
        }
        let mag = if n == i128::MIN {
            (i128::MAX as u128) + 1
        } else {
            (-n) as u128
        };
        return push_u128(out, pos, mag);
    }
    push_u128(out, pos, n as u128)
}

pub(super) fn push_u128(out: &mut [u8], pos: &mut usize, mut n: u128) -> bool {
    if n == 0 {
        return push_bytes(out, pos, b"0");
    }
    let mut tmp = [0u8; 40];
    let mut k = 0usize;
    while n > 0 {
        tmp[k] = b'0' + (n % 10) as u8;
        n /= 10;
        k += 1;
    }
    while k > 0 {
        k -= 1;
        if *pos >= out.len() {
            return false;
        }
        out[*pos] = tmp[k];
        *pos += 1;
    }
    true
}

pub(super) fn serialize_expr(
    system: &mut System,
    nodes: &mut Nodes,
    idx: u32,
    out: &mut [u8],
    pos: &mut usize,
    depth: u32,
) -> bool {
    if depth > 48 || idx == NO_NODE {
        return false;
    }
    let n = match nodes.get(system, idx) {
        Ok(v) => v,
        Err(_) => return false,
    };
    match n.kind {
        Kind::Boolean => {
            if n.value != 0 {
                push_bytes(out, pos, b"true")
            } else {
                push_bytes(out, pos, b"false")
            }
        }
        Kind::Integer => match node_int(system, nodes, idx) {
            Some(v) => push_i128(out, pos, v),
            None => false,
        },
        Kind::Symbol => {
            let mut buf = [0u8; 128];
            let len = match nodes.text(system, &n, &mut buf) {
                Ok(l) if l <= buf.len() => l,
                _ => return false,
            };
            push_bytes(out, pos, &buf[..len])
        }
        Kind::List if n.bracket == Bracket::Round && n.children > 0 => {
            let head = match nodes.child(system, idx, 0) {
                Ok(Some(h)) => h,
                _ => return false,
            };
            let mut op = [0u8; 64];
            let opl = match node_sym(system, nodes, head, &mut op) {
                Some(l) => l,
                None => return false,
            };
            let op_s = &op[..opl];
            if op_s == b"the" && n.children == 3 {
                let val = match nodes.child(system, idx, 2) {
                    Ok(Some(v)) => v,
                    _ => return false,
                };
                return serialize_expr(system, nodes, val, out, pos, depth + 1);
            }
            if !push_bytes(out, pos, b"(") {
                return false;
            }
            if !push_bytes(out, pos, normalize_op(op_s)) {
                return false;
            }
            let mut c = match nodes.get(system, head) {
                Ok(v) => v.next,
                Err(_) => NO_NODE,
            };
            while c != NO_NODE {
                if !push_bytes(out, pos, b" ") {
                    return false;
                }
                if !serialize_expr(system, nodes, c, out, pos, depth + 1) {
                    return false;
                }
                c = match nodes.get(system, c) {
                    Ok(v) => v.next,
                    Err(_) => NO_NODE,
                };
            }
            push_bytes(out, pos, b")")
        }
        _ => false,
    }
}

pub(super) fn starts_with(s: &[u8], prefix: &[u8]) -> bool {
    s.len() >= prefix.len() && &s[..prefix.len()] == prefix
}
