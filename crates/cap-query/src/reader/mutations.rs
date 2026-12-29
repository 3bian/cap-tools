// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind as Datum;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::shape;
use cap_common::system::system::System;

use crate::delete::Delete;
use crate::facts::WIDTH;
use crate::insert::{DATA, Insert};
use crate::pattern::quoted;
use crate::place::Place;
use crate::problem::{Problem, get};
use crate::update::{SETS, Update};
use crate::view::{SELECTS, View};
use crate::word::Word;

use super::{Reader, bad, option, options, symbol, unexpected, word};

impl Reader {
    pub(super) fn parse_delete(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Delete, Problem> {
        let node = get(system, nodes, index)?;
        let head = get(system, nodes, node.first)?;
        let map = options(
            system,
            nodes,
            head.next,
            &node,
            b"(delete {:from relation, :where cond})",
            &[b":from", b":where"],
        )?;
        let m = get(system, nodes, map)?;
        if m.next != NO_NODE {
            let extra = get(system, nodes, m.next)?;
            return Err(unexpected(system, nodes, &extra, b"the end of the delete"));
        }
        let from = option(system, nodes, map, b":from")?;
        if from == NO_NODE {
            return Err(bad(&m, &[b"a delete needs :from"]));
        }
        let (relation, r_node) = symbol(system, nodes, from, &m, b"a relation name")?;
        Reader::writable(&relation, &r_node)?;
        let w = option(system, nodes, map, b":where")?;
        if w == NO_NODE {
            return Err(bad(&m, &[b"a delete needs :where"]));
        }
        Reader::cond(system, nodes, w)?;
        Ok(Delete {
            relation,
            condition: w,
            at: index,
        })
    }

    pub(super) fn parse_insert(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Insert, Problem> {
        let node = get(system, nodes, index)?;
        let head = get(system, nodes, node.first)?;
        let map = options(
            system,
            nodes,
            head.next,
            &node,
            b"(insert {:into relation, :after id} 'datum ...)",
            &[b":into", b":before", b":after", b":first-in", b":last-in"],
        )?;
        let m = get(system, nodes, map)?;
        let into = option(system, nodes, map, b":into")?;
        if into == NO_NODE {
            return Err(bad(&m, &[b"an insert needs :into"]));
        }
        let (relation, r_node) = symbol(system, nodes, into, &m, b"a relation name")?;
        Reader::writable(&relation, &r_node)?;
        let mut place = None;
        let mut target_at = NO_NODE;
        let names: [&[u8]; 4] = [b":before", b":after", b":first-in", b":last-in"];
        let mut k = 0;
        while k < names.len() {
            let t = option(system, nodes, map, names[k])?;
            if t != NO_NODE {
                if place.is_some() {
                    return Err(bad(
                        &m,
                        &[b"an insert takes one of :before, :after, :first-in or :last-in"],
                    ));
                }
                place = Place::parse(names[k]);
                target_at = t;
            }
            k += 1;
        }
        let place = match place {
            Some(p) => p,
            None => {
                return Err(bad(
                    &m,
                    &[b"an insert needs :before, :after, :first-in or :last-in"],
                ));
            }
        };
        let target = get(system, nodes, target_at)?;
        if target.kind != Datum::Integer || target.negative || target.value > u64::MAX as u128 {
            return Err(unexpected(system, nodes, &target, b"a node id"));
        }
        let mut i = Insert {
            relation,
            place,
            target: target.value as u64,
            target_at,
            data: [NO_NODE; DATA],
            count: 0,
            at: index,
        };
        let mut at = m.next;
        if at == NO_NODE {
            return Err(bad(&node, &[b"insert needs at least one quoted datum"]));
        }
        while at != NO_NODE {
            let d = get(system, nodes, at)?;
            let inner = match quoted(system, nodes, at)? {
                Some(inner) => inner,
                None => return Err(unexpected(system, nodes, &d, b"a quoted datum")),
            };
            if i.count == DATA {
                return Err(bad(&d, &[b"too many data (16)"]));
            }
            i.data[i.count] = inner;
            i.count += 1;
            at = d.next;
        }
        Ok(i)
    }

    pub(super) fn parse_update(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Update, Problem> {
        let node = get(system, nodes, index)?;
        let head = get(system, nodes, node.first)?;
        let (relation, r_node) = symbol(system, nodes, head.next, &node, b"a relation name")?;
        Reader::writable(&relation, &r_node)?;
        let map = options(
            system,
            nodes,
            r_node.next,
            &node,
            b"(update relation {:set {column value}, :where cond})",
            &[b":set", b":where"],
        )?;
        let m = get(system, nodes, map)?;
        if m.next != NO_NODE {
            let extra = get(system, nodes, m.next)?;
            return Err(unexpected(system, nodes, &extra, b"the end of the update"));
        }
        let mut u = Update {
            relation,
            columns: [Word::empty(); SETS],
            column_ats: [NO_NODE; SETS],
            values: [NO_NODE; SETS],
            count: 0,
            condition: NO_NODE,
            at: index,
        };
        let set = option(system, nodes, map, b":set")?;
        if set == NO_NODE {
            return Err(bad(&m, &[b"an update needs :set {column value}"]));
        }
        let pairs = get(system, nodes, set)?;
        if !shape::is_map(&pairs) || pairs.first == NO_NODE {
            return Err(unexpected(
                system,
                nodes,
                &pairs,
                b"a map {column value ...}",
            ));
        }
        match shape::fault(system, nodes, set) {
            Ok(Some(f)) => {
                let n = get(system, nodes, f)?;
                return Err(bad(&n, &[b"a column that is repeated or has no value"]));
            }
            Ok(None) => {}
            Err(e) => return Err(Problem::lisp(e)),
        }
        let mut at = pairs.first;
        while at != NO_NODE {
            let (c, c_node) = symbol(system, nodes, at, &pairs, b"a column name")?;
            if u.count == SETS {
                return Err(bad(&c_node, &[b"too many columns to set (4)"]));
            }
            let v = get(system, nodes, c_node.next)?;
            if v.quote == cap_common::lisp::quote::Quote::None {
                Reader::value(system, nodes, c_node.next, &pairs)?;
            }
            u.columns[u.count] = c;
            u.column_ats[u.count] = at;
            u.values[u.count] = c_node.next;
            u.count += 1;
            at = v.next;
        }
        let w = option(system, nodes, map, b":where")?;
        if w == NO_NODE {
            return Err(bad(&m, &[b"an update needs :where"]));
        }
        Reader::cond(system, nodes, w)?;
        u.condition = w;
        Ok(u)
    }

    pub(super) fn parse_view(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<View, Problem> {
        let node = get(system, nodes, index)?;
        let head = get(system, nodes, node.first)?;
        let (name, n_node) = symbol(system, nodes, head.next, &node, b"a view name")?;
        let mut v = View {
            name,
            columns: [Word::empty(); WIDTH],
            count: 0,
            selects: [NO_NODE; SELECTS],
            select_count: 0,
            at: index,
        };
        if n_node.next == NO_NODE {
            return Err(bad(&node, &[b"missing the view's column list"]));
        }
        let list = get(system, nodes, n_node.next)?;
        if !shape::is_vector(&list) {
            return Err(unexpected(system, nodes, &list, b"a column vector"));
        }
        let mut at = list.first;
        while at != NO_NODE {
            let (c, c_node) = symbol(system, nodes, at, &list, b"a column name")?;
            if v.count == WIDTH {
                return Err(bad(&c_node, &[b"too many columns"]));
            }
            v.columns[v.count] = c;
            v.count += 1;
            at = c_node.next;
        }
        at = list.next;
        if at == NO_NODE {
            return Err(bad(&node, &[b"a view needs at least one select"]));
        }
        while at != NO_NODE {
            let s = get(system, nodes, at)?;
            let first = if s.kind == Datum::List && s.first != NO_NODE {
                let f = get(system, nodes, s.first)?;
                word(system, nodes, &f)?
            } else {
                None
            };
            let is_select = match first {
                Some(w) => w.get() == b"select",
                None => false,
            };
            if !is_select {
                return Err(unexpected(system, nodes, &s, b"a select"));
            }
            let parsed = Reader::select(system, nodes, at)?;
            if parsed.output_count != v.count || parsed.aggregates() || parsed.group_count > 0 {
                return Err(bad(&s, &[b"each select of a view gives one value per view column, without aggregates"]));
            }
            if v.select_count == SELECTS {
                return Err(bad(&s, &[b"too many selects (16)"]));
            }
            v.selects[v.select_count] = at;
            v.select_count += 1;
            at = s.next;
        }
        Ok(v)
    }

    fn writable(relation: &Word, node: &Node) -> Result<(), Problem> {
        if relation.get() != b"node" {
            return Err(Problem::new(
                b"Q003",
                &[b"`", relation.get(), b"` is read-only: only the `node` relation of LISP sources can be edited; rebuild to refresh other facts"],
            )
            .at(node.start.offset, node.length));
        }
        Ok(())
    }
}
