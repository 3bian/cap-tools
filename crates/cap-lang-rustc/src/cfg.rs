// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::byte_stream::ByteStream;

pub fn first_end(text: &[u8]) -> usize {
    let mut s = ByteStream::new(text);
    s.advance(1);
    skip_spaces(&mut s);
    skip(&mut s);
    s.offset()
}

pub fn holds(text: &[u8], set: &[u8]) -> bool {
    let mut s = ByteStream::new(text);
    skip_spaces(&mut s);
    if !s.eat_byte(b'[') {
        return false;
    }
    let r = predicate(&mut s, set);
    skip_spaces(&mut s);
    r && s.peek() == Some(b']')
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

fn is_space(b: u8) -> bool {
    b == b' ' || b == b'\n'
}

fn is_word_byte(b: u8) -> bool {
    b != b' ' && b != b']' && b != b'['
}

fn predicate(s: &mut ByteStream, set: &[u8]) -> bool {
    skip_spaces(s);
    if s.is_empty() {
        return false;
    }
    if s.peek() != Some(b'[') {
        let name = word(s);
        return !name.is_empty() && is_set(set, name, None);
    }
    let _ = s.next();
    skip_spaces(s);
    let name = word(s);
    skip_spaces(s);
    let mut result = false;
    if s.peek() == Some(b'"') {
        let value = string(s);
        result = is_set(set, name, Some(value));
    } else if s.eat_byte(b'[') {
        let mut all = true;
        let mut any = false;
        let mut count = 0u32;
        let mut first = false;
        loop {
            skip_spaces(s);
            if s.is_empty() || s.peek() == Some(b']') {
                break;
            }
            let before = s.offset();
            let v = predicate(s, set);
            if s.offset() == before {
                skip(s);
            }
            if count == 0 {
                first = v;
            }
            all = all && v;
            any = any || v;
            count += 1;
        }
        let _ = s.next();
        result = match name {
            b"all" => all,
            b"any" => any,
            b"not" => count == 1 && !first,
            _ => false,
        };
    }
    loop {
        skip_spaces(s);
        if s.is_empty() {
            break;
        }
        if s.eat_byte(b']') {
            break;
        }
        skip(s);
    }
    result
}

fn skip(s: &mut ByteStream) {
    match s.peek() {
        None => {}
        Some(b'"') => {
            let _ = string(s);
        }
        Some(b'[') => {
            let mut depth = 0u32;
            while let Some(c) = s.peek() {
                if c == b'"' {
                    let _ = string(s);
                    continue;
                }
                let _ = s.next();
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
        Some(_) => {
            let _ = word(s);
        }
    }
}

fn skip_spaces(s: &mut ByteStream) {
    s.skip_while(is_space);
}

fn string<'a>(s: &mut ByteStream<'a>) -> &'a [u8] {
    let _ = s.next();
    let start = s.offset();
    while let Some(b) = s.peek() {
        if b == b'"' {
            break;
        }
        let _ = s.next();
        if b == b'\\' {
            let _ = s.next();
        }
    }
    let end = s.offset();
    let _ = s.next();
    &s.bytes()[start..end]
}

fn word<'a>(s: &mut ByteStream<'a>) -> &'a [u8] {
    let _ = s.eat_byte(b':');
    s.take_while(is_word_byte)
}
