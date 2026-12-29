// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::system::system::System;
use cap_lisp::emit::rules::{INTEGER, LIST, Rules};

use crate::registers::{self, Class};
use crate::rules;
use crate::tree::{self, Short};

use super::{Assembly, BOUND, Bindings, CHANGED, MATCHED, SCAN};

impl Assembly {
    #[allow(clippy::too_many_arguments)]
    fn build(
        &mut self,
        system: &mut System,
        rules: &mut Rules,
        record: u64,
        parent: u32,
        bound: &Bindings,
        rule: u32,
        from: u64,
    ) -> Result<(u32, u64), Error> {
        let r = rules.record(system, record)?;
        if r.kind == LIST {
            let l = tree::list(system, &mut self.nodes, parent, Bracket::Round)?;
            self.provenance
                .made(system, &mut self.nodes, l, rule, from)?;
            let mut at = record + 1;
            let mut c = 0;
            while c < r.children {
                let (_, next) = self.build(system, rules, at, l, bound, rule, from)?;
                at = next;
                c += 1;
            }
            return Ok((l, record + r.size as u64));
        }
        if r.kind == INTEGER {
            let v = if r.negative {
                -(r.value as i128)
            } else {
                r.value as i128
            };
            let n = tree::integer(system, &mut self.nodes, parent, v)?;
            self.provenance
                .made(system, &mut self.nodes, n, rule, from)?;
            return Ok((n, record + 1));
        }
        let mut t = [0u8; 64];
        let tl = rules.text(system, &r, &mut t)?;
        let n = match bound.find(&t[..tl]) {
            Some(b) => tree::copy_atom(system, &mut self.nodes, bound.nodes[b], parent)?,
            None => {
                let n = tree::symbol(system, &mut self.nodes, parent, &t[..tl])?;
                self.provenance
                    .made(system, &mut self.nodes, n, rule, from)?;
                n
            }
        };
        Ok((n, record + 1))
    }

    pub fn combine(&mut self, system: &mut System, rules: &mut Rules) -> Result<(), Error> {
        let mut i = 0;
        while i < self.count() {
            if !self.can_fire() {
                break;
            }
            if !self.deleted(system, i)? && self.is_instruction(system, i)? {
                let h = self.head(system, i)?;
                let mut key = Short::empty();
                if key.push(b"combine/") && key.push(h.get()) {
                    let mut r = rules.first(system, key.get())?;
                    while r != u32::MAX {
                        if !self.can_fire() {
                            break;
                        }
                        if self.try_row(system, rules, i, r)? {
                            break;
                        }
                        r = rules.rule(system, r)?.next;
                    }
                }
            }
            i += 1;
        }
        Ok(())
    }

    fn matches(
        &mut self,
        system: &mut System,
        rules: &mut Rules,
        record: u64,
        node: u32,
        bound: &mut Bindings,
    ) -> Result<Option<u64>, Error> {
        let r = rules.record(system, record)?;
        let n = self.nodes.get(system, node)?;
        if r.kind == LIST {
            if n.kind != Kind::List || n.bracket != Bracket::Round || n.children != r.children {
                return Ok(None);
            }
            let mut at = record + 1;
            let mut c = n.first;
            while c != NO_NODE {
                at = match self.matches(system, rules, at, c, bound)? {
                    Some(a) => a,
                    None => return Ok(None),
                };
                c = self.nodes.get(system, c)?.next;
            }
            return Ok(Some(record + r.size as u64));
        }
        if r.kind == INTEGER {
            if n.kind == Kind::Integer && n.value == r.value as u128 && n.negative == r.negative {
                return Ok(Some(record + 1));
            }
            return Ok(None);
        }
        let mut t = [0u8; 64];
        let tl = rules.text(system, &r, &mut t)?;
        let word = &t[..tl];
        if n.kind != Kind::Symbol {
            return Ok(None);
        }
        if tl > 1 && word[0] == b'?' {
            let reg = match self.register(system, node)? {
                Some(x) => x,
                None => return Ok(None),
            };
            match bound.find(word) {
                Some(b) => {
                    if bound.registers[b] != reg {
                        return Ok(None);
                    }
                }
                None => {
                    if bound.count == BOUND {
                        return Ok(None);
                    }
                    let name = match Short::new(word) {
                        Some(s) => s,
                        None => return Ok(None),
                    };
                    bound.names[bound.count] = name;
                    bound.registers[bound.count] = reg;
                    bound.nodes[bound.count] = node;
                    bound.count += 1;
                }
            }
            return Ok(Some(record + 1));
        }
        if self.nodes.is(system, &n, word)? {
            return Ok(Some(record + 1));
        }
        Ok(None)
    }

    fn read_only_as(
        &mut self,
        system: &mut System,
        rules: &mut Rules,
        rule: &cap_lisp::emit::rules::Rule,
        forms: &[u32],
        var: &[u8],
        t: u8,
    ) -> Result<bool, Error> {
        let mut defined = false;
        let mut record = rule.pattern;
        let mut m = 0;
        while m < forms.len() {
            let r = rules.record(system, record)?;
            let h = self.head(system, forms[m])?;
            if r.kind != LIST || registers::class(h.get()) != Class::Write {
                return Ok(false);
            }
            let f = self.form(system, forms[m])?;
            let first = self.nodes.get(system, f.root)?.first;
            let mut node = self.nodes.get(system, first)?.next;
            let mut at = record + 2;
            let mut position = 0;
            while node != NO_NODE {
                let rr = rules.record(system, at)?;
                let mut text = [0u8; 64];
                let tl = if rr.kind == LIST {
                    0
                } else {
                    rules.text(system, &rr, &mut text)?
                };
                let is_var = &text[..tl] == var;
                if position == 0 {
                    if is_var && !defined {
                        defined = true;
                        position += 1;
                        at += rr.size as u64;
                        node = self.nodes.get(system, node)?.next;
                        continue;
                    }
                } else if defined && !is_var && self.names_register(system, node, t)? {
                    return Ok(false);
                }
                position += 1;
                at += rr.size as u64;
                node = self.nodes.get(system, node)?.next;
            }
            record += r.size as u64;
            m += 1;
        }
        Ok(defined)
    }

    fn replace_row(
        &mut self,
        system: &mut System,
        rules: &mut Rules,
        rule: &cap_lisp::emit::rules::Rule,
        index: u32,
        forms: &[u32],
        bound: &Bindings,
    ) -> Result<(), Error> {
        let number = rules::COMBINE + index;
        let from = self.root_id(system, forms[0])?;
        let (root, _) = self.build(system, rules, rule.steps, NO_NODE, bound, number, from)?;
        let mut m = 1;
        while m < forms.len() {
            let id = self.root_id(system, forms[m])?;
            self.provenance
                .link(system, &mut self.nodes, root, number, id, Role::Merged)?;
            self.delete(system, forms[m])?;
            m += 1;
        }
        self.provenance
            .fired(system, &mut self.nodes, root, number)?;
        let mut f = self.form(system, forms[0])?;
        f.root = root;
        f.flags |= CHANGED;
        self.set_form(system, forms[0], &f)?;
        self.fired += 1;
        Ok(())
    }

    fn rewritten(&mut self, system: &mut System, forms: &[u32], t: u8) -> Result<bool, Error> {
        let mut m = 0;
        while m < forms.len() {
            let h = self.head(system, forms[m])?;
            if registers::class(h.get()) == Class::Write {
                let d = self.operand(system, forms[m], 0)?;
                if self.register(system, d)? == Some(t) {
                    return Ok(true);
                }
            }
            m += 1;
        }
        Ok(false)
    }

    fn try_row(
        &mut self,
        system: &mut System,
        rules: &mut Rules,
        i: u32,
        index: u32,
    ) -> Result<bool, Error> {
        let rule = rules.rule(system, index)?;
        let count = rule.pattern_count as usize;
        if count == 0 || count > MATCHED || rule.step_count != 1 {
            return Ok(false);
        }
        let mut forms = [0u32; MATCHED];
        let mut bound = Bindings::new();
        let mut record = rule.pattern;
        let mut k = i;
        let mut m = 0;
        while m < count {
            if k >= self.count() || !self.is_instruction(system, k)? {
                return Ok(false);
            }
            let f = self.form(system, k)?;
            record = match self.matches(system, rules, record, f.root, &mut bound)? {
                Some(r) => r,
                None => return Ok(false),
            };
            forms[m] = k;
            m += 1;
            k = self.following(system, k)?;
        }
        let after = k;
        let mut d = 0;
        while d < rule.any.count {
            let var = rule.any.words[d];
            let b = match bound.find(var.get()) {
                Some(b) => b,
                None => return Ok(false),
            };
            let t = bound.registers[b];
            if t == 0 || !self.read_only_as(system, rules, &rule, &forms[..count], var.get(), t)? {
                return Ok(false);
            }
            let mut budget = SCAN;
            if !self.rewritten(system, &forms[1..count], t)?
                && !self.dead_from(system, after, t, &mut budget)?
            {
                return Ok(false);
            }
            d += 1;
        }
        self.replace_row(system, rules, &rule, index, &forms[..count], &bound)?;
        Ok(true)
    }
}
