// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const TEXT: usize = 1024;
pub const ITEMS: usize = 64;

pub struct Text {
    pub bytes: [u8; TEXT],
    pub length: usize,
    full: bool,
}

impl Text {
    pub fn new() -> Text {
        Text {
            bytes: [0; TEXT],
            length: 0,
            full: false,
        }
    }

    pub fn put(&mut self, b: &[u8]) {
        if self.length + b.len() > TEXT {
            self.full = true;
            return;
        }
        self.bytes[self.length..self.length + b.len()].copy_from_slice(b);
        self.length += b.len();
    }

    pub fn get(&self) -> Option<&[u8]> {
        if self.full {
            return None;
        }
        Some(&self.bytes[..self.length])
    }
}

fn space(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' || c == b','
}

fn open(c: u8) -> bool {
    c == b'(' || c == b'[' || c == b'{'
}

fn close(c: u8) -> bool {
    c == b')' || c == b']' || c == b'}'
}

pub fn datum_end(s: &[u8], i: usize) -> usize {
    if i >= s.len() {
        return i;
    }
    if s[i] == b'"' {
        let mut j = i + 1;
        while j < s.len() && s[j] != b'"' {
            if s[j] == b'\\' {
                j += 1;
            }
            j += 1;
        }
        return if j < s.len() { j + 1 } else { j };
    }
    if open(s[i]) {
        let mut depth = 0;
        let mut j = i;
        while j < s.len() {
            let c = s[j];
            if c == b'"' {
                j = datum_end(s, j);
                continue;
            }
            if c == b';' {
                while j < s.len() && s[j] != b'\n' {
                    j += 1;
                }
                continue;
            }
            if open(c) {
                depth += 1;
            } else if close(c) {
                depth -= 1;
                if depth == 0 {
                    return j + 1;
                }
            }
            j += 1;
        }
        return j;
    }
    let mut j = i;
    while j < s.len() && !space(s[j]) && !open(s[j]) && !close(s[j]) && s[j] != b'"' {
        j += 1;
    }
    if j == i {
        j += 1;
    }
    j
}

pub struct Items {
    pub starts: [usize; ITEMS],
    pub ends: [usize; ITEMS],
    pub broken: [bool; ITEMS],
    pub count: usize,
}

pub fn items(s: &[u8]) -> Option<Items> {
    let mut it = Items {
        starts: [0; ITEMS],
        ends: [0; ITEMS],
        broken: [false; ITEMS],
        count: 0,
    };
    if s.len() < 2 || !open(s[0]) {
        return None;
    }
    let mut i = 1;
    let last = s.len() - 1;
    let mut line = false;
    while i < last {
        let c = s[i];
        if space(c) {
            if c == b'\n' {
                line = true;
            }
            i += 1;
            continue;
        }
        if c == b';' {
            return None;
        }
        if it.count == ITEMS {
            return None;
        }
        let e = datum_end(s, i);
        it.starts[it.count] = i;
        it.ends[it.count] = e;
        it.broken[it.count] = line;
        it.count += 1;
        line = false;
        i = e;
    }
    Some(it)
}

fn separator(out: &mut Text, s: &[u8], it: &Items, k: usize) {
    if k == 0 {
        return;
    }
    if it.broken[k] {
        let mut j = it.starts[k];
        while j > it.ends[k - 1] && s[j - 1] != b'\n' {
            j -= 1;
        }
        out.put(b"\n");
        out.put(&s[j..it.starts[k]]);
    } else {
        out.put(b", ");
    }
}

pub fn parameters(s: &[u8]) -> Option<Text> {
    let it = items(s)?;
    let mut out = Text::new();
    out.put(b"[");
    let mut k = 0;
    while k < it.count {
        let p = &s[it.starts[k]..it.ends[k]];
        separator(&mut out, s, &it, k);
        if p[0] != b'(' {
            return None;
        }
        let inner = items(p)?;
        let mut j = 0;
        while j < inner.count {
            if j > 0 {
                out.put(b" ");
            }
            out.put(&p[inner.starts[j]..inner.ends[j]]);
            j += 1;
        }
        k += 1;
    }
    out.put(b"]");
    out.get()?;
    Some(out)
}

pub fn bindings(s: &[u8]) -> Option<Text> {
    let it = items(s)?;
    let mut out = Text::new();
    out.put(b"[");
    let mut k = 0;
    while k < it.count {
        let b = &s[it.starts[k]..it.ends[k]];
        separator(&mut out, s, &it, k);
        if b[0] != b'(' {
            return None;
        }
        let inner = items(b)?;
        if inner.count == 2 {
            out.put(&b[inner.starts[0]..inner.ends[0]]);
            out.put(b" ");
            out.put(&b[inner.starts[1]..inner.ends[1]]);
        } else if inner.count == 3 {
            out.put(&b[inner.starts[0]..inner.ends[0]]);
            out.put(b" (the ");
            out.put(&b[inner.starts[1]..inner.ends[1]]);
            out.put(b" ");
            out.put(&b[inner.starts[2]..inner.ends[2]]);
            out.put(b")");
        } else {
            return None;
        }
        k += 1;
    }
    out.put(b"]");
    out.get()?;
    Some(out)
}

pub fn bracket(s: &[u8]) -> Option<Text> {
    if s.len() < 2 || s[0] != b'(' || s[s.len() - 1] != b')' {
        return None;
    }
    let mut out = Text::new();
    out.put(b"[");
    out.put(&s[1..s.len() - 1]);
    out.put(b"]");
    out.get()?;
    Some(out)
}

fn plain_symbol(v: &[u8]) -> bool {
    if v.is_empty() || v == b"true" || v == b"false" {
        return false;
    }
    let c = v[0];
    if !(c.is_ascii_alphabetic() || c == b'_') {
        return false;
    }
    let mut i = 1;
    while i < v.len() {
        let d = v[i];
        if !(d.is_ascii_alphanumeric()
            || d == b'_'
            || d == b'.'
            || d == b'+'
            || d == b'*'
            || d == b'/'
            || d == b'<'
            || d == b'>'
            || d == b'='
            || d == b'!'
            || d == b'?'
            || d == b'-')
        {
            return false;
        }
        i += 1;
    }
    true
}

fn value(out: &mut Text, v: &[u8]) {
    if plain_symbol(v) {
        out.put(b":");
    }
    out.put(v);
}

pub fn attributes(s: &[u8]) -> Option<Text> {
    let it = items(s)?;
    let mut out = Text::new();
    if it.count == 0 {
        return Some(out);
    }
    out.put(b"{");
    let mut k = 0;
    while k < it.count {
        let a = &s[it.starts[k]..it.ends[k]];
        separator(&mut out, s, &it, k);
        if a[0] == b':' {
            out.put(a);
            out.put(b" true");
        } else if a[0] == b'(' {
            let inner = items(a)?;
            if inner.count == 0 || a[inner.starts[0]] != b':' {
                return None;
            }
            out.put(&a[inner.starts[0]..inner.ends[0]]);
            out.put(b" ");
            if inner.count == 1 {
                out.put(b"true");
            } else if inner.count == 2 {
                value(&mut out, &a[inner.starts[1]..inner.ends[1]]);
            } else {
                out.put(b"[");
                let mut j = 1;
                while j < inner.count {
                    if j > 1 {
                        out.put(b" ");
                    }
                    out.put(&a[inner.starts[j]..inner.ends[j]]);
                    j += 1;
                }
                out.put(b"]");
            }
        } else {
            return None;
        }
        k += 1;
    }
    out.put(b"}");
    out.get()?;
    Some(out)
}

pub fn old_list(s: &[u8]) -> bool {
    if s.is_empty() || s[0] != b'(' {
        return false;
    }
    let mut i = 1;
    while i < s.len() && space(s[i]) {
        i += 1;
    }
    i < s.len() && (s[i] == b'(' || s[i] == b':' || s[i] == b')')
}
