// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind as Datum;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::delete::Delete;
use crate::facts::{NONE, TEXT, WIDTH};
use crate::insert::Insert;
use crate::pattern::{quoted, variable};
use crate::place::Place;
use crate::problem::{Problem, get};
use crate::reader::bad;
use crate::select::{GROUPS, OUTPUTS, Select};
use crate::sources::Span;
use crate::update::Update;
use crate::word::Word;

use super::plan::Plan;
use super::{Mode, Projection, Query};

impl Query {
    fn affected(
        &mut self,
        system: &mut System,
        plan: &Plan,
        s: &Select,
        out: &mut Output,
    ) -> Result<(), Problem> {
        let mut t = plan.schema;
        t.name = match Word::new(b"node") {
            Some(w) => w,
            None => Word::empty(),
        };
        let table = self.facts.create(t)?;
        let mut row = [0u64; WIDTH];
        let projection = Projection {
            columns: [0; OUTPUTS],
            groups: [0; GROUPS],
        };
        self.scan(
            system,
            plan,
            s,
            &projection,
            Mode::Affected(table),
            0,
            &mut row,
        )?;
        let mut plain = Select::new(s.at);
        plain.output_count = 0;
        self.print(system, table, &plain, b"node", out)
    }

    pub(super) fn delete(
        &mut self,
        system: &mut System,
        d: &Delete,
        out: &mut Output,
    ) -> Result<(), Problem> {
        let (s, plan) = self.node_select(system, &d.relation, d.at, d.condition)?;
        if self.dry_run {
            return self.affected(system, &plan, &s, out);
        }
        let mut row = [0u64; WIDTH];
        let projection = Projection {
            columns: [0; OUTPUTS],
            groups: [0; GROUPS],
        };
        self.scan(system, &plan, &s, &projection, Mode::Delete, 0, &mut row)
    }

    pub(super) fn edit_delete(
        &mut self,
        system: &mut System,
        plan: &Plan,
        row: &[u64; WIDTH],
    ) -> Result<(), Problem> {
        let (unit, span) = self.edited(system, plan, row)?;
        if span.synthetic {
            return Ok(());
        }
        let (mut start, mut end) = (span.start, span.start + span.length);
        let (line, before) = self.line_start(system, unit, start)?;
        if before {
            let mut e = end;
            let mut alone = true;
            loop {
                let mut b = [0u8; 1];
                if self.matcher.bytes(system, &self.sources, unit, e, &mut b)? == 0 {
                    break;
                }
                if b[0] == b'\n' {
                    e += 1;
                    break;
                }
                if b[0] != b' ' && b[0] != b'\t' && b[0] != b'\r' {
                    alone = false;
                    break;
                }
                e += 1;
            }
            if alone {
                start = line;
                end = e;
            }
        }
        let first = self.editor.mark();
        self.editor.add(system, unit, start, end, first)
    }

    pub(super) fn edit_update(
        &mut self,
        system: &mut System,
        plan: &Plan,
        u: &Update,
        row: &[u64; WIDTH],
    ) -> Result<(), Problem> {
        let (unit, span) = self.edited(system, plan, row)?;
        if span.synthetic {
            return Ok(());
        }
        let value = u.values[0];
        let v = get(system, &mut self.nodes, value)?;
        let first = self.editor.mark();
        if u.columns[0].get() == b"form" {
            match quoted(system, &mut self.nodes, value)? {
                Some(template) => self.template(system, template)?,
                None => self.piece(system, &v, span.kind == Datum::Text)?,
            }
        } else {
            if span.kind == Datum::List || span.kind == Datum::Bytes {
                return Err(Problem::new(
                    b"Q003",
                    &[b"a list has no `atom` to set; set `form` instead"],
                )
                .at(v.start.offset, v.length));
            }
            if v.quote != cap_common::lisp::quote::Quote::None {
                return Err(bad(
                    &v,
                    &[b"`atom` takes a string, symbol, number or ?capture"],
                ));
            }
            self.piece(system, &v, span.kind == Datum::Text)?;
        }
        self.editor
            .add(system, unit, span.start, span.start + span.length, first)
    }

    fn edited(
        &mut self,
        system: &mut System,
        plan: &Plan,
        row: &[u64; WIDTH],
    ) -> Result<(usize, Span), Problem> {
        let (unit, id) = match (plan.schema.find(b"unit"), plan.schema.find(b"id")) {
            (Some(u), Some(i)) => (row[u] as usize, row[i]),
            _ => return Err(Problem::new(b"Q002", &[b"`node` has no unit or id column"])),
        };
        match self.sources.span(system, unit, id)? {
            Some(s) => Ok((unit, s)),
            None => Err(Problem::new(
                b"Q003",
                &[b"these node rows came from a fact stream and are read-only; give the LISP source with --source to edit it"],
            )),
        }
    }

    pub(super) fn insert(
        &mut self,
        system: &mut System,
        i: &Insert,
        out: &mut Output,
    ) -> Result<(), Problem> {
        let mut s = Select::new(i.at);
        s.from = i.relation;
        s.from_at = i.at;
        let plan = self.plan(system, &s)?;
        let mut found = false;
        let mut unit = 0;
        while unit < self.sources.count {
            if let Some(span) = self.sources.span(system, unit, i.target)? {
                found = true;
                if self.dry_run {
                    unit += 1;
                    continue;
                }
                self.insert_at(system, i, unit, span)?;
            }
            unit += 1;
        }
        if !found {
            let node = get(system, &mut self.nodes, i.target_at)?;
            return Err(Problem::new(
                b"Q002",
                &[b"no LISP source given with --source has this node"],
            )
            .at(node.start.offset, node.length));
        }
        if self.dry_run {
            let id = match plan.schema.find(b"id") {
                Some(c) => c,
                None => return Err(Problem::new(b"Q002", &[b"`node` has no id column"])),
            };
            let mut t = plan.schema;
            t.name = match Word::new(b"node") {
                Some(w) => w,
                None => Word::empty(),
            };
            let table = self.facts.create(t)?;
            let from = plan.tables[0];
            let mut at = self.facts.tables[from].first;
            while at != NONE {
                let r = self.facts.row(system, at)?;
                if r.values[id] == i.target {
                    self.facts
                        .insert(system, table, &r.values[..plan.schema.count])?;
                }
                at = r.next;
            }
            let plain = Select::new(i.at);
            return self.print(system, table, &plain, b"node", out);
        }
        Ok(())
    }

    fn insert_at(
        &mut self,
        system: &mut System,
        i: &Insert,
        unit: usize,
        span: Span,
    ) -> Result<(), Problem> {
        let end = span.start + span.length;
        let (line, own_line) = self.line_start(system, unit, span.start)?;
        let mut indent = [0u8; 256];
        let mut indent_length = 0;
        if own_line {
            let mut at = line;
            while at < span.start && indent_length < 256 {
                let mut b = [0u8; 1];
                self.matcher
                    .bytes(system, &self.sources, unit, at, &mut b)?;
                indent[indent_length] = b[0];
                indent_length += 1;
                at += 1;
            }
        }
        let mut k = 0;
        while k < i.count {
            let d = get(system, &mut self.nodes, i.data[k])?;
            let first = self.editor.mark();
            let datum = (d.start.offset, d.start.offset + d.length);
            let at = match i.place {
                Place::After => {
                    if own_line {
                        self.editor.literal(system, b"\n")?;
                        self.editor.literal(system, &indent[..indent_length])?;
                    } else {
                        self.editor.literal(system, b" ")?;
                    }
                    self.literal_text(system, datum.0, datum.1)?;
                    end
                }
                Place::Before => {
                    self.literal_text(system, datum.0, datum.1)?;
                    if own_line {
                        self.editor.literal(system, b"\n")?;
                        self.editor.literal(system, &indent[..indent_length])?;
                    } else {
                        self.editor.literal(system, b" ")?;
                    }
                    span.start
                }
                Place::FirstIn | Place::LastIn => {
                    if span.kind != Datum::List {
                        let node = get(system, &mut self.nodes, i.target_at)?;
                        return Err(bad(&node, &[b":first-in and :last-in need a list node"]));
                    }
                    let (open, empty) = self.list_inside(system, unit, span.start, end)?;
                    if i.place == Place::FirstIn {
                        self.literal_text(system, datum.0, datum.1)?;
                        if !empty {
                            self.editor.literal(system, b" ")?;
                        }
                        open
                    } else {
                        if !empty {
                            self.editor.literal(system, b" ")?;
                        }
                        self.literal_text(system, datum.0, datum.1)?;
                        end - 1
                    }
                }
            };
            self.editor.add(system, unit, at, at, first)?;
            k += 1;
        }
        Ok(())
    }

    fn line_start(
        &mut self,
        system: &mut System,
        unit: usize,
        offset: u64,
    ) -> Result<(u64, bool), Problem> {
        let mut at = offset;
        let mut blank = true;
        while at > 0 {
            let mut b = [0u8; 1];
            self.matcher
                .bytes(system, &self.sources, unit, at - 1, &mut b)?;
            if b[0] == b'\n' {
                break;
            }
            if b[0] != b' ' && b[0] != b'\t' {
                blank = false;
            }
            at -= 1;
        }
        Ok((at, blank))
    }

    fn list_inside(
        &mut self,
        system: &mut System,
        unit: usize,
        start: u64,
        end: u64,
    ) -> Result<(u64, bool), Problem> {
        let mut at = start;
        let mut b = [0u8; 1];
        while at < end {
            self.matcher
                .bytes(system, &self.sources, unit, at, &mut b)?;
            at += 1;
            if b[0] == b'(' {
                break;
            }
        }
        let mut empty = true;
        let mut k = at;
        while k + 1 < end {
            self.matcher.bytes(system, &self.sources, unit, k, &mut b)?;
            if b[0] != b' ' && b[0] != b'\t' && b[0] != b'\n' && b[0] != b'\r' {
                empty = false;
                break;
            }
            k += 1;
        }
        Ok((at, empty))
    }

    fn literal_text(&mut self, system: &mut System, from: u64, to: u64) -> Result<(), Problem> {
        if to <= from {
            return Ok(());
        }
        let (a, b) = (from as usize, to as usize);
        let mut copy = [0u8; TEXT];
        let l = if b - a > TEXT { TEXT } else { b - a };
        copy[..l].copy_from_slice(&self.text[a..a + l]);
        self.editor.literal(system, &copy[..l])
    }

    fn node_select(
        &mut self,
        system: &mut System,
        relation: &Word,
        at: u32,
        condition: u32,
    ) -> Result<(Select, Plan), Problem> {
        let mut s = Select::new(at);
        s.from = *relation;
        s.from_at = at;
        s.condition = condition;
        let plan = self.plan(system, &s)?;
        Ok((s, plan))
    }

    fn piece(&mut self, system: &mut System, v: &Node, string: bool) -> Result<(), Problem> {
        if variable(system, &mut self.nodes, v)? == 1 {
            let mut text = [0u8; 32];
            let n = match self.nodes.text(system, v, &mut text) {
                Ok(n) => n,
                Err(e) => return Err(Problem::lisp(e)),
            };
            return match self.captures.find(&text[..n]) {
                Some(i) => {
                    let (s, l) = (self.captures.starts[i], self.captures.lengths[i]);
                    self.editor.source(system, s, s + l)
                }
                None => Err(bad(
                    v,
                    &[b"`", &text[..n], b"` is not captured by the :where"],
                )),
            };
        }
        if v.kind == Datum::Text && !string {
            let mut text = [0u8; TEXT];
            let n = match self.nodes.text(system, v, &mut text) {
                Ok(n) => n,
                Err(e) => return Err(Problem::lisp(e)),
            };
            let n = if n > TEXT { TEXT } else { n };
            return self.editor.literal(system, &text[..n]);
        }
        let (s, l) = (v.start.offset as usize, v.length as usize);
        let mut copy = [0u8; TEXT];
        let l = if l > TEXT { TEXT } else { l };
        copy[..l].copy_from_slice(&self.text[s..s + l]);
        self.editor.literal(system, &copy[..l])
    }

    fn template(&mut self, system: &mut System, template: u32) -> Result<(), Problem> {
        let t = get(system, &mut self.nodes, template)?;
        let mut cursor = t.start.offset;
        self.template_node(system, template, &mut cursor)?;
        self.literal_text(system, cursor, t.start.offset + t.length)
    }

    fn template_node(
        &mut self,
        system: &mut System,
        index: u32,
        cursor: &mut u64,
    ) -> Result<(), Problem> {
        let n = get(system, &mut self.nodes, index)?;
        if variable(system, &mut self.nodes, &n)? == 1 {
            self.literal_text(system, *cursor, n.start.offset)?;
            self.piece(system, &n, false)?;
            *cursor = n.start.offset + n.length;
            return Ok(());
        }
        let mut at = n.first;
        while at != NO_NODE {
            self.template_node(system, at, cursor)?;
            at = get(system, &mut self.nodes, at)?.next;
        }
        Ok(())
    }

    pub(super) fn update(
        &mut self,
        system: &mut System,
        u: &Update,
        out: &mut Output,
    ) -> Result<(), Problem> {
        let (s, plan) = self.node_select(system, &u.relation, u.at, u.condition)?;
        let mut i = 0;
        while i < u.count {
            let c = u.columns[i].get();
            if c != b"atom" && c != b"form" {
                let node = get(system, &mut self.nodes, u.column_ats[i])?;
                return Err(Problem::new(
                    b"Q003",
                    &[
                        b"`",
                        c,
                        b"` is derived from the source; only `atom` and `form` can be set",
                    ],
                )
                .at(node.start.offset, node.length));
            }
            i += 1;
        }
        if u.count > 1 {
            let node = get(system, &mut self.nodes, u.at)?;
            return Err(bad(&node, &[b"set `atom` or `form`, not both"]));
        }
        if self.dry_run {
            return self.affected(system, &plan, &s, out);
        }
        let mut row = [0u64; WIDTH];
        let projection = Projection {
            columns: [0; OUTPUTS],
            groups: [0; GROUPS],
        };
        self.scan(
            system,
            &plan,
            &s,
            &projection,
            Mode::Update(*u),
            0,
            &mut row,
        )
    }
}
