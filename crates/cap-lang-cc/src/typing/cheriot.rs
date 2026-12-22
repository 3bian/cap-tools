// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const TABLE: &[u8] = include_bytes!("../../../../tables/cheriot/attributes.lisp");

pub struct Row {
    pub arguments: &'static [u8],
    pub lisp: &'static [u8],
    pub on: &'static [u8],
}

pub fn find(word: &[u8]) -> Option<Row> {
    let mut at = 0;
    while at < TABLE.len() {
        let mut end = at;
        while end < TABLE.len() && TABLE[end] != b'\n' {
            end += 1;
        }
        let line: &'static [u8] = &TABLE[at..end];
        at = end + 1;
        if !line.starts_with(b"(attribute ") {
            continue;
        }
        if spelled(between(line, b":spellings [", b']'), word) {
            return Some(Row {
                arguments: between(line, b":arguments [", b']'),
                lisp: braces(line, b":lisp {"),
                on: word_after(line, b":on :"),
            });
        }
    }
    None
}

pub fn known(word: &[u8]) -> bool {
    find(word).is_some()
}

pub fn argument_count(row: &Row) -> usize {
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

pub fn argument_kind(row: &Row, n: usize) -> &'static [u8] {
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

fn between(line: &'static [u8], open: &[u8], close: u8) -> &'static [u8] {
    let start = match find_text(line, open) {
        Some(s) => s + open.len(),
        None => return b"",
    };
    let mut end = start;
    while end < line.len() && line[end] != close {
        end += 1;
    }
    &line[start..end]
}

fn braces(line: &'static [u8], open: &[u8]) -> &'static [u8] {
    let start = match find_text(line, open) {
        Some(s) => s + open.len(),
        None => return b"",
    };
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

fn word_after(line: &'static [u8], key: &[u8]) -> &'static [u8] {
    let mut i = 0;
    while i + key.len() <= line.len() {
        if &line[i..i + key.len()] == key {
            let start = i + key.len();
            let mut end = start;
            while end < line.len() && line[end] != b' ' && line[end] != b'}' && line[end] != b',' {
                end += 1;
            }
            return &line[start..end];
        }
        i += 1;
    }
    b""
}
