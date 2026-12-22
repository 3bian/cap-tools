// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::export::place::Types;
use crate::facts::origin::Origin;
use crate::facts::role::Role;
use crate::facts::source::Source;
use crate::facts::writer::Writer;
use crate::language::Language;
use crate::lisp::error::Error;
use crate::lisp::nodes::Nodes;
use crate::system::system::System;

#[derive(Clone, Copy)]
pub struct Lowering {
    pub head: &'static [u8],
    pub from: Language,
    pub to: &'static [u8],
}

pub use crate::export::lowerings::LOWERINGS;

pub static SHL_MASK: Lowering = Lowering {
    head: b"shl.mask",
    from: Language::Rust,
    to: b"shl.trap",
};

pub fn lowering(head: &[u8], target: Language) -> Option<Lowering> {
    match find(head) {
        Some(l) if l.from != target => Some(l),
        _ => None,
    }
}

pub fn find(head: &[u8]) -> Option<Lowering> {
    if head == SHL_MASK.head {
        return Some(SHL_MASK);
    }
    let mut i = 0;
    while i < LOWERINGS.len() {
        if LOWERINGS[i].head == head {
            return Some(LOWERINGS[i]);
        }
        i += 1;
    }
    None
}

pub fn shift_mask(
    system: &mut System,
    nodes: &mut Nodes,
    types: &Types,
    x: u32,
    address: u32,
) -> Result<Option<u32>, Error> {
    let bits = crate::export::place::integer_bits(system, nodes, types, x, address)?;
    Ok(if bits == 0 { None } else { Some(bits - 1) })
}

pub fn restores(l: Lowering, to: &[u8], mask: u128, bits: u32) -> bool {
    l.to == to && bits > 0 && mask == bits as u128 - 1
}

pub fn word(language: Language) -> &'static [u8] {
    match language {
        Language::C => b"c",
        Language::Cpp => b"cpp",
        Language::Rust => b"rust",
        _ => b"",
    }
}

pub fn language(w: &[u8]) -> Option<Language> {
    match w {
        b"c" => Some(Language::C),
        b"cpp" => Some(Language::Cpp),
        b"rust" => Some(Language::Rust),
        _ => None,
    }
}

pub const NOTE: &[u8] = b"cap:origin";

pub const NOTE_LENGTH: usize = 128;

pub fn note(target: Language, from: Language, head: &[u8], out: &mut [u8; NOTE_LENGTH]) -> usize {
    match target {
        Language::C | Language::Cpp | Language::Rust => {
            join(&[b"/* ", NOTE, b" ", word(from), b" ", head, b" */"], out)
        }
        _ => 0,
    }
}

pub fn origin_meta(from: Language, head: &[u8], out: &mut [u8; NOTE_LENGTH]) -> usize {
    meta(from, head, [b""; 5], out)
}

pub fn origin_meta_at(
    from: Language,
    head: &[u8],
    start: u64,
    end: u64,
    out: &mut [u8; NOTE_LENGTH],
) -> usize {
    let mut s = [0u8; 20];
    let sl = crate::text::number::decimal(start, &mut s);
    let mut e = [0u8; 20];
    let el = crate::text::number::decimal(end, &mut e);
    meta(
        from,
        head,
        [b", :at [", &s[..sl], b" ", &e[..el], b"]"],
        out,
    )
}

fn meta(from: Language, head: &[u8], more: [&[u8]; 5], out: &mut [u8; NOTE_LENGTH]) -> usize {
    join(
        &[
            b"^{:origin {:from :",
            word(from),
            b", :form ",
            head,
            more[0],
            more[1],
            more[2],
            more[3],
            more[4],
            b"}} ",
        ],
        out,
    )
}

fn join(parts: &[&[u8]], out: &mut [u8]) -> usize {
    let mut n = 0;
    let mut p = 0;
    while p < parts.len() {
        let part = parts[p];
        if n + part.len() > out.len() {
            return 0;
        }
        out[n..n + part.len()].copy_from_slice(part);
        n += part.len();
        p += 1;
    }
    n
}

#[derive(Clone, Copy)]
pub struct At {
    pub node: Option<u64>,
    pub file: u64,
    pub start: u64,
    pub end: u64,
}

pub fn input_fact(
    system: &mut System,
    facts: &mut Writer,
    path: &[u8],
    unit: u64,
    stage: u64,
) -> Result<u64, crate::facts::error::Error> {
    let mut read = (0, 0);
    if let Some(r) = crate::text::hash::of_file(system, path) {
        read = r;
    }
    let id = crate::facts::stage::file(unit, stage);
    facts.next_origin = crate::facts::stage::base(stage);
    facts.file(system, id, path, read.0, read.1)?;
    Ok(id)
}

pub fn fact(
    system: &mut System,
    facts: &mut Writer,
    unit: u64,
    from: Language,
    head: &[u8],
    at: At,
) -> Result<u64, crate::facts::error::Error> {
    let rule = Origin::new(0, Source::Synthetic, 0, 0, 0, 0);
    let parent = facts.origin(system, unit, rule, NOTE)?;
    let mut name = [0u8; NOTE_LENGTH];
    let n = join(&[word(from), b" ", head], &mut name);
    let lowered = Origin::new(0, Source::Lowered, parent, at.file, at.start, at.end);
    let id = facts.origin(system, unit, lowered, &name[..n])?;
    if let Some(node) = at.node {
        facts.node_origin(system, unit, node, id, Role::Contributing)?;
    }
    Ok(id)
}

pub fn export_fact(
    system: &mut System,
    nodes: &mut Nodes,
    facts: &mut Writer,
    unit: u64,
    index: u32,
    from: Language,
    head: &[u8],
) -> Result<u64, crate::facts::error::Error> {
    let stage = crate::facts::stage::EXPORT;
    let file = crate::facts::stage::file(unit, stage);
    let base = crate::facts::stage::base(stage);
    let id = facts.named(system, nodes, unit, file, index, base)?;
    let n = match nodes.get(system, index) {
        Ok(n) => n,
        Err(e) => return Err(crate::facts::error::Error::Lisp(e)),
    };
    let at = At {
        node: Some(id),
        file,
        start: n.start.offset,
        end: n.start.offset + n.length,
    };
    fact(system, facts, unit, from, head, at)
}

pub fn read_note(comment: &[u8]) -> Option<(Language, &[u8])> {
    let t = crate::text::words::trim(comment);
    if !t.starts_with(NOTE) || t.len() <= NOTE.len() || t[NOTE.len()] != b' ' {
        return None;
    }
    let rest = crate::text::words::trim(&t[NOTE.len()..]);
    let mut space = 0;
    while space < rest.len() && rest[space] != b' ' {
        space += 1;
    }
    let from = language(&rest[..space])?;
    let head = crate::text::words::trim(&rest[space..]);
    if head.is_empty() {
        return None;
    }
    Some((from, head))
}
