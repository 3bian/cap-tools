// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::lisp::{Lisp, NIL, Shape, parameter};
use super::state::{Cpp, GLOBAL, MANGLED, NAME, NONE, PARAMETERS, TYPE};

const CANDIDATES: usize = 128;
const STORE: usize = 16384;

#[derive(Clone, Copy)]
pub struct Out {
    pub bytes: [u8; MANGLED],
    pub length: usize,
    pub overflow: bool,
    pub hash: u64,
}

impl Out {
    pub fn new() -> Out {
        Out {
            bytes: [0; MANGLED],
            length: 0,
            overflow: false,
            hash: 0xcbf29ce484222325,
        }
    }

    pub fn put(&mut self, b: &[u8]) {
        let mut k = 0;
        while k < b.len() {
            self.hash ^= b[k] as u64;
            self.hash = self.hash.wrapping_mul(0x100000001b3);
            k += 1;
        }
        if self.length + b.len() > MANGLED {
            let avail = MANGLED.saturating_sub(self.length);
            if avail > 0 {
                self.bytes[self.length..self.length + avail].copy_from_slice(&b[..avail]);
                self.length += avail;
            }
            self.overflow = true;
            return;
        }
        self.bytes[self.length..self.length + b.len()].copy_from_slice(b);
        self.length += b.len();
    }

    pub fn compact_if_overflow(&mut self) {
        if !self.overflow {
            return;
        }
        let keep = if self.length > 220 { 220 } else { self.length };
        self.length = keep;
        let digits = b"0123456789abcdef";
        let mut suffix = [0u8; 19];
        suffix[0] = b'_';
        suffix[1] = b'H';
        let mut i = 0usize;
        while i < 16 {
            let shift = (15 - i) * 4;
            suffix[2 + i] = digits[((self.hash >> shift) & 0xf) as usize];
            i += 1;
        }
        suffix[18] = b'E';
        self.bytes[self.length..self.length + suffix.len()].copy_from_slice(&suffix);
        self.length += suffix.len();
        self.overflow = false;
    }

    pub fn number(&mut self, v: u64) {
        let mut d = [0u8; 20];
        let n = cap_common::text::number::decimal(v, &mut d);
        self.put(&d[..n]);
    }

    pub fn source(&mut self, name: &[u8]) {
        self.number(name.len() as u64);
        self.put(name);
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

pub struct Typedefs<'a> {
    pub cpp: &'a Cpp,
}

pub const DEPTH: usize = 16;

pub const OPERATORS: [(&[u8], &[u8]); 43] = [
    (b"new", b"nw"),
    (b"new[]", b"na"),
    (b"delete", b"dl"),
    (b"delete[]", b"da"),
    (b"~", b"co"),
    (b"+", b"pl"),
    (b"-", b"mi"),
    (b"*", b"ml"),
    (b"/", b"dv"),
    (b"%", b"rm"),
    (b"&", b"an"),
    (b"|", b"or"),
    (b"^", b"eo"),
    (b"=", b"aS"),
    (b"+=", b"pL"),
    (b"-=", b"mI"),
    (b"*=", b"mL"),
    (b"/=", b"dV"),
    (b"%=", b"rM"),
    (b"&=", b"aN"),
    (b"|=", b"oR"),
    (b"^=", b"eO"),
    (b"<<", b"ls"),
    (b">>", b"rs"),
    (b"<<=", b"lS"),
    (b">>=", b"rS"),
    (b"==", b"eq"),
    (b"!=", b"ne"),
    (b"<", b"lt"),
    (b">", b"gt"),
    (b"<=", b"le"),
    (b">=", b"ge"),
    (b"<=>", b"ss"),
    (b"!", b"nt"),
    (b"&&", b"aa"),
    (b"||", b"oo"),
    (b"++", b"pp"),
    (b"--", b"mm"),
    (b",", b"cm"),
    (b"->*", b"pm"),
    (b"->", b"pt"),
    (b"()", b"cl"),
    (b"[]", b"ix"),
];

pub fn operator_code(op: &[u8]) -> Option<&'static [u8]> {
    let mut i = 0;
    while i < OPERATORS.len() {
        if OPERATORS[i].0 == op {
            return Some(OPERATORS[i].1);
        }
        i += 1;
    }
    None
}

pub fn operator_spelling(code: &[u8]) -> Option<&'static [u8]> {
    let mut i = 0;
    while i < OPERATORS.len() {
        if OPERATORS[i].1 == code {
            return Some(OPERATORS[i].0);
        }
        i += 1;
    }
    None
}

pub struct Mangler {
    pub out: Out,
    store: [u8; STORE],
    stored: usize,
    candidates: [(usize, usize); CANDIDATES],
    count: usize,
    parameters: [[u8; NAME]; PARAMETERS],
    parameter_lengths: [usize; PARAMETERS],
    parameter_count: usize,
    pub pack: usize,
    pub pack_elements: usize,
    pub pack_empty: bool,
    pub unknown: bool,
}

fn builtin(name: &[u8]) -> Option<&'static [u8]> {
    Some(match name {
        b"void" => b"v",
        b"_Bool" | b"bool" => b"b",
        b"char" => b"c",
        b"wchar_t" => b"w",
        b"char8_t" => b"Du",
        b"char16_t" => b"Ds",
        b"char32_t" => b"Di",
        b"signed-char" => b"a",
        b"unsigned-char" => b"h",
        b"short" => b"s",
        b"unsigned-short" => b"t",
        b"int" => b"i",
        b"unsigned" => b"j",
        b"long" => b"l",
        b"unsigned-long" => b"m",
        b"long-long" => b"x",
        b"unsigned-long-long" => b"y",
        b"__int128" => b"n",
        b"unsigned-__int128" => b"o",
        b"__intcap" => b"u10__intcap_t",
        b"unsigned-__intcap" => b"u11__uintcap_t",
        b"float" => b"f",
        b"double" => b"d",
        b"long-double" => b"e",
        b"..." => b"z",
        b"__auto_type" | b"auto" => b"Da",
        _ => return None,
    })
}

fn plain(name: &[u8]) -> &[u8] {
    let prefixes: [&[u8]; 3] = [b"struct.", b"union.", b"enum."];
    let mut i = 0;
    while i < prefixes.len() {
        let p = prefixes[i];
        if name.len() > p.len() && &name[..p.len()] == p {
            return &name[p.len()..];
        }
        i += 1;
    }
    name
}

impl Mangler {
    pub fn new() -> Mangler {
        Mangler {
            out: Out::new(),
            store: [0; STORE],
            stored: 0,
            candidates: [(0, 0); CANDIDATES],
            count: 0,
            parameters: [[0; NAME]; PARAMETERS],
            parameter_lengths: [0; PARAMETERS],
            parameter_count: 0,
            pack: NONE,
            pack_elements: 0,
            pack_empty: false,
            unknown: false,
        }
    }

    pub fn parameter(&mut self, name: &[u8]) {
        if self.parameter_count < PARAMETERS && name.len() <= NAME {
            let i = self.parameter_count;
            self.parameters[i][..name.len()].copy_from_slice(name);
            self.parameter_lengths[i] = name.len();
            self.parameter_count += 1;
        }
    }

    fn parameter_index(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.parameter_count {
            if &self.parameters[i][..self.parameter_lengths[i]] == name {
                if self.pack != NONE && i >= self.pack {
                    return Some(self.pack);
                }
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn add(&mut self, canonical: &[u8]) {
        if self.count == CANDIDATES || self.stored + canonical.len() > STORE {
            self.unknown = true;
            return;
        }
        self.store[self.stored..self.stored + canonical.len()].copy_from_slice(canonical);
        self.candidates[self.count] = (self.stored, self.stored + canonical.len());
        self.stored += canonical.len();
        self.count += 1;
    }

    fn drop_candidate(&mut self, i: usize) {
        let (a, b) = self.candidates[i];
        let width = b - a;
        self.store.copy_within(b..self.stored, a);
        self.stored -= width;
        let mut k = i;
        while k + 1 < self.count {
            let (x, y) = self.candidates[k + 1];
            self.candidates[k] = (x - width, y - width);
            k += 1;
        }
        self.count -= 1;
    }

    fn substitute(&mut self, canonical: &[u8]) -> bool {
        let mut i = 0;
        while i < self.count {
            let (a, b) = self.candidates[i];
            if &self.store[a..b] == canonical {
                self.out.put(b"S");
                if i > 0 {
                    self.base36(i - 1);
                }
                self.out.put(b"_");
                return true;
            }
            i += 1;
        }
        false
    }

    fn base36(&mut self, v: usize) {
        let digits = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let mut d = [0u8; 8];
        let mut n = 0;
        let mut x = v;
        loop {
            d[n] = digits[x % 36];
            n += 1;
            x /= 36;
            if x == 0 {
                break;
            }
        }
        while n > 0 {
            n -= 1;
            self.out.put(&[d[n]]);
        }
    }

    fn canonical(&mut self, l: &Lisp, n: usize, t: &Typedefs, into: &mut Out) {
        let kept = self.out;
        let kept_count = self.count;
        let kept_stored = self.stored;
        self.out = *into;
        self.encode(l, n, t, false);
        *into = self.out;
        self.out = kept;
        self.count = kept_count;
        self.stored = kept_stored;
    }

    pub fn ty(&mut self, l: &Lisp, n: usize, t: &Typedefs) {
        self.encode(l, n, t, true);
    }

    fn dependent_expression(&mut self, l: &Lisp, value: usize, t: &Typedefs, substitute: bool) {
        if l.is(value, b"member-and") || l.is(value, b"member-or") {
            self.out.put(if l.is(value, b"member-and") {
                b"aa"
            } else {
                b"oo"
            });
            let (a, b) = (l.nth(value, 1), l.nth(value, 2));
            if a == NIL || b == NIL {
                self.unknown = true;
                return;
            }
            self.dependent_expression(l, a, t, substitute);
            self.dependent_expression(l, b, t, substitute);
            return;
        }
        if l.is(value, b"member-not") {
            self.out.put(b"nt");
            let a = l.nth(value, 1);
            if a == NIL {
                self.unknown = true;
                return;
            }
            self.dependent_expression(l, a, t, substitute);
            return;
        }
        if !l.is(value, b"member-value") {
            self.unknown = true;
            return;
        }
        let base = l.nth(value, 1);
        let name = l.nth(value, 2);
        if base == NIL || name == NIL || l.shape(name) != Shape::Atom {
            self.unknown = true;
            return;
        }
        self.out.put(b"sr");
        let before = self.count;
        self.encode(l, base, t, substitute);
        if substitute && self.count > before {
            self.count -= 1;
            self.stored = self.candidates[self.count].0;
            if l.is(base, b"instance") && self.count > before {
                let (ns, source) = dotted_item(t, l.bytes(l.nth(base, 1)));
                let ns = if ns == NONE { GLOBAL } else { ns };
                let name = self.class_text(ns, source, NONE, t);
                let (a, b) = self.candidates[before];
                if &self.store[a..b] == name.get() {
                    self.drop_candidate(before);
                }
            }
        }
        self.out.put(b"E");
        let mut part = Out::new();
        part.source(l.bytes(name));
        self.out.put(part.get());
    }

    fn encode(&mut self, l: &Lisp, n: usize, t: &Typedefs, substitute: bool) {
        if n == NIL {
            self.unknown = true;
            return;
        }
        if l.shape(n) == Shape::Atom {
            let name = l.bytes(n);
            if let Some(code) = builtin(name) {
                self.out.put(code);
                return;
            }
            if name == b"std.nullptr_t" || name == b"std.__1.nullptr_t" || name == b"nullptr_t" {
                self.out.put(b"Dn");
                return;
            }
            let mut nbuf = [0u8; NAME];
            let mut tbuf = [0u8; TYPE];
            let nh = super::state::name_hash(name);
            let mut i = t.cpp.typedef_count;
            while i > 0 {
                i -= 1;
                if i < super::state::HASH_CAP
                    && (t.cpp.typedef_depth[i] == super::state::NO_U16
                        || t.cpp.typedef_full_hashes[i] != nh)
                {
                    continue;
                }
                let nl = t.cpp.typedef_name(i, &mut nbuf);
                if &nbuf[..nl] == name {
                    let length = t.cpp.typedef_type(i, &mut tbuf);
                    let mut inner = Lisp::new();
                    match inner.read(&tbuf[..length]) {
                        Some(m) => self.encode(&inner, m, t, substitute),
                        None => self.unknown = true,
                    }
                    return;
                }
            }
            let std_prim: &[u8] = match name {
                b"size_t" | b"uint32_t" | b"uintptr_t" | b"ptraddr_t" => b"j",
                b"ptrdiff_t" | b"ssize_t" | b"int32_t" | b"intptr_t" => b"i",
                b"uint64_t" => b"y",
                b"int64_t" => b"x",
                b"uint16_t" => b"t",
                b"int16_t" => b"s",
                b"uint8_t" => b"h",
                b"int8_t" => b"a",
                _ => b"",
            };
            if !std_prim.is_empty() {
                self.out.put(std_prim);
                return;
            }
            let mut c = Out::new();
            if let Some(k) = self.parameter_index(name) {
                c.put(b"T");
                if k > 0 {
                    c.number(k as u64 - 1);
                }
                c.put(b"_");
            } else {
                let class = class_named(t, name);
                if class != NONE {
                    if let Some(prefix) = enclosing_dot(name)
                        && class_named(t, prefix) != NONE
                    {
                        if substitute && self.substitute(name) {
                            return;
                        }
                        self.out.put(b"N");
                        self.class_of(name, t);
                        self.out.put(b"E");
                        if substitute {
                            self.add(name);
                        }
                        return;
                    }
                    let cl = t.cpp.class_at(class);
                    let instance = cl.template != NONE;
                    let ns = cl.namespace;
                    if instance || ns != NONE {
                        self.nested(
                            ns,
                            cl.name(),
                            if instance { class } else { NONE },
                            t,
                            substitute,
                        );
                        return;
                    }
                    c.source(plain(cl.name()));
                } else {
                    let (ns, source) = dotted_item(t, name);
                    if ns != NONE {
                        self.nested(ns, source, NONE, t, substitute);
                        return;
                    }
                    c.source(plain(name));
                }
            }
            if substitute && self.substitute(c.get()) {
                return;
            }
            self.out.put(c.get());
            if substitute {
                self.add(c.get());
            }
            return;
        }
        if l.shape(n) != Shape::List {
            self.unknown = true;
            return;
        }
        if l.is(n, b"the") {
            let ty = l.nth(n, 1);
            let value = l.nth(n, 2);
            if ty == NIL || value == NIL {
                self.unknown = true;
                return;
            }
            if l.is(value, b"member-value")
                || l.is(value, b"member-and")
                || l.is(value, b"member-or")
                || l.is(value, b"member-not")
            {
                self.out.put(b"X");
                self.dependent_expression(l, value, t, substitute);
                self.out.put(b"E");
                return;
            }
            self.out.put(b"L");
            self.encode(l, ty, t, false);
            let mut val_node = value;
            while l.is(val_node, b"the") && l.nth(val_node, 2) != NIL {
                val_node = l.nth(val_node, 2);
            }
            let v = l.bytes(val_node);
            let mut has_bad = false;
            let mut bi = 0usize;
            while bi < v.len() {
                let ch = v[bi];
                if ch == b' ' || ch == b'(' || ch == b')' || ch == b'[' || ch == b']' || ch == b'/'
                {
                    has_bad = true;
                    break;
                }
                bi += 1;
            }
            if v.first() == Some(&b'"') || has_bad {
                let mut h: u64 = 0xcbf29ce484222325;
                let mut k = 0;
                while k < v.len() {
                    h ^= v[k] as u64;
                    h = h.wrapping_mul(0x100000001b3);
                    k += 1;
                }
                self.out.put(b"S");
                self.out.number(v.len() as u64);
                self.out.put(b"_");
                self.out.number(h);
            } else if v.first() == Some(&b'-') {
                self.out.put(b"n");
                self.out.put(&v[1..]);
            } else {
                self.out.put(v);
            }
            self.out.put(b"E");
            return;
        }
        if l.is(n, b"typeof") {
            let e = l.nth(n, 1);
            if l.is(e, b"cast")
                && l.bytes(l.nth(e, 1)) == b"(ptr void)"
                && l.bytes(l.nth(e, 2)) == b"(the int 0)"
            {
                self.out.put(b"Dn");
                return;
            }
            if e != NIL {
                let eb = l.bytes(e);
                let mut h: u64 = 0xcbf29ce484222325;
                let mut k = 0;
                while k < eb.len() {
                    h ^= eb[k] as u64;
                    h = h.wrapping_mul(0x100000001b3);
                    k += 1;
                }
                self.out.put(b"DT");
                self.out.number(h);
                self.out.put(b"E");
                return;
            }
            self.unknown = true;
            return;
        }
        if l.is(n, b"instance") {
            let name = l.next(l.first(n));
            let (ns, source) = dotted_item(t, l.bytes(name));
            let ns = if ns == NONE { GLOBAL } else { ns };
            self.template_id(ns, source, l, l.next(name), t, substitute);
            return;
        }
        let mut c = Out::new();
        if substitute {
            self.canonical(l, n, t, &mut c);
            if self.substitute(c.get()) {
                return;
            }
        }
        let head = l.first(n);
        let arg = l.next(head);
        let h = l.bytes(head);
        if h == b"ptr" {
            self.out.put(b"P");
            self.encode(l, arg, t, substitute);
        } else if h == b"const" {
            if l.is(arg, b"volatile") {
                self.out.put(b"VK");
                self.encode(l, l.nth(arg, 1), t, substitute);
            } else {
                self.out.put(b"K");
                self.encode(l, arg, t, substitute);
            }
        } else if h == b"volatile" {
            self.out.put(b"V");
            self.encode(l, arg, t, substitute);
        } else if h == b"restrict" {
            self.out.put(b"r");
            self.encode(l, arg, t, substitute);
        } else if h == b"sealed-cap" {
            self.out.put(b"U19__sealed_capability");
            self.encode(l, arg, t, substitute);
        } else if h == b"attributes" {
            let inner = l.next(arg);
            if inner != NIL {
                self.encode(l, inner, t, substitute);
            } else {
                self.unknown = true;
            }
        } else if h == b"lease" {
            let inner = l.next(arg);
            self.out.put(b"R");
            if l.bytes(arg) == b"read" {
                let mut whole = Out::new();
                whole.put(b"K");
                let mut innerc = Out::new();
                self.canonical(l, inner, t, &mut innerc);
                whole.put(innerc.get());
                if !(substitute && self.substitute(whole.get())) {
                    self.out.put(b"K");
                    self.encode(l, inner, t, substitute);
                    if substitute {
                        self.add(whole.get());
                    }
                }
            } else {
                self.encode(l, inner, t, substitute);
            }
        } else if h == b"own" {
            self.standard(b"10unique_ptr", substitute);
            self.out.put(b"I");
            self.encode(l, arg, t, substitute);
            let mut d = Out::new();
            if substitute {
                d.put(b"St14default_deleteI");
                let mut innerc = Out::new();
                self.canonical(l, arg, t, &mut innerc);
                d.put(innerc.get());
                d.put(b"E");
                if !self.substitute(d.get()) {
                    self.standard(b"14default_delete", substitute);
                    self.out.put(b"I");
                    self.encode(l, arg, t, substitute);
                    self.out.put(b"E");
                    self.add(d.get());
                }
            } else {
                self.out.put(b"St14default_deleteI");
                self.encode(l, arg, t, substitute);
                self.out.put(b"E");
            }
            self.out.put(b"E");
        } else if h == b"rref" {
            self.out.put(b"O");
            self.encode(l, arg, t, substitute);
        } else if h == b"shared" {
            self.standard(b"10shared_ptr", substitute);
            self.out.put(b"I");
            self.encode(l, arg, t, substitute);
            self.out.put(b"E");
        } else if h == b"weak" {
            self.standard(b"8weak_ptr", substitute);
            self.out.put(b"I");
            self.encode(l, arg, t, substitute);
            self.out.put(b"E");
        } else if h == b"member-ptr" {
            let ty = l.next(arg);
            self.out.put(b"M");
            self.encode(l, arg, t, substitute);
            self.encode(l, ty, t, substitute);
        } else if h == b"member-fn-ptr" {
            let params = l.next(arg);
            let result = if params == NIL { NIL } else { l.next(params) };
            self.out.put(b"M");
            self.encode(l, arg, t, substitute);
            self.out.put(b"F");
            self.encode(l, result, t, substitute);
            self.parameters_of(l, params, t, substitute);
            self.out.put(b"E");
        } else if h == b"fn" {
            let mut params = arg;
            let mut noexcept_fn = false;
            if params != NIL && l.shape(params) == Shape::Map {
                if super::declarations::find(l.bytes(params), b":noexcept").is_some() {
                    noexcept_fn = true;
                }
                params = l.next(params);
            }
            if noexcept_fn {
                self.out.put(b"Do");
            }
            self.out.put(b"F");
            let result = if params == NIL { NIL } else { l.next(params) };
            self.encode(l, result, t, substitute);
            self.parameters_of(l, params, t, substitute);
            self.out.put(b"E");
        } else if h == b"member-type" {
            let mut names = [NIL; 4];
            let mut count = 0;
            let mut base = n;
            while l.is(base, b"member-type") && count < names.len() {
                names[count] = l.nth(base, 2);
                count += 1;
                base = l.nth(base, 1);
            }
            if l.is(base, b"member-type") {
                self.unknown = true;
                return;
            }
            self.out.put(b"N");
            self.encode(l, base, t, substitute);
            while count > 0 {
                count -= 1;
                let name = names[count];
                if name == NIL || l.shape(name) != Shape::Atom {
                    self.unknown = true;
                    return;
                }
                let mut part = Out::new();
                part.source(l.bytes(name));
                self.out.put(part.get());
            }
            self.out.put(b"E");
        } else if h == b"array" {
            let size = l.next(arg);
            self.out.put(b"A");
            if size != NIL && l.is(size, b"the") {
                self.out.put(l.bytes(l.nth(size, 2)));
            } else if size != NIL {
                self.out.put(l.bytes(size));
            }
            self.out.put(b"_");
            self.encode(l, arg, t, substitute);
        } else {
            self.unknown = true;
            return;
        }
        if substitute {
            self.add(c.get());
        }
    }

    fn standard(&mut self, name: &[u8], substitute: bool) {
        let mut c = Out::new();
        c.put(b"St");
        c.put(name);
        if substitute && self.substitute(c.get()) {
            return;
        }
        self.out.put(c.get());
        if substitute {
            self.add(c.get());
        }
    }

    pub fn parameters_of(&mut self, l: &Lisp, params: usize, t: &Typedefs, substitute: bool) {
        if params == NIL || l.shape(params) != Shape::Vector {
            self.unknown = true;
            return;
        }
        let mut p = l.first(params);
        if p == NIL {
            self.out.put(b"v");
            return;
        }
        while p != NIL {
            if l.bytes(p) == b"..." {
                self.out.put(b"z");
                p = l.next(p);
                continue;
            }
            let (ty, next) = parameter(l, p);
            match self.pack_element(l, ty) {
                Some(0) => {
                    self.out.put(b"Dp");
                    self.parameter_type(l, ty, t, substitute);
                }
                Some(_) => {}
                None => self.parameter_type(l, ty, t, substitute),
            }
            p = next;
        }
    }

    fn pack_element(&self, l: &Lisp, ty: usize) -> Option<usize> {
        if self.pack == NONE || ty == NIL {
            return None;
        }
        let text = l.bytes(ty);
        let mut j = 0;
        while j < self.pack_elements && self.pack + j < self.parameter_count {
            let k = self.pack + j;
            if names_atom(text, &self.parameters[k][..self.parameter_lengths[k]]) {
                return Some(j);
            }
            j += 1;
        }
        None
    }

    fn parameter_type(&mut self, l: &Lisp, ty: usize, t: &Typedefs, substitute: bool) {
        let mut n = ty;
        while n != NIL && (l.is(n, b"const") || l.is(n, b"volatile") || l.is(n, b"restrict")) {
            n = l.nth(n, 1);
        }
        let decayed = if n != NIL && l.is(n, b"array") {
            l.nth(n, 1)
        } else if n != NIL && l.is(n, b"fn") {
            n
        } else {
            self.encode(l, n, t, substitute);
            return;
        };
        let inner = l.bytes(decayed);
        let mut text = [0u8; 512];
        if inner.len() + 6 > text.len() {
            self.unknown = true;
            return;
        }
        text[..5].copy_from_slice(b"(ptr ");
        text[5..5 + inner.len()].copy_from_slice(inner);
        text[5 + inner.len()] = b')';
        let mut pointer = Lisp::new();
        match pointer.read(&text[..inner.len() + 6]) {
            Some(m) => self.encode(&pointer, m, t, substitute),
            None => self.unknown = true,
        }
    }

    pub fn function(&mut self, ns: usize, name: &[u8], l: &Lisp, params: usize, t: &Typedefs) {
        self.out.put(b"cxx/_Z");
        let outer = ns != GLOBAL && !standard_space(t, ns);
        if outer {
            self.out.put(b"N");
        }
        if ns != GLOBAL {
            self.prefix(ns, t);
        }
        self.unqualified(name, l, t);
        if outer {
            self.out.put(b"E");
        }
        self.parameters_of(l, params, t, true);
    }

    fn nested(&mut self, ns: usize, source: &[u8], class: usize, t: &Typedefs, substitute: bool) {
        let whole = self.class_text(ns, source, class, t);
        let outer = ns != GLOBAL && !standard_space(t, ns);
        if !substitute {
            if outer {
                self.out.put(b"N");
            }
            self.out.put(whole.get());
            if outer {
                self.out.put(b"E");
            }
            return;
        }
        if self.substitute(whole.get()) {
            return;
        }
        if outer {
            self.out.put(b"N");
        }
        self.class_part(ns, source, class, t);
        if outer {
            self.out.put(b"E");
        }
    }

    fn template_id(
        &mut self,
        ns: usize,
        source: &[u8],
        l: &Lisp,
        first: usize,
        t: &Typedefs,
        substitute: bool,
    ) {
        let mut whole = Out::new();
        self.prefix_text(ns, t, &mut whole);
        whole.source(source);
        whole.put(b"I");
        let mut a = first;
        while a != NIL {
            self.canonical(l, a, t, &mut whole);
            a = l.next(a);
        }
        whole.put(b"E");
        let outer = ns != GLOBAL && !standard_space(t, ns);
        if !substitute {
            if outer {
                self.out.put(b"N");
            }
            self.out.put(whole.get());
            if outer {
                self.out.put(b"E");
            }
            return;
        }
        if self.substitute(whole.get()) {
            return;
        }
        if outer {
            self.out.put(b"N");
        }
        if ns != GLOBAL {
            self.prefix(ns, t);
        }
        let name = self.class_text(ns, source, NONE, t);
        if !(!outer && self.substitute(name.get())) {
            self.out.source(source);
            self.add(name.get());
        }
        self.out.put(b"I");
        a = first;
        while a != NIL {
            self.encode(l, a, t, true);
            a = l.next(a);
        }
        self.out.put(b"E");
        self.add(whole.get());
        if outer {
            self.out.put(b"E");
        }
    }

    fn class_text(&mut self, ns: usize, source: &[u8], class: usize, t: &Typedefs) -> Out {
        let mut c = Out::new();
        self.prefix_text(ns, t, &mut c);
        c.source(source);
        if class != NONE {
            let cl = t.cpp.class_at(class);
            let mut args = Lisp::new();
            match args.read(cl.args()) {
                Some(first) => {
                    c.put(b"I");
                    let mut a = first;
                    while a != NIL {
                        self.canonical(&args, a, t, &mut c);
                        a = args.next(a);
                    }
                    c.put(b"E");
                }
                None => self.unknown = true,
            }
        }
        c
    }

    fn class_part(&mut self, ns: usize, source: &[u8], class: usize, t: &Typedefs) {
        if ns != GLOBAL {
            self.prefix(ns, t);
        }
        let c = self.class_text(ns, source, NONE, t);
        let global_template = class != NONE && (ns == GLOBAL || standard_space(t, ns));
        if !(global_template && self.substitute(c.get())) {
            self.out.source(source);
            self.add(c.get());
        }
        if class != NONE {
            let cl = t.cpp.class_at(class);
            let mut args = Lisp::new();
            match args.read(cl.args()) {
                Some(first) => {
                    self.out.put(b"I");
                    let mut a = first;
                    while a != NIL {
                        self.encode(&args, a, t, true);
                        a = args.next(a);
                    }
                    self.out.put(b"E");
                }
                None => {
                    self.unknown = true;
                    return;
                }
            }
            let whole = self.class_text(ns, source, class, t);
            self.add(whole.get());
        }
    }

    pub fn class_of(&mut self, class: &[u8], t: &Typedefs) {
        let k = class_named(t, class);
        if k != NONE {
            let cl = t.cpp.class_at(k);
            if let Some(prefix) = enclosing_dot(class)
                && class_named(t, prefix) != NONE
            {
                self.class_of(prefix, t);
                self.out.source(cl.name());
                if cl.template != NONE {
                    let mut args = Lisp::new();
                    match args.read(cl.args()) {
                        Some(first) => {
                            self.out.put(b"I");
                            let mut a = first;
                            while a != NIL {
                                self.encode(&args, a, t, true);
                                a = args.next(a);
                            }
                            self.out.put(b"E");
                        }
                        None => {
                            self.unknown = true;
                            return;
                        }
                    }
                }
                self.add(class);
                return;
            }
            let ns = cl.namespace;
            let instance = if cl.template != NONE { k } else { NONE };
            self.class_part(ns, cl.name(), instance, t);
        } else {
            self.class_part(GLOBAL, class, NONE, t);
        }
    }

    pub fn typeinfo(&mut self, class: &[u8], t: &Typedefs) {
        self.out.put(b"cxx/_ZTI");
        let k = class_named(t, class);
        if k != NONE {
            let cl = t.cpp.class_at(k);
            if cl.namespace != GLOBAL || cl.template != NONE {
                self.out.put(b"N");
                self.class_of(class, t);
                self.out.put(b"E");
            } else {
                self.out.source(cl.name());
            }
        } else {
            self.out.source(class);
        }
    }

    pub fn thunk(&mut self, offset: u64, target_mangled: &[u8]) {
        self.out.put(b"cxx/_ZThn");
        self.out.number(offset);
        self.out.put(b"_");
        let rest = if target_mangled.starts_with(b"cxx/_Z") {
            &target_mangled[6..]
        } else {
            target_mangled
        };
        self.out.put(rest);
    }

    pub fn plain_type(&mut self, l: &Lisp, n: usize, t: &Typedefs) {
        self.encode(l, n, t, false);
    }

    pub fn data(&mut self, ns: usize, name: &[u8], t: &Typedefs) {
        if standard_space(t, ns) {
            self.out.put(b"cxx/_ZSt");
            self.out.source(name);
            return;
        }
        self.out.put(b"cxx/_ZN");
        self.prefix(ns, t);
        self.out.source(name);
        self.out.put(b"E");
    }

    fn chain(&mut self, ns: usize, t: &Typedefs, chain: &mut [usize; DEPTH]) -> usize {
        let mut count = 0;
        let mut n = ns;
        while n != GLOBAL {
            if count == DEPTH {
                self.unknown = true;
                return 0;
            }
            count += 1;
            n = t.cpp.namespace_at(n).parent;
        }
        let mut k = count;
        n = ns;
        while k > 0 {
            k -= 1;
            chain[k] = n;
            n = t.cpp.namespace_at(n).parent;
        }
        count
    }

    fn component(t: &Typedefs, n: usize, first: bool, into: &mut Out) {
        let space = t.cpp.namespace_at(n);
        if space.anonymous {
            into.source(b"_GLOBAL__N_1");
        } else if first && space.name() == b"std" {
            into.put(b"St");
        } else {
            into.source(space.name());
        }
    }

    fn prefix_text(&mut self, ns: usize, t: &Typedefs, into: &mut Out) {
        let mut chain = [NONE; DEPTH];
        let count = self.chain(ns, t, &mut chain);
        let mut i = 0;
        while i < count {
            Mangler::component(t, chain[i], i == 0, into);
            i += 1;
        }
    }

    pub fn prefix(&mut self, ns: usize, t: &Typedefs) {
        let mut chain = [NONE; DEPTH];
        let count = self.chain(ns, t, &mut chain);
        let mut texts = [Out::new(); DEPTH];
        let mut i = 0;
        let mut whole = Out::new();
        while i < count {
            Mangler::component(t, chain[i], i == 0, &mut whole);
            texts[i] = whole;
            i += 1;
        }
        let mut from = 0;
        let mut k = count;
        while k > 0 {
            k -= 1;
            if self.substitute(texts[k].get()) {
                from = k + 1;
                break;
            }
        }
        i = from;
        while i < count {
            let mut part = Out::new();
            Mangler::component(t, chain[i], i == 0, &mut part);
            self.out.put(part.get());
            if texts[i].get() != b"St" {
                self.add(texts[i].get());
            }
            i += 1;
        }
    }

    pub fn unqualified(&mut self, name: &[u8], l: &Lisp, t: &Typedefs) {
        let _ = l;
        let word: &[u8] = b"operator";
        if name.len() > word.len() && &name[..word.len()] == word {
            let rest = &name[word.len()..];
            if let Some(code) = operator_code(rest) {
                self.out.put(code);
                return;
            }
            if rest[0] == b' ' {
                let mut ty = Lisp::new();
                match ty.read(&rest[1..]) {
                    Some(n) => {
                        self.out.put(b"cv");
                        self.encode(&ty, n, t, true);
                    }
                    None => self.unknown = true,
                }
                return;
            }
        }
        self.out.source(name);
    }

    pub fn special(&mut self, code: &[u8], class: &[u8], t: &Typedefs) {
        self.out.put(b"cxx/_Z");
        self.out.put(code);
        let mut l = Lisp::new();
        match l.read(class) {
            Some(n) => self.encode(&l, n, t, true),
            None => self.unknown = true,
        }
        self.out.compact_if_overflow();
    }

    pub fn method(
        &mut self,
        class: &[u8],
        name: &[u8],
        special: bool,
        constant: bool,
        volatile_: bool,
        ref_qual: u8,
        l: &Lisp,
        params: usize,
        t: &Typedefs,
    ) {
        self.out.put(b"cxx/_ZN");
        if volatile_ {
            self.out.put(b"V");
        }
        if constant {
            self.out.put(b"K");
        }
        if ref_qual == 1 {
            self.out.put(b"R");
        } else if ref_qual == 2 {
            self.out.put(b"O");
        }
        self.class_of(class, t);
        if special {
            self.out.put(name);
        } else {
            self.unqualified(name, l, t);
        }
        self.out.put(b"E");
        self.parameters_of(l, params, t, true);
        self.out.compact_if_overflow();
    }

    pub fn static_member(&mut self, class: &[u8], name: &[u8], t: &Typedefs) {
        self.out.put(b"cxx/_ZN");
        self.class_of(class, t);
        self.out.source(name);
        self.out.put(b"E");
        self.out.compact_if_overflow();
    }

    pub fn member_instance(
        &mut self,
        class: &[u8],
        name: &[u8],
        constant: bool,
        volatile_: bool,
        ref_qual: u8,
        args: &Lisp,
        first: usize,
        l: &Lisp,
        params: usize,
        result: usize,
        t: &Typedefs,
    ) {
        self.out.put(b"cxx/_ZN");
        if volatile_ {
            self.out.put(b"V");
        }
        if constant {
            self.out.put(b"K");
        }
        if ref_qual == 1 {
            self.out.put(b"R");
        } else if ref_qual == 2 {
            self.out.put(b"O");
        }
        self.class_of(class, t);
        let k = class_named(t, class);
        let mut c = if k != NONE {
            let kk = t.cpp.class_at(k);
            let instance = if kk.template != NONE { k } else { NONE };
            self.class_text(kk.namespace, kk.name(), instance, t)
        } else {
            self.class_text(GLOBAL, class, NONE, t)
        };
        c.source(name);
        self.unqualified(name, l, t);
        self.add(c.get());
        self.out.put(b"I");
        let mut a = first;
        let mut i = 0;
        while a != NIL {
            if i == self.pack && !self.pack_empty {
                self.out.put(b"J");
            }
            self.encode(args, a, t, true);
            a = args.next(a);
            i += 1;
        }
        if self.pack != NONE {
            self.out.put(if self.pack_empty { b"JE" } else { b"E" });
        }
        self.out.put(b"EE");
        self.encode(l, result, t, true);
        self.parameters_of(l, params, t, true);
        self.out.compact_if_overflow();
    }

    pub fn instance(
        &mut self,
        ns: usize,
        name: &[u8],
        args: &Lisp,
        first: usize,
        l: &Lisp,
        params: usize,
        result: usize,
        t: &Typedefs,
    ) {
        self.out.put(b"cxx/_Z");
        let outer = ns != GLOBAL && !standard_space(t, ns);
        if outer {
            self.out.put(b"N");
        }
        if ns != GLOBAL {
            self.prefix(ns, t);
        }
        let mut c = Out::new();
        self.prefix_text(ns, t, &mut c);
        if name.starts_with(b"operator") && name.len() > 8 {
            if let Some(code) = operator_code(&name[8..]) {
                c.put(code);
                self.out.put(code);
            } else {
                c.source(name);
                self.unqualified(name, l, t);
            }
        } else {
            c.source(name);
            self.out.source(name);
        }
        self.add(c.get());
        self.out.put(b"I");
        let mut a = first;
        let mut i = 0;
        while a != NIL {
            if i == self.pack && !self.pack_empty {
                self.out.put(b"J");
            }
            self.encode(args, a, t, true);
            a = args.next(a);
            i += 1;
        }
        if self.pack != NONE {
            self.out.put(if self.pack_empty { b"JE" } else { b"E" });
        }
        self.out.put(b"E");
        if outer {
            self.out.put(b"E");
        }
        self.encode(l, result, t, true);
        self.parameters_of(l, params, t, true);
        self.out.compact_if_overflow();
    }
}

fn names_atom(text: &[u8], name: &[u8]) -> bool {
    let mut at = 0;
    while at < text.len() {
        let mut end = at;
        while end < text.len() && !atom_delimiter(text[end]) {
            end += 1;
        }
        if end > at && &text[at..end] == name {
            return true;
        }
        at = end + 1;
    }
    false
}

fn atom_delimiter(b: u8) -> bool {
    b == b' ' || b == b'(' || b == b')' || b == b'[' || b == b']' || b == b'{' || b == b'}'
}

fn standard_space(t: &Typedefs, ns: usize) -> bool {
    if ns == GLOBAL {
        return false;
    }
    let space = t.cpp.namespace_at(ns);
    space.parent == GLOBAL && !space.anonymous && space.name() == b"std"
}

fn class_named(t: &Typedefs, name: &[u8]) -> usize {
    let h = super::state::name_hash(name);
    let mut i = 0;
    while i < t.cpp.class_count {
        if i < super::state::HASH_CAP
            && t.cpp.class_lisp_hashes[i] != h
            && t.cpp.class_hashes[i] != h
        {
            i += 1;
            continue;
        }
        let c = t.cpp.class_at(i);
        if c.lisp() == name || (c.name() == name && c.template == NONE) {
            return i;
        }
        i += 1;
    }
    NONE
}

fn dotted_item<'a>(t: &Typedefs, name: &'a [u8]) -> (usize, &'a [u8]) {
    if plain(name).len() < name.len() || name.starts_with(b"vtable.") {
        return (NONE, name);
    }
    let mut dot = name.len();
    let mut i = 0;
    while i < name.len() {
        if name[i] == b'.' {
            dot = i;
        }
        i += 1;
    }
    if dot == name.len() {
        return (NONE, name);
    }
    let ns = namespace_dotted(t, &name[..dot]);
    if ns == NONE {
        return (NONE, name);
    }
    (ns, &name[dot + 1..])
}

fn namespace_dotted(t: &Typedefs, dotted: &[u8]) -> usize {
    let mut i = 0;
    while i < t.cpp.namespace_count {
        if spells(t, i, dotted) {
            return i;
        }
        i += 1;
    }
    NONE
}

fn spells(t: &Typedefs, n: usize, dotted: &[u8]) -> bool {
    let space = t.cpp.namespace_at(n);
    let own: &[u8] = if space.anonymous {
        b"_GLOBAL__N_1"
    } else {
        space.name()
    };
    if own.is_empty() || dotted.len() < own.len() || &dotted[dotted.len() - own.len()..] != own {
        return false;
    }
    let rest = &dotted[..dotted.len() - own.len()];
    if space.parent == GLOBAL {
        return rest.is_empty();
    }
    if rest.is_empty() || rest[rest.len() - 1] != b'.' {
        return false;
    }
    spells(t, space.parent, &rest[..rest.len() - 1])
}

fn enclosing_dot(name: &[u8]) -> Option<&[u8]> {
    let mut depth = 0i32;
    let mut last = None;
    let mut i = 0;
    while i < name.len() {
        match name[i] {
            b'<' => depth += 1,
            b'>' if depth > 0 => depth -= 1,
            b'.' if depth == 0 => last = Some(i),
            _ => {}
        }
        i += 1;
    }
    match last {
        Some(dot) if dot > 0 => Some(&name[..dot]),
        _ => None,
    }
}
