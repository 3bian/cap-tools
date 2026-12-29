// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::text::names::Names;
use cap_common::window::arena::Arena;
use cap_common::window::arena::BytePool;

use crate::macroexpand::macroexpand::Fault;
use crate::shape::shape;
use crate::shape::shape::NAME_BYTES;

use super::Bindings;
use super::CLAUSE_REC;
use super::MAX_CLAUSES;
use super::check_no_smuggled_unsafe;
use super::fault;
use super::instantiate_template;
use super::match_clause_pattern;
use super::parse_snippet;
use super::serialize_node;
use super::validate_pattern;
use super::window;

pub struct RuleMacros {
    pub(super) names: Names,
    pub(super) clauses: Option<Arena>,
    pub(super) pool: Option<BytePool>,
    pub(super) directory: [u8; 1024],
    pub(super) directory_length: usize,
    pub(super) expansions: u32,
}

impl RuleMacros {
    pub fn define(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        form: u32,
    ) -> Result<Option<Fault>, Error> {
        let root = nodes.get(system, form)?;
        let head = nodes.get(system, root.first)?;
        let name_at = head.next;
        if name_at == NO_NODE {
            return Ok(fault(b"M002", form, &[b"defmacro-rules needs a name"]));
        }
        let name_node = nodes.get(system, name_at)?;
        let mut name_buf = [0u8; NAME_BYTES];
        let name_len = nodes
            .text(system, &name_node, &mut name_buf)?
            .min(NAME_BYTES);

        let mut clauses_at = name_node.next;
        if clauses_at != NO_NODE {
            let maybe_attrs = nodes.get(system, clauses_at)?;
            if shape::is_map(&maybe_attrs) {
                clauses_at = maybe_attrs.next;
            }
        }
        if clauses_at == NO_NODE {
            return Ok(fault(
                b"M002",
                form,
                &[b"defmacro-rules needs a vector of [pattern template] clauses"],
            ));
        }
        let clauses_node = nodes.get(system, clauses_at)?;
        if !shape::is_vector(&clauses_node) || clauses_node.children == 0 {
            return Ok(fault(
                b"M002",
                clauses_at,
                &[b"defmacro-rules clauses must be a non-empty vector [[pattern template] ...]"],
            ));
        }

        let mut count = 0usize;
        let mut at = clauses_node.first;
        while at != NO_NODE {
            if count >= MAX_CLAUSES {
                return Ok(fault(
                    b"M002",
                    at,
                    &[b"defmacro-rules allows at most 32 clauses"],
                ));
            }
            let cl = nodes.get(system, at)?;
            if !shape::is_vector(&cl) || cl.children != 2 {
                return Ok(fault(
                    b"M002",
                    at,
                    &[b"each defmacro-rules clause must be [pattern template]"],
                ));
            }
            let pat = cl.first;
            let tmpl = nodes.get(system, pat)?.next;
            if let Some(f) = validate_pattern(system, nodes, pat)? {
                return Ok(Some(f));
            }
            if let Some(f) = check_no_smuggled_unsafe(system, nodes, tmpl)? {
                return Ok(Some(f));
            }
            count += 1;
            at = cl.next;
        }

        let dir = self.directory;
        let macro_id = self
            .names
            .add(system, &dir[..self.directory_length], &name_buf[..name_len])
            .map_err(window)?
            .index();

        let mut at = clauses_node.first;
        while at != NO_NODE {
            let cl = nodes.get(system, at)?;
            let pat = cl.first;
            let tmpl = nodes.get(system, pat)?.next;
            let mut pat_bytes = [0u8; 4096];
            let pat_len = serialize_node(system, nodes, pat, &mut pat_bytes, 0)?;
            let mut tmpl_bytes = [0u8; 4096];
            let tmpl_len = serialize_node(system, nodes, tmpl, &mut tmpl_bytes, 0)?;
            if let (Some(mut pool), Some(mut arena)) = (self.pool, self.clauses) {
                let po = match pool.append(&pat_bytes[..pat_len]) {
                    Some(o) => o as u32,
                    None => return Ok(fault(b"R010", at, &[b"defmacro-rules pool exhausted"])),
                };
                let to = match pool.append(&tmpl_bytes[..tmpl_len]) {
                    Some(o) => o as u32,
                    None => return Ok(fault(b"R010", at, &[b"defmacro-rules pool exhausted"])),
                };
                let mut rec = [0u8; CLAUSE_REC];
                Field::put32(&mut rec, 0, macro_id);
                Field::put32(&mut rec, 4, po);
                Field::put32(&mut rec, 8, pat_len as u32);
                Field::put32(&mut rec, 12, to);
                Field::put32(&mut rec, 16, tmpl_len as u32);
                if arena.push(&rec).is_none() {
                    return Ok(fault(b"R010", at, &[b"defmacro-rules arena exhausted"]));
                }
                self.pool = Some(pool);
                self.clauses = Some(arena);
            }
            at = cl.next;
        }
        Ok(None)
    }

    pub fn expand(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        call: u32,
        name: &[u8],
    ) -> Result<Option<Fault>, Error> {
        let macro_id = match self.names.find(system, name).map_err(window)? {
            Some(id) => id.index(),
            None => return Ok(None),
        };
        let arena = match self.clauses {
            Some(a) => a,
            None => return Ok(None),
        };
        let pool = match self.pool {
            Some(p) => p,
            None => return Ok(None),
        };

        let call_node = nodes.get(system, call)?;
        let mut args = [NO_NODE; 64];
        let mut arg_count = 0usize;
        let mut at = nodes.get(system, call_node.first)?.next;
        while at != NO_NODE && arg_count < args.len() {
            args[arg_count] = at;
            arg_count += 1;
            at = nodes.get(system, at)?.next;
        }

        let mut i = 0usize;
        while i < arena.length() {
            let mut rec = [0u8; CLAUSE_REC];
            if !arena.get(i, &mut rec) {
                break;
            }
            if Field::get32(&rec, 0) != macro_id {
                i += 1;
                continue;
            }
            let pat_off = Field::get32(&rec, 4) as usize;
            let pat_len = Field::get32(&rec, 8) as usize;
            let tmpl_off = Field::get32(&rec, 12) as usize;
            let tmpl_len = Field::get32(&rec, 16) as usize;
            let mut pat_buf = [0u8; 4096];
            let mut tmpl_buf = [0u8; 4096];
            let pl = pool.read(pat_off, pat_len, &mut pat_buf);
            let tl = pool.read(tmpl_off, tmpl_len, &mut tmpl_buf);

            let dir = self.directory;
            let pat_root =
                parse_snippet(system, &dir[..self.directory_length], &pat_buf[..pl], nodes)?;
            let mut binds = Bindings::new();
            if pat_root != NO_NODE
                && match_clause_pattern(system, nodes, pat_root, &args[..arg_count], &mut binds)?
            {
                self.expansions += 1;
                let tmpl_root = parse_snippet(
                    system,
                    &dir[..self.directory_length],
                    &tmpl_buf[..tl],
                    nodes,
                )?;
                if tmpl_root == NO_NODE {
                    return Ok(fault(b"M002", call, &[b"bad defmacro-rules template"]));
                }
                let built = instantiate_template(
                    system,
                    nodes,
                    tmpl_root,
                    &binds,
                    NO_NODE,
                    self.expansions,
                )?;
                let built_node = nodes.get(system, built)?;
                let mut moved = call_node;
                moved.kind = built_node.kind;
                moved.bracket = built_node.bracket;
                moved.quote = built_node.quote;
                moved.negative = built_node.negative;
                moved.synthetic = true;
                moved.first = built_node.first;
                moved.last = built_node.last;
                moved.children = built_node.children;
                moved.start = built_node.start;
                moved.length = built_node.length;
                moved.text = built_node.text;
                moved.text_length = built_node.text_length;
                moved.value = built_node.value;
                moved.id = built_node.id;
                nodes.set(system, call, &moved)?;
                let mut child = built_node.first;
                while child != NO_NODE {
                    let mut c = nodes.get(system, child)?;
                    c.parent = call;
                    nodes.set(system, child, &c)?;
                    child = c.next;
                }
                return Ok(None);
            }
            i += 1;
        }
        Ok(fault(
            b"M001",
            call,
            &[b"no defmacro-rules clause matches `", name, b"`"],
        ))
    }

    pub fn finish(&mut self, system: &mut System) {
        self.names.finish(system);
        if let Some(mut a) = self.clauses {
            a.free();
            self.clauses = None;
        }
        if let Some(mut p) = self.pool {
            p.free();
            self.pool = None;
        }
    }

    pub fn is_rule_macro(&mut self, system: &mut System, word: &[u8]) -> Result<bool, Error> {
        Ok(self.names.find(system, word).map_err(window)?.is_some())
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<RuleMacros, Error> {
        let mut dir = [0u8; 1024];
        let n = if directory.len() > 1024 {
            1024
        } else {
            directory.len()
        };
        dir[..n].copy_from_slice(&directory[..n]);
        Ok(RuleMacros {
            names: Names::new(system, directory, 2).map_err(window)?,
            clauses: Arena::new(CLAUSE_REC, 16),
            pool: BytePool::new(8192),
            directory: dir,
            directory_length: n,
            expansions: 0,
        })
    }
}
