// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub fn holds(text: &[u8], set: &[u8]) -> bool {
    let mut at = 0;
    spaces(text, &mut at);
    if at >= text.len() || text[at] != b'[' {
        return false;
    }
    at += 1;
    let r = predicate(text, &mut at, set);
    spaces(text, &mut at);
    r && at < text.len() && text[at] == b']'
}

pub fn first_end(text: &[u8]) -> usize {
    let mut at = 1;
    spaces(text, &mut at);
    skip(text, &mut at);
    at
}

pub fn is_set(set: &[u8], name: &[u8], value: Option<&[u8]>) -> bool {
    let mut start = 0;
    while start < set.len() {
        let mut end = start;
        while end < set.len() && set[end] != b'\n' {
            end += 1;
        }
        let line = &set[start..end];
        let found = match value {
            None => line == name,
            Some(v) => {
                line.len() == name.len() + v.len() + 3
                    && &line[..name.len()] == name
                    && &line[name.len()..name.len() + 2] == b"=\""
                    && &line[name.len() + 2..line.len() - 1] == v
                    && line[line.len() - 1] == b'"'
            }
        };
        if found {
            return true;
        }
        start = end + 1;
    }
    false
}

fn spaces(text: &[u8], at: &mut usize) {
    while *at < text.len() && (text[*at] == b' ' || text[*at] == b'\n') {
        *at += 1;
    }
}

fn word<'a>(text: &'a [u8], at: &mut usize) -> &'a [u8] {
    if *at < text.len() && text[*at] == b':' {
        *at += 1;
    }
    let start = *at;
    while *at < text.len() && text[*at] != b' ' && text[*at] != b']' && text[*at] != b'[' {
        *at += 1;
    }
    &text[start..*at]
}

fn string<'a>(text: &'a [u8], at: &mut usize) -> &'a [u8] {
    *at += 1;
    let start = *at;
    while *at < text.len() && text[*at] != b'"' {
        if text[*at] == b'\\' {
            *at += 1;
        }
        *at += 1;
    }
    let end = if *at > text.len() { text.len() } else { *at };
    *at += 1;
    &text[start..end]
}

fn skip(text: &[u8], at: &mut usize) {
    if *at >= text.len() {
        return;
    }
    if text[*at] == b'"' {
        string(text, at);
        return;
    }
    if text[*at] != b'[' {
        word(text, at);
        return;
    }
    let mut depth = 0u32;
    while *at < text.len() {
        let c = text[*at];
        if c == b'"' {
            string(text, at);
            continue;
        }
        *at += 1;
        if c == b'[' {
            depth += 1;
        } else if c == b']' {
            depth -= 1;
            if depth == 0 {
                return;
            }
        }
    }
}

fn predicate(text: &[u8], at: &mut usize, set: &[u8]) -> bool {
    spaces(text, at);
    if *at >= text.len() {
        return false;
    }
    if text[*at] != b'[' {
        let name = word(text, at);
        return !name.is_empty() && is_set(set, name, None);
    }
    *at += 1;
    spaces(text, at);
    let name = word(text, at);
    spaces(text, at);
    let mut result = false;
    if *at < text.len() && text[*at] == b'"' {
        let value = string(text, at);
        result = is_set(set, name, Some(value));
    } else if *at < text.len() && text[*at] == b'[' {
        *at += 1;
        let mut all = true;
        let mut any = false;
        let mut count = 0u32;
        let mut first = false;
        loop {
            spaces(text, at);
            if *at >= text.len() || text[*at] == b']' {
                break;
            }
            let before = *at;
            let v = predicate(text, at, set);
            if *at == before {
                skip(text, at);
            }
            if count == 0 {
                first = v;
            }
            all = all && v;
            any = any || v;
            count += 1;
        }
        *at += 1;
        result = match name {
            b"all" => all,
            b"any" => any,
            b"not" => count == 1 && !first,
            _ => false,
        };
    }
    loop {
        spaces(text, at);
        if *at >= text.len() {
            break;
        }
        if text[*at] == b']' {
            *at += 1;
            break;
        }
        skip(text, at);
    }
    result
}
