// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_infer::text::{Name, Text};

use crate::cpp::temporaries::{COPY, TEMPORARY};
use crate::export::export::Export;
use crate::typing::fault::Fault;
use crate::typing::source::{
    binding_key, binding_name, child, first, head, is_head, is_map, is_mut_let, is_vector, literal,
    lookup, next, symbol,
};

fn contains(bytes: &[u8], word: &[u8]) -> bool {
    let mut i = 0;
    while i + word.len() <= bytes.len() {
        if &bytes[i..i + word.len()] == word {
            return true;
        }
        i += 1;
    }
    false
}

fn has_byte(bytes: &[u8], b: u8) -> bool {
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b {
            return true;
        }
        i += 1;
    }
    false
}

fn instance_spelling(short: &[u8]) -> Option<Text> {
    let mut open = short.len();
    let mut i = 0;
    while i < short.len() {
        if short[i] == b'<' {
            open = i;
            break;
        }
        i += 1;
    }
    if open == short.len() || open == 0 || short[short.len() - 1] != b'>' {
        return None;
    }
    let mut s = Text::new();
    s.put(b"cxx/_Z");
    s.number(open as i64);
    s.put(&short[..open]);
    s.put(b"I");
    s.put(&short[open + 1..short.len() - 1]);
    s.put(b"Evv");
    let d = demangle(s.get())?;
    Some(d.spelled())
}

const CANDIDATES: usize = 64;
const STORE: usize = 4096;

pub const FREE: u8 = 0;
pub const METHOD: u8 = 1;
pub const CONSTRUCTOR: u8 = 2;
pub const DESTRUCTOR: u8 = 3;
pub const INSTANCE: u8 = 4;
pub const DELETING: u8 = 5;

pub struct Demangled {
    pub name: Name,
    pub kind: u8,
    pub class: Name,
    pub scope: Name,
    pub constant: bool,
    pub arguments: [(usize, usize); 8],
    pub argument_count: usize,
    pub result: (usize, usize),
    store: [u8; STORE],
    stored: usize,
    candidates: [(usize, usize); CANDIDATES],
    count: usize,
    pub params: [(usize, usize); CANDIDATES],
    pub param_count: usize,
    pub pack: bool,
    pub lisp: bool,
}

fn builtin(c: u8) -> Option<&'static [u8]> {
    Some(match c {
        b'v' => b"void",
        b'b' => b"bool",
        b'c' => b"char",
        b'w' => b"wchar_t",
        b'a' => b"signed char",
        b'h' => b"unsigned char",
        b's' => b"short",
        b't' => b"unsigned short",
        b'i' => b"int",
        b'j' => b"unsigned",
        b'l' => b"long",
        b'm' => b"unsigned long",
        b'x' => b"long long",
        b'y' => b"unsigned long long",
        b'n' => b"__int128",
        b'o' => b"unsigned __int128",
        b'f' => b"float",
        b'd' => b"double",
        b'e' => b"long double",
        _ => return None,
    })
}

impl Demangled {
    fn new() -> Demangled {
        Demangled {
            name: Name::new(),
            kind: FREE,
            class: Name::new(),
            scope: Name::new(),
            constant: false,
            arguments: [(0, 0); 8],
            argument_count: 0,
            result: (0, 0),
            store: [0; STORE],
            stored: 0,
            candidates: [(0, 0); CANDIDATES],
            count: 0,
            params: [(0, 0); CANDIDATES],
            param_count: 0,
            pack: false,
            lisp: false,
        }
    }

    pub fn param(&self, i: usize) -> &[u8] {
        let (a, b) = self.params[i];
        &self.store[a..b]
    }

    pub fn range(&self, r: (usize, usize)) -> &[u8] {
        &self.store[r.0..r.1]
    }

    pub fn spelled(&self) -> Text {
        self.spelled_first(self.argument_count)
    }

    pub fn spelled_first(&self, n: usize) -> Text {
        let mut t = Text::new();
        t.put(self.name.get());
        if self.kind == INSTANCE && !self.closure_argument() && !self.pack {
            t.put(b"<");
            let mut i = 0;
            while i < self.argument_count && i < n {
                if i > 0 {
                    t.put(b", ");
                }
                t.put(self.range(self.arguments[i]));
                i += 1;
            }
            t.put(b">");
        }
        t
    }

    pub fn closure_argument(&self) -> bool {
        let mut i = 0;
        while i < self.argument_count {
            if contains(self.range(self.arguments[i]), crate::cpp::lambdas::LAMBDA) {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn closure(&self) -> Option<Name> {
        if self.class.get().starts_with(crate::cpp::lambdas::LAMBDA) {
            return Some(self.class);
        }
        if self.scope.get().starts_with(crate::cpp::lambdas::LAMBDA) {
            return Some(self.scope);
        }
        None
    }

    fn cat(&mut self, a: (usize, usize), b: &[u8]) -> Option<(usize, usize)> {
        let n = a.1 - a.0;
        if self.stored + n + b.len() > STORE {
            return None;
        }
        let start = self.stored;
        self.store.copy_within(a.0..a.1, start);
        self.store[start + n..start + n + b.len()].copy_from_slice(b);
        self.stored += n + b.len();
        Some((start, self.stored))
    }

    fn text(&mut self, b: &[u8]) -> Option<(usize, usize)> {
        self.cat((0, 0), b)
    }

    fn add(&mut self, r: (usize, usize)) -> Option<(usize, usize)> {
        if self.count == CANDIDATES {
            return None;
        }
        self.candidates[self.count] = r;
        self.count += 1;
        Some(r)
    }
}

struct Reader<'a> {
    s: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn peek(&self) -> u8 {
        if self.at < self.s.len() {
            self.s[self.at]
        } else {
            0
        }
    }

    fn source(&mut self) -> Option<&[u8]> {
        let mut n = 0usize;
        if !self.peek().is_ascii_digit() {
            return None;
        }
        while self.peek().is_ascii_digit() {
            n = n * 10 + (self.peek() - b'0') as usize;
            self.at += 1;
        }
        if self.at + n > self.s.len() {
            return None;
        }
        let r = &self.s[self.at..self.at + n];
        self.at += n;
        Some(r)
    }

    fn substitution(&mut self) -> Option<usize> {
        let mut v = 0usize;
        let mut digits = false;
        while self.peek() != b'_' {
            let c = self.peek();
            let d = if c.is_ascii_digit() {
                c - b'0'
            } else if c.is_ascii_uppercase() {
                c - b'A' + 10
            } else {
                return None;
            };
            v = v * 36 + d as usize;
            digits = true;
            self.at += 1;
        }
        self.at += 1;
        Some(if digits { v + 1 } else { 0 })
    }

    fn nested(&mut self, d: &mut Demangled, out: &mut Text, last: &mut usize) -> Option<u8> {
        let mut special = 0u8;
        let mut first = true;
        let mut parameter = false;
        loop {
            let c = self.peek();
            if c == b'E' {
                self.at += 1;
                return Some(special);
            }
            if c == 0 {
                return None;
            }
            if (c == b'C' || c == b'D') && !first {
                let deleting =
                    c == b'D' && self.at + 1 < self.s.len() && self.s[self.at + 1] == b'0';
                special = if c == b'C' {
                    1
                } else if deleting {
                    3
                } else {
                    2
                };
                self.at += 2;
                continue;
            }
            if c == b'I' && !first {
                let p = d.text(out.get())?;
                d.add(p)?;
                let kind = d.kind;
                let count = d.argument_count;
                d.kind = INSTANCE;
                self.at += 1;
                let from = self.at;
                while self.peek() != b'E' {
                    if self.peek() == 0 || d.argument_count == 8 {
                        return None;
                    }
                    let a = self.ty(d)?;
                    d.arguments[d.argument_count] = a;
                    d.argument_count += 1;
                }
                let to = self.at;
                self.at += 1;
                if self.peek() != b'E' {
                    out.put(b"<");
                    out.put(&self.s[from..to]);
                    out.put(b">");
                    d.kind = kind;
                    d.argument_count = count;
                }
                continue;
            }
            if c == b'T' && first {
                let r = self.ty(d)?;
                out.put(d.range(r));
                *last = out.length;
                first = false;
                parameter = true;
                continue;
            }
            let skip = parameter;
            parameter = false;
            if !first && !skip && out.get() != b"std" {
                let p = d.text(out.get())?;
                d.add(p)?;
            }
            if !first {
                out.put(b"::");
            }
            *last = out.length;
            if c == b'S' && self.at + 1 < self.s.len() && self.s[self.at + 1] == b't' && first {
                self.at += 2;
                out.put(b"std");
            } else if c == b'S' {
                self.at += 1;
                let i = self.substitution()?;
                if i >= d.count {
                    return None;
                }
                let (a, b) = d.candidates[i];
                out.clear();
                out.put(&d.store[a..b]);
                *last = 0;
            } else if c.is_ascii_lowercase() && !first && self.at + 1 < self.s.len() {
                if &self.s[self.at..self.at + 2] == b"cv" {
                    self.at += 2;
                    let ty = self.ty(d)?;
                    out.put(b"operator ");
                    out.put(d.range(ty));
                } else {
                    let op = crate::cpp::mangle::operator_spelling(&self.s[self.at..self.at + 2])?;
                    self.at += 2;
                    out.put(b"operator");
                    out.put(op);
                }
            } else {
                let n = self.source()?;
                out.put(n);
            }
            first = false;
        }
    }

    fn ty(&mut self, d: &mut Demangled) -> Option<(usize, usize)> {
        let c = self.peek();
        self.at += 1;
        if let Some(b) = builtin(c) {
            return d.text(b);
        }
        if c == b'u' {
            let rest = &self.s[self.at..];
            if rest.starts_with(b"10__intcap_t") {
                self.at += 12;
                return d.text(b"__intcap");
            }
            if rest.starts_with(b"11__uintcap_t") {
                self.at += 13;
                return d.text(b"unsigned __intcap");
            }
        }
        if c == b'D' {
            let t: &[u8] = match self.peek() {
                b'u' => b"char8_t",
                b's' => b"char16_t",
                b'i' => b"char32_t",
                _ => b"",
            };
            if !t.is_empty() {
                self.at += 1;
                return d.text(t);
            }
        }
        if c == b'D' && self.peek() == b'a' {
            self.at += 1;
            return d.text(b"auto");
        }
        if c == b'D' && self.peek() == b'p' {
            self.at += 1;
            return self.ty(d);
        }
        match c {
            b'J' => {
                let mut t = Text::new();
                while self.peek() != b'E' {
                    if self.at >= self.s.len() {
                        return None;
                    }
                    let a = self.ty(d)?;
                    if t.length > 0 {
                        t.put(b", ");
                    }
                    t.put(d.range(a));
                }
                self.at += 1;
                d.pack = true;
                d.text(t.get())
            }
            b'L' => {
                let code = self.peek();
                let known = builtin(code).is_some();
                let ty = if known {
                    self.at += 1;
                    (0, 0)
                } else {
                    self.ty(d)?
                };
                let mut t = Text::new();
                if self.peek() == b'n' {
                    self.at += 1;
                    t.put(b"-");
                }
                let start = self.at;
                while self.peek().is_ascii_digit() {
                    self.at += 1;
                }
                let all = self.s;
                let digits = &all[start..self.at];
                if self.peek() != b'E' {
                    return None;
                }
                self.at += 1;
                if code == b'b' {
                    return d.text(if digits == b"0" { b"false" } else { b"true" });
                }
                if !known {
                    let mut cast = Text::new();
                    cast.put(b"(");
                    cast.put(d.range(ty));
                    cast.put(b")");
                    cast.put(t.get());
                    cast.put(digits);
                    return d.text(cast.get());
                }
                t.put(digits);
                t.put(match code {
                    b'j' => b"u" as &[u8],
                    b'l' => b"l",
                    b'm' => b"ul",
                    b'x' => b"ll",
                    b'y' => b"ull",
                    _ => b"",
                });
                d.text(t.get())
            }
            b'P' if self.peek() == b'F' => {
                self.at += 1;
                if self.peek() == b'Y' {
                    self.at += 1;
                }
                let result = self.ty(d)?;
                let mut t = Text::new();
                t.put(d.range(result));
                t.put(b" (*)(");
                if self.peek() == b'v' && self.s.get(self.at + 1) == Some(&b'E') {
                    self.at += 1;
                }
                let mut k = 0;
                while self.peek() != b'E' {
                    if self.peek() == 0 {
                        return None;
                    }
                    let p = self.ty(d)?;
                    if k > 0 {
                        t.put(b", ");
                    }
                    t.put(d.range(p));
                    k += 1;
                }
                self.at += 1;
                t.put(b")");
                if t.full {
                    return None;
                }
                let function = d.text(t.get())?;
                d.add(function)?;
                let r = d.text(t.get())?;
                d.add(r)
            }
            b'P' | b'R' | b'O' | b'K' | b'V' | b'r' => {
                let suffix: &[u8] = match c {
                    b'P' => b"*",
                    b'R' => b"&",
                    b'O' => b"&&",
                    b'K' => b" const",
                    b'r' => b" __restrict",
                    _ => {
                        if self.peek() == b'K' {
                            self.at += 1;
                            b" const volatile"
                        } else {
                            b" volatile"
                        }
                    }
                };
                let inner = self.ty(d)?;
                let r = d.cat(inner, suffix)?;
                d.add(r)
            }
            b'S' if self.peek() == b't' => {
                self.at += 1;
                let name = self.source()?;
                let mut t = Text::new();
                t.put(b"std::");
                t.put(name);
                let template = d.text(t.get())?;
                d.add(template)?;
                if self.peek() != b'I' {
                    return Some(template);
                }
                self.at += 1;
                let mut kept: Option<(usize, usize)> = None;
                while self.peek() != b'E' {
                    if self.peek() == 0 {
                        return None;
                    }
                    let a = self.ty(d)?;
                    if kept.is_none() {
                        kept = Some(a);
                    }
                }
                self.at += 1;
                let a = kept?;
                let mut t = Text::new();
                t.put(&d.store[template.0..template.1]);
                t.put(b"<");
                t.put(&d.store[a.0..a.1]);
                t.put(b">");
                let r = d.text(t.get())?;
                d.add(r)
            }
            b'S' if self.peek() == b't' => {
                self.at += 1;
                let name = self.source()?;
                let mut t = Text::new();
                t.put(b"std::");
                t.put(name);
                let r = d.text(t.get())?;
                d.add(r)?;
                if self.peek() != b'I' {
                    return Some(r);
                }
                self.template_arguments(d, &mut t)
            }
            b'S' => {
                let i = self.substitution()?;
                if i >= d.count {
                    return None;
                }
                let r = d.candidates[i];
                if self.peek() != b'I' {
                    return Some(r);
                }
                let mut t = Text::new();
                t.put(d.range(r));
                self.template_arguments(d, &mut t)
            }
            b'N' => {
                let mut t = Text::new();
                let mut last = 0;
                if self.nested(d, &mut t, &mut last)? != 0 || t.full {
                    return None;
                }
                let r = d.text(t.get())?;
                d.add(r)
            }
            b'T' => {
                let mut k = 0usize;
                if self.peek() != b'_' {
                    while self.peek().is_ascii_digit() {
                        k = k * 10 + (self.peek() - b'0') as usize;
                        self.at += 1;
                    }
                    k += 1;
                }
                if self.peek() != b'_' {
                    return None;
                }
                self.at += 1;
                let mut t = Text::new();
                t.put(b"T");
                t.number(k as i64);
                let r = d.text(t.get())?;
                d.add(r)
            }
            b'0'..=b'9' => {
                self.at -= 1;
                let name = self.source()?;
                let mut t = Text::new();
                t.put(name);
                let r = d.text(t.get())?;
                d.add(r)?;
                if self.peek() != b'I' {
                    return Some(r);
                }
                self.template_arguments(d, &mut t)
            }
            _ => None,
        }
    }

    fn template_arguments(&mut self, d: &mut Demangled, t: &mut Text) -> Option<(usize, usize)> {
        self.at += 1;
        t.put(b"<");
        let mut first_argument = true;
        while self.peek() != b'E' {
            if self.peek() == 0 {
                return None;
            }
            let a = self.ty(d)?;
            if !first_argument {
                t.put(b", ");
            }
            first_argument = false;
            t.put(d.range(a));
        }
        self.at += 1;
        t.put(b">");
        let whole = d.text(t.get())?;
        d.add(whole)
    }
}

fn parameter_key(
    system: &mut System,
    nodes: &mut Nodes,
    mut d: u32,
    key: &[u8],
) -> Result<u32, Fault> {
    while d != NO_NODE {
        if is_map(system, nodes, d)? {
            let v = lookup(system, nodes, d, key)?;
            if v != NO_NODE {
                return Ok(v);
            }
        }
        d = next(system, nodes, d)?;
    }
    Ok(NO_NODE)
}

pub fn demangle(name: &[u8]) -> Option<Demangled> {
    if name.len() < 7 || &name[..6] != b"cxx/_Z" {
        return None;
    }
    let mut d = Demangled::new();
    let mut r = Reader {
        s: &name[6..],
        at: 0,
    };
    if r.peek() == b'N' {
        r.at += 1;
        if r.peek() == b'K' {
            d.constant = true;
            r.at += 1;
        }
        let mut t = Text::new();
        let mut last = 0;
        let special = r.nested(&mut d, &mut t, &mut last)?;
        if t.full {
            return None;
        }
        let text = t.get();
        if special != 0 {
            let whole = d.text(text)?;
            d.add(whole)?;
            d.class = dotted(text)?;
            d.kind = match special {
                1 => CONSTRUCTOR,
                3 => DELETING,
                _ => DESTRUCTOR,
            };
            d.name = Name::from(&text[last..])?;
        } else {
            d.name = Name::from(&text[last..])?;
            let prefix = if last >= 2 {
                &text[..last - 2]
            } else {
                b"" as &[u8]
            };
            d.class = dotted(prefix)?;
            if d.kind != INSTANCE {
                d.kind = METHOD;
            }
        }
        if d.kind == INSTANCE {
            d.scope = d.class;
            d.class = Name::new();
            d.result = r.ty(&mut d)?;
        }
    } else {
        let standard = r.peek() == b'S' && r.at + 1 < r.s.len() && r.s[r.at + 1] == b't';
        if standard {
            r.at += 2;
            d.scope = Name::from(b"std")?;
        }
        if r.peek().is_ascii_lowercase() && r.at + 1 < r.s.len() {
            let op = crate::cpp::mangle::operator_spelling(&r.s[r.at..r.at + 2])?;
            r.at += 2;
            let mut t = Text::new();
            t.put(b"operator");
            t.put(op);
            d.name = Name::from(t.get())?;
        } else {
            let n = r.source()?;
            d.name = Name::from(n)?;
        }
        if r.peek() == b'I' {
            d.kind = INSTANCE;
            let name = d.name;
            let mut spelled = Text::new();
            if standard {
                spelled.put(b"std::");
            }
            spelled.put(name.get());
            let c = d.text(spelled.get())?;
            d.add(c)?;
            r.at += 1;
            while r.peek() != b'E' {
                if r.peek() == 0 || d.argument_count == 8 {
                    return None;
                }
                let a = r.ty(&mut d)?;
                d.arguments[d.argument_count] = a;
                d.argument_count += 1;
            }
            r.at += 1;
            d.result = r.ty(&mut d)?;
        }
    }
    if &r.s[r.at..] == b"v" {
        return Some(d);
    }
    while r.peek() != 0 {
        if d.param_count == CANDIDATES {
            return None;
        }
        if r.peek() == b'z' {
            r.at += 1;
            let t = d.text(b"...")?;
            d.params[d.param_count] = t;
            d.param_count += 1;
            continue;
        }
        let t = r.ty(&mut d)?;
        d.params[d.param_count] = t;
        d.param_count += 1;
    }
    Some(d)
}

fn dotted(cpp: &[u8]) -> Option<Name> {
    let mut t = Text::new();
    let mut i = 0;
    while i < cpp.len() {
        if cpp[i] == b':' && i + 1 < cpp.len() && cpp[i + 1] == b':' {
            t.put(b".");
            i += 2;
        } else {
            t.put(&cpp[i..i + 1]);
            i += 1;
        }
    }
    if t.full {
        return None;
    }
    Name::from(t.get())
}

pub fn module(system: &mut System, nodes: &mut Nodes) -> Result<bool, Fault> {
    let map = child(system, nodes, 0, 2)?;
    if map == NO_NODE || !is_map(system, nodes, map)? {
        return Ok(false);
    }
    let l = lookup(system, nodes, map, b":language")?;
    Ok(l != NO_NODE && symbol(system, nodes, l)? == Name::from(b":c++"))
}

fn is_cxx(name: &Name) -> bool {
    let w = name.get();
    w.len() > 4 && &w[..4] == b"cxx/"
}

fn is_allocator(name: &Name) -> bool {
    name.get().starts_with(b"cxx/_Znw") || name.get().starts_with(b"cxx/_Zdl")
}

const CLASSES: usize = 64;
const METHODS: usize = 256;
const SLOTS: usize = 256;
const CASTS: usize = 16;
const SPACES: usize = 64;

const MEMBER_TYPEDEFS: usize = 256;
const MEMBER_ENUMERATORS: usize = 1024;

#[derive(Clone, Copy)]
pub struct Class {
    name: Name,
    base: Name,
    next_slot: usize,
    last: Name,
    repeats: usize,
    frozen: bool,
    enclosing: Name,
    nested_start: usize,
    nested_length: usize,
    nested_saved: (usize, bool),
    nested_capturing: bool,
}

#[derive(Clone, Copy)]
pub struct Method {
    name: Name,
    class: usize,
    user: bool,
    static_: bool,
    start: usize,
    length: usize,
    member: Name,
    declared: bool,
    outside_start: usize,
    outside_length: usize,
    inline_start: usize,
    inline_length: usize,
    taken: bool,
}

#[derive(Clone, Copy)]
pub struct Slot {
    class: usize,
    slot: Name,
    entry: Name,
}

pub struct Classes {
    fn_consts: [u32; 16],
    fn_const_count: usize,
    fn_result: u32,
    forward_auto: bool,
    classes: [Class; CLASSES],
    class_count: usize,
    methods: [Method; METHODS],
    method_count: usize,
    slots: [Slot; SLOTS],
    slot_count: usize,
    templates: [Name; 64],
    template_count: usize,
    casts: [(Name, [u8; 128], usize); CASTS],
    cpp_types: [([u8; 128], usize); CASTS],
    cast_count: usize,
    spaces: [Name; SPACES],
    space_count: usize,
    inline: [Name; SPACES],
    inline_count: usize,
    open: Name,
    generic: [Name; GENERIC],
    generic_count: usize,
    generic_class: Name,
    generic_active: bool,
    member_typedefs: [(usize, usize, usize); MEMBER_TYPEDEFS],
    member_typedef_count: usize,
    member_enumerators: [(Name, usize, usize, usize); MEMBER_ENUMERATORS],
    member_enumerator_count: usize,
    pub template_ordinal: usize,
    pub writing: Name,
    forward: Name,
    pub trailing: u32,
    generic_pattern: u32,
    outside: bool,
    explicit_call: u32,
    explicit_count: usize,
    default_from: u32,
    typedefs: [Name; TYPEDEFS],
    typedef_count: usize,
    lambdas: [(Name, usize, usize); LAMBDAS],
    lambda_count: usize,
    lambda_active: bool,
    references: [(Name, Name); REFERENCES],
    reference_count: usize,
    lambda_current: Name,
    lease_results: [Name; LEASE_RESULTS],
    lease_result_count: usize,
    ref_temps: [(Name, u32); 16],
    ref_temp_count: usize,
}

const LEASE_RESULTS: usize = 256;

const LAMBDAS: usize = 64;
const REFERENCES: usize = 128;

const GENERIC: usize = 16;

const TYPEDEFS: usize = 1024;

fn before_angle(w: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < w.len() && w[i] != b'<' {
        i += 1;
    }
    &w[..i]
}

impl Classes {
    pub fn new() -> Classes {
        let none = Class {
            name: Name::new(),
            base: Name::new(),
            next_slot: 0,
            last: Name::new(),
            repeats: 0,
            frozen: false,
            enclosing: Name::new(),
            nested_start: 0,
            nested_length: 0,
            nested_saved: (0, false),
            nested_capturing: false,
        };
        let method = Method {
            name: Name::new(),
            class: 0,
            user: false,
            static_: false,
            start: 0,
            length: 0,
            member: Name::new(),
            declared: false,
            outside_start: 0,
            outside_length: 0,
            inline_start: 0,
            inline_length: 0,
            taken: false,
        };
        let slot = Slot {
            class: 0,
            slot: Name::new(),
            entry: Name::new(),
        };
        Classes {
            classes: [none; CLASSES],
            class_count: 0,
            methods: [method; METHODS],
            method_count: 0,
            slots: [slot; SLOTS],
            slot_count: 0,
            templates: [Name::new(); 64],
            template_count: 0,
            casts: [(Name::new(), [0; 128], 0); CASTS],
            cpp_types: [([0; 128], 0); CASTS],
            cast_count: 0,
            spaces: [Name::new(); SPACES],
            space_count: 0,
            inline: [Name::new(); SPACES],
            inline_count: 0,
            open: Name::new(),
            generic: [Name::new(); GENERIC],
            generic_count: 0,
            fn_consts: [0; 16],
            fn_const_count: 0,
            fn_result: 0,
            forward_auto: false,
            generic_class: Name::new(),
            generic_active: false,
            member_typedefs: [(0, 0, 0); MEMBER_TYPEDEFS],
            member_typedef_count: 0,
            member_enumerators: [(Name::new(), 0, 0, 0); MEMBER_ENUMERATORS],
            member_enumerator_count: 0,
            template_ordinal: 0,
            writing: Name::new(),
            forward: Name::new(),
            trailing: NO_NODE,
            generic_pattern: NO_NODE,
            outside: false,
            explicit_call: NO_NODE,
            explicit_count: usize::MAX,
            default_from: NO_NODE,
            typedefs: [Name::new(); TYPEDEFS],
            typedef_count: 0,
            lambdas: [(Name::new(), 0, 0); LAMBDAS],
            lambda_count: 0,
            lambda_active: false,
            references: [(Name::new(), Name::new()); REFERENCES],
            reference_count: 0,
            lambda_current: Name::new(),
            lease_results: [Name::new(); LEASE_RESULTS],
            lease_result_count: 0,
            ref_temps: [(Name::new(), NO_NODE); 16],
            ref_temp_count: 0,
        }
    }

    fn lease_result(&self, name: &Name) -> bool {
        let mut i = 0;
        while i < self.lease_result_count {
            if self.lease_results[i] == *name {
                return true;
            }
            i += 1;
        }
        false
    }

    fn lambda(&self, name: &Name) -> Option<usize> {
        let mut i = 0;
        while i < self.lambda_count {
            if self.lambdas[i].0 == *name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn by_reference(&self, closure: &Name, field: &Name) -> bool {
        let mut i = 0;
        while i < self.reference_count {
            if self.references[i].0 == *closure && self.references[i].1 == *field {
                return true;
            }
            i += 1;
        }
        false
    }

    fn is_space(&self, prefix: &[u8]) -> bool {
        let mut i = 0;
        while i < self.space_count {
            if self.spaces[i].get() == prefix {
                return true;
            }
            i += 1;
        }
        false
    }

    fn is_inline(&self, prefix: &[u8]) -> bool {
        let mut i = 0;
        while i < self.inline_count {
            if self.inline[i].get() == prefix {
                return true;
            }
            i += 1;
        }
        false
    }

    fn add_space(&mut self, prefix: &[u8], inline_: bool) -> Result<(), Fault> {
        if prefix.is_empty() {
            return Ok(());
        }
        let n = match Name::from(prefix) {
            Some(n) => n,
            None => return Err(Fault::new(b"R010", b"a namespace name too long")),
        };
        if !self.is_space(prefix) {
            if self.space_count == SPACES {
                return Err(Fault::new(b"R010", b"more than 64 namespaces (SPACES)"));
            }
            self.spaces[self.space_count] = n;
            self.space_count += 1;
        }
        if inline_ && !self.is_inline(prefix) {
            if self.inline_count == SPACES {
                return Err(Fault::new(
                    b"R010",
                    b"more than 64 inline namespaces (SPACES)",
                ));
            }
            self.inline[self.inline_count] = n;
            self.inline_count += 1;
        }
        Ok(())
    }

    fn class(&self, name: &Name) -> Option<usize> {
        let mut i = 0;
        while i < self.class_count {
            if self.classes[i].name == *name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn method(&self, name: &Name) -> Option<usize> {
        let mut i = 0;
        while i < self.method_count {
            if self.methods[i].name == *name && !self.methods[i].taken {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn has_slot(&self, class: usize, slot: &Name) -> bool {
        let mut i = 0;
        while i < self.slot_count {
            if self.slots[i].class == class && self.slots[i].slot == *slot {
                return true;
            }
            i += 1;
        }
        false
    }
}

fn last_item(system: &mut System, nodes: &mut Nodes, mut c: u32) -> Result<u32, Fault> {
    let mut last = NO_NODE;
    while c != NO_NODE {
        if !is_head(system, nodes, c, b"loc")? {
            last = c;
        }
        c = next(system, nodes, c)?;
    }
    Ok(last)
}

fn skip_loc(system: &mut System, nodes: &mut Nodes, mut c: u32) -> Result<u32, Fault> {
    while c != NO_NODE && is_head(system, nodes, c, b"loc")? {
        c = next(system, nodes, c)?;
    }
    Ok(c)
}

fn is_made_up(n: &Name) -> bool {
    n.get().starts_with(crate::cpp::lambdas::AUTO)
}

fn generic_spelling(n: &Name) -> &[u8] {
    if is_made_up(n) { b"auto" } else { n.get() }
}

fn field_name(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Option<Name>, Fault> {
    if !is_head(system, nodes, index, b"field")? {
        return Ok(None);
    }
    let x = child(system, nodes, index, 1)?;
    let f = next(system, nodes, x)?;
    symbol(system, nodes, f)
}

fn hidden_let(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    prefix: &[u8],
) -> Result<Option<(Name, u32, u32)>, Fault> {
    if !is_mut_let(system, nodes, index)? {
        return Ok(None);
    }
    let v = child(system, nodes, index, 1)?;
    let n = first(system, nodes, v)?;
    let (name_at, _) = binding_name(system, nodes, n)?;
    let name = match symbol(system, nodes, name_at)? {
        Some(s) if s.get().starts_with(prefix) => s,
        _ => return Ok(None),
    };
    let value = next(system, nodes, n)?;
    if next(system, nodes, value)? != NO_NODE {
        return Ok(None);
    }
    let body = next(system, nodes, v)?;
    Ok(Some((name, value, skip_loc(system, nodes, body)?)))
}

fn untyped(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Fault> {
    if is_head(system, nodes, index, b"the")? {
        let t = child(system, nodes, index, 1)?;
        return next(system, nodes, t);
    }
    Ok(index)
}

impl Export {
    fn demangled(&mut self, name: &Name) -> Result<Demangled, Fault> {
        let mut d = match demangle(name.get()) {
            Some(d) => d,
            None => return Err(self.uncovered(&[b"the C++ name `", name.get(), b"`"])),
        };
        if self.classes.generic_active
            && !self.classes.generic_class.is_empty()
            && has_byte(d.class.get(), b'<')
        {
            let g = self.classes.generic_class;
            if before_angle(d.class.get()) == before_angle(g.get()) {
                d.class = g;
            }
        }
        if d.kind == METHOD
            && self.classes.class(&d.class).is_none()
            && !has_byte(d.class.get(), b'<')
        {
            d.kind = FREE;
            d.scope = d.class;
            d.class = Name::new();
        }
        Ok(d)
    }

    fn cpp_relative(&self, scope: &[u8], short: &[u8]) -> Text {
        let mut t = Text::new();
        if scope.is_empty() || scope == self.classes.open.get() {
            t.put(short);
            return t;
        }
        let mut start = 0;
        let mut i = 0;
        let mut outside = self.classes.open.is_empty();
        while i <= scope.len() {
            if i == scope.len() || scope[i] == b'.' {
                let segment = &scope[start..i];
                if segment != b"_GLOBAL__N_1" {
                    if !outside {
                        t.put(b"::");
                    }
                    outside = false;
                    t.put(segment);
                }
                start = i + 1;
            }
            i += 1;
        }
        t.put(b"::");
        t.put(short);
        t
    }

    fn cpp_item_relative(&self, name: &[u8]) -> Option<Text> {
        let mut dot = name.len();
        let mut i = 0;
        while i < name.len() {
            if name[i] == b'.' {
                dot = i;
            }
            i += 1;
        }
        if dot < name.len() && !self.classes.is_space(&name[..dot]) {
            let owner = &name[..dot];
            let spelled = if let Some((_, tag)) = crate::typing::types::c_tag(owner) {
                let mut t = Text::new();
                t.put(tag);
                Some(t)
            } else if owner == self.classes.writing.get() {
                Some(Text::new())
            } else if self.is_tag(owner) {
                match self.cpp_item_relative(owner) {
                    Some(t) => Some(t),
                    None => {
                        let mut t = Text::new();
                        t.put(owner);
                        Some(t)
                    }
                }
            } else {
                None
            };
            if let Some(mut t) = spelled {
                if t.length > 0 {
                    t.put(b"::");
                }
                t.put(&name[dot + 1..]);
                return Some(t);
            }
        }
        if dot == name.len() || !self.classes.is_space(&name[..dot]) {
            return instance_spelling(name);
        }
        let short = &name[dot + 1..];
        match instance_spelling(short) {
            Some(t) => Some(self.cpp_relative(&name[..dot], t.get())),
            None => Some(self.cpp_relative(&name[..dot], short)),
        }
    }

    fn cpp_instance_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        w: &[u8],
    ) -> Result<bool, Fault> {
        if self.classes.generic_active {
            return Ok(false);
        }
        let name = match symbol_at(system, nodes, 0, 1)? {
            Some(n) => n,
            None => return Ok(false),
        };
        match w {
            b"record" | b"declare-record" | b"defglobal" | b"defconst" => {
                Ok(has_byte(name.get(), b'<'))
            }
            b"defn" | b"declare" | b"extern" => {
                let map = child(system, nodes, 0, 2)?;
                if map != NO_NODE
                    && is_map(system, nodes, map)?
                    && lookup(system, nodes, map, b":cpp/template")? != NO_NODE
                {
                    return Ok(true);
                }
                if !is_cxx(&name) {
                    return Ok(false);
                }
                let d = match demangle(name.get()) {
                    Some(d) => d,
                    None => return Ok(false),
                };
                Ok(has_byte(d.class.get(), b'<'))
            }
            _ => Ok(false),
        }
    }

    fn cpp_note_template(&mut self, name: &Name) {
        let short = Export::short_of(name);
        let mut i = 0;
        while i < self.classes.template_count {
            if self.classes.templates[i] == short {
                return;
            }
            i += 1;
        }
        if self.classes.template_count < 64 {
            self.classes.templates[self.classes.template_count] = short;
            self.classes.template_count += 1;
        }
    }

    fn put_generic_words(&self, cpp: &[u8], t: &mut Text) {
        let mut i = 0;
        while i < cpp.len() {
            let word = i == 0 || !crate::lex::lexer::word_byte(cpp[i - 1]);
            if word && cpp[i] == b'T' {
                let mut j = i + 1;
                let mut k = 0usize;
                while j < cpp.len() && cpp[j].is_ascii_digit() {
                    k = k * 10 + (cpp[j] - b'0') as usize;
                    j += 1;
                }
                let end = j == cpp.len() || !crate::lex::lexer::word_byte(cpp[j]);
                if self.classes.generic_active && j > i + 1 && end && k < self.classes.generic_count
                {
                    t.put(generic_spelling(&self.classes.generic[k]));
                    i = j;
                    continue;
                }
            }
            t.put(&cpp[i..i + 1]);
            i += 1;
        }
    }

    fn cpp_pattern(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        pattern: u32,
    ) -> Result<(), Fault> {
        self.w(system, b"<")?;
        let mut t = first(system, nodes, pattern)?;
        let mut k = 0;
        while t != NO_NODE {
            if k > 0 {
                self.w(system, b", ")?;
            }
            if is_head(system, nodes, t, b"the")? {
                self.expression(system, nodes, t)?;
            } else {
                let empty = Text::new();
                self.declare(system, nodes, t, &empty)?;
            }
            t = next(system, nodes, t)?;
            k += 1;
        }
        self.w(system, b">")
    }

    fn cpp_declared_class(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        map: u32,
        params: u32,
    ) -> Result<(), Fault> {
        self.classes.generic_count = 0;
        self.w(system, b"template <")?;
        self.classes.generic_active = true;
        let r = self.cpp_template_parameters(system, nodes, params);
        let pattern = lookup(system, nodes, map, b":specializes")?;
        let mut r = match r {
            Ok(_) => self.w(system, b">\nstruct "),
            Err(e) => Err(e),
        };
        if r.is_ok() {
            r = self.w(system, Export::short_of(name).get());
        }
        if r.is_ok() && pattern != NO_NODE {
            r = self.cpp_pattern(system, nodes, pattern);
        }
        self.classes.generic_active = false;
        self.classes.generic_count = 0;
        r?;
        self.w(system, b";\n")
    }

    fn cpp_generic(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = match symbol_at(system, nodes, 0, 1)? {
            Some(n) => n,
            None => return Err(self.uncovered(&[b"a template without a name"])),
        };
        if let Some(hdr) = std_stub_header(name.get()) {
            self.w(system, b"#if !__has_include(")?;
            self.w(system, hdr)?;
            self.w(system, b")\n")?;
            let r = self.cpp_generic_inner(system, nodes, &name);
            let e = self.w(system, b"#endif\n");
            r?;
            return e;
        }
        self.cpp_generic_inner(system, nodes, &name)
    }

    fn cpp_generic_inner(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
    ) -> Result<(), Fault> {
        self.cpp_note_template(name);
        let map = child(system, nodes, 0, 2)?;
        let params = next(system, nodes, map)?;
        let body = next(system, nodes, params)?;
        let uncovered = lookup(system, nodes, map, b":uncovered")?;
        if uncovered != NO_NODE {
            return self.cpp_bodiless_generic(system, nodes, name, params, uncovered);
        }
        if body != NO_NODE && head(system, nodes, body)?.is_some() {
            return self.cpp_generic_lisp(system, nodes, name, map, params);
        }
        let kind = lookup(system, nodes, map, b":kind")?;
        if body == NO_NODE && symbol(system, nodes, kind)? == Name::from(b":class") {
            return self.cpp_declared_class(system, nodes, name, map, params);
        }
        self.w(system, b"template <")?;
        let mut p = first(system, nodes, params)?;
        let mut i = 0;
        while p != NO_NODE {
            if i > 0 {
                self.w(system, b", ")?;
            }
            let kind = first(system, nodes, p)?;
            let n = next(system, nodes, kind)?;
            let (k, pn) = match (symbol(system, nodes, kind)?, symbol(system, nodes, n)?) {
                (Some(k), Some(pn)) => (k, pn),
                _ => {
                    return Err(
                        self.uncovered(&[b"a template parameter that is not `(typename NAME)`"])
                    );
                }
            };
            self.w(system, k.get())?;
            self.w(system, b" ")?;
            self.w(system, pn.get())?;
            let d = next(system, nodes, n)?;
            let mut b = [0u8; 512];
            if d != NO_NODE
                && let Some(len) = crate::typing::source::bytes(system, nodes, d, &mut b)?
            {
                self.w(system, b" = ")?;
                self.w(system, &b[..len])?;
            }
            p = next(system, nodes, p)?;
            i += 1;
        }
        self.w(system, b">\n")?;
        let mut line = next(system, nodes, params)?;
        while line != NO_NODE {
            let mut b = [0u8; 512];
            if let Some(len) = crate::typing::source::bytes(system, nodes, line, &mut b)? {
                self.w(system, &b[..len])?;
                self.w(system, b"\n")?;
            }
            line = next(system, nodes, line)?;
        }
        Ok(())
    }

    fn cpp_bodiless_generic(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        params: u32,
        uncovered: u32,
    ) -> Result<(), Fault> {
        self.w(system, b"// template <")?;
        self.cpp_template_parameters(system, nodes, params)?;
        self.classes.generic_count = 0;
        self.w(system, b"> ")?;
        let short = Export::short_of(name);
        self.w(system, short.get())?;
        self.w(system, b": not covered (")?;
        let mut b = [0u8; 256];
        if let Some(len) = crate::typing::source::bytes(system, nodes, uncovered, &mut b)? {
            self.w(system, &b[..len])?;
        }
        self.w(system, b")\n")
    }

    fn cpp_template_parameters(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
    ) -> Result<Text, Fault> {
        self.classes.generic_count = 0;
        let mut codes = Text::new();
        let mut written = 0;
        let mut p = first(system, nodes, params)?;
        while p != NO_NODE {
            let kind = first(system, nodes, p)?;
            let n = next(system, nodes, kind)?;
            let pn = match symbol(system, nodes, n)? {
                Some(pn) => pn,
                None => {
                    return Err(
                        self.uncovered(&[b"a template parameter that is not `(typename NAME)`"])
                    );
                }
            };
            if self.classes.generic_count == GENERIC {
                return Err(Fault::new(b"R010", b"more than 16 template parameters"));
            }
            let made_up = is_made_up(&pn);
            if written > 0 && !made_up {
                self.w(system, b", ")?;
            }
            if !made_up {
                written += 1;
            }
            codes.put(b"T");
            if self.classes.generic_count > 0 {
                codes.number(self.classes.generic_count as i64 - 1);
            }
            codes.put(b"_");
            self.classes.generic[self.classes.generic_count] = pn;
            self.classes.generic_count += 1;
            let d = next(system, nodes, n)?;
            let kind_sym = symbol(system, nodes, kind)?;
            let value = match kind_sym {
                Some(k) => k.is(b"value") || k.is(b"const-param"),
                None => false,
            };
            if value {
                let mut decl = Text::new();
                decl.put(pn.get());
                self.classes.generic_active = true;
                let mut r = self.declare(system, nodes, d, &decl);
                let map = if r.is_ok() {
                    next(system, nodes, d)?
                } else {
                    NO_NODE
                };
                if map != NO_NODE && is_map(system, nodes, map)? {
                    let v = lookup(system, nodes, map, b":default")?;
                    if v != NO_NODE {
                        r = match self.w(system, b" = ") {
                            Ok(()) => self.expression(system, nodes, v),
                            Err(e) => Err(e),
                        };
                    }
                }
                self.classes.generic_active = false;
                r?;
                p = next(system, nodes, p)?;
                continue;
            }
            if made_up {
                p = next(system, nodes, p)?;
                continue;
            }
            if let Some(k) = kind_sym
                && k.is(b"pack-param")
            {
                self.w(system, b"typename... ")?;
                self.w(system, pn.get())?;
                p = next(system, nodes, p)?;
                continue;
            }
            if let Some(k) = kind_sym
                && k.is(b"template-param")
            {
                self.w(system, b"template<typename...> class ")?;
                self.w(system, pn.get())?;
                p = next(system, nodes, p)?;
                continue;
            }
            let concept = parameter_key(system, nodes, d, b":concept")?;
            match symbol(system, nodes, concept)? {
                Some(c) if concept != NO_NODE => {
                    self.cpp_write_qualified(system, c.get(), false)?;
                    self.w(system, b" ")?;
                }
                _ => self.w(system, b"typename ")?,
            }
            if parameter_key(system, nodes, d, b":pack")? != NO_NODE {
                self.w(system, b"... ")?;
            }
            self.w(system, pn.get())?;
            {
                let ty = parameter_key(system, nodes, d, b":default")?;
                if ty != NO_NODE {
                    self.w(system, b" = ")?;
                    self.classes.generic_active = true;
                    let empty = Text::new();
                    let r = self.declare(system, nodes, ty, &empty);
                    self.classes.generic_active = false;
                    r?;
                }
            }
            p = next(system, nodes, p)?;
        }
        Ok(codes)
    }

    fn written_parameters(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
    ) -> Result<bool, Fault> {
        let mut p = first(system, nodes, params)?;
        while p != NO_NODE {
            let kind = first(system, nodes, p)?;
            let n = next(system, nodes, kind)?;
            match symbol(system, nodes, n)? {
                Some(pn) if is_made_up(&pn) => {}
                _ => return Ok(true),
            }
            p = next(system, nodes, p)?;
        }
        Ok(false)
    }

    fn cpp_generic_lisp(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        map: u32,
        params: u32,
    ) -> Result<(), Fault> {
        let body = next(system, nodes, params)?;
        let record = skip_loc(system, nodes, body)?;
        let is_class = is_head(system, nodes, record, b"record")?
            || is_head(system, nodes, record, b"declare-record")?;
        let pattern = lookup(system, nodes, map, b":specializes")?;
        if pattern != NO_NODE && !is_head(system, nodes, record, b"record")? {
            return Err(self.uncovered(&[
                b"the function specialisation `",
                name.get(),
                b"` from its LISP generic form (round 7)",
            ]));
        }
        self.classes.generic_pattern = pattern;
        self.classes.generic_count = 0;
        let written =
            self.written_parameters(system, nodes, params)? || (pattern != NO_NODE && is_class);
        if written {
            self.w(system, b"template <")?;
        }
        let codes = self.cpp_template_parameters(system, nodes, params)?;
        if written {
            self.w(system, b">\n")?;
        }
        let clause = lookup(system, nodes, map, b":requires")?;
        if clause != NO_NODE {
            self.classes.generic_active = true;
            let r = match self.w(system, b"requires ") {
                Ok(()) => self.cpp_constraint(system, nodes, clause),
                Err(e) => Err(e),
            };
            self.classes.generic_active = false;
            r?;
            self.w(system, b"\n")?;
        }
        let trailing = lookup(system, nodes, map, b":trailing-requires")?;
        let mut whole = Text::new();
        whole.put(name.get());
        whole.put(b"<");
        whole.put(codes.get());
        whole.put(b">");
        self.classes.generic_class = if is_class {
            Name::from(whole.get()).unwrap_or(*name)
        } else {
            Name::new()
        };
        self.classes.generic_active = true;
        let concept = lookup(system, nodes, map, b":kind")?;
        if concept != NO_NODE
            && symbol(system, nodes, concept)? == Name::from(b":variable")
            && is_head(system, nodes, body, b"the")?
        {
            let t = child(system, nodes, body, 1)?;
            let e = next(system, nodes, t)?;
            self.w(system, b"constexpr ")?;
            let mut d = Text::new();
            d.put(Export::short_of(name).get());
            let mut r = self.declare(system, nodes, t, &d);
            if r.is_ok() {
                r = self.w(system, b" = ");
            }
            if r.is_ok() {
                r = self.expression(system, nodes, e);
            }
            self.classes.generic_active = false;
            self.classes.generic_count = 0;
            r?;
            return self.w(system, b";\n");
        }
        if concept != NO_NODE && symbol(system, nodes, concept)? == Name::from(b":concept") {
            self.w(system, b"concept ")?;
            let short = Export::short_of(name);
            self.w(system, short.get())?;
            self.w(system, b" = ")?;
            let r = self.expression(system, nodes, body);
            self.classes.generic_active = false;
            self.classes.generic_count = 0;
            r?;
            return self.w(system, b";\n");
        }
        let first_reading = self.first;
        let mut result = Ok(());
        self.classes.outside = concept != NO_NODE
            && symbol(system, nodes, concept)? == Name::from(b":member")
            && lookup(system, nodes, map, b":of")? == NO_NODE;
        if !is_class && is_head(system, nodes, record, b"declare")? {
            let mut part = child(system, nodes, record, 2)?;
            let mut is_noexcept = false;
            if is_map(system, nodes, part)? {
                is_noexcept = lookup(system, nodes, part, b":noexcept")? != NO_NODE;
                part = next(system, nodes, part)?;
            }
            let dparams = part;
            let dret = next(system, nodes, dparams)?;
            let mut t = Text::new();
            t.put(Export::short_of(name).get());
            t.put(b"(");
            let fp = first(system, nodes, dparams)?;
            self.parameter_list(system, nodes, fp, &mut t)?;
            t.put(b")");
            if is_noexcept {
                t.put(b" noexcept");
            }
            result = self.declare(system, nodes, dret, &t);
            if result.is_ok() {
                result = self.w(system, b";\n");
            }
            self.first = first_reading;
            self.classes.outside = false;
            self.classes.generic_active = false;
            self.classes.generic_count = 0;
            self.classes.generic_class = Name::new();
            self.classes.generic_pattern = NO_NODE;
            return result;
        }
        let captured = self.capture_start();
        let mut b = next(system, nodes, params)?;
        while b != NO_NODE && result.is_ok() {
            self.first = true;
            result = self.cpp_body_form(system, nodes, b);
            b = next(system, nodes, b)?;
        }
        self.capture_end(captured);
        self.classes.trailing = trailing;
        b = next(system, nodes, params)?;
        while b != NO_NODE && result.is_ok() {
            self.first = false;
            result = self.cpp_body_form(system, nodes, b);
            b = next(system, nodes, b)?;
        }
        self.classes.trailing = NO_NODE;
        self.first = first_reading;
        self.classes.outside = false;
        self.classes.generic_active = false;
        self.classes.generic_count = 0;
        self.classes.generic_class = Name::new();
        self.classes.generic_pattern = NO_NODE;
        result
    }

    fn cpp_body_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        b: u32,
    ) -> Result<(), Fault> {
        let root = match nodes.get(system, 0) {
            Ok(n) => n,
            Err(e) => return Err(crate::typing::source::lisp(e)),
        };
        let mut n = match nodes.get(system, b) {
            Ok(n) => n,
            Err(e) => return Err(crate::typing::source::lisp(e)),
        };
        n.next = NO_NODE;
        if let Err(e) = nodes.set(system, 0, &n) {
            return Err(crate::typing::source::lisp(e));
        }
        let depth = self.depth;
        let r = self.form(system, nodes);
        self.depth = depth;
        if let Err(e) = nodes.set(system, 0, &root) {
            return Err(crate::typing::source::lisp(e));
        }
        r
    }

    fn cpp_generic_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if !self.classes.generic_active {
            return Ok(false);
        }
        if let Some(s) = symbol(system, nodes, index)? {
            if s == self.classes.generic_class && !s.is_empty() {
                let short = Export::short_of(&s);
                self.w(system, short.get())?;
                return Ok(true);
            }
            let mut i = 0;
            while i < self.classes.generic_count {
                if self.classes.generic[i] == s {
                    self.w(system, generic_spelling(&s))?;
                    return Ok(true);
                }
                i += 1;
            }
            return Ok(false);
        }
        if is_head(system, nodes, index, b"member-type")? {
            self.w(system, b"typename ")?;
            self.cpp_dependent_name(system, nodes, index)?;
            return Ok(true);
        }
        if is_head(system, nodes, index, b"instance")? {
            self.cpp_template_id(system, nodes, index, true)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn cpp_dependent_name(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let inner = child(system, nodes, index, 1)?;
        let x = next(system, nodes, inner)?;
        if head(system, nodes, inner)?.is_some() {
            self.cpp_dependent_name(system, nodes, inner)?;
        } else {
            let t = match symbol(system, nodes, inner)? {
                Some(t) => t,
                None => return Err(self.uncovered(&[b"a dependent name without its parameter"])),
            };
            self.w(system, t.get())?;
        }
        let n = match symbol(system, nodes, x)? {
            Some(n) => n,
            None => return Err(self.uncovered(&[b"a dependent name without its member"])),
        };
        self.w(system, b"::")?;
        self.w(system, n.get())
    }

    pub fn cpp_trailing_clause(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<(), Fault> {
        if self.cpp {
            let map = child(system, nodes, 0, 2)?;
            if map != NO_NODE && is_map(system, nodes, map)? {
                let nx = lookup(system, nodes, map, b":noexcept")?;
                if nx != NO_NODE {
                    let is_plain = match symbol(system, nodes, nx)? {
                        Some(s) => s.is(b"true"),
                        None => {
                            let n = crate::typing::source::get(system, nodes, nx)?;
                            n.kind == cap_common::lisp::kind::Kind::Boolean && n.value != 0
                        }
                    };
                    if is_plain {
                        self.w(system, b" noexcept")?;
                    } else {
                        self.w(system, b" noexcept(")?;
                        self.expression(system, nodes, nx)?;
                        self.w(system, b")")?;
                    }
                }
            }
        }
        let clause = self.classes.trailing;
        if clause == NO_NODE || !self.classes.generic_active {
            return Ok(());
        }
        self.classes.trailing = NO_NODE;
        self.w(system, b" requires ")?;
        self.cpp_constraint(system, nodes, clause)
    }

    pub fn cpp_module_header(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<(), Fault> {
        let name = match symbol_at(system, nodes, 0, 1)? {
            Some(n) => n,
            None => return Ok(()),
        };
        let map = child(system, nodes, 0, 2)?;
        if map == NO_NODE || !is_map(system, nodes, map)? {
            return Ok(());
        }
        let exp = lookup(system, nodes, map, b":export-module")?;
        let imp = lookup(system, nodes, map, b":module")?;
        let part = lookup(system, nodes, map, b":partition")?;
        if exp == NO_NODE && imp == NO_NODE {
            return Ok(());
        }
        let target_node = if exp != NO_NODE { exp } else { imp };
        if exp != NO_NODE {
            self.w(system, b"export module ")?;
        } else {
            self.w(system, b"module ")?;
        }
        let use_ns_name = match symbol(system, nodes, target_node)? {
            Some(s) => s.is(b"true"),
            None => {
                let n = crate::typing::source::get(system, nodes, target_node)?;
                n.kind == cap_common::lisp::kind::Kind::Boolean
            }
        };
        if use_ns_name {
            self.w(system, name.get())?;
        } else if let Some(ms) = symbol(system, nodes, target_node)? {
            self.w(system, ms.get())?;
        } else {
            let mut buf = [0u8; 256];
            if let Some(len) = crate::typing::source::bytes(system, nodes, target_node, &mut buf)? {
                self.w(system, &buf[..len])?;
            } else {
                self.w(system, name.get())?;
            }
        }
        if part != NO_NODE
            && let Some(ps) = symbol(system, nodes, part)?
        {
            self.w(system, b":")?;
            let pw = ps.get();
            let start = if !pw.is_empty() && pw[0] == b':' {
                1
            } else {
                0
            };
            self.w(system, &pw[start..])?;
        }
        self.w(system, b";\n")
    }

    fn cpp_constraint(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        e: u32,
    ) -> Result<(), Fault> {
        if is_head(system, nodes, e, b"satisfies")? || is_head(system, nodes, e, b"instance")? {
            return self.expression(system, nodes, e);
        }
        self.w(system, b"(")?;
        self.expression(system, nodes, e)?;
        self.w(system, b")")
    }

    fn cpp_write_qualified(
        &mut self,
        system: &mut System,
        w: &[u8],
        lead: bool,
    ) -> Result<(), Fault> {
        let mut start = 0;
        let mut i = 0;
        while i <= w.len() {
            if i == w.len() || w[i] == b'.' {
                if lead || start > 0 {
                    self.w(system, b"::")?;
                }
                self.w(system, &w[start..i])?;
                start = i + 1;
            }
            i += 1;
        }
        Ok(())
    }

    fn cpp_overload_name(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let c = child(system, nodes, index, 2)?;
        match symbol(system, nodes, c)? {
            Some(s) if !s.get().starts_with(b"cxx/") => {
                self.cpp_write_qualified(system, s.get(), false)
            }
            Some(_) => self.expression(system, nodes, c),
            None => Err(self.uncovered(&[b"an `overload` form without a candidate"])),
        }
    }

    fn cpp_template_id(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        lead: bool,
    ) -> Result<(), Fault> {
        let t = child(system, nodes, index, 1)?;
        self.cpp_template_args(system, nodes, t, lead)
    }

    fn cpp_template_args(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
        lead: bool,
    ) -> Result<(), Fault> {
        let name = match symbol(system, nodes, t)? {
            Some(n) => n,
            None => return Err(self.uncovered(&[b"an instance without its template"])),
        };
        self.cpp_write_qualified(system, name.get(), lead)?;
        self.w(system, b"<")?;
        let mut a = next(system, nodes, t)?;
        let mut k = 0;
        while a != NO_NODE {
            if k > 0 {
                self.w(system, b", ")?;
            }
            if is_head(system, nodes, a, b"the")? {
                let v = child(system, nodes, a, 2)?;
                self.expression(system, nodes, v)?;
            } else {
                let empty = Text::new();
                self.declare(system, nodes, a, &empty)?;
            }
            a = next(system, nodes, a)?;
            k += 1;
        }
        self.w(system, b">")
    }

    fn cpp_requires_expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
    ) -> Result<(), Fault> {
        self.w(system, b"requires(")?;
        let mut p = first(system, nodes, params)?;
        let mut k = 0;
        while p != NO_NODE {
            let t = next(system, nodes, p)?;
            let name = match symbol(system, nodes, p)? {
                Some(n) => n,
                None => return Err(self.uncovered(&[b"a requires-expression's parameter"])),
            };
            if k > 0 {
                self.w(system, b", ")?;
            }
            let mut d = Text::new();
            d.put(name.get());
            self.declare(system, nodes, t, &d)?;
            p = next(system, nodes, t)?;
            if is_map(system, nodes, p)? {
                p = next(system, nodes, p)?;
            }
            k += 1;
        }
        self.w(system, b") {")?;
        let mut r = next(system, nodes, params)?;
        while r != NO_NODE {
            self.w(system, b" ")?;
            let a = child(system, nodes, r, 1)?;
            if is_head(system, nodes, r, b"compound")? {
                self.w(system, b"{ ")?;
                self.expression(system, nodes, a)?;
                self.w(system, b" }")?;
                let c = next(system, nodes, a)?;
                if c != NO_NODE {
                    self.w(system, b" -> ")?;
                    if let Some(n) = symbol(system, nodes, c)? {
                        self.cpp_write_qualified(system, n.get(), false)?;
                    } else {
                        let t = first(system, nodes, c)?;
                        self.cpp_template_args(system, nodes, t, false)?;
                    }
                }
            } else if is_head(system, nodes, r, b"type")? {
                if !is_head(system, nodes, a, b"member-type")? {
                    self.w(system, b"typename ")?;
                }
                let empty = Text::new();
                self.declare(system, nodes, a, &empty)?;
            } else if is_head(system, nodes, r, b"nested")? {
                self.w(system, b"requires ")?;
                self.expression(system, nodes, a)?;
            } else {
                self.expression(system, nodes, r)?;
            }
            self.w(system, b";")?;
            r = next(system, nodes, r)?;
        }
        self.w(system, b" }")
    }

    pub(crate) fn in_generic_body(&self) -> bool {
        self.cpp && self.classes.generic_active
    }

    pub(crate) fn cpp_generic_for(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
    ) -> Result<(), Fault> {
        let cond = next(system, nodes, init)?;
        let step = next(system, nodes, cond)?;
        let body = next(system, nodes, step)?;
        self.w(system, b"for (")?;
        let declared = child(system, nodes, init, 1)?;
        if is_head(system, nodes, init, b"begin")? && declared == NO_NODE {
            self.w(system, b";")?;
        } else if is_head(system, nodes, init, b"begin")?
            && is_head(system, nodes, declared, b"local")?
            && next(system, nodes, declared)? == NO_NODE
        {
            let name = child(system, nodes, declared, 1)?;
            self.cpp_generic_local(system, nodes, name)?;
        } else {
            self.expression(system, nodes, init)?;
            self.w(system, b";")?;
        }
        let parts = [cond, step];
        let mut k = 0;
        while k < 2 {
            self.w(system, b" ")?;
            if !(is_head(system, nodes, parts[k], b"begin")?
                && child(system, nodes, parts[k], 1)? == NO_NODE)
            {
                self.expression(system, nodes, parts[k])?;
            }
            if k == 0 {
                self.w(system, b";")?;
            }
            k += 1;
        }
        self.w(system, b") ")?;
        self.statement(system, nodes, body)
    }

    pub(crate) fn cpp_generic_local(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
    ) -> Result<(), Fault> {
        let n = match symbol(system, nodes, name)? {
            Some(n) => n,
            None => return Err(self.uncovered(&[b"a `local` without a name"])),
        };
        let mut ty = next(system, nodes, name)?;
        if is_map(system, nodes, ty)? {
            ty = next(system, nodes, ty)?;
        }
        let init = next(system, nodes, ty)?;
        let mut decl = Text::new();
        decl.put(self.cname(&n)?.get());
        self.declare(system, nodes, ty, &decl)?;
        if init != NO_NODE {
            self.w(system, b" = ")?;
            self.expression(system, nodes, init)?;
        }
        self.w(system, b";")
    }

    pub(crate) fn cpp_using_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        form: u32,
    ) -> Result<(), Fault> {
        let h = match head(system, nodes, form)? {
            Some(h) => h,
            None => return Err(self.uncovered(&[b"a `using` form without a head"])),
        };
        let a = child(system, nodes, form, 1)?;
        let first_name = match symbol(system, nodes, a)? {
            Some(n) => n,
            None => return Err(self.uncovered(&[b"a `using` form without a name"])),
        };
        let target = if h.is(b"namespace-alias") {
            let b = next(system, nodes, a)?;
            match symbol(system, nodes, b)? {
                Some(n) => n,
                None => return Err(self.uncovered(&[b"a namespace alias without its namespace"])),
            }
        } else {
            first_name
        };
        if h.is(b"using") {
            self.w(system, b"using ")?;
        } else if h.is(b"using-namespace") {
            self.w(system, b"using namespace ")?;
        } else {
            self.w(system, b"namespace ")?;
            self.w(system, first_name.get())?;
            self.w(system, b" = ")?;
        }
        let t = target.get();
        let mut start = 0;
        let mut i = 0;
        while i <= t.len() {
            if i == t.len() || t[i] == b'.' {
                self.w(system, b"::")?;
                self.w(system, &t[start..i])?;
                start = i + 1;
            }
            i += 1;
        }
        self.w(system, b";")
    }

    fn cpp_member_template(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        of: &Name,
    ) -> Result<bool, Fault> {
        let name = match symbol_at(system, nodes, 0, 1)? {
            Some(n) => n,
            None => return Err(self.uncovered(&[b"a template without a name"])),
        };
        let c = match self.classes.class(of) {
            Some(c) => c,
            None => {
                return Err(self.uncovered(&[
                    b"a member template of `",
                    of.get(),
                    b"`, which is not a class here",
                ]));
            }
        };
        let class = &mut self.classes.classes[c];
        if self.first {
            if class.last == name {
                class.repeats += 1;
            } else {
                class.last = name;
                class.repeats = 0;
            }
            return Ok(true);
        }
        let repeat = class.last == name && class.repeats > 0;
        if repeat {
            class.repeats -= 1;
        }
        self.cpp_generic(system, nodes)?;
        if !repeat && self.classes.classes[c].last == name {
            self.cpp_pure(system, c, SLOTS)?;
            self.w(system, b"};\n")?;
        }
        Ok(true)
    }

    fn short_of(name: &Name) -> Name {
        let w = name.get();
        let mut start = 0;
        let mut depth = 0usize;
        let mut i = 0;
        while i < w.len() {
            match w[i] {
                b'<' => depth += 1,
                b'>' if depth > 0 => depth -= 1,
                b'.' if depth == 0 => start = i + 1,
                _ => {}
            }
            i += 1;
        }
        match Name::from(before_angle(&w[start..])) {
            Some(n) => n,
            None => *name,
        }
    }

    fn cpp_class_use(&self, name: &Name) -> Text {
        match self.cpp_item_relative(name.get()) {
            Some(t) => t,
            None => {
                let mut t = Text::new();
                t.put(name.get());
                t
            }
        }
    }

    pub fn cpp_switch(&mut self, system: &mut System, to: &[u8]) -> Result<(), Fault> {
        let open = self.classes.open;
        if open.get() == to {
            return Ok(());
        }
        let (common, end) = cap_common::text::path::common_segments(open.get(), to);
        let close = cap_common::text::path::segments(open.get()) - common;
        let mut k = 0;
        while k < close {
            self.w(system, b"}\n")?;
            k += 1;
        }
        let mut start = if common > 0 { end } else { 0 };
        let mut j = start;
        while start < to.len() && j <= to.len() {
            if j == to.len() || to[j] == b'.' {
                let segment = &to[start..j];
                if segment == b"_GLOBAL__N_1" {
                    self.w(system, b"namespace {\n")?;
                } else {
                    if self.classes.is_inline(&to[..j]) {
                        self.w(system, b"inline ")?;
                    }
                    self.w(system, b"namespace ")?;
                    self.w(system, segment)?;
                    self.w(system, b" {\n")?;
                }
                start = j + 1;
            }
            j += 1;
        }
        self.classes.open = match Name::from(to) {
            Some(n) => n,
            None => return Err(Fault::new(b"R010", b"a namespace name too long")),
        };
        Ok(())
    }

    pub(crate) fn cpp_item_space(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        w: &[u8],
    ) -> Result<Option<Name>, Fault> {
        if w == b"loc" {
            return Ok(None);
        }
        let name = match symbol_at(system, nodes, 0, 1)? {
            Some(n) => n,
            None => return Ok(Some(Name::new())),
        };
        let n = name.get();
        let mut dot = 0;
        let mut dotted = false;
        let mut i = 0;
        while i < n.len() {
            if n[i] == b'.' {
                dot = i;
                dotted = true;
            }
            i += 1;
        }
        let prefix: &[u8] = if dotted { &n[..dot] } else { b"" };
        let tagged =
            n.starts_with(b"struct.") || n.starts_with(b"union.") || n.starts_with(b"enum.");
        let member_class = match Name::from(prefix) {
            Some(p) => self.classes.class(&p).is_some(),
            None => false,
        };
        match w {
            b"loc" | b"ns" => Ok(None),
            b"declare-record" => {
                if is_vtable_record(n) || n.starts_with(crate::cpp::lambdas::LAMBDA) {
                    return Ok(None);
                }
                if !dotted {
                    return Ok(Some(Name::new()));
                }
                if self.is_tag(prefix) {
                    return Ok(None);
                }
                self.classes.add_space(prefix, false)?;
                Ok(Name::from(prefix))
            }
            b"namespace" => {
                let map = child(system, nodes, 0, 2)?;
                let inline_ = map != NO_NODE
                    && is_map(system, nodes, map)?
                    && lookup(system, nodes, map, b":inline")? != NO_NODE;
                self.classes.add_space(n, inline_)?;
                Ok(None)
            }
            b"record" => {
                if is_vtable_record(n) {
                    return Ok(None);
                }
                if tagged || !dotted {
                    return Ok(Some(Name::new()));
                }
                if self.is_tag(prefix) {
                    return Ok(None);
                }
                self.classes.add_space(prefix, false)?;
                Ok(Name::from(prefix))
            }
            b"enum" if dotted && !tagged => {
                if member_class || self.enum_owner(prefix) {
                    return Ok(None);
                }
                self.classes.add_space(prefix, false)?;
                Ok(Name::from(prefix))
            }
            b"defglobal" | b"defconst" if is_vtable(n) => Ok(None),
            b"deftype" if dotted && member_class => Ok(None),
            b"deftype" if dotted && !is_spelling_alias(n) => {
                self.classes.add_space(prefix, false)?;
                Ok(Name::from(prefix))
            }
            b"template" => {
                if member_of(system, nodes)?.is_some() {
                    return Ok(None);
                }
                if !dotted {
                    return Ok(Some(Name::new()));
                }
                let mut prefix = prefix;
                if outside_lisp(system, nodes)? {
                    let mut j = prefix.len();
                    while j > 0 && prefix[j - 1] != b'.' {
                        j -= 1;
                    }
                    prefix = &prefix[..if j > 0 { j - 1 } else { 0 }];
                }
                self.classes.add_space(prefix, false)?;
                Ok(Name::from(prefix))
            }
            b"defn" | b"declare" | b"extern" | b"defglobal" | b"defconst" => {
                let map = child(system, nodes, 0, 2)?;
                if map != NO_NODE && is_map(system, nodes, map)? {
                    let v = lookup(system, nodes, map, b":cpp/name")?;
                    let mut b = [0u8; 256];
                    if v != NO_NODE
                        && let Some(k) = crate::typing::source::bytes(system, nodes, v, &mut b)?
                    {
                        let mut d = 0;
                        let mut j = 0;
                        while j < k {
                            if b[j] == b'.' {
                                d = j;
                            }
                            j += 1;
                        }
                        let space = &b[..d];
                        self.classes.add_space(space, false)?;
                        return Ok(Name::from(space));
                    }
                }
                if is_cxx(&name) && (w == b"defn" || w == b"declare" || w == b"extern") {
                    return Ok(None);
                }
                Ok(Some(Name::new()))
            }
            _ => {
                if dotted && !tagged && self.classes.is_space(prefix) {
                    return Ok(Name::from(prefix));
                }
                Ok(Some(Name::new()))
            }
        }
    }

    pub fn cpp_name(&mut self, name: &Name) -> Result<Option<Name>, Fault> {
        if !self.cpp {
            return Ok(None);
        }
        if !is_cxx(name) {
            return match self.cpp_item_relative(name.get()) {
                Some(t) => match Name::from(t.get()) {
                    Some(n) => Ok(Some(n)),
                    None => Err(Fault::new(b"R010", b"a name too long")),
                },
                None => Ok(None),
            };
        }
        let w = name.get();
        let f = self.function.get();
        if !f.is_empty() && w.len() > f.len() + 1 && w.starts_with(f) && w[f.len()] == b'.' {
            return Ok(None);
        }
        let d = self.demangled(name)?;
        let mut t = d.spelled();
        if (d.kind == FREE || d.kind == INSTANCE) && !d.scope.is_empty() {
            t = self.cpp_relative(d.scope.get(), t.get());
        }
        match Name::from(t.get()) {
            Some(n) => Ok(Some(n)),
            None => Err(Fault::new(b"R010", b"a name too long")),
        }
    }

    pub fn cpp_linkage(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        map: u32,
    ) -> Result<(), Fault> {
        if self.cpp
            && self.classes.generic_active
            && map != NO_NODE
            && lookup(system, nodes, map, b":inline")? != NO_NODE
        {
            self.w(system, b"inline ")?;
        }
        if !self.cpp || is_cxx(name) || self.classes.generic_active {
            return Ok(());
        }
        if map != NO_NODE && lookup(system, nodes, map, b":private")? != NO_NODE {
            return Ok(());
        }
        self.w(system, b"extern \"C\" ")
    }

    fn cpp_parameters(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
        d: &Demangled,
        skip: usize,
        t: &mut Text,
    ) -> Result<(), Fault> {
        self.lease_count = 0;
        self.classes.cast_count = 0;
        self.param_count = 0;
        let mut p = first(system, nodes, params)?;
        let mut i = 0;
        let mut k = 0;
        let mut spelled = NO_NODE;
        while p != NO_NODE {
            let ty = next(system, nodes, p)?;
            let s = match symbol(system, nodes, p)? {
                Some(s) => s,
                None => return Err(self.uncovered(&[b"a parameter without a name"])),
            };
            if self.param_count < 64 {
                self.params[self.param_count] = s;
                self.param_count += 1;
            }
            if is_head(system, nodes, ty, b"lease")? {
                self.cpp_lease(s);
            }
            if i >= skip && d.lisp {
                if spelled == NO_NODE {
                    spelled = p;
                }
            } else if i >= skip {
                if k >= d.param_count {
                    return Err(self.uncovered(&[b"a C++ name with fewer parameters"]));
                }
                if k > 0 {
                    t.put(b", ");
                }
                let cpp = d.param(k);
                let mut pointee = NO_NODE;
                if is_head(system, nodes, ty, b"lease")? {
                    pointee = child(system, nodes, ty, 2)?;
                } else if is_head(system, nodes, ty, b"ptr")? {
                    pointee = child(system, nodes, ty, 1)?;
                }
                if is_head(system, nodes, pointee, b"const")? {
                    pointee = child(system, nodes, pointee, 1)?;
                }
                let through = if pointee == NO_NODE {
                    None
                } else {
                    self.typedef_at(system, nodes, pointee)?
                };
                match (self.typedef_at(system, nodes, ty)?, through) {
                    (Some(n), _) => t.put(self.cpp_class_use(&n).get()),
                    (None, Some(n)) => {
                        let mut j = 0;
                        while j < cpp.len()
                            && (cpp[j].is_ascii_alphanumeric() || cpp[j] == b'_' || cpp[j] == b':')
                        {
                            j += 1;
                        }
                        t.put(self.cpp_class_use(&n).get());
                        t.put(&cpp[j..]);
                    }
                    (None, None) => self.put_generic_words(cpp, t),
                }
                let c = self.cname(&s)?;
                let mut j = 0;
                while j + 3 <= t.length && &t.bytes[j..j + 3] != b"(*)" {
                    j += 1;
                }
                if j + 3 <= t.length {
                    let mut tail = Text::new();
                    tail.put(&t.bytes[j + 2..t.length]);
                    t.length = j + 2;
                    t.put(c.get());
                    t.put(tail.get());
                } else {
                    t.put(b" ");
                    t.put(c.get());
                }
                let map = next(system, nodes, ty)?;
                self.cpp_default_argument(system, nodes, map, t)?;
                if is_head(system, nodes, ty, b"ptr")? {
                    let empty = Text::new();
                    let saved = self.capture_start();
                    let map = next(system, nodes, ty)?;
                    self.pending = self.const_mask(system, nodes, map, b":cpp/const")? & !1;
                    let r = self.declare(system, nodes, ty, &empty);
                    self.pending = 0;
                    let range = self.capture_end(saved);
                    r?;
                    let n = range.1 - range.0;
                    let mut cap = [0u8; 128];
                    let mut same = false;
                    if n <= 128 {
                        cap[..n].copy_from_slice(&self.arena[range.0..range.1]);
                        same = squeezed(&cap[..n], cpp);
                    }
                    self.arena_length = range.0;
                    if !same && n <= 128 && self.classes.cast_count < CASTS {
                        let mut ct = [0u8; 128];
                        let m = if cpp.len() > 128 { 128 } else { cpp.len() };
                        ct[..m].copy_from_slice(&cpp[..m]);
                        self.classes.casts[self.classes.cast_count] = (s, cap, n);
                        self.classes.cpp_types[self.classes.cast_count] = (ct, m);
                        self.classes.cast_count += 1;
                    }
                }
                k += 1;
            }
            let mut after = next(system, nodes, ty)?;
            if is_map(system, nodes, after)? {
                after = next(system, nodes, after)?;
            }
            p = after;
            i += 1;
        }
        if k < d.param_count {
            return Err(self.uncovered(&[b"a C++ name with more parameters"]));
        }
        if spelled != NO_NODE {
            self.parameter_list(system, nodes, spelled, t)?;
        }
        Ok(())
    }

    pub fn cpp_default_argument(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        t: &mut Text,
    ) -> Result<(), Fault> {
        if !self.cpp
            || map == NO_NODE
            || !is_map(system, nodes, map)?
            || !(self.classes.generic_active || self.function.is_empty())
        {
            return Ok(());
        }
        let v = lookup(system, nodes, map, b":cpp/default")?;
        if v == NO_NODE {
            return Ok(());
        }
        let saved = self.capture_start();
        let r = self.expression(system, nodes, v);
        let range = self.capture_end(saved);
        r?;
        t.put(b" = ");
        t.put(&self.arena[range.0..range.1]);
        self.arena_length = range.0;
        Ok(())
    }

    pub fn cpp_signature(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        params: u32,
        result: u32,
    ) -> Result<bool, Fault> {
        if !self.cpp {
            return Ok(false);
        }
        if !is_cxx(name) {
            self.lease_count = 0;
            self.classes.cast_count = 0;
            let mut p = first(system, nodes, params)?;
            while p != NO_NODE {
                let t = next(system, nodes, p)?;
                if is_head(system, nodes, t, b"lease")?
                    && let Some(s) = symbol(system, nodes, p)?
                {
                    self.cpp_lease(s);
                }
                let mut after = next(system, nodes, t)?;
                if is_map(system, nodes, after)? {
                    after = next(system, nodes, after)?;
                }
                p = after;
            }
            return self.cpp_generic_method(system, nodes, name, params, result);
        }
        let d = self.demangled(name)?;
        if d.kind != FREE {
            return Err(self.uncovered(&[b"`", name.get(), b"` outside its class"]));
        }
        let saved = self.param_count;
        let saved_params = self.params;
        let mut t = Text::new();
        t.put(d.name.get());
        t.put(b"(");
        self.cpp_parameters(system, nodes, params, &d, 0, &mut t)?;
        self.param_count = saved;
        self.params = saved_params;
        t.put(b")");
        if t.full {
            return Err(Fault::new(b"R010", b"a signature too long"));
        }
        self.pending = self.result_const(system, nodes, params)?;
        let r = self.declare(system, nodes, result, &t);
        self.pending = 0;
        r?;
        Ok(true)
    }

    fn cpp_generic_method(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        params: u32,
        result: u32,
    ) -> Result<bool, Fault> {
        if !self.in_generic_body() {
            return Ok(false);
        }
        let map = child(system, nodes, 0, 2)?;
        let deducing_this = is_map(system, nodes, map)?
            && lookup(system, nodes, map, b":cpp/deducing-this")? != NO_NODE;
        let this = first(system, nodes, params)?;
        if deducing_this {
            let mut t = Text::new();
            t.put(Export::short_of(name).get());
            t.put(b"(this ");
            self.parameter_list(system, nodes, this, &mut t)?;
            t.put(b")");
            if t.full {
                return Err(Fault::new(b"R010", b"a signature too long"));
            }
            let forward_auto = if is_map(system, nodes, map)? {
                let av = lookup(system, nodes, map, b":cpp/auto")?;
                if av != NO_NODE {
                    let mut ab = [0u8; 32];
                    match symbol(system, nodes, av)? {
                        Some(s) => s.is(b":forward"),
                        None => match crate::typing::source::bytes(system, nodes, av, &mut ab)? {
                            Some(n) => &ab[..n] == b"forward",
                            None => false,
                        },
                    }
                } else {
                    false
                }
            } else {
                false
            };
            self.pending = self.result_const(system, nodes, params)?;
            self.classes.forward_auto = forward_auto;
            let r = self.declare(system, nodes, result, &t);
            self.classes.forward_auto = false;
            self.pending = 0;
            r?;
            return Ok(true);
        }
        if symbol(system, nodes, this)? != Name::from(b"this") {
            return Ok(false);
        }
        let ty = next(system, nodes, this)?;
        let pointee = child(system, nodes, ty, 1)?;
        let constant = is_head(system, nodes, pointee, b"const")?;
        let mut rest = next(system, nodes, ty)?;
        if is_map(system, nodes, rest)? {
            rest = next(system, nodes, rest)?;
        }
        let mut t = Text::new();
        t.put(Export::short_of(name).get());
        t.put(b"(");
        self.parameter_list(system, nodes, rest, &mut t)?;
        t.put(b")");
        if constant {
            t.put(b" const");
        }
        if t.full {
            return Err(Fault::new(b"R010", b"a signature too long"));
        }
        self.pending = self.result_const(system, nodes, params)?;
        let r = self.declare(system, nodes, result, &t);
        self.pending = 0;
        r?;
        Ok(true)
    }

    pub fn const_mask(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        key: &[u8],
    ) -> Result<u32, Fault> {
        let mut mask = 0u32;
        if !self.cpp || map == NO_NODE || !is_map(system, nodes, map)? {
            return Ok(mask);
        }
        let v = lookup(system, nodes, map, key)?;
        self.levels_mask(system, nodes, v, &mut mask)?;
        if key == b":cpp/const" {
            let f = lookup(system, nodes, map, b":cpp/fn-const")?;
            let r = lookup(system, nodes, map, b":cpp/result-const")?;
            self.note_fn_consts(system, nodes, f, r)?;
            let v = lookup(system, nodes, map, b":cpp/auto")?;
            self.classes.forward_auto = match symbol(system, nodes, v)? {
                Some(s) => s.is(b":forward"),
                None => false,
            };
        }
        Ok(mask)
    }

    fn note_fn_consts(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        f: u32,
        r: u32,
    ) -> Result<(), Fault> {
        self.classes.fn_const_count = 0;
        self.classes.fn_result = 0;
        if f != NO_NODE && is_vector(system, nodes, f)? {
            let mut c = first(system, nodes, f)?;
            while c != NO_NODE && self.classes.fn_const_count < self.classes.fn_consts.len() {
                let mut mask = 0;
                self.levels_mask(system, nodes, c, &mut mask)?;
                self.classes.fn_consts[self.classes.fn_const_count] = mask;
                self.classes.fn_const_count += 1;
                c = next(system, nodes, c)?;
            }
        }
        let mut mask = 0;
        self.levels_mask(system, nodes, r, &mut mask)?;
        self.classes.fn_result = mask;
        Ok(())
    }

    pub fn take_fn_consts(&mut self) -> ([u32; 16], u32) {
        let mut masks = [0u32; 16];
        masks[..self.classes.fn_const_count]
            .copy_from_slice(&self.classes.fn_consts[..self.classes.fn_const_count]);
        let result = self.classes.fn_result;
        self.classes.fn_const_count = 0;
        self.classes.fn_result = 0;
        (masks, result)
    }

    pub fn binding_const(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        b: u32,
    ) -> Result<u32, Fault> {
        let mut mask = 0u32;
        if !self.cpp {
            return Ok(mask);
        }
        let mut keys = [NO_NODE; 3];
        let names: [&[u8]; 3] = [b":cpp/const", b":cpp/fn-const", b":cpp/result-const"];
        let mut k = 0;
        while k < keys.len() {
            keys[k] = match cap_common::lisp::shape::binding_key(system, nodes, b, names[k]) {
                Ok(v) => v,
                Err(_) => return Err(Fault::new(b"R010", b"a binding's map unread")),
            };
            k += 1;
        }
        self.levels_mask(system, nodes, keys[0], &mut mask)?;
        self.note_fn_consts(system, nodes, keys[1], keys[2])?;
        Ok(mask)
    }

    pub fn result_const(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
    ) -> Result<u32, Fault> {
        let form = crate::typing::source::get(system, nodes, params)?.parent;
        if form == NO_NODE {
            return Ok(0);
        }
        let map = child(system, nodes, form, 2)?;
        self.const_mask(system, nodes, map, b":cpp/result-const")
    }

    fn levels_mask(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        v: u32,
        mask: &mut u32,
    ) -> Result<(), Fault> {
        if v == NO_NODE || !is_vector(system, nodes, v)? {
            return Ok(());
        }
        let mut c = first(system, nodes, v)?;
        while c != NO_NODE {
            let n = crate::typing::source::get(system, nodes, c)?;
            if n.kind == cap_common::lisp::kind::Kind::Integer && n.value < 32 {
                *mask |= 1 << n.value;
            }
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    pub fn names_member_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
    ) -> Result<bool, Fault> {
        if t == NO_NODE {
            return Ok(false);
        }
        if let Some(s) = symbol(system, nodes, t)? {
            let w = s.get();
            let mut dot = w.len();
            while dot > 0 && w[dot - 1] != b'.' {
                dot -= 1;
            }
            return Ok(dot > 1
                && crate::typing::types::c_tag(&w[..dot - 1]).is_none()
                && self.is_tag(&w[..dot - 1]));
        }
        let mut c = first(system, nodes, t)?;
        while c != NO_NODE {
            if self.names_member_type(system, nodes, c)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    pub fn names_late_instance(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
    ) -> Result<bool, Fault> {
        if t == NO_NODE {
            return Ok(false);
        }
        if let Some(s) = symbol(system, nodes, t)? {
            let w = s.get();
            let mut k = 0;
            while k < w.len() && w[k] != b'<' {
                k += 1;
            }
            let mut i = 0;
            while k < w.len() && i < self.late_count {
                if self.late_templates[i].get() == &w[..k] {
                    return Ok(true);
                }
                i += 1;
            }
            return Ok(false);
        }
        let mut c = first(system, nodes, t)?;
        while c != NO_NODE {
            if self.names_late_instance(system, nodes, c)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    pub(crate) fn cpp_lease(&mut self, s: Name) {
        if self.lease_count < 64 {
            self.leases[self.lease_count] = s;
            self.lease_count += 1;
        }
    }

    fn cpp_is_lease(&self, s: &Name) -> bool {
        let mut i = 0;
        while i < self.lease_count {
            if self.leases[i] == *s {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn cpp_declare(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        declarator: &Text,
    ) -> Result<bool, Fault> {
        if let Some(s) = self.typedef_at(system, nodes, index)? {
            let t = self.cpp_class_use(&s);
            self.w(system, t.get())?;
            if declarator.length > 0 {
                self.w(system, b" ")?;
                self.w(system, declarator.get())?;
            }
            return Ok(true);
        }
        if !self.cpp {
            return Ok(false);
        }
        if self.classes.generic_active
            && let Some(s) = symbol(system, nodes, index)?
            && let Some(c) = parse_type_name(s.get())
        {
            self.w(system, c)?;
            if declarator.length > 0 {
                self.w(system, b" ")?;
                self.w(system, declarator.get())?;
            }
            return Ok(true);
        }
        if self.classes.generic_active && is_head(system, nodes, index, b"expand")? {
            let mut d = Text::new();
            d.put(b"...");
            d.put(declarator.get());
            let inner = child(system, nodes, index, 1)?;
            self.declare(system, nodes, inner, &d)?;
            return Ok(true);
        }
        if self.cpp_generic_type(system, nodes, index)? {
            if declarator.length > 0 {
                self.w(system, b" ")?;
                self.w(system, declarator.get())?;
            }
            return Ok(true);
        }
        if let Some(s) = symbol(system, nodes, index)?
            && s.get().starts_with(crate::cpp::lambdas::LAMBDA)
        {
            self.w(system, b"auto")?;
            if declarator.length > 0 {
                self.w(system, b" ")?;
                self.w(system, declarator.get())?;
            }
            return Ok(true);
        }
        if let Some(s) = symbol(system, nodes, index)?
            && self.classes.class(&s).is_some()
        {
            let c = self.cpp_class_use(&s);
            self.w(system, c.get())?;
            if declarator.length > 0 {
                self.w(system, b" ")?;
                self.w(system, declarator.get())?;
            }
            return Ok(true);
        }
        if is_head(system, nodes, index, b"const")? {
            let inner = child(system, nodes, index, 1)?;
            let mut d = Text::new();
            d.put(b"const");
            if declarator.length > 0 {
                d.put(b" ");
                d.put(declarator.get());
            }
            self.declare(system, nodes, inner, &d)?;
            return Ok(true);
        }
        if is_head(system, nodes, index, b"typeof")? {
            let e = child(system, nodes, index, 1)?;
            self.w(system, b"decltype(")?;
            self.expression(system, nodes, e)?;
            self.w(system, b")")?;
            if declarator.length > 0 {
                self.w(system, b" ")?;
                self.w(system, declarator.get())?;
            }
            return Ok(true);
        }
        if is_head(system, nodes, index, b"own")? {
            let inner = child(system, nodes, index, 1)?;
            self.w(system, b"std::unique_ptr<")?;
            let empty = Text::new();
            self.declare(system, nodes, inner, &empty)?;
            self.w(system, b">")?;
            if declarator.length > 0 {
                self.w(system, b" ")?;
                self.w(system, declarator.get())?;
            }
            return Ok(true);
        }
        if is_head(system, nodes, index, b"rref")? {
            let inner = child(system, nodes, index, 1)?;
            let mut d = Text::new();
            d.put(b"&& ");
            d.put(declarator.get());
            self.declare(system, nodes, inner, &d)?;
            return Ok(true);
        }
        if is_head(system, nodes, index, b"member-ptr")? {
            let cls = child(system, nodes, index, 1)?;
            let inner = next(system, nodes, cls)?;
            let mut d = Text::new();
            if let Some(cs) = symbol(system, nodes, cls)? {
                let cu = self.cpp_class_use(&cs);
                d.put(cu.get());
            }
            d.put(b"::*");
            d.put(declarator.get());
            self.declare(system, nodes, inner, &d)?;
            return Ok(true);
        }
        if is_head(system, nodes, index, b"member-fn-ptr")? {
            let cls = child(system, nodes, index, 1)?;
            let params = next(system, nodes, cls)?;
            let ret = next(system, nodes, params)?;
            let mut d = Text::new();
            d.put(b"(");
            if let Some(cs) = symbol(system, nodes, cls)? {
                let cu = self.cpp_class_use(&cs);
                d.put(cu.get());
            }
            d.put(b"::*");
            d.put(declarator.get());
            d.put(b")(");
            let mut p = first(system, nodes, params)?;
            let mut pi = 0;
            while p != NO_NODE {
                if pi > 0 {
                    d.put(b", ");
                }
                let saved = self.capture_start();
                let empty = Text::new();
                let r = self.declare(system, nodes, p, &empty);
                let piece = self.capture_end(saved);
                r?;
                d.put(&self.arena[piece.0..piece.1]);
                self.arena_length = piece.0;
                p = next(system, nodes, p)?;
                pi += 1;
            }
            d.put(b")");
            self.declare(system, nodes, ret, &d)?;
            return Ok(true);
        }
        if is_head(system, nodes, index, b"coro-handle")? {
            let prom = child(system, nodes, index, 1)?;
            self.w(system, b"std::coroutine_handle<")?;
            if prom != NO_NODE {
                let is_void = match symbol(system, nodes, prom)? {
                    Some(s) => s.is(b"unit") || s.is(b"void") || s.is(b"opaque"),
                    None => false,
                };
                if !is_void {
                    let empty = Text::new();
                    self.declare(system, nodes, prom, &empty)?;
                }
            }
            self.w(system, b">")?;
            if declarator.length > 0 {
                self.w(system, b" ")?;
                self.w(system, declarator.get())?;
            }
            return Ok(true);
        }
        if !is_head(system, nodes, index, b"lease")? {
            return Ok(false);
        }
        let mode = child(system, nodes, index, 1)?;
        let inner = next(system, nodes, mode)?;
        let mut d = Text::new();
        let forward = self.classes.forward_auto;
        self.classes.forward_auto = false;
        d.put(if symbol(system, nodes, mode)? == Name::from(b"read") {
            b"const& "
        } else if forward {
            b"&& "
        } else {
            b"& "
        });
        d.put(declarator.get());
        if let Some(s) = Name::from(declarator.get())
            && !declarator.get().is_empty()
        {
            self.cpp_lease(s);
        }
        self.declare(system, nodes, inner, &d)?;
        Ok(true)
    }

    pub fn cpp_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        w: &[u8],
    ) -> Result<bool, Fault> {
        if !self.cpp {
            return Ok(false);
        }
        self.cpp_note_result(system, nodes, w)?;
        if self.cpp_instance_form(system, nodes, w)? {
            return Ok(true);
        }
        if crate::typing::cpp::is_using(w) {
            if self.first != self.after_function {
                let mut space = Name::new();
                let mut c = child(system, nodes, 0, 1)?;
                while c != NO_NODE {
                    if is_map(system, nodes, c)? {
                        let v = lookup(system, nodes, c, b":in")?;
                        if let Some(n) = symbol(system, nodes, v)? {
                            space = n;
                        }
                    }
                    c = next(system, nodes, c)?;
                }
                self.cpp_switch(system, space.get())?;
                self.cpp_using_form(system, nodes, 0)?;
                self.w(system, b"\n")?;
            }
            return Ok(true);
        }
        if let Some(space) = self.cpp_item_space(system, nodes, w)?
            && !self.classes.generic_active
        {
            self.cpp_switch(system, space.get())?;
        }
        if w == b"deftype" && self.cpp_typedef(system, nodes)? {
            return Ok(true);
        }
        if w == b"template" {
            if let Some(of) = member_of(system, nodes)? {
                return self.cpp_member_template(system, nodes, &of);
            }
            if self.first
                && self.after_function
                && self.late_count < self.late_templates.len()
                && let Some(n) = symbol_at(system, nodes, 0, 1)?
            {
                self.late_templates[self.late_count] = n;
                self.late_count += 1;
            }
            if self.first != self.after_function {
                self.cpp_generic(system, nodes)?;
            }
            return Ok(true);
        }
        if w == b"import" || w == b"reexport" {
            if self.first {
                let mod_node = child(system, nodes, 0, 1)?;
                if let Some(ms) = symbol(system, nodes, mod_node)? {
                    if w == b"reexport" {
                        self.w(system, b"export import ")?;
                    } else {
                        self.w(system, b"import ")?;
                    }
                    self.w(system, ms.get())?;
                    self.w(system, b";\n")?;
                }
            }
            return Ok(true);
        }
        if w == b"rtti-info" || w == b"vtable" {
            if self.first && w == b"rtti-info" {
                let name_node = child(system, nodes, 0, 1)?;
                self.w(system, b"/* rtti-info ")?;
                if let Some(ns) = symbol(system, nodes, name_node)? {
                    self.w(system, ns.get())?;
                }
                self.w(system, b" */\n")?;
            }
            return Ok(true);
        }
        if w == b"concept" {
            if self.first != self.after_function {
                let cname = match symbol_at(system, nodes, 0, 1)? {
                    Some(n) => n,
                    None => return Err(self.uncovered(&[b"a `concept` without a name"])),
                };
                let params = child(system, nodes, 0, 2)?;
                let constraint = next(system, nodes, params)?;
                self.w(system, b"template<")?;
                self.cpp_template_parameters(system, nodes, params)?;
                self.w(system, b"> concept ")?;
                self.w(system, Export::short_of(&cname).get())?;
                self.w(system, b" = ")?;
                self.classes.generic_active = true;
                let r = self.expression(system, nodes, constraint);
                self.classes.generic_active = false;
                r?;
                self.w(system, b";\n")?;
            }
            return Ok(true);
        }
        if crate::typing::cpp::is_marker(w) {
            return Ok(true);
        }
        let name = match symbol_at(system, nodes, 0, 1)? {
            Some(n) => n,
            None => return Ok(false),
        };
        match w {
            b"declare-record" => {
                if is_vtable_record(name.get())
                    || name.is(b"std.type_info")
                    || std_stub_header(name.get()).is_some()
                    || name.get().starts_with(crate::cpp::lambdas::LAMBDA)
                {
                    return Ok(true);
                }
                let (pfx, dotted) = split_dot(name.get());
                if dotted && self.is_tag(pfx) {
                    return Ok(true);
                }
                if self.first && !self.in_generic_body() {
                    self.w(system, b"struct ")?;
                    self.w(system, Export::short_of(&name).get())?;
                    self.w(system, b";\n")?;
                    self.classes.forward = name;
                }
                Ok(true)
            }
            b"record" => {
                if is_vtable_record(name.get()) {
                    return Ok(true);
                }
                if name.is(b"std.type_info") {
                    if !self.first {
                        self.w(
                            system,
                            b"#if !__has_include(<typeinfo>)\nstruct type_info {};\n#endif\n",
                        )?;
                    }
                    return Ok(true);
                }
                if name.get().starts_with(crate::cpp::lambdas::LAMBDA) {
                    if self.first {
                        self.cpp_closure_record(system, nodes, &name)?;
                    }
                    return Ok(true);
                }
                self.cpp_class(system, nodes, &name)?;
                Ok(true)
            }
            b"defglobal" | b"defconst" => {
                if !is_vtable(name.get()) {
                    return Ok(false);
                }
                if self.first {
                    self.cpp_vtable(system, nodes, &name)?;
                }
                Ok(true)
            }
            b"declare" | b"extern" => {
                if is_allocator(&name)
                    || name.get().starts_with(b"cxx/_ZTh")
                    || name.get().starts_with(b"cxx/_ZTv")
                {
                    return Ok(true);
                }
                let d = match self.member_named(system, nodes, &name)? {
                    Some(d) => d,
                    None => return Ok(false),
                };
                if w == b"declare"
                    && self.first
                    && self.classes.generic_active
                    && !self.classes.generic_class.is_empty()
                    && (d.kind == METHOD || d.kind == CONSTRUCTOR || d.kind == DESTRUCTOR)
                {
                    self.cpp_member_declaration(system, nodes, &name, &d, true)?;
                }
                Ok(d.kind != FREE)
            }
            b"defn" => {
                if name.get().starts_with(b"cxx/_ZTh") || name.get().starts_with(b"cxx/_ZTv") {
                    return Ok(true);
                }
                if self.classes.outside && !is_cxx(&name) {
                    if !self.first {
                        let d = self.dotted_member(system, nodes, &name)?;
                        self.cpp_outside_member(system, nodes, &name, &d)?;
                    }
                    return Ok(true);
                }
                let d = match self.member_named(system, nodes, &name)? {
                    Some(d) => d,
                    None => {
                        self.freeze_classes();
                        return Ok(false);
                    }
                };
                if let Some(closure) = d.closure() {
                    if self.first && d.name.is(b"operator()") {
                        self.cpp_lambda_body(system, nodes, &name, &d, &closure)?;
                    }
                    return Ok(true);
                }
                match d.kind {
                    FREE => {
                        self.freeze_classes();
                        Ok(false)
                    }
                    DELETING => Ok(true),
                    INSTANCE if self.classes.class(&d.scope).is_some() => Ok(true),
                    INSTANCE => {
                        if self.first {
                            self.cpp_template(system, nodes, &name, &d)?;
                        }
                        Ok(true)
                    }
                    _ if self.classes.outside => {
                        if !self.first {
                            self.cpp_outside_member(system, nodes, &name, &d)?;
                        }
                        Ok(true)
                    }
                    _ => {
                        if self.first {
                            self.cpp_member_declaration(system, nodes, &name, &d, false)?;
                        } else {
                            self.cpp_member(system, nodes, &name, &d)?;
                        }
                        Ok(true)
                    }
                }
            }
            _ => Ok(false),
        }
    }

    fn cpp_note_result(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        w: &[u8],
    ) -> Result<(), Fault> {
        if !self.first || !(w == b"defn" || w == b"declare" || w == b"extern") {
            return Ok(());
        }
        let name = match symbol_at(system, nodes, 0, 1)? {
            Some(n) if is_cxx(&n) => n,
            _ => return Ok(()),
        };
        let (_, result, _) = self.defun_parts(system, nodes)?;
        if !is_head(system, nodes, result, b"lease")? || self.classes.lease_result(&name) {
            return Ok(());
        }
        if self.classes.lease_result_count == LEASE_RESULTS {
            return Err(Fault::new(
                b"R010",
                b"more than 256 functions returning a reference",
            ));
        }
        self.classes.lease_results[self.classes.lease_result_count] = name;
        self.classes.lease_result_count += 1;
        Ok(())
    }

    fn cpp_reads_lease(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        call: u32,
    ) -> Result<bool, Fault> {
        Ok(match head(system, nodes, call)? {
            Some(h) => is_cxx(&h) && self.classes.lease_result(&h),
            None => false,
        })
    }

    fn cpp_class(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
    ) -> Result<(), Fault> {
        let mut part = child(system, nodes, 0, 2)?;
        let mut base = Name::new();
        let mut bases = NO_NODE;
        let mut virtual_bases = NO_NODE;
        let mut friends = NO_NODE;
        if is_map(system, nodes, part)? {
            let b = lookup(system, nodes, part, b":base")?;
            if let Some(s) = symbol(system, nodes, b)? {
                base = s;
            }
            bases = lookup(system, nodes, part, b":bases")?;
            virtual_bases = lookup(system, nodes, part, b":virtual-bases")?;
            friends = lookup(system, nodes, part, b":friends")?;
            part = next(system, nodes, part)?;
        }
        if !self.in_generic_body() {
            self.after_function = true;
        }
        if self.first {
            if self.classes.class_count == CLASSES {
                return Err(Fault::new(b"R010", b"more than 64 classes"));
            }
            let (pfx, dotted) = split_dot(name.get());
            let enclosing = if dotted && self.is_tag(pfx) {
                Name::from(pfx).unwrap_or(Name::new())
            } else {
                Name::new()
            };
            self.classes.classes[self.classes.class_count] = Class {
                name: *name,
                base,
                next_slot: 0,
                last: Name::new(),
                repeats: 0,
                frozen: false,
                enclosing,
                nested_start: 0,
                nested_length: 0,
                nested_saved: (0, false),
                nested_capturing: false,
            };
            self.classes.class_count += 1;
            if self.classes.forward == *name || !enclosing.is_empty() {
                return Ok(());
            }
            if let Some(hdr) = std_stub_header(name.get()) {
                self.w(system, b"#if !__has_include(")?;
                self.w(system, hdr)?;
                self.w(system, b")\n")?;
                self.w(system, b"struct ")?;
                let short = Export::short_of(name);
                self.w(system, short.get())?;
                self.w(system, b";\n#endif\n")?;
                return Ok(());
            }
            self.w(system, b"struct ")?;
            let short = Export::short_of(name);
            self.w(system, short.get())?;
            return self.w(system, b";\n");
        }
        let c = match self.classes.class(name) {
            Some(c) => c,
            None => return Err(self.uncovered(&[b"class `", name.get(), b"`"])),
        };
        if !self.classes.classes[c].enclosing.is_empty() {
            let cap = self.capture_start();
            self.classes.classes[c].nested_saved = cap;
            self.classes.classes[c].nested_capturing = true;
        }
        if let Some(hdr) = std_stub_header(name.get()) {
            self.w(system, b"#if !__has_include(")?;
            self.w(system, hdr)?;
            self.w(system, b")\n")?;
        }
        self.w(system, b"struct ")?;
        let short = Export::short_of(name);
        self.w(system, short.get())?;
        let pattern = self.classes.generic_pattern;
        if self.classes.generic_active && pattern != NO_NODE {
            self.cpp_pattern(system, nodes, pattern)?;
        }
        if bases != NO_NODE && is_vector(system, nodes, bases)? {
            let mut b_item = first(system, nodes, bases)?;
            let mut bi = 0;
            while b_item != NO_NODE {
                self.w(system, if bi == 0 { b" : " } else { b", " })?;
                if let Some(bs) = symbol(system, nodes, b_item)? {
                    if vec_contains_symbol(system, nodes, virtual_bases, &bs)? {
                        self.w(system, b"virtual ")?;
                    }
                    self.w(system, b"public ")?;
                    let bu = self.cpp_class_use(&bs);
                    self.w(system, bu.get())?;
                } else if is_map(system, nodes, b_item)? {
                    let virt = lookup(system, nodes, b_item, b":virtual")? != NO_NODE;
                    let acc = lookup(system, nodes, b_item, b":access")?;
                    let bt = lookup(system, nodes, b_item, b":type")?;
                    if virt {
                        self.w(system, b"virtual ")?;
                    }
                    self.cpp_write_access(system, nodes, acc)?;
                    if let Some(bs) = symbol(system, nodes, bt)? {
                        let bu = self.cpp_class_use(&bs);
                        self.w(system, bu.get())?;
                    }
                } else {
                    let b0 = first(system, nodes, b_item)?;
                    let bm = next(system, nodes, b0)?;
                    let virt = bm != NO_NODE
                        && is_map(system, nodes, bm)?
                        && lookup(system, nodes, bm, b":virtual")? != NO_NODE;
                    let acc = if bm != NO_NODE && is_map(system, nodes, bm)? {
                        lookup(system, nodes, bm, b":access")?
                    } else {
                        NO_NODE
                    };
                    if virt {
                        self.w(system, b"virtual ")?;
                    }
                    self.cpp_write_access(system, nodes, acc)?;
                    if let Some(bs) = symbol(system, nodes, b0)? {
                        let bu = self.cpp_class_use(&bs);
                        self.w(system, bu.get())?;
                    }
                }
                b_item = next(system, nodes, b_item)?;
                bi += 1;
            }
        } else if !base.is_empty() {
            self.w(system, b" : ")?;
            if vec_contains_symbol(system, nodes, virtual_bases, &base)? {
                self.w(system, b"virtual ")?;
            }
            let b = self.cpp_class_use(&base);
            self.w(system, b.get())?;
        }
        self.w(system, b" {\n")?;
        let mut ni = 0;
        while ni < self.classes.class_count {
            let nc = self.classes.classes[ni];
            if nc.enclosing == *name && nc.nested_length > 0 {
                self.arena_write(system, nc.nested_start, nc.nested_length)?;
            }
            ni += 1;
        }
        if friends != NO_NODE && is_vector(system, nodes, friends)? {
            let mut fr = first(system, nodes, friends)?;
            while fr != NO_NODE {
                if let Some(fs) = symbol(system, nodes, fr)? {
                    self.w(system, b"friend ")?;
                    if self.classes.class(&fs).is_some() {
                        self.w(system, b"struct ")?;
                    }
                    let fu = self.cpp_class_use(&fs);
                    self.w(system, fu.get())?;
                    self.w(system, b";\n")?;
                }
                fr = next(system, nodes, fr)?;
            }
        }
        self.classes.classes[c].base = base;
        self.classes.classes[c].next_slot = 0;
        let mut k = 0;
        while k < self.classes.member_typedef_count {
            let (owner, start, length) = self.classes.member_typedefs[k];
            if owner == c {
                self.arena_write(system, start, length)?;
                self.w(system, b";\n")?;
            }
            k += 1;
        }
        let mut k = 0;
        while k < self.classes.member_enumerator_count {
            let (owner, ordinal, start, length) = self.classes.member_enumerators[k];
            if owner == *name
                && (!owner.get().ends_with(b"<>") || ordinal == self.classes.template_ordinal)
            {
                self.arena_write(system, start, length)?;
                self.w(system, b";\n")?;
            }
            k += 1;
        }
        self.classes.writing = *name;
        let fields = self.cpp_fields(system, nodes, part);
        self.classes.writing = Name::new();
        fields?;
        let mut k = 0;
        while k < self.classes.method_count {
            let m = self.classes.methods[k];
            if m.class == c && m.inline_length > 0 {
                self.arena_write(system, m.inline_start, m.inline_length)?;
            } else if m.class == c && (m.declared || m.outside_length > 0) {
                let mut j = 0;
                while m.outside_length > 0
                    && j < self.classes.slot_count
                    && !(self.classes.slots[j].class == c && self.classes.slots[j].entry == m.name)
                {
                    j += 1;
                }
                if m.outside_length > 0 && j < self.classes.slot_count {
                    self.w(system, b"virtual ")?;
                }
                self.arena_write(system, m.start, m.length)?;
                self.w(system, b";\n")?;
            }
            k += 1;
        }
        if self.classes.classes[c].last.is_empty() {
            self.cpp_pure(system, c, SLOTS)?;
            self.w(system, b"};\n")?;
            if std_stub_header(name.get()).is_some() {
                self.w(system, b"#endif\n")?;
            }
            if self.classes.classes[c].nested_capturing {
                let saved = self.classes.classes[c].nested_saved;
                let range = self.capture_end(saved);
                self.classes.classes[c].nested_start = range.0;
                self.classes.classes[c].nested_length = range.1 - range.0;
                self.classes.classes[c].nested_capturing = false;
            }
        }
        Ok(())
    }

    fn cpp_fields(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        part: u32,
    ) -> Result<(), Fault> {
        let mut f = first(system, nodes, part)?;
        while f != NO_NODE {
            let t = next(system, nodes, f)?;
            if let Some(s) = symbol(system, nodes, f)?
                && !is_base_field(&s)
                && !s.is(b"__vptr")
            {
                let mut d = Text::new();
                let n = self.cname(&s)?;
                d.put(n.get());
                let map = next(system, nodes, t)?;
                self.pending = self.const_mask(system, nodes, map, b":cpp/const")?;
                let r = self.declare(system, nodes, t, &d);
                self.pending = 0;
                r?;
                if is_map(system, nodes, map)? {
                    let dv = lookup(system, nodes, map, b":cpp/default")?;
                    if dv != NO_NODE {
                        self.w(system, b" = ")?;
                        self.expression(system, nodes, dv)?;
                    }
                }
                self.w(system, b";\n")?;
            }
            f = next(system, nodes, t)?;
            if is_map(system, nodes, f)? {
                f = next(system, nodes, f)?;
            }
        }
        Ok(())
    }

    fn cpp_pure(&mut self, system: &mut System, c: usize, upto: usize) -> Result<(), Fault> {
        let base = self.classes.classes[c].base;
        let based = self.classes.class(&base);
        while self.classes.classes[c].next_slot < upto
            && self.classes.classes[c].next_slot < self.classes.slot_count
        {
            let s = self.classes.slots[self.classes.classes[c].next_slot];
            self.classes.classes[c].next_slot += 1;
            if s.class != c || !s.entry.is_empty() {
                continue;
            }
            if let Some(b) = based
                && self.classes.has_slot(b, &s.slot)
            {
                continue;
            }
            let mut m = 0;
            while m < self.classes.method_count && self.classes.methods[m].member != s.slot {
                m += 1;
            }
            if m == self.classes.method_count {
                return Err(self.uncovered(&[
                    b"the pure virtual `",
                    s.slot.get(),
                    b"`, which nothing defines",
                ]));
            }
            let k = self.classes.methods[m];
            self.w(system, b"virtual ")?;
            self.arena_write(system, k.start, k.length)?;
            self.w(system, b" = 0;\n")?;
        }
        Ok(())
    }

    fn enum_owner(&self, owner: &[u8]) -> bool {
        let mut angle = false;
        let mut i = 0;
        while i < owner.len() {
            angle = angle || owner[i] == b'<';
            i += 1;
        }
        !owner.is_empty() && (angle || self.is_tag(owner))
    }

    pub(crate) fn cpp_member_enum(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<bool, Fault> {
        let name = crate::export::export::name_at(system, nodes, 0, 1)?;
        let w = name.get();
        if w.starts_with(b"enum.") {
            return Ok(false);
        }
        let mut dot = w.len();
        while dot > 0 && w[dot - 1] != b'.' {
            dot -= 1;
        }
        let owner = if dot > 1 { &w[..dot - 1] } else { b"" as &[u8] };
        if owner.is_empty() {
            return Ok(false);
        }
        if !self.scanning {
            return Ok(self.enum_owner(owner));
        }
        if self.classes.member_enumerator_count == MEMBER_ENUMERATORS {
            return Err(Fault::new(
                b"R010",
                b"more than 1024 enumerators of classes and namespaces",
            ));
        }
        let saved = self.capture_start();
        let r = self.enumeration(system, nodes, false);
        let range = self.capture_end(saved);
        r?;
        let owner = match Name::from(owner) {
            Some(n) => n,
            None => return Err(Fault::new(b"R010", b"a name too long")),
        };
        let k = self.classes.member_enumerator_count;
        let ordinal = self.classes.template_ordinal + 1;
        self.classes.member_enumerators[k] = (owner, ordinal, range.0, range.1 - range.0);
        self.classes.member_enumerator_count += 1;
        Ok(true)
    }

    pub(crate) fn cpp_enumerator(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        t: u32,
        v: u32,
    ) -> Result<bool, Fault> {
        match symbol(system, nodes, t)? {
            Some(s) if s.is(b"i32") => {}
            _ => return Ok(false),
        }
        if head(system, nodes, v)?.is_some() {
            return Ok(false);
        }
        let w = name.get();
        let mut dot = w.len();
        while dot > 0 && w[dot - 1] != b'.' {
            dot -= 1;
        }
        let owner = if dot > 1 { &w[..dot - 1] } else { b"" as &[u8] };
        let class = self.enum_owner(owner);
        if (self.scanning && owner.is_empty()) || (!self.scanning && class) {
            return Ok(true);
        }
        if self.scanning {
            if self.classes.member_enumerator_count == MEMBER_ENUMERATORS {
                return Err(Fault::new(
                    b"R010",
                    b"more than 1024 enumerators of classes and namespaces",
                ));
            }
            let saved = self.capture_start();
            let r = self.cpp_enum_text(system, nodes, &w[dot..], v);
            let range = self.capture_end(saved);
            r?;
            let k = self.classes.member_enumerator_count;
            let owner = match Name::from(owner) {
                Some(n) => n,
                None => return Err(Fault::new(b"R010", b"a name too long")),
            };
            let ordinal = self.classes.template_ordinal + 1;
            self.classes.member_enumerators[k] = (owner, ordinal, range.0, range.1 - range.0);
            self.classes.member_enumerator_count += 1;
            return Ok(true);
        }
        self.cpp_switch(system, owner)?;
        self.cpp_enum_text(system, nodes, &w[dot..], v)?;
        self.w(system, b";\n")?;
        Ok(true)
    }

    fn cpp_enum_text(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &[u8],
        v: u32,
    ) -> Result<(), Fault> {
        self.w(system, b"enum { ")?;
        self.w(system, name)?;
        self.w(system, b" = ")?;
        self.expression(system, nodes, v)?;
        self.w(system, b" }")
    }

    fn arena_write(
        &mut self,
        system: &mut System,
        start: usize,
        length: usize,
    ) -> Result<(), Fault> {
        let mut copy = [0u8; 1024];
        let mut off = 0usize;
        while off < length {
            let n = if length - off > 1024 {
                1024
            } else {
                length - off
            };
            copy[..n].copy_from_slice(&self.arena[start + off..start + off + n]);
            self.w(system, &copy[..n])?;
            off += n;
        }
        Ok(())
    }

    fn cpp_vtable(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
    ) -> Result<(), Fault> {
        let _ = name;
        let ty = child(system, nodes, 0, 2)?;
        let record = match symbol(system, nodes, ty)? {
            Some(n) => n,
            None => return Ok(()),
        };
        let r = record.get();
        let object: &[u8] = b"vtable-object.";
        if r.len() <= object.len() || &r[..object.len()] != object {
            return Ok(());
        }
        let class = match Name::from(&r[object.len()..]) {
            Some(n) => n,
            None => return Ok(()),
        };
        let c = match self.classes.class(&class) {
            Some(c) => c,
            None => return Ok(()),
        };
        let make = next(system, nodes, ty)?;
        let header = child(system, nodes, make, 2)?;
        if !is_map(system, nodes, header)? {
            return Ok(());
        }
        let slots = lookup(system, nodes, header, b":__slots")?;
        if slots == NO_NODE {
            return Ok(());
        }
        let map = child(system, nodes, slots, 2)?;
        if !is_map(system, nodes, map)? {
            return Ok(());
        }
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let item = next(system, nodes, k)?;
            let key = symbol(system, nodes, k)?;
            let mut v = item;
            while is_head(system, nodes, v, b"cast")? {
                v = child(system, nodes, v, 2)?;
            }
            let mut entry = match symbol(system, nodes, v)? {
                Some(s) => s,
                None => Name::new(),
            };
            if entry.is(b"nil") {
                entry = Name::new();
            }
            if let Some(key) = key
                && key.get().len() > 1
                && key.get() != b":__deleting"
                && self.classes.slot_count < SLOTS
            {
                let slot = match Name::from(&key.get()[1..]) {
                    Some(n) => n,
                    None => Name::new(),
                };
                self.classes.slots[self.classes.slot_count] = Slot {
                    class: c,
                    slot,
                    entry,
                };
                self.classes.slot_count += 1;
            }
            k = next(system, nodes, item)?;
        }
        Ok(())
    }

    fn defun_parts(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<(u32, u32, u32), Fault> {
        let mut part = child(system, nodes, 0, 2)?;
        if is_map(system, nodes, part)? {
            part = next(system, nodes, part)?;
        }
        let result = next(system, nodes, part)?;
        let body = next(system, nodes, result)?;
        Ok((part, result, body))
    }

    fn cpp_member_declaration(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        d: &Demangled,
        declared: bool,
    ) -> Result<(), Fault> {
        let (params, result, body) = self.defun_parts(system, nodes)?;
        let c = match self.classes.class(&d.class) {
            Some(c) => c,
            None => {
                return Err(self.uncovered(&[
                    b"a member of `",
                    d.class.get(),
                    b"`, which is not a class here",
                ]));
            }
        };
        let mut user = d.kind == METHOD && !declared;
        let map = child(system, nodes, 0, 2)?;
        let made =
            is_map(system, nodes, map)? && lookup(system, nodes, map, b":cpp/made")? != NO_NODE;
        if made {
            user = false;
        }
        if d.kind == DESTRUCTOR
            && !made
            && !declared
            && is_map(system, nodes, map)?
            && lookup(system, nodes, map, b":cpp/in-class")? != NO_NODE
        {
            user = true;
        }
        let mut b = body;
        while b != NO_NODE && !user && !made && !declared {
            if is_head(system, nodes, b, b"unsafe")? {
                let mut u = self.unsafe_body(system, nodes, b)?;
                while u != NO_NODE && !user {
                    user = is_head(system, nodes, u, b"begin")?;
                    u = next(system, nodes, u)?;
                }
            } else {
                user = is_head(system, nodes, b, b"begin")?;
            }
            b = next(system, nodes, b)?;
        }
        let map_is_map = is_map(system, nodes, map)?;
        let is_explicit = map_is_map && lookup(system, nodes, map, b":explicit")? != NO_NODE;
        let is_noexcept = map_is_map && lookup(system, nodes, map, b":noexcept")? != NO_NODE;
        let is_deducing =
            map_is_map && lookup(system, nodes, map, b":cpp/deducing-this")? != NO_NODE;
        let first_p = first(system, nodes, params)?;
        let is_static = d.kind == METHOD
            && !is_deducing
            && symbol(system, nodes, first_p)? != Name::from(b"this");
        let is_conv = d.kind == METHOD && d.name.get().starts_with(b"operator ");
        let skip = if is_static || is_deducing { 0 } else { 1 };
        let mut t = Text::new();
        if d.kind == DESTRUCTOR {
            t.put(b"~");
        }
        t.put(before_angle(d.name.get()));
        t.put(b"(");
        let saved = self.lease_count;
        self.cpp_parameters(system, nodes, params, d, skip, &mut t)?;
        self.lease_count = saved;
        t.put(b")");
        if d.constant {
            t.put(b" const");
        }
        let mut t_decl = t;
        if is_noexcept && (declared || (user && self.classes.classes[c].frozen)) {
            t_decl.put(b" noexcept");
        }
        let saved = self.capture_start();
        let r = if d.kind == METHOD && !is_conv {
            if is_static {
                self.w(system, b"static ")?;
            }
            if is_explicit {
                self.w(system, b"explicit ")?;
            }
            self.pending = self.result_const(system, nodes, params)?;
            let r = self.declare(system, nodes, result, &t_decl);
            self.pending = 0;
            r
        } else {
            if is_explicit {
                self.w(system, b"explicit ")?;
            }
            self.w(system, t_decl.get())
        };
        let range = self.capture_end(saved);
        r?;
        let mut inline_range = (0usize, 0usize);
        let is_nested_inline = user && !self.classes.classes[c].enclosing.is_empty();
        if is_nested_inline {
            let saved_fn = self.function;
            let saved_leases = self.lease_count;
            self.cpp_function(name);
            let mut ignored = Text::new();
            self.cpp_parameters(
                system,
                nodes,
                params,
                d,
                if is_static { 0 } else { 1 },
                &mut ignored,
            )?;
            let cap = self.capture_start();
            let r1 = self.arena_write(system, range.0, range.1 - range.0);
            let r2 = if r1.is_ok() {
                self.cpp_trailing_clause(system, nodes)
            } else {
                r1
            };
            let r3 = if r2.is_ok() {
                self.cpp_member_body(system, nodes, d, result, body)
            } else {
                r2
            };
            inline_range = self.capture_end(cap);
            self.function = saved_fn;
            self.lease_count = saved_leases;
            r3?;
            user = false;
        }
        let mut outside = (0, 0);
        if user && self.classes.classes[c].frozen {
            let mut q = Text::new();
            let cls_use = self.cpp_class_use(&self.classes.classes[c].name);
            q.put(cls_use.get());
            q.put(b"::");
            q.put(t.get());
            let saved = self.capture_start();
            let r = if d.kind == METHOD && !is_conv {
                self.pending = self.result_const(system, nodes, params)?;
                let r = self.declare(system, nodes, result, &q);
                self.pending = 0;
                r
            } else {
                self.w(system, q.get())
            };
            outside = self.capture_end(saved);
            r?;
        }
        if self.classes.method_count == METHODS {
            return Err(Fault::new(b"R010", b"more than 256 members"));
        }
        let method = Method {
            name: *name,
            class: c,
            user,
            static_: is_static,
            start: range.0,
            length: range.1 - range.0,
            member: d.name,
            declared,
            outside_start: outside.0,
            outside_length: outside.1 - outside.0,
            inline_start: inline_range.0,
            inline_length: inline_range.1 - inline_range.0,
            taken: false,
        };
        let mut at = self.classes.method_count;
        if let Some(k) = self.same_method(name, range) {
            at = k;
        } else {
            self.classes.method_count += 1;
        }
        self.classes.methods[at] = method;
        if user && method.outside_length == 0 {
            self.classes.classes[c].last = *name;
        }
        Ok(())
    }

    fn same_method(&self, name: &Name, range: (usize, usize)) -> Option<usize> {
        let mut text = &self.arena[range.0..range.1];
        if text.ends_with(b" noexcept") {
            text = &text[..text.len() - 9];
        }
        let mut i = 0;
        while i < self.classes.method_count {
            let m = &self.classes.methods[i];
            let mut mtext = &self.arena[m.start..m.start + m.length];
            if mtext.ends_with(b" noexcept") {
                mtext = &mtext[..mtext.len() - 9];
            }
            if m.name == *name && (is_cxx(name) || mtext == text) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn freeze_classes(&mut self) {
        if !self.first || self.in_generic_body() {
            return;
        }
        let mut c = 0;
        while c < self.classes.class_count {
            self.classes.classes[c].frozen = true;
            c += 1;
        }
    }

    fn cpp_function(&mut self, name: &Name) {
        self.function = *name;
        self.flat = NO_NODE;
        self.deferred_count = 0;
        self.rename_count = 0;
        self.next_kept = 0;
        self.statics_at_places = false;
    }

    fn cpp_member(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        d: &Demangled,
    ) -> Result<(), Fault> {
        let m = match self.classes.method(name) {
            Some(m) => {
                self.classes.methods[m].taken = true;
                self.classes.methods[m]
            }
            None => return Err(self.uncovered(&[b"member `", name.get(), b"`"])),
        };
        if !m.user {
            return Ok(());
        }
        let (params, result, body) = self.defun_parts(system, nodes)?;
        self.cpp_function(name);
        let mut ignored = Text::new();
        self.cpp_parameters(
            system,
            nodes,
            params,
            d,
            if m.static_ { 0 } else { 1 },
            &mut ignored,
        )?;
        let mut j = 0;
        while j < self.classes.slot_count
            && !(self.classes.slots[j].class == m.class && self.classes.slots[j].entry == *name)
        {
            j += 1;
        }
        if m.outside_length > 0 {
            self.arena_write(system, m.outside_start, m.outside_length)?;
            self.cpp_trailing_clause(system, nodes)?;
            self.cpp_member_body(system, nodes, d, result, body)?;
            self.function = Name::new();
            return Ok(());
        }
        self.cpp_pure(system, m.class, j)?;
        if j < self.classes.slot_count {
            self.w(system, b"virtual ")?;
        }
        self.arena_write(system, m.start, m.length)?;
        self.cpp_trailing_clause(system, nodes)?;
        self.cpp_member_body(system, nodes, d, result, body)?;
        self.function = Name::new();
        if self.classes.classes[m.class].last == *name && self.classes.method(name).is_none() {
            self.cpp_pure(system, m.class, SLOTS)?;
            self.w(system, b"};\n")?;
            let cls_name = self.classes.classes[m.class].name;
            if std_stub_header(cls_name.get()).is_some() {
                self.w(system, b"#endif\n")?;
            }
            if self.classes.classes[m.class].nested_capturing {
                let saved = self.classes.classes[m.class].nested_saved;
                let range = self.capture_end(saved);
                self.classes.classes[m.class].nested_start = range.0;
                self.classes.classes[m.class].nested_length = range.1 - range.0;
                self.classes.classes[m.class].nested_capturing = false;
            }
        }
        Ok(())
    }

    fn cpp_member_body(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        d: &Demangled,
        result: u32,
        body: u32,
    ) -> Result<(), Fault> {
        let mut body = body;
        if (d.kind == CONSTRUCTOR || d.kind == DESTRUCTOR)
            && is_head(system, nodes, body, b"unsafe")?
            && next(system, nodes, body)? == NO_NODE
        {
            body = self.unsafe_body(system, nodes, body)?;
        }
        if d.kind == CONSTRUCTOR
            && self.in_generic_body()
            && is_head(system, nodes, body, b"begin")?
            && next(system, nodes, body)? == NO_NODE
            && child(system, nodes, body, 1)? != NO_NODE
        {
            body = child(system, nodes, body, 1)?;
        }
        match d.kind {
            CONSTRUCTOR => {
                let mut last = NO_NODE;
                let mut scan = body;
                while scan != NO_NODE {
                    if is_head(system, nodes, scan, b"begin")? {
                        last = scan;
                    }
                    scan = next(system, nodes, scan)?;
                }
                if last == NO_NODE {
                    last = last_item(system, nodes, body)?;
                }
                let mut c = body;
                let mut i = 0;
                while c != NO_NODE && c != last {
                    if !is_head(system, nodes, c, b"loc")?
                        && self.cpp_initializer(system, nodes, c, i)?
                    {
                        i += 1;
                    }
                    c = next(system, nodes, c)?;
                }
                self.w(system, b" {\n")?;
                let inner = child(system, nodes, last, 1)?;
                self.items(system, nodes, inner, true, false)?;
            }
            DESTRUCTOR => {
                let mut c = body;
                while c != NO_NODE && !is_head(system, nodes, c, b"begin")? {
                    c = next(system, nodes, c)?;
                }
                if c == NO_NODE {
                    return self.w(system, b" = default;\n");
                }
                self.w(system, b" {\n")?;
                let inner = child(system, nodes, c, 1)?;
                self.items(system, nodes, inner, true, false)?;
            }
            _ => {
                let returns = match symbol(system, nodes, result)? {
                    Some(s) => !s.is(b"unit") && !s.is(b"never") && !s.is(b"void"),
                    None => true,
                };
                self.w(system, b" {\n")?;
                self.items(system, nodes, body, true, returns)?;
            }
        }
        self.w(system, b"}\n")
    }

    fn cpp_explicit_args(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if !is_head(system, nodes, index, b"meta")? {
            return Ok(false);
        }
        let map = child(system, nodes, index, 1)?;
        if !is_map(system, nodes, map)? {
            return Ok(false);
        }
        let f = next(system, nodes, map)?;
        let (_, from) = self.defaults_marked(system, nodes, index)?;
        if from != NO_NODE {
            let saved = self.classes.default_from;
            self.classes.default_from = from;
            let r = self.expression(system, nodes, f);
            self.classes.default_from = saved;
            r?;
            return Ok(true);
        }
        let levels = self.const_mask(system, nodes, map, b":cpp/const")?;
        if levels != 0 && is_head(system, nodes, f, b"cast")? {
            self.pending = levels;
            let r = self.expression(system, nodes, f);
            self.pending = 0;
            r?;
            return Ok(true);
        }
        if lookup(system, nodes, map, b":cpp/explicit-args")? == NO_NODE {
            return Ok(false);
        }
        let call = through_call_marks(system, nodes, f)?;
        let given = lookup(system, nodes, map, b":cpp/explicit-args")?;
        let count = match literal(system, nodes, given)? {
            Some(n) if n >= 0 => n as usize,
            _ => usize::MAX,
        };
        let saved = self.classes.explicit_call;
        let saved_count = self.classes.explicit_count;
        self.classes.explicit_call = call;
        self.classes.explicit_count = count;
        let r = self.expression(system, nodes, f);
        self.classes.explicit_call = saved;
        self.classes.explicit_count = saved_count;
        r?;
        Ok(true)
    }

    fn defaults_marked(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(u32, u32), Fault> {
        if !is_head(system, nodes, index, b"meta")? {
            return Ok((index, NO_NODE));
        }
        let map = child(system, nodes, index, 1)?;
        let defaults = if is_map(system, nodes, map)? {
            lookup(system, nodes, map, b":cpp/defaults")?
        } else {
            NO_NODE
        };
        if defaults == NO_NODE {
            return Ok((index, NO_NODE));
        }
        let n = match literal(system, nodes, defaults)? {
            Some(n) if n > 0 => n as usize,
            _ => return Err(self.uncovered(&[b"`:cpp/defaults` without a count"])),
        };
        let f = next(system, nodes, map)?;
        let call = through_call_marks(system, nodes, f)?;
        let mut count = 0;
        let mut a = child(system, nodes, call, 1)?;
        while a != NO_NODE {
            count += 1;
            a = next(system, nodes, a)?;
        }
        if n > count {
            return Err(self.uncovered(&[b"`:cpp/defaults` past a call's arguments"]));
        }
        Ok((call, child(system, nodes, call, (count - n + 1) as u32)?))
    }

    fn cpp_dependent_member(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let x = child(system, nodes, index, 1)?;
        let name = next(system, nodes, x)?;
        let args = next(system, nodes, name)?;
        let n = match symbol(system, nodes, name)? {
            Some(n) => n,
            None => return Err(self.uncovered(&[b"a dependent member without a name"])),
        };
        let simple = symbol(system, nodes, x)?.is_some();
        if !simple {
            self.w(system, b"(")?;
        }
        self.expression(system, nodes, x)?;
        if !simple {
            self.w(system, b")")?;
        }
        self.w(system, b".template ")?;
        self.w(system, n.get())?;
        self.w(system, b"<")?;
        let mut a = first(system, nodes, args)?;
        let mut k = 0;
        while a != NO_NODE {
            if k > 0 {
                self.w(system, b", ")?;
            }
            let empty = Text::new();
            self.declare(system, nodes, a, &empty)?;
            a = next(system, nodes, a)?;
            k += 1;
        }
        self.w(system, b">")
    }

    fn cpp_called(&self, d: &Demangled, index: u32) -> Text {
        if self.classes.explicit_call == index {
            return d.spelled_first(self.classes.explicit_count);
        }
        let mut t = Text::new();
        t.put(d.name.get());
        t
    }

    fn typedef_at(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<Name>, Fault> {
        Ok(match symbol(system, nodes, index)? {
            Some(s) if self.classes.typedefs[..self.classes.typedef_count].contains(&s) => Some(s),
            _ => None,
        })
    }

    pub(crate) fn cpp_typedef(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<bool, Fault> {
        let name = match symbol_at(system, nodes, 0, 1)? {
            Some(n) => n,
            None => return Ok(false),
        };
        if is_spelling_alias(name.get()) || (self.cpp && is_character_type(name.get())) {
            return Ok(false);
        }
        let w = name.get();
        let mut dot = w.len();
        while dot > 0 && w[dot - 1] != b'.' {
            dot -= 1;
        }
        if dot > 1
            && let Some(owner) = Name::from(&w[..dot - 1])
            && let Some(c) = self.classes.class(&owner)
        {
            if self.first {
                if self.classes.member_typedef_count == MEMBER_TYPEDEFS {
                    return Err(Fault::new(b"R010", b"more than 256 member typedefs"));
                }
                let t = child(system, nodes, 0, 2)?;
                let mut d = Text::new();
                d.put(&w[dot..]);
                let saved = self.capture_start();
                let r = match self.w(system, b"typedef ") {
                    Ok(()) => self.declare(system, nodes, t, &d),
                    Err(e) => Err(e),
                };
                let range = self.capture_end(saved);
                r?;
                let k = self.classes.member_typedef_count;
                self.classes.member_typedefs[k] = (c, range.0, range.1 - range.0);
                self.classes.member_typedef_count += 1;
            }
            return Ok(true);
        }
        if self.first {
            if self.classes.typedef_count == TYPEDEFS {
                return Err(Fault::new(b"R010", b"more than 1024 typedefs (TYPEDEFS)"));
            }
            let t = child(system, nodes, 0, 2)?;
            if let Some(r) = symbol(system, nodes, t)?
                && self.classes.class(&r).is_some()
            {
                self.place_held(system, &Name::new(), 0)?;
            }
            self.classes.typedefs[self.classes.typedef_count] = name;
            self.classes.typedef_count += 1;
            let t = child(system, nodes, 0, 2)?;
            let mut d = Text::new();
            d.put(Export::short_of(&name).get());
            self.w(system, b"typedef ")?;
            self.declare(system, nodes, t, &d)?;
            self.w(system, b";\n")?;
        }
        Ok(true)
    }

    fn generic_member_short(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        f: u32,
    ) -> Result<Option<Name>, Fault> {
        let g = self.classes.generic_class;
        let name = match symbol(system, nodes, f)? {
            Some(n) => n,
            None => return Ok(None),
        };
        let w = name.get();
        if !self.classes.generic_active
            || g.is_empty()
            || w.len() <= g.length + 1
            || &w[..g.length] != g.get()
            || w[g.length] != b'.'
        {
            return Ok(None);
        }
        Ok(Name::from(&w[g.length + 1..]))
    }

    fn called_member(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        f: u32,
    ) -> Result<Option<Name>, Fault> {
        if is_head(system, nodes, f, b"overload")? {
            let c = child(system, nodes, f, 2)?;
            return self.called_member(system, nodes, c);
        }
        if let Some(m) = self.generic_member_short(system, nodes, f)? {
            return Ok(Some(m));
        }
        if let Some(name) = symbol(system, nodes, f)?
            && is_cxx(&name)
        {
            let d = self.demangled(&name)?;
            if d.kind == METHOD {
                return Ok(Some(d.name));
            }
        }
        Ok(None)
    }

    fn member_named(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
    ) -> Result<Option<Demangled>, Fault> {
        if is_cxx(name) {
            return Ok(Some(self.demangled(name)?));
        }
        let named = child(system, nodes, 0, 1)?;
        if self.generic_member_short(system, nodes, named)?.is_none() {
            return Ok(None);
        }
        let mut d = self.dotted_member(system, nodes, name)?;
        d.class = self.classes.generic_class;
        Ok(Some(d))
    }

    fn dotted_member(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
    ) -> Result<Demangled, Fault> {
        let w = name.get();
        let mut dot = w.len();
        let mut depth = 0usize;
        let mut i = 0;
        while i < w.len() {
            match w[i] {
                b'<' => depth += 1,
                b'>' if depth > 0 => depth -= 1,
                b'.' if depth == 0 => dot = i,
                _ => {}
            }
            i += 1;
        }
        if dot == w.len() {
            return Err(self.uncovered(&[b"the member name `", w, b"`"]));
        }
        let mut d = Demangled::new();
        d.lisp = true;
        let class = before_angle(&w[..dot]);
        let mut member = &w[dot + 1..];
        let mut c = Text::new();
        c.put(class);
        if has_byte(&w[..dot], b'<') {
            c.put(b"<");
            let mut k = 0;
            while k < self.classes.generic_count {
                if k > 0 {
                    c.put(b", ");
                }
                c.put(b"T");
                c.number(k as i64);
                k += 1;
            }
            c.put(b">");
        }
        let short = Export::short_of(&Name::from(class).unwrap_or(*name));
        d.kind = METHOD;
        if member.first() == Some(&b'~') {
            d.kind = DESTRUCTOR;
            member = &member[1..];
        } else if member == short.get() {
            d.kind = CONSTRUCTOR;
        }
        if member.starts_with(b"operator-") {
            let mut op = Text::new();
            op.put(b"operator ");
            let rest = &member[9..];
            if rest == b"_Bool" {
                op.put(b"bool");
            } else {
                op.put(rest);
            }
            d.name = Name::from(op.get()).unwrap_or(*name);
        } else {
            d.name = Name::from(member).unwrap_or(*name);
        }
        d.class = Name::from(c.get()).unwrap_or(*name);
        let mut params = child(system, nodes, 0, 2)?;
        if is_map(system, nodes, params)? {
            params = next(system, nodes, params)?;
        }
        let this = first(system, nodes, params)?;
        if symbol(system, nodes, this)? == Name::from(b"this") {
            let ty = next(system, nodes, this)?;
            let pointee = child(system, nodes, ty, 1)?;
            d.constant = is_head(system, nodes, pointee, b"const")?;
        }
        Ok(d)
    }

    fn cpp_outside_member(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        d: &Demangled,
    ) -> Result<(), Fault> {
        let (params, result, body) = self.defun_parts(system, nodes)?;
        self.cpp_function(name);
        let class = self.cpp_class_use(&d.class);
        let mut t = Text::new();
        self.put_generic_words(class.get(), &mut t);
        t.put(b"::");
        if d.kind == DESTRUCTOR {
            t.put(b"~");
        }
        t.put(before_angle(d.name.get()));
        t.put(b"(");
        self.cpp_parameters(system, nodes, params, d, 1, &mut t)?;
        t.put(b")");
        if d.constant {
            t.put(b" const");
        }
        if t.full {
            return Err(Fault::new(b"R010", b"a signature too long"));
        }
        if d.kind == METHOD {
            self.pending = self.result_const(system, nodes, params)?;
            let r = self.declare(system, nodes, result, &t);
            self.pending = 0;
            r?;
        } else {
            self.w(system, t.get())?;
        }
        self.cpp_member_body(system, nodes, d, result, body)?;
        self.function = Name::new();
        Ok(())
    }

    fn cpp_initializer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
        i: usize,
    ) -> Result<bool, Fault> {
        let a = child(system, nodes, c, 1)?;
        if is_head(system, nodes, c, b"set!")? {
            let f = match field_name(system, nodes, a)? {
                Some(f) => f,
                None => {
                    return Err(self.uncovered(&[b"a constructor setting something not a member"]));
                }
            };
            if f.is(b"__vptr") {
                return Ok(false);
            }
            self.w(system, if i == 0 { b" : " } else { b", " })?;
            let n = self.cname(&f)?;
            self.w(system, n.get())?;
            self.w(system, b"(")?;
            let v = next(system, nodes, a)?;
            self.expression(system, nodes, v)?;
            self.w(system, b")")?;
            return Ok(true);
        }
        let h = match head(system, nodes, c)? {
            Some(h) if is_cxx(&h) => h,
            _ => return Err(self.uncovered(&[b"a constructor's statement before its body"])),
        };
        let d = self.demangled(&h)?;
        if d.kind != CONSTRUCTOR || !is_head(system, nodes, a, b"addr-of")? {
            return Err(self.uncovered(&[b"a constructor's call before its body"]));
        }
        let f = match field_at(system, nodes, a)? {
            Some(f) => f,
            None => return Err(self.uncovered(&[b"a constructor's call before its body"])),
        };
        self.w(system, if i == 0 { b" : " } else { b", " })?;
        if is_base_field(&f) {
            let c = self.cpp_class_use(&d.class);
            self.w(system, c.get())?;
        } else {
            let n = self.cname(&f)?;
            self.w(system, n.get())?;
        }
        let rest = next(system, nodes, a)?;
        self.cpp_arguments(system, nodes, rest, &d)?;
        Ok(true)
    }

    fn cpp_template(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        d: &Demangled,
    ) -> Result<(), Fault> {
        let mut i = 0;
        while i < self.classes.template_count {
            if self.classes.templates[i] == d.name {
                return Ok(());
            }
            i += 1;
        }
        if self.classes.template_count < 64 {
            self.classes.templates[self.classes.template_count] = d.name;
            self.classes.template_count += 1;
        }
        let (params, result, body) = self.defun_parts(system, nodes)?;
        self.cpp_function(name);
        let mut t = Text::new();
        t.put(b"template <");
        let mut k = 0;
        while k < d.argument_count {
            if k > 0 {
                t.put(b", ");
            }
            t.put(b"typename T");
            t.number(k as i64);
            k += 1;
        }
        t.put(b">\n");
        t.put(d.range(d.result));
        t.put(b" ");
        t.put(d.name.get());
        t.put(b"(");
        self.cpp_parameters(system, nodes, params, d, 0, &mut t)?;
        t.put(b") {\n");
        self.w(system, t.get())?;
        let returns = match symbol(system, nodes, result)? {
            Some(s) => !s.is(b"unit") && !s.is(b"never") && !s.is(b"void"),
            None => true,
        };
        self.items(system, nodes, body, true, returns)?;
        self.w(system, b"}\n")?;
        self.function = Name::new();
        Ok(())
    }

    fn cpp_arguments(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut a: u32,
        d: &Demangled,
    ) -> Result<(), Fault> {
        self.w(system, b"(")?;
        let mut i = 0;
        while a != NO_NODE && a != self.classes.default_from {
            if is_head(system, nodes, a, b"loc")? {
                a = next(system, nodes, a)?;
                continue;
            }
            if i > 0 {
                self.w(system, b", ")?;
            }
            let p = if i < d.param_count { d.param(i) } else { b"" };
            let _ = p;
            self.expression(system, nodes, a)?;
            i += 1;
            a = next(system, nodes, a)?;
        }
        self.w(system, b")")
    }

    #[allow(dead_code)]
    fn is_string_literal(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        e: u32,
    ) -> Result<bool, Fault> {
        if !is_head(system, nodes, e, b"addr-of")? {
            return Ok(false);
        }
        let a = child(system, nodes, e, 1)?;
        if !is_head(system, nodes, a, b"index")? {
            return Ok(false);
        }
        Ok(match symbol_at(system, nodes, a, 1)? {
            Some(s) => self.string_of(&s).is_some(),
            None => false,
        })
    }

    pub fn cpp_item(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
        rest: u32,
        top: bool,
        returns: bool,
    ) -> Result<bool, Fault> {
        if !self.cpp {
            return Ok(false);
        }
        let h = match head(system, nodes, c)? {
            Some(h) => h,
            None => return Ok(false),
        };
        let a = child(system, nodes, c, 1)?;
        if h.is(b"begin") {
            let inner = only_item(system, nodes, a)?;
            if inner != NO_NODE
                && is_head(system, nodes, inner, b"let")?
                && self.cpp_range_for(system, nodes, inner)?
            {
                return Ok(true);
            }
        }
        if h.is(b"let")
            && (self.cpp_range_for(system, nodes, c)?
                || self.cpp_structured_binding(system, nodes, c, top, returns, false)?)
        {
            return Ok(true);
        }
        if h.is(b"local") && self.in_generic_body() {
            if let Some(call) = self.generic_construction(system, nodes, c)? {
                self.cpp_generic_construction(system, nodes, c, call)?;
                return Ok(true);
            }
            return Ok(false);
        }
        if (h.is(b"call") || h.is(b"meta")) && self.in_generic_body() {
            let p = crate::typing::source::get(system, nodes, c)?.parent;
            let mut before = if p == NO_NODE {
                NO_NODE
            } else {
                first(system, nodes, p)?
            };
            let mut previous = NO_NODE;
            while before != NO_NODE && before != c {
                if !is_head(system, nodes, before, b"loc")? {
                    previous = before;
                }
                before = next(system, nodes, before)?;
            }
            return Ok(previous != NO_NODE
                && is_head(system, nodes, previous, b"local")?
                && self.generic_construction(system, nodes, previous)? == Some(c));
        }
        if is_cxx(&h) {
            let d = self.demangled(&h)?;
            return Ok(d.kind == DESTRUCTOR
                && is_head(system, nodes, a, b"addr-of")?
                && symbol_at(system, nodes, a, 1)?.is_some());
        }
        if h.is(b"set!") {
            return Ok(field_name(system, nodes, a)? == Name::from(b"__vptr"));
        }
        if h.is(b"return")
            && top
            && rest == NO_NODE
            && self.function.is(b"main")
            && literal_value(system, nodes, a)? == Some(0)
        {
            return Ok(true);
        }
        if h.is(b"begin") {
            let inner = skip_loc(system, nodes, a)?;
            if let Some(body) = temporaries_let(system, nodes, inner)?
                && skip_after(system, nodes, body)? == NO_NODE
                && skip_after(system, nodes, inner)? == NO_NODE
            {
                self.expression(system, nodes, body)?;
                self.w(system, b";\n")?;
                return Ok(true);
            }
            if let Some((_, value, _)) = hidden_let(system, nodes, inner, b"__cap_result")? {
                self.w(system, b"return ")?;
                self.expression(system, nodes, value)?;
                self.w(system, b";\n")?;
                return Ok(true);
            }
            if let Some((_, value, _)) = hidden_let(system, nodes, inner, b"__cap_delete")? {
                self.w(system, b"delete ")?;
                let p = untyped(system, nodes, value)?;
                self.expression(system, nodes, p)?;
                self.w(system, b";\n")?;
                return Ok(true);
            }
            return Ok(false);
        }
        if !h.is(b"let") || !is_mut_let(system, nodes, c)? {
            return Ok(false);
        }
        if let Some((saved, body)) = self.cpp_ref_temp_let(system, nodes, c)? {
            let r = self.items(system, nodes, body, top, returns && rest == NO_NODE);
            self.classes.ref_temp_count = saved;
            r?;
            return Ok(true);
        }
        let v = child(system, nodes, c, 1)?;
        let n = first(system, nodes, v)?;
        let (name_at, _) = binding_name(system, nodes, n)?;
        let x = match symbol(system, nodes, name_at)? {
            Some(x) => x,
            None => return Ok(false),
        };
        let value = next(system, nodes, n)?;
        if next(system, nodes, value)? != NO_NODE || !is_head(system, nodes, value, b"the")? {
            return Ok(false);
        }
        let ty = child(system, nodes, value, 1)?;
        match symbol(system, nodes, ty)? {
            Some(s) if self.classes.class(&s).is_some() || has_byte(s.get(), b'<') => {}
            _ => return Ok(false),
        }
        let init = next(system, nodes, ty)?;
        if !is_head(system, nodes, init, b"uninit")? {
            return Ok(false);
        }
        let mut statement = skip_after(system, nodes, v)?;
        let mut extra_after = NO_NODE;
        while is_head(system, nodes, statement, b"unsafe")? {
            let outside = next(system, nodes, statement)?;
            if extra_after == NO_NODE {
                extra_after = outside;
            }
            let u = self.unsafe_body(system, nodes, statement)?;
            statement = skip_loc(system, nodes, u)?;
        }
        let (call, from) = self.defaults_marked(system, nodes, statement)?;
        let ctor = match head(system, nodes, call)? {
            Some(f) if is_cxx(&f) => f,
            _ => return Ok(false),
        };
        let d = self.demangled(&ctor)?;
        let this = child(system, nodes, call, 1)?;
        if d.kind != CONSTRUCTOR
            || !(is_head(system, nodes, this, b"addr-of")?
                || is_head(system, nodes, this, b"borrow-mut")?)
            || symbol_at(system, nodes, this, 1)? != Some(x)
        {
            return Ok(false);
        }
        let mut declarator = Text::new();
        declarator.put(self.cname(&x)?.get());
        self.declare(system, nodes, ty, &declarator)?;
        let args = next(system, nodes, this)?;
        self.construction_arguments(system, nodes, args, &d, from)?;
        self.w(system, b";\n")?;
        let after = next(system, nodes, statement)?;
        let saved = self.rename_count;
        let r = if extra_after != NO_NODE {
            match self.items(system, nodes, after, top, false) {
                Ok(()) => self.items(system, nodes, extra_after, top, returns),
                Err(e) => Err(e),
            }
        } else {
            self.items(system, nodes, after, top, returns)
        };
        self.rename_count = saved;
        r?;
        Ok(true)
    }

    fn generic_construction(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        local: u32,
    ) -> Result<Option<u32>, Fault> {
        let name = child(system, nodes, local, 1)?;
        let x = match symbol(system, nodes, name)? {
            Some(x) => x,
            None => return Ok(None),
        };
        let mut ty = next(system, nodes, name)?;
        if is_map(system, nodes, ty)? {
            ty = next(system, nodes, ty)?;
        }
        match symbol(system, nodes, ty)? {
            Some(s) if self.classes.class(&s).is_some() || has_byte(s.get(), b'<') => {}
            _ => return Ok(None),
        }
        if next(system, nodes, ty)? != NO_NODE {
            return Ok(None);
        }
        let after = next(system, nodes, local)?;
        let statement = skip_loc(system, nodes, after)?;
        let (call, _) = self.defaults_marked(system, nodes, statement)?;
        if !is_head(system, nodes, call, b"call")? {
            return Ok(None);
        }
        let f = child(system, nodes, call, 1)?;
        let this = next(system, nodes, f)?;
        let ctor = match symbol(system, nodes, f)? {
            Some(f) if is_cxx(&f) => f,
            _ => return Ok(None),
        };
        if self.demangled(&ctor)?.kind != CONSTRUCTOR
            || !is_head(system, nodes, this, b"addr-of")?
            || symbol_at(system, nodes, this, 1)? != Some(x)
        {
            return Ok(None);
        }
        Ok(Some(statement))
    }

    fn cpp_generic_construction(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        local: u32,
        statement: u32,
    ) -> Result<(), Fault> {
        let (call, from) = self.defaults_marked(system, nodes, statement)?;
        let name = child(system, nodes, local, 1)?;
        let mut ty = next(system, nodes, name)?;
        if is_map(system, nodes, ty)? {
            ty = next(system, nodes, ty)?;
        }
        let x = match symbol(system, nodes, name)? {
            Some(x) => x,
            None => return Err(self.uncovered(&[b"a `local` without a name"])),
        };
        let f = child(system, nodes, call, 1)?;
        let ctor = match symbol(system, nodes, f)? {
            Some(f) => f,
            None => return Err(self.uncovered(&[b"a constructor call without its constructor"])),
        };
        let d = self.demangled(&ctor)?;
        let mut declarator = Text::new();
        declarator.put(self.cname(&x)?.get());
        self.declare(system, nodes, ty, &declarator)?;
        let this = next(system, nodes, f)?;
        let args = next(system, nodes, this)?;
        self.construction_arguments(system, nodes, args, &d, from)?;
        self.w(system, b";\n")
    }

    fn construction_arguments(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        args: u32,
        d: &Demangled,
        from: u32,
    ) -> Result<(), Fault> {
        let left = skip_loc(system, nodes, args)?;
        if left == NO_NODE || left == from {
            return Ok(());
        }
        let saved = self.classes.default_from;
        self.classes.default_from = from;
        let r = self.cpp_arguments(system, nodes, args, d);
        self.classes.default_from = saved;
        r
    }

    fn cpp_pack_expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        let a = child(system, nodes, index, 1)?;
        if is_head(system, nodes, index, b"expand")? {
            self.expression(system, nodes, a)?;
            self.w(system, b"...")?;
            return Ok(true);
        }
        if is_head(system, nodes, index, b"sizeof-pack")? {
            self.w(system, b"sizeof...(")?;
            if let Some(x) = symbol(system, nodes, a)? {
                self.w(system, x.get())?;
            }
            self.w(system, b")")?;
            return Ok(true);
        }
        if is_head(system, nodes, index, b"call")? {
            let mut x = next(system, nodes, a)?;
            if let Some(member) = self.called_member(system, nodes, a)? {
                if symbol(system, nodes, x)? != Name::from(b"this") {
                    if is_head(system, nodes, x, b"addr-of")? {
                        let place = child(system, nodes, x, 1)?;
                        self.expression(system, nodes, place)?;
                    } else {
                        self.w(system, b"(*")?;
                        self.expression(system, nodes, x)?;
                        self.w(system, b")")?;
                    }
                    self.w(system, b".")?;
                }
                self.w(system, member.get())?;
                x = next(system, nodes, x)?;
            } else {
                self.expression(system, nodes, a)?;
            }
            self.w(system, b"(")?;
            let mut first_argument = true;
            while x != NO_NODE && x != self.classes.default_from {
                if !first_argument {
                    self.w(system, b", ")?;
                }
                self.expression(system, nodes, x)?;
                first_argument = false;
                x = next(system, nodes, x)?;
            }
            self.w(system, b")")?;
            return Ok(true);
        }
        if !is_head(system, nodes, index, b"fold")? {
            return Ok(false);
        }
        let side = next(system, nodes, a)?;
        let e = next(system, nodes, side)?;
        let init = next(system, nodes, e)?;
        let (op, right) = match (symbol(system, nodes, a)?, symbol(system, nodes, side)?) {
            (Some(op), Some(side)) => (op, side.is(b":right")),
            _ => {
                return Err(
                    self.uncovered(&[b"a `fold` that is not `(fold :OP :left|:right E [I])`"])
                );
            }
        };
        let code = op.get();
        let spelled = match code.split_first() {
            Some((b':', c)) => crate::cpp::mangle::operator_spelling(c),
            _ => None,
        };
        let spelled = match spelled {
            Some(s) => s,
            None => return Err(self.uncovered(&[b"a `fold` over `", code, b"`"])),
        };
        let (first, last) = if right { (e, init) } else { (init, e) };
        self.w(system, b"(")?;
        if first != NO_NODE {
            self.expression(system, nodes, first)?;
            self.w(system, b" ")?;
            self.w(system, spelled)?;
            self.w(system, b" ")?;
        }
        self.w(system, b"...")?;
        if last != NO_NODE {
            self.w(system, b" ")?;
            self.w(system, spelled)?;
            self.w(system, b" ")?;
            self.expression(system, nodes, last)?;
        }
        self.w(system, b")")?;
        Ok(true)
    }

    fn cpp_parse_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(false),
        };
        let a = child(system, nodes, index, 1)?;
        let b = if a == NO_NODE {
            NO_NODE
        } else {
            next(system, nodes, a)?
        };
        let unary: Option<(&[u8], &[u8])> = match h.get() {
            b"neg" => Some((b"(-", b")")),
            b"pos" => Some((b"(+", b")")),
            b"pre-inc" => Some((b"(++", b")")),
            b"pre-dec" => Some((b"(--", b")")),
            b"post-inc" => Some((b"(", b"++)")),
            b"post-dec" => Some((b"(", b"--)")),
            _ => None,
        };
        if let Some((before, after)) = unary {
            self.w(system, before)?;
            self.expression(system, nodes, a)?;
            self.w(system, after)?;
            return Ok(true);
        }
        let (spelled, x, e) = if h.is(b"set-op!") {
            let mut t = Text::new();
            t.put(b"set-op! ");
            if let Some(op) = symbol(system, nodes, a)? {
                t.put(op.get());
            }
            let e = if b == NO_NODE {
                NO_NODE
            } else {
                next(system, nodes, b)?
            };
            (crate::parse::expressions::spelling_of(t.get()), b, e)
        } else {
            (crate::parse::expressions::spelling_of(h.get()), a, b)
        };
        let spelled = match spelled {
            Some(s) if x != NO_NODE && e != NO_NODE => s,
            _ => return Ok(false),
        };
        self.w(system, b"(")?;
        self.expression(system, nodes, x)?;
        self.w(system, b" ")?;
        self.w(system, spelled)?;
        self.w(system, b" ")?;
        self.expression(system, nodes, e)?;
        self.w(system, b")")?;
        Ok(true)
    }

    fn cpp_write_access(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        acc: u32,
    ) -> Result<(), Fault> {
        if acc != NO_NODE
            && let Some(s) = symbol(system, nodes, acc)?
        {
            match s.get() {
                b":protected" | b"protected" => return self.w(system, b"protected "),
                b":private" | b"private" => return self.w(system, b"private "),
                _ => {}
            }
        }
        self.w(system, b"public ")
    }

    pub fn cpp_try(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
        returning: bool,
    ) -> Result<(), Fault> {
        self.w(system, b"try {\n")?;
        let mut c = a;
        while c != NO_NODE {
            let cu = if is_head(system, nodes, c, b"unsafe")? {
                self.unsafe_body(system, nodes, c)?
            } else {
                c
            };
            if is_head(system, nodes, cu, b"catch")?
                || is_head(system, nodes, cu, b"catch-all")?
                || is_head(system, nodes, cu, b"finally")?
            {
                break;
            }
            if is_head(system, nodes, cu, b"begin")? {
                let first_b = child(system, nodes, cu, 1)?;
                self.items(system, nodes, first_b, false, returning)?;
            } else if !is_head(system, nodes, cu, b"loc")? {
                self.returning = returning;
                self.statement(system, nodes, cu)?;
                self.w(system, b"\n")?;
            }
            c = next(system, nodes, c)?;
        }
        self.w(system, b"}")?;
        while c != NO_NODE {
            let cu = if is_head(system, nodes, c, b"unsafe")? {
                self.unsafe_body(system, nodes, c)?
            } else {
                c
            };
            if is_head(system, nodes, cu, b"catch")? {
                let spec = child(system, nodes, cu, 1)?;
                let handler = next(system, nodes, spec)?;
                self.w(system, b" catch (")?;
                let saved_leases = self.lease_count;
                if is_vector(system, nodes, spec)? {
                    let e_node = first(system, nodes, spec)?;
                    let t_node = next(system, nodes, e_node)?;
                    let mut d = Text::new();
                    if let Some(es) = symbol(system, nodes, e_node)?
                        && !es.is(b"_")
                    {
                        let ec = self.cname(&es)?;
                        d.put(ec.get());
                        if t_node != NO_NODE && is_head(system, nodes, t_node, b"lease")? {
                            self.cpp_lease(es);
                        }
                    }
                    if t_node != NO_NODE {
                        self.declare(system, nodes, t_node, &d)?;
                    } else {
                        self.w(system, b"...")?;
                    }
                } else {
                    self.w(system, b"...")?;
                }
                self.w(system, b") {\n")?;
                let saved = self.rename_count;
                let h_first = if is_head(system, nodes, handler, b"begin")?
                    && next(system, nodes, handler)? == NO_NODE
                {
                    child(system, nodes, handler, 1)?
                } else {
                    handler
                };
                let r = self.items(system, nodes, h_first, false, returning);
                self.rename_count = saved;
                self.lease_count = saved_leases;
                r?;
                self.w(system, b"}")?;
            } else if is_head(system, nodes, cu, b"catch-all")? {
                let handler = child(system, nodes, cu, 1)?;
                self.w(system, b" catch (...) {\n")?;
                let saved = self.rename_count;
                let h_first = if is_head(system, nodes, handler, b"begin")?
                    && next(system, nodes, handler)? == NO_NODE
                {
                    child(system, nodes, handler, 1)?
                } else {
                    handler
                };
                let r = self.items(system, nodes, h_first, false, returning);
                self.rename_count = saved;
                r?;
                self.w(system, b"}")?;
            } else if is_head(system, nodes, cu, b"finally")? {
                let cleanup = child(system, nodes, cu, 1)?;
                self.w(system, b"\n{\n")?;
                let saved = self.rename_count;
                let r = self.items(system, nodes, cleanup, false, false);
                self.rename_count = saved;
                r?;
                self.w(system, b"}")?;
            }
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    fn cpp_first_class_lambda(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
    ) -> Result<(), Fault> {
        let mut cur = a;
        let mut attrs = NO_NODE;
        if cur != NO_NODE && is_map(system, nodes, cur)? {
            attrs = cur;
            cur = next(system, nodes, cur)?;
        }
        let mut captures = NO_NODE;
        let mut params = cur;
        let second = if cur != NO_NODE {
            next(system, nodes, cur)?
        } else {
            NO_NODE
        };
        if second != NO_NODE && is_vector(system, nodes, second)? {
            captures = cur;
            params = second;
        }
        let ret = if params != NO_NODE {
            next(system, nodes, params)?
        } else {
            NO_NODE
        };
        let body = if ret != NO_NODE {
            next(system, nodes, ret)?
        } else {
            NO_NODE
        };
        self.w(system, b"[")?;
        if captures != NO_NODE && is_vector(system, nodes, captures)? {
            let mut cap = first(system, nodes, captures)?;
            let mut ci = 0;
            while cap != NO_NODE {
                if ci > 0 {
                    self.w(system, b", ")?;
                }
                if let Some(s) = symbol(system, nodes, cap)? {
                    match s.get() {
                        b":copy" => self.w(system, b"=")?,
                        b":borrow" | b":borrow-mut" | b":ref" => self.w(system, b"&")?,
                        b":this" => self.w(system, b"this")?,
                        b":copy-this" => self.w(system, b"*this")?,
                        _ => self.write_name(system, &s)?,
                    }
                } else if is_map(system, nodes, cap)? {
                    let mv = lookup(system, nodes, cap, b":move")?;
                    let cp = lookup(system, nodes, cap, b":copy")?;
                    let br = lookup(system, nodes, cap, b":borrow")?;
                    let bm = lookup(system, nodes, cap, b":borrow-mut")?;
                    let init_k = lookup(system, nodes, cap, b":init")?;
                    if mv != NO_NODE {
                        if let Some(s) = symbol(system, nodes, mv)? {
                            self.write_name(system, &s)?;
                            self.w(system, b" = std::move(")?;
                            self.write_name(system, &s)?;
                            self.w(system, b")")?;
                        }
                    } else if cp != NO_NODE {
                        if let Some(s) = symbol(system, nodes, cp)? {
                            self.write_name(system, &s)?;
                        }
                    } else if br != NO_NODE {
                        self.w(system, b"&")?;
                        if let Some(s) = symbol(system, nodes, br)? {
                            self.write_name(system, &s)?;
                        }
                    } else if bm != NO_NODE {
                        self.w(system, b"&")?;
                        if let Some(s) = symbol(system, nodes, bm)? {
                            self.write_name(system, &s)?;
                        }
                    } else if init_k != NO_NODE
                        && let Some(s) = symbol(system, nodes, init_k)?
                    {
                        self.write_name(system, &s)?;
                        let val = lookup(system, nodes, cap, b":value")?;
                        if val != NO_NODE {
                            self.w(system, b" = ")?;
                            self.expression(system, nodes, val)?;
                        }
                    }
                } else if is_vector(system, nodes, cap)? {
                    let k0 = first(system, nodes, cap)?;
                    let v0 = next(system, nodes, k0)?;
                    if let Some(s) = symbol(system, nodes, k0)? {
                        self.write_name(system, &s)?;
                        if v0 != NO_NODE {
                            self.w(system, b" = ")?;
                            self.expression(system, nodes, v0)?;
                        }
                    }
                }
                cap = next(system, nodes, cap)?;
                ci += 1;
            }
        }
        self.w(system, b"](")?;
        if params != NO_NODE && is_vector(system, nodes, params)? {
            let mut p = first(system, nodes, params)?;
            let mut pi = 0;
            while p != NO_NODE {
                let pt = next(system, nodes, p)?;
                if pi > 0 {
                    self.w(system, b", ")?;
                }
                let mut pd = Text::new();
                if let Some(ps) = symbol(system, nodes, p)? {
                    let pc = self.cname(&ps)?;
                    pd.put(pc.get());
                }
                if pt != NO_NODE && symbol(system, nodes, pt)? != Name::from(b"_") {
                    self.declare(system, nodes, pt, &pd)?;
                } else {
                    self.w(system, b"auto ")?;
                    self.w(system, pd.get())?;
                }
                let mut after = next(system, nodes, pt)?;
                if is_map(system, nodes, after)? {
                    after = next(system, nodes, after)?;
                }
                p = after;
                pi += 1;
            }
        }
        self.w(system, b")")?;
        if attrs != NO_NODE {
            if lookup(system, nodes, attrs, b":mutable")? != NO_NODE
                || lookup(system, nodes, attrs, b":mut")? != NO_NODE
            {
                self.w(system, b" mutable")?;
            }
            if lookup(system, nodes, attrs, b":constexpr")? != NO_NODE {
                self.w(system, b" constexpr")?;
            }
            if lookup(system, nodes, attrs, b":consteval")? != NO_NODE {
                self.w(system, b" consteval")?;
            }
            if lookup(system, nodes, attrs, b":noexcept")? != NO_NODE {
                self.w(system, b" noexcept")?;
            }
        }
        let mut returns_val = true;
        if ret != NO_NODE {
            if let Some(rs) = symbol(system, nodes, ret)? {
                if rs.is(b"unit") || rs.is(b"void") {
                    returns_val = false;
                } else if !rs.is(b"_") {
                    self.w(system, b" -> ")?;
                    let empty = Text::new();
                    self.declare(system, nodes, ret, &empty)?;
                }
            } else {
                self.w(system, b" -> ")?;
                let empty = Text::new();
                self.declare(system, nodes, ret, &empty)?;
            }
        }
        self.w(system, b" { ")?;
        if body != NO_NODE {
            if is_head(system, nodes, body, b"begin")? {
                let b0 = child(system, nodes, body, 1)?;
                let saved = self.rename_count;
                let r = self.items(system, nodes, b0, false, returns_val);
                self.rename_count = saved;
                r?;
            } else if returns_val {
                self.w(system, b"return ")?;
                self.expression(system, nodes, body)?;
                self.w(system, b"; ")?;
            } else {
                self.expression(system, nodes, body)?;
                self.w(system, b"; ")?;
            }
        }
        self.w(system, b"}")
    }

    fn cpp_ref_temp_let(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<(usize, u32)>, Fault> {
        if !is_mut_let(system, nodes, index)? {
            return Ok(None);
        }
        let v = child(system, nodes, index, 1)?;
        let saved = self.classes.ref_temp_count;
        let mut n = first(system, nodes, v)?;
        if n == NO_NODE {
            return Ok(None);
        }
        while n != NO_NODE {
            let (name_at, _) = binding_name(system, nodes, n)?;
            let name = match symbol(system, nodes, name_at)? {
                Some(s) if s.get() == b"__cap_ref" || s.get().starts_with(b"__cap_ref.") => s,
                _ => {
                    self.classes.ref_temp_count = saved;
                    return Ok(None);
                }
            };
            let val = next(system, nodes, n)?;
            if val == NO_NODE || self.classes.ref_temp_count >= 16 {
                self.classes.ref_temp_count = saved;
                return Ok(None);
            }
            self.classes.ref_temps[self.classes.ref_temp_count] = (name, val);
            self.classes.ref_temp_count += 1;
            n = next(system, nodes, val)?;
        }
        Ok(Some((saved, next(system, nodes, v)?)))
    }

    pub fn cpp_expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if !self.cpp {
            return Ok(false);
        }
        if let Some(s) = symbol(system, nodes, index)? {
            let mut ri = self.classes.ref_temp_count;
            while ri > 0 {
                ri -= 1;
                if self.classes.ref_temps[ri].0 == s {
                    let val = self.classes.ref_temps[ri].1;
                    self.expression(system, nodes, val)?;
                    return Ok(true);
                }
            }
            if let Some(i) = self.cpp_cast(&s) {
                let (_, text, length) = self.classes.casts[i];
                self.w(system, b"((")?;
                self.w(system, &text[..length])?;
                self.w(system, b")")?;
                self.write_name(system, &s)?;
                self.w(system, b")")?;
                return Ok(true);
            }
            return Ok(false);
        }
        let f = first(system, nodes, index)?;
        if f == NO_NODE || is_map(system, nodes, index)? || is_vector(system, nodes, index)? {
            return Ok(false);
        }
        if self.cpp_explicit_args(system, nodes, index)? {
            return Ok(true);
        }
        if self.classes.generic_active {
            if is_head(system, nodes, index, b"dependent")? {
                self.cpp_dependent_name(system, nodes, index)?;
                return Ok(true);
            }
            if is_head(system, nodes, index, b"instance")? {
                self.cpp_template_id(system, nodes, index, false)?;
                return Ok(true);
            }
            if is_head(system, nodes, index, b"overload")? {
                self.cpp_overload_name(system, nodes, index)?;
                return Ok(true);
            }
            if is_head(system, nodes, index, b"member")? {
                self.cpp_dependent_member(system, nodes, index)?;
                return Ok(true);
            }
            if self.cpp_pack_expression(system, nodes, index)? {
                return Ok(true);
            }
            if self.cpp_parse_form(system, nodes, index)? {
                return Ok(true);
            }
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => {
                let args = next(system, nodes, f)?;
                return self.cpp_virtual(system, nodes, f, args, NO_NODE);
            }
        };
        let a = child(system, nodes, index, 1)?;
        let w = h.get();
        if self.cpp_closure_expression(system, nodes, w, a)? {
            return Ok(true);
        }
        match w {
            b"let" => {
                if let Some((saved, body)) = self.cpp_ref_temp_let(system, nodes, index)? {
                    let first_body = skip_loc(system, nodes, body)?;
                    if first_body != NO_NODE && skip_after(system, nodes, first_body)? == NO_NODE {
                        let r = self.expression(system, nodes, first_body);
                        self.classes.ref_temp_count = saved;
                        r?;
                        return Ok(true);
                    }
                    self.classes.ref_temp_count = saved;
                }
                Ok(false)
            }
            b"deref" => match symbol(system, nodes, a)? {
                Some(s) if self.cpp_is_lease(&s) && !s.is(b"this") => {
                    self.write_name(system, &s)?;
                    Ok(true)
                }
                None if is_head(system, nodes, a, b"begin")? => {
                    self.cpp_temporary_use(system, nodes, a)
                }
                None if self.cpp_reads_lease(system, nodes, a)? => {
                    self.expression(system, nodes, a)?;
                    Ok(true)
                }
                _ => Ok(false),
            },
            b"borrow" | b"borrow-mut" => {
                self.expression(system, nodes, a)?;
                Ok(true)
            }
            b"satisfies" => {
                self.cpp_template_id(system, nodes, index, false)?;
                Ok(true)
            }
            b"requires" => {
                self.cpp_requires_expression(system, nodes, a)?;
                Ok(true)
            }
            b"concept-and" | b"concept-or" => {
                let rhs = next(system, nodes, a)?;
                self.w(system, b"((")?;
                self.expression(system, nodes, a)?;
                self.w(
                    system,
                    if w == b"concept-and" {
                        b") && ("
                    } else {
                        b") || ("
                    },
                )?;
                self.expression(system, nodes, rhs)?;
                self.w(system, b"))")?;
                Ok(true)
            }
            b"concept-atomic" => {
                self.w(system, b"(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")?;
                Ok(true)
            }
            b"pack-index" => {
                let idx_node = next(system, nodes, a)?;
                self.expression(system, nodes, a)?;
                self.w(system, b"...[")?;
                self.expression(system, nodes, idx_node)?;
                self.w(system, b"]")?;
                Ok(true)
            }
            b"sizeof-pack" | b"fold" | b"expand" => self.cpp_pack_expression(system, nodes, index),
            b"cast.dynamic" | b"cast.static" | b"cast.const" | b"cast.reinterpret" => {
                let kw: &[u8] = match w {
                    b"cast.dynamic" => b"dynamic_cast<",
                    b"cast.static" => b"static_cast<",
                    b"cast.const" => b"const_cast<",
                    _ => b"reinterpret_cast<",
                };
                let expr = next(system, nodes, a)?;
                self.w(system, kw)?;
                let empty = Text::new();
                self.declare(system, nodes, a, &empty)?;
                self.w(system, b">(")?;
                self.expression(system, nodes, expr)?;
                self.w(system, b")")?;
                Ok(true)
            }
            b"typeid" => {
                self.w(system, b"typeid(")?;
                let is_ty = match symbol(system, nodes, a)? {
                    Some(s) => {
                        self.base(s.get()).is_some()
                            || self.classes.class(&s).is_some()
                            || self.is_tag(s.get())
                    }
                    None => {
                        is_head(system, nodes, a, b"ptr")?
                            || is_head(system, nodes, a, b"lease")?
                            || is_head(system, nodes, a, b"rref")?
                            || is_head(system, nodes, a, b"own")?
                    }
                };
                if is_ty {
                    let empty = Text::new();
                    self.declare(system, nodes, a, &empty)?;
                } else {
                    self.expression(system, nodes, a)?;
                }
                self.w(system, b")")?;
                Ok(true)
            }
            b"noexcept-expr" | b"noexcept?" => {
                self.w(system, b"noexcept(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")?;
                Ok(true)
            }
            b"throw" => {
                self.w(system, b"throw")?;
                if a != NO_NODE {
                    self.w(system, b" ")?;
                    self.expression(system, nodes, a)?;
                }
                Ok(true)
            }
            b"rethrow" => {
                self.w(system, b"throw")?;
                Ok(true)
            }
            b"co-await" | b"coro-suspend" => {
                self.w(system, b"(co_await ")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")?;
                Ok(true)
            }
            b"co-yield" => {
                self.w(system, b"(co_yield ")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")?;
                Ok(true)
            }
            b"co-return" => {
                self.w(system, b"co_return")?;
                if a != NO_NODE {
                    self.w(system, b" ")?;
                    self.expression(system, nodes, a)?;
                }
                Ok(true)
            }
            b"coro-resume" | b"coro-destroy" | b"coro-done?" | b"coro-promise" => {
                let m: &[u8] = match w {
                    b"coro-resume" => b").resume()",
                    b"coro-destroy" => b").destroy()",
                    b"coro-done?" => b").done()",
                    _ => b").promise()",
                };
                self.w(system, b"(")?;
                self.expression(system, nodes, a)?;
                self.w(system, m)?;
                Ok(true)
            }
            b"coro-create" => {
                let second = next(system, nodes, a)?;
                if second != NO_NODE {
                    self.w(system, b"std::coroutine_handle<")?;
                    let empty = Text::new();
                    self.declare(system, nodes, a, &empty)?;
                    self.w(system, b">::from_promise(")?;
                    self.expression(system, nodes, second)?;
                    self.w(system, b")")?;
                } else {
                    self.w(system, b"std::coroutine_handle<>::from_address(")?;
                    self.expression(system, nodes, a)?;
                    self.w(system, b")")?;
                }
                Ok(true)
            }
            b"member-access" => {
                let pm = next(system, nodes, a)?;
                self.w(system, b"((")?;
                if is_head(system, nodes, a, b"deref")? {
                    let p = child(system, nodes, a, 1)?;
                    self.expression(system, nodes, p)?;
                    self.w(system, b")->*(")?;
                } else {
                    self.expression(system, nodes, a)?;
                    self.w(system, b").*(")?;
                }
                self.expression(system, nodes, pm)?;
                self.w(system, b"))")?;
                Ok(true)
            }
            b"member-call" => {
                let pmf = next(system, nodes, a)?;
                let args = next(system, nodes, pmf)?;
                self.w(system, b"(((")?;
                if is_head(system, nodes, a, b"deref")? {
                    let p = child(system, nodes, a, 1)?;
                    self.expression(system, nodes, p)?;
                    self.w(system, b")->*(")?;
                } else {
                    self.expression(system, nodes, a)?;
                    self.w(system, b").*(")?;
                }
                self.expression(system, nodes, pmf)?;
                self.w(system, b"))(")?;
                let mut cur = args;
                let mut ai = 0;
                while cur != NO_NODE {
                    if ai > 0 {
                        self.w(system, b", ")?;
                    }
                    self.expression(system, nodes, cur)?;
                    cur = next(system, nodes, cur)?;
                    ai += 1;
                }
                self.w(system, b"))")?;
                Ok(true)
            }
            b"forward" => {
                let second = next(system, nodes, a)?;
                if second != NO_NODE {
                    self.w(system, b"std::forward<")?;
                    let empty = Text::new();
                    self.declare(system, nodes, a, &empty)?;
                    self.w(system, b">(")?;
                    self.expression(system, nodes, second)?;
                    self.w(system, b")")?;
                } else {
                    self.w(system, b"std::forward<decltype(")?;
                    self.expression(system, nodes, a)?;
                    self.w(system, b")>(")?;
                    self.expression(system, nodes, a)?;
                    self.w(system, b")")?;
                }
                Ok(true)
            }
            b"borrow-rref" => {
                self.w(system, b"std::move(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")?;
                Ok(true)
            }
            b"spaceship" => {
                let rhs = next(system, nodes, a)?;
                self.w(system, b"(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b" <=> ")?;
                self.expression(system, nodes, rhs)?;
                self.w(system, b")")?;
                Ok(true)
            }
            b"lambda" => {
                self.cpp_first_class_lambda(system, nodes, a)?;
                Ok(true)
            }
            b"make" if self.in_generic_body() && next(system, nodes, a)? == NO_NODE => {
                let empty = Text::new();
                self.declare(system, nodes, a, &empty)?;
                self.w(system, b"()")?;
                Ok(true)
            }
            b"set!" => {
                let i = match symbol(system, nodes, a)? {
                    Some(s) => match self.cpp_cast(&s) {
                        Some(i) => i,
                        None => return Ok(false),
                    },
                    None => return Ok(false),
                };
                let (n, _, _) = self.classes.casts[i];
                let (text, length) = self.classes.cpp_types[i];
                self.w(system, b"(")?;
                self.write_name(system, &n)?;
                self.w(system, b" = ((")?;
                self.w(system, &text[..length])?;
                self.w(system, b")")?;
                let v = next(system, nodes, a)?;
                self.expression(system, nodes, v)?;
                self.w(system, b"))")?;
                Ok(true)
            }
            b"move" => {
                self.w(system, b"std::move(")?;
                self.expression(system, nodes, a)?;
                self.w(system, b")")?;
                Ok(true)
            }
            b"field" => {
                if let Some(fnm) = field_name(system, nodes, index)?
                    && is_base_field(&fnm)
                {
                    self.expression(system, nodes, a)?;
                    return Ok(true);
                }
                Ok(false)
            }
            b"addr-of" => {
                let mut x = a;
                let mut based = false;
                while let Some(fnm) = field_name(system, nodes, x)?
                    && is_base_field(&fnm)
                {
                    x = child(system, nodes, x, 1)?;
                    based = true;
                }
                if based {
                    if is_head(system, nodes, x, b"deref")? {
                        let e = child(system, nodes, x, 1)?;
                        self.expression(system, nodes, e)?;
                    } else {
                        self.w(system, b"(&")?;
                        self.expression(system, nodes, x)?;
                        self.w(system, b")")?;
                    }
                    return Ok(true);
                }
                Ok(false)
            }
            b"begin" => self.cpp_begin(system, nodes, a),
            b"cap-alloc" | b"uninit" => Err(self.uncovered(&[b"`", w, b"` here"])),
            _ => {
                if !is_cxx(&h) {
                    return Ok(false);
                }
                let d = self.demangled(&h)?;
                if d.closure().is_some()
                    && (is_head(system, nodes, a, b"addr-of")?
                        || is_head(system, nodes, a, b"borrow")?
                        || is_head(system, nodes, a, b"borrow-mut")?)
                {
                    let x = child(system, nodes, a, 1)?;
                    self.expression(system, nodes, x)?;
                    let rest = next(system, nodes, a)?;
                    self.cpp_arguments(system, nodes, rest, &d)?;
                    return Ok(true);
                }
                let member = d.kind == INSTANCE
                    && (self.classes.class(&d.scope).is_some() || has_byte(d.scope.get(), b'<'));
                match d.kind {
                    FREE | INSTANCE if !member => {
                        let mut t = self.cpp_called(&d, index);
                        if !d.scope.is_empty() {
                            t = self.cpp_relative(d.scope.get(), t.get());
                        }
                        self.w(system, t.get())?;
                        self.cpp_arguments(system, nodes, a, &d)?;
                    }
                    METHOD | INSTANCE => {
                        if !member && self.cpp_operator_call(system, nodes, a, &d)? {
                            return Ok(true);
                        }
                        let mut is_static_call = false;
                        let mut mi = 0;
                        while mi < self.classes.method_count {
                            if self.classes.methods[mi].name == h {
                                is_static_call = self.classes.methods[mi].static_;
                                break;
                            }
                            mi += 1;
                        }
                        if !is_static_call && d.kind == METHOD && !d.constant {
                            let mut argc = 0usize;
                            let mut ac = a;
                            while ac != NO_NODE {
                                argc += 1;
                                ac = next(system, nodes, ac)?;
                            }
                            if argc == d.param_count {
                                is_static_call = true;
                            }
                        }
                        if is_static_call {
                            let cls_use = self.cpp_class_use(&d.class);
                            self.w(system, cls_use.get())?;
                            self.w(system, b"::")?;
                            if member {
                                let t = self.cpp_called(&d, index);
                                self.w(system, t.get())?;
                            } else {
                                self.w(system, d.name.get())?;
                            }
                            self.cpp_arguments(system, nodes, a, &d)?;
                            return Ok(true);
                        }
                        if d.name.get().starts_with(b"operator ")
                            && next(system, nodes, a)? == NO_NODE
                        {
                            let object = is_head(system, nodes, a, b"addr-of")?
                                || is_head(system, nodes, a, b"borrow")?
                                || is_head(system, nodes, a, b"borrow-mut")?;
                            let x = if object {
                                child(system, nodes, a, 1)?
                            } else {
                                a
                            };
                            self.w(system, b"static_cast<")?;
                            self.w(system, &d.name.get()[9..])?;
                            self.w(system, b">(")?;
                            if !object {
                                self.w(system, b"*")?;
                            }
                            self.expression(system, nodes, x)?;
                            self.w(system, b")")?;
                            return Ok(true);
                        }
                        let object = is_head(system, nodes, a, b"addr-of")?
                            || is_head(system, nodes, a, b"borrow")?
                            || is_head(system, nodes, a, b"borrow-mut")?;
                        let x = if object {
                            child(system, nodes, a, 1)?
                        } else {
                            a
                        };
                        let simple = symbol(system, nodes, x)?.is_some();
                        if !simple {
                            self.w(system, b"(")?;
                        }
                        self.expression(system, nodes, x)?;
                        if !simple {
                            self.w(system, b")")?;
                        }
                        self.w(system, if object { b"." } else { b"->" })?;
                        if member {
                            let t = self.cpp_called(&d, index);
                            self.w(system, t.get())?;
                        } else {
                            self.w(system, d.name.get())?;
                        }
                        let rest = next(system, nodes, a)?;
                        self.cpp_arguments(system, nodes, rest, &d)?;
                    }
                    _ => return Err(self.uncovered(&[b"a constructor or destructor called here"])),
                }
                Ok(true)
            }
        }
    }

    fn cpp_range_for(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
    ) -> Result<bool, Fault> {
        let e = match made_binding(system, nodes, c, b":cpp/range-for")? {
            Some((_, e)) => e,
            None => return Ok(false),
        };
        let mut expr = e;
        if is_head(system, nodes, expr, b"the")? {
            expr = after_child(system, nodes, expr)?;
        }
        if is_head(system, nodes, expr, b"borrow-mut")? || is_head(system, nodes, expr, b"borrow")?
        {
            expr = child(system, nodes, expr, 1)?;
        }
        let begin = {
            let rest = after_child(system, nodes, c)?;
            only_item(system, nodes, rest)?
        };
        if made_binding(system, nodes, begin, b"")?.is_none() {
            return Ok(false);
        }
        let mut end = {
            let rest = after_child(system, nodes, begin)?;
            only_item(system, nodes, rest)?
        };
        if made_binding(system, nodes, end, b"")?.is_none() {
            end = begin;
        }
        let mut lp = {
            let rest = after_child(system, nodes, end)?;
            only_item(system, nodes, rest)?
        };
        if is_head(system, nodes, lp, b"begin")? {
            let items = child(system, nodes, lp, 1)?;
            lp = only_item(system, nodes, items)?;
        }
        if !is_head(system, nodes, lp, b"while")? {
            return Ok(false);
        }
        let block = after_child(system, nodes, lp)?;
        if !is_head(system, nodes, block, b"begin")? {
            return Ok(false);
        }
        let items = child(system, nodes, block, 1)?;
        let mut element = only_item(system, nodes, items)?;
        while is_head(system, nodes, element, b"begin")? {
            let inner = child(system, nodes, element, 1)?;
            element = only_item(system, nodes, inner)?;
        }
        if !is_mut_let(system, nodes, element)? {
            return Ok(false);
        }
        let v = child(system, nodes, element, 1)?;
        let b0 = first(system, nodes, v)?;
        let value = next(system, nodes, b0)?;
        let (name_at, _) = binding_name(system, nodes, b0)?;
        let x = match symbol(system, nodes, name_at)? {
            Some(x) if next(system, nodes, value)? == NO_NODE => x,
            _ => return Ok(false),
        };
        let saved = self.rename_count;
        let n = self.cname(&x)?;
        self.w(system, b"for (")?;
        let mut t = NO_NODE;
        if is_head(system, nodes, value, b"the")? {
            t = child(system, nodes, value, 1)?;
        } else if is_head(system, nodes, value, b"index")? && is_head(system, nodes, e, b"the")? {
            let lease = child(system, nodes, e, 1)?;
            if is_head(system, nodes, lease, b"lease")? {
                let array = child(system, nodes, lease, 2)?;
                if is_head(system, nodes, array, b"array")? {
                    t = child(system, nodes, array, 1)?;
                }
            }
        }
        if t != NO_NODE {
            let mut d = Text::new();
            d.put(n.get());
            self.declare(system, nodes, t, &d)?;
        } else {
            self.w(system, b"auto ")?;
            self.w(system, n.get())?;
        }
        self.w(system, b" : ")?;
        self.expression(system, nodes, expr)?;
        self.w(system, b") ")?;
        let body = skip_after(system, nodes, v)?;
        let single = only_item(system, nodes, body)?;
        let tail = self.tail_value;
        self.tail_value = false;
        let r = if single != NO_NODE && !is_mut_let(system, nodes, single)? {
            self.statement(system, nodes, single)
        } else {
            match self.w(system, b"{\n") {
                Ok(()) => match self.items(system, nodes, body, false, false) {
                    Ok(()) => self.w(system, b"}"),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            }
        };
        self.tail_value = tail;
        self.rename_count = saved;
        r?;
        self.w(system, b"\n")?;
        Ok(true)
    }

    fn cpp_structured_binding(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
        top: bool,
        returns: bool,
        flat: bool,
    ) -> Result<bool, Fault> {
        let (hidden, e) = match made_binding(system, nodes, c, b":cpp/binding")? {
            Some(b) => b,
            None => return Ok(false),
        };
        let mut value = e;
        let mut reference = false;
        let mut constant = false;
        if is_head(system, nodes, value, b"the")? {
            let t = child(system, nodes, value, 1)?;
            reference = is_head(system, nodes, t, b"lease")?;
            constant = is_head(system, nodes, t, b"const")?;
            value = skip_after(system, nodes, t)?;
        }
        if reference
            && (is_head(system, nodes, value, b"borrow-mut")?
                || is_head(system, nodes, value, b"borrow")?)
        {
            value = child(system, nodes, value, 1)?;
        }
        let mut names = [Name::new(); 8];
        let mut count = 0;
        let mut rest = after_child(system, nodes, c)?;
        if flat {
            let t = flat_tagbody(system, nodes, rest)?;
            if t == NO_NODE {
                return Ok(false);
            }
            rest = child(system, nodes, t, 1)?;
        }
        loop {
            let item = only_item(system, nodes, rest)?;
            if item == NO_NODE || !is_mut_let(system, nodes, item)? || count == 8 {
                break;
            }
            let name = match bound_into(system, nodes, item, &hidden)? {
                Some(n) => n,
                None => break,
            };
            names[count] = name;
            count += 1;
            self.cpp_lease(name);
            rest = after_child(system, nodes, item)?;
            if flat {
                let t = flat_tagbody(system, nodes, rest)?;
                if t == NO_NODE {
                    return Err(self.uncovered(&[
                        b"export: a flat function's reference not over a `tagbody`",
                    ]));
                }
                rest = child(system, nodes, t, 1)?;
            }
        }
        if count == 0 {
            return Ok(false);
        }
        let saved = self.rename_count;
        self.w(system, if constant { b"const auto " } else { b"auto " })?;
        if reference {
            self.w(system, b"&")?;
        }
        self.w(system, b"[")?;
        let mut i = 0;
        while i < count {
            if i > 0 {
                self.w(system, b", ")?;
            }
            let n = self.cname(&names[i])?;
            self.w(system, n.get())?;
            i += 1;
        }
        self.w(system, b"] = ")?;
        self.expression(system, nodes, value)?;
        self.w(system, b";\n")?;
        let r = if flat {
            self.tagbody_items(system, nodes, rest)
        } else {
            self.items(system, nodes, rest, top, returns)
        };
        self.rename_count = saved;
        r?;
        Ok(true)
    }

    pub fn cpp_flat_let(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
    ) -> Result<bool, Fault> {
        let t = flat_tagbody_of(system, nodes, c)?;
        if !self.cpp || t == NO_NODE {
            return Ok(false);
        }
        let v = child(system, nodes, c, 1)?;
        let b0 = first(system, nodes, v)?;
        let (name_at, _) = binding_name(system, nodes, b0)?;
        let mut pending = false;
        if let Some(n) = symbol(system, nodes, name_at)? {
            let mut k = 0;
            while k < self.bound_count {
                pending |= self.bound_names[k] == n;
                k += 1;
            }
        }
        let braces = !pending && skip_after(system, nodes, c)? != NO_NODE;
        if braces {
            self.w(system, b"{\n")?;
        }
        let r = self.cpp_flat_let_in(system, nodes, c, t);
        if braces {
            self.w(system, b"}\n")?;
        }
        r?;
        Ok(true)
    }

    fn cpp_flat_let_in(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: u32,
        t: u32,
    ) -> Result<(), Fault> {
        if self.cpp_structured_binding(system, nodes, c, false, false, true)? {
            return Ok(());
        }
        let flat = self.flat;
        self.flat = NO_NODE;
        let saved = self.rename_count;
        let v = child(system, nodes, c, 1)?;
        let r = self.bindings(system, nodes, v, false);
        self.flat = flat;
        let r = match r {
            Ok(()) => {
                let items = child(system, nodes, t, 1)?;
                self.tagbody_items(system, nodes, items)
            }
            Err(e) => Err(e),
        };
        self.rename_count = saved;
        r
    }

    pub fn cpp_flat_bound(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        n: u32,
        hidden: &Name,
    ) -> Result<(Option<Name>, u32), Fault> {
        let t = flat_tagbody_of(system, nodes, n)?;
        if t == NO_NODE {
            return Ok((None, NO_NODE));
        }
        match bound_into(system, nodes, n, hidden)? {
            Some(name) => {
                self.cpp_lease(name);
                Ok((Some(name), child(system, nodes, t, 1)?))
            }
            None => Ok((None, NO_NODE)),
        }
    }

    fn cpp_temporary_use(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        begin: u32,
    ) -> Result<bool, Fault> {
        let a = child(system, nodes, begin, 1)?;
        let call = skip_loc(system, nodes, a)?;
        if call == NO_NODE {
            return Ok(false);
        }
        let last = skip_after(system, nodes, call)?;
        if last == NO_NODE
            || skip_after(system, nodes, last)? != NO_NODE
            || !is_head(system, nodes, last, b"addr-of")?
        {
            return Ok(false);
        }
        match symbol_at(system, nodes, last, 1)? {
            Some(t) if is_temporary(&t) => self.cpp_temporary_call(system, nodes, call, &t),
            _ => Ok(false),
        }
    }

    fn cpp_temporary_call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        call: u32,
        t: &Name,
    ) -> Result<bool, Fault> {
        let ctor = match head(system, nodes, call)? {
            Some(f) if is_cxx(&f) => f,
            _ => return Ok(false),
        };
        let this = child(system, nodes, call, 1)?;
        if !(is_head(system, nodes, this, b"addr-of")?
            || is_head(system, nodes, this, b"borrow-mut")?)
            || symbol_at(system, nodes, this, 1)? != Some(*t)
        {
            return Ok(false);
        }
        let args = next(system, nodes, this)?;
        if t.get().starts_with(COPY) {
            let x = skip_loc(system, nodes, args)?;
            if is_head(system, nodes, x, b"borrow")? {
                let inner = child(system, nodes, x, 1)?;
                self.expression(system, nodes, inner)?;
            } else {
                self.expression(system, nodes, x)?;
            }
            return Ok(true);
        }
        let d = self.demangled(&ctor)?;
        if d.kind != CONSTRUCTOR {
            return Ok(false);
        }
        let spelled = self.cpp_class_use(&d.class);
        self.w(system, spelled.get())?;
        self.cpp_arguments(system, nodes, args, &d)?;
        Ok(true)
    }

    fn cpp_lambda_body(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        d: &Demangled,
        closure: &Name,
    ) -> Result<(), Fault> {
        if self.classes.lambda(closure).is_some() {
            return Ok(());
        }
        if self.classes.lambda_count == LAMBDAS {
            return Err(Fault::new(b"R010", b"more than 64 lambdas"));
        }
        let saved = self.capture_start();
        self.classes.lambda_current = *closure;
        let r = self.cpp_lambda_text(system, nodes, name, d);
        let range = self.capture_end(saved);
        self.classes.lambda_active = false;
        self.classes.lambda_current = Name::new();
        r?;
        self.classes.lambdas[self.classes.lambda_count] = (*closure, range.0, range.1);
        self.classes.lambda_count += 1;
        Ok(())
    }

    fn cpp_lambda_text(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        d: &Demangled,
    ) -> Result<(), Fault> {
        let (params, result, body) = self.defun_parts(system, nodes)?;
        let generic = d.kind == INSTANCE || d.argument_count > 0;
        self.cpp_function(name);
        let mut t = Text::new();
        self.cpp_parameters(system, nodes, params, d, 1, &mut t)?;
        if generic {
            t.clear();
            self.cpp_auto_parameters(system, nodes, params, d, &mut t)?;
        }
        self.w(system, b"(")?;
        self.w(system, t.get())?;
        self.w(system, b")")?;
        if !d.constant {
            self.w(system, b" mutable")?;
        }
        let map = child(system, nodes, 0, 2)?;
        let key = if is_map(system, nodes, map)? {
            lookup(system, nodes, map, b":cpp/auto")?
        } else {
            NO_NODE
        };
        let mut auto = [0u8; 8];
        let auto_ref = key != NO_NODE
            && crate::typing::source::bytes(system, nodes, key, &mut auto)? == Some(3)
            && &auto[..3] == b"ref";
        if auto_ref {
            let mode = child(system, nodes, result, 1)?;
            let read = symbol(system, nodes, mode)? == Name::from(b"read");
            self.w(
                system,
                if read {
                    b" -> const auto &" as &[u8]
                } else {
                    b" -> auto &"
                },
            )?;
        } else if !generic {
            self.w(system, b" -> ")?;
            let empty = Text::new();
            self.declare(system, nodes, result, &empty)?;
        }
        let returns = match symbol(system, nodes, result)? {
            Some(s) => !s.is(b"unit") && !s.is(b"never") && !s.is(b"void"),
            None => true,
        };
        self.w(system, b" {\n")?;
        let mut ni = 0;
        while ni < self.classes.class_count {
            let nc = self.classes.classes[ni];
            if nc.enclosing == *name && nc.nested_length > 0 {
                self.arena_write(system, nc.nested_start, nc.nested_length)?;
            }
            ni += 1;
        }
        self.classes.lambda_active = true;
        self.items(system, nodes, body, true, returns)?;
        self.classes.lambda_active = false;
        self.w(system, b"}")?;
        self.function = Name::new();
        Ok(())
    }

    fn cpp_auto_parameters(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
        d: &Demangled,
        t: &mut Text,
    ) -> Result<(), Fault> {
        let mut p = first(system, nodes, params)?;
        let mut i = 0;
        let mut k = 0;
        while p != NO_NODE {
            let ty = next(system, nodes, p)?;
            let s = match symbol(system, nodes, p)? {
                Some(s) => s,
                None => return Err(self.uncovered(&[b"a parameter without a name"])),
            };
            let mut after = next(system, nodes, ty)?;
            let mut auto = false;
            let mut forward = false;
            if after != NO_NODE && is_map(system, nodes, after)? {
                let v = lookup(system, nodes, after, b":cpp/auto")?;
                auto = v != NO_NODE;
                forward = match symbol(system, nodes, v)? {
                    Some(s) => s.is(b":forward"),
                    None => false,
                };
                after = next(system, nodes, after)?;
            }
            if i >= 1 {
                if k > 0 {
                    t.put(b", ");
                }
                if auto {
                    let mut lease = Name::new();
                    if is_head(system, nodes, ty, b"lease")?
                        && let Some(m) = symbol_at(system, nodes, ty, 1)?
                    {
                        lease = m;
                    }
                    let spelling: &[u8] = if forward {
                        b"auto &&"
                    } else if lease.is(b"read") {
                        b"const auto &"
                    } else if lease.is(b"write") {
                        b"auto &"
                    } else {
                        b"auto"
                    };
                    t.put(spelling);
                } else {
                    if k >= d.param_count {
                        return Err(self.uncovered(&[b"a C++ name with fewer parameters"]));
                    }
                    t.put(d.param(k));
                }
                t.put(b" ");
                let c = self.cname(&s)?;
                t.put(c.get());
                k += 1;
            }
            i += 1;
            p = after;
        }
        Ok(())
    }

    fn cpp_closure_expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        w: &[u8],
        a: u32,
    ) -> Result<bool, Fault> {
        if w == b"make"
            && let Some(c) = symbol(system, nodes, a)?
            && c.get().starts_with(crate::cpp::lambdas::LAMBDA)
        {
            let map = next(system, nodes, a)?;
            return self.cpp_lambda_use(system, nodes, &c, map);
        }
        if !self.classes.lambda_active {
            return Ok(false);
        }
        if w == b"addr-of" && is_head(system, nodes, a, b"field")? {
            let inner = child(system, nodes, a, 1)?;
            if let Some(x) = self.closure_field(system, nodes, inner)?
                && x.is(crate::cpp::lambdas::SELF)
            {
                self.w(system, b"this")?;
                return Ok(true);
            }
        }
        if w == b"field" {
            if let Some(x) = self.closure_field(system, nodes, a)? {
                if x.is(crate::cpp::lambdas::SELF) {
                    self.w(system, b"(*this)")?;
                } else if x.is(crate::cpp::lambdas::THIS) {
                    self.w(system, b"this")?;
                } else {
                    let n = self.cname(&x)?;
                    self.w(system, n.get())?;
                }
                return Ok(true);
            }
            return Ok(false);
        }
        if w == b"deref" && is_head(system, nodes, a, b"field")? {
            let inner = child(system, nodes, a, 1)?;
            if let Some(x) = self.closure_field(system, nodes, inner)?
                && !x.is(crate::cpp::lambdas::THIS)
                && self.classes.by_reference(&self.classes.lambda_current, &x)
            {
                let n = self.cname(&x)?;
                self.w(system, n.get())?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn closure_field(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
    ) -> Result<Option<Name>, Fault> {
        if !is_head(system, nodes, a, b"deref")? {
            return Ok(None);
        }
        match symbol_at(system, nodes, a, 1)? {
            Some(t) if t.is(b"this") => {}
            _ => return Ok(None),
        }
        let f = next(system, nodes, a)?;
        symbol(system, nodes, f)
    }

    fn cpp_lambda_use(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        c: &Name,
        map: u32,
    ) -> Result<bool, Fault> {
        let row = match self.classes.lambda(c) {
            Some(r) => r,
            None => {
                return Err(self.uncovered(&[
                    b"a lambda whose `operator()` is not written before it (`",
                    c.get(),
                    b"`)",
                ]));
            }
        };
        self.w(system, b"[")?;
        let mut k = if map != NO_NODE && is_map(system, nodes, map)? {
            first(system, nodes, map)?
        } else {
            NO_NODE
        };
        let mut count = 0;
        while k != NO_NODE {
            let v = next(system, nodes, k)?;
            let key = match symbol(system, nodes, k)? {
                Some(s) if s.get().len() > 1 => s,
                _ => return Err(self.uncovered(&[b"a closure's capture that is not a keyword"])),
            };
            let field = match Name::from(&key.get()[1..]) {
                Some(f) => f,
                None => return Err(Fault::new(b"R010", b"a name too long")),
            };
            if count > 0 {
                self.w(system, b", ")?;
            }
            count += 1;
            if field.is(crate::cpp::lambdas::THIS) || field.is(crate::cpp::lambdas::SELF) {
                self.w(
                    system,
                    if field.is(crate::cpp::lambdas::SELF) {
                        b"*this" as &[u8]
                    } else {
                        b"this"
                    },
                )?;
                k = next(system, nodes, v)?;
                continue;
            }
            let n = self.cname(&field)?;
            let mut value = v;
            if self.classes.by_reference(c, &field) {
                if !is_head(system, nodes, v, b"addr-of")? {
                    return Err(self.uncovered(&[
                        b"a by-reference capture not given an address (`",
                        field.get(),
                        b"`)",
                    ]));
                }
                self.w(system, b"&")?;
                value = child(system, nodes, v, 1)?;
            }
            self.w(system, n.get())?;
            if is_head(system, nodes, value, b"begin")? {
                let call = child(system, nodes, value, 1)?;
                let borrowed = child(system, nodes, call, 3)?;
                if is_head(system, nodes, call, b"call")?
                    && is_head(system, nodes, borrowed, b"borrow")?
                {
                    value = child(system, nodes, borrowed, 1)?;
                }
            }
            let mut named = value;
            if is_head(system, nodes, named, b"deref")? {
                named = child(system, nodes, named, 1)?;
            }
            if symbol(system, nodes, named)? != Some(field) {
                self.w(system, b" = ")?;
                self.expression(system, nodes, value)?;
            }
            k = next(system, nodes, v)?;
        }
        self.w(system, b"]")?;
        let (_, start, end) = self.classes.lambdas[row];
        let mut i = start;
        while i < end {
            let n = if end - i > 1024 { 1024 } else { end - i };
            self.arena_write(system, i, n)?;
            i += n;
        }
        Ok(true)
    }

    fn cpp_closure_record(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
    ) -> Result<(), Fault> {
        let mut part = child(system, nodes, 0, 2)?;
        if part != NO_NODE && is_map(system, nodes, part)? {
            part = next(system, nodes, part)?;
        }
        if part == NO_NODE || !is_vector(system, nodes, part)? {
            return Ok(());
        }
        let mut f = first(system, nodes, part)?;
        while f != NO_NODE {
            let field = symbol(system, nodes, f)?;
            let ty = next(system, nodes, f)?;
            let mut after = next(system, nodes, ty)?;
            if after != NO_NODE && is_map(system, nodes, after)? {
                let v = lookup(system, nodes, after, b":cpp/capture")?;
                if let Some(x) = field
                    && let Some(how) = symbol(system, nodes, v)?
                    && how.is(b":ref")
                {
                    if self.classes.reference_count == REFERENCES {
                        return Err(Fault::new(b"R010", b"more than 128 by-reference captures"));
                    }
                    self.classes.references[self.classes.reference_count] = (*name, x);
                    self.classes.reference_count += 1;
                }
                after = next(system, nodes, after)?;
            }
            f = after;
        }
        Ok(())
    }

    fn cpp_operator_call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
        d: &Demangled,
    ) -> Result<bool, Fault> {
        let name = d.name.get();
        let subscript = name == b"operator[]";
        if !subscript && (name.len() <= 8 || &name[..8] != b"operator" || !is_infix(&name[8..])) {
            return Ok(false);
        }
        if !is_head(system, nodes, a, b"addr-of")?
            && !is_head(system, nodes, a, b"borrow-mut")?
            && !is_head(system, nodes, a, b"borrow")?
        {
            return Ok(false);
        }
        let right = skip_after(system, nodes, a)?;
        if right == NO_NODE || skip_after(system, nodes, right)? != NO_NODE {
            return Ok(false);
        }
        let x = child(system, nodes, a, 1)?;
        if subscript {
            self.expression(system, nodes, x)?;
            self.w(system, b"[")?;
            self.expression(system, nodes, right)?;
            self.w(system, b"]")?;
            return Ok(true);
        }
        self.w(system, b"(")?;
        self.expression(system, nodes, x)?;
        self.w(system, b" ")?;
        self.w(system, &name[8..])?;
        self.w(system, b" ")?;
        self.expression(system, nodes, right)?;
        self.w(system, b")")?;
        Ok(true)
    }

    fn cpp_cast(&self, s: &Name) -> Option<usize> {
        let mut i = 0;
        while i < self.rename_count {
            if self.renames[i].0 == *s {
                return None;
            }
            i += 1;
        }
        let mut i = 0;
        while i < self.classes.cast_count {
            if self.classes.casts[i].0 == *s {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn cpp_virtual(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        f: u32,
        args: u32,
        receiver: u32,
    ) -> Result<bool, Fault> {
        let m = match field_name(system, nodes, f)? {
            Some(m) => m,
            None => return Ok(false),
        };
        let table = child(system, nodes, f, 1)?;
        if !is_head(system, nodes, table, b"deref")? {
            return Ok(false);
        }
        let mut vptr = child(system, nodes, table, 1)?;
        let vptr_cast = is_head(system, nodes, vptr, b"cast")?;
        if vptr_cast {
            vptr = child(system, nodes, vptr, 2)?;
        }
        if field_name(system, nodes, vptr)? != Name::from(b"__vptr") || args == NO_NODE {
            return Ok(false);
        }
        if m.is(b"__destructor") {
            return Err(self.uncovered(&[b"a virtual destructor called outside `delete`"]));
        }
        let recv = if receiver != NO_NODE {
            receiver
        } else if vptr_cast && is_head(system, nodes, args, b"cast")? {
            child(system, nodes, args, 2)?
        } else {
            args
        };
        self.w(system, b"(")?;
        self.expression(system, nodes, recv)?;
        self.w(system, b")->")?;
        let n = self.cname(&m)?;
        self.w(system, n.get())?;
        let rest = next(system, nodes, args)?;
        let none = Demangled::new();
        self.cpp_arguments(system, nodes, rest, &none)?;
        Ok(true)
    }

    fn cpp_begin(&mut self, system: &mut System, nodes: &mut Nodes, a: u32) -> Result<bool, Fault> {
        let inner = skip_loc(system, nodes, a)?;
        if inner == NO_NODE || skip_after(system, nodes, inner)? != NO_NODE {
            return Ok(false);
        }
        if let Some(body) = temporaries_let(system, nodes, inner)? {
            let after = skip_after(system, nodes, body)?;
            if after != NO_NODE
                && is_head(system, nodes, after, b"move")?
                && let Some(t) = symbol_at(system, nodes, after, 1)?
                && skip_after(system, nodes, after)? == NO_NODE
            {
                return self.cpp_temporary_call(system, nodes, body, &t);
            }
            if after != NO_NODE {
                return Ok(false);
            }
            self.expression(system, nodes, body)?;
            return Ok(true);
        }
        if let Some((_, value, call)) = hidden_let(system, nodes, inner, b"__cap_this")? {
            let f = first(system, nodes, call)?;
            let receiver = untyped(system, nodes, value)?;
            let args = next(system, nodes, f)?;
            return self.cpp_virtual(system, nodes, f, args, receiver);
        }
        let (_, value, call) = match hidden_let(system, nodes, inner, b"__cap_new")? {
            Some(x) => x,
            None => return Ok(false),
        };
        let ty = child(system, nodes, value, 1)?;
        let owned = is_head(system, nodes, ty, b"own")?;
        let class = match symbol_at(system, nodes, ty, 1)? {
            Some(s) => s,
            None => return Err(self.uncovered(&[b"`new` of something not a class"])),
        };
        let mut d = Demangled::new();
        let mut args = NO_NODE;
        if let Some(h) = head(system, nodes, call)?
            && is_cxx(&h)
        {
            d = self.demangled(&h)?;
            args = child(system, nodes, call, 2)?;
        }
        if owned {
            self.w(system, b"std::make_unique<")?;
            let inner = child(system, nodes, ty, 1)?;
            let empty = Text::new();
            self.declare(system, nodes, inner, &empty)?;
            self.w(system, b">")?;
            if is_head(system, nodes, call, b"set!")? {
                let place = child(system, nodes, call, 1)?;
                if is_head(system, nodes, place, b"deref")? {
                    let v = next(system, nodes, place)?;
                    self.w(system, b"(")?;
                    self.expression(system, nodes, v)?;
                    self.w(system, b")")?;
                    return Ok(true);
                }
            }
            self.cpp_arguments(system, nodes, args, &d)?;
            return Ok(true);
        }
        self.w(system, b"new ")?;
        if let Some(prim) = parse_type_name(class.get()) {
            self.w(system, prim)?;
        } else {
            let inner = child(system, nodes, ty, 1)?;
            let empty = Text::new();
            let saved = self.capture_start();
            let r = self.declare(system, nodes, inner, &empty);
            let range = self.capture_end(saved);
            r?;
            let spelled_ty = &self.arena[range.0..range.1];
            if spelled_ty == class.get() {
                self.arena_length = range.0;
                let spelled = self.cpp_class_use(&class);
                self.w(system, spelled.get())?;
            } else {
                let mut copy = Text::new();
                copy.put(spelled_ty);
                self.arena_length = range.0;
                self.w(system, copy.get())?;
            }
        }
        if is_head(system, nodes, call, b"set!")? {
            let place = child(system, nodes, call, 1)?;
            if is_head(system, nodes, place, b"deref")? {
                let v = next(system, nodes, place)?;
                self.w(system, b"(")?;
                self.expression(system, nodes, v)?;
                self.w(system, b")")?;
                return Ok(true);
            }
        }
        if skip_loc(system, nodes, args)? != NO_NODE {
            self.cpp_arguments(system, nodes, args, &d)?;
        }
        Ok(true)
    }
}

fn parse_type_name(w: &[u8]) -> Option<&'static [u8]> {
    const NAMES: [(&[u8], &[u8]); 20] = [
        (b"void", b"void"),
        (b"char", b"char"),
        (b"signed-char", b"signed char"),
        (b"unsigned-char", b"unsigned char"),
        (b"short", b"short"),
        (b"unsigned-short", b"unsigned short"),
        (b"int", b"int"),
        (b"unsigned", b"unsigned"),
        (b"long", b"long"),
        (b"unsigned-long", b"unsigned long"),
        (b"long-long", b"long long"),
        (b"unsigned-long-long", b"unsigned long long"),
        (b"float", b"float"),
        (b"double", b"double"),
        (b"long-double", b"long double"),
        (b"_Bool", b"bool"),
        (b"wchar_t", b"wchar_t"),
        (b"char8_t", b"char8_t"),
        (b"char16_t", b"char16_t"),
        (b"char32_t", b"char32_t"),
    ];
    let mut i = 0;
    while i < NAMES.len() {
        if NAMES[i].0 == w {
            return Some(NAMES[i].1);
        }
        i += 1;
    }
    None
}

fn is_temporary(name: &Name) -> bool {
    name.get().starts_with(TEMPORARY) || name.get().starts_with(COPY)
}

pub(crate) fn made_binding_key(
    system: &mut System,
    nodes: &mut Nodes,
    b: u32,
) -> Result<bool, Fault> {
    Ok(binding_key(system, nodes, b, b":cpp/binding")? != NO_NODE)
}

fn made_binding(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    key: &[u8],
) -> Result<Option<(Name, u32)>, Fault> {
    if index == NO_NODE || !is_mut_let(system, nodes, index)? {
        return Ok(None);
    }
    let v = child(system, nodes, index, 1)?;
    let b0 = first(system, nodes, v)?;
    let e = next(system, nodes, b0)?;
    if e == NO_NODE || next(system, nodes, e)? != NO_NODE {
        return Ok(None);
    }
    if !key.is_empty() && binding_key(system, nodes, b0, key)? == NO_NODE {
        return Ok(None);
    }
    let (name_at, _) = binding_name(system, nodes, b0)?;
    Ok(match symbol(system, nodes, name_at)? {
        Some(s) => Some((s, e)),
        None => None,
    })
}

fn after_child(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Fault> {
    let c = child(system, nodes, index, 1)?;
    skip_after(system, nodes, c)
}

fn flat_tagbody(system: &mut System, nodes: &mut Nodes, c: u32) -> Result<u32, Fault> {
    let t = only_item(system, nodes, c)?;
    if t != NO_NODE && is_head(system, nodes, t, b"tagbody")? {
        return Ok(t);
    }
    Ok(NO_NODE)
}

pub fn flat_tagbody_of(system: &mut System, nodes: &mut Nodes, c: u32) -> Result<u32, Fault> {
    if !is_mut_let(system, nodes, c)? {
        return Ok(NO_NODE);
    }
    let rest = after_child(system, nodes, c)?;
    flat_tagbody(system, nodes, rest)
}

fn bound_into(
    system: &mut System,
    nodes: &mut Nodes,
    item: u32,
    hidden: &Name,
) -> Result<Option<Name>, Fault> {
    let v = child(system, nodes, item, 1)?;
    let b0 = first(system, nodes, v)?;
    let mut x = next(system, nodes, b0)?;
    if is_head(system, nodes, x, b"the")? {
        x = after_child(system, nodes, x)?;
    }
    if is_head(system, nodes, x, b"borrow-mut")? || is_head(system, nodes, x, b"borrow")? {
        x = child(system, nodes, x, 1)?;
    }
    let mut base = child(system, nodes, x, 1)?;
    if is_head(system, nodes, base, b"deref")? {
        base = child(system, nodes, base, 1)?;
    }
    let reaches = (is_head(system, nodes, x, b"field")? || is_head(system, nodes, x, b"index")?)
        && symbol(system, nodes, base)? == Some(*hidden);
    let (name_at, _) = binding_name(system, nodes, b0)?;
    match symbol(system, nodes, name_at)? {
        Some(n) if reaches => Ok(Some(n)),
        _ => Ok(None),
    }
}

fn only_item(system: &mut System, nodes: &mut Nodes, mut c: u32) -> Result<u32, Fault> {
    loop {
        c = skip_loc(system, nodes, c)?;
        if c == NO_NODE {
            return Ok(NO_NODE);
        }
        let one = c;
        if skip_after(system, nodes, one)? != NO_NODE {
            return Ok(NO_NODE);
        }
        if is_head(system, nodes, one, b"unsafe")? {
            let a = child(system, nodes, one, 1)?;
            c = if a != NO_NODE && is_map(system, nodes, a)? {
                next(system, nodes, a)?
            } else {
                a
            };
            continue;
        }
        return Ok(one);
    }
}

fn is_infix(op: &[u8]) -> bool {
    const NOT: [&[u8]; 13] = [
        b"()",
        b"[]",
        b"->",
        b"->*",
        b",",
        b"~",
        b"!",
        b"++",
        b"--",
        b"new",
        b"delete",
        b"new[]",
        b"delete[]",
    ];
    if op.is_empty() || op[0].is_ascii_alphanumeric() || op[0] == b' ' {
        return false;
    }
    let mut i = 0;
    while i < NOT.len() {
        if NOT[i] == op {
            return false;
        }
        i += 1;
    }
    true
}

fn temporaries_let(
    system: &mut System,
    nodes: &mut Nodes,
    mut index: u32,
) -> Result<Option<u32>, Fault> {
    let mut found = false;
    loop {
        while index != NO_NODE && is_head(system, nodes, index, b"unsafe")? {
            let a = child(system, nodes, index, 1)?;
            let u = if a != NO_NODE && is_map(system, nodes, a)? {
                next(system, nodes, a)?
            } else {
                a
            };
            index = skip_loc(system, nodes, u)?;
        }
        if index == NO_NODE || !is_mut_let(system, nodes, index)? {
            return Ok(if found && index != NO_NODE {
                Some(index)
            } else {
                None
            });
        }
        let v = child(system, nodes, index, 1)?;
        let mut n = first(system, nodes, v)?;
        if n == NO_NODE {
            return Ok(if found { Some(index) } else { None });
        }
        let mut all_temp = true;
        while n != NO_NODE {
            let (name_at, _) = binding_name(system, nodes, n)?;
            match symbol(system, nodes, name_at)? {
                Some(s) if is_temporary(&s) => {}
                _ => {
                    all_temp = false;
                    break;
                }
            }
            let value = next(system, nodes, n)?;
            if value == NO_NODE {
                all_temp = false;
                break;
            }
            n = next(system, nodes, value)?;
        }
        if !all_temp {
            return Ok(if found { Some(index) } else { None });
        }
        let after_v = next(system, nodes, v)?;
        let body = skip_loc(system, nodes, after_v)?;
        if body == NO_NODE {
            return Ok(None);
        }
        found = true;
        index = body;
    }
}

fn symbol_at(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    n: u32,
) -> Result<Option<Name>, Fault> {
    let c = child(system, nodes, index, n)?;
    symbol(system, nodes, c)
}

fn field_at(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Option<Name>, Fault> {
    let c = child(system, nodes, index, 1)?;
    field_name(system, nodes, c)
}

fn split_dot(name: &[u8]) -> (&[u8], bool) {
    let mut i = name.len();
    while i > 0 {
        i -= 1;
        if name[i] == b'.' {
            return (&name[..i], true);
        }
    }
    (b"", false)
}

fn std_stub_header(name: &[u8]) -> Option<&'static [u8]> {
    match name {
        b"std.is_integral_v" | b"std.is_signed_v" | b"std.is_floating_point_v" | b"std.declval" => {
            Some(b"<type_traits>")
        }
        b"std.convertible_to" => Some(b"<concepts>"),
        b"std.suspend_always" | b"std.suspend_never" | b"std.coroutine_handle" => {
            Some(b"<coroutine>")
        }
        _ => None,
    }
}

fn is_base_field(name: &Name) -> bool {
    let b = name.get();
    b == b"__base"
        || (b.len() > 7 && &b[..7] == b"__base_")
        || (b.len() > 8 && &b[..8] == b"__vbase_")
}

fn vec_contains_symbol(
    system: &mut System,
    nodes: &mut Nodes,
    vec: u32,
    want: &Name,
) -> Result<bool, Fault> {
    if vec == NO_NODE || !is_vector(system, nodes, vec)? {
        return Ok(false);
    }
    let mut item = first(system, nodes, vec)?;
    while item != NO_NODE {
        if let Some(s) = symbol(system, nodes, item)?
            && s == *want
        {
            return Ok(true);
        }
        item = next(system, nodes, item)?;
    }
    Ok(false)
}

fn literal_value(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
) -> Result<Option<i128>, Fault> {
    let v = untyped(system, nodes, index)?;
    literal(system, nodes, v)
}

fn skip_after(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Fault> {
    let c = next(system, nodes, index)?;
    skip_loc(system, nodes, c)
}

#[allow(dead_code)]
fn find(hay: &[u8], needle: &[u8]) -> bool {
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn squeezed(a: &[u8], b: &[u8]) -> bool {
    let (mut i, mut j) = (0, 0);
    loop {
        while i < a.len() && a[i] == b' ' {
            i += 1;
        }
        while j < b.len() && b[j] == b' ' {
            j += 1;
        }
        if i == a.len() || j == b.len() {
            return i == a.len() && j == b.len();
        }
        if a[i] != b[j] {
            return false;
        }
        i += 1;
        j += 1;
    }
}

fn member_of(system: &mut System, nodes: &mut Nodes) -> Result<Option<Name>, Fault> {
    let map = child(system, nodes, 0, 2)?;
    if map == NO_NODE || !is_map(system, nodes, map)? {
        return Ok(None);
    }
    let v = lookup(system, nodes, map, b":of")?;
    if v == NO_NODE {
        return Ok(None);
    }
    symbol(system, nodes, v)
}

fn outside_lisp(system: &mut System, nodes: &mut Nodes) -> Result<bool, Fault> {
    let map = child(system, nodes, 0, 2)?;
    if map == NO_NODE || !is_map(system, nodes, map)? {
        return Ok(false);
    }
    let kind = lookup(system, nodes, map, b":kind")?;
    if symbol(system, nodes, kind)? != Name::from(b":member")
        || lookup(system, nodes, map, b":of")? != NO_NODE
    {
        return Ok(false);
    }
    let params = next(system, nodes, map)?;
    let after = next(system, nodes, params)?;
    let body = skip_loc(system, nodes, after)?;
    Ok(body != NO_NODE
        && crate::typing::source::get(system, nodes, body)?.kind
            != cap_common::lisp::kind::Kind::Text)
}

fn is_spelling_alias(name: &[u8]) -> bool {
    match name {
        b"char" | b"long" | b"unsigned-long" | b"long-long" | b"unsigned-long-long" => true,
        _ => false,
    }
}

pub(crate) fn is_character_type(name: &[u8]) -> bool {
    match name {
        b"wchar_t" | b"char8_t" | b"char16_t" | b"char32_t" => true,
        _ => false,
    }
}

fn is_vtable_record(name: &[u8]) -> bool {
    name.starts_with(b"vtable.") || name.starts_with(b"vtable-object.")
}

fn is_vtable(name: &[u8]) -> bool {
    name.starts_with(b"cxx/_ZTV") || name.starts_with(b"vtable.")
}

fn through_call_marks(system: &mut System, nodes: &mut Nodes, mut f: u32) -> Result<u32, Fault> {
    loop {
        if is_head(system, nodes, f, b"deref")? {
            f = child(system, nodes, f, 1)?;
        } else if is_head(system, nodes, f, b"meta")? {
            let map = child(system, nodes, f, 1)?;
            f = next(system, nodes, map)?;
        } else {
            return Ok(f);
        }
    }
}
