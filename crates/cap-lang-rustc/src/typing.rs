// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::printer::Printer;
use crate::problem::{Problem, Report};
use crate::scope::Scope;
use crate::ty::{TYPE, Ty, Tys, UNKNOWN};
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::system::system::System;
use cap_common::text::words::one_of;
use cap_common::window::output::Output;

pub mod atomics;
mod bodies;
mod calls;
mod imports;
mod instances;
mod items;
pub mod macros;
mod nodes;
mod output;
mod reading;
mod rust2024;
mod std_methods;
mod top_level;
mod types;

pub const NAME: usize = 256;
const DEPTH: u32 = 512;

pub struct Typing {
    pub system: System,
    pub tys: Tys,
    pub scope: Scope,
    pub nodes: Nodes,
    pub out: Printer,
    pub report: Report,
    pub failed: bool,
    pub result: Ty,
    pub integer: Ty,
    pub temp: u32,
    pub dry: u32,
    pub gathering: u32,
    pub depth: u32,
    pub nest: u32,
    pub inline: u32,
    pub folder: [u8; 1024],
    pub folder_length: usize,
    pub file_name: [u8; 1024],
    pub file_name_length: usize,
    pub at: Position,
    pending: [u8; 1024],
    pending_length: usize,
    declared: [u8; 4096],
    declared_length: usize,
    pub interface: Option<Output>,
    pub facts: Option<cap_common::facts::writer::Writer>,
    pub address: u32,
    pub places: cap_common::export::place::Types,
    origin: Ty,
    own: bool,
    pub module: [u8; 256],
    pub module_length: usize,
    pub crate_length: usize,
    pub split_lo: [u8; NAME],
    pub begin_body: bool,
    pub split_hi: [u8; NAME],
    pub split_names: (usize, usize),
    pub split_array: u32,
    pub split_at: u32,
    imports: [u8; 65536],
    imports_length: usize,
    qualifying: [u8; 65536],
    qualifying_length: usize,
    through_foreign: bool,
    in_constant: bool,
    in_contract: bool,
    scanning: bool,
    pub mut_entries: [(u64, u64); 64],
    pub mut_count: usize,
    pub exporting: bool,
    pub generic_own: Text,
    pub generic_impl: Text,
    pub generic_impl_names: Text,
    pub generic_where: Text,
    pub generic_impl_where: Text,
    contract_paths: [u8; 131072],
    contract_paths_length: usize,
    refixing: bool,
    contract_pages: u32,
    pub(crate) here: [u8; NAME],
    pub(crate) here_length: usize,
    instance_of: Ty,
    pub in_mod: bool,
    has_child_files: bool,
    renames: [u8; 1024],
    renames_length: usize,
    globs: [u8; 1024],
    globs_length: usize,
    iface_hold: [u8; 65536],
    iface_hold_length: usize,
    pub(crate) loop_slot: [u8; NAME],
    pub(crate) loop_slot_len: usize,
    pub(crate) loop_slot_ty: Ty,
    local_types: [u8; 4096],
    local_types_length: usize,
    contract_index: u32,
    public_import: bool,
    bodies: [u8; instances::BODIES],
    bodies_length: usize,
    queue: [u8; instances::QUEUE],
    queue_length: usize,
    directory: [u8; 1024],
    directory_length: usize,
    unit: Ty,
}

#[derive(Clone, Copy)]
pub struct Text {
    pub bytes: [u8; TYPE],
    pub length: usize,
}

impl Text {
    pub fn new() -> Text {
        Text {
            bytes: [0; TYPE],
            length: 0,
        }
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

pub(crate) fn nodes_error(e: cap_common::lisp::error::Error) -> Problem {
    match e {
        cap_common::lisp::error::Error::Window(w) => crate::ty::window(w),
        _ => Problem::Unread,
    }
}

impl Typing {
    pub fn new(
        mut system: System,
        directory: &[u8],
        out: Printer,
        pages: u32,
    ) -> Result<Typing, (System, Printer, Problem)> {
        let mut tys = match Tys::new(&mut system, directory, pages) {
            Ok(t) => t,
            Err(p) => return Err((system, out, p)),
        };
        let scope = match Scope::new(&mut system, directory, pages) {
            Ok(s) => s,
            Err(p) => return Err((system, out, p)),
        };
        let nodes = match Nodes::new(&mut system, directory, pages) {
            Ok(n) => n,
            Err(_) => return Err((system, out, Problem::Unread)),
        };
        let mut kept = [0u8; 1024];
        let directory_length = directory.len().min(kept.len());
        kept[..directory_length].copy_from_slice(&directory[..directory_length]);
        let integer = match tys.intern(&mut system, b"{integer}") {
            Ok(t) => t,
            Err(p) => return Err((system, out, p)),
        };
        Ok(Typing {
            system,
            tys,
            scope,
            nodes,
            out,
            report: Report::new(),
            failed: false,
            result: UNKNOWN,
            integer,
            temp: 0,
            dry: 0,
            gathering: 0,
            depth: 0,
            nest: 0,
            inline: 0,
            folder: [0; 1024],
            folder_length: 0,
            file_name: [0; 1024],
            file_name_length: 0,
            at: Position::new(),
            pending: [0; 1024],
            pending_length: 0,
            declared: [0; 4096],
            declared_length: 0,
            interface: None,
            facts: None,
            address: 64,
            places: cap_common::export::place::Types::new(),
            imports: [0; 65536],
            imports_length: 0,
            split_lo: [0; NAME],
            begin_body: false,
            split_hi: [0; NAME],
            split_names: (0, 0),
            split_array: NO_NODE,
            split_at: NO_NODE,
            qualifying: [0; 65536],
            qualifying_length: 0,
            through_foreign: false,
            in_constant: false,
            in_contract: false,
            scanning: false,
            mut_entries: [(0, 0); 64],
            mut_count: 0,
            exporting: false,
            generic_own: Text::new(),
            generic_impl: Text::new(),
            generic_impl_names: Text::new(),
            generic_where: Text::new(),
            generic_impl_where: Text::new(),
            contract_paths: [0; 131072],
            contract_paths_length: 0,
            refixing: false,
            contract_pages: 0,
            here: [0; NAME],
            here_length: 0,
            instance_of: UNKNOWN,
            in_mod: false,
            has_child_files: false,
            renames: [0; 1024],
            renames_length: 0,
            globs: [0; 1024],
            globs_length: 0,
            iface_hold: [0; 65536],
            iface_hold_length: 0,
            loop_slot: [0; NAME],
            loop_slot_len: 0,
            loop_slot_ty: UNKNOWN,
            local_types: [0; 4096],
            local_types_length: 0,
            contract_index: 0,
            public_import: false,
            origin: UNKNOWN,
            own: false,
            module: [0; 256],
            module_length: 0,
            crate_length: 0,
            bodies: [0; instances::BODIES],
            bodies_length: 0,
            queue: [0; instances::QUEUE],
            queue_length: 0,
            directory: kept,
            directory_length,
            unit: UNKNOWN,
        })
    }
}

fn builtin(head: &[u8]) -> bool {
    integer_type(head)
        || one_of(
            head,
            &[
                b"bool", b"char32", b"f32", b"f64", b"slice", b"array", b"str", b"option",
                b"result", b"range", b"tuple", b"ptr", b"unit", b"pinned", b"own", b"shared",
                b"weak", b"cell", b"uninit", b"_",
            ],
        )
}

pub fn integer_type(name: &[u8]) -> bool {
    one_of(
        name,
        &[
            b"u8", b"u16", b"u32", b"u64", b"u128", b"usize", b"i8", b"i16", b"i32", b"i64",
            b"i128", b"isize",
        ],
    )
}

pub fn suffix(spelling: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < spelling.len() && (spelling[i].is_ascii_digit() || spelling[i] == b'-') {
        i += 1;
    }
    &spelling[i..]
}

pub fn last_dot(name: &[u8]) -> Option<usize> {
    let mut i = name.len();
    while i > 1 {
        i -= 1;
        if name[i] == b'.' {
            return Some(i);
        }
    }
    None
}

pub fn first_dot(name: &[u8]) -> Option<usize> {
    let mut i = 1;
    while i < name.len() {
        if name[i] == b'.' {
            return Some(i);
        }
        i += 1;
    }
    None
}

const LIBRARY: &[u8] = include_bytes!("../../../tables/lib/rust.lisp");

fn library_signature(name: &[u8]) -> Option<(&'static [u8], &'static [u8])> {
    let l = LIBRARY;
    let mut at = 0;
    while at + 6 + name.len() < l.len() {
        if (at == 0 || l[at - 1] == b'\n')
            && l[at..].starts_with(b"(defn ")
            && l[at + 6..].starts_with(name)
            && l[at + 6 + name.len()] == b' '
        {
            let mut i = at + 6 + name.len() + 1;
            if l[i] == b'{' {
                i = balanced(l, i)? + 1;
                while l[i] == b' ' {
                    i += 1;
                }
            }
            let ps = i;
            let pe = balanced(l, ps)? + 1;
            let mut rs = pe;
            while l[rs] == b' ' {
                rs += 1;
            }
            let re = if l[rs] == b'(' {
                balanced(l, rs)? + 1
            } else {
                let mut e = rs;
                while e < l.len() && l[e] != b' ' && l[e] != b'\n' && l[e] != b')' {
                    e += 1;
                }
                e
            };
            return Some((&l[ps..pe], &l[rs..re]));
        }
        at += 1;
    }
    None
}

fn balanced(l: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0;
    let mut i = open;
    while i < l.len() {
        match l[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

pub fn line_of(lines: &[u8], name: &[u8]) -> bool {
    let mut i = 0;
    while i < lines.len() {
        let mut end = i;
        while end < lines.len() && lines[end] != b'\n' {
            end += 1;
        }
        if lines[i..end] == *name {
            return true;
        }
        i = end + 1;
    }
    false
}
