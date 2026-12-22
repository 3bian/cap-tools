// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::merge::merge;
use crate::problem::Problems;
use crate::value::{NONE, Origin, Shape, Stop, Store};
use cap_common::system::system::System;
use cap_common::text::number::signed_wide;

pub const STEPS: u32 = 1 << 20;
const BINDINGS: usize = 64;

const FORMS: &[u8] = b"if, cond, let, for, concat, merge, str, get, =, not, and, or, +, -, *, board?, mode? and defined?";

pub struct Evaluator<'a> {
    pub board: &'a [u8],
    pub mode: &'a [u8],
    pub forms: u32,
    steps: u32,
    names: [u32; BINDINGS],
    values: [u32; BINDINGS],
    bound: usize,
}

impl<'a> Evaluator<'a> {
    pub fn new(board: &'a [u8], mode: &'a [u8], forms: u32) -> Evaluator<'a> {
        Evaluator {
            board,
            mode,
            forms,
            steps: 0,
            names: [NONE; BINDINGS],
            values: [NONE; BINDINGS],
            bound: 0,
        }
    }

    pub fn value(
        &mut self,
        system: &mut System,
        store: &mut Store,
        problems: &mut Problems,
        v: u32,
    ) -> Result<u32, Stop> {
        self.steps += 1;
        if self.steps > STEPS {
            problems.item(system, store, v, b"B010", b"");
            return Err(Stop::Content);
        }
        if !store.has_list(v) && self.bound == 0 {
            return store.duplicate(v);
        }
        match store.shape(v) {
            Shape::Symbol => {
                let b = self.binding(store, store.text(v));
                if b == NONE {
                    store.duplicate(v)
                } else {
                    store.duplicate(b)
                }
            }
            Shape::Vector | Shape::Map => {
                let out = store.sequence(store.shape(v), store.origin(v))?;
                let mut c = store.first(v);
                while c != NONE {
                    let e = self.value(system, store, problems, c)?;
                    store.push(out, e);
                    c = store.next(c);
                }
                Ok(out)
            }
            Shape::List => self.form(system, store, problems, v),
            _ => store.duplicate(v),
        }
    }

    fn binding(&self, store: &Store, name: &[u8]) -> u32 {
        let mut i = self.bound;
        while i > 0 {
            i -= 1;
            if store.text(self.names[i]) == name {
                return self.values[i];
            }
        }
        NONE
    }

    fn bind(
        &mut self,
        system: &mut System,
        store: &Store,
        problems: &mut Problems,
        name: u32,
        value: u32,
    ) -> Result<(), Stop> {
        if store.shape(name) != Shape::Symbol {
            problems.item(system, store, name, b"B009", b"a name to bind is a symbol");
            return Err(Stop::Content);
        }
        if self.bound == BINDINGS {
            problems.item(
                system,
                store,
                name,
                b"B013",
                b"more than 64 names bound at once",
            );
            return Err(Stop::Content);
        }
        self.names[self.bound] = name;
        self.values[self.bound] = value;
        self.bound += 1;
        Ok(())
    }

    fn arguments(
        &self,
        system: &mut System,
        store: &Store,
        problems: &mut Problems,
        form: u32,
        least: u32,
        most: u32,
    ) -> Result<(), Stop> {
        let n = store.count(form) - 1;
        if n < least || n > most {
            problems.parts(
                system,
                store,
                form,
                b"B009",
                &[b"wrong number of arguments to ", store.head(form)],
            );
            return Err(Stop::Content);
        }
        Ok(())
    }

    fn truthy(store: &Store, v: u32) -> bool {
        !(store.shape(v) == Shape::Boolean && store.get(v).value == 0)
    }

    fn form(
        &mut self,
        system: &mut System,
        store: &mut Store,
        problems: &mut Problems,
        form: u32,
    ) -> Result<u32, Stop> {
        let origin = store.origin(form);
        let mut head = [0u8; 16];
        let h = store.head(form);
        let hn = if h.len() > 16 { 0 } else { h.len() };
        head[..hn].copy_from_slice(&h[..hn]);
        let head = &head[..hn];
        let a = store.child(form, 1);
        match head {
            b"if" => {
                self.arguments(system, store, problems, form, 2, 3)?;
                let c = self.value(system, store, problems, a)?;
                if Evaluator::truthy(store, c) {
                    self.value(system, store, problems, store.child(form, 2))
                } else if store.count(form) == 4 {
                    self.value(system, store, problems, store.child(form, 3))
                } else {
                    store.boolean(false, origin)
                }
            }
            b"cond" => {
                let mut t = a;
                while t != NONE {
                    let then = store.next(t);
                    if then == NONE {
                        problems.item(
                            system,
                            store,
                            t,
                            b"B009",
                            b"cond takes test and value pairs",
                        );
                        return Err(Stop::Content);
                    }
                    let c = self.value(system, store, problems, t)?;
                    if Evaluator::truthy(store, c) {
                        return self.value(system, store, problems, then);
                    }
                    t = store.next(then);
                }
                problems.item(
                    system,
                    store,
                    form,
                    b"B009",
                    b"no cond test was true; end with :else and a value",
                );
                Err(Stop::Content)
            }
            b"let" | b"for" => {
                self.arguments(system, store, problems, form, 2, 2)?;
                if store.shape(a) != Shape::Vector || !store.count(a).is_multiple_of(2) {
                    problems.parts(
                        system,
                        store,
                        a,
                        b"B009",
                        &[head, b" takes a vector of names and values"],
                    );
                    return Err(Stop::Content);
                }
                let body = store.child(form, 2);
                let mark = self.bound;
                let result = if head == b"let" {
                    self.let_form(system, store, problems, a, body)
                } else {
                    self.for_form(system, store, problems, a, body, origin)
                };
                self.bound = mark;
                result
            }
            b"concat" => {
                let out = store.sequence(Shape::Vector, origin)?;
                let mut c = a;
                while c != NONE {
                    let v = self.value(system, store, problems, c)?;
                    if store.shape(v) != Shape::Vector {
                        problems.item(system, store, c, b"B009", b"concat joins vectors");
                        return Err(Stop::Content);
                    }
                    let mut e = store.first(v);
                    while e != NONE {
                        let after = store.next(e);
                        store.push(out, e);
                        e = after;
                    }
                    c = store.next(c);
                }
                Ok(out)
            }
            b"merge" => {
                let mut out = store.sequence(Shape::Map, origin)?;
                let mut c = a;
                while c != NONE {
                    let v = self.value(system, store, problems, c)?;
                    if store.shape(v) != Shape::Map {
                        problems.item(system, store, c, b"B009", b"merge joins maps");
                        return Err(Stop::Content);
                    }
                    out = merge(store, out, v)?;
                    c = store.next(c);
                }
                Ok(out)
            }
            b"str" => {
                let mut text = [0u8; 1024];
                let mut n = 0;
                let mut c = a;
                while c != NONE {
                    let v = self.value(system, store, problems, c)?;
                    let mut part = [0u8; 48];
                    let piece: &[u8] = match store.shape(v) {
                        Shape::Integer => {
                            let i = integer(store, v);
                            let k = signed_wide(i, &mut part);
                            &part[..k]
                        }
                        Shape::Text | Shape::Symbol | Shape::Keyword => store.text(v),
                        Shape::Boolean => {
                            if store.get(v).value == 1 {
                                b"true"
                            } else {
                                b"false"
                            }
                        }
                        _ => {
                            problems.item(
                                system,
                                store,
                                c,
                                b"B009",
                                b"str joins strings, names, keywords, integers and booleans",
                            );
                            return Err(Stop::Content);
                        }
                    };
                    if n + piece.len() > text.len() {
                        problems.item(
                            system,
                            store,
                            form,
                            b"B013",
                            b"the string is longer than 1024 bytes",
                        );
                        return Err(Stop::Content);
                    }
                    text[n..n + piece.len()].copy_from_slice(piece);
                    n += piece.len();
                    c = store.next(c);
                }
                store.word(Shape::Text, &text[..n], origin)
            }
            b"get" => {
                self.arguments(system, store, problems, form, 2, 3)?;
                let m = self.value(system, store, problems, a)?;
                let k = self.value(system, store, problems, store.child(form, 2))?;
                if store.shape(m) != Shape::Map || store.shape(k) != Shape::Keyword {
                    problems.item(
                        system,
                        store,
                        form,
                        b"B009",
                        b"get takes a map and a keyword",
                    );
                    return Err(Stop::Content);
                }
                let v = store.lookup(m, store.text(k));
                if v != NONE {
                    store.duplicate(v)
                } else if store.count(form) == 4 {
                    self.value(system, store, problems, store.child(form, 3))
                } else {
                    problems.parts(
                        system,
                        store,
                        form,
                        b"B009",
                        &[store.text(k), b" is not in the map; give get a default"],
                    );
                    Err(Stop::Content)
                }
            }
            b"=" => {
                self.arguments(system, store, problems, form, 2, 2)?;
                let x = self.value(system, store, problems, a)?;
                let y = self.value(system, store, problems, store.child(form, 2))?;
                store.boolean(store.same(x, y), origin)
            }
            b"not" => {
                self.arguments(system, store, problems, form, 1, 1)?;
                let x = self.value(system, store, problems, a)?;
                store.boolean(!Evaluator::truthy(store, x), origin)
            }
            b"and" | b"or" => {
                let want = head == b"or";
                let mut c = a;
                while c != NONE {
                    let x = self.value(system, store, problems, c)?;
                    if Evaluator::truthy(store, x) == want {
                        return store.boolean(want, origin);
                    }
                    c = store.next(c);
                }
                store.boolean(!want, origin)
            }
            b"+" | b"-" | b"*" => self.arithmetic(system, store, problems, form, head),
            b"board?" | b"mode?" | b"defined?" => {
                self.arguments(system, store, problems, form, 1, 1)?;
                let x = self.value(system, store, problems, a)?;
                let s = store.shape(x);
                if s != Shape::Symbol && s != Shape::Keyword {
                    problems.parts(system, store, a, b"B009", &[head, b" takes a name"]);
                    return Err(Stop::Content);
                }
                let name = store.text(x);
                let name = if s == Shape::Keyword {
                    &name[1..]
                } else {
                    name
                };
                let answer = if head == b"board?" {
                    name == self.board
                } else if head == b"mode?" {
                    self.mode.len() > 1 && name == &self.mode[1..]
                } else {
                    defined(store, self.forms, name)
                };
                store.boolean(answer, origin)
            }
            _ => {
                problems.parts(
                    system,
                    store,
                    form,
                    b"B009",
                    &[
                        b"unknown form `",
                        store.head(form),
                        b"`; project files use ",
                        FORMS,
                    ],
                );
                Err(Stop::Content)
            }
        }
    }

    fn let_form(
        &mut self,
        system: &mut System,
        store: &mut Store,
        problems: &mut Problems,
        pairs: u32,
        body: u32,
    ) -> Result<u32, Stop> {
        let mut n = store.first(pairs);
        while n != NONE {
            let v = store.next(n);
            let value = self.value(system, store, problems, v)?;
            self.bind(system, store, problems, n, value)?;
            n = store.next(v);
        }
        self.value(system, store, problems, body)
    }

    fn for_form(
        &mut self,
        system: &mut System,
        store: &mut Store,
        problems: &mut Problems,
        pairs: u32,
        body: u32,
        origin: Origin,
    ) -> Result<u32, Stop> {
        if store.count(pairs) != 2 {
            problems.item(
                system,
                store,
                pairs,
                b"B009",
                b"for takes one name and one vector: (for [x xs] ...)",
            );
            return Err(Stop::Content);
        }
        let name = store.first(pairs);
        let list = self.value(system, store, problems, store.next(name))?;
        if store.shape(list) != Shape::Vector {
            problems.item(
                system,
                store,
                store.next(name),
                b"B009",
                b"for walks a vector",
            );
            return Err(Stop::Content);
        }
        let out = store.sequence(Shape::Vector, origin)?;
        let mark = self.bound;
        let mut e = store.first(list);
        while e != NONE {
            self.bound = mark;
            self.bind(system, store, problems, name, e)?;
            let v = self.value(system, store, problems, body)?;
            store.push(out, v);
            e = store.next(e);
        }
        self.bound = mark;
        Ok(out)
    }

    fn arithmetic(
        &mut self,
        system: &mut System,
        store: &mut Store,
        problems: &mut Problems,
        form: u32,
        head: &[u8],
    ) -> Result<u32, Stop> {
        let mut total: i128 = if head == b"*" { 1 } else { 0 };
        let mut c = store.child(form, 1);
        let mut first = true;
        while c != NONE {
            let v = self.value(system, store, problems, c)?;
            if store.shape(v) != Shape::Integer {
                problems.parts(system, store, c, b"B009", &[head, b" takes integers"]);
                return Err(Stop::Content);
            }
            let i = integer(store, v);
            total = if head == b"+" {
                total + i
            } else if head == b"*" {
                total * i
            } else if first && store.count(form) > 2 {
                i
            } else {
                total - i
            };
            if total > u64::MAX as i128 || total < -(u64::MAX as i128) {
                problems.item(
                    system,
                    store,
                    form,
                    b"B009",
                    b"the result is wider than 64 bits",
                );
                return Err(Stop::Content);
            }
            first = false;
            c = store.next(c);
        }
        let negative = total < 0;
        let magnitude = if negative {
            (-total) as u64
        } else {
            total as u64
        };
        store.integer(magnitude, negative, store.origin(form))
    }
}

pub fn integer(store: &Store, v: u32) -> i128 {
    let item = store.get(v);
    if item.negative {
        -(item.value as i128)
    } else {
        item.value as i128
    }
}

pub fn defined(store: &Store, forms: u32, name: &[u8]) -> bool {
    let mut f = store.first(forms);
    while f != NONE {
        if store.is(store.child(f, 1), name) {
            return true;
        }
        f = store.next(f);
    }
    false
}
