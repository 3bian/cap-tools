// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub fn one_of(word: &[u8], list: &[&[u8]]) -> bool {
    index_of(word, list).is_some()
}

pub fn index_of(word: &[u8], list: &[&[u8]]) -> Option<usize> {
    let mut i = 0;
    while i < list.len() {
        if list[i] == word {
            return Some(i);
        }
        i += 1;
    }
    None
}

pub fn find(text: &[u8], part: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i + part.len() <= text.len() {
        if &text[i..i + part.len()] == part {
            return Some(i);
        }
        i += 1;
    }
    None
}

pub fn trim(text: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut end = text.len();
    while start < end && blank(text[start]) {
        start += 1;
    }
    while end > start && blank(text[end - 1]) {
        end -= 1;
    }
    &text[start..end]
}

fn blank(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n'
}

pub fn copy(out: &mut [u8], from: &[u8]) -> usize {
    let n = if from.len() < out.len() {
        from.len()
    } else {
        out.len()
    };
    out[..n].copy_from_slice(&from[..n]);
    n
}

pub fn append(out: &mut [u8], at: usize, part: &[u8]) -> usize {
    if at >= out.len() {
        return at;
    }
    at + copy(&mut out[at..], part)
}
