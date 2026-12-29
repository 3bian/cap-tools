// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const TABLE: &[u8] = include_bytes!("../../../../tables/cheriot/attributes.lisp");

pub(crate) struct Row {
    pub arguments: &'static [u8],
    pub lisp: &'static [u8],
    pub on: &'static [u8],
}

pub fn known(word: &[u8]) -> bool {
    find(word).is_some()
}

pub(crate) fn argument_count(row: &Row) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < row.arguments.len() {
        if row.arguments[i] == b':' {
            n += 1;
        }
        i += 1;
    }
    n
}

pub(crate) fn argument_kind(row: &Row, n: usize) -> &'static [u8] {
    let mut k = 0;
    let mut i = 0;
    while i < row.arguments.len() {
        if row.arguments[i] == b':' {
            let mut j = i + 1;
            while j < row.arguments.len() && row.arguments[j] != b' ' {
                j += 1;
            }
            if k == n {
                return &row.arguments[i + 1..j];
            }
            k += 1;
            i = j;
        } else {
            i += 1;
        }
    }
    b""
}

fn between(line: &'static [u8], key: &[u8], open: u8, close: u8) -> &'static [u8] {
    let pos = match find_text(line, key) {
        Some(s) => skip_ws(line, s + key.len()),
        None => return b"",
    };
    if pos >= line.len() || line[pos] != open {
        return b"";
    }
    let start = pos + 1;
    let mut end = start;
    while end < line.len() && line[end] != close {
        end += 1;
    }
    &line[start..end]
}

fn braces(line: &'static [u8], key: &[u8]) -> &'static [u8] {
    let pos = match find_text(line, key) {
        Some(s) => skip_ws(line, s + key.len()),
        None => return b"",
    };
    if pos >= line.len() || line[pos] != b'{' {
        return b"";
    }
    let start = pos + 1;
    let mut depth = 1;
    let mut end = start;
    while end < line.len() {
        if line[end] == b'{' {
            depth += 1;
        } else if line[end] == b'}' {
            depth -= 1;
            if depth == 0 {
                break;
            }
        }
        end += 1;
    }
    &line[start..end]
}

pub(crate) fn find(word: &[u8]) -> Option<Row> {
    let mut at = 0;
    while at < TABLE.len() {
        while at < TABLE.len()
            && (TABLE[at] == b' ' || TABLE[at] == b'\t' || TABLE[at] == b'\n' || TABLE[at] == b'\r')
        {
            at += 1;
        }
        if at >= TABLE.len() {
            break;
        }
        if TABLE[at] == b';' {
            while at < TABLE.len() && TABLE[at] != b'\n' {
                at += 1;
            }
            continue;
        }
        if TABLE[at] != b'(' {
            at += 1;
            continue;
        }
        let start = at;
        let mut depth = 0u32;
        let mut in_str = false;
        while at < TABLE.len() {
            let b = TABLE[at];
            if in_str {
                if b == b'\\' && at + 1 < TABLE.len() {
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
        let form: &'static [u8] = &TABLE[start..at];
        if !form.starts_with(b"(attribute ") {
            continue;
        }
        if spelled(between(form, b":spellings", b'[', b']'), word) {
            return Some(Row {
                arguments: between(form, b":arguments", b'[', b']'),
                lisp: braces(form, b":lisp"),
                on: word_after(form, b":on"),
            });
        }
    }
    None
}

fn find_text(line: &[u8], text: &[u8]) -> Option<usize> {
    if text.len() > line.len() {
        return None;
    }
    let mut i = 0;
    while i + text.len() <= line.len() {
        if &line[i..i + text.len()] == text {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn same_name(spelling: &[u8], word: &[u8]) -> bool {
    let mut s = 0;
    let mut w = 0;
    while s < spelling.len() && w < word.len() {
        if s + 1 < spelling.len() && spelling[s] == b':' && spelling[s + 1] == b':' {
            if word[w] != b'/' {
                return false;
            }
            s += 2;
        } else {
            if spelling[s] != word[w] {
                return false;
            }
            s += 1;
        }
        w += 1;
    }
    s == spelling.len() && w == word.len()
}

fn skip_ws(line: &[u8], mut i: usize) -> usize {
    while i < line.len()
        && (line[i] == b' ' || line[i] == b'\t' || line[i] == b'\n' || line[i] == b'\r')
    {
        i += 1;
    }
    i
}

fn spelled(list: &[u8], word: &[u8]) -> bool {
    let mut i = 0;
    while i < list.len() {
        if list[i] == b'"' {
            let mut j = i + 1;
            while j < list.len() && list[j] != b'"' {
                j += 1;
            }
            if same_name(&list[i + 1..j], word) {
                return true;
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
    false
}

fn word_after(line: &'static [u8], key: &[u8]) -> &'static [u8] {
    let mut pos = match find_text(line, key) {
        Some(s) => skip_ws(line, s + key.len()),
        None => return b"",
    };
    if pos < line.len() && line[pos] == b':' {
        pos += 1;
    }
    let start = pos;
    let mut end = start;
    while end < line.len()
        && line[end] != b' '
        && line[end] != b'\t'
        && line[end] != b'\n'
        && line[end] != b'\r'
        && line[end] != b'}'
        && line[end] != b','
    {
        end += 1;
    }
    &line[start..end]
}
