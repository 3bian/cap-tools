// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::text_buf::TextBuf;

use crate::bindings::Bindings;
use crate::tys::{closer, datum_end, element, opener, put, space};

const BASIC: [(&[u8], u8, &[u8]); 20] = [
    (b"i8", b'a', b"i8"),
    (b"i16", b's', b"i16"),
    (b"i32", b'l', b"i32"),
    (b"i64", b'x', b"i64"),
    (b"i128", b'n', b"i128"),
    (b"isize", b'i', b"isize"),
    (b"u8", b'h', b"u8"),
    (b"u16", b't', b"u16"),
    (b"u32", b'm', b"u32"),
    (b"u64", b'y', b"u64"),
    (b"u128", b'o', b"u128"),
    (b"usize", b'j', b"usize"),
    (b"f32", b'f', b"f32"),
    (b"f64", b'd', b"f64"),
    (b"bool", b'b', b"bool"),
    (b"char32", b'c', b"char"),
    (b"str", b'e', b"str"),
    (b"unit", b'u', b"()"),
    (b"never", b'z', b"!"),
    (b"_", b'p', b"_"),
];

pub fn demangle(name: &[u8], function: bool, w: &mut TextBuf) -> bool {
    if !is_instance(name) {
        return false;
    }
    let mut path = [0u8; 512];
    let mut p = TextBuf::new(&mut path);
    let whole = match rust_path(name, 2, function, &mut p) {
        Some(end) => end == name.len(),
        None => false,
    };
    let l = p.len();
    let member = name[2..].starts_with(b"NvM") || name[2..].starts_with(b"INvM");
    let mut separators = if member { 1 } else { 0 };
    let mut k = 0;
    while k + 2 < l && path[k] != b'<' {
        if path[k] == b':' && path[k + 1] == b':' && path[k + 2] != b'<' {
            if separators == 0 {
                put(w, b"crate::");
                break;
            }
            separators -= 1;
            k += 1;
        }
        k += 1;
    }
    put(w, &path[..l]);
    whole
}

pub fn encode_type(text: &[u8], module: &[u8], w: &mut TextBuf) -> bool {
    let a = skip_space(text, 0);
    if a >= text.len() {
        return false;
    }
    if !opener(text[a]) {
        let word = &text[a..datum_end(text, a)];
        if let Some(letter) = basic(word) {
            put(w, &[letter]);
            return true;
        }
        if !word.is_empty()
            && word[0].is_ascii_uppercase()
            && !word.contains(&b'.')
            && !word.contains(&b'/')
        {
            item_path(b't', module, word, w);
            return true;
        }
        if word.starts_with(b"_R") {
            put(w, &word[2..]);
            return true;
        }
        if !word.is_empty()
            && (word[0].is_ascii_digit()
                || (word[0] == b'-' && word.len() > 1 && word[1].is_ascii_digit()))
        {
            let neg = word[0] == b'-';
            let digits = if neg { &word[1..] } else { word };
            let mut val: u64 = 0;
            let mut ok = true;
            let mut i = 0;
            while i < digits.len() {
                if !digits[i].is_ascii_digit() {
                    ok = false;
                    break;
                }
                val = val.wrapping_mul(10).wrapping_add((digits[i] - b'0') as u64);
                i += 1;
            }
            if ok {
                put(w, if neg { b"Kin" } else { b"Kj" });
                let mut hex_buf = [0u8; 16];
                let mut hw = TextBuf::new(&mut hex_buf);
                let _ = hw.hex(b"", val);
                put(w, hw.as_slice());
                put(w, b"_");
                return true;
            }
        }
        if word == b"true" || word == b"false" {
            put(w, if word == b"true" { b"Kb1_" } else { b"Kb0_" });
            return true;
        }
        return false;
    }
    let (ha, hb) = match element(&text[a..], 0) {
        Some(x) => x,
        None => return false,
    };
    let list = &text[a..datum_end(text, a)];
    let head = &list[ha..hb];
    if head == b"lease" {
        let mode = match element(list, 1) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        let inner = match element(list, 2) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        put(w, if mode == b"write" { b"Q" } else { b"R" });
        return encode_type(inner, module, w);
    }
    if head == b"instance" || head == b"tuple" {
        let first = if head == b"instance" {
            let s = match element(list, 1) {
                Some((x, y)) => &list[x..y],
                None => return false,
            };
            if s.contains(&b'.') {
                return false;
            }
            put(w, b"I");
            item_path(b't', module, s, w);
            2
        } else {
            put(w, b"T");
            1
        };
        let mut k = first;
        while let Some((x, y)) = element(list, k) {
            let part = &list[x..y];
            if part.starts_with(b":") {
                k += 2;
                continue;
            }
            if !encode_type(part, module, w) {
                return false;
            }
            k += 1;
        }
        put(w, b"E");
        return true;
    }
    if head == b"closure" || head == b"fn" {
        put(w, b"F");
        if let Some((px, py)) = element(list, 1) {
            let params = &list[px..py];
            let mut k = 0;
            while let Some((x, y)) = element(params, k) {
                if !encode_type(&params[x..y], module, w) {
                    put(w, b"p");
                }
                k += 1;
            }
        }
        put(w, b"E");
        if let Some((rx, ry)) = element(list, 2) {
            if !encode_type(&list[rx..ry], module, w) {
                put(w, b"p");
            }
        } else {
            put(w, b"u");
        }
        return true;
    }
    if head == b"future" {
        put(w, b"G");
        if let Some((x, y)) = element(list, 1) {
            if !encode_type(&list[x..y], module, w) {
                put(w, b"p");
            }
        } else {
            put(w, b"u");
        }
        return true;
    }
    if head == b"generator" {
        put(w, b"Y");
        if let Some((x, y)) = element(list, 1) {
            if !encode_type(&list[x..y], module, w) {
                put(w, b"p");
            }
        } else {
            put(w, b"u");
        }
        if let Some((x, y)) = element(list, 2) {
            if !encode_type(&list[x..y], module, w) {
                put(w, b"p");
            }
        } else {
            put(w, b"u");
        }
        return true;
    }
    if head == b"impl-trait" {
        put(w, b"p");
        return true;
    }
    if head == b"dyn" {
        let inner = match element(list, 1) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        put(w, b"D");
        return encode_type(inner, module, w);
    }
    if head == b"ptr" {
        let inner = match element(list, 1) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        put(w, b"P");
        return encode_type(inner, module, w);
    }
    if head == b"slice" || head == b"slice-mut" {
        let inner = match element(list, 1) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        put(w, b"S");
        return encode_type(inner, module, w);
    }
    if head == b"array" {
        let elem = match element(list, 1) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        let len = match element(list, 2) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        put(w, b"A");
        return encode_type(elem, module, w) && encode_type(len, module, w);
    }
    false
}

pub fn instance_name(
    function: bool,
    module: &[u8],
    name: &[u8],
    b: &Bindings,
    w: &mut TextBuf,
) -> bool {
    put(w, b"_RI");
    item_path(if function { b'v' } else { b't' }, module, name, w);
    let mut k = 0;
    while k < b.count {
        if !encode_type(b.value(k), module, w) {
            return false;
        }
        k += 1;
    }
    put(w, b"E");
    true
}

pub fn is_instance(name: &[u8]) -> bool {
    name.len() > 2 && name.starts_with(b"_R")
}

pub fn member_name(
    module: &[u8],
    name: &[u8],
    own: &[u8],
    b: &Bindings,
    impl_count: usize,
    w: &mut TextBuf,
) -> bool {
    let mut dot = 0;
    let mut type_dot = 0;
    let mut i = 0;
    while i < name.len() {
        if name[i] == b'.' {
            type_dot = dot;
            dot = i;
        }
        i += 1;
    }
    if dot == 0 {
        return false;
    }
    let generic = b.count > impl_count;
    put(w, if generic { b"_RI" } else { b"_R" });
    put(w, b"NvM");
    module_path(module, &name[..type_dot], w);
    if !encode_type(own, module, w) {
        return false;
    }
    identifier(&name[dot + 1..], w);
    if generic {
        let mut k = impl_count;
        while k < b.count {
            if !encode_type(b.value(k), module, w) {
                return false;
            }
            k += 1;
        }
        put(w, b"E");
    }
    true
}

pub fn substitute(text: &[u8], b: &Bindings, w: &mut TextBuf) {
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if space(c) || opener(c) || closer(c) {
            put(w, &text[i..i + 1]);
            i += 1;
            continue;
        }
        if c == b'"' {
            let end = datum_end(text, i);
            let end = if end > i { end } else { i + 1 };
            let mut j = i + 1;
            while j < text.len() && text[j] != b'"' {
                if text[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
            let stop = if j < text.len() { j + 1 } else { end };
            put(w, &text[i..stop]);
            i = stop;
            continue;
        }
        let end = datum_end(text, i);
        let end = if end > i { end } else { i + 1 };
        match b.find(&text[i..end]) {
            Some(k) if b.bound[k] => put(w, b.value(k)),
            _ => put(w, &text[i..end]),
        }
        i = end;
    }
}

pub fn unify(pattern: &[u8], actual: &[u8], b: &mut Bindings) -> bool {
    let mut p = skip_space(pattern, 0);
    let mut a = skip_space(actual, 0);
    while p < pattern.len() {
        if a >= actual.len() {
            return false;
        }
        let pe = datum_end(pattern, p);
        if opener(pattern[p]) || closer(pattern[p]) {
            if closer(pattern[p]) && actual[a] == b':' {
                let ke = datum_end(actual, a);
                let ve = datum_end(actual, skip_space(actual, ke));
                a = skip_space(actual, ve);
                continue;
            }
            if actual[a] != pattern[p] {
                return false;
            }
            p = skip_space(pattern, p + 1);
            a = skip_space(actual, a + 1);
            continue;
        }
        let ae = datum_end(actual, a);
        match b.find(&pattern[p..pe]) {
            Some(k) => {
                if !b.bind(k, &actual[a..ae]) {
                    return false;
                }
            }
            None => {
                if pattern[p..pe] != actual[a..ae] {
                    return false;
                }
            }
        }
        p = skip_space(pattern, pe);
        a = skip_space(actual, ae);
    }
    a >= actual.len()
}

fn basic(word: &[u8]) -> Option<u8> {
    let mut i = 0;
    while i < BASIC.len() {
        if BASIC[i].0 == word {
            return Some(BASIC[i].1);
        }
        i += 1;
    }
    None
}

fn basic_rust(letter: u8) -> Option<&'static [u8]> {
    let mut i = 0;
    while i < BASIC.len() {
        if BASIC[i].1 == letter {
            return Some(BASIC[i].2);
        }
        i += 1;
    }
    None
}

fn decimal(s: &[u8], mut at: usize) -> Option<(usize, usize)> {
    let start = at;
    let mut n = 0usize;
    while at < s.len() && s[at].is_ascii_digit() {
        n = n * 10 + (s[at] - b'0') as usize;
        at += 1;
    }
    if at == start { None } else { Some((n, at)) }
}

fn identifier(name: &[u8], w: &mut TextBuf) {
    put_decimal(w, name.len() as u64);
    if !name.is_empty() && (name[0].is_ascii_digit() || name[0] == b'_') {
        put(w, b"_");
    }
    put(w, name);
}

fn identifiers(path: &[u8], w: &mut TextBuf) {
    let mut start = 0;
    let mut i = 0;
    while i <= path.len() {
        if i == path.len() || path[i] == b'.' {
            identifier(&path[start..i], w);
            start = i + 1;
        }
        i += 1;
    }
}

fn item_path(namespace: u8, module: &[u8], name: &[u8], w: &mut TextBuf) {
    let mut dot = name.len();
    let mut i = 0;
    while i < name.len() {
        if name[i] == b'.' {
            dot = i;
        }
        i += 1;
    }
    put(w, b"N");
    put(w, &[namespace]);
    if dot == name.len() {
        module_path(module, b"", w);
        identifier(name, w);
    } else {
        module_path(module, &name[..dot], w);
        identifier(&name[dot + 1..], w);
    }
}

fn module_path(module: &[u8], inner: &[u8], w: &mut TextBuf) {
    let mut k = 1;
    while k < segments(module) + segments(inner) {
        put(w, b"Nt");
        k += 1;
    }
    put(w, b"C");
    identifiers(module, w);
    if !inner.is_empty() {
        identifiers(inner, w);
    }
}

fn put_decimal(w: &mut TextBuf, value: u64) {
    let mut digits = [0u8; 20];
    let n = cap_common::text::number::decimal(value, &mut digits);
    put(w, &digits[..n]);
}

fn read_identifier(s: &[u8], at: usize) -> Option<(usize, usize, usize)> {
    let (n, mut at) = decimal(s, at)?;
    if at < s.len() && s[at] == b'_' {
        at += 1;
    }
    if at + n > s.len() {
        return None;
    }
    Some((at, at + n, at + n))
}

fn rust_path(s: &[u8], at: usize, value: bool, w: &mut TextBuf) -> Option<usize> {
    if at >= s.len() {
        return None;
    }
    match s[at] {
        b'C' => {
            let (_, _, end) = read_identifier(s, at + 1)?;
            Some(end)
        }
        b'N' => {
            if at + 1 >= s.len() {
                return None;
            }
            let before = w.len();
            let inner = rust_path(s, at + 2, value, w)?;
            if w.len() > before {
                put(w, b"::");
            }
            let (a, b, end) = read_identifier(s, inner)?;
            put(w, &s[a..b]);
            Some(end)
        }
        b'M' => {
            let mut skip = [0u8; 512];
            let mut sw = TextBuf::new(&mut skip);
            let at = rust_path(s, at + 1, value, &mut sw)?;
            let mut own = [0u8; 512];
            let mut ow = TextBuf::new(&mut own);
            let end = rust_type(s, at, &mut ow)?;
            let ol = ow.len();
            let mut k = 0;
            while k < ol && own[k] != b'<' {
                k += 1;
            }
            put(w, &own[..k]);
            if value && k < ol {
                put(w, b"::");
                put(w, &own[k..ol]);
            }
            Some(end)
        }
        b'I' => {
            let mut at = rust_path(s, at + 1, value, w)?;
            put(w, if value { b"::<" } else { b"<" });
            let mut first = true;
            while at < s.len() && s[at] != b'E' {
                if !first {
                    put(w, b", ");
                }
                first = false;
                at = rust_type(s, at, w)?;
            }
            put(w, b">");
            Some(at + 1)
        }
        _ => None,
    }
}

fn rust_type(s: &[u8], at: usize, w: &mut TextBuf) -> Option<usize> {
    if at >= s.len() {
        return None;
    }
    let c = s[at];
    if let Some(r) = basic_rust(c) {
        put(w, r);
        return Some(at + 1);
    }
    match c {
        b'R' => {
            put(w, b"&");
            rust_type(s, at + 1, w)
        }
        b'Q' => {
            put(w, b"&mut ");
            rust_type(s, at + 1, w)
        }
        b'T' => {
            put(w, b"(");
            let mut at = at + 1;
            let mut k = 0;
            while at < s.len() && s[at] != b'E' {
                if k > 0 {
                    put(w, b", ");
                }
                at = rust_type(s, at, w)?;
                k += 1;
            }
            if k == 1 {
                put(w, b",");
            }
            put(w, b")");
            Some(at + 1)
        }
        b'K' => {
            if at + 2 >= s.len() {
                return None;
            }
            let ty = s[at + 1];
            let mut p = at + 2;
            let neg = if p < s.len() && s[p] == b'n' {
                p += 1;
                true
            } else {
                false
            };
            let start = p;
            let mut val: u64 = 0;
            while p < s.len() && s[p] != b'_' {
                let d = match s[p] {
                    b'0' | b'1' | b'2' | b'3' | b'4' | b'5' | b'6' | b'7' | b'8' | b'9' => {
                        (s[p] - b'0') as u64
                    }
                    b'a' | b'b' | b'c' | b'd' | b'e' | b'f' => (s[p] - b'a' + 10) as u64,
                    _ => return None,
                };
                val = (val << 4) | d;
                p += 1;
            }
            if p == start || p >= s.len() || s[p] != b'_' {
                return None;
            }
            if ty == b'b' {
                put(w, if val != 0 { b"true" } else { b"false" });
            } else {
                if neg {
                    put(w, b"-");
                }
                put_decimal(w, val);
            }
            Some(p + 1)
        }
        b'F' => {
            let mut skip = [0u8; 512];
            let mut sw = TextBuf::new(&mut skip);
            let mut at = at + 1;
            while at < s.len() && s[at] != b'E' {
                at = rust_type(s, at, &mut sw)?;
            }
            if at >= s.len() || s[at] != b'E' {
                return None;
            }
            let end = rust_type(s, at + 1, &mut sw)?;
            put(w, b"_");
            Some(end)
        }
        b'G' => {
            let mut skip = [0u8; 512];
            let mut sw = TextBuf::new(&mut skip);
            let end = rust_type(s, at + 1, &mut sw)?;
            put(w, b"_");
            Some(end)
        }
        b'Y' => {
            let mut skip = [0u8; 512];
            let mut sw = TextBuf::new(&mut skip);
            let at = rust_type(s, at + 1, &mut sw)?;
            let end = rust_type(s, at, &mut sw)?;
            put(w, b"_");
            Some(end)
        }
        b'P' => {
            put(w, b"*const ");
            rust_type(s, at + 1, w)
        }
        b'S' => {
            put(w, b"[");
            let end = rust_type(s, at + 1, w)?;
            put(w, b"]");
            Some(end)
        }
        b'A' => {
            put(w, b"[");
            let at = rust_type(s, at + 1, w)?;
            put(w, b"; ");
            let end = rust_type(s, at, w)?;
            put(w, b"]");
            Some(end)
        }
        b'D' => {
            put(w, b"dyn ");
            rust_type(s, at + 1, w)
        }
        _ => rust_path(s, at, false, w),
    }
}

fn segments(path: &[u8]) -> usize {
    if path.is_empty() {
        return 0;
    }
    let mut n = 1;
    let mut i = 0;
    while i < path.len() {
        if path[i] == b'.' {
            n += 1;
        }
        i += 1;
    }
    n
}

fn skip_space(text: &[u8], mut i: usize) -> usize {
    while i < text.len() && space(text[i]) {
        i += 1;
    }
    i
}
