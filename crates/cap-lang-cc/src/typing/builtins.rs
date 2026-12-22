// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const BUILTINS: &[u8] = include_bytes!("../../../../tables/cpp/builtins.lisp");
pub const OPERATIONS: &[u8] = include_bytes!("../../../../tables/capability/operations.lisp");

pub struct Capability {
    pub template: &'static [u8],
    pub operands: &'static [u8],
    pub result: &'static [u8],
}

pub fn capability(name: &[u8]) -> Option<Capability> {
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
    while r < op.len() && op[r] != b' ' {
        r += 1;
    }
    Some(Capability {
        template,
        operands: &op[open..close],
        result: &op[result_start..r],
    })
}

pub fn operand(c: &Capability, n: usize) -> &'static [u8] {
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
    while at < BUILTINS.len() {
        let mut end = at;
        while end < BUILTINS.len() && BUILTINS[end] != b'\n' {
            end += 1;
        }
        let line: &'static [u8] = &BUILTINS[at..end];
        at = end + 1;
        if !line.starts_with(b"(builtin ")
            || find(line, b":kind :capability").is_none()
            || find(line, &template[..length]).is_none()
        {
            continue;
        }
        let mut n = 9;
        while n < line.len() && line[n] != b' ' {
            n += 1;
        }
        return Some(&line[9..n]);
    }
    None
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
    while at < table.len() {
        let mut end = at;
        while end < table.len() && table[end] != b'\n' {
            end += 1;
        }
        let line: &'static [u8] = &table[at..end];
        at = end + 1;
        let n = prefix.len() + name.len();
        if line.len() > n
            && line.starts_with(prefix)
            && &line[prefix.len()..n] == name
            && line[n] == b' '
        {
            return Some(line);
        }
    }
    None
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
