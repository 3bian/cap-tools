// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const BUILTINS: &[u8] = include_bytes!("../../../../tables/cpp/builtins.lisp");
pub const OPERATIONS: &[u8] = include_bytes!("../../../../tables/capability/operations.lisp");

pub(crate) struct Capability {
    pub template: &'static [u8],
    pub operands: &'static [u8],
    pub result: &'static [u8],
}

pub fn builtin_for(op: &[u8], count: usize) -> Option<&'static [u8]> {
    let mut template = [0u8; 64];
    let mut length = put(&mut template, 0, b":lisp (");
    length = put(&mut template, length, op);
    let mut k = 0;
    while k < count && k < 4 {
        length = put(&mut template, length, b" %");
        length = put(&mut template, length, &[b'1' + k as u8]);
        k += 1;
    }
    length = put(&mut template, length, b")");
    if count > 4 || length == template.len() {
        return None;
    }
    let mut at = 0;
    while let Some((form, next_at)) = next_form(BUILTINS, at) {
        at = next_at;
        if !form.starts_with(b"(builtin ")
            || find(form, b":kind :capability").is_none()
            || find(form, &template[..length]).is_none()
        {
            continue;
        }
        let mut n = 9;
        while n < form.len()
            && form[n] != b' '
            && form[n] != b'\t'
            && form[n] != b'\n'
            && form[n] != b'\r'
        {
            n += 1;
        }
        return Some(&form[9..n]);
    }
    None
}

pub(crate) fn capability(name: &[u8]) -> Option<Capability> {
    let line = row(BUILTINS, b"(builtin ", name)?;
    find(line, b":kind :capability")?;
    let start = find(line, b":lisp (")? + 6;
    let mut end = start;
    while end < line.len() && line[end] != b')' {
        end += 1;
    }
    let template = &line[start..end + 1];
    let mut h = 1;
    while h < template.len() && template[h] != b' ' && template[h] != b')' {
        h += 1;
    }
    let op = row(OPERATIONS, b"(operation ", &template[1..h])?;
    let open = find(op, b" [")? + 2;
    let mut close = open;
    while close < op.len() && op[close] != b']' {
        close += 1;
    }
    let mut r = close + 2;
    let result_start = r;
    while r < op.len() && op[r] != b' ' && op[r] != b'\t' && op[r] != b'\n' && op[r] != b'\r' {
        r += 1;
    }
    Some(Capability {
        template,
        operands: &op[open..close],
        result: &op[result_start..r],
    })
}

fn find(line: &[u8], text: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i + text.len() <= line.len() {
        if &line[i..i + text.len()] == text {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn next_form(table: &'static [u8], mut at: usize) -> Option<(&'static [u8], usize)> {
    while at < table.len() {
        while at < table.len()
            && (table[at] == b' ' || table[at] == b'\t' || table[at] == b'\n' || table[at] == b'\r')
        {
            at += 1;
        }
        if at >= table.len() {
            return None;
        }
        if table[at] == b';' {
            while at < table.len() && table[at] != b'\n' {
                at += 1;
            }
            continue;
        }
        if table[at] != b'(' {
            at += 1;
            continue;
        }
        let start = at;
        let mut depth = 0u32;
        let mut in_str = false;
        while at < table.len() {
            let b = table[at];
            if in_str {
                if b == b'\\' && at + 1 < table.len() {
                    at += 2;
                    continue;
                }
                if b == b'"' {
                    in_str = false;
                }
            } else if b == b'"' {
                in_str = true;
            } else if b == b'(' {
                depth += 1;
            } else if b == b')' {
                depth -= 1;
                if depth == 0 {
                    at += 1;
                    break;
                }
            }
            at += 1;
        }
        return Some((&table[start..at], at));
    }
    None
}

pub(crate) fn operand(c: &Capability, n: usize) -> &'static [u8] {
    let mut k = 0;
    let mut i = 0;
    while i < c.operands.len() {
        let mut j = i;
        while j < c.operands.len() && c.operands[j] != b' ' {
            j += 1;
        }
        if k == n {
            return &c.operands[i..j];
        }
        k += 1;
        i = j + 1;
    }
    b""
}

fn put(out: &mut [u8; 64], at: usize, part: &[u8]) -> usize {
    let mut at = at;
    let mut i = 0;
    while i < part.len() && at < out.len() {
        out[at] = part[i];
        at += 1;
        i += 1;
    }
    at
}

fn row(table: &'static [u8], prefix: &[u8], name: &[u8]) -> Option<&'static [u8]> {
    let mut at = 0;
    while let Some((form, next_at)) = next_form(table, at) {
        at = next_at;
        let n = prefix.len() + name.len();
        if form.len() > n
            && form.starts_with(prefix)
            && &form[prefix.len()..n] == name
            && (form[n] == b' ' || form[n] == b'\t' || form[n] == b'\n' || form[n] == b'\r')
        {
            return Some(form);
        }
    }
    None
}
