// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod infer;
pub mod outcome;

use cap_common::facts::column::Column;
use cap_common::facts::kind::Kind as FactKind;
use cap_common::facts::relation::Relation;
use cap_common::facts::writer::Writer;
use cap_common::lisp::kind::Kind as LispKind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::span::Span;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::error::Error;
use crate::error::window;
use crate::gate::Region;
use crate::leasing::Edits;
use crate::options::Options;
pub use crate::pass::infer::Infer;
pub use crate::pass::outcome::Outcome;
use crate::retrofit::WildnessPass;
use crate::safety::Enforcement;
use crate::safety::Safety;
use crate::source::child;
use crate::source::get;
use crate::source::head;
use crate::source::is_map;
use crate::source::is_vector;
use crate::source::next;
use crate::text::Name;
use crate::text::Text;
use crate::verdict::Verdict;

const BLOCKS: [&[u8]; 15] = [
    b"begin",
    b"let",
    b"if",
    b"if-some",
    b"when",
    b"while",
    b"loop",
    b"for",
    b"cond",
    b"switch",
    b"case",
    b"case-range",
    b"default",
    b"try",
    b"match",
];

const CONTRACT_KEYS: [&[u8]; 12] = [
    b":reads",
    b":writes",
    b":retains",
    b":frees",
    b":returns",
    b":result-size",
    b":zero-terminated",
    b":nullable",
    b":allocates",
    b":acquires",
    b":releases",
    b":destructor",
];

const INITIAL_FIXES: usize = 256;

const INITIAL_LOCS: usize = 256;

const LOC_FILE: usize = 1024;

const PAGES: u32 = 64;

#[derive(Clone, Copy)]
struct Wrap {
    node: u32,
    start: u64,
    stop: u64,
    temporal: bool,
    spatial: bool,
    finding: usize,
}

fn close(system: &mut System, options: &Options, file: File) {
    if options.source.is_none() {
        system.close(file);
    }
}

fn copy(
    system: &mut System,
    nodes: &mut Nodes,
    out: &mut Output,
    from: u64,
    to: u64,
) -> Result<(), Error> {
    let mut at = from;
    let mut buffer = [0u8; 512];
    while at < to {
        let want = if to - at < 512 {
            (to - at) as usize
        } else {
            512
        };
        let n = match nodes.source.copy(system, at, &mut buffer[..want]) {
            Ok(n) => n,
            Err(e) => return Err(window(e)),
        };
        if n == 0 {
            break;
        }
        put(system, out, &buffer[..n])?;
        at += n as u64;
    }
    Ok(())
}

fn copy_in(
    system: &mut System,
    nodes: &mut Nodes,
    out: &mut Output,
    from: u64,
    to: u64,
    insert: &Option<(u64, Text)>,
    edits: &Edits,
) -> Result<(), Error> {
    let mut at = from;
    let mut k = 0;
    while k < edits.count {
        let e = match edits.get(k) {
            Some(e) => e,
            None => break,
        };
        k += 1;
        if e.start < at || e.start >= to {
            continue;
        }
        copy_inserting(system, nodes, out, at, e.start, insert)?;
        put(system, out, &e.text[..e.length])?;
        at = e.stop;
    }
    copy_inserting(system, nodes, out, at, to, insert)
}

fn copy_inserting(
    system: &mut System,
    nodes: &mut Nodes,
    out: &mut Output,
    from: u64,
    to: u64,
    insert: &Option<(u64, Text)>,
) -> Result<(), Error> {
    if let Some((at, text)) = insert
        && *at >= from
        && *at < to
    {
        copy(system, nodes, out, from, *at)?;
        put(system, out, text.get())?;
        return copy(system, nodes, out, *at, to);
    }
    copy(system, nodes, out, from, to)
}

fn ensure_concurrency_relation(w: &mut Writer) {
    if w.relations.find(b"concurrency_issue").is_some() {
        return;
    }
    if let Some(mut r) = Relation::new(b"concurrency_issue") {
        if let Some(c) = Column::new(b"unit", FactKind::U64) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"node", FactKind::U64) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"function", FactKind::Str) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"kind", FactKind::Sym) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"subject", FactKind::Str) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"other", FactKind::Str) {
            r.add(c);
        }
        r.key(b"unit");
        r.key(b"node");
        r.key(b"kind");
        r.key(b"subject");
        w.relations.add(r);
    }
}

fn ensure_enforced_by_relation(w: &mut Writer) {
    if w.relations.find(b"enforced_by").is_some() {
        return;
    }
    if let Some(mut r) = Relation::new(b"enforced_by") {
        if let Some(c) = Column::new(b"unit", FactKind::U64) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"node", FactKind::U64) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"function", FactKind::Str) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"kind", FactKind::Sym) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"enforced_by", FactKind::Sym) {
            r.add(c);
        }
        r.key(b"unit");
        r.key(b"node");
        r.key(b"kind");
        w.relations.add(r);
    }
}

fn ensure_top_unlock_root_relation(w: &mut Writer) {
    if w.relations.find(b"top_unlock_root").is_none()
        && let Some(mut r) = Relation::new(b"top_unlock_root")
    {
        if let Some(c) = Column::new(b"unit", FactKind::U64) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"node", FactKind::U64) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"function", FactKind::Str) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"root", FactKind::Str) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"impact", FactKind::U64) {
            r.add(c);
        }
        r.key(b"unit");
        r.key(b"node");
        w.relations.add(r);
    }
    if w.relations.find(b"pointer_kind").is_none()
        && let Some(mut r) = Relation::new(b"pointer_kind")
    {
        if let Some(c) = Column::new(b"unit", FactKind::U64) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"node", FactKind::U64) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"function", FactKind::Str) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"var", FactKind::Str) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"kind", FactKind::Sym) {
            r.add(c);
        }
        r.key(b"unit");
        r.key(b"node");
        r.key(b"var");
        w.relations.add(r);
    }
}

fn facts(r: Result<(), cap_common::facts::error::Error>) -> Result<(), Error> {
    match r {
        Ok(()) => Ok(()),
        Err(e) => Err(Error::Facts(e)),
    }
}

fn put(system: &mut System, out: &mut Output, bytes: &[u8]) -> Result<(), Error> {
    match out.write(system, bytes) {
        Ok(()) => Ok(()),
        Err(e) => Err(window(e)),
    }
}

fn row(
    system: &mut System,
    w: &mut Writer,
    relation: &[u8],
    unit: u64,
    node: u64,
    name: &Name,
) -> Result<(), Error> {
    facts(w.row(system, relation))?;
    facts(w.u64(unit))?;
    facts(w.u64(node))?;
    facts(w.str(name.get()))
}

fn statement(
    system: &mut System,
    nodes: &mut Nodes,
    first: u32,
    span: &Span,
) -> Result<u32, Error> {
    let lo = span.start.offset;
    let hi = span.start.offset + span.length;
    let mut found = NO_NODE;
    let mut last = first;
    let mut k = first;
    while k != NO_NODE {
        let n = get(system, nodes, k)?;
        if n.start.offset <= lo && hi <= n.start.offset + n.length {
            found = k;
        }
        last = k;
        k = next(system, nodes, k)?;
    }
    if found == NO_NODE {
        return Ok(last);
    }
    loop {
        let h = match head(system, nodes, found)? {
            Some(h) => h,
            None => return Ok(found),
        };
        let mut block = false;
        let mut b = 0;
        while b < BLOCKS.len() {
            if h.get() == BLOCKS[b] {
                block = true;
            }
            b += 1;
        }
        if !block {
            return Ok(found);
        }
        let mut inner = NO_NODE;
        let mut c = child(system, nodes, found, 1)?;
        while c != NO_NODE {
            let n = get(system, nodes, c)?;
            let is_call_or_form = head(system, nodes, c)?.is_some()
                || (n.kind == LispKind::List
                    && n.first != NO_NODE
                    && !is_map(system, nodes, c)?
                    && !is_vector(system, nodes, c)?);
            if is_call_or_form && n.start.offset <= lo && hi <= n.start.offset + n.length {
                inner = c;
            }
            c = next(system, nodes, c)?;
        }
        if inner == NO_NODE {
            return Ok(found);
        }
        found = inner;
    }
}

fn write_concurrency_fact(
    system: &mut System,
    w: &mut Writer,
    unit: u64,
    node: u64,
    function: &Name,
    iss: &crate::concurrency::ConcurrencyIssue,
) -> Result<(), Error> {
    ensure_concurrency_relation(w);
    row(system, w, b"concurrency_issue", unit, node, function)?;
    facts(w.sym(iss.kind.name()))?;
    facts(w.str(iss.subject.get()))?;
    facts(w.str(iss.other.get()))?;
    facts(w.end(system))?;
    Ok(())
}

fn write_facts(
    system: &mut System,
    w: &mut Writer,
    unit: u64,
    node_base: u64,
    r: &Region,
    enforcement: &Enforcement,
) -> Result<(), Error> {
    let node = node_base + r.node;
    let kinds = [Safety::Temporal, Safety::Spatial, Safety::Raii];
    let mut i = 0;
    while i < 3 {
        let k = kinds[i];
        let v = r.verdict(k);
        row(system, w, b"verdict", unit, node, &r.name)?;
        facts(w.sym(k.name()))?;
        facts(w.sym(v.name()))?;
        facts(w.sym(match r.reason(k) {
            Some(reason) => reason.name(),
            None => b"none",
        }))?;
        facts(w.end(system))?;
        if v == Verdict::Unproven || v == Verdict::Capability || v == Verdict::SoftCapability {
            ensure_enforced_by_relation(w);
            row(system, w, b"enforced_by", unit, node, &r.name)?;
            facts(w.sym(k.name()))?;
            facts(w.sym(enforcement.of(k).name()))?;
            facts(w.end(system))?;
        }
        let wrapped = match k {
            Safety::Temporal => r.wrap_temporal,
            Safety::Spatial => r.wrap_spatial,
            Safety::Raii => r.wrap_raii,
        };
        if wrapped {
            row(system, w, b"unsafe_region", unit, node, &r.name)?;
            facts(w.sym(k.name()))?;
            facts(w.end(system))?;
        }
        i += 1;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_wildness_facts(
    system: &mut System,
    w: &mut Writer,
    unit: u64,
    node: u64,
    function: &Name,
    wild: &WildnessPass,
    root_name: &Name,
    impact: u64,
) -> Result<(), Error> {
    ensure_top_unlock_root_relation(w);
    row(system, w, b"top_unlock_root", unit, node, function)?;
    facts(w.str(root_name.get()))?;
    facts(w.u64(impact))?;
    facts(w.end(system))?;
    let mut i = 0;
    while i < wild.count {
        row(system, w, b"pointer_kind", unit, node, function)?;
        facts(w.str(wild.names[i].get()))?;
        facts(w.sym(wild.graph.pointer_kind(i).name()))?;
        facts(w.end(system))?;
        i += 1;
    }
    Ok(())
}
