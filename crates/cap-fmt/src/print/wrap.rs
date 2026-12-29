// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::buf::Buf;
use super::layout::{ScanState, is_closer, is_hash_type_tag, scan_line_state};

const MIN_WRAP_CONTENT: usize = 40;
const WIDTH: usize = 96;

#[derive(Clone, Copy)]
struct BreakPoint {
    prefix_end: usize,
    next_start: usize,
    col_after_prefix: usize,
    depth: usize,
}

fn choose_break(
    src: &Buf,
    content_start: usize,
    code_end: usize,
    indent: usize,
    start_depth: usize,
) -> Option<BreakPoint> {
    let mut min_depth = usize::MAX;
    let mut has_comma_at_min = false;
    let mut pass = 0;
    let mut best_fit: Option<BreakPoint> = None;
    let mut first_over: Option<BreakPoint> = None;

    while pass < 2 {
        let mut i = content_start;
        let mut d = start_depth;
        let mut in_str = false;
        let mut esc = false;
        let mut blk = 0usize;
        let mut prev = 0u8;
        let mut lit = false;
        let mut has_token = false;
        let mut tok_start = content_start;
        let mut in_tok = false;
        let mut last_token_end = content_start;
        let mut no_break_after = true;

        while i < code_end {
            let b = src.byte(i);
            if in_str {
                if esc {
                    esc = false;
                } else if b == b'\\' {
                    esc = true;
                } else if b == b'"' {
                    in_str = false;
                    no_break_after = false;
                }
                has_token = true;
                last_token_end = i + 1;
                i += 1;
                continue;
            }
            if blk > 0 {
                if prev == b'|' && b == b'#' {
                    blk -= 1;
                    prev = 0;
                    if blk == 0 {
                        no_break_after = false;
                    }
                } else if prev == b'#' && b == b'|' {
                    blk += 1;
                    prev = 0;
                } else {
                    prev = b;
                }
                has_token = true;
                last_token_end = i + 1;
                i += 1;
                continue;
            }
            if lit {
                lit = false;
                prev = 0;
                has_token = true;
                last_token_end = i + 1;
                no_break_after = false;
                i += 1;
                continue;
            }
            if b == b',' {
                in_tok = false;
                if has_token {
                    let next_start = skip_spaces_on_line(src, i + 1, code_end);
                    if next_start < code_end {
                        let nb = src.byte(next_start);
                        if !is_closer(nb) && nb != b';' && nb != b',' {
                            let bp = BreakPoint {
                                prefix_end: i + 1,
                                next_start,
                                col_after_prefix: indent + (i + 1 - content_start),
                                depth: d,
                            };
                            if pass == 0 {
                                if bp.depth < min_depth {
                                    min_depth = bp.depth;
                                    has_comma_at_min = true;
                                } else if bp.depth == min_depth {
                                    has_comma_at_min = true;
                                }
                            } else if bp.depth == min_depth {
                                if bp.col_after_prefix <= WIDTH {
                                    best_fit = Some(bp);
                                } else if first_over.is_none() {
                                    first_over = Some(bp);
                                }
                            }
                        }
                    }
                }
                no_break_after = true;
                prev = b;
                last_token_end = i + 1;
                i += 1;
                continue;
            }
            if b == b' ' || b == b'\t' {
                let after_tag = in_tok && is_hash_type_tag(src, tok_start, last_token_end);
                in_tok = false;
                if has_token && !no_break_after && !after_tag {
                    let next_start = skip_spaces_on_line(src, i + 1, code_end);
                    if next_start < code_end {
                        let nb = src.byte(next_start);
                        if !is_closer(nb) && nb != b';' && nb != b',' {
                            let bp = BreakPoint {
                                prefix_end: last_token_end,
                                next_start,
                                col_after_prefix: indent + (last_token_end - content_start),
                                depth: d,
                            };
                            if pass == 0 {
                                if bp.depth < min_depth {
                                    min_depth = bp.depth;
                                    has_comma_at_min = false;
                                }
                            } else if bp.depth == min_depth && !has_comma_at_min {
                                if bp.col_after_prefix <= WIDTH {
                                    best_fit = Some(bp);
                                } else if first_over.is_none() {
                                    first_over = Some(bp);
                                }
                            }
                        }
                    }
                    i = skip_spaces_on_line(src, i + 1, code_end);
                    prev = b' ';
                    continue;
                }
                i += 1;
                continue;
            }
            if b == b'(' || b == b'[' || b == b'{' {
                d += 1;
                in_tok = false;
                no_break_after = true;
                prev = b;
            } else if is_closer(b) {
                d = d.saturating_sub(1);
                in_tok = false;
                no_break_after = false;
                prev = b;
            } else if b == b'"' {
                in_str = true;
                in_tok = false;
                no_break_after = true;
                prev = b;
            } else if prev == b'#' && b == b'|' {
                blk = 1;
                in_tok = false;
                no_break_after = true;
                prev = 0;
            } else if b == b'\\' {
                lit = true;
                in_tok = false;
                no_break_after = true;
                prev = b;
            } else if (prev == b'#' && (b == b';' || b == b'_'))
                || (prev == b'~' && b == b'@')
                || b == b'\''
                || b == b'`'
                || b == b'~'
                || b == b'^'
            {
                in_tok = false;
                no_break_after = true;
                prev = b;
            } else {
                if !in_tok {
                    tok_start = i;
                    in_tok = true;
                }
                no_break_after = false;
                prev = b;
            }
            has_token = true;
            last_token_end = i + 1;
            i += 1;
        }
        if pass == 0 && min_depth == usize::MAX {
            return None;
        }
        pass += 1;
    }

    if best_fit.is_some() {
        best_fit
    } else {
        first_over
    }
}

fn push_spaces(dst: &mut Buf, count: usize) -> bool {
    let mut i = 0;
    while i < count {
        if !dst.push(b' ') {
            return false;
        }
        i += 1;
    }
    true
}

fn skip_spaces_on_line(src: &Buf, mut i: usize, end: usize) -> usize {
    while i < end {
        let b = src.byte(i);
        if b != b' ' && b != b'\t' {
            break;
        }
        i += 1;
    }
    i
}

pub(super) fn wrap_lines(src: &Buf, dst: &mut Buf) -> bool {
    let mut state = ScanState::new();
    let mut pos = 0;
    let len = src.len();
    while pos < len {
        let line_start = pos;
        let mut line_end = pos;
        while line_end < len && src.byte(line_end) != b'\n' {
            line_end += 1;
        }
        let has_nl = line_end < len;
        pos = if has_nl { line_end + 1 } else { line_end };

        let start_state = state;
        let code_end = scan_line_state(src, line_start, line_end, &mut state);
        if start_state.in_verbatim() || state.in_verbatim() || !has_nl {
            if !dst.extend_from(src, line_start, line_end) {
                return false;
            }
            if has_nl && !dst.push(b'\n') {
                return false;
            }
            continue;
        }
        let mut indent = 0;
        while line_start + indent < line_end && src.byte(line_start + indent) == b' ' {
            indent += 1;
        }
        let code_len = code_end - line_start;
        let content_len = code_len.saturating_sub(indent);
        if code_len <= WIDTH || content_len <= MIN_WRAP_CONTENT {
            if !dst.extend_from(src, line_start, line_end) || !dst.push(b'\n') {
                return false;
            }
            continue;
        }
        if !wrap_one_line(
            src,
            line_start + indent,
            line_end,
            indent,
            start_state.depth,
            dst,
        ) {
            return false;
        }
    }
    true
}

fn wrap_one_line(
    src: &Buf,
    mut content_start: usize,
    line_end: usize,
    mut indent: usize,
    mut start_depth: usize,
    dst: &mut Buf,
) -> bool {
    loop {
        let mut st = ScanState::new();
        st.depth = start_depth;
        let code_end = scan_line_state(src, content_start, line_end, &mut st);
        let content_len = code_end.saturating_sub(content_start);
        let code_len = indent + content_len;
        if code_len <= WIDTH || content_len <= MIN_WRAP_CONTENT {
            return push_spaces(dst, indent)
                && dst.extend_from(src, content_start, line_end)
                && dst.push(b'\n');
        }
        let bp = match choose_break(src, content_start, code_end, indent, start_depth) {
            Some(bp) => bp,
            None => {
                return push_spaces(dst, indent)
                    && dst.extend_from(src, content_start, line_end)
                    && dst.push(b'\n');
            }
        };
        let left_content_len = bp.prefix_end - content_start;
        if bp.col_after_prefix > WIDTH && left_content_len > MIN_WRAP_CONTENT {
            if !wrap_one_line(src, content_start, bp.prefix_end, indent, start_depth, dst) {
                return false;
            }
        } else if !push_spaces(dst, indent)
            || !dst.extend_from(src, content_start, bp.prefix_end)
            || !dst.push(b'\n')
        {
            return false;
        }
        let next_b = src.byte(bp.next_start);
        let level = if is_closer(next_b) && bp.depth > 0 {
            bp.depth - 1
        } else {
            bp.depth
        };
        content_start = bp.next_start;
        start_depth = bp.depth;
        indent = 2 * level;
    }
}
