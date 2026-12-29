// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod plan;

mod execute;
mod filter;
mod mutate;
mod print;

use cap_common::facts::kind::Kind;
use cap_common::lisp::builtin::Builtin;
use cap_common::lisp::node::Node;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::aggregate::Aggregate;
use crate::editor::Editor;
use crate::facts::{Facts, NONE, TEXT, Table, WIDTH};
use crate::index::Indexes;
use crate::pattern::{Captures, Matcher};
use crate::problem::{Problem, get};
pub use crate::query::plan::Plan;
use crate::reader::{Reader, bad};
use crate::select::{GROUPS, JOINS, OUTPUTS, Select};
use crate::sources::Sources;
use crate::statement::Statement;
use crate::update::Update;
use crate::view::View;
use crate::word::Word;

pub const STATEMENT: usize = 65536;
const PAGES: u32 = 4;

#[derive(Clone, Copy)]
enum Mode {
    Rows(usize),
    Groups(usize),
    Affected(usize),
    Update(Update),
    Delete,
}

#[derive(Clone, Copy)]
struct Projection {
    columns: [usize; OUTPUTS],
    groups: [usize; GROUPS],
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

    pub fn finish(&mut self, system: &mut System) {
        self.indexes.clear(system);
        self.facts.finish(system);
        self.sources.finish(system);
        self.matcher.finish(system);
        self.editor.finish(system);
        self.nodes.finish(system);
    }

    pub fn holds(
        &mut self,
        system: &mut System,
        plan: &Plan,
        row: &[u64; WIDTH],
        index: u32,
    ) -> Result<bool, Problem> {
        self.eval_holds(system, plan, row, index)
    }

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

    fn relation(&mut self, system: &mut System, name: &Word, at: u32) -> Result<usize, Problem> {
        match self.facts.table(name.get()) {
            Some(t) => Ok(t),
            None => {
                let node = get(system, &mut self.nodes, at)?;
                Err(unknown(b"relation", name.get(), &node))
            }
        }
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

fn unknown(what: &[u8], name: &[u8], node: &Node) -> Problem {
    Problem::new(b"Q002", &[b"unknown ", what, b" `", name, b"`"])
        .at(node.start.offset, node.length)
}
