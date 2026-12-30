// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod atomics;
pub mod export;
pub mod macros;
pub mod place;
pub mod text;

mod bodies;
mod calls;
mod imports;
mod instances;
mod items;
mod match_bind;
mod match_infer;
mod match_lower;
mod nodes;
mod output;
mod reading;
mod rust2024;
mod std_methods;
mod top_level;
mod types;

use cap_common::facts::writer::Writer;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::words::one_of;
use cap_common::window::output::Output;

use crate::printer::Printer;
use crate::problem::Problem;
use crate::report::Report;
use crate::scope::Scope;
use crate::typing::text::Text;
use crate::tys::{Ty, Tys, UNKNOWN};

pub const NAME: usize = 256;

const DEPTH: u32 = 512;
const LIBRARY: &[u8] = include_bytes!("../../../tables/lib/rust.lisp");

pub struct Typing {
    system: System,
    tys: Tys,
    scope: Scope,
    nodes: Nodes,
    out: Printer,
    report: Report,
    failed: bool,
    result: Ty,
    integer: Ty,
    temp: u32,
    dry: u32,
    gathering: u32,
    depth: u32,
    nest: u32,
    inline: u32,
    folder: [u8; 1024],
    folder_length: usize,
    file_name: [u8; 1024],
    file_name_length: usize,
    at: Position,
    pending: [u8; 1024],
    pending_length: usize,
    declared: [u8; 4096],
    declared_length: usize,
    interface: Option<Output>,
    facts: Option<Writer>,
    address: u32,
    places: cap_common::export::place::Types,
    origin: Ty,
    own: bool,
    module: [u8; 256],
    module_length: usize,
    crate_length: usize,
    split_lo: [u8; NAME],
    begin_body: bool,
    split_hi: [u8; NAME],
    split_names: (usize, usize),
    split_array: u32,
    split_at: u32,
    imports: [u8; 65536],
    imports_length: usize,
    qualifying: [u8; 65536],
    qualifying_length: usize,
    through_foreign: bool,
    in_constant: bool,
    in_contract: bool,
    scanning: bool,
    const_resolved: bool,
    const_unresolved: bool,
    mut_entries: [(u64, u64); 64],
    mut_count: usize,
    exporting: bool,
    generic_own: Text,
    generic_impl: Text,
    generic_impl_names: Text,
    generic_where: Text,
    generic_impl_where: Text,
    contract_paths: [u8; 131072],
    contract_paths_length: usize,
    refixing: bool,
    contract_pages: u32,
    here: [u8; NAME],
    here_length: usize,
    instance_of: Ty,
    in_mod: bool,
    has_child_files: bool,
    renames: [u8; 1024],
    renames_length: usize,
    globs: [u8; 1024],
    globs_length: usize,
    iface_hold: [u8; 65536],
    iface_hold_length: usize,
    loop_slot: [u8; NAME],
    loop_slot_len: usize,
    loop_slot_ty: Ty,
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

impl Typing {
    pub fn failed(&self) -> bool {
        self.failed
    }

    pub fn finish_all(mut self) -> System {
        self.tys.finish(&mut self.system);
        self.scope.finish(&mut self.system);
        self.nodes.finish(&mut self.system);
        self.system
    }

    pub fn finish_facts(&mut self) -> bool {
        match self.facts.as_mut() {
            Some(w) => w.finish(&mut self.system).is_ok(),
            None => true,
        }
    }

    pub fn finish_interface(&mut self) -> bool {
        if let Some(o) = self.interface.as_mut() {
            return o.finish(&mut self.system).is_ok();
        }
        true
    }

    pub fn finish_output(&mut self) -> bool {
        self.out.flush(&mut self.system, true).is_ok()
            && self.out.output.finish(&mut self.system).is_ok()
    }

    pub fn has_unresolved_const(&self) -> bool {
        self.const_unresolved
    }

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
            const_resolved: false,
            const_unresolved: false,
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

    pub fn open_facts(
        &mut self,
        file: Option<File>,
        directory: &[u8],
        pages: u32,
        name: &[u8],
        stage: u64,
    ) -> bool {
        let f = match file {
            Some(f) => f,
            None => return true,
        };
        let output = match Output::new(&mut self.system, f, pages) {
            Ok(o) => o,
            Err(_) => return false,
        };
        match Writer::new(&mut self.system, directory, output) {
            Ok(mut w) => {
                let r = cap_common::export::lower::input_fact(
                    &mut self.system,
                    &mut w,
                    name,
                    0,
                    stage,
                );
                self.facts = Some(w);
                r.is_ok()
            }
            Err(_) => false,
        }
    }

    pub fn open_interface(&mut self, path: &[u8], pages: u32) -> bool {
        let opened = match self.system.open(path, Access::Write) {
            Ok(f) => Output::new(&mut self.system, f, pages).ok(),
            Err(_) => None,
        };
        if opened.is_none() {
            return false;
        }
        self.interface = opened;
        true
    }

    pub fn report_diagnostic(&mut self, reporter: &mut Reporter, codes: &Codes, name: &[u8]) {
        let p = &self.report;
        let span = Span::new(0, p.at, 0);
        let mut d = match Diagnostic::new(codes, Severity::Error, p.code, name, span) {
            Some(d) => d,
            None => return,
        };
        d.detail(p.text());
        reporter.report(&mut self.system, &d, b"");
    }

    pub fn report_output(&mut self, problem: Problem) {
        self.report.output(problem);
    }

    pub fn set_address(&mut self, address: u32) {
        self.address = address;
    }

    pub fn set_folder(&mut self, folder: &[u8]) {
        let n = folder.len().min(self.folder.len());
        self.folder[..n].copy_from_slice(&folder[..n]);
        self.folder_length = n;
    }

    pub fn set_module(&mut self, module: &[u8]) {
        let ml = module.len();
        if ml > 0 && ml <= self.module.len() {
            self.module[..ml].copy_from_slice(module);
            self.module_length = ml;
            let mut c = 0;
            while c < ml && module[c] != b'.' {
                c += 1;
            }
            self.crate_length = c;
        }
    }

    pub fn system_mut(&mut self) -> &mut System {
        &mut self.system
    }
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

pub fn integer_type(name: &[u8]) -> bool {
    one_of(
        name,
        &[
            b"u8", b"u16", b"u32", b"u64", b"u128", b"usize", b"i8", b"i16", b"i32", b"i64",
            b"i128", b"isize",
        ],
    )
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

pub fn suffix(spelling: &[u8]) -> &[u8] {
    cap_common::lisp::atom::Atom::suffix(spelling).unwrap_or(b"")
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

pub(crate) fn nodes_error(e: cap_common::lisp::error::Error) -> Problem {
    match e {
        cap_common::lisp::error::Error::Window(w) => crate::tys::window(w),
        _ => Problem::Unread,
    }
}
