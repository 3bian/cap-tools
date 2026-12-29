// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::system::system::System;

use crate::aggregate::Aggregate;
use crate::facts::{NONE, WIDTH};
use crate::index::prefix;
use crate::pattern::Captures;
use crate::problem::Problem;
use crate::select::Select;
use crate::value::Value;

use super::plan::Plan;
use super::{Mode, Projection, Query};

impl Query {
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

    #[allow(clippy::too_many_arguments)]
    pub(super) fn scan(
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
}
