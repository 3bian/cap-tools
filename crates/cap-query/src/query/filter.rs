// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind as Datum;
use cap_common::lisp::node::NO_NODE;
use cap_common::system::system::System;

use crate::condition::Condition;
use crate::facts::{TEXT, WIDTH};
use crate::pattern::{quoted, variable};
use crate::problem::{Problem, get};
use crate::reader::{bad, word};
use crate::value::{Class, Value};

use super::Query;
use super::plan::Plan;

impl Query {
    pub(super) fn eval_holds(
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
                    let b = self.eval_holds(system, plan, row, at)?;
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
            Condition::Not => Ok(!self.eval_holds(system, plan, row, head.next)?),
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
