// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::problem::Problems;
use crate::value::{NONE, Shape, Store};
use cap_common::system::system::System;
use cap_common::text::nearest::nearest;
use cap_common::text::words::append;

const CANDIDATES: usize = 64;

pub const TABLE: &[u8] = include_bytes!("../../../tables/make/forms.lisp");

pub struct Schema {
    pub forms: u32,
}

impl Schema {
    fn find(&self, store: &Store, kind: &[u8], name: &[u8]) -> u32 {
        let mut f = store.first(self.forms);
        while f != NONE {
            if store.head(f) == kind && store.is(store.child(f, 1), name) {
                return store.child(f, 2);
            }
            f = store.next(f);
        }
        NONE
    }

    pub fn form(&self, store: &Store, head: &[u8]) -> u32 {
        self.find(store, b"form", head)
    }

    pub fn shape(&self, store: &Store, name: &[u8]) -> u32 {
        self.find(store, b"shape", name)
    }

    pub fn check_form(
        &self,
        system: &mut System,
        store: &Store,
        problems: &mut Problems,
        form: u32,
    ) -> bool {
        self.check_form_with(system, store, problems, form, false, false)
    }

    pub fn check_form_with(
        &self,
        system: &mut System,
        store: &Store,
        problems: &mut Problems,
        form: u32,
        non_firmware: bool,
        board_waived: bool,
    ) -> bool {
        let head = store.head(form);
        let spec = if head.is_empty() {
            NONE
        } else {
            self.form(store, head)
        };
        if spec == NONE {
            let mut names: [&[u8]; CANDIDATES] = [b""; CANDIDATES];
            let n = self.names(store, b"form", &mut names);
            let mut detail = [0u8; 128];
            let d = suggestion(head, &names[..n], b"a project file holds only project, board, compartment, library and firmware forms", &mut detail);
            problems.item(system, store, form, b"B002", &detail[..d]);
            return false;
        }
        let name = store.child(form, 1);
        let body = store.child(form, 2);
        if store.count(form) != 3 || name == NONE || store.shape(name) != Shape::Symbol {
            problems.parts(
                system,
                store,
                form,
                b"B005",
                &[b"write (", head, b" NAME {...})"],
            );
            return false;
        }
        if store.shape(body) != Shape::Map {
            problems.parts(
                system,
                store,
                body,
                b"B005",
                &[b"the body of ", head, b" is a map"],
            );
            return false;
        }
        self.check_map_for(
            system,
            store,
            problems,
            body,
            spec,
            head,
            non_firmware,
            board_waived,
        )
    }

    fn names<'s>(&self, store: &'s Store, kind: &[u8], out: &mut [&'s [u8]; CANDIDATES]) -> usize {
        let mut n = 0;
        let mut f = store.first(self.forms);
        while f != NONE && n < CANDIDATES {
            if store.head(f) == kind {
                out[n] = store.text(store.child(f, 1));
                n += 1;
            }
            f = store.next(f);
        }
        n
    }

    fn check_map(
        &self,
        system: &mut System,
        store: &Store,
        problems: &mut Problems,
        map: u32,
        spec: u32,
    ) -> bool {
        self.check_map_for(system, store, problems, map, spec, b"", false, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn check_map_for(
        &self,
        system: &mut System,
        store: &Store,
        problems: &mut Problems,
        map: u32,
        spec: u32,
        form_head: &[u8],
        non_firmware: bool,
        board_waived: bool,
    ) -> bool {
        let mut good = true;
        let mut k = store.first(map);
        while k != NONE {
            let v = store.next(k);
            if store.shape(k) != Shape::Keyword {
                problems.item(
                    system,
                    store,
                    k,
                    b"B005",
                    b"map keys are keywords, such as :name",
                );
                good = false;
            } else if earlier_key(store, map, k) {
                problems.parts(
                    system,
                    store,
                    k,
                    b"B006",
                    &[store.text(k), b" is given twice in this map"],
                );
                good = false;
            } else {
                let key_text = store.text(k);
                let key_spec = store.lookup(spec, key_text);
                if key_spec == NONE {
                    if (form_head == b"firmware" && key_text == b":guard-pages")
                        || (form_head == b"thread" && key_text == b":guard-page")
                    {
                        if !is_kind(store, v, b":boolean") {
                            problems.parts(
                                system,
                                store,
                                v,
                                b"B005",
                                &[b"expected ", kind_name(b":boolean")],
                            );
                            good = false;
                        }
                    } else if (form_head == b"project" || form_head == b"firmware")
                        && key_text == b":dependencies"
                    {
                        if !check_dependencies_vec(system, store, problems, v) {
                            good = false;
                        }
                    } else if (form_head == b"project"
                        || form_head == b"firmware"
                        || form_head == b"compartment"
                        || form_head == b"library")
                        && key_text == b":caps"
                    {
                        if !check_caps_vec(system, store, problems, v) {
                            good = false;
                        }
                    } else {
                        let mut keys: [&[u8]; CANDIDATES] = [b""; CANDIDATES];
                        let mut n = keys_of(store, spec, &mut keys);
                        if form_head == b"firmware" && n < CANDIDATES {
                            keys[n] = b":guard-pages";
                            n += 1;
                        } else if form_head == b"thread" && n < CANDIDATES {
                            keys[n] = b":guard-page";
                            n += 1;
                        }
                        if (form_head == b"project" || form_head == b"firmware")
                            && n < CANDIDATES
                        {
                            keys[n] = b":dependencies";
                            n += 1;
                        }
                        if (form_head == b"project"
                            || form_head == b"firmware"
                            || form_head == b"compartment"
                            || form_head == b"library")
                            && n < CANDIDATES
                        {
                            keys[n] = b":caps";
                            n += 1;
                        }
                        let mut detail = [0u8; 128];
                        let d = suggestion(key_text, &keys[..n], b"", &mut detail);
                        problems.parts(system, store, k, b"B003", &[key_text, &detail[..d]]);
                        good = false;
                    }
                } else if !self.check_value(system, store, problems, v, key_spec) {
                    good = false;
                }
            }
            k = store.next(v);
        }
        let mut s = store.first(spec);
        while s != NONE {
            let sv = store.next(s);
            let req_key = store.text(s);
            let waived =
                (form_head == b"project" && req_key == b":board" && (non_firmware || board_waived))
                    || (form_head == b"firmware" && req_key == b":threads" && non_firmware);
            if !waived
                && is_true(store, store.lookup(sv, b":required"))
                && store.lookup(map, req_key) == NONE
            {
                problems.parts(
                    system,
                    store,
                    map,
                    b"B004",
                    &[req_key, b" is required here"],
                );
                good = false;
            }
            s = store.next(sv);
        }
        good
    }

    fn check_value(
        &self,
        system: &mut System,
        store: &Store,
        problems: &mut Problems,
        v: u32,
        spec: u32,
    ) -> bool {
        let kind = store.lookup(spec, b":kind");
        if kind == NONE {
            return true;
        }
        let kind = store.text(kind);
        if kind == b":vector" || kind == b":map" {
            let want = if kind == b":vector" {
                Shape::Vector
            } else {
                Shape::Map
            };
            if store.shape(v) != want {
                problems.parts(system, store, v, b"B005", &[b"expected a ", &kind[1..]]);
                return false;
            }
            let mut good = true;
            let shape = store.lookup(spec, b":shape");
            if shape != NONE {
                let body = self.shape(store, store.text(shape));
                if !self.check_map(system, store, problems, v, body) {
                    good = false;
                }
            }
            let of = store.lookup(spec, b":of");
            if of != NONE {
                let mut e = store.first(v);
                while e != NONE {
                    let mut element = e;
                    if want == Shape::Map {
                        if store.shape(e) != Shape::Keyword {
                            problems.item(system, store, e, b"B005", b"map keys are keywords");
                            good = false;
                        }
                        element = store.next(e);
                    }
                    if !self.check_element(system, store, problems, element, of) {
                        good = false;
                    }
                    e = store.next(element);
                }
            }
            return good;
        }
        if !is_kind(store, v, kind) {
            problems.parts(system, store, v, b"B005", &[b"expected ", kind_name(kind)]);
            return false;
        }
        let one_of = store.lookup(spec, b":one-of");
        if one_of != NONE && !contains(store, one_of, v) {
            problems.parts(
                system,
                store,
                v,
                b"B005",
                &[store.text(v), b" is not one of the values this key takes"],
            );
            return false;
        }
        true
    }

    fn check_element(
        &self,
        system: &mut System,
        store: &Store,
        problems: &mut Problems,
        e: u32,
        of: u32,
    ) -> bool {
        if store.shape(of) == Shape::Keyword {
            if is_kind(store, e, store.text(of)) {
                return true;
            }
            problems.parts(
                system,
                store,
                e,
                b"B005",
                &[b"expected ", kind_name(store.text(of))],
            );
            return false;
        }
        let body = self.shape(store, store.text(of));
        if store.shape(e) == Shape::Text && body != NONE && store.lookup(body, b":path") != NONE {
            return true;
        }
        if store.shape(e) != Shape::Map {
            problems.parts(
                system,
                store,
                e,
                b"B005",
                &[b"expected a map of ", store.text(of)],
            );
            return false;
        }
        self.check_map_for(
            system,
            store,
            problems,
            e,
            body,
            store.text(of),
            false,
            false,
        )
    }
}

fn is_kind(store: &Store, v: u32, kind: &[u8]) -> bool {
    let s = store.shape(v);
    match kind {
        b":integer" => s == Shape::Integer,
        b":text" | b":path" => s == Shape::Text,
        b":name" => s == Shape::Symbol,
        b":keyword" => s == Shape::Keyword,
        b":boolean" => s == Shape::Boolean,
        b":reference" => s == Shape::Symbol || s == Shape::Text,
        _ => true,
    }
}

fn kind_name(kind: &[u8]) -> &'static [u8] {
    match kind {
        b":integer" => b"an integer",
        b":text" => b"a string",
        b":path" => b"a path string",
        b":name" => b"a name (a symbol)",
        b":keyword" => b"a keyword",
        b":boolean" => b"true or false",
        b":reference" => b"a name or a path string",
        _ => b"another kind of value",
    }
}

fn is_true(store: &Store, v: u32) -> bool {
    v != NONE && store.shape(v) == Shape::Boolean && store.get(v).value == 1
}

fn contains(store: &Store, list: u32, v: u32) -> bool {
    let mut e = store.first(list);
    while e != NONE {
        if store.same(e, v) {
            return true;
        }
        e = store.next(e);
    }
    false
}

fn earlier_key(store: &Store, map: u32, k: u32) -> bool {
    let mut e = store.first(map);
    while e != NONE && e != k {
        if store.shape(e) == Shape::Keyword && store.text(e) == store.text(k) {
            return true;
        }
        let v = store.next(e);
        if v == NONE {
            return false;
        }
        e = store.next(v);
    }
    false
}

fn keys_of<'s>(store: &'s Store, spec: u32, out: &mut [&'s [u8]; CANDIDATES]) -> usize {
    let mut n = 0;
    let mut k = store.first(spec);
    while k != NONE && n < CANDIDATES {
        out[n] = store.text(k);
        n += 1;
        let v = store.next(k);
        if v == NONE {
            break;
        }
        k = store.next(v);
    }
    n
}

pub fn suggestion(word: &[u8], names: &[&[u8]], otherwise: &[u8], out: &mut [u8]) -> usize {
    match nearest(word, names) {
        Some(i) => {
            let n = append(out, 0, b"; did you mean ");
            let n = append(out, n, names[i]);
            append(out, n, b"?")
        }
        None => append(out, 0, otherwise),
    }
}

fn check_caps_vec(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    v: u32,
) -> bool {
    if store.shape(v) != Shape::Vector {
        problems.parts(system, store, v, b"B005", &[b"expected a vector of capabilities"]);
        return false;
    }
    let mut good = true;
    let mut e = store.first(v);
    while e != NONE {
        let s = store.shape(e);
        if s != Shape::Keyword && s != Shape::Symbol && s != Shape::Text {
            problems.parts(
                system,
                store,
                e,
                b"B005",
                &[b"expected a capability keyword or name"],
            );
            good = false;
        }
        e = store.next(e);
    }
    good
}

fn check_dependencies_vec(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    v: u32,
) -> bool {
    if store.shape(v) != Shape::Vector {
        problems.parts(
            system,
            store,
            v,
            b"B005",
            &[b"expected a vector of dependency maps"],
        );
        return false;
    }
    let mut good = true;
    let mut e = store.first(v);
    while e != NONE {
        if store.shape(e) != Shape::Map {
            problems.parts(
                system,
                store,
                e,
                b"B005",
                &[b"each :dependencies entry must be a map"],
            );
            good = false;
            e = store.next(e);
            continue;
        }
        let mut has_name = false;
        let mut has_path = false;
        let mut has_sha256 = false;
        let mut k = store.first(e);
        while k != NONE {
            let val = store.next(k);
            if store.shape(k) != Shape::Keyword {
                problems.item(
                    system,
                    store,
                    k,
                    b"B005",
                    b"dependency map keys must be keywords",
                );
                good = false;
            } else {
                let kt = store.text(k);
                if kt == b":name" {
                    has_name = true;
                    let s = store.shape(val);
                    if s != Shape::Text && s != Shape::Symbol && s != Shape::Keyword {
                        problems.item(system, store, val, b"B005", b":name must be a string or symbol");
                        good = false;
                    }
                } else if kt == b":path" {
                    has_path = true;
                    if store.shape(val) != Shape::Text {
                        problems.item(system, store, val, b"B005", b":path must be a path string");
                        good = false;
                    }
                } else if kt == b":sha256" {
                    has_sha256 = true;
                    if store.shape(val) != Shape::Text {
                        problems.item(system, store, val, b"B005", b":sha256 must be a 64-char hex string");
                        good = false;
                    }
                } else if kt == b":caps" {
                    if !check_caps_vec(system, store, problems, val) {
                        good = false;
                    }
                } else {
                    problems.parts(
                        system,
                        store,
                        k,
                        b"B003",
                        &[kt, b" is not a valid :dependencies key"],
                    );
                    good = false;
                }
            }
            if val == NONE {
                break;
            }
            k = store.next(val);
        }
        if !has_name {
            problems.item(system, store, e, b"B004", b":name is required in :dependencies entry");
            good = false;
        }
        if !has_path {
            problems.item(system, store, e, b"B004", b":path is required in :dependencies entry");
            good = false;
        }
        if !has_sha256 {
            problems.item(system, store, e, b"B004", b":sha256 is required in :dependencies entry");
            good = false;
        }
        e = store.next(e);
    }
    good
}
