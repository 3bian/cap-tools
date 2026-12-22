// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::kind::Kind;
use cap_common::lisp::builtin::Builtin;
use cap_common::lisp::kind::Kind as Datum;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;
use cap_common::window::store::Store;

use crate::aggregate::Aggregate;
use crate::condition::Condition;
use crate::delete::Delete;
use crate::editor::Editor;
use crate::facts::{Facts, NONE, TEXT, Table, WIDTH};
use crate::index::{Indexes, prefix};
use crate::insert::Insert;
use crate::pattern::{Captures, Matcher, quoted, variable};
use crate::place::Place;
use crate::problem::{Problem, get, window};
use crate::reader::{Reader, bad, word};
use crate::select::{GROUPS, JOINS, OUTPUTS, Select};
use crate::sort::{By, sort};
use crate::sources::Sources;
use crate::statement::Statement;
use crate::update::Update;
use crate::value::{Class, Value};
use crate::view::View;
use crate::word::Word;

pub const STATEMENT: usize = 65536;
const PAGES: u32 = 4;

#[derive(Clone, Copy)]
pub struct Plan {
    pub tables: [usize; JOINS + 1],
    pub count: usize,
    pub maps: [[u8; WIDTH]; JOINS + 1],
    pub keys: [[bool; WIDTH]; JOINS + 1],
    pub schema: Table,
}

#[derive(Clone, Copy)]
struct Projection {
    columns: [usize; OUTPUTS],
    groups: [usize; GROUPS],
}

#[derive(Clone, Copy)]
enum Mode {
    Rows(usize),
    Groups(usize),
    Affected(usize),
    Update(Update),
    Delete,
}

fn unknown(what: &[u8], name: &[u8], node: &Node) -> Problem {
    Problem::new(b"Q002", &[b"unknown ", what, b" `", name, b"`"])
        .at(node.start.offset, node.length)
}

pub struct Query {
    pub facts: Facts,
    pub sources: Sources,
    pub matcher: Matcher,
    pub editor: Editor,
    pub nodes: Nodes,
    pub text: [u8; STATEMENT],
    pub text_length: usize,
    pub captures: Captures,
    pub dry_run: bool,
    pub rows_read: u64,
    pub indexes: Indexes,
    pub indexed: bool,
    scratch: [u8; TEXT],
}

impl Query {
    pub fn new(system: &mut System, directory: &[u8]) -> Result<Query, Problem> {
        let facts = Facts::new(system, directory)?;
        let sources = Sources::new(system, directory)?;
        let matcher = Matcher::new(system, directory)?;
        let editor = Editor::new(system, directory)?;
        let nodes = match Nodes::new(system, directory, PAGES) {
            Ok(n) => n,
            Err(e) => return Err(Problem::lisp(e)),
        };
        Ok(Query {
            facts,
            sources,
            matcher,
            editor,
            nodes,
            text: [0; STATEMENT],
            text_length: 0,
            captures: Captures::new(),
            dry_run: false,
            rows_read: 0,
            indexes: Indexes::new(),
            indexed: true,
            scratch: [0; TEXT],
        })
    }

    pub fn finish(&mut self, system: &mut System) {
        self.indexes.clear(system);
        self.facts.finish(system);
        self.sources.finish(system);
        self.matcher.finish(system);
        self.editor.finish(system);
        self.nodes.finish(system);
    }

    pub fn run(
        &mut self,
        system: &mut System,
        text: &[u8],
        out: &mut Output,
    ) -> Result<(), Problem> {
        if text.len() > STATEMENT {
            return Err(Problem::new(
                b"Q001",
                &[b"the statement text is longer than 65536 bytes"],
            ));
        }
        self.text[..text.len()].copy_from_slice(text);
        self.text_length = text.len();
        let mut directory = [0u8; 1024];
        let n = self.facts.directory().len();
        directory[..n].copy_from_slice(self.facts.directory());
        let mut reader = match Builtin::open(system, &directory[..n], text) {
            Ok(r) => r,
            Err(e) => return Err(Problem::lisp(e)),
        };
        let mut result = Ok(());
        loop {
            match reader.run(system, &mut self.nodes) {
                Ok(false) => break,
                Ok(true) => {}
                Err(e) => {
                    let at = reader.at.offset;
                    result = Err(Problem::lisp(e).at(at, 0));
                    break;
                }
            }
            result = self.statement(system, out);
            if result.is_err() {
                break;
            }
        }
        reader.input.finish();
        result
    }

    fn statement(&mut self, system: &mut System, out: &mut Output) -> Result<(), Problem> {
        let statement = Reader::statement(system, &mut self.nodes, 0)?;
        self.indexes.clear(system);
        let mark = self.facts.mark();
        let result = match statement {
            Statement::Select(s) => match self.select(system, &s, None) {
                Ok(t) => self.print(system, t, &s, b"result", out),
                Err(p) => Err(p),
            },
            Statement::View(v) => return self.view(system, &v),
            Statement::Update(u) => self.update(system, &u, out),
            Statement::Delete(d) => self.delete(system, &d, out),
            Statement::Insert(i) => self.insert(system, &i, out),
        };
        self.indexes.clear(system);
        let rolled = self.facts.rollback(system, mark);
        match result {
            Ok(()) => rolled,
            Err(p) => Err(p),
        }
    }

    fn relation(&mut self, system: &mut System, name: &Word, at: u32) -> Result<usize, Problem> {
        match self.facts.table(name.get()) {
            Some(t) => Ok(t),
            None => {
                let node = get(system, &mut self.nodes, at)?;
                Err(unknown(b"relation", name.get(), &node))
            }
        }
    }

    pub fn plan(&mut self, system: &mut System, s: &Select) -> Result<Plan, Problem> {
        let from = self.relation(system, &s.from, s.from_at)?;
        let mut plan = Plan {
            tables: [0; JOINS + 1],
            count: 1,
            maps: [[0; WIDTH]; JOINS + 1],
            keys: [[false; WIDTH]; JOINS + 1],
            schema: self.facts.tables[from],
        };
        plan.tables[0] = from;
        let mut i = 0;
        while i < plan.schema.count {
            plan.maps[0][i] = i as u8;
            i += 1;
        }
        let mut j = 0;
        while j < s.join_count {
            let t = self.relation(system, &s.joins[j], s.join_ats[j])?;
            let table = self.facts.tables[t];
            let k = j + 1;
            plan.tables[k] = t;
            let mut c = 0;
            while c < table.count {
                let name = table.columns[c].name();
                match plan.schema.find(name) {
                    Some(at) => {
                        plan.maps[k][c] = at as u8;
                        plan.keys[k][c] = true;
                    }
                    None => {
                        if !plan.schema.add(name, table.columns[c].kind) {
                            let node = get(system, &mut self.nodes, s.join_ats[j])?;
                            return Err(bad(&node, &[b"the join has more than 32 columns"]));
                        }
                        plan.maps[k][c] = (plan.schema.count - 1) as u8;
                    }
                }
                c += 1;
            }
            plan.count += 1;
            j += 1;
        }
        Ok(plan)
    }

    fn column(
        &mut self,
        system: &mut System,
        plan: &Plan,
        name: &Word,
        at: u32,
    ) -> Result<usize, Problem> {
        match plan.schema.find(name.get()) {
            Some(c) => Ok(c),
            None => {
                let node = get(system, &mut self.nodes, at)?;
                Err(unknown(b"column", name.get(), &node))
            }
        }
    }

    pub fn select(
        &mut self,
        system: &mut System,
        s: &Select,
        into: Option<usize>,
    ) -> Result<usize, Problem> {
        let plan = self.plan(system, s)?;
        let mut projection = Projection {
            columns: [0; OUTPUTS],
            groups: [0; GROUPS],
        };
        let mut result = Table::new(match Word::new(b"result") {
            Some(w) => w,
            None => Word::empty(),
        });
        let mut i = 0;
        while i < s.output_count {
            let o = s.outputs[i];
            let c = self.column(system, &plan, &o.name, o.at)?;
            projection.columns[i] = c;
            let kind = plan.schema.columns[c].kind;
            let mut name = [0u8; 40];
            let mut n = 0;
            let kind = match o.aggregate {
                Some(a) => {
                    let an = a.name();
                    name[..an.len()].copy_from_slice(an);
                    name[an.len()] = b'-';
                    n = an.len() + 1;
                    if a == Aggregate::Count {
                        Kind::U64
                    } else {
                        kind
                    }
                }
                None => kind,
            };
            let on = o.name.get();
            let take = if n + on.len() > 32 { 32 - n } else { on.len() };
            name[n..n + take].copy_from_slice(&on[..take]);
            n += take;
            if !result.add(&name[..n], kind) && into.is_none() {
                let node = get(system, &mut self.nodes, o.at)?;
                return Err(bad(&node, &[b"a column is selected twice"]));
            }
            i += 1;
        }
        i = 0;
        while i < s.group_count {
            projection.groups[i] = self.column(system, &plan, &s.groups[i], s.group_ats[i])?;
            i += 1;
        }
        let grouping = s.aggregates() || s.group_count > 0;
        if grouping {
            i = 0;
            while i < s.output_count {
                if s.outputs[i].aggregate.is_none()
                    && !contains(&projection.groups[..s.group_count], projection.columns[i])
                {
                    let node = get(system, &mut self.nodes, s.outputs[i].at)?;
                    return Err(bad(
                        &node,
                        &[b"with aggregates, a plain column must be in :group-by"],
                    ));
                }
                i += 1;
            }
        }
        if let Some(o) = s.order
            && result.find(o.name.get()).is_none()
        {
            let node = get(system, &mut self.nodes, o.at)?;
            return Err(unknown(b"result column", o.name.get(), &node));
        }
        let target = match into {
            Some(t) => t,
            None => self.facts.create(result)?,
        };
        if !grouping {
            let mut row = [0u64; WIDTH];
            return match self.scan(
                system,
                &plan,
                s,
                &projection,
                Mode::Rows(target),
                0,
                &mut row,
            ) {
                Ok(()) => Ok(target),
                Err(p) => Err(p),
            };
        }
        let mut groups = Table::new(match Word::new(b" groups") {
            Some(w) => w,
            None => Word::empty(),
        });
        i = 0;
        while i < s.group_count {
            let mut name = [b'g', b'0' + (i as u8), 0];
            name[2] = b' ';
            groups.add(&name, Kind::U64);
            i += 1;
        }
        i = 0;
        while i < s.output_count {
            let name = [b'o', b'0' + (i as u8 / 10), b'0' + (i as u8 % 10)];
            groups.add(&name, result.columns[i].kind);
            i += 1;
        }
        groups.keys = s.group_count;
        if s.group_count == 0 {
            groups = Table::new(groups.name);
            groups.add(b"g", Kind::U64);
            i = 0;
            while i < s.output_count {
                let name = [b'o', b'0' + (i as u8 / 10), b'0' + (i as u8 % 10)];
                groups.add(&name, result.columns[i].kind);
                i += 1;
            }
            groups.keys = 1;
        }
        let g = self.facts.create(groups)?;
        let mut row = [0u64; WIDTH];
        self.scan(system, &plan, s, &projection, Mode::Groups(g), 0, &mut row)?;
        let keys = self.facts.tables[g].keys;
        let mut at = self.facts.tables[g].first;
        if at == NONE && s.group_count == 0 {
            let mut values = [0u64; WIDTH];
            let mut all = true;
            i = 0;
            while i < s.output_count {
                let a = s.outputs[i].aggregate;
                if a != Some(Aggregate::Count) && a != Some(Aggregate::Sum) {
                    all = false;
                }
                values[i] = 0;
                i += 1;
            }
            if all {
                self.facts
                    .insert(system, target, &values[..s.output_count])?;
            }
        }
        while at != NONE {
            let r = self.facts.row(system, at)?;
            self.facts
                .insert(system, target, &r.values[keys..keys + s.output_count])?;
            at = r.next;
        }
        Ok(target)
    }

    #[allow(clippy::too_many_arguments)]
    fn scan(
        &mut self,
        system: &mut System,
        plan: &Plan,
        s: &Select,
        projection: &Projection,
        mode: Mode,
        depth: usize,
        row: &mut [u64; WIDTH],
    ) -> Result<(), Problem> {
        if depth == plan.count {
            return self.emit(system, plan, s, projection, mode, row);
        }
        let t = plan.tables[depth];
        let count = self.facts.tables[t].count;
        let mut at = self.facts.tables[t].first;
        let width = prefix(&plan.keys[depth], count);
        let mut slot = None;
        let mut link = NONE;
        if self.indexed && depth > 0 && (width >= 2 || (width >= 1 && width == count)) {
            slot = self.indexes.get(system, &mut self.facts, t, width)?;
            if let Some(sl) = slot {
                let mut values = [0u64; WIDTH];
                let mut c = 0;
                while c < width {
                    values[c] = row[plan.maps[depth][c] as usize];
                    c += 1;
                }
                link = match self.indexes.index(sl) {
                    Some(x) => x.start(system, &values[..width])?,
                    None => NONE,
                };
            }
        }
        loop {
            if let Some(sl) = slot {
                if link == NONE {
                    break;
                }
                let (r, next) = match self.indexes.index(sl) {
                    Some(x) => x.next(system, link)?,
                    None => (NONE, NONE),
                };
                at = r;
                link = next;
            }
            if at == NONE {
                break;
            }
            let r = self.facts.row(system, at)?;
            self.rows_read += 1;
            let mut ok = true;
            let mut c = 0;
            while c < count {
                let j = plan.maps[depth][c] as usize;
                if plan.keys[depth][c] {
                    if row[j] != r.values[c] {
                        ok = false;
                        break;
                    }
                } else {
                    row[j] = r.values[c];
                }
                c += 1;
            }
            if ok {
                self.scan(system, plan, s, projection, mode, depth + 1, row)?;
            }
            at = r.next;
        }
        Ok(())
    }

    fn emit(
        &mut self,
        system: &mut System,
        plan: &Plan,
        s: &Select,
        projection: &Projection,
        mode: Mode,
        row: &[u64; WIDTH],
    ) -> Result<(), Problem> {
        self.captures = Captures::new();
        if s.condition != NO_NODE && !self.holds(system, plan, row, s.condition)? {
            return Ok(());
        }
        let mut values = [0u64; WIDTH];
        match mode {
            Mode::Rows(t) => {
                let mut i = 0;
                while i < s.output_count {
                    values[i] = row[projection.columns[i]];
                    i += 1;
                }
                self.facts.insert(system, t, &values[..s.output_count])?;
                Ok(())
            }
            Mode::Groups(g) => self.group(system, plan, s, projection, g, row),
            Mode::Affected(t) => {
                let n = plan.schema.count;
                self.facts.insert(system, t, &row[..n])?;
                Ok(())
            }
            Mode::Update(u) => self.edit_update(system, plan, &u, row),
            Mode::Delete => self.edit_delete(system, plan, row),
        }
    }

    fn group(
        &mut self,
        system: &mut System,
        plan: &Plan,
        s: &Select,
        projection: &Projection,
        g: usize,
        row: &[u64; WIDTH],
    ) -> Result<(), Problem> {
        let keys = self.facts.tables[g].keys;
        let mut values = [0u64; WIDTH];
        let mut i = 0;
        if s.group_count == 0 {
            values[0] = 0;
        } else {
            while i < s.group_count {
                values[i] = row[projection.groups[i]];
                i += 1;
            }
        }
        i = 0;
        while i < s.output_count {
            values[keys + i] = match s.outputs[i].aggregate {
                Some(Aggregate::Count) => 1,
                _ => row[projection.columns[i]],
            };
            i += 1;
        }
        let width = keys + s.output_count;
        let (at, new) = self.facts.insert(system, g, &values[..width])?;
        if new {
            return Ok(());
        }
        let old = self.facts.row(system, at)?;
        i = 0;
        while i < s.output_count {
            let k = keys + i;
            let kind = plan.schema.columns[projection.columns[i]].kind;
            values[k] = match s.outputs[i].aggregate {
                Some(Aggregate::Count) => old.values[k] + 1,
                Some(Aggregate::Sum) => old.values[k].wrapping_add(values[k]),
                Some(Aggregate::Min) | Some(Aggregate::Max) => {
                    let order = self.facts.compare(
                        system,
                        Value::of(kind, values[k]),
                        Value::of(kind, old.values[k]),
                    )?;
                    let order = match order {
                        Some(o) => o,
                        None => 0,
                    };
                    let take = if s.outputs[i].aggregate == Some(Aggregate::Min) {
                        order < 0
                    } else {
                        order > 0
                    };
                    if take { values[k] } else { old.values[k] }
                }
                None => old.values[k],
            };
            i += 1;
        }
        self.facts.update(system, at, &values[..width])
    }

    pub fn holds(
        &mut self,
        system: &mut System,
        plan: &Plan,
        row: &[u64; WIDTH],
        index: u32,
    ) -> Result<bool, Problem> {
        let node = get(system, &mut self.nodes, index)?;
        let head = get(system, &mut self.nodes, node.first)?;
        let w = match word(system, &mut self.nodes, &head)? {
            Some(w) => w,
            None => return Err(bad(&head, &[b"a condition"])),
        };
        let condition = match Condition::parse(w.get()) {
            Some(c) => c,
            None => return Err(bad(&head, &[b"a condition"])),
        };
        match condition {
            Condition::And | Condition::Or => {
                let and = condition == Condition::And;
                let mut at = head.next;
                while at != NO_NODE {
                    let b = self.holds(system, plan, row, at)?;
                    if and && !b {
                        return Ok(false);
                    }
                    if !and && b {
                        return Ok(true);
                    }
                    at = get(system, &mut self.nodes, at)?.next;
                }
                Ok(and)
            }
            Condition::Not => Ok(!self.holds(system, plan, row, head.next)?),
            Condition::Compare(c) => {
                let a = self.value(system, plan, row, head.next)?;
                let an = get(system, &mut self.nodes, head.next)?;
                let b = self.value(system, plan, row, an.next)?;
                match self.facts.compare(system, a, b)? {
                    Some(order) => Ok(c.holds(order)),
                    None => Ok(c == crate::compare::Compare::Ne),
                }
            }
            Condition::Contains => {
                let a = self.value(system, plan, row, head.next)?;
                let an = get(system, &mut self.nodes, head.next)?;
                let b = self.value(system, plan, row, an.next)?;
                if !a.textual() || !b.textual() {
                    return Ok(false);
                }
                let mut x = [0u8; TEXT];
                let mut y = [0u8; TEXT];
                let n = self.facts.text(system, a.bits(), &mut x)?;
                let m = self.facts.text(system, b.bits(), &mut y)?;
                let n = if n > TEXT { TEXT } else { n };
                let m = if m > TEXT { TEXT } else { m };
                Ok(find(&x[..n], &y[..m]))
            }
            Condition::Match => self.matches(system, plan, row, head.next),
        }
    }

    fn matches(
        &mut self,
        system: &mut System,
        plan: &Plan,
        row: &[u64; WIDTH],
        column: u32,
    ) -> Result<bool, Problem> {
        let c = get(system, &mut self.nodes, column)?;
        let name = match word(system, &mut self.nodes, &c)? {
            Some(w) => w,
            None => return Err(bad(&c, &[b"a column name"])),
        };
        if name.get() != b"form" {
            return Err(Problem::new(
                b"Q002",
                &[
                    b"match tests the virtual column `form` of `node`, not `",
                    name.get(),
                    b"`",
                ],
            )
            .at(c.start.offset, c.length));
        }
        let (unit, id) = match (plan.schema.find(b"unit"), plan.schema.find(b"id")) {
            (Some(u), Some(i)) => (row[u] as usize, row[i]),
            _ => {
                return Err(Problem::new(
                    b"Q002",
                    &[b"`form` needs the `node` relation (its unit and id)"],
                )
                .at(c.start.offset, c.length));
            }
        };
        let pattern = match quoted(system, &mut self.nodes, c.next)? {
            Some(p) => p,
            None => return Err(bad(&c, &[b"a quoted pattern"])),
        };
        let span =
            match self.sources.span(system, unit, id)? {
                Some(s) => s,
                None => return Err(Problem::new(
                    b"Q002",
                    &[b"`form` is known only for LISP sources given to cap-query with --source"],
                )
                .at(c.start.offset, c.length)),
            };
        let p = get(system, &mut self.nodes, pattern)?;
        let v = variable(system, &mut self.nodes, &p)?;
        if span.synthetic {
            return Ok(v != 0);
        }
        if p.kind == Datum::List && v == 0 {
            if span.kind != Datum::List {
                return Ok(false);
            }
            if p.first != NO_NODE
                && let Some(h) = plan.schema.find(b"head")
            {
                let first = get(system, &mut self.nodes, p.first)?;
                if variable(system, &mut self.nodes, &first)? == 0
                    && first.kind == Datum::Symbol
                    && first.quote == cap_common::lisp::quote::Quote::None
                    && let Some(fw) = word(system, &mut self.nodes, &first)?
                {
                    let mut text = [0u8; 64];
                    let n = self.facts.text(system, row[h], &mut text)?;
                    if n > 64 || &text[..n] != fw.get() {
                        return Ok(false);
                    }
                }
            }
        } else if v == 0 && p.kind != span.kind {
            return Ok(false);
        }
        self.matcher.read(system, &self.sources, unit, span.start)?;
        self.captures.unit = unit;
        let mut captures = self.captures;
        let found = self
            .matcher
            .matches(system, &mut self.nodes, pattern, 0, &mut captures)?;
        self.captures = captures;
        Ok(found)
    }

    fn value(
        &mut self,
        system: &mut System,
        plan: &Plan,
        row: &[u64; WIDTH],
        index: u32,
    ) -> Result<Value, Problem> {
        let node = get(system, &mut self.nodes, index)?;
        match node.kind {
            Datum::Symbol => {
                let mut text = [0u8; 256];
                let n = match self.nodes.text(system, &node, &mut text) {
                    Ok(n) => n,
                    Err(e) => return Err(Problem::lisp(e)),
                };
                let n = if n > 256 { 256 } else { n };
                if n > 1 && text[0] == b'?' {
                    let i = match self.captures.find(&text[..n]) {
                        Some(i) => i,
                        None => {
                            return Err(bad(
                                &node,
                                &[b"`", &text[..n], b"` is not captured by an earlier match"],
                            ));
                        }
                    };
                    let (start, length) = (self.captures.starts[i], self.captures.lengths[i]);
                    let length = if length > TEXT as u64 {
                        TEXT as u64
                    } else {
                        length
                    };
                    let mut bytes = [0u8; TEXT];
                    let got = self.matcher.bytes(
                        system,
                        &self.sources,
                        self.captures.unit,
                        start,
                        &mut bytes[..length as usize],
                    )?;
                    let number = self.facts.intern(system, &bytes[..got])?;
                    return Ok(Value {
                        class: Class::Text,
                        number: number as i128,
                    });
                }
                if let Some(c) = plan.schema.find(&text[..n]) {
                    return Ok(Value::of(plan.schema.columns[c].kind, row[c]));
                }
                let number = self.facts.intern(system, &text[..n])?;
                Ok(Value {
                    class: Class::Symbol,
                    number: number as i128,
                })
            }
            Datum::Text => {
                let mut text = [0u8; TEXT];
                let n = match self.nodes.text(system, &node, &mut text) {
                    Ok(n) => n,
                    Err(e) => return Err(Problem::lisp(e)),
                };
                let n = if n > TEXT { TEXT } else { n };
                let number = self.facts.intern(system, &text[..n])?;
                Ok(Value {
                    class: Class::Text,
                    number: number as i128,
                })
            }
            Datum::Integer | Datum::Character => Ok(Value {
                class: Class::Integer,
                number: if node.negative {
                    -(node.value as i128)
                } else {
                    node.value as i128
                },
            }),
            Datum::Boolean => Ok(Value {
                class: Class::Bool,
                number: node.value as i128,
            }),
            _ => Err(bad(&node, &[b"a column, literal or ?capture"])),
        }
    }

    fn view(&mut self, system: &mut System, v: &View) -> Result<(), Problem> {
        let node = get(system, &mut self.nodes, v.at)?;
        if self.facts.table(v.name.get()).is_some() {
            return Err(bad(&node, &[b"`", v.name.get(), b"` is already defined"]));
        }
        let first = Reader::select(system, &mut self.nodes, v.selects[0])?;
        let plan = self.plan(system, &first)?;
        let mut table = Table::new(v.name);
        let mut i = 0;
        while i < v.count {
            let o = first.outputs[i];
            let c = self.column(system, &plan, &o.name, o.at)?;
            if !table.add(v.columns[i].get(), plan.schema.columns[c].kind) {
                return Err(bad(&node, &[b"a view column is named twice"]));
            }
            i += 1;
        }
        let t = self.facts.create(table)?;
        loop {
            let before = self.facts.tables[t].rows;
            let mut k = 0;
            while k < v.select_count {
                let s = Reader::select(system, &mut self.nodes, v.selects[k])?;
                self.select(system, &s, Some(t))?;
                k += 1;
            }
            if self.facts.tables[t].rows == before {
                break;
            }
        }
        Ok(())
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

    fn update(&mut self, system: &mut System, u: &Update, out: &mut Output) -> Result<(), Problem> {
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

    fn delete(&mut self, system: &mut System, d: &Delete, out: &mut Output) -> Result<(), Problem> {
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

    fn edited(
        &mut self,
        system: &mut System,
        plan: &Plan,
        row: &[u64; WIDTH],
    ) -> Result<(usize, crate::sources::Span), Problem> {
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

    fn edit_update(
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

    fn edit_delete(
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

    fn insert(&mut self, system: &mut System, i: &Insert, out: &mut Output) -> Result<(), Problem> {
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
        span: crate::sources::Span,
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

    fn print(
        &mut self,
        system: &mut System,
        t: usize,
        s: &Select,
        name: &[u8],
        out: &mut Output,
    ) -> Result<(), Problem> {
        let table = self.facts.tables[t];
        let mut line = [0u8; 4096];
        let mut n = put(&mut line, 0, b"(relation ");
        n = put(&mut line, n, name);
        n = put(&mut line, n, b" [");
        let mut c = 0;
        while c < table.count {
            if c > 0 {
                n = put(&mut line, n, b", ");
            }
            n = put(&mut line, n, table.columns[c].name());
            n = put(&mut line, n, b" ");
            n = put(&mut line, n, table.columns[c].kind.name());
            c += 1;
        }
        n = put(&mut line, n, b"])\n(facts ");
        n = put(&mut line, n, name);
        write(system, out, &line[..n])?;
        let mut items = match Store::new(system, self.facts.directory(), 8, 2) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let result = self.print_rows(system, t, s, out, &mut items);
        items.finish(system);
        result?;
        write(system, out, b")\n")
    }

    fn print_rows(
        &mut self,
        system: &mut System,
        t: usize,
        s: &Select,
        out: &mut Output,
        items: &mut Store,
    ) -> Result<(), Problem> {
        let table = self.facts.tables[t];
        let mut at = table.first;
        while at != NONE {
            let mut b = [0u8; 8];
            let mut k = 0;
            while k < 8 {
                b[k] = (at >> (8 * k)) as u8;
                k += 1;
            }
            if let Err(e) = items.add(system, &b) {
                return Err(window(e));
            }
            at = self.facts.row(system, at)?.next;
        }
        if let Some(o) = s.order
            && let Some(c) = table.find(o.name.get())
        {
            let mut directory = [0u8; 1024];
            let dn = self.facts.directory().len();
            directory[..dn].copy_from_slice(self.facts.directory());
            let by = By::Row {
                column: c,
                kind: table.columns[c].kind,
                descending: o.descending,
            };
            sort(system, &mut self.facts, by, items, &directory[..dn])?;
        }
        let limit = match s.limit {
            Some(l) => l,
            None => u64::MAX,
        };
        let mut i = 0;
        while i < items.length() && i < limit {
            let mut b = [0u8; 8];
            if let Err(e) = items.get(system, i, &mut b) {
                return Err(window(e));
            }
            let mut index = 0u64;
            let mut k = 0;
            while k < 8 {
                index |= (b[k] as u64) << (8 * k);
                k += 1;
            }
            let r = self.facts.row(system, index)?;
            write(system, out, b"\n  [")?;
            let mut c = 0;
            while c < table.count {
                if c > 0 {
                    write(system, out, b" ")?;
                }
                self.print_value(
                    system,
                    Value::of(table.columns[c].kind, r.values[c]),
                    table.columns[c].kind,
                    out,
                )?;
                c += 1;
            }
            write(system, out, b"]")?;
            i += 1;
        }
        Ok(())
    }

    fn print_value(
        &mut self,
        system: &mut System,
        v: Value,
        kind: Kind,
        out: &mut Output,
    ) -> Result<(), Problem> {
        match v.class {
            Class::Bool => write(system, out, if v.number != 0 { b"true" } else { b"false" }),
            Class::Integer => {
                let mut digits = [0u8; 48];
                let mut n = 0;
                let negative = kind == Kind::I64 && v.number < 0;
                let mut x: u128 = if negative {
                    (-v.number) as u128
                } else {
                    v.number as u128
                };
                if x == 0 {
                    digits[0] = b'0';
                    n = 1;
                }
                while x > 0 {
                    digits[n] = b'0' + (x % 10) as u8;
                    x /= 10;
                    n += 1;
                }
                if negative {
                    write(system, out, b"-")?;
                }
                while n > 0 {
                    n -= 1;
                    write(system, out, &digits[n..n + 1])?;
                }
                Ok(())
            }
            Class::Symbol | Class::Text => {
                let length = self.facts.text(system, v.bits(), &mut self.scratch)?;
                let length = if length > TEXT { TEXT } else { length };
                if v.class == Class::Symbol {
                    let mut copy = [0u8; 256];
                    let l = if length > 256 { 256 } else { length };
                    copy[..l].copy_from_slice(&self.scratch[..l]);
                    return write(system, out, &copy[..l]);
                }
                write(system, out, b"\"")?;
                let mut i = 0;
                while i < length {
                    let b = self.scratch[i];
                    if b == b'"' || b == b'\\' {
                        write(system, out, &[b'\\', b])?;
                    } else if b == b'\n' {
                        write(system, out, b"\\n")?;
                    } else if b == b'\t' {
                        write(system, out, b"\\t")?;
                    } else if b < 0x20 || b == 0x7f {
                        let hex = b"0123456789abcdef";
                        write(
                            system,
                            out,
                            &[
                                b'\\',
                                b'x',
                                hex[(b >> 4) as usize],
                                hex[(b & 15) as usize],
                                b';',
                            ],
                        )?;
                    } else {
                        write(system, out, &[b])?;
                    }
                    i += 1;
                }
                write(system, out, b"\"")
            }
        }
    }
}

fn contains(list: &[usize], x: usize) -> bool {
    let mut i = 0;
    while i < list.len() {
        if list[i] == x {
            return true;
        }
        i += 1;
    }
    false
}

fn find(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn put(out: &mut [u8], at: usize, bytes: &[u8]) -> usize {
    let mut n = at;
    let mut i = 0;
    while i < bytes.len() && n < out.len() {
        out[n] = bytes[i];
        n += 1;
        i += 1;
    }
    n
}

fn write(system: &mut System, out: &mut Output, bytes: &[u8]) -> Result<(), Problem> {
    match out.write(system, bytes) {
        Ok(()) => Ok(()),
        Err(e) => Err(window(e)),
    }
}
