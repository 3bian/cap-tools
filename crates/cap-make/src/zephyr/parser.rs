// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::byte_stream::ByteStream;
use cap_common::text::number::parse_decimal;
use cap_common::text::words::copy;
use crate::print::Out;
use super::kconfig::is_alnum;
use super::syscall::MAX_SYSCALLS;

pub(super) struct SyscallDecl<'a> {
    pub(super) always_inline: bool,
    pub(super) arg_count: usize,
    pub(super) arg_lens: [usize; 16],
    pub(super) arg_names: [[u8; 64]; 16],
    pub(super) fn_name: &'a [u8],
    pub(super) noreturn: bool,
    pub(super) params: &'a [u8],
    pub(super) ret_type: &'a [u8],
    pub(super) variadic: bool,
}

fn is_ident_byte(b: u8) -> bool {
    is_alnum(b) || b == b'_'
}

fn parse_balanced_parens(s: &mut ByteStream<'_>) -> bool {
    if !s.eat_byte(b'(') {
        return false;
    }
    let mut depth = 1i32;
    while depth > 0 {
        let b = match s.next() {
            Some(c) => c,
            None => break,
        };
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
        }
    }
    depth == 0
}

fn parse_errno_comment(s: &mut ByteStream<'_>) -> Option<(usize, usize)> {
    let bytes = s.bytes();
    while s.offset() + 2 < bytes.len() {
        if s.eat(b"/*") {
            while let Some(c) = s.peek() {
                if c == b'*' || c == b'<' || c == b' ' {
                    s.advance(1);
                } else {
                    break;
                }
            }
            let ds = s.offset();
            let mut de = ds;
            while s.offset() + 1 < bytes.len() {
                if s.peek() == Some(b'*') && s.peek_at(1) == Some(b'/') {
                    de = s.offset();
                    s.advance(2);
                    break;
                }
                s.advance(1);
            }
            while de > ds && (bytes[de - 1] == b' ' || bytes[de - 1] == b'\t') {
                de -= 1;
            }
            if de > ds {
                return Some((ds, de));
            }
            return None;
        }
        s.advance(1);
    }
    None
}

pub(super) fn parse_errno_line(line: &[u8]) -> Option<(&[u8], u64, &[u8])> {
    let mut s = ByteStream::new(line);
    s.skip_ascii_ws();
    if !s.eat(b"#define") {
        return None;
    }
    s.skip_ascii_ws();
    let name_start = s.offset();
    while let Some(c) = s.peek() {
        if is_ident_byte(c) {
            s.advance(1);
        } else {
            break;
        }
    }
    let name = &line[name_start..s.offset()];
    if name.len() < 2 || name[0] != b'E' || !name[1].is_ascii_uppercase() {
        return None;
    }
    s.skip_ascii_ws();
    let num_start = s.offset();
    while let Some(c) = s.peek() {
        if c.is_ascii_digit() {
            s.advance(1);
        } else {
            break;
        }
    }
    if s.offset() == num_start {
        return None;
    }
    let num = parse_decimal(&line[num_start..s.offset()], 65535)?;
    let desc = match parse_errno_comment(&mut s) {
        Some((ds, de)) => &line[ds..de],
        None => name,
    };
    Some((name, num, desc))
}

fn parse_syscall_attr(s: &mut ByteStream<'_>, noreturn: &mut bool) -> bool {
    s.skip_ascii_ws();
    if s.eat(b"FUNC_NORETURN ") {
        *noreturn = true;
        return true;
    }
    if s.eat(b"__deprecated ") {
        return true;
    }
    if s.eat(b"__attribute__") {
        while let Some(c) = s.peek() {
            if c == b'(' {
                break;
            }
            s.advance(1);
        }
        let _ = parse_balanced_parens(s);
        return true;
    }
    if s.eat(b"__printf_like") {
        let _ = parse_balanced_parens(s);
        return true;
    }
    false
}

fn parse_syscall_decl<'a>(raw: &'a [u8], always_inline: bool) -> Option<SyscallDecl<'a>> {
    let mut s = ByteStream::new(raw);
    let noreturn = parse_syscall_prefix(&mut s);
    let rest = s.remaining();
    parse_syscall_signature(rest, always_inline, noreturn)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn parse_syscall_header(
    system: &mut System,
    out: &mut Out,
    src: &[u8],
    names: &mut [[u8; 96]; MAX_SYSCALLS],
    name_lens: &mut [usize; MAX_SYSCALLS],
    total: &mut usize,
) {
    let mut s = ByteStream::new(src);
    while !s.is_empty() {
        parse_syscall_item(system, out, &mut s, names, name_lens, total);
    }
}

fn parse_syscall_item(
    system: &mut System,
    out: &mut Out,
    s: &mut ByteStream<'_>,
    names: &mut [[u8; 96]; MAX_SYSCALLS],
    name_lens: &mut [usize; MAX_SYSCALLS],
    total: &mut usize,
) {
    if s.eat(b"//") {
        while let Some(c) = s.peek() {
            if c == b'\n' {
                break;
            }
            s.advance(1);
        }
        return;
    }
    if s.eat(b"/*") {
        while !s.is_empty() && !(s.peek() == Some(b'*') && s.peek_at(1) == Some(b'/')) {
            s.advance(1);
        }
        s.advance(2);
        return;
    }
    if s.eat_byte(b'"') {
        while let Some(c) = s.peek() {
            if c == b'"' {
                break;
            }
            if c == b'\\' && s.remaining_len() > 1 {
                s.advance(1);
            }
            s.advance(1);
        }
        s.advance(1);
        return;
    }
    if s.peek() == Some(b'#') {
        while let Some(c) = s.peek() {
            if c == b'\n' {
                break;
            }
            if c == b'\\' && s.peek_at(1) == Some(b'\n') {
                s.advance(2);
                continue;
            }
            s.advance(1);
        }
        return;
    }
    let always_inline = match parse_syscall_marker(s) {
        Some(flag) => flag,
        None => {
            s.advance(1);
            return;
        }
    };
    let mut decl = [0u8; 2048];
    let mut dl = 0usize;
    let mut last_sp = true;
    let mut aborted = false;
    while let Some(c) = s.peek() {
        if c == b';' {
            break;
        }
        if c == b'{' {
            aborted = true;
            break;
        }
        if s.eat(b"//") {
            while let Some(ch) = s.peek() {
                if ch == b'\n' {
                    break;
                }
                s.advance(1);
            }
            continue;
        }
        if s.eat(b"/*") {
            while !s.is_empty() && !(s.peek() == Some(b'*') && s.peek_at(1) == Some(b'/')) {
                s.advance(1);
            }
            s.advance(2);
            continue;
        }
        s.advance(1);
        if c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' {
            if !last_sp && dl < decl.len() {
                decl[dl] = b' ';
                dl += 1;
                last_sp = true;
            }
        } else if dl < decl.len() {
            decl[dl] = c;
            dl += 1;
            last_sp = false;
        }
    }
    let _ = s.eat_byte(b';');
    if aborted {
        return;
    }
    while dl > 0 && decl[dl - 1] == b' ' {
        dl -= 1;
    }
    if let Some(parsed) = parse_syscall_decl(&decl[..dl], always_inline) {
        super::syscall::emit_parsed_syscall(system, out, &parsed, names, name_lens, total);
    }
}

fn parse_syscall_marker(s: &mut ByteStream<'_>) -> Option<bool> {
    let pos = s.offset();
    let src = s.bytes();
    let prev_ok = pos == 0 || !is_ident_byte(src[pos - 1]);
    if !prev_ok {
        return None;
    }
    if s.starts_with(b"__syscall_always_inline") {
        let after = pos + 23;
        if after >= src.len() || !is_ident_byte(src[after]) {
            s.advance(23);
            return Some(true);
        }
    }
    if s.starts_with(b"__syscall") {
        let after = pos + 9;
        if after >= src.len() || !is_ident_byte(src[after]) {
            s.advance(9);
            return Some(false);
        }
    }
    None
}

fn parse_syscall_param(param: &[u8], out: &mut [u8; 64]) -> usize {
    let mut i = 0;
    while i + 2 < param.len() {
        if param[i] == b'(' && param[i + 1] == b'*' {
            let mut j = i + 2;
            while j < param.len() && (param[j] == b' ' || param[j] == b'*') {
                j += 1;
            }
            let s = j;
            while j < param.len() && is_ident_byte(param[j]) {
                j += 1;
            }
            if j > s {
                return copy(out, &param[s..j]);
            }
        }
        i += 1;
    }
    let mut end = param.len();
    loop {
        while end > 0 && param[end - 1] == b' ' {
            end -= 1;
        }
        if end > 0 && param[end - 1] == b']' {
            while end > 0 && param[end - 1] != b'[' {
                end -= 1;
            }
            end = end.saturating_sub(1);
        } else {
            break;
        }
    }
    let mut start = end;
    while start > 0 && is_ident_byte(param[start - 1]) {
        start -= 1;
    }
    if end > start {
        copy(out, &param[start..end])
    } else {
        0
    }
}

fn parse_syscall_params(
    params: &[u8],
    arg_names: &mut [[u8; 64]; 16],
    arg_lens: &mut [usize; 16],
) -> Option<usize> {
    let mut arg_count = 0usize;
    let is_void_params = params.is_empty() || params == b"void";
    if is_void_params {
        return Some(0);
    }
    let mut pstart = 0usize;
    let mut pd = 0i32;
    let mut k = 0usize;
    while k <= params.len() {
        let at_end = k == params.len();
        if !at_end {
            if params[k] == b'(' {
                pd += 1;
            } else if params[k] == b')' {
                pd -= 1;
            }
        }
        if at_end || (params[k] == b',' && pd == 0) {
            let param = trim_bytes(&params[pstart..k]);
            if arg_count < 16 {
                let an = parse_syscall_param(param, &mut arg_names[arg_count]);
                if an == 0 {
                    return None;
                }
                arg_lens[arg_count] = an;
                arg_count += 1;
            }
            pstart = k + 1;
        }
        k += 1;
    }
    Some(arg_count)
}

fn parse_syscall_prefix(s: &mut ByteStream<'_>) -> bool {
    let mut noreturn = false;
    while parse_syscall_attr(s, &mut noreturn) {}
    noreturn
}

fn parse_syscall_signature<'a>(
    s: &'a [u8],
    always_inline: bool,
    noreturn: bool,
) -> Option<SyscallDecl<'a>> {
    let mut end = s.len();
    while end > 0 && s[end - 1] != b')' {
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    let mut depth = 0i32;
    let mut open_paren = 0usize;
    let mut j = end;
    while j > 0 {
        j -= 1;
        if s[j] == b')' {
            depth += 1;
        } else if s[j] == b'(' {
            depth -= 1;
            if depth == 0 {
                open_paren = j;
                break;
            }
        }
    }
    let before = trim_bytes(&s[..open_paren]);
    let (sig_before, params) = if before.ends_with(b"__attribute__") {
        let mut b2 = trim_bytes(&before[..before.len() - 13]);
        let mut e2 = b2.len();
        while e2 > 0 && b2[e2 - 1] != b')' {
            e2 -= 1;
        }
        if e2 == 0 {
            return None;
        }
        let mut d2 = 0i32;
        let mut o2 = 0usize;
        let mut k = e2;
        while k > 0 {
            k -= 1;
            if b2[k] == b')' {
                d2 += 1;
            } else if b2[k] == b'(' {
                d2 -= 1;
                if d2 == 0 {
                    o2 = k;
                    break;
                }
            }
        }
        b2 = trim_bytes(&b2[..o2]);
        (b2, trim_bytes(&s[o2 + 1..e2 - 1]))
    } else {
        (before, trim_bytes(&s[open_paren + 1..end - 1]))
    };

    let mut ns = sig_before.len();
    while ns > 0 && is_ident_byte(sig_before[ns - 1]) {
        ns -= 1;
    }
    let fn_name = &sig_before[ns..];
    let ret_type = trim_bytes(&sig_before[..ns]);
    if fn_name.is_empty() || ret_type.is_empty() {
        return None;
    }
    let variadic = params.ends_with(b"...");
    let mut arg_names = [[0u8; 64]; 16];
    let mut arg_lens = [0usize; 16];
    let arg_count = if variadic {
        0
    } else {
        parse_syscall_params(params, &mut arg_names, &mut arg_lens)?
    };
    Some(SyscallDecl {
        always_inline,
        arg_count,
        arg_lens,
        arg_names,
        fn_name,
        noreturn,
        params,
        ret_type,
        variadic,
    })
}

fn trim_bytes(mut s: &[u8]) -> &[u8] {
    while !s.is_empty() && (s[0] == b' ' || s[0] == b'\t' || s[0] == b'\r' || s[0] == b'\n') {
        s = &s[1..];
    }
    while !s.is_empty()
        && (s[s.len() - 1] == b' '
            || s[s.len() - 1] == b'\t'
            || s[s.len() - 1] == b'\r'
            || s[s.len() - 1] == b'\n')
    {
        s = &s[..s.len() - 1];
    }
    s
}
