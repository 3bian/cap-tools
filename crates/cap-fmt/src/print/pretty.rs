// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::window::arena::Arena;

use super::buf::Buf;
use super::cst::{
    CstNode, NODE_ATOM, NODE_COMMENT, NODE_LIST, NODE_META, NODE_PREFIX, NODE_SIZE, NO_IDX, Parser,
    get_node,
};
use super::layout::format_canonical;

struct BodyPlan {
    tail_begin_start: u32,
    last_real_idx: u32,
    kept_non_comment: usize,
    only_non_comment: u32,
}

fn atom_eq(src: &Buf, node: CstNode, word: &[u8]) -> bool {
    if node.kind != NODE_ATOM {
        return false;
    }
    let start = node.start as usize;
    let end = node.end as usize;
    end - start == word.len() && src.starts_with_at(start, word)
}

fn emit_binding_pairs(
    src: &Buf,
    arena: &Arena,
    bvec_idx: u32,
    first_group: bool,
    dst: &mut Buf,
) -> bool {
    let bvec = get_node(arena, bvec_idx);
    let mut at = bvec.first_child;
    let mut pair = 0usize;
    while at != NO_IDX {
        let val = get_node(arena, at).next_sibling;
        if val == NO_IDX {
            break;
        }
        if !(first_group && pair == 0) && !dst.extend(b",\n") {
            return false;
        }
        if !emit_node(src, arena, at, false, dst)
            || !dst.push(b' ')
            || !emit_node(src, arena, val, false, dst)
        {
            return false;
        }
        at = get_node(arena, val).next_sibling;
        pair += 1;
    }
    true
}

fn emit_body_seq(
    src: &Buf,
    arena: &Arena,
    first: u32,
    prev_anchor_idx: u32,
    strip_tail_begin: bool,
    force_leading_nl: bool,
    dst: &mut Buf,
) -> bool {
    let plan = plan_body(src, arena, first, strip_tail_begin);
    let mut prev_loc = NO_IDX;
    let mut prev_emitted = prev_anchor_idx;
    let mut past_tail = false;
    let mut at = first;
    let mut first_emitted = true;

    while at != NO_IDX {
        let n = get_node(arena, at);
        if strip_tail_begin && plan.tail_begin_start != NO_IDX {
            if at == plan.tail_begin_start {
                past_tail = true;
            }
            if past_tail && is_empty_begin(src, arena, at) {
                at = n.next_sibling;
                continue;
            }
        }
        if n.kind != NODE_COMMENT && is_loc_form(src, arena, at) {
            if prev_loc != NO_IDX && same_loc(src, arena, prev_loc, at) {
                at = n.next_sibling;
                continue;
            }
            prev_loc = at;
        } else {
            prev_loc = NO_IDX;
        }

        if first_emitted {
            if force_leading_nl {
            } else if prev_emitted != NO_IDX {
                let prev_n = get_node(arena, prev_emitted);
                if prev_n.next_sibling == at {
                    if !dst.extend_from(src, prev_n.end as usize, n.start as usize) {
                        return false;
                    }
                } else if !dst.push(b'\n') {
                    return false;
                }
            }
            first_emitted = false;
        } else {
            let prev_n = get_node(arena, prev_emitted);
            if prev_n.next_sibling == at {
                if !dst.extend_from(src, prev_n.end as usize, n.start as usize) {
                    return false;
                }
            } else if !dst.push(b'\n') {
                return false;
            }
        }

        let child_strip =
            strip_tail_begin && plan.tail_begin_start == NO_IDX && at == plan.last_real_idx;
        if !emit_node(src, arena, at, child_strip, dst) {
            return false;
        }
        prev_emitted = at;
        at = n.next_sibling;
    }
    true
}

fn emit_node(src: &Buf, arena: &Arena, idx: u32, strip_tail_begin: bool, dst: &mut Buf) -> bool {
    let n = get_node(arena, idx);
    if n.kind == NODE_ATOM || n.kind == NODE_COMMENT || n.kind == NODE_PREFIX {
        return dst.extend_from(src, n.start as usize, n.end as usize);
    }
    if n.kind == NODE_META {
        let meta = n.first_child;
        let target = get_node(arena, meta).next_sibling;
        let mn = get_node(arena, meta);
        return dst.push(b'^')
            && dst.extend_from(src, mn.start as usize, mn.end as usize)
            && dst.push(b' ')
            && emit_node(src, arena, target, strip_tail_begin, dst);
    }
    let open = n.bracket as u8;
    let close = if open == b'(' {
        b')'
    } else if open == b'[' {
        b']'
    } else {
        b'}'
    };
    if open != b'(' {
        if !dst.push(open) {
            return false;
        }
        let mut at = n.first_child;
        let mut prev = NO_IDX;
        while at != NO_IDX {
            let cn = get_node(arena, at);
            if prev != NO_IDX {
                let pn = get_node(arena, prev);
                if !dst.extend_from(src, pn.end as usize, cn.start as usize) {
                    return false;
                }
            }
            if !emit_node(src, arena, at, false, dst) {
                return false;
            }
            prev = at;
            at = cn.next_sibling;
        }
        return dst.push(close);
    }

    let head = next_non_comment(arena, n.first_child);
    if head == NO_IDX {
        return dst.extend_from(src, n.start as usize, n.end as usize);
    }
    let head_node = get_node(arena, head);

    if atom_eq(src, head_node, b"begin") {
        let after_head = head_node.next_sibling;
        let plan = plan_body(src, arena, after_head, strip_tail_begin);
        if plan.kept_non_comment == 1
            && plan.only_non_comment != NO_IDX
            && !is_loc_form(src, arena, plan.only_non_comment)
        {
            let mut c = n.first_child;
            while c != NO_IDX {
                let cn = get_node(arena, c);
                if cn.kind == NODE_COMMENT
                    && (!dst.extend_from(src, cn.start as usize, cn.end as usize)
                        || !dst.push(b'\n'))
                {
                    return false;
                }
                c = cn.next_sibling;
            }
            return emit_node(src, arena, plan.only_non_comment, strip_tail_begin, dst);
        }
        if !dst.push(b'(') {
            return false;
        }
        let mut c = n.first_child;
        let mut prev = NO_IDX;
        while c != NO_IDX {
            let cn = get_node(arena, c);
            if prev != NO_IDX {
                let pn = get_node(arena, prev);
                if !dst.extend_from(src, pn.end as usize, cn.start as usize) {
                    return false;
                }
            }
            if !emit_node(src, arena, c, false, dst) {
                return false;
            }
            prev = c;
            if c == head {
                break;
            }
            c = cn.next_sibling;
        }
        if !emit_body_seq(src, arena, after_head, head, strip_tail_begin, false, dst) {
            return false;
        }
        return dst.push(b')');
    }

    if atom_eq(src, head_node, b"defn") {
        let name = next_non_comment(arena, head_node.next_sibling);
        let mut after_ret = NO_IDX;
        let mut ret_idx = NO_IDX;
        if name != NO_IDX {
            let c2 = next_non_comment(arena, get_node(arena, name).next_sibling);
            if c2 != NO_IDX {
                let c2n = get_node(arena, c2);
                let params = if c2n.kind == NODE_LIST && c2n.bracket == b'{' as u32 {
                    next_non_comment(arena, c2n.next_sibling)
                } else {
                    c2
                };
                if params != NO_IDX {
                    ret_idx = next_non_comment(arena, get_node(arena, params).next_sibling);
                    if ret_idx != NO_IDX {
                        after_ret = get_node(arena, ret_idx).next_sibling;
                    }
                }
            }
        }
        if ret_idx != NO_IDX && after_ret != NO_IDX {
            if !dst.push(b'(') {
                return false;
            }
            let mut c = n.first_child;
            let mut prev = NO_IDX;
            while c != NO_IDX {
                let cn = get_node(arena, c);
                if prev != NO_IDX {
                    let pn = get_node(arena, prev);
                    if !dst.extend_from(src, pn.end as usize, cn.start as usize) {
                        return false;
                    }
                }
                if !emit_node(src, arena, c, false, dst) {
                    return false;
                }
                prev = c;
                if c == ret_idx {
                    break;
                }
                c = cn.next_sibling;
            }
            if !emit_body_seq(src, arena, after_ret, ret_idx, true, false, dst) {
                return false;
            }
            return dst.push(b')');
        }
    }

    if atom_eq(src, head_node, b"let") && n.first_child == head {
        let bvec = head_node.next_sibling;
        if bvec != NO_IDX && is_valid_binding_vec(arena, bvec) {
            let after_bvec = get_node(arena, bvec).next_sibling;
            if find_nested_let(src, arena, after_bvec).is_some() {
                if !dst.extend(b"(let [") || !emit_binding_pairs(src, arena, bvec, true, dst) {
                    return false;
                }
                let mut cur_after = after_bvec;
                let mut last_loc = NO_IDX;
                while let Some((intervening_loc, inner_b, inner_after)) =
                    find_nested_let(src, arena, cur_after)
                {
                    if intervening_loc != NO_IDX {
                        last_loc = intervening_loc;
                    }
                    if !emit_binding_pairs(src, arena, inner_b, false, dst) {
                        return false;
                    }
                    cur_after = inner_after;
                }
                if !dst.extend(b"]\n") {
                    return false;
                }
                if last_loc != NO_IDX
                    && !first_is_loc(src, arena, cur_after)
                    && (!emit_node(src, arena, last_loc, false, dst) || !dst.push(b'\n'))
                {
                    return false;
                }
                if !emit_body_seq(src, arena, cur_after, NO_IDX, strip_tail_begin, true, dst) {
                    return false;
                }
                return dst.push(b')');
            }
            if !dst.push(b'(') || !emit_node(src, arena, head, false, dst) {
                return false;
            }
            let bn = get_node(arena, bvec);
            if !dst.extend_from(src, head_node.end as usize, bn.start as usize)
                || !emit_node(src, arena, bvec, false, dst)
                || !emit_body_seq(src, arena, after_bvec, bvec, strip_tail_begin, false, dst)
            {
                return false;
            }
            return dst.push(b')');
        }
    }

    if !dst.push(b'(') {
        return false;
    }
    if !emit_body_seq(src, arena, n.first_child, NO_IDX, false, false, dst) {
        return false;
    }
    dst.push(b')')
}

fn find_nested_let(src: &Buf, arena: &Arena, body_start: u32) -> Option<(u32, u32, u32)> {
    let mut at = body_start;
    let mut last_loc = NO_IDX;
    while at != NO_IDX {
        let n = get_node(arena, at);
        if n.kind == NODE_COMMENT {
            return None;
        }
        if is_loc_form(src, arena, at) {
            last_loc = at;
            at = n.next_sibling;
            continue;
        }
        if n.next_sibling != NO_IDX {
            return None;
        }
        let inner = unwrap_single_begin(src, arena, at);
        if !paren_head(src, arena, inner, b"let") {
            return None;
        }
        let in_node = get_node(arena, inner);
        let h = in_node.first_child;
        if h == NO_IDX || get_node(arena, h).kind == NODE_COMMENT {
            return None;
        }
        let bvec = get_node(arena, h).next_sibling;
        if bvec == NO_IDX || get_node(arena, bvec).kind == NODE_COMMENT {
            return None;
        }
        if !is_valid_binding_vec(arena, bvec) {
            return None;
        }
        let inner_body = get_node(arena, bvec).next_sibling;
        return Some((last_loc, bvec, inner_body));
    }
    None
}

fn first_is_loc(src: &Buf, arena: &Arena, first: u32) -> bool {
    let c = next_non_comment(arena, first);
    c != NO_IDX && is_loc_form(src, arena, c)
}

pub(super) fn format_pretty(src: &Buf, dst: &mut Buf) -> bool {
    let mut cur = match Buf::new(src.len() + 64) {
        Some(b) => b,
        None => return false,
    };
    let mut next = match Buf::new(src.len() + 64) {
        Some(b) => b,
        None => {
            cur.free();
            return false;
        }
    };
    if !cur.extend_from(src, 0, src.len()) {
        cur.free();
        next.free();
        return false;
    }
    let mut iter = 0;
    while iter < 4 {
        next.clear();
        if !pretty_once(&cur, &mut next) {
            break;
        }
        if next.equal_to(&cur) {
            break;
        }
        cur.clear();
        if !cur.extend_from(&next, 0, next.len()) {
            cur.free();
            next.free();
            return false;
        }
        iter += 1;
    }
    let ok = format_canonical(&cur, dst);
    cur.free();
    next.free();
    ok
}

fn is_empty_begin(src: &Buf, arena: &Arena, idx: u32) -> bool {
    if !paren_head(src, arena, idx, b"begin") {
        return false;
    }
    let n = get_node(arena, idx);
    let h = next_non_comment(arena, n.first_child);
    let after_h = get_node(arena, h).next_sibling;
    after_h == NO_IDX && n.first_child == h
}

fn is_loc_form(src: &Buf, arena: &Arena, idx: u32) -> bool {
    paren_head(src, arena, idx, b"loc")
}

fn is_valid_binding_vec(arena: &Arena, idx: u32) -> bool {
    if idx == NO_IDX {
        return false;
    }
    let n = get_node(arena, idx);
    if n.kind != NODE_LIST || n.bracket != b'[' as u32 {
        return false;
    }
    if n.child_count == 0 || (n.child_count & 1) != 0 {
        return false;
    }
    let mut c = n.first_child;
    while c != NO_IDX {
        let cn = get_node(arena, c);
        if cn.kind == NODE_COMMENT {
            return false;
        }
        c = cn.next_sibling;
    }
    true
}

fn next_non_comment(arena: &Arena, mut idx: u32) -> u32 {
    while idx != NO_IDX {
        let n = get_node(arena, idx);
        if n.kind != NODE_COMMENT {
            return idx;
        }
        idx = n.next_sibling;
    }
    NO_IDX
}

fn paren_head(src: &Buf, arena: &Arena, idx: u32, word: &[u8]) -> bool {
    if idx == NO_IDX {
        return false;
    }
    let n = get_node(arena, idx);
    if n.kind != NODE_LIST || n.bracket != b'(' as u32 {
        return false;
    }
    let h = next_non_comment(arena, n.first_child);
    if h == NO_IDX {
        return false;
    }
    atom_eq(src, get_node(arena, h), word)
}

fn plan_body(src: &Buf, arena: &Arena, first: u32, strip_tail_begin: bool) -> BodyPlan {
    let mut has_real = false;
    let mut tail_begin_start = NO_IDX;
    let mut last_real_idx = NO_IDX;
    if strip_tail_begin {
        let mut at = first;
        while at != NO_IDX {
            let n = get_node(arena, at);
            if n.kind != NODE_COMMENT && !is_loc_form(src, arena, at) {
                if is_empty_begin(src, arena, at) {
                    if has_real {
                        if tail_begin_start == NO_IDX {
                            tail_begin_start = at;
                        }
                    } else {
                        has_real = true;
                        tail_begin_start = NO_IDX;
                        last_real_idx = at;
                    }
                } else {
                    has_real = true;
                    tail_begin_start = NO_IDX;
                    last_real_idx = at;
                }
            }
            at = n.next_sibling;
        }
    }

    let mut kept_non_comment = 0usize;
    let mut only_non_comment = NO_IDX;
    let mut prev_loc = NO_IDX;
    let mut past_tail = false;
    let mut at = first;
    while at != NO_IDX {
        let n = get_node(arena, at);
        if strip_tail_begin && tail_begin_start != NO_IDX {
            if at == tail_begin_start {
                past_tail = true;
            }
            if past_tail && is_empty_begin(src, arena, at) {
                at = n.next_sibling;
                continue;
            }
        }
        if n.kind == NODE_COMMENT {
            prev_loc = NO_IDX;
        } else if is_loc_form(src, arena, at) {
            if prev_loc != NO_IDX && same_loc(src, arena, prev_loc, at) {
                at = n.next_sibling;
                continue;
            }
            prev_loc = at;
            kept_non_comment += 1;
            only_non_comment = at;
        } else {
            prev_loc = NO_IDX;
            kept_non_comment += 1;
            only_non_comment = at;
        }
        at = n.next_sibling;
    }

    BodyPlan {
        tail_begin_start,
        last_real_idx,
        kept_non_comment,
        only_non_comment,
    }
}

fn pretty_once(src: &Buf, dst: &mut Buf) -> bool {
    let mut arena = match Arena::new(NODE_SIZE, 1024) {
        Some(a) => a,
        None => return false,
    };
    let mut parser = Parser::new(src);
    let root = match parser.parse_all(&mut arena) {
        Some(r) => r,
        None => {
            arena.free();
            return false;
        }
    };
    let ok = emit_body_seq(src, &arena, root, NO_IDX, false, false, dst);
    arena.free();
    ok
}

fn same_loc(src: &Buf, arena: &Arena, a_idx: u32, b_idx: u32) -> bool {
    let mut a = next_non_comment(arena, get_node(arena, a_idx).first_child);
    let mut b = next_non_comment(arena, get_node(arena, b_idx).first_child);
    while a != NO_IDX && b != NO_IDX {
        let na = get_node(arena, a);
        let nb = get_node(arena, b);
        if !src.eq_range(
            na.start as usize,
            na.end as usize,
            nb.start as usize,
            nb.end as usize,
        ) {
            return false;
        }
        a = next_non_comment(arena, na.next_sibling);
        b = next_non_comment(arena, nb.next_sibling);
    }
    a == NO_IDX && b == NO_IDX
}

fn unwrap_single_begin(src: &Buf, arena: &Arena, mut idx: u32) -> u32 {
    loop {
        if !paren_head(src, arena, idx, b"begin") {
            return idx;
        }
        let n = get_node(arena, idx);
        let h = n.first_child;
        if h == NO_IDX || get_node(arena, h).kind == NODE_COMMENT {
            return idx;
        }
        let c1 = get_node(arena, h).next_sibling;
        if c1 == NO_IDX || get_node(arena, c1).kind == NODE_COMMENT {
            return idx;
        }
        if get_node(arena, c1).next_sibling != NO_IDX {
            return idx;
        }
        if is_loc_form(src, arena, c1) {
            return idx;
        }
        idx = c1;
    }
}
