// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Feature requirements, as written in `cond-expand`, `:requires` and table
//! rows: a feature name, `(and R...)`, `(or R...)`, `(not R)`, or
//! `(version MODULE OP "VERSION")`: a draft module enabled (by
//! `--allow-draft`) at a version that compares by OP (`=`, `!=`, `<`,
//! `<=`, `>`, `>=`) with VERSION. `(version MODULE "VERSION")` means `=`.
//! They are evaluated in place on the node table, so no tree is built.

use super::target::Target;
use crate::lisp::error::Error;
use crate::lisp::kind::Kind;
use crate::lisp::node::NO_NODE;
use crate::lisp::nodes::Nodes;
use crate::system::system::System;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Requirement {
    And,
    Feature,
    Not,
    Or,
    Version,
}

impl Requirement {
    /// Which form node `index` is; `None` if it is not a requirement.
    pub fn parse(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<Requirement>, Error> {
        let node = nodes.get(system, index)?;
        if node.kind == Kind::Symbol {
            return Ok(Some(Requirement::Feature));
        }
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(None);
        }
        let head = nodes.get(system, node.first)?;
        if head.kind != Kind::Symbol {
            return Ok(None);
        }
        if nodes.is(system, &head, b"and")? {
            return Ok(Some(Requirement::And));
        }
        if nodes.is(system, &head, b"or")? {
            return Ok(Some(Requirement::Or));
        }
        if nodes.is(system, &head, b"not")? && node.children == 2 {
            return Ok(Some(Requirement::Not));
        }
        if nodes.is(system, &head, b"version")? && (node.children == 3 || node.children == 4) {
            let module = nodes.get(system, head.next)?;
            let mut version = nodes.get(system, module.next)?;
            if node.children == 4 {
                if version.kind != Kind::Symbol
                    || Requirement::operator(system, nodes, &version)?.is_none()
                {
                    return Ok(None);
                }
                version = nodes.get(system, version.next)?;
            }
            if module.kind == Kind::Symbol && version.kind == Kind::Text {
                return Ok(Some(Requirement::Version));
            }
        }
        Ok(None)
    }

    fn operator(
        system: &mut System,
        nodes: &mut Nodes,
        node: &crate::lisp::node::Node,
    ) -> Result<Option<Operator>, Error> {
        let mut t = [0u8; 4];
        if node.kind != Kind::Symbol || node.text_length as usize > 2 {
            return Ok(None);
        }
        let n = nodes.text(system, node, &mut t)?;
        Ok(match &t[..n] {
            b"=" => Some(Operator::Equal),
            b"!=" => Some(Operator::NotEqual),
            b"<" => Some(Operator::Less),
            b"<=" => Some(Operator::LessEqual),
            b">" => Some(Operator::Greater),
            b">=" => Some(Operator::GreaterEqual),
            _ => None,
        })
    }

    /// Does requirement `index` hold for `target`? `Ok(None)` if it is not
    /// a well-formed requirement.
    pub fn holds(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        target: &Target,
    ) -> Result<Option<bool>, Error> {
        let kind = match Requirement::parse(system, nodes, index)? {
            Some(k) => k,
            None => return Ok(None),
        };
        let node = nodes.get(system, index)?;
        match kind {
            Requirement::Feature => {
                let mut name = [0u8; 64];
                let n = nodes.text(system, &node, &mut name)?;
                Ok(Some(n <= 64 && target.has(&name[..n])))
            }
            Requirement::Version => {
                let head = nodes.get(system, node.first)?;
                let module = nodes.get(system, head.next)?;
                let mut version = nodes.get(system, module.next)?;
                let mut op = Operator::Equal;
                if node.children == 4 {
                    op = match Requirement::operator(system, nodes, &version)? {
                        Some(o) => o,
                        None => return Ok(None),
                    };
                    version = nodes.get(system, version.next)?;
                }
                let mut m = [0u8; 32];
                let mut v = [0u8; 64];
                let mn = nodes.text(system, &module, &mut m)?;
                let vn = nodes.text(system, &version, &mut v)?;
                if mn > 32 || vn > 64 {
                    return Ok(Some(false));
                }
                // Not enabled at any version: false whatever the operator.
                let given = match target.allowed_version(&m[..mn]) {
                    Some(g) => g,
                    None => return Ok(Some(false)),
                };
                let c = compare_versions(given, &v[..vn]);
                Ok(Some(match op {
                    Operator::Equal => c == 0,
                    Operator::NotEqual => c != 0,
                    Operator::Less => c < 0,
                    Operator::LessEqual => c <= 0,
                    Operator::Greater => c > 0,
                    Operator::GreaterEqual => c >= 0,
                }))
            }
            Requirement::Not => {
                let head = nodes.get(system, node.first)?;
                match Requirement::holds(system, nodes, head.next, target)? {
                    Some(b) => Ok(Some(!b)),
                    None => Ok(None),
                }
            }
            Requirement::And | Requirement::Or => {
                let and = kind == Requirement::And;
                let head = nodes.get(system, node.first)?;
                let mut at = head.next;
                let mut result = and;
                while at != NO_NODE {
                    match Requirement::holds(system, nodes, at, target)? {
                        Some(b) => {
                            if and {
                                result = result && b;
                            } else {
                                result = result || b;
                            }
                        }
                        None => return Ok(None),
                    }
                    at = nodes.get(system, at)?.next;
                }
                Ok(Some(result))
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operator {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

/// Compares two versions part by part (split at `.`; a `-draft` suffix
/// ignored): parts that are both numbers by value, others by their bytes,
/// and a version that runs out first is the smaller. -1, 0 or 1.
pub fn compare_versions(a: &[u8], b: &[u8]) -> i32 {
    let a = strip_draft(a);
    let b = strip_draft(b);
    let mut i = 0;
    let mut j = 0;
    loop {
        if i >= a.len() && j >= b.len() {
            return 0;
        }
        if i >= a.len() {
            return -1;
        }
        if j >= b.len() {
            return 1;
        }
        let mut ie = i;
        while ie < a.len() && a[ie] != b'.' {
            ie += 1;
        }
        let mut je = j;
        while je < b.len() && b[je] != b'.' {
            je += 1;
        }
        let c = compare_part(&a[i..ie], &b[j..je]);
        if c != 0 {
            return c;
        }
        i = ie + 1;
        j = je + 1;
    }
}

fn strip_draft(v: &[u8]) -> &[u8] {
    if v.len() > 6 && &v[v.len() - 6..] == b"-draft" {
        &v[..v.len() - 6]
    } else {
        v
    }
}

fn digits(p: &[u8]) -> bool {
    if p.is_empty() {
        return false;
    }
    let mut i = 0;
    while i < p.len() {
        if !p[i].is_ascii_digit() {
            return false;
        }
        i += 1;
    }
    true
}

fn compare_part(a: &[u8], b: &[u8]) -> i32 {
    if digits(a) && digits(b) {
        // By value: leading zeros dropped, then the longer is larger.
        let mut i = 0;
        while i + 1 < a.len() && a[i] == b'0' {
            i += 1;
        }
        let mut j = 0;
        while j + 1 < b.len() && b[j] == b'0' {
            j += 1;
        }
        let (a, b) = (&a[i..], &b[j..]);
        if a.len() != b.len() {
            return if a.len() > b.len() { 1 } else { -1 };
        }
        return compare_bytes(a, b);
    }
    compare_bytes(a, b)
}

fn compare_bytes(a: &[u8], b: &[u8]) -> i32 {
    let mut i = 0;
    while i < a.len() && i < b.len() {
        if a[i] != b[i] {
            return if a[i] > b[i] { 1 } else { -1 };
        }
        i += 1;
    }
    if a.len() == b.len() {
        0
    } else if a.len() > b.len() {
        1
    } else {
        -1
    }
}
