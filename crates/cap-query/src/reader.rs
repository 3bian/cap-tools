// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind as Datum;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::shape;
use cap_common::system::system::System;

use crate::aggregate::Aggregate;
use crate::condition::Condition;
use crate::delete::Delete;
use crate::facts::WIDTH;
use crate::insert::{DATA, Insert};
use crate::pattern::{quoted, variable};
use crate::place::Place;
use crate::problem::{Problem, get};
use crate::select::{GROUPS, JOINS, OUTPUTS, Order, Output, Select};
use crate::statement::Statement;
use crate::update::{SETS, Update};
use crate::view::{SELECTS, View};
use crate::word::Word;

pub struct Reader {}

pub fn bad(node: &Node, parts: &[&[u8]]) -> Problem {
    Problem::new(b"Q001", parts).at(node.start.offset, node.length)
}

pub fn word(system: &mut System, nodes: &mut Nodes, node: &Node) -> Result<Option<Word>, Problem> {
    if node.kind != Datum::Symbol || node.synthetic || node.text_length > 32 {
        return Ok(None);
    }
    let mut text = [0u8; 32];
    match nodes.text(system, node, &mut text) {
        Ok(n) => Ok(Word::new(&text[..n])),
        Err(e) => Err(Problem::lisp(e)),
    }
}

fn spelling(system: &mut System, nodes: &mut Nodes, node: &Node, out: &mut [u8; 32]) -> usize {
    if node.kind == Datum::List {
        out[..6].copy_from_slice(b"a list");
        return 6;
    }
    match nodes.text(system, node, out) {
        Ok(n) => {
            if n > 32 {
                32
            } else {
                n
            }
        }
        Err(_) => 0,
    }
}

fn unexpected(system: &mut System, nodes: &mut Nodes, node: &Node, expected: &[u8]) -> Problem {
    let mut s = [0u8; 32];
    let n = spelling(system, nodes, node, &mut s);
    bad(node, &[b"unexpected `", &s[..n], b"`; expected ", expected])
}

fn symbol(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    parent: &Node,
    expected: &[u8],
) -> Result<(Word, Node), Problem> {
    if index == NO_NODE {
        return Err(bad(parent, &[b"missing ", expected]));
    }
    let node = get(system, nodes, index)?;
    match word(system, nodes, &node)? {
        Some(w) => Ok((w, node)),
        None => Err(unexpected(system, nodes, &node, expected)),
    }
}

fn options(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    parent: &Node,
    shape_text: &[u8],
    allowed: &[&[u8]],
) -> Result<u32, Problem> {
    if index == NO_NODE {
        return Err(bad(parent, &[b"missing the options map: ", shape_text]));
    }
    let m = get(system, nodes, index)?;
    if !shape::is_map(&m) {
        return Err(bad(&m, &[b"the statement is now ", shape_text]));
    }
    match shape::fault(system, nodes, index) {
        Ok(Some(f)) => {
            let n = get(system, nodes, f)?;
            return Err(bad(
                &n,
                &[b"a key that is repeated, not a symbol, or has no value"],
            ));
        }
        Ok(None) => {}
        Err(e) => return Err(Problem::lisp(e)),
    }
    let mut at = m.first;
    while at != NO_NODE {
        let k = get(system, nodes, at)?;
        let w = match word(system, nodes, &k)? {
            Some(w) => w,
            None => return Err(unexpected(system, nodes, &k, b"an option key")),
        };
        let mut ok = false;
        let mut i = 0;
        while i < allowed.len() {
            if w.get() == allowed[i] {
                ok = true;
            }
            i += 1;
        }
        if !ok {
            let mut list = [0u8; 128];
            let mut n = 0;
            let mut i = 0;
            while i < allowed.len() {
                if i > 0 {
                    list[n..n + 2].copy_from_slice(b", ");
                    n += 2;
                }
                list[n..n + allowed[i].len()].copy_from_slice(allowed[i]);
                n += allowed[i].len();
                i += 1;
            }
            return Err(unexpected(system, nodes, &k, &list[..n]));
        }
        at = get(system, nodes, k.next)?.next;
    }
    Ok(index)
}

fn option(system: &mut System, nodes: &mut Nodes, map: u32, key: &[u8]) -> Result<u32, Problem> {
    match shape::get(system, nodes, map, key) {
        Ok(Some(v)) => Ok(v),
        Ok(None) => Ok(NO_NODE),
        Err(e) => Err(Problem::lisp(e)),
    }
}

const SELECT_SHAPE: &[u8] =
    b"(select [columns] {:from relation, :join relations, :where cond, :group-by [columns], :order-by order, :limit n})";

impl Reader {
    pub fn statement(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Statement, Problem> {
        let node = get(system, nodes, index)?;
        if node.kind != Datum::List || node.first == NO_NODE {
            return Err(bad(
                &node,
                &[b"a statement is a list: select, insert, update, delete or view"],
            ));
        }
        let (head, head_node) = symbol(
            system,
            nodes,
            node.first,
            &node,
            b"select, insert, update, delete or view",
        )?;
        match head.get() {
            b"select" => Ok(Statement::Select(Reader::select(system, nodes, index)?)),
            b"insert" => Ok(Statement::Insert(Reader::insert(system, nodes, index)?)),
            b"update" => Ok(Statement::Update(Reader::update(system, nodes, index)?)),
            b"delete" => Ok(Statement::Delete(Reader::delete(system, nodes, index)?)),
            b"view" => Ok(Statement::View(Reader::view(system, nodes, index)?)),
            _ => Err(unexpected(
                system,
                nodes,
                &head_node,
                b"select, insert, update, delete or view",
            )),
        }
    }

    pub fn columns(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        parent: &Node,
        select: &mut Select,
    ) -> Result<(), Problem> {
        if index == NO_NODE {
            return Err(bad(parent, &[b"missing the column list"]));
        }
        let list = get(system, nodes, index)?;
        if !shape::is_vector(&list) || list.quote != cap_common::lisp::quote::Quote::None {
            return Err(unexpected(
                system,
                nodes,
                &list,
                b"a column vector [a b (count c)]",
            ));
        }
        let mut at = list.first;
        while at != NO_NODE {
            let c = get(system, nodes, at)?;
            if select.output_count == OUTPUTS {
                return Err(bad(&c, &[b"too many columns (16)"]));
            }
            let output = if c.kind == Datum::List {
                Reader::aggregate(system, nodes, at)?
            } else {
                match word(system, nodes, &c)? {
                    Some(w) => Output {
                        name: w,
                        aggregate: None,
                        at,
                    },
                    None => return Err(unexpected(system, nodes, &c, b"a column name")),
                }
            };
            select.outputs[select.output_count] = output;
            select.output_count += 1;
            at = c.next;
        }
        Ok(())
    }

    pub fn aggregate(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Output, Problem> {
        let node = get(system, nodes, index)?;
        if node.children != 2 {
            return Err(bad(&node, &[b"an aggregate is (count|sum|min|max column)"]));
        }
        let (a, a_node) = symbol(system, nodes, node.first, &node, b"count, sum, min or max")?;
        let aggregate = match Aggregate::parse(a.get()) {
            Some(x) => x,
            None => {
                return Err(unexpected(
                    system,
                    nodes,
                    &a_node,
                    b"count, sum, min or max",
                ));
            }
        };
        let (c, _) = symbol(system, nodes, a_node.next, &node, b"a column name")?;
        Ok(Output {
            name: c,
            aggregate: Some(aggregate),
            at: index,
        })
    }

    pub fn select(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Select, Problem> {
        let node = get(system, nodes, index)?;
        let mut s = Select::new(index);
        let head = get(system, nodes, node.first)?;
        if head.next != NO_NODE {
            let c = get(system, nodes, head.next)?;
            if !shape::is_vector(&c) {
                return Err(bad(&c, &[b"the statement is now ", SELECT_SHAPE]));
            }
        }
        Reader::columns(system, nodes, head.next, &node, &mut s)?;
        let columns = get(system, nodes, head.next)?;
        let map = options(
            system,
            nodes,
            columns.next,
            &node,
            SELECT_SHAPE,
            &[
                b":from",
                b":join",
                b":where",
                b":group-by",
                b":order-by",
                b":limit",
            ],
        )?;
        let m = get(system, nodes, map)?;
        if m.next != NO_NODE {
            let extra = get(system, nodes, m.next)?;
            return Err(unexpected(system, nodes, &extra, b"the end of the select"));
        }
        let from = option(system, nodes, map, b":from")?;
        if from == NO_NODE {
            return Err(bad(&m, &[b"a select needs :from"]));
        }
        let (relation, _) = symbol(system, nodes, from, &m, b"a relation name")?;
        s.from = relation;
        s.from_at = from;
        let join = option(system, nodes, map, b":join")?;
        if join != NO_NODE {
            let j = get(system, nodes, join)?;
            let (mut at, one) = if shape::is_vector(&j) {
                (j.first, false)
            } else {
                (join, true)
            };
            while at != NO_NODE {
                let (r, r_node) = symbol(system, nodes, at, &j, b"a relation name")?;
                if s.join_count == JOINS {
                    return Err(bad(&r_node, &[b"too many joins (8)"]));
                }
                s.joins[s.join_count] = r;
                s.join_ats[s.join_count] = at;
                s.join_count += 1;
                at = if one { NO_NODE } else { r_node.next };
            }
        }
        let w = option(system, nodes, map, b":where")?;
        if w != NO_NODE {
            Reader::cond(system, nodes, w)?;
            s.condition = w;
        }
        let g = option(system, nodes, map, b":group-by")?;
        if g != NO_NODE {
            let v = get(system, nodes, g)?;
            if !shape::is_vector(&v) {
                return Err(unexpected(system, nodes, &v, b"a column vector"));
            }
            let mut c = v.first;
            while c != NO_NODE {
                let (w, cn) = symbol(system, nodes, c, &v, b"a column name")?;
                if s.group_count == GROUPS {
                    return Err(bad(&cn, &[b"too many :group-by columns (8)"]));
                }
                s.groups[s.group_count] = w;
                s.group_ats[s.group_count] = c;
                s.group_count += 1;
                c = cn.next;
            }
        }
        let o = option(system, nodes, map, b":order-by")?;
        if o != NO_NODE {
            s.order = Some(Reader::order(system, nodes, o)?);
        }
        let l = option(system, nodes, map, b":limit")?;
        if l != NO_NODE {
            let v = get(system, nodes, l)?;
            if v.kind != Datum::Integer || v.negative || v.value > u64::MAX as u128 {
                return Err(unexpected(system, nodes, &v, b"a count of rows"));
            }
            s.limit = Some(v.value as u64);
        }
        Ok(s)
    }

    pub fn order(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Order, Problem> {
        let node = get(system, nodes, index)?;
        let expected: &[u8] = b"a column, [column :asc] or [column :desc]";
        if node.kind == Datum::List {
            if !shape::is_vector(&node) || node.children != 2 {
                return Err(bad(&node, &[b"an order is ", expected]));
            }
            let (c, c_node) = symbol(system, nodes, node.first, &node, b"a column name")?;
            let (d, d_node) = symbol(system, nodes, c_node.next, &node, b":asc or :desc")?;
            let descending = match d.get() {
                b":asc" => false,
                b":desc" => true,
                _ => return Err(unexpected(system, nodes, &d_node, b":asc or :desc")),
            };
            return Ok(Order {
                name: c,
                descending,
                at: index,
            });
        }
        match word(system, nodes, &node)? {
            Some(c) => Ok(Order {
                name: c,
                descending: false,
                at: index,
            }),
            None => Err(unexpected(system, nodes, &node, expected)),
        }
    }

    fn value(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        parent: &Node,
    ) -> Result<(), Problem> {
        if index == NO_NODE {
            return Err(bad(parent, &[b"missing a value"]));
        }
        let node = get(system, nodes, index)?;
        if node.quote != cap_common::lisp::quote::Quote::None
            || node.kind == Datum::List
            || node.kind == Datum::Bytes
            || node.kind == Datum::Decimal
        {
            return Err(unexpected(
                system,
                nodes,
                &node,
                b"a column, literal or ?capture",
            ));
        }
        Ok(())
    }

    pub fn cond(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<(), Problem> {
        let node = get(system, nodes, index)?;
        if node.kind != Datum::List
            || node.first == NO_NODE
            || node.quote != cap_common::lisp::quote::Quote::None
        {
            return Err(unexpected(system, nodes, &node, b"a condition"));
        }
        let expected: &[u8] = b"eq, ne, lt, le, gt, ge, and, or, not, match or contains";
        let (w, w_node) = symbol(system, nodes, node.first, &node, expected)?;
        let condition = match Condition::parse(w.get()) {
            Some(c) => c,
            None => return Err(unexpected(system, nodes, &w_node, expected)),
        };
        match condition {
            Condition::Compare(_) | Condition::Contains => {
                if node.children != 3 {
                    return Err(bad(&node, &[w.get(), b" takes two values"]));
                }
                Reader::value(system, nodes, w_node.next, &node)?;
                let a = get(system, nodes, w_node.next)?;
                Reader::value(system, nodes, a.next, &node)
            }
            Condition::And | Condition::Or => {
                let mut at = w_node.next;
                while at != NO_NODE {
                    Reader::cond(system, nodes, at)?;
                    at = get(system, nodes, at)?.next;
                }
                Ok(())
            }
            Condition::Not => {
                if node.children != 2 {
                    return Err(bad(&node, &[b"not takes one condition"]));
                }
                Reader::cond(system, nodes, w_node.next)
            }
            Condition::Match => {
                if node.children != 3 {
                    return Err(bad(&node, &[b"match takes a column and a quoted pattern"]));
                }
                symbol(system, nodes, w_node.next, &node, b"a column name")?;
                let c = get(system, nodes, w_node.next)?;
                let p = get(system, nodes, c.next)?;
                match quoted(system, nodes, c.next)? {
                    Some(inner) => {
                        Reader::captures(system, nodes, inner, &mut [Word::empty(); 16], &mut 0)
                    }
                    None => Err(unexpected(system, nodes, &p, b"a quoted pattern")),
                }
            }
        }
    }

    fn captures(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        seen: &mut [Word; 16],
        count: &mut usize,
    ) -> Result<(), Problem> {
        let node = get(system, nodes, index)?;
        if variable(system, nodes, &node)? == 1 {
            let w = match word(system, nodes, &node)? {
                Some(w) => w,
                None => return Err(bad(&node, &[b"capture name too long"])),
            };
            let mut i = 0;
            while i < *count {
                if seen[i] == w {
                    return Err(bad(
                        &node,
                        &[b"a pattern may capture `", w.get(), b"` only once"],
                    ));
                }
                i += 1;
            }
            if *count == 16 {
                return Err(bad(&node, &[b"too many captures (16)"]));
            }
            seen[*count] = w;
            *count += 1;
        }
        let mut at = node.first;
        while at != NO_NODE {
            Reader::captures(system, nodes, at, seen, count)?;
            at = get(system, nodes, at)?.next;
        }
        Ok(())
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

    pub fn update(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Update, Problem> {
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

    pub fn delete(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Delete, Problem> {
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

    pub fn insert(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Insert, Problem> {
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

    pub fn view(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<View, Problem> {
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
}
