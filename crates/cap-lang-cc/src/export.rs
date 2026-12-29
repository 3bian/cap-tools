// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod pass;

mod atomics;
mod body;
mod cpp;
mod forms;
mod kept;
mod types;

use cap_common::export::adapt;
use cap_common::export::names;
use cap_common::export::walker::ExportWalker;
use cap_common::language::Language;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;
use cap_infer::text::{Name, Text};

use crate::export::kept::Kept;
use crate::typing::fault::Fault;
use crate::typing::source::{get, lisp};

const ARENA: usize = 65536;
const KEPT: usize = 1024;
const PROTOTYPES: usize = 1024;
const TAGS: usize = 1024;

pub struct Export {
    out: Output,
    first: bool,
    after_function: bool,
    record_seen: bool,
    late_templates: [Name; 32],
    late_count: usize,
    long: u64,
    capture: bool,
    arena: [u8; ARENA],
    arena_length: usize,
    kept: [Kept; KEPT],
    kept_count: usize,
    prototypes: [Kept; PROTOTYPES],
    prototype_count: usize,
    function: Name,
    params: [Name; 64],
    param_count: usize,
    renames: [(Name, Name); 256],
    rename_count: usize,
    counter: u32,
    statics_at_places: bool,
    held: bool,
    tail_value: bool,
    returning: bool,
    break_returns: bool,
    rust_loop: u8,
    rust_exit: u32,
    exits: u32,
    places: cap_common::export::place::Types,
    flat: u32,
    deferred: [(Name, u32); 64],
    deferred_masks: [u32; 64],
    deferred_count: usize,
    flat_bindings: [Name; 8],
    flat_binding_count: usize,
    bound_names: [Name; 8],
    bound_count: usize,
    next_kept: usize,
    jumps: [(Name, &'static [u8]); 64],
    jump_count: usize,
    depth: u32,
    message: [u8; 240],
    message_length: usize,
    cpp: bool,
    leases: [Name; 64],
    lease_count: usize,
    classes: crate::export::cpp::Classes,
    tags: [(Name, &'static [u8]); TAGS],
    tag_count: usize,
    scanning: bool,
    facts: Option<cap_common::facts::writer::Writer>,
    unit: u64,
    pending: u32,
    binding_mask: u32,
    qualify: u32,
    level: u32,
    walker: ExportWalker,
    uses_complex: bool,
    uses_setjmp: bool,
    uses_fenv: bool,
    uses_stdarg: bool,
    uses_cap_attrs: bool,
    uses_str: bool,
    uses_type_traits: bool,
    uses_concepts: bool,
    uses_coroutines: bool,
    c_or_cpp_ns: bool,
    slices: [Name; 32],
    slice_count: usize,
    volatiles: [Name; 32],
    volatile_count: usize,
    variant_cases: [(Name, Name); 64],
    variant_case_count: usize,
}

impl Export {
    pub fn capture_end(&mut self, saved: (usize, bool)) -> (usize, usize) {
        self.capture = saved.1;
        (saved.0, self.arena_length)
    }

    pub fn capture_start(&mut self) -> (usize, bool) {
        let was = self.capture;
        self.capture = true;
        (self.arena_length, was)
    }

    pub fn cname(&mut self, name: &Name) -> Result<Name, Fault> {
        if let Some(n) = self.cpp_name(name)? {
            return Ok(n);
        }
        let mut i = self.rename_count;
        while i > 0 {
            i -= 1;
            if self.renames[i].0 == *name {
                return Ok(self.renames[i].1);
            }
        }
        let w = name.get();
        let f = self.function.get();
        if !f.is_empty() && w.len() > f.len() + 1 && &w[..f.len()] == f && w[f.len()] == b'.' {
            let mut k = 0;
            while k < self.kept_count {
                if self.kept[k].name == self.function && !self.kept[k].local.is_empty() {
                    let mut full = Text::new();
                    full.put(f);
                    full.put(b".");
                    full.put(self.kept[k].local.get());
                    if full.get() == w {
                        return Ok(self.kept[k].local);
                    }
                }
                k += 1;
            }
        }
        let mut t = Text::new();
        let spelled = match names::foreign(w) {
            Some((Language::C, symbol)) => symbol,
            Some((Language::Rust, symbol)) => {
                t.put(b"cap_rust_");
                symbol
            }
            _ => w,
        };
        let mut i = 0;
        while i < spelled.len() {
            match spelled[i] {
                b'.' | b'-' => t.put(names::separator(Language::C)),
                b'/' | b'?' | b'!' | b'*' | b'+' | b'<' | b'>' | b'=' => {
                    return Err(self.uncovered(&[b"the name `", w, b"`, which C cannot spell"]));
                }
                c => t.put(&[c]),
            }
            i += 1;
        }
        match Name::from(t.get()) {
            Some(n) => Ok(n),
            None => Err(Fault::new(b"R010", b"a name too long")),
        }
    }

    pub fn deeper(&mut self) -> Result<(), Fault> {
        self.depth += 1;
        if self.depth > 256 {
            return Err(Fault::new(b"R010", b"forms nested more than 256 deep"));
        }
        Ok(())
    }

    pub fn emit_c_lambda_adapter(
        &mut self,
        system: &mut System,
        closure_name: &[u8],
        ret_type: &[u8],
        param_list: &[u8],
    ) -> Result<(), Fault> {
        if self.capture {
            self.w(system, b"typedef struct {\n    void *env;\n    ")?;
            self.w(system, ret_type)?;
            self.w(system, b" (*invoke)(void *env")?;
            if !param_list.is_empty() {
                self.w(system, b", ")?;
                self.w(system, param_list)?;
            }
            self.w(system, b");\n} ")?;
            self.w(system, closure_name)?;
            return self.w(system, b";\n");
        }
        match adapt::emit_c_lambda_struct(system, &mut self.out, closure_name, ret_type, param_list)
        {
            Ok(()) => Ok(()),
            Err(e) => Err(Fault::window(e)),
        }
    }

    pub fn finish(&mut self, system: &mut System) -> Result<(), Fault> {
        match self.out.finish(system) {
            Ok(_) => Ok(()),
            Err(e) => Err(Fault::window(e)),
        }
    }

    pub fn new(out: Output, long: u64) -> Export {
        Export {
            out,
            first: true,
            after_function: false,
            record_seen: false,
            late_templates: [Name::new(); 32],
            late_count: 0,
            long,
            capture: false,
            arena: [0; ARENA],
            arena_length: 0,
            kept: [Kept::new(); KEPT],
            kept_count: 0,
            prototypes: [Kept::new(); PROTOTYPES],
            prototype_count: 0,
            function: Name::new(),
            params: [Name::new(); 64],
            param_count: 0,
            renames: [(Name::new(), Name::new()); 256],
            rename_count: 0,
            counter: 0,
            statics_at_places: false,
            held: false,
            tail_value: false,
            returning: false,
            break_returns: false,
            rust_loop: 0,
            rust_exit: 0,
            exits: 0,
            places: cap_common::export::place::Types::new(),
            flat: NO_NODE,
            deferred: [(Name::new(), NO_NODE); 64],
            deferred_masks: [0; 64],
            deferred_count: 0,
            flat_bindings: [Name::new(); 8],
            flat_binding_count: 0,
            bound_names: [Name::new(); 8],
            bound_count: 0,
            next_kept: 0,
            jumps: [(Name::new(), b""); 64],
            jump_count: 0,
            depth: 0,
            message: [0; 240],
            message_length: 0,
            cpp: false,
            leases: [Name::new(); 64],
            lease_count: 0,
            classes: crate::export::cpp::Classes::new(),
            tags: [(Name::new(), b""); TAGS],
            tag_count: 0,
            scanning: false,
            facts: None,
            unit: 0,
            pending: 0,
            binding_mask: 0,
            qualify: 0,
            level: 0,
            walker: ExportWalker::new(Language::C, true),
            uses_complex: false,
            uses_setjmp: false,
            uses_fenv: false,
            uses_stdarg: false,
            uses_cap_attrs: false,
            uses_str: false,
            uses_type_traits: false,
            uses_concepts: false,
            uses_coroutines: false,
            c_or_cpp_ns: false,
            slices: [Name::new(); 32],
            slice_count: 0,
            volatiles: [Name::new(); 32],
            volatile_count: 0,
            variant_cases: [(Name::new(), Name::new()); 64],
            variant_case_count: 0,
        }
    }

    pub fn number(&mut self, system: &mut System, v: i128) -> Result<(), Fault> {
        let mut digits = [0u8; 48];
        let n = cap_common::text::number::signed_wide(v, &mut digits);
        self.w(system, &digits[..n])
    }

    pub fn raw(&mut self, system: &mut System, nodes: &mut Nodes, index: u32) -> Result<(), Fault> {
        let n = get(system, nodes, index)?;
        let mut buffer = [0u8; 256];
        let mut at = 0;
        let mut k = 0;
        while at < n.length {
            buffer[k] = match nodes.source_byte(system, n.start.offset + at) {
                Ok(b) => b,
                Err(e) => return Err(lisp(e)),
            };
            k += 1;
            at += 1;
            if k == 256 || at == n.length {
                self.w(system, &buffer[..k])?;
                k = 0;
            }
        }
        Ok(())
    }

    pub fn uncovered(&mut self, parts: &[&[u8]]) -> Fault {
        let mut t = Text::new();
        t.put(b"export: ");
        let mut i = 0;
        while i < parts.len() {
            t.put(parts[i]);
            i += 1;
        }
        let n = if t.length > 240 { 240 } else { t.length };
        self.message[..n].copy_from_slice(&t.get()[..n]);
        self.message_length = n;
        Fault::new(b"X005", b"")
    }

    pub fn w(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Fault> {
        if self.capture {
            if self.arena_length + bytes.len() > ARENA {
                return Err(Fault::new(
                    b"R010",
                    b"more than 64 KiB of string literals and static locals",
                ));
            }
            self.arena[self.arena_length..self.arena_length + bytes.len()].copy_from_slice(bytes);
            self.arena_length += bytes.len();
            return Ok(());
        }
        self.write_out(system, bytes)
    }

    pub fn write_name(&mut self, system: &mut System, name: &Name) -> Result<(), Fault> {
        let c = self.cname(name)?;
        self.w(system, c.get())
    }

    pub fn write_walker_origin(&mut self, system: &mut System, head: &[u8]) -> Result<(), Fault> {
        if self.capture {
            self.w(system, b"/* cap:origin ")?;
            self.w(system, if self.cpp { b"cpp " } else { b"c " })?;
            self.w(system, head)?;
            return self.w(system, b" */ ");
        }
        match self.walker.write_origin_note(system, &mut self.out, head) {
            Ok(()) => Ok(()),
            Err(e) => Err(Fault::window(e)),
        }
    }

    pub(crate) fn base(&self, w: &[u8]) -> Option<&'static [u8]> {
        Some(match w {
            b"i8" => b"signed char",
            b"u8" => b"unsigned char",
            b"i16" => b"short",
            b"u16" => b"unsigned short",
            b"i32" => b"int",
            b"u32" => b"unsigned int",
            b"i64" => {
                if self.long == 8 {
                    b"long"
                } else {
                    b"long long"
                }
            }
            b"u64" => {
                if self.long == 8 {
                    b"unsigned long"
                } else {
                    b"unsigned long long"
                }
            }
            b"long" => b"long",
            b"unsigned-long" => b"unsigned long",
            b"long-long" => b"long long",
            b"unsigned-long-long" => b"unsigned long long",
            b"char" => b"char",
            b"wchar_t" => b"wchar_t",
            b"char8_t" | b"char8" => b"char8_t",
            b"char16_t" | b"char16" => b"char16_t",
            b"char32_t" | b"char32" => b"char32_t",
            b"i128" => b"__int128",
            b"u128" => b"unsigned __int128",
            b"intcap" => b"__intcap",
            b"uintcap" => b"unsigned __intcap",
            b"usize" | b"ptraddr" => b"size_t",
            b"isize" => b"ptrdiff_t",
            b"bool" => {
                if self.cpp {
                    b"bool"
                } else {
                    b"_Bool"
                }
            }
            b"f16" => b"_Float16",
            b"bf16" => b"__bf16",
            b"f32" => b"float",
            b"f64" => b"double",
            b"f128" => b"long double",
            b"__auto_type" => {
                if self.cpp {
                    b"auto"
                } else {
                    b"__auto_type"
                }
            }
            b"unit" | b"never" => b"void",
            b"label" | b"nullptr-t" => b"void *",
            b"jmp-buf" => b"jmp_buf",
            b"va-list" => b"va_list",
            _ => return None,
        })
    }

    fn write_out(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Fault> {
        match self.out.write(system, bytes) {
            Ok(()) => Ok(()),
            Err(e) => Err(Fault::window(e)),
        }
    }
}
