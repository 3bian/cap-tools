// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::ty::{Writer, closer, datum_end, opener, space};

pub const PARAMETERS: usize = 8;
pub const ARGUMENT: usize = 256;

#[derive(Clone, Copy)]
pub struct Bindings {
    pub names: [[u8; 64]; PARAMETERS],
    pub name_lengths: [usize; PARAMETERS],
    pub values: [[u8; ARGUMENT]; PARAMETERS],
    pub value_lengths: [usize; PARAMETERS],
    pub bound: [bool; PARAMETERS],
    pub count: usize,
}

impl Bindings {
    pub fn of(names: &[u8]) -> Bindings {
        let mut b = Bindings {
            names: [[0; 64]; PARAMETERS],
            name_lengths: [0; PARAMETERS],
            values: [[0; ARGUMENT]; PARAMETERS],
            value_lengths: [0; PARAMETERS],
            bound: [false; PARAMETERS],
            count: 0,
        };
        let mut i = 0;
        while i < names.len() && b.count < PARAMETERS {
            while i < names.len() && space(names[i]) {
                i += 1;
            }
            let end = datum_end(names, i);
            if end > i && end - i <= 64 {
                b.names[b.count][..end - i].copy_from_slice(&names[i..end]);
                b.name_lengths[b.count] = end - i;
                b.count += 1;
            }
            i = if end > i { end } else { i + 1 };
        }
        b
    }

    pub fn find(&self, word: &[u8]) -> Option<usize> {
        let mut k = 0;
        while k < self.count {
            if &self.names[k][..self.name_lengths[k]] == word {
                return Some(k);
            }
            k += 1;
        }
        None
    }

    pub fn bind(&mut self, k: usize, value: &[u8]) -> bool {
        if self.bound[k] {
            return &self.values[k][..self.value_lengths[k]] == value;
        }
        if value.len() > ARGUMENT {
            return false;
        }
        self.values[k][..value.len()].copy_from_slice(value);
        self.value_lengths[k] = value.len();
        self.bound[k] = true;
        true
    }

    pub fn unbound(&self) -> Option<usize> {
        let mut k = 0;
        while k < self.count {
            if !self.bound[k] {
                return Some(k);
            }
            k += 1;
        }
        None
    }

    pub fn value(&self, k: usize) -> &[u8] {
        &self.values[k][..self.value_lengths[k]]
    }

    pub fn name(&self, k: usize) -> &[u8] {
        &self.names[k][..self.name_lengths[k]]
    }
}

fn skip_space(text: &[u8], mut i: usize) -> usize {
    while i < text.len() && space(text[i]) {
        i += 1;
    }
    i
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

pub fn substitute(text: &[u8], b: &Bindings, w: &mut Writer) {
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if space(c) || opener(c) || closer(c) {
            w.put(&text[i..i + 1]);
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
            w.put(&text[i..stop]);
            i = stop;
            continue;
        }
        let end = datum_end(text, i);
        let end = if end > i { end } else { i + 1 };
        match b.find(&text[i..end]) {
            Some(k) if b.bound[k] => w.put(b.value(k)),
            _ => w.put(&text[i..end]),
        }
        i = end;
    }
}

fn identifier(name: &[u8], w: &mut Writer) {
    w.number(name.len() as u64);
    if !name.is_empty() && (name[0].is_ascii_digit() || name[0] == b'_') {
        w.put(b"_");
    }
    w.put(name);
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

fn identifiers(path: &[u8], w: &mut Writer) {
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

fn module_path(module: &[u8], inner: &[u8], w: &mut Writer) {
    let mut k = 1;
    while k < segments(module) + segments(inner) {
        w.put(b"Nt");
        k += 1;
    }
    w.put(b"C");
    identifiers(module, w);
    if !inner.is_empty() {
        identifiers(inner, w);
    }
}

fn item_path(namespace: u8, module: &[u8], name: &[u8], w: &mut Writer) {
    let mut dot = name.len();
    let mut i = 0;
    while i < name.len() {
        if name[i] == b'.' {
            dot = i;
        }
        i += 1;
    }
    w.put(b"N");
    w.put(&[namespace]);
    if dot == name.len() {
        module_path(module, b"", w);
        identifier(name, w);
    } else {
        module_path(module, &name[..dot], w);
        identifier(&name[dot + 1..], w);
    }
}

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

pub fn encode_type(text: &[u8], module: &[u8], w: &mut Writer) -> bool {
    let a = skip_space(text, 0);
    if a >= text.len() {
        return false;
    }
    if !opener(text[a]) {
        let word = &text[a..datum_end(text, a)];
        if let Some(letter) = basic(word) {
            w.put(&[letter]);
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
            w.put(&word[2..]);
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
                w.put(if neg { b"Kin" } else { b"Kj" });
                let hex = b"0123456789abcdef";
                let mut tmp = [0u8; 16];
                let mut n = 0;
                let mut v = val;
                loop {
                    tmp[n] = hex[(v & 15) as usize];
                    n += 1;
                    v >>= 4;
                    if v == 0 {
                        break;
                    }
                }
                while n > 0 {
                    n -= 1;
                    w.put(&[tmp[n]]);
                }
                w.put(b"_");
                return true;
            }
        }
        if word == b"true" || word == b"false" {
            w.put(if word == b"true" { b"Kb1_" } else { b"Kb0_" });
            return true;
        }
        return false;
    }
    let (ha, hb) = match crate::ty::element(&text[a..], 0) {
        Some(x) => x,
        None => return false,
    };
    let list = &text[a..datum_end(text, a)];
    let head = &list[ha..hb];
    if head == b"lease" {
        let mode = match crate::ty::element(list, 1) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        let inner = match crate::ty::element(list, 2) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        w.put(if mode == b"write" { b"Q" } else { b"R" });
        return encode_type(inner, module, w);
    }
    if head == b"instance" || head == b"tuple" {
        let first = if head == b"instance" {
            let s = match crate::ty::element(list, 1) {
                Some((x, y)) => &list[x..y],
                None => return false,
            };
            if s.contains(&b'.') {
                return false;
            }
            w.put(b"I");
            item_path(b't', module, s, w);
            2
        } else {
            w.put(b"T");
            1
        };
        let mut k = first;
        while let Some((x, y)) = crate::ty::element(list, k) {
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
        w.put(b"E");
        return true;
    }
    if head == b"closure" || head == b"fn" {
        w.put(b"F");
        if let Some((px, py)) = crate::ty::element(list, 1) {
            let params = &list[px..py];
            let mut k = 0;
            while let Some((x, y)) = crate::ty::element(params, k) {
                if !encode_type(&params[x..y], module, w) {
                    w.put(b"p");
                }
                k += 1;
            }
        }
        w.put(b"E");
        if let Some((rx, ry)) = crate::ty::element(list, 2) {
            if !encode_type(&list[rx..ry], module, w) {
                w.put(b"p");
            }
        } else {
            w.put(b"u");
        }
        return true;
    }
    if head == b"future" {
        w.put(b"G");
        if let Some((x, y)) = crate::ty::element(list, 1) {
            if !encode_type(&list[x..y], module, w) {
                w.put(b"p");
            }
        } else {
            w.put(b"u");
        }
        return true;
    }
    if head == b"generator" {
        w.put(b"Y");
        if let Some((x, y)) = crate::ty::element(list, 1) {
            if !encode_type(&list[x..y], module, w) {
                w.put(b"p");
            }
        } else {
            w.put(b"u");
        }
        if let Some((x, y)) = crate::ty::element(list, 2) {
            if !encode_type(&list[x..y], module, w) {
                w.put(b"p");
            }
        } else {
            w.put(b"u");
        }
        return true;
    }
    if head == b"impl-trait" {
        w.put(b"p");
        return true;
    }
    if head == b"dyn" {
        let inner = match crate::ty::element(list, 1) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        w.put(b"D");
        return encode_type(inner, module, w);
    }
    if head == b"ptr" {
        let inner = match crate::ty::element(list, 1) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        w.put(b"P");
        return encode_type(inner, module, w);
    }
    if head == b"slice" || head == b"slice-mut" {
        let inner = match crate::ty::element(list, 1) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        w.put(b"S");
        return encode_type(inner, module, w);
    }
    if head == b"array" {
        let elem = match crate::ty::element(list, 1) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        let len = match crate::ty::element(list, 2) {
            Some((x, y)) => &list[x..y],
            None => return false,
        };
        w.put(b"A");
        return encode_type(elem, module, w) && encode_type(len, module, w);
    }
    false
}

pub fn instance_name(
    function: bool,
    module: &[u8],
    name: &[u8],
    b: &Bindings,
    w: &mut Writer,
) -> bool {
    w.put(b"_RI");
    item_path(if function { b'v' } else { b't' }, module, name, w);
    let mut k = 0;
    while k < b.count {
        if !encode_type(b.value(k), module, w) {
            return false;
        }
        k += 1;
    }
    w.put(b"E");
    true
}

pub fn member_name(
    module: &[u8],
    name: &[u8],
    own: &[u8],
    b: &Bindings,
    impl_count: usize,
    w: &mut Writer,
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
    w.put(if generic { b"_RI" } else { b"_R" });
    w.put(b"NvM");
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
        w.put(b"E");
    }
    true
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

fn rust_path(s: &[u8], at: usize, value: bool, w: &mut Writer) -> Option<usize> {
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
            let before = w.length;
            let inner = rust_path(s, at + 2, value, w)?;
            if w.length > before {
                w.put(b"::");
            }
            let (a, b, end) = read_identifier(s, inner)?;
            w.put(&s[a..b]);
            Some(end)
        }
        b'M' => {
            let mut skip = [0u8; 512];
            let mut sw = Writer::new(&mut skip);
            let at = rust_path(s, at + 1, value, &mut sw)?;
            let mut own = [0u8; 512];
            let mut ow = Writer::new(&mut own);
            let end = rust_type(s, at, &mut ow)?;
            let ol = ow.length;
            let mut k = 0;
            while k < ol && own[k] != b'<' {
                k += 1;
            }
            w.put(&own[..k]);
            if value && k < ol {
                w.put(b"::");
                w.put(&own[k..ol]);
            }
            Some(end)
        }
        b'I' => {
            let mut at = rust_path(s, at + 1, value, w)?;
            w.put(if value { b"::<" } else { b"<" });
            let mut first = true;
            while at < s.len() && s[at] != b'E' {
                if !first {
                    w.put(b", ");
                }
                first = false;
                at = rust_type(s, at, w)?;
            }
            w.put(b">");
            Some(at + 1)
        }
        _ => None,
    }
}

fn rust_type(s: &[u8], at: usize, w: &mut Writer) -> Option<usize> {
    if at >= s.len() {
        return None;
    }
    let c = s[at];
    if let Some(r) = basic_rust(c) {
        w.put(r);
        return Some(at + 1);
    }
    match c {
        b'R' => {
            w.put(b"&");
            rust_type(s, at + 1, w)
        }
        b'Q' => {
            w.put(b"&mut ");
            rust_type(s, at + 1, w)
        }
        b'T' => {
            w.put(b"(");
            let mut at = at + 1;
            let mut k = 0;
            while at < s.len() && s[at] != b'E' {
                if k > 0 {
                    w.put(b", ");
                }
                at = rust_type(s, at, w)?;
                k += 1;
            }
            if k == 1 {
                w.put(b",");
            }
            w.put(b")");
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
                w.put(if val != 0 { b"true" } else { b"false" });
            } else {
                if neg {
                    w.put(b"-");
                }
                w.number(val);
            }
            Some(p + 1)
        }
        b'F' => {
            let mut skip = [0u8; 512];
            let mut sw = Writer::new(&mut skip);
            let mut at = at + 1;
            while at < s.len() && s[at] != b'E' {
                at = rust_type(s, at, &mut sw)?;
            }
            if at >= s.len() || s[at] != b'E' {
                return None;
            }
            let end = rust_type(s, at + 1, &mut sw)?;
            w.put(b"_");
            Some(end)
        }
        b'G' => {
            let mut skip = [0u8; 512];
            let mut sw = Writer::new(&mut skip);
            let end = rust_type(s, at + 1, &mut sw)?;
            w.put(b"_");
            Some(end)
        }
        b'Y' => {
            let mut skip = [0u8; 512];
            let mut sw = Writer::new(&mut skip);
            let at = rust_type(s, at + 1, &mut sw)?;
            let end = rust_type(s, at, &mut sw)?;
            w.put(b"_");
            Some(end)
        }
        b'P' => {
            w.put(b"*const ");
            rust_type(s, at + 1, w)
        }
        b'S' => {
            w.put(b"[");
            let end = rust_type(s, at + 1, w)?;
            w.put(b"]");
            Some(end)
        }
        b'A' => {
            w.put(b"[");
            let at = rust_type(s, at + 1, w)?;
            w.put(b"; ");
            let end = rust_type(s, at, w)?;
            w.put(b"]");
            Some(end)
        }
        b'D' => {
            w.put(b"dyn ");
            rust_type(s, at + 1, w)
        }
        _ => rust_path(s, at, false, w),
    }
}

pub fn is_instance(name: &[u8]) -> bool {
    name.len() > 2 && name.starts_with(b"_R")
}

pub fn demangle(name: &[u8], function: bool, w: &mut Writer) -> bool {
    if !is_instance(name) {
        return false;
    }
    let mut path = [0u8; 512];
    let mut p = Writer::new(&mut path);
    let whole = match rust_path(name, 2, function, &mut p) {
        Some(end) => end == name.len(),
        None => false,
    };
    let l = p.length;
    let member = name[2..].starts_with(b"NvM") || name[2..].starts_with(b"INvM");
    let mut separators = if member { 1 } else { 0 };
    let mut k = 0;
    while k + 2 < l && path[k] != b'<' {
        if path[k] == b':' && path[k + 1] == b':' && path[k + 2] != b'<' {
            if separators == 0 {
                w.put(b"crate::");
                break;
            }
            separators -= 1;
            k += 1;
        }
        k += 1;
    }
    w.put(&path[..l]);
    whole
}
