// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_infer::text::{Name, Text};

pub const TABLE: &[u8] = include_bytes!("../../../../tables/contracts/c.lisp");

pub const C99_TABLE: &[u8] = include_bytes!("../../../../tables/contracts/c99.lisp");

pub const CPP_TABLE: &[u8] = include_bytes!("../../../../tables/contracts/cpp.lisp");

pub const DEFINED: &[u8] = include_bytes!("../../../../tables/contracts/defined.lisp");

fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\n' || b == b'\r' || b == b'\t'
}

fn next_form(table: &[u8], at: &mut usize) -> Option<(usize, usize)> {
    let mut i = *at;
    while i < table.len() {
        if is_ws(table[i]) {
            i += 1;
        } else if table[i] == b';' {
            while i < table.len() && table[i] != b'\n' {
                i += 1;
            }
        } else {
            break;
        }
    }
    if i >= table.len() || table[i] != b'(' {
        *at = table.len();
        return None;
    }
    let start = i;
    let mut depth = 0usize;
    let mut in_str = false;
    while i < table.len() {
        let b = table[i];
        if in_str {
            if b == b'\\' && i + 1 < table.len() {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
        } else if b == b'"' {
            in_str = true;
        } else if b == b';' {
            while i < table.len() && table[i] != b'\n' {
                i += 1;
            }
            continue;
        } else if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
            if depth == 0 {
                *at = i + 1;
                return Some((start, i + 1));
            }
        }
        i += 1;
    }
    *at = table.len();
    None
}

pub fn defined_bound<'a>(name: &[u8], param: &[u8]) -> Option<&'a [u8]> {
    let table: &'a [u8] = DEFINED;
    let mut at = 0;
    while let Some((start, end)) = next_form(table, &mut at) {
        let line = &table[start..end];
        let prefix: &[u8] = b"(defined ";
        if line.len() <= prefix.len() || &line[..prefix.len()] != prefix {
            continue;
        }
        let rest = &line[prefix.len()..];
        if rest.len() <= name.len() || &rest[..name.len()] != name || !is_ws(rest[name.len()]) {
            continue;
        }
        let mut r = name.len() + 1;
        while r < rest.len() && is_ws(rest[r]) {
            r += 1;
        }
        let key: &[u8] = b"{:counted-by [";
        let rest = &rest[r..];
        if rest.len() < key.len() || &rest[..key.len()] != key {
            return None;
        }
        let text = &rest[key.len()..];
        let mut pos = 0;
        while pos < text.len() {
            while pos < text.len() && is_ws(text[pos]) {
                pos += 1;
            }
            if pos >= text.len() || text[pos] == b']' {
                break;
            }
            let p0 = pos;
            while pos < text.len() && !is_ws(text[pos]) && text[pos] != b']' {
                pos += 1;
            }
            let p = &text[p0..pos];
            while pos < text.len() && is_ws(text[pos]) {
                pos += 1;
            }
            if pos >= text.len() || text[pos] == b']' {
                break;
            }
            let n0 = pos;
            while pos < text.len() && !is_ws(text[pos]) && text[pos] != b']' {
                pos += 1;
            }
            let n = &text[n0..pos];
            if p == param {
                return Some(n);
            }
        }
        return None;
    }
    None
}

pub fn library_bound(name: &[u8], i: usize) -> Option<usize> {
    if name.starts_with(b"cxx/") {
        return None;
    }
    let c = find_in(TABLE, name)?;
    if i >= c.count {
        return None;
    }
    let p = c.params[i].get();
    let map = c.map.get();
    let keys: [&[u8]; 2] = [b":reads [", b":writes ["];
    let mut ki = 0;
    while ki < keys.len() {
        let key = keys[ki];
        ki += 1;
        let mut at = match find_bytes(map, key) {
            Some(k) => k + key.len(),
            None => continue,
        };
        loop {
            while at < map.len() && map[at] == b' ' {
                at += 1;
            }
            if at >= map.len() || map[at] == b']' {
                break;
            }
            let start = at;
            while at < map.len() && map[at] != b' ' {
                at += 1;
            }
            let who = &map[start..at];
            while at < map.len() && map[at] == b' ' {
                at += 1;
            }
            let open: &[u8] = b"(bytes ";
            if !map[at..].starts_with(open) {
                break;
            }
            at += open.len();
            let n0 = at;
            while at < map.len() && map[at] != b')' {
                at += 1;
            }
            let n = &map[n0..at];
            at += 1;
            if who == p {
                let mut j = 0;
                while j < c.count {
                    if c.params[j].get() == n {
                        return Some(j);
                    }
                    j += 1;
                }
                return None;
            }
        }
    }
    None
}

pub fn library_zero_terminated(name: &[u8], i: usize) -> bool {
    if name.starts_with(b"cxx/") {
        return false;
    }
    let c = match find_in(TABLE, name) {
        Some(c) => c,
        None => return false,
    };
    if i >= c.count {
        return false;
    }
    let p = c.params[i].get();
    let map = c.map.get();
    let key: &[u8] = b":zero-terminated [";
    let at = match find_bytes(map, key) {
        Some(k) => k + key.len(),
        None => return false,
    };
    let mut end = at;
    while end < map.len() && map[end] != b']' {
        end += 1;
    }
    if end == map.len() {
        return false;
    }
    let mut pos = at;
    while pos < end {
        while pos < end && map[pos] == b' ' {
            pos += 1;
        }
        let w0 = pos;
        while pos < end && map[pos] != b' ' {
            pos += 1;
        }
        if &map[w0..pos] == p {
            return true;
        }
    }
    false
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

pub struct Contract {
    pub map: Text,
    pub params: [Name; 8],
    pub count: usize,
}

pub fn find(name: &[u8]) -> Option<Contract> {
    let cxx: &[u8] = b"cxx/";
    if name.len() > cxx.len() && &name[..cxx.len()] == cxx {
        return find_in(CPP_TABLE, &name[cxx.len()..]);
    }
    match find_in(TABLE, name) {
        Some(c) => Some(c),
        None => find_in(C99_TABLE, name),
    }
}

fn find_in(table: &[u8], name: &[u8]) -> Option<Contract> {
    let mut at = 0;
    while let Some((start, end)) = next_form(table, &mut at) {
        let form = &table[start..end];
        let prefix: &[u8] = b"(extern ";
        if form.len() <= prefix.len() || &form[..prefix.len()] != prefix {
            continue;
        }
        let rest = &form[prefix.len()..];
        if rest.len() <= name.len() || &rest[..name.len()] != name || !is_ws(rest[name.len()]) {
            continue;
        }
        let mut r = name.len() + 1;
        while r < rest.len() && is_ws(rest[r]) {
            r += 1;
        }
        return row(&rest[r..]);
    }
    None
}

fn row(text: &[u8]) -> Option<Contract> {
    if text.is_empty() || text[0] != b'{' {
        return None;
    }
    let mut depth = 0;
    let mut i = 0;
    while i < text.len() {
        match text[i] {
            b'{' | b'[' | b'(' => depth += 1,
            b'}' | b']' | b')' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let mut c = Contract {
        map: Text::new(),
        params: [Name::new(); 8],
        count: 0,
    };
    let mut m = 0;
    let mut prev_ws = false;
    while m <= i {
        let b = text[m];
        if is_ws(b) {
            if !prev_ws {
                c.map.put(b" ");
                prev_ws = true;
            }
        } else {
            c.map.put(&[b]);
            prev_ws = false;
        }
        m += 1;
    }
    let mut k = i + 1;
    while k < text.len() && text[k] != b'[' {
        k += 1;
    }
    k += 1;
    let mut start = true;
    let mut depth = 0;
    while k < text.len() {
        let b = text[k];
        if depth == 0 && b == b']' {
            break;
        }
        if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
        } else if depth == 0 && b == b',' {
            start = true;
        } else if start && !is_ws(b) {
            let mut e = k;
            while e < text.len() && !is_ws(text[e]) && text[e] != b']' {
                e += 1;
            }
            if c.count == 8 {
                return None;
            }
            c.params[c.count] = Name::from(&text[k..e])?;
            c.count += 1;
            start = false;
            k = e;
            continue;
        }
        k += 1;
    }
    Some(c)
}
