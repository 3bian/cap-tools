// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;
use crate::scope::item::Item;
use crate::typing::{NAME, Typing, last_dot};
use crate::tys::{UNKNOWN, put, put_decimal};

use super::{
    ALTERNATIVES, BINDINGS, CASE, CHOICES, DEREF, FIELD, INDEX, KEY, LITERAL, NONE, PAYLOAD, Path,
    Pattern, RANGE, SOME, TESTS,
};

impl Typing {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_test(
        &mut self,
        p: &mut Pattern,
        kind: u8,
        root: &[u8],
        path: Path,
        key: &[u8],
        low: u32,
        high: u32,
    ) -> Result<bool, Problem> {
        if p.test_count == TESTS || key.len() > KEY || !p.rooted(root) {
            return Ok(false);
        }
        let t = &mut p.tests[p.test_count];
        t.kind = kind;
        t.path = path;
        let _ = t.key.set(key);
        t.low = low;
        t.high = high;
        p.test_count += 1;
        Ok(true)
    }

    pub(super) fn bind_place(
        &mut self,
        name: u32,
        value: u32,
        p: &mut Pattern,
    ) -> Result<bool, Problem> {
        if p.binding_count == BINDINGS {
            return Ok(false);
        }
        let (name, mutable) = self.binding_name(name)?;
        let mut h = [0u8; NAME];
        let hl = self.head(value, &mut h)?;
        let (mode, inner) = match &h[..hl] {
            b"the" => (0, self.child(value, 2)?),
            b"borrow" => (1, self.child(value, 1)?),
            b"borrow-mut" => (2, self.child(value, 1)?),
            _ => (0, value),
        };
        if mutable && mode != 0 {
            return Ok(false);
        }
        let mode = if mutable { 3 } else { mode };
        let mut root = [0u8; KEY];
        let mut rl = 0;
        let mut path = Path::new();
        if !self.place(inner, &mut root, &mut rl, &mut path)? || path.count == 0 {
            return Ok(false);
        }
        if !p.rooted(&root[..rl]) {
            return Ok(false);
        }
        let mut t = [0u8; NAME];
        let l = self.word(name, &mut t)?;
        if l > KEY {
            return Ok(false);
        }
        let b = &mut p.bindings[p.binding_count];
        let _ = b.name.set(&t[..l]);
        b.mode = mode;
        b.path = path;
        p.binding_count += 1;
        Ok(true)
    }

    fn case_pattern(
        &mut self,
        p: &Pattern,
        prefix: &Path,
        c: &[u8],
        under: bool,
    ) -> Result<(), Problem> {
        if c == b"ok" || c == b"err" {
            let mut next = *prefix;
            next.push(FIELD, if c == b"ok" { b"ok.0" } else { b"err.0" });
            self.write(if c == b"ok" { b"Ok(" } else { b"Err(" })?;
            self.write_pattern(p, &next, NO_NODE, under)?;
            return self.write(b")");
        }
        let key = self.key(b"c/", c);
        let e = self.scope.item(&mut self.system, &key.0[..key.1])?;
        let mut dotted = [0u8; KEY + 2];
        dotted[..c.len()].copy_from_slice(c);
        dotted[c.len()] = b'.';
        let mut kind = e.extra;
        if e.item == Item::Variant && e.extra != 3 {
            let owner = self.text(e.ty);
            self.path_text(owner.get())?;
        } else {
            let mut name = [0u8; NAME];
            let nl = if only_derefs(prefix) {
                self.record_of_root(p.root(), &mut name)?
            } else {
                0
            };
            if nl == 0 {
                self.outside(&[b"the case `:", c, b"` is of no single variant known here"]);
                return self.write(c);
            }
            self.path_text(&name[..nl])?;
            kind = if self.has_numbered_step(p, prefix, &dotted[..c.len() + 1]) {
                1
            } else if self.has_step(p, prefix, &dotted[..c.len() + 1]) {
                2
            } else {
                4
            };
        }
        self.write(b"::")?;
        self.write(c)?;
        match kind {
            4 => self.write(b" { .. }"),
            1 => {
                self.write(b"(")?;
                self.positions_named(p, prefix, &dotted[..c.len() + 1], under)?;
                self.write(b")")
            }
            2 => self.named_fields(p, prefix, &dotted[..c.len() + 1], under),
            _ => Ok(()),
        }
    }

    fn choices(
        &mut self,
        c: u32,
        p: &mut Pattern,
        root: &mut [u8; KEY],
        rl: &mut usize,
        path: &mut Path,
    ) -> Result<bool, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(c, &mut h)?;
        let a = self.child(c, 1)?;
        let b = self.next(a)?;
        if &h[..hl] == b"if" {
            let f = self.next(b)?;
            if !self.truth(b, true)? || f == NO_NODE {
                return Ok(false);
            }
            return Ok(self.choices(a, p, root, rl, path)? && self.choices(f, p, root, rl, path)?);
        }
        if &h[..hl] != b"eq" || p.alternative_count == CHOICES || !self.is_literal(b)? {
            return Ok(false);
        }
        let mut r = [0u8; KEY];
        let mut l = 0;
        let mut q = Path::new();
        if !self.place(a, &mut r, &mut l, &mut q)? {
            return Ok(false);
        }
        if *rl == 0 {
            *root = r;
            *rl = l;
            *path = q;
        } else if root[..*rl] != r[..l] || q.count != path.count || !q.extends(path) {
            return Ok(false);
        }
        p.alternatives[p.alternative_count] = b;
        p.alternative_count += 1;
        Ok(true)
    }

    pub(super) fn guard(&mut self, g: u32, p: &mut Pattern) -> Result<bool, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(g, &mut h)?;
        if &h[..hl] == b"let" {
            let vector = self.child(g, 1)?;
            let body = self.next(vector)?;
            let mut entry = self.node(vector)?.first;
            let mut ok = true;
            let start = p.binding_count;
            while entry != NO_NODE {
                let v = self.next(entry)?;
                ok = ok && self.bind_place(entry, v, p)?;
                entry = self.next(v)?;
            }
            p.binding_count = start;
            if ok && self.next(body)? == NO_NODE {
                p.guard = body;
                return Ok(true);
            }
            return Ok(false);
        }
        if !p.has_pattern_test() {
            return Ok(false);
        }
        p.guard = g;
        Ok(true)
    }

    fn has_numbered_step(&self, p: &Pattern, prefix: &Path, start: &[u8]) -> bool {
        let mut i = 0;
        while i < p.binding_count + p.test_count {
            let path = if i < p.binding_count {
                &p.bindings[i].path
            } else {
                &p.tests[i - p.binding_count].path
            };
            if path.count > prefix.count && path.extends(prefix) {
                let s = &path.steps[prefix.count];
                let k = &s.key.as_slice();
                if k.len() > start.len() && k.starts_with(start) && k[start.len()].is_ascii_digit()
                {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    fn has_step(&self, p: &Pattern, prefix: &Path, start: &[u8]) -> bool {
        let mut i = 0;
        while i < p.binding_count + p.test_count {
            let path = if i < p.binding_count {
                &p.bindings[i].path
            } else {
                &p.tests[i - p.binding_count].path
            };
            if path.count > prefix.count && path.extends(prefix) {
                let s = &path.steps[prefix.count];
                if s.key.as_slice().starts_with(start) {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    fn has_test(&self, p: &Pattern, prefix: &Path, kind: u8) -> bool {
        let mut i = 0;
        while i < p.test_count {
            let t = &p.tests[i];
            if t.kind == kind && t.path.count == prefix.count && t.path.extends(prefix) {
                return true;
            }
            i += 1;
        }
        false
    }

    fn is_literal(&mut self, b: u32) -> Result<bool, Problem> {
        let bn = self.node(b)?;
        if bn.kind == Kind::List {
            return Ok(false);
        }
        if bn.kind != Kind::Symbol {
            return Ok(true);
        }
        let mut k = [0u8; NAME];
        let kl = self.word(b, &mut k)?;
        Ok(last_dot(&k[..kl]).is_some() || (kl > 0 && k[0].is_ascii_uppercase()))
    }

    fn most_position(&self, p: &Pattern, prefix: &Path, kind: u8, case: &[u8]) -> u32 {
        let mut most = 0;
        let mut i = 0;
        while i < p.binding_count + p.test_count {
            let path = if i < p.binding_count {
                &p.bindings[i].path
            } else {
                &p.tests[i - p.binding_count].path
            };
            if path.count > prefix.count && path.extends(prefix) {
                let s = &path.steps[prefix.count];
                if s.kind == kind && s.key.as_slice().starts_with(case) {
                    let digits = &s.key.as_slice()[case.len()..];
                    let mut v = 0u32;
                    for_digits(digits, &mut v);
                    if v > most {
                        most = v;
                    }
                }
            }
            i += 1;
        }
        most
    }

    fn named_fields(
        &mut self,
        p: &Pattern,
        prefix: &Path,
        case: &[u8],
        under: bool,
    ) -> Result<(), Problem> {
        self.write(b" { ")?;
        let mut seen = [[0u8; KEY]; 16];
        let mut seen_length = [0usize; 16];
        let mut count = 0;
        let mut i = 0;
        while i < p.binding_count + p.test_count {
            let path = if i < p.binding_count {
                p.bindings[i].path
            } else {
                p.tests[i - p.binding_count].path
            };
            if path.count > prefix.count && path.extends(prefix) {
                let s = path.steps[prefix.count];
                let key = s.key.as_slice();
                let mut already = false;
                let mut j = 0;
                while j < count {
                    if seen[j][..seen_length[j]] == *key {
                        already = true;
                    }
                    j += 1;
                }
                if !already && count < 16 && key.starts_with(case) {
                    seen[count][..key.len()].copy_from_slice(key);
                    seen_length[count] = key.len();
                    count += 1;
                    let mut next = *prefix;
                    next.push(FIELD, key);
                    self.write(&key[case.len()..])?;
                    self.write(b": ")?;
                    self.write_pattern(p, &next, NO_NODE, under)?;
                    self.write(b", ")?;
                }
            }
            i += 1;
        }
        self.write(b".. }")
    }

    pub(super) fn peel(&mut self, body: u32, p: &mut Pattern) -> Result<(u32, u32), Problem> {
        let alone = (body, self.next(body)?);
        let mut h = [0u8; NAME];
        let hl = self.head(body, &mut h)?;
        if &h[..hl] != b"let" {
            return Ok(alone);
        }
        let vector = self.child(body, 1)?;
        let rest = self.next(vector)?;
        let start = p.binding_count;
        let mut entry = self.node(vector)?.first;
        while entry != NO_NODE {
            let v = self.next(entry)?;
            if !self.bind_place(entry, v, p)? {
                p.binding_count = start;
                return Ok(alone);
            }
            entry = self.next(v)?;
        }
        Ok((rest, NO_NODE))
    }

    pub(super) fn place(
        &mut self,
        index: u32,
        root: &mut [u8; KEY],
        length: &mut usize,
        path: &mut Path,
    ) -> Result<bool, Problem> {
        let n = self.node(index)?;
        if n.kind == Kind::Symbol {
            let mut t = [0u8; NAME];
            let l = self.word(index, &mut t)?;
            if l > KEY {
                return Ok(false);
            }
            root[..l].copy_from_slice(&t[..l]);
            *length = l;
            path.count = 0;
            return Ok(true);
        }
        if n.kind != Kind::List {
            return Ok(false);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        let a = self.child(index, 1)?;
        match &h[..hl] {
            b"field" | b"index" => {
                let k = self.next(a)?;
                if !self.place(a, root, length, path)? {
                    return Ok(false);
                }
                let mut t = [0u8; NAME];
                let l = self.word(k, &mut t)?;
                if l == 0 {
                    return Ok(false);
                }
                Ok(path.push(if &h[..hl] == b"field" { FIELD } else { INDEX }, &t[..l]))
            }
            b"deref" => {
                if !self.place(a, root, length, path)? {
                    return Ok(false);
                }
                Ok(path.push(DEREF, b""))
            }
            b"if-some" => {
                let s = self.child(a, 1)?;
                let v = self.next(a)?;
                let u = self.next(v)?;
                let mut uh = [0u8; NAME];
                let ul = self.head(u, &mut uh)?;
                if &uh[..ul] != b"unreachable" {
                    return Ok(false);
                }
                if !self.place(s, root, length, path)? {
                    return Ok(false);
                }
                Ok(path.push(PAYLOAD, b""))
            }
            _ => Ok(false),
        }
    }

    fn positions(
        &mut self,
        p: &Pattern,
        prefix: &Path,
        kind: u8,
        under: bool,
    ) -> Result<(), Problem> {
        let mut k = 0u32;
        let mut written = 0;
        let most = self.most_position(p, prefix, kind, b"");
        while k <= most {
            let mut key = [0u8; 16];
            let mut w = TextBuf::new(&mut key);
            put_decimal(&mut w, k as u64);
            let kl = w.len();
            let mut next = *prefix;
            next.push(kind, &key[..kl]);
            if written > 0 {
                self.write(b", ")?;
            }
            self.write_pattern(p, &next, NO_NODE, under)?;
            written += 1;
            k += 1;
        }
        if written > 0 {
            self.write(b", ")?;
        }
        self.write(b"..")
    }

    fn positions_named(
        &mut self,
        p: &Pattern,
        prefix: &Path,
        case: &[u8],
        under: bool,
    ) -> Result<(), Problem> {
        let mut any = false;
        let mut i = 0;
        while i < p.binding_count + p.test_count {
            let path = if i < p.binding_count {
                &p.bindings[i].path
            } else {
                &p.tests[i - p.binding_count].path
            };
            if path.count > prefix.count && path.extends(prefix) {
                any = true;
            }
            i += 1;
        }
        if !any {
            return self.write(b"..");
        }
        let most = self.most_position(p, prefix, FIELD, case);
        let mut k = 0;
        while k <= most {
            let mut key = [0u8; KEY + 16];
            let mut w = TextBuf::new(&mut key);
            put(&mut w, case);
            put_decimal(&mut w, k as u64);
            let kl = w.len();
            let mut next = *prefix;
            next.push(FIELD, &key[..kl]);
            if k > 0 {
                self.write(b", ")?;
            }
            self.write_pattern(p, &next, NO_NODE, under)?;
            k += 1;
        }
        self.write(b", ..")
    }

    fn range_test(&mut self, a: u32, b: u32, p: &mut Pattern) -> Result<bool, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(a, &mut h)?;
        let mut g = [0u8; NAME];
        let gl = self.head(b, &mut g)?;
        if &h[..hl] != b"ge" || &g[..gl] != b"le" {
            return Ok(false);
        }
        let pa = self.child(a, 1)?;
        let lo = self.next(pa)?;
        let pb = self.child(b, 1)?;
        let hi = self.next(pb)?;
        let mut root = [0u8; KEY];
        let mut rl = 0;
        let mut path = Path::new();
        let mut root2 = [0u8; KEY];
        let mut rl2 = 0;
        let mut path2 = Path::new();
        if !self.place(pa, &mut root, &mut rl, &mut path)?
            || !self.place(pb, &mut root2, &mut rl2, &mut path2)?
        {
            return Ok(false);
        }
        if root[..rl] != root2[..rl2] || path.count != path2.count || !path.extends(&path2) {
            return Ok(false);
        }
        if self.node(lo)?.kind == Kind::List || self.node(hi)?.kind == Kind::List {
            return Ok(false);
        }
        self.add_test(p, RANGE, &root[..rl], path, b"", lo, hi)
    }

    pub(super) fn record_of_root(
        &mut self,
        root: &[u8],
        out: &mut [u8; NAME],
    ) -> Result<usize, Problem> {
        let ty = match self.scope.lookup(&mut self.system, &mut self.tys, root)? {
            Some(t) if t != UNKNOWN => t,
            _ => return Ok(0),
        };
        let x = self.text(ty);
        let t = x.get();
        let mut i = 0;
        let mut found = (0, 0);
        let mut skip = false;
        while i < t.len() {
            if t[i] == b'(' || t[i] == b')' || t[i] == b' ' {
                i += 1;
                continue;
            }
            let start = i;
            while i < t.len() && t[i] != b'(' && t[i] != b')' && t[i] != b' ' {
                i += 1;
            }
            let w = &t[start..i];
            if skip {
                skip = false;
            } else if w == b":region" || w == b":from" {
                skip = true;
            } else if w != b"lease" && w != b"read" && w != b"write" {
                found = (start, i);
            }
        }
        let w = &t[found.0..found.1];
        out[..w.len()].copy_from_slice(w);
        Ok(w.len())
    }

    pub(super) fn tests(&mut self, c: u32, p: &mut Pattern) -> Result<bool, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(c, &mut h)?;
        let head = &h[..hl];
        let a = self.child(c, 1)?;
        let b = self.next(a)?;
        let mut root = [0u8; KEY];
        let mut rl = 0;
        let mut path = Path::new();
        if head == b"if" {
            let f = self.next(b)?;
            if self.truth(b, true)? && f != NO_NODE && self.next(f)? == NO_NODE {
                let start = p.alternative_count;
                let mut path = Path::new();
                if self.choices(c, p, &mut root, &mut rl, &mut path)? {
                    let count = (p.alternative_count - start) as u32;
                    return self.add_test(
                        p,
                        ALTERNATIVES,
                        &root[..rl],
                        path,
                        b"",
                        start as u32,
                        count,
                    );
                }
                p.alternative_count = start;
                return Ok(false);
            }
            if self.truth(f, false)? && self.next(f)? == NO_NODE {
                if self.range_test(a, b, p)? {
                    return Ok(true);
                }
                if !self.tests(a, p)? {
                    return Ok(false);
                }
                if self.tests(b, p)? {
                    return Ok(true);
                }
                if p.guard == NO_NODE && self.guard(b, p)? {
                    return Ok(true);
                }
                return Ok(false);
            }
            return Ok(false);
        }
        if head == b"some?" && self.place(a, &mut root, &mut rl, &mut path)? {
            return self.add_test(p, SOME, &root[..rl], path, b"", NO_NODE, NO_NODE);
        }
        if head == b"not" {
            let mut ih = [0u8; NAME];
            let il = self.head(a, &mut ih)?;
            if &ih[..il] == b"some?" {
                let s = self.child(a, 1)?;
                if self.place(s, &mut root, &mut rl, &mut path)? {
                    return self.add_test(p, NONE, &root[..rl], path, b"", NO_NODE, NO_NODE);
                }
            }
            return Ok(false);
        }
        if head == b"eq" {
            let mut th = [0u8; NAME];
            let tl = self.head(a, &mut th)?;
            if &th[..tl] == b"tag" {
                let s = self.child(a, 1)?;
                let mut k = [0u8; NAME];
                let kl = self.word(b, &mut k)?;
                if kl > 1 && k[0] == b':' && self.place(s, &mut root, &mut rl, &mut path)? {
                    return self.add_test(p, CASE, &root[..rl], path, &k[1..kl], NO_NODE, NO_NODE);
                }
                return Ok(false);
            }
            if self.is_literal(b)? && self.place(a, &mut root, &mut rl, &mut path)? {
                return self.add_test(p, LITERAL, &root[..rl], path, b"", b, NO_NODE);
            }
        }
        Ok(false)
    }

    fn tuple_root(&mut self, root: &[u8]) -> bool {
        let ty = match self.scope.lookup(&mut self.system, &mut self.tys, root) {
            Ok(Some(t)) if t != UNKNOWN => t,
            _ => return false,
        };
        let x = self.text(ty);
        let t = x.get();
        let mut i = 0;
        while i + 6 <= t.len() {
            if &t[i..i + 6] == b"(tuple" {
                return true;
            }
            i += 1;
        }
        false
    }

    fn values_under(&self, p: &Pattern, prefix: &Path) -> bool {
        let mut i = 0;
        let mut any = false;
        while i < p.binding_count {
            let b = &p.bindings[i];
            if b.path.extends(prefix) {
                if b.mode != 0 && b.mode != 3 {
                    return false;
                }
                any = true;
            }
            i += 1;
        }
        any || p.binding_count == 0
    }

    pub(super) fn write_pattern(
        &mut self,
        p: &Pattern,
        prefix: &Path,
        ty: u32,
        under: bool,
    ) -> Result<(), Problem> {
        let mut i = 0;
        while i < p.binding_count {
            let b = p.bindings[i];
            if b.path.count == prefix.count && b.path.extends(prefix) {
                if b.mode == 1 && !under {
                    self.write(b"ref ")?;
                } else if b.mode == 2 && !under {
                    self.write(b"ref mut ")?;
                } else if p.mutable || b.mode == 3 {
                    self.write(b"mut ")?;
                }
                return self.write(b.name.as_slice());
            }
            i += 1;
        }
        let mut i = 0;
        let mut case = [0u8; KEY];
        let mut case_length = 0;
        while i < p.test_count {
            let t = p.tests[i];
            if t.path.count == prefix.count && t.path.extends(prefix) {
                match t.kind {
                    NONE => return self.write(b"None"),
                    LITERAL => return self.expression_rust(t.low),
                    ALTERNATIVES => {
                        let mut k = 0;
                        while k < t.high {
                            if k > 0 {
                                self.write(b" | ")?;
                            }
                            self.expression_rust(p.alternatives[(t.low + k) as usize])?;
                            k += 1;
                        }
                        return Ok(());
                    }
                    RANGE => {
                        self.expression_rust(t.low)?;
                        self.write(b"..=")?;
                        return self.expression_rust(t.high);
                    }
                    CASE => {
                        let tk = t.key.as_slice();
                        case[..tk.len()].copy_from_slice(tk);
                        case_length = tk.len();
                    }
                    _ => {}
                }
            }
            i += 1;
        }
        let mut below = Path::new();
        let mut found = false;
        let mut i = 0;
        while i < p.binding_count + p.test_count && !found {
            let path = if i < p.binding_count {
                p.bindings[i].path
            } else {
                p.tests[i - p.binding_count].path
            };
            if path.count > prefix.count && path.extends(prefix) {
                below = path;
                found = true;
            }
            i += 1;
        }
        let some = self.has_test(p, prefix, SOME);
        if case_length > 0 {
            return self.case_pattern(p, prefix, &case[..case_length], under);
        }
        if !found {
            return self.write(if some { b"Some(_)" } else { b"_" });
        }
        let step = below.steps[prefix.count];
        let mut next = *prefix;
        next.push(step.kind, step.key.as_slice());
        match step.kind {
            DEREF => {
                if self.values_under(p, &next) {
                    let mut write = false;
                    if prefix.count == 0 && ty != NO_NODE && self.node(ty)?.kind == Kind::List {
                        let mut h = [0u8; NAME];
                        let hl = self.head(ty, &mut h)?;
                        let mode = self.child(ty, 1)?;
                        let mut m = [0u8; NAME];
                        let ml = self.word(mode, &mut m)?;
                        write = &h[..hl] == b"lease" && &m[..ml] == b"write";
                    }
                    self.write(if write { b"&mut " } else { b"&" })?;
                    self.write_pattern(p, &next, NO_NODE, false)
                } else {
                    self.write_pattern(p, &next, NO_NODE, true)
                }
            }
            PAYLOAD => {
                self.write(b"Some(")?;
                self.write_pattern(p, &next, NO_NODE, under)?;
                self.write(b")")
            }
            INDEX => {
                self.write(b"[")?;
                self.positions(p, prefix, INDEX, under)?;
                self.write(b"]")
            }
            _ => {
                let key = step.key.as_slice();
                if key == b"ok.0" || key == b"err.0" {
                    self.write(if key == b"ok.0" { b"Ok(" } else { b"Err(" })?;
                    self.write_pattern(p, &next, NO_NODE, under)?;
                    return self.write(b")");
                }
                if let Some(d) = last_dot(key) {
                    let mut c = [0u8; KEY];
                    c[..d].copy_from_slice(&key[..d]);
                    return self.case_pattern(p, prefix, &c[..d], under);
                }
                if key[0].is_ascii_digit() {
                    let mut name = [0u8; NAME];
                    let mut nl = 0;
                    if ty != NO_NODE && self.node(ty)?.kind != Kind::List {
                        nl = self.word(ty, &mut name)?;
                    }
                    if nl == 0 && ty == NO_NODE && only_derefs(prefix) && !self.tuple_root(p.root())
                    {
                        nl = self.record_of_root(p.root(), &mut name)?;
                    }
                    if nl > 0 {
                        self.path_text(&name[..nl])?;
                    }
                    self.write(b"(")?;
                    self.positions(p, prefix, FIELD, under)?;
                    return self.write(b")");
                }
                let mut name = [0u8; NAME];
                let mut nl = 0;
                if ty != NO_NODE {
                    nl = self.word(ty, &mut name)?;
                }
                if nl == 0 && only_derefs(prefix) {
                    nl = self.record_of_root(p.root(), &mut name)?;
                }
                if nl == 0 {
                    self.outside(&[b"a pattern of a record whose type is not known here"]);
                }
                self.path_text(&name[..nl])?;
                if key[0] == b'_' {
                    self.write(b"(")?;
                    self.positions(p, prefix, FIELD, under)?;
                    return self.write(b")");
                }
                self.named_fields(p, prefix, b"", under)
            }
        }
    }
}

fn for_digits(digits: &[u8], v: &mut u32) {
    let mut i = 0;
    while i < digits.len() {
        if digits[i].is_ascii_digit() {
            *v = *v * 10 + (digits[i] - b'0') as u32;
        }
        i += 1;
    }
}

fn only_derefs(path: &Path) -> bool {
    let mut i = 0;
    while i < path.count {
        if path.steps[i].kind != DEREF {
            return false;
        }
        i += 1;
    }
    true
}
