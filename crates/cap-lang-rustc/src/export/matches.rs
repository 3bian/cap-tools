// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;

use super::{ARMS, CASE, DEREF, KEY, NONE, Path, Pattern, SOME, is_temporary};
use crate::problem::Problem;
use crate::ty::UNKNOWN;
use crate::typing::{NAME, Typing};

impl Typing {
    pub(super) fn scrutinee_of(&mut self, body: u32, root: &[u8]) -> Result<bool, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(body, &mut h)?;
        let a = self.child(body, 1)?;
        match &h[..hl] {
            b"switch" => {
                let mut ah = [0u8; NAME];
                let al = self.head(a, &mut ah)?;
                let s = if &ah[..al] == b"tag" {
                    self.child(a, 1)?
                } else {
                    a
                };
                let mut r = [0u8; KEY];
                let mut rl = 0;
                let mut path = Path::new();
                Ok(self.place(s, &mut r, &mut rl, &mut path)? && r[..rl] == *root)
            }
            b"if-some" => {
                let s = self.child(a, 1)?;
                Ok(self.is(s, root)?)
            }
            b"if" => {
                let mut p = Pattern::new();
                Ok(self.tests(a, &mut p)? && p.root() == root)
            }
            _ => Ok(false),
        }
    }

    pub(super) fn matching(&mut self, body: u32, e: u32) -> Result<(), Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(body, &mut h)?;
        match &h[..hl] {
            b"switch" => self.switch_rust(body, e),
            b"if-some" => self.if_some_rust(body, e),
            _ => self.chain_rust(body, e),
        }
    }

    pub(super) fn switch_rust(&mut self, index: u32, e: u32) -> Result<(), Problem> {
        let s = self.child(index, 1)?;
        let mut sh = [0u8; NAME];
        let sl = self.head(s, &mut sh)?;
        let tagged = &sh[..sl] == b"tag";
        let place_node = if tagged { self.child(s, 1)? } else { s };
        let mut root = [0u8; KEY];
        let mut rl = 0;
        let mut base = Path::new();
        let placed = self.place(place_node, &mut root, &mut rl, &mut base)?;
        self.keyword_rust(b"switch", b" ")?;
        if e != NO_NODE {
            self.expression_rust(e)?;
        } else if tagged && placed && base.count > 0 && base.steps[base.count - 1].kind == DEREF {
            let inner = self.child(place_node, 1)?;
            self.expression_rust(inner)?;
        } else {
            self.expression_rust(place_node)?;
        }
        self.write(b" {")?;
        self.depth += 1;
        let mut arm = self.next(s)?;
        while arm != NO_NODE {
            let label = self.child(arm, 1)?;
            let word = self.child(arm, 0)?;
            let mut lh = [0u8; NAME];
            let ll = self.head(label, &mut lh)?;
            if self.is(word, b"default")?
                && &lh[..ll] == b"trap"
                && self.next(label)? == NO_NODE
                && self.next(arm)? == NO_NODE
            {
                break;
            }
            self.item_line()?;
            let scope = self.scope.enter();
            if self.is(word, b"default")? {
                self.write(b"_ => ")?;
                self.arm_body(label, NO_NODE)?;
            } else if tagged {
                let mut p = Pattern::new();
                let mut k = [0u8; NAME];
                let kl = self.word(label, &mut k)?;
                p.rooted(&root[..rl]);
                self.add_test(&mut p, CASE, &root[..rl], base, &k[1..kl], NO_NODE, NO_NODE)?;
                let body = self.next(label)?;
                let (rest, stop) = self.peel(body, &mut p)?;
                let stop = if rest == body { NO_NODE } else { stop };
                let mut start = base;
                let under = start.count > 0 && start.steps[start.count - 1].kind == DEREF;
                if under {
                    start.count -= 1;
                    p.tests[0].path = start;
                    let mut i = 0;
                    while i < p.binding_count {
                        drop_step(&mut p.bindings[i].path, start.count);
                        i += 1;
                    }
                }
                self.write_pattern(&p, &start, NO_NODE, under)?;
                self.bind_names(&p)?;
                self.write(b" => ")?;
                self.arm_body(rest, stop)?;
            } else {
                self.expression_rust(label)?;
                self.write(b" => ")?;
                let body = self.next(label)?;
                self.arm_body(body, NO_NODE)?;
            }
            self.write(b",")?;
            self.scope.leave(scope);
            arm = self.next(arm)?;
        }
        self.depth -= 1;
        self.item_line()?;
        self.write(b"}")
    }

    fn arm_body(&mut self, body: u32, stop: u32) -> Result<(), Problem> {
        let next = self.next(body)?;
        let mut h = [0u8; NAME];
        let hl = self.head(body, &mut h)?;
        if next == stop && &h[..hl] != b"let" && &h[..hl] != b"begin" {
            return self.expression_rust(body);
        }
        self.block_to(body, stop)
    }

    pub(super) fn block_rust(&mut self, first: u32) -> Result<(), Problem> {
        self.block_to(first, NO_NODE)
    }

    pub(super) fn block_one(&mut self, index: u32) -> Result<(), Problem> {
        let stop = self.next(index)?;
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        if &h[..hl] == b"begin" {
            let first = self.child(index, 1)?;
            self.begin_body = true;
            return self.block_to(first, NO_NODE);
        }
        self.block_to(index, stop)
    }

    fn block_to(&mut self, first: u32, stop: u32) -> Result<(), Problem> {
        self.write(b"{")?;
        self.depth += 1;
        self.statements_to(first, stop, true)?;
        self.depth -= 1;
        self.item_line()?;
        self.write(b"}")
    }

    pub(super) fn if_some_rust(&mut self, index: u32, e: u32) -> Result<(), Problem> {
        let vector = self.child(index, 1)?;
        let then = self.next(vector)?;
        let otherwise = self.next(then)?;
        let name = self.node(vector)?.first;
        let s = self.next(name)?;
        let mut t = [0u8; NAME];
        let l = self.word(name, &mut t)?;
        if self.is(then, &t[..l])? && is_temporary(&t[..l], b'v') {
            let mut h = [0u8; NAME];
            let hl = self.head(otherwise, &mut h)?;
            if &h[..hl] == b"return" {
                self.write(b"(")?;
                self.expression_rust(if e != NO_NODE { e } else { s })?;
                return self.write(b"?)");
            }
            self.write(b"(")?;
            self.expression_rust(if e != NO_NODE { e } else { s })?;
            self.write(b").unwrap_or(")?;
            self.expression_rust(otherwise)?;
            return self.write(b")");
        }
        let scope = self.scope.enter();
        self.keyword_rust(b"if", b" ")?;
        self.keyword_rust(b"let", b" Some(")?;
        self.copy(name)?;
        self.write(b") = ")?;
        self.expression_rust(if e != NO_NODE { e } else { s })?;
        self.write(b" ")?;
        self.scope
            .bind(&mut self.system, &mut self.tys, &t[..l], UNKNOWN)?;
        self.block_one(then)?;
        self.scope.leave(scope);
        if otherwise != NO_NODE {
            self.other_keyword_rust(b"if", b"else", b" ", b" ")?;
            self.else_rust(otherwise)?;
        }
        Ok(())
    }

    pub(super) fn else_rust(&mut self, index: u32) -> Result<(), Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        let head = &h[..hl];
        if head == b"if-some"
            || (head == b"if" && !self.is_and_or(index)? && !self.is_match(index)?)
        {
            return self.expression_rust(index);
        }
        self.block_one(index)
    }

    fn is_match(&mut self, index: u32) -> Result<bool, Problem> {
        let c = self.child(index, 1)?;
        let then = self.next(c)?;
        let mut p = Pattern::new();
        if !self.tests(c, &mut p)? {
            return Ok(false);
        }
        if p.guard != NO_NODE || self.ends_unreachable(index)? {
            return Ok(true);
        }
        let _ = then;
        Ok(false)
    }

    pub(super) fn is_and_or(&mut self, index: u32) -> Result<bool, Problem> {
        let n = self.node(index)?;
        if n.children != 4 {
            return Ok(false);
        }
        let a = self.child(index, 1)?;
        let b = self.next(a)?;
        let c = self.next(b)?;
        if self.truth(c, false)? || self.truth(b, true)? {
            let mut h = [0u8; NAME];
            let hl = self.head(b, &mut h)?;
            let mut g = [0u8; NAME];
            let gl = self.head(c, &mut g)?;
            return Ok(!is_block(&h[..hl]) && !is_block(&g[..gl]));
        }
        Ok(false)
    }

    pub(super) fn chain_rust(&mut self, index: u32, e: u32) -> Result<(), Problem> {
        let mut arms = [(NO_NODE, NO_NODE); ARMS];
        let mut count = 0;
        let mut at = index;
        let mut rest = NO_NODE;
        let mut root = [0u8; KEY];
        let mut rl = 0;
        let mut guarded = false;
        loop {
            let mut h = [0u8; NAME];
            let hl = self.head(at, &mut h)?;
            if &h[..hl] != b"if" || count == ARMS {
                rest = at;
                break;
            }
            let c = self.child(at, 1)?;
            let mut p = Pattern::new();
            if !self.tests(c, &mut p)?
                || (count > 0 && p.root() != &root[..rl])
                || p.root_length == 0
            {
                rest = at;
                break;
            }
            if count == 0 {
                rl = p.root_length;
                root[..rl].copy_from_slice(p.root());
            }
            guarded = guarded || p.guard != NO_NODE;
            let then = self.next(c)?;
            arms[count] = (c, then);
            count += 1;
            at = self.next(then)?;
            if at == NO_NODE {
                break;
            }
        }
        let mut uh = [0u8; NAME];
        let ul = self.head(rest, &mut uh)?;
        let unreachable = &uh[..ul] == b"unreachable";
        let mut optional = false;
        let mut k = 0;
        while k < count {
            let mut p = Pattern::new();
            self.tests(arms[k].0, &mut p)?;
            optional = optional || has_kind(&p, SOME) || has_kind(&p, NONE);
            k += 1;
        }
        let as_match = rest != NO_NODE && (guarded || unreachable || e != NO_NODE || optional);
        if as_match {
            self.keyword_rust(b"switch", b" ")?;
            self.scrutinee_rust(e, &root[..rl], &arms[..count])?;
            self.write(b" {")?;
            self.depth += 1;
        }
        let mut k = 0;
        while k < count {
            let (c, then) = arms[k];
            let mut p = Pattern::new();
            self.tests(c, &mut p)?;
            let (body, stop) = self.peel(then, &mut p)?;
            let scope = self.scope.enter();
            let (start, under) = self.start_of(&mut p);
            if as_match {
                self.item_line()?;
                self.write_pattern(&p, &start, NO_NODE, under)?;
                if p.guard != NO_NODE {
                    self.write(b" if ")?;
                    self.expression_rust(p.guard)?;
                }
                self.bind_names(&p)?;
                self.write(b" => ")?;
                self.arm_body(body, stop)?;
                self.write(b",")?;
            } else {
                if k > 0 {
                    self.other_keyword_rust(b"if", b"else", b" ", b" ")?;
                }
                self.keyword_rust(b"if", b" ")?;
                self.keyword_rust(b"let", b" ")?;
                self.write_pattern(&p, &start, NO_NODE, under)?;
                self.write(b" = ")?;
                self.scrutinee_rust(e, &root[..rl], &arms[..count])?;
                self.bind_names(&p)?;
                self.write(b" ")?;
                self.block_to(body, stop)?;
            }
            self.scope.leave(scope);
            k += 1;
        }
        if as_match {
            if !unreachable && rest != NO_NODE {
                self.item_line()?;
                self.write(b"_ => ")?;
                self.arm_body(rest, NO_NODE)?;
                self.write(b",")?;
            }
            self.depth -= 1;
            self.item_line()?;
            self.write(b"}")
        } else if rest != NO_NODE {
            self.other_keyword_rust(b"if", b"else", b" ", b" ")?;
            self.else_rust(rest)
        } else {
            Ok(())
        }
    }

    pub(super) fn start_of(&self, p: &mut Pattern) -> (Path, bool) {
        let mut deref = p.binding_count + p.test_count > 0;
        let mut i = 0;
        while i < p.binding_count + p.test_count {
            let path = if i < p.binding_count {
                &p.bindings[i].path
            } else {
                &p.tests[i - p.binding_count].path
            };
            if path.count == 0 || path.steps[0].kind != DEREF {
                deref = false;
            }
            i += 1;
        }
        if !deref {
            return (Path::new(), false);
        }
        let mut i = 0;
        while i < p.binding_count {
            drop_step(&mut p.bindings[i].path, 0);
            i += 1;
        }
        let mut i = 0;
        while i < p.test_count {
            drop_step(&mut p.tests[i].path, 0);
            i += 1;
        }
        let mut by_value = false;
        let mut i = 0;
        while i < p.binding_count {
            if p.bindings[i].mode == 0 || p.bindings[i].mode == 3 {
                by_value = true;
            }
            i += 1;
        }
        (Path::new(), !by_value)
    }

    fn scrutinee_rust(&mut self, e: u32, root: &[u8], _arms: &[(u32, u32)]) -> Result<(), Problem> {
        if e != NO_NODE {
            return self.expression_rust(e);
        }
        self.path_text(root)
    }
}

fn is_block(w: &[u8]) -> bool {
    w == b"let" || w == b"begin" || w == b"set!" || w == b"return"
}

fn has_kind(p: &Pattern, kind: u8) -> bool {
    let mut i = 0;
    while i < p.test_count {
        if p.tests[i].kind == kind {
            return true;
        }
        i += 1;
    }
    false
}

fn drop_step(path: &mut Path, k: usize) {
    if k >= path.count {
        return;
    }
    let mut i = k;
    while i + 1 < path.count {
        path.steps[i] = path.steps[i + 1];
        i += 1;
    }
    path.count -= 1;
}
