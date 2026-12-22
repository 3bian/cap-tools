// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub fn opener(c: u8) -> bool {
    c == b'(' || c == b'[' || c == b'{'
}

pub fn closer(c: u8) -> bool {
    c == b')' || c == b']' || c == b'}'
}

pub fn space(c: u8) -> bool {
    c == b' ' || c == b',' || c == b'\n'
}

pub fn datum_end(text: &[u8], at: usize) -> usize {
    let mut i = at;
    if i < text.len() && opener(text[i]) {
        let mut depth = 0;
        while i < text.len() {
            if opener(text[i]) {
                depth += 1;
            } else if closer(text[i]) {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            } else if text[i] == b'"' {
                i += 1;
                while i < text.len() && text[i] != b'"' {
                    if text[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            i += 1;
        }
        return i;
    }
    while i < text.len() && !space(text[i]) && !closer(text[i]) && !opener(text[i]) {
        i += 1;
    }
    i
}

pub fn element(text: &[u8], index: usize) -> Option<(usize, usize)> {
    if text.is_empty() {
        return None;
    }
    if !opener(text[0]) {
        if index == 0 {
            return Some((0, text.len()));
        }
        return None;
    }
    let mut i = 1;
    let mut k = 0;
    while i < text.len() {
        while i < text.len() && space(text[i]) {
            i += 1;
        }
        if i >= text.len() || closer(text[i]) {
            return None;
        }
        let end = datum_end(text, i);
        if k == index {
            return Some((i, end));
        }
        k += 1;
        i = end;
    }
    None
}

pub fn count(text: &[u8]) -> usize {
    let mut k = 0;
    while element(text, k).is_some() {
        k += 1;
    }
    k
}

pub fn head(text: &[u8]) -> (usize, usize) {
    match element(text, 0) {
        Some((a, b)) => {
            if a < text.len() && opener(text[a]) {
                (a, a)
            } else {
                (a, b)
            }
        }
        None => (0, 0),
    }
}
