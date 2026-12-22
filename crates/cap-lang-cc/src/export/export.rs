// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::export::adapt::{self, Strategy};
use cap_common::export::names;
use cap_common::export::output::string_byte;
use cap_common::export::walker::ExportWalker;
use cap_common::language::Language;
use cap_common::lisp::kind::Kind as Atom;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;
use cap_infer::text::{Name, Text};

use crate::typing::fault::Fault;
use crate::typing::source::{
    child, first, get, head, is_head, is_map, is_mut_let, is_vector, lisp, literal, lookup, next,
    symbol,
};

pub const ARENA: usize = 65536;
pub const KEPT: usize = 1024;
pub const PROTOTYPES: usize = 1024;
pub const TAGS: usize = 1024;

#[derive(Clone, Copy)]
pub struct Kept {
    pub name: Name,
    pub local: Name,
    pub start: usize,
    pub length: usize,
}

impl Kept {
    fn new() -> Kept {
        Kept {
            name: Name::new(),
            local: Name::new(),
            start: 0,
            length: 0,
        }
    }
}

pub struct Export {
    out: Output,
    pub first: bool,
    pub after_function: bool,
    pub record_seen: bool,
    pub late_templates: [Name; 32],
    pub late_count: usize,
    pub long: u64,
    capture: bool,
    pub arena: [u8; ARENA],
    pub arena_length: usize,
    pub kept: [Kept; KEPT],
    pub kept_count: usize,
    pub prototypes: [Kept; PROTOTYPES],
    pub prototype_count: usize,
    pub function: Name,
    pub params: [Name; 64],
    pub param_count: usize,
    pub renames: [(Name, Name); 256],
    pub rename_count: usize,
    pub counter: u32,
    pub statics_at_places: bool,
    pub held: bool,
    pub tail_value: bool,
    pub returning: bool,
    pub break_returns: bool,
    pub rust_loop: u8,
    pub rust_exit: u32,
    pub exits: u32,
    pub places: cap_common::export::place::Types,
    pub flat: u32,
    pub deferred: [(Name, u32); 64],
    pub deferred_masks: [u32; 64],
    pub deferred_count: usize,
    pub flat_bindings: [Name; 8],
    pub flat_binding_count: usize,
    pub bound_names: [Name; 8],
    pub bound_count: usize,
    pub next_kept: usize,
    pub jumps: [(Name, &'static [u8]); 64],
    pub jump_count: usize,
    pub depth: u32,
    pub message: [u8; 240],
    pub message_length: usize,
    pub cpp: bool,
    pub leases: [Name; 64],
    pub lease_count: usize,
    pub classes: crate::export::cpp::Classes,
    pub tags: [(Name, &'static [u8]); TAGS],
    pub tag_count: usize,
    pub scanning: bool,
    pub facts: Option<cap_common::facts::writer::Writer>,
    pub unit: u64,
    pub pending: u32,
    pub binding_mask: u32,
    qualify: u32,
    level: u32,
    pub walker: ExportWalker,
    pub uses_complex: bool,
    pub uses_setjmp: bool,
    pub uses_fenv: bool,
    pub uses_stdarg: bool,
    pub uses_cap_attrs: bool,
    pub uses_str: bool,
    pub uses_type_traits: bool,
    pub uses_concepts: bool,
    pub uses_coroutines: bool,
    pub c_or_cpp_ns: bool,
    pub slices: [Name; 32],
    pub slice_count: usize,
    pub volatiles: [Name; 32],
    pub volatile_count: usize,
    pub variant_cases: [(Name, Name); 64],
    pub variant_case_count: usize,
}

impl Export {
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

    pub fn finish(&mut self, system: &mut System) -> Result<(), Fault> {
        match self.out.finish(system) {
            Ok(_) => Ok(()),
            Err(e) => Err(Fault::window(e)),
        }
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

    fn write_out(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Fault> {
        match self.out.write(system, bytes) {
            Ok(()) => Ok(()),
            Err(e) => Err(Fault::window(e)),
        }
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

    pub fn number(&mut self, system: &mut System, v: i128) -> Result<(), Fault> {
        let mut digits = [0u8; 48];
        let n = cap_common::text::number::signed_wide(v, &mut digits);
        self.w(system, &digits[..n])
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

    pub fn deeper(&mut self) -> Result<(), Fault> {
        self.depth += 1;
        if self.depth > 256 {
            return Err(Fault::new(b"R010", b"forms nested more than 256 deep"));
        }
        Ok(())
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

    pub fn write_name(&mut self, system: &mut System, name: &Name) -> Result<(), Fault> {
        let c = self.cname(name)?;
        self.w(system, c.get())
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

    pub fn declare(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        declarator: &Text,
    ) -> Result<(), Fault> {
        self.deeper()?;
        let armed = self.pending != 0;
        if armed {
            self.qualify = self.pending;
            self.pending = 0;
            self.level = 0;
        }
        let constant = self.level < 32 && self.qualify & (1 << self.level) != 0;
        let r = if constant
            && !is_head(system, nodes, index, b"ptr")?
            && !is_head(system, nodes, index, b"sealed")?
            && !is_head(system, nodes, index, b"array")?
            && !is_head(system, nodes, index, b"fn")?
        {
            let mut d = Text::new();
            d.put(b"const");
            if declarator.length > 0 {
                d.put(b" ");
                d.put(declarator.get());
            }
            self.declare_node(system, nodes, index, &d)
        } else {
            self.declare_node(system, nodes, index, declarator)
        };
        if armed {
            self.qualify = 0;
        }
        self.depth -= 1;
        r
    }

    fn declare_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        declarator: &Text,
    ) -> Result<(), Fault> {
        if self.cpp_declare(system, nodes, index, declarator)? {
            return Ok(());
        }
        if let Some(s) = symbol(system, nodes, index)? {
            let w = s.get();
            if let Some(b) = self.base(w) {
                self.w(system, b)?;
            } else if w == b"str" {
                self.w(system, b"cap_str")?;
            } else if w == b"_" {
                self.w(system, b"unsigned char")?;
            } else if let Some((keyword, tag)) = self.c_type_name(&s)? {
                if !(self.cpp && (tag.get().contains(&b'<') || keyword == b"enum")) {
                    self.w(system, keyword)?;
                    self.w(system, b" ")?;
                }
                self.w(system, tag.get())?;
            } else {
                return Err(self.uncovered(&[b"type `", w, b"`"]));
            }
            if declarator.length > 0 {
                self.w(system, b" ")?;
                self.w(system, declarator.get())?;
            }
            return Ok(());
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Err(self.uncovered(&[b"a type that is not a name or a list"])),
        };
        let a = child(system, nodes, index, 1)?;
        let mut d = Text::new();
        match h.get() {
            b"ptr" | b"sealed" => {
                let inner_kind = head(system, nodes, a)?;
                let wrap = match inner_kind {
                    Some(k) => k.is(b"array") || k.is(b"vla") || k.is(b"fn"),
                    None => false,
                };
                d.put(if wrap { b"(*" } else { b"*" });
                if self.level < 32 && self.qualify & (1 << self.level) != 0 {
                    d.put(if declarator.length > 0 {
                        b"const "
                    } else {
                        b"const"
                    });
                }
                d.put(declarator.get());
                if wrap {
                    d.put(b")");
                }
                self.level += 1;
                let r = self.declare(system, nodes, a, &d);
                self.level -= 1;
                r
            }
            b"own" | b"lease" if !self.cpp => {
                let (attribute, to): (&[u8], u32) = if h.is(b"own") {
                    (b"* CAP_OWN ", a)
                } else {
                    let mode = symbol(system, nodes, a)?;
                    let attribute: &[u8] = match mode {
                        Some(m) if m.is(b"read") => b"* CAP_LEASE_READ ",
                        Some(m) if m.is(b"write") => b"* CAP_LEASE_WRITE ",
                        _ => return Err(self.uncovered(&[b"a lease that is not read or write"])),
                    };
                    (attribute, next(system, nodes, a)?)
                };
                let inner_kind = head(system, nodes, to)?;
                let wrap = match inner_kind {
                    Some(k) => k.is(b"array") || k.is(b"vla") || k.is(b"fn"),
                    None => false,
                };
                if wrap {
                    d.put(b"(");
                    d.put(attribute);
                    d.put(declarator.get());
                    d.put(b")");
                } else {
                    d.put(attribute);
                    d.put(declarator.get());
                }
                self.declare(system, nodes, to, &d)
            }
            b"atom" if !self.cpp => {
                d.put(b"_Atomic");
                if declarator.length > 0 {
                    d.put(b" ");
                    d.put(declarator.get());
                }
                self.declare(system, nodes, a, &d)
            }
            b"complex" | b"imaginary" => {
                d.put(if h.is(b"complex") {
                    b"_Complex"
                } else {
                    b"_Imaginary"
                });
                if declarator.length > 0 {
                    d.put(b" ");
                    d.put(declarator.get());
                }
                self.declare(system, nodes, a, &d)
            }
            b"vla" => {
                d.put(declarator.get());
                d.put(b"[");
                let n = next(system, nodes, a)?;
                if n != NO_NODE {
                    let saved = self.capture_start();
                    let r = self.expression(system, nodes, n);
                    let range = self.capture_end(saved);
                    r?;
                    d.put(&self.arena[range.0..range.1]);
                    self.arena_length = range.0;
                }
                d.put(b"]");
                self.declare(system, nodes, a, &d)
            }
            b"fam" => {
                d.put(declarator.get());
                d.put(b"[]");
                self.declare(system, nodes, a, &d)
            }
            b"jmp-buf" | b"va-list" => {
                self.w(
                    system,
                    if h.is(b"jmp-buf") {
                        b"jmp_buf"
                    } else {
                        b"va_list"
                    },
                )?;
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"volatile" => {
                d.put(b"volatile");
                if declarator.length > 0 {
                    d.put(b" ");
                    d.put(declarator.get());
                }
                self.declare(system, nodes, a, &d)
            }
            b"thread-local" => {
                self.w(
                    system,
                    if self.cpp {
                        b"thread_local "
                    } else {
                        b"_Thread_local "
                    },
                )?;
                self.declare(system, nodes, a, declarator)
            }
            b"opaque" => {
                self.w(system, b"void")?;
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"closure" if !self.cpp => {
                self.w(system, b"struct { void *env; ")?;
                let params = a;
                let ret = next(system, nodes, params)?;
                let mut fn_decl = Text::new();
                fn_decl.put(b"(*invoke)(void *env");
                let mut p = first(system, nodes, params)?;
                while p != NO_NODE {
                    fn_decl.put(b", ");
                    let saved = self.capture_start();
                    let empty = Text::new();
                    let r = self.declare(system, nodes, p, &empty);
                    let piece = self.capture_end(saved);
                    r?;
                    fn_decl.put(&self.arena[piece.0..piece.1]);
                    self.arena_length = piece.0;
                    p = next(system, nodes, p)?;
                }
                fn_decl.put(b")");
                self.declare(system, nodes, ret, &fn_decl)?;
                self.w(system, b"; }")?;
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"array" => {
                d.put(declarator.get());
                d.put(b"[");
                let n = next(system, nodes, a)?;
                if n != NO_NODE && head(system, nodes, n)?.is_some() {
                    let saved = self.capture_start();
                    let r = self.expression(system, nodes, n);
                    let range = self.capture_end(saved);
                    r?;
                    d.put(&self.arena[range.0..range.1]);
                } else if n != NO_NODE {
                    let mut digits = [0u8; 24];
                    let k = text_of(system, nodes, n, &mut digits)?;
                    d.put(&digits[..k]);
                }
                d.put(b"]");
                self.declare(system, nodes, a, &d)
            }
            b"fn" => {
                let qualify = self.qualify;
                let level = self.level;
                self.qualify = 0;
                let r = self.function_value(system, nodes, a, declarator);
                self.qualify = qualify;
                self.level = level;
                r
            }
            b"str" => {
                self.w(system, b"cap_str")?;
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"slice" | b"slice-mut" => {
                if self.c_or_cpp_ns {
                    if h.is(b"slice") {
                        d.put(b"const *");
                    } else {
                        d.put(b"*");
                    }
                    d.put(declarator.get());
                    return self.declare(system, nodes, a, &d);
                }
                if h.is(b"slice")
                    && let Some(es) = symbol(system, nodes, a)?
                    && es.is(b"u8")
                {
                    self.w(system, b"cap_str")?;
                } else {
                    self.w(system, b"struct { ")?;
                    if h.is(b"slice") {
                        self.w(system, b"const ")?;
                    }
                    let mut ptr_decl = Text::new();
                    ptr_decl.put(b"*ptr");
                    self.declare(system, nodes, a, &ptr_decl)?;
                    self.w(system, b"; size_t len; }")?;
                }
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"option" => {
                self.w(system, b"struct { unsigned char tag; ")?;
                if let Some(es) = symbol(system, nodes, a)?
                    && es.is(b"unit")
                {
                    self.w(system, b"unsigned char value; }")?;
                } else {
                    let mut val_decl = Text::new();
                    val_decl.put(b"value");
                    self.declare(system, nodes, a, &val_decl)?;
                    self.w(system, b"; }")?;
                }
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"result" => {
                let err_ty = next(system, nodes, a)?;
                self.w(system, b"struct { unsigned char tag; union { ")?;
                if let Some(es) = symbol(system, nodes, a)?
                    && es.is(b"unit")
                {
                    self.w(system, b"unsigned char ok; ")?;
                } else {
                    let mut ok_decl = Text::new();
                    ok_decl.put(b"ok");
                    self.declare(system, nodes, a, &ok_decl)?;
                    self.w(system, b"; ")?;
                }
                if err_ty != NO_NODE {
                    if let Some(es) = symbol(system, nodes, err_ty)?
                        && es.is(b"unit")
                    {
                        self.w(system, b"unsigned char err; ")?;
                    } else {
                        let mut err_decl = Text::new();
                        err_decl.put(b"err");
                        self.declare(system, nodes, err_ty, &err_decl)?;
                        self.w(system, b"; ")?;
                    }
                }
                self.w(system, b"} u; }")?;
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            b"tuple" => {
                self.w(system, b"struct { ")?;
                let mut elem = a;
                let mut idx: u64 = 0;
                while elem != NO_NODE {
                    let mut fdecl = Text::new();
                    fdecl.put(b"f");
                    let mut nbuf = [0u8; 24];
                    let nl = cap_common::text::number::decimal(idx, &mut nbuf);
                    fdecl.put(&nbuf[..nl]);
                    self.declare(system, nodes, elem, &fdecl)?;
                    self.w(system, b"; ")?;
                    elem = next(system, nodes, elem)?;
                    idx += 1;
                }
                self.w(system, b"}")?;
                if declarator.length > 0 {
                    self.w(system, b" ")?;
                    self.w(system, declarator.get())?;
                }
                Ok(())
            }
            _ => {
                if let Some((keyword, tag)) = self.c_type_name(&h)? {
                    if !(self.cpp && (tag.get().contains(&b'<') || keyword == b"enum")) {
                        self.w(system, keyword)?;
                        self.w(system, b" ")?;
                    }
                    self.w(system, tag.get())?;
                    if declarator.length > 0 {
                        self.w(system, b" ")?;
                        self.w(system, declarator.get())?;
                    }
                    Ok(())
                } else {
                    Err(self.uncovered(&[b"type `", h.get(), b"`"]))
                }
            }
        }
    }

    fn function_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
        declarator: &Text,
    ) -> Result<(), Fault> {
        let mut d = Text::new();
        let params = a;
        let result = next(system, nodes, params)?;
        let (masks, result_mask) = self.take_fn_consts();
        d.put(b"(*");
        d.put(declarator.get());
        d.put(b")(");
        let mut c = first(system, nodes, params)?;
        let mut i = 0;
        while c != NO_NODE {
            if i > 0 {
                d.put(b", ");
            }
            if let Some(s) = symbol(system, nodes, c)?
                && s.is(b"...")
            {
                d.put(b"...");
            } else {
                let saved = self.capture_start();
                let empty = Text::new();
                self.pending = if i < masks.len() { masks[i] } else { 0 };
                let r = self.declare(system, nodes, c, &empty);
                self.pending = 0;
                let piece = self.capture_end(saved);
                r?;
                d.put(&self.arena[piece.0..piece.1]);
                self.arena_length = piece.0;
            }
            i += 1;
            c = next(system, nodes, c)?;
        }
        if i == 0 {
            d.put(b"void");
        }
        d.put(b")");
        if d.full {
            return Err(Fault::new(b"R010", b"a declarator too long"));
        }
        self.pending = result_mask;
        let r = self.declare(system, nodes, result, &d);
        self.pending = 0;
        r
    }

    pub fn capture_start(&mut self) -> (usize, bool) {
        let was = self.capture;
        self.capture = true;
        (self.arena_length, was)
    }

    pub fn capture_end(&mut self, saved: (usize, bool)) -> (usize, usize) {
        self.capture = saved.1;
        (saved.0, self.arena_length)
    }

    pub fn form(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        self.depth = 0;
        let h = match head(system, nodes, 0)? {
            Some(h) => h,
            None => return Err(self.uncovered(&[b"a top-level form that is not a list"])),
        };
        let mut w = h.get();
        if w == b"ns" {
            self.classes.template_ordinal = 0;
            self.record_seen = false;
            if self.scanning {
                let map = child(system, nodes, 0, 2)?;
                if map != NO_NODE && is_map(system, nodes, map)? {
                    let lang = lookup(system, nodes, map, b":language")?;
                    if let Some(ls) = symbol(system, nodes, lang)?
                        && (ls.is(b":c") || ls.is(b":c++"))
                    {
                        self.c_or_cpp_ns = true;
                    }
                }
            }
        } else if w == b"record" {
            self.record_seen = true;
        } else if w == b"template" {
            self.classes.template_ordinal += 1;
        }
        if self.scanning {
            let _ = self.places.note(system, nodes, 0).map_err(lisp)?;
            if w == b"record"
                || w == b"union"
                || w == b"variant"
                || w == b"vtable"
                || (w == b"declare-record" && !self.cpp)
                || (w == b"declare-type" && !self.cpp)
            {
                let name = name_at(system, nodes, 0, 1)?;
                self.add_tag(&name, if w == b"union" { b"union" } else { b"struct" })?;
            }
            self.scan_features(system, nodes, 0)?;
            if w == b"def"
                && let Ok(h) = cap_common::export::nodes::def_head(system, nodes, 0)
                && h == b"defconst"
            {
                let name = name_at(system, nodes, 0, 1)?;
                let t = child(system, nodes, 0, 2)?;
                let v = next(system, nodes, t)?;
                self.cpp_enumerator(system, nodes, &name, t, v)?;
            }
            if w == b"import" {
                self.scan_import_types(system, nodes)?;
            }
            if w == b"enum" {
                let name = name_at(system, nodes, 0, 1)?;
                if crate::typing::types::c_tag(name.get()).is_none() {
                    self.add_tag(&name, b"enum")?;
                }
                self.cpp_member_enum(system, nodes)?;
            }
            return Ok(());
        }
        if w == b"def" {
            w = match cap_common::export::nodes::def_head(system, nodes, 0) {
                Ok(h) => h,
                Err(_) => return Err(Fault::new(b"X000", b"a def form that cannot be read")),
            };
        }
        if self.cpp && self.first && self.held {
            self.cpp_switch(system, b"")?;
            if w == b"defn"
                && let Some(space) = self.cpp_item_space(system, nodes, w)?
                && !space.get().is_empty()
            {
                self.place_held(system, &Name::new(), 0)?;
            }
        }
        if self.first
            && self.held
            && !(w == b"record"
                || w == b"union"
                || w == b"loc"
                || w == b"extern"
                || w == b"declare"
                || w == b"defn"
                || crate::typing::cpp::is_marker(w))
        {
            let part = child(system, nodes, 0, 2)?;
            let kept_global = w == b"defglobal" && is_map(system, nodes, part)?;
            if !kept_global {
                self.place_held(system, &Name::new(), 0)?;
            }
        }
        if self.cpp_form(system, nodes, w)? {
            return Ok(());
        }
        match w {
            b"ns" => {
                self.cpp = crate::export::cpp::module(system, nodes)?;
                self.walker.target = if self.cpp { Language::Cpp } else { Language::C };
                if self.first {
                    self.prelude(system)?;
                    if self.cpp {
                        self.cpp_module_header(system, nodes)?;
                    }
                }
                Ok(())
            }
            b"loc" => Ok(()),
            b"import" => {
                if self.first {
                    self.emit_import_forwards(system, nodes)?;
                }
                Ok(())
            }
            b"static-assert" => {
                if self.first {
                    let cond = child(system, nodes, 0, 1)?;
                    let msg = next(system, nodes, cond)?;
                    self.w(
                        system,
                        if self.cpp {
                            b"static_assert("
                        } else {
                            b"_Static_assert("
                        },
                    )?;
                    self.expression(system, nodes, cond)?;
                    if msg != NO_NODE {
                        self.w(system, b", ")?;
                        self.raw(system, nodes, msg)?;
                    } else if !self.cpp {
                        self.w(system, b", \"\"")?;
                    }
                    self.w(system, b");\n")?;
                }
                Ok(())
            }
            b"declare-type" => {
                if self.first {
                    let name = name_at(system, nodes, 0, 1)?;
                    let n = self.cname(&name)?;
                    self.w(system, b"struct ")?;
                    self.w(system, n.get())?;
                    self.w(system, b";\n")?;
                }
                Ok(())
            }
            b"variant" if self.walker.strategy(b"variant") == Strategy::TaggedStructUnion => {
                if self.first {
                    self.c_variant(system, nodes)?;
                }
                Ok(())
            }
            b"vtable"
                if !self.cpp && self.walker.strategy(b"vtable") == Strategy::EmbeddedBaseVtable =>
            {
                if self.first {
                    self.c_vtable(system, nodes)?;
                }
                Ok(())
            }
            b"declare-record" => {
                if self.first {
                    let name = name_at(system, nodes, 0, 1)?;
                    let map = child(system, nodes, 0, 2)?;
                    let typedef = map != NO_NODE
                        && is_map(system, nodes, map)?
                        && lookup(system, nodes, map, b":c/typedef")? != NO_NODE;
                    let n = self.cname(&name)?;
                    self.w(
                        system,
                        if typedef {
                            b"typedef struct "
                        } else {
                            b"struct "
                        },
                    )?;
                    self.w(system, n.get())?;
                    if typedef {
                        self.w(system, b" ")?;
                        self.w(system, n.get())?;
                    }
                    self.w(system, b";\n")?;
                }
                Ok(())
            }
            b"deftype" if self.cpp_typedef(system, nodes)? => Ok(()),
            b"deftype" => self.spelling_alias(system, nodes),
            b"record" | b"union" => {
                if self.first {
                    self.keep_record(system, nodes, w == b"union")?;
                }
                Ok(())
            }
            b"enum" => {
                if self.cpp && self.cpp_member_enum(system, nodes)? {
                    return Ok(());
                }
                let opaque = self.cpp && self.record_seen && self.enum_opaque(system, nodes)?;
                if self.first || opaque {
                    self.enumeration(system, nodes, self.first && opaque)?;
                    self.w(system, b";\n")?;
                }
                Ok(())
            }
            b"defconst" => {
                let late = self.cpp && self.after_function;
                if self.first != late {
                    self.constant(system, nodes)?;
                }
                Ok(())
            }
            b"extern" => {
                if self.first {
                    self.prototype(system, nodes, true)?;
                }
                Ok(())
            }
            b"defglobal" => self.global(system, nodes),
            b"defalias" => {
                if !self.first {
                    self.alias(system, nodes)?;
                }
                Ok(())
            }
            b"defn" => {
                if !self.in_generic_body() {
                    self.after_function = true;
                }
                if self.first {
                    let f = name_at(system, nodes, 0, 1)?;
                    let mut part = child(system, nodes, 0, 2)?;
                    if is_map(system, nodes, part)? {
                        part = next(system, nodes, part)?;
                    }
                    let result = next(system, nodes, part)?;
                    let mut c = next(system, nodes, result)?;
                    let mut places = 0;
                    while c != NO_NODE {
                        places += self.empty_begins(system, nodes, c)?;
                        c = next(system, nodes, c)?;
                    }
                    self.place_held(system, &f, places)?;
                    if self.late_count > 0
                        && (self.names_late_instance(system, nodes, part)?
                            || self.names_late_instance(system, nodes, result)?)
                    {
                        return Ok(());
                    }
                    if self.cpp
                        && (self.names_member_type(system, nodes, part)?
                            || self.names_member_type(system, nodes, result)?)
                    {
                        return Ok(());
                    }
                    self.prototype(system, nodes, false)
                } else {
                    self.defun(system, nodes)
                }
            }
            b"declare" => Ok(()),
            _ => self.other_form(system, nodes, w),
        }
    }

    fn spelling_alias(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let t = child(system, nodes, 0, 2)?;
        let to = symbol(system, nodes, t)?;
        if name.is(b"char") {
            return match to {
                Some(s) if s.is(b"u8") || s.is(b"i8") => Ok(()),
                _ => Err(self.uncovered(&[b"a `char` alias other than u8 or i8"])),
            };
        }
        if self.cpp && crate::export::cpp::is_character_type(name.get()) {
            return Ok(());
        }
        let want: &[u8] = match name.get() {
            b"long" => b"i32",
            b"unsigned-long" => b"u32",
            b"long-long" => b"i64",
            b"unsigned-long-long" => b"u64",
            _ => b"",
        };
        let size = if want == b"i32" || want == b"u32" {
            4
        } else {
            8
        };
        match to {
            Some(s) if !want.is_empty() && s.is(want) && self.long == size => Ok(()),
            _ => Err(self.uncovered(&[b"top-level `deftype` other than a C++ integer alias"])),
        }
    }

    fn is_all_caps_const(name: &[u8]) -> bool {
        if name.is_empty() || !name[0].is_ascii_uppercase() {
            return false;
        }
        let mut i = 1;
        while i < name.len() {
            let b = name[i];
            if !(b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') {
                return false;
            }
            i += 1;
        }
        true
    }

    fn is_pascal_type(name: &[u8]) -> bool {
        if name.len() < 2 || !name[0].is_ascii_uppercase() {
            return false;
        }
        let mut i = 1;
        while i < name.len() {
            if name[i].is_ascii_lowercase() {
                return true;
            }
            i += 1;
        }
        false
    }

    fn scan_import_types(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let vec = child(system, nodes, 0, 2)?;
        if vec == NO_NODE || !is_vector(system, nodes, vec)? {
            return Ok(());
        }
        let mut c = first(system, nodes, vec)?;
        while c != NO_NODE {
            if let Some(s) = symbol(system, nodes, c)? {
                let mut target = s;
                let nx = next(system, nodes, c)?;
                if nx != NO_NODE
                    && let Some(kw) = symbol(system, nodes, nx)?
                    && kw.is(b":as")
                {
                    let alias = next(system, nodes, nx)?;
                    if alias != NO_NODE
                        && let Some(a_sym) = symbol(system, nodes, alias)?
                    {
                        target = a_sym;
                        c = next(system, nodes, alias)?;
                    } else {
                        c = next(system, nodes, nx)?;
                    }
                } else {
                    c = nx;
                }
                let raw = target.get();
                let mut dot = raw.len();
                while dot > 0 && raw[dot - 1] != b'.' {
                    dot -= 1;
                }
                if Export::is_pascal_type(&raw[dot..]) {
                    let _ = self.add_tag(&target, b"struct");
                }
            } else {
                c = next(system, nodes, c)?;
            }
        }
        Ok(())
    }

    fn emit_import_forwards(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<(), Fault> {
        let vec = child(system, nodes, 0, 2)?;
        if vec == NO_NODE || !is_vector(system, nodes, vec)? {
            return Ok(());
        }
        let mut c = first(system, nodes, vec)?;
        while c != NO_NODE {
            if let Some(s) = symbol(system, nodes, c)? {
                let mut target = s;
                let nx = next(system, nodes, c)?;
                if nx != NO_NODE
                    && let Some(kw) = symbol(system, nodes, nx)?
                    && kw.is(b":as")
                {
                    let alias = next(system, nodes, nx)?;
                    if alias != NO_NODE
                        && let Some(a_sym) = symbol(system, nodes, alias)?
                    {
                        target = a_sym;
                        c = next(system, nodes, alias)?;
                    } else {
                        c = next(system, nodes, nx)?;
                    }
                } else {
                    c = nx;
                }
                let raw = target.get();
                let mut dot = raw.len();
                while dot > 0 && raw[dot - 1] != b'.' {
                    dot -= 1;
                }
                if Export::is_pascal_type(&raw[dot..]) {
                    let cn = self.cname(&target)?;
                    self.w(system, b"struct ")?;
                    self.w(system, cn.get())?;
                    self.w(system, b" { unsigned char _opaque; };\n")?;
                } else if Export::is_all_caps_const(&raw[dot..]) {
                    let cn = self.cname(&target)?;
                    self.w(system, b"extern const unsigned long ")?;
                    self.w(system, cn.get())?;
                    self.w(system, b";\n")?;
                }
            } else {
                c = next(system, nodes, c)?;
            }
        }
        Ok(())
    }

    pub fn other_form(
        &mut self,
        _system: &mut System,
        _nodes: &mut Nodes,
        w: &[u8],
    ) -> Result<(), Fault> {
        Err(self.uncovered(&[b"top-level `", w, b"`"]))
    }

    fn prelude(&mut self, system: &mut System) -> Result<(), Fault> {
        self.w(
            system,
            b"/* Exported from Cap LISP by cap-lang-cc export. */\n",
        )?;
        if self.cpp {
            self.w(
                system,
                b"#if __has_include(<memory>)\n#include <memory>\n#include <utility>\n#endif\n#if __has_include(<typeinfo>)\n#include <typeinfo>\n#endif\n",
            )?;
            if self.uses_type_traits {
                self.w(
                    system,
                    b"#if __has_include(<type_traits>)\n#include <type_traits>\n#endif\n",
                )?;
            }
            if self.uses_concepts {
                self.w(
                    system,
                    b"#if __has_include(<concepts>)\n#include <concepts>\n#endif\n",
                )?;
            }
            if self.uses_coroutines {
                self.w(
                    system,
                    b"#if __has_include(<coroutine>)\n#include <coroutine>\n#endif\n",
                )?;
            }
            if self.uses_str {
                self.w(
                    system,
                    b"typedef struct { const unsigned char *ptr; unsigned long len; } cap_str;\n",
                )?;
            }
        } else {
            if self.uses_complex {
                self.w(
                    system,
                    b"#if __has_include(<complex.h>)\n#include <complex.h>\n#endif\n#ifndef _Complex_I\n#define _Complex_I 1.0fi\n#endif\n",
                )?;
            }
            if self.uses_setjmp {
                self.w(
                    system,
                    b"#if __has_include(<setjmp.h>)\n#include <setjmp.h>\n#else\nextern int setjmp(void *);\nextern void longjmp(void *, int);\n#endif\n",
                )?;
            }
            if self.uses_fenv {
                self.w(
                    system,
                    b"#if __has_include(<fenv.h>)\n#include <fenv.h>\n#endif\n",
                )?;
            }
            if self.uses_stdarg {
                self.w(
                    system,
                    b"#if __has_include(<stdarg.h>)\n#include <stdarg.h>\n#endif\n",
                )?;
            }
            if self.uses_str {
                self.w(
                    system,
                    b"typedef struct { const unsigned char *ptr; unsigned long len; } cap_str;\n",
                )?;
            }
            if self.uses_cap_attrs {
                self.w(
                    system,
                    b"#if (defined(__STDC_VERSION__) && __STDC_VERSION__ >= 202311L) || defined(__CAP__)\n\
                      #define CAP_OWN [[cap::own]]\n\
                      #define CAP_LEASE_READ [[cap::lease(read)]]\n\
                      #define CAP_LEASE_WRITE [[cap::lease(write)]]\n\
                      #else\n\
                      #define CAP_OWN\n\
                      #define CAP_LEASE_READ\n\
                      #define CAP_LEASE_WRITE\n\
                      #endif\n",
                )?;
            }
        }
        if self.long == 8 {
            self.w(
                system,
                b"typedef unsigned long size_t;\ntypedef long ptrdiff_t;\n",
            )
        } else {
            self.w(
                system,
                b"typedef unsigned int size_t;\ntypedef int ptrdiff_t;\n",
            )
        }
    }

    fn scan_features(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        if index == NO_NODE {
            return Ok(());
        }
        if let Some(s) = symbol(system, nodes, index)? {
            let w = s.get();
            if w == b"complex"
                || w == b"imaginary"
                || w == b"complex-make"
                || w == b"complex-real"
                || w == b"complex-imag"
                || w == b"complex-conj"
                || w == b"complex-abs"
            {
                self.uses_complex = true;
            } else if w == b"setjmp" || w == b"longjmp" || w == b"jmp-buf" {
                self.uses_setjmp = true;
            } else if w == b"fe-get-round"
                || w == b"fe-set-round"
                || w == b"fe-test-except"
                || w == b"fe-clear-except"
            {
                self.uses_fenv = true;
            } else if w == b"va-start"
                || w == b"va-arg"
                || w == b"va-copy"
                || w == b"va-end"
                || w == b"va-list"
            {
                self.uses_stdarg = true;
            } else if w == b"own" || w == b"lease" {
                self.uses_cap_attrs = true;
            } else if w == b"std.is_integral_v"
                || w == b"std.is_signed_v"
                || w == b"std.is_floating_point_v"
                || w == b"std.declval"
            {
                self.uses_type_traits = true;
            } else if w == b"std.convertible_to" || w == b"satisfies" {
                self.uses_concepts = true;
            } else if w == b"co-await"
                || w == b"co-yield"
                || w == b"co-return"
                || w == b"coro-handle"
                || w == b"coro-resume"
                || w == b"coro-destroy"
                || w == b"coro-done?"
                || w == b"coro-promise"
                || w == b"std.suspend_always"
                || w == b"std.suspend_never"
                || w == b"std.coroutine_handle"
            {
                self.uses_coroutines = true;
            } else if !self.c_or_cpp_ns
                && (w == b"str"
                    || w == b"bytes"
                    || w == b"byte-array"
                    || w == b"subslice"
                    || w == b"slice"
                    || w == b"include-bytes")
            {
                self.uses_str = true;
            }
            return Ok(());
        }
        let n = get(system, nodes, index)?;
        if !self.c_or_cpp_ns && (n.kind == Atom::Bytes || n.kind == Atom::Text) {
            self.uses_str = true;
            return Ok(());
        }
        if n.kind != Atom::List || is_map(system, nodes, index)? {
            return Ok(());
        }
        if let Some(h) = head(system, nodes, index)?
            && (h.is(b"loc") || h.is(b"ns") || h.is(b"import"))
        {
            return Ok(());
        }
        let mut c = n.first;
        while c != NO_NODE {
            self.scan_features(system, nodes, c)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    fn c_variant(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        if is_map(system, nodes, part)? {
            part = next(system, nodes, part)?;
        }
        if !is_vector(system, nodes, part)? {
            return Err(self.uncovered(&[b"a `variant` without alternatives"]));
        }
        self.add_tag(&name, b"struct")?;
        let cname = self.cname(&name)?;
        let mut buf = [0u8; 2048];
        let mut len = 0usize;
        let mut spans = [(0usize, 0usize); 64];
        let mut count = 0usize;
        let mut any_payload = false;
        let mut at = first(system, nodes, part)?;
        while at != NO_NODE && count < 64 {
            let fields = next(system, nodes, at)?;
            if let Some(cs) = symbol(system, nodes, at)? {
                let cc = self.cname(&cs)?;
                let bytes = cc.get();
                if len + bytes.len() <= buf.len() {
                    buf[len..len + bytes.len()].copy_from_slice(bytes);
                    spans[count] = (len, len + bytes.len());
                    len += bytes.len();
                    count += 1;
                }
                if self.variant_case_count < 64 {
                    let mut full = Text::new();
                    full.put(cname.get());
                    full.put(b"_");
                    full.put(bytes);
                    if let Some(qn) = Name::from(full.get()) {
                        self.variant_cases[self.variant_case_count] = (cs, qn);
                        self.variant_case_count += 1;
                    }
                }
            }
            if fields != NO_NODE
                && is_vector(system, nodes, fields)?
                && first(system, nodes, fields)? != NO_NODE
            {
                any_payload = true;
            }
            at = if fields != NO_NODE
                && (is_vector(system, nodes, fields)? || is_map(system, nodes, fields)?)
            {
                next(system, nodes, fields)?
            } else {
                fields
            };
        }
        self.write_walker_origin(system, b"variant")?;
        let mut slices: [&[u8]; 64] = [b""; 64];
        let mut i = 0;
        while i < count {
            slices[i] = &buf[spans[i].0..spans[i].1];
            i += 1;
        }
        if !self.capture
            && let Err(e) = adapt::emit_c_tagged_variant_header(
                system,
                &mut self.out,
                cname.get(),
                &slices[..count],
            )
        {
            return Err(Fault::window(e));
        }
        self.w(system, b"typedef struct ")?;
        self.w(system, cname.get())?;
        self.w(system, b" {\n    ")?;
        self.w(system, cname.get())?;
        self.w(system, b"_tag tag;\n")?;
        if any_payload {
            self.w(system, b"    union {\n")?;
            let mut at = first(system, nodes, part)?;
            while at != NO_NODE {
                let fields = next(system, nodes, at)?;
                if fields != NO_NODE
                    && is_vector(system, nodes, fields)?
                    && first(system, nodes, fields)? != NO_NODE
                    && let Some(cs) = symbol(system, nodes, at)?
                {
                    let cc = self.cname(&cs)?;
                    self.w(system, b"        struct {")?;
                    let mut f = first(system, nodes, fields)?;
                    while f != NO_NODE {
                        let ft = next(system, nodes, f)?;
                        let mut fd = Text::new();
                        if let Some(fn_sym) = symbol(system, nodes, f)? {
                            let fc = self.cname(&fn_sym)?;
                            if !fc.get().is_empty() && fc.get()[0].is_ascii_digit() {
                                fd.put(b"_");
                            }
                            fd.put(fc.get());
                        } else {
                            fd.put(b"_f");
                        }
                        self.w(system, b" ")?;
                        self.declare(system, nodes, ft, &fd)?;
                        self.w(system, b";")?;
                        let mut after = next(system, nodes, ft)?;
                        if is_map(system, nodes, after)? {
                            after = next(system, nodes, after)?;
                        }
                        f = after;
                    }
                    self.w(system, b" } ")?;
                    self.w(system, cc.get())?;
                    self.w(system, b";\n")?;
                }
                at = if fields != NO_NODE
                    && (is_vector(system, nodes, fields)? || is_map(system, nodes, fields)?)
                {
                    next(system, nodes, fields)?
                } else {
                    fields
                };
            }
            self.w(system, b"    } data;\n")?;
        }
        self.w(system, b"} ")?;
        self.w(system, cname.get())?;
        self.w(system, b";\n")
    }

    fn c_vtable(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        if is_map(system, nodes, part)? {
            part = next(system, nodes, part)?;
        }
        self.add_tag(&name, b"struct")?;
        let cname = self.cname(&name)?;
        self.write_walker_origin(system, b"vtable")?;
        self.w(system, b"typedef struct ")?;
        self.w(system, cname.get())?;
        self.w(system, b" {")?;
        if part != NO_NODE && is_vector(system, nodes, part)? {
            let mut s = first(system, nodes, part)?;
            let mut idx = 0i64;
            while s != NO_NODE {
                let mut slot_name = Text::new();
                if let Some(sn) = symbol(system, nodes, s)? {
                    let sc = self.cname(&sn)?;
                    slot_name.put(sc.get());
                } else {
                    slot_name.put(b"slot_");
                    slot_name.number(idx);
                }
                self.w(system, b" void (*")?;
                self.w(system, slot_name.get())?;
                self.w(system, b")(void *);")?;
                let nxt = next(system, nodes, s)?;
                s = if nxt != NO_NODE
                    && (is_map(system, nodes, nxt)? || head(system, nodes, nxt)?.is_some())
                {
                    next(system, nodes, nxt)?
                } else {
                    nxt
                };
                idx += 1;
            }
        }
        self.w(system, b" } ")?;
        self.w(system, cname.get())?;
        self.w(system, b";\n")
    }

    fn add_tag(&mut self, name: &Name, keyword: &'static [u8]) -> Result<(), Fault> {
        let mut k = 0;
        while k < self.tag_count {
            if self.tags[k].0 == *name {
                return Ok(());
            }
            k += 1;
        }
        if self.tag_count == TAGS {
            return Err(Fault::new(b"R010", b"more than 1024 records and unions"));
        }
        self.tags[self.tag_count] = (*name, keyword);
        self.tag_count += 1;
        Ok(())
    }

    pub(crate) fn is_tag(&self, name: &[u8]) -> bool {
        let mut k = 0;
        while k < self.tag_count {
            if self.tags[k].0.get() == name {
                return true;
            }
            k += 1;
        }
        false
    }

    pub fn c_type_name(&mut self, name: &Name) -> Result<Option<(&'static [u8], Name)>, Fault> {
        if let Some((keyword, tag)) = crate::typing::types::c_tag(name.get()) {
            let t = match Name::from(tag) {
                Some(t) => t,
                None => return Err(Fault::new(b"R010", b"a name too long")),
            };
            return Ok(Some((keyword, self.cname(&t)?)));
        }
        let mut k = 0;
        while k < self.tag_count {
            if self.tags[k].0 == *name {
                let keyword = self.tags[k].1;
                return Ok(Some((keyword, self.cname(name)?)));
            }
            k += 1;
        }
        let raw = name.get();
        let mut dot = raw.len();
        while dot > 0 && raw[dot - 1] != b'.' {
            dot -= 1;
        }
        if dot < raw.len() && raw[dot].is_ascii_uppercase() {
            return Ok(Some((b"struct", self.cname(name)?)));
        }
        Ok(None)
    }

    fn record(&mut self, system: &mut System, nodes: &mut Nodes, union: bool) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        let mut packed = false;
        let mut pack_n = NO_NODE;
        let mut align = NO_NODE;
        let mut typedef = false;
        let mut bases = NO_NODE;
        let mut single_base = NO_NODE;
        if is_map(system, nodes, part)? {
            let p = lookup(system, nodes, part, b":packed")?;
            if p != NO_NODE {
                if get(system, nodes, p)?.kind == Atom::Integer {
                    pack_n = p;
                } else {
                    packed = true;
                }
            }
            let pk = lookup(system, nodes, part, b":pack")?;
            if pk != NO_NODE {
                pack_n = pk;
            }
            align = lookup(system, nodes, part, b":align")?;
            typedef = lookup(system, nodes, part, b":c/typedef")? != NO_NODE;
            bases = lookup(system, nodes, part, b":bases")?;
            single_base = lookup(system, nodes, part, b":base")?;
            part = next(system, nodes, part)?;
        }
        self.add_tag(&name, if union { b"union" } else { b"struct" })?;
        let (keyword, tag) = match self.c_type_name(&name)? {
            Some(k) => k,
            None => return Err(Fault::new(b"R010", b"a record not kept")),
        };
        if pack_n != NO_NODE {
            self.w(system, b"#pragma pack(push, ")?;
            self.raw(system, nodes, pack_n)?;
            self.w(system, b")\n")?;
        }
        self.w(system, keyword)?;
        self.w(system, b" ")?;
        self.w(system, tag.get())?;
        self.w(system, b" {")?;
        if !self.cpp && !union {
            if single_base != NO_NODE
                && let Some(bs) = symbol(system, nodes, single_base)?
            {
                let bc = self.cname(&bs)?;
                self.w(system, b" struct ")?;
                self.w(system, bc.get())?;
                self.w(system, b" __base_")?;
                self.w(system, bc.get())?;
                self.w(system, b";")?;
            }
            if bases != NO_NODE && is_vector(system, nodes, bases)? {
                let mut b_item = first(system, nodes, bases)?;
                while b_item != NO_NODE {
                    let b_sym = if let Some(s) = symbol(system, nodes, b_item)? {
                        Some(s)
                    } else if is_map(system, nodes, b_item)? {
                        let bt = lookup(system, nodes, b_item, b":type")?;
                        symbol(system, nodes, bt)?
                    } else {
                        let b0 = first(system, nodes, b_item)?;
                        symbol(system, nodes, b0)?
                    };
                    if let Some(bs) = b_sym {
                        let bc = self.cname(&bs)?;
                        self.w(system, b" struct ")?;
                        self.w(system, bc.get())?;
                        self.w(system, b" __base_")?;
                        self.w(system, bc.get())?;
                        self.w(system, b";")?;
                    }
                    b_item = next(system, nodes, b_item)?;
                }
            }
        }
        let mut f = first(system, nodes, part)?;
        while f != NO_NODE {
            let t = next(system, nodes, f)?;
            let mut d = Text::new();
            let fname = match symbol(system, nodes, f)? {
                Some(s) => s,
                None => return Err(self.uncovered(&[b"a field without a name"])),
            };
            let fc = self.cname(&fname)?;
            d.put(fc.get());
            self.w(system, b" ")?;
            let map = next(system, nodes, t)?;
            self.pending = self.const_mask(system, nodes, map, b":cpp/const")?;
            let r = self.declare(system, nodes, t, &d);
            self.pending = 0;
            r?;
            self.w(system, b";")?;
            let mut after = next(system, nodes, t)?;
            if is_map(system, nodes, after)? {
                after = next(system, nodes, after)?;
            }
            f = after;
        }
        self.w(system, b" }")?;
        if packed || align != NO_NODE {
            self.w(system, b" __attribute__((")?;
            if packed {
                self.w(system, b"packed")?;
            }
            if align != NO_NODE {
                if packed {
                    self.w(system, b", ")?;
                }
                self.w(system, b"aligned(")?;
                self.raw(system, nodes, align)?;
                self.w(system, b")")?;
            }
            self.w(system, b"))")?;
        }
        self.w(system, b";\n")?;
        if pack_n != NO_NODE {
            self.w(system, b"#pragma pack(pop)\n")?;
        }
        if typedef {
            self.w(system, b"typedef ")?;
            self.w(system, keyword)?;
            self.w(system, b" ")?;
            self.w(system, tag.get())?;
            self.w(system, b" ")?;
            self.w(system, tag.get())?;
            self.w(system, b";\n")?;
        }
        Ok(())
    }

    pub(crate) fn enumeration(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head_only: bool,
    ) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        let mut scoped = false;
        let mut fixed = false;
        if is_map(system, nodes, part)? {
            scoped = lookup(system, nodes, part, b":cpp/scoped")? != NO_NODE;
            fixed = lookup(system, nodes, part, b":cpp/fixed")? != NO_NODE;
            part = next(system, nodes, part)?;
        }
        let mut repr = NO_NODE;
        if part != NO_NODE && !is_vector(system, nodes, part)? {
            repr = part;
            part = next(system, nodes, part)?;
        }
        let tag = match crate::typing::types::c_tag(name.get()) {
            Some((_, t)) => Name::from(t),
            None => {
                let n = name.get();
                let mut dot = n.len();
                while dot > 0 && n[dot - 1] != b'.' {
                    dot -= 1;
                }
                Name::from(&n[dot..])
            }
        };
        let tag = match tag {
            Some(t) => self.cname(&t)?,
            None => return Err(Fault::new(b"R010", b"a name too long")),
        };
        if !is_vector(system, nodes, part)? {
            return Err(self.uncovered(&[b"an `enum` without its constants"]));
        }
        self.w(system, b"enum ")?;
        if scoped {
            self.w(system, b"class ")?;
        }
        self.w(system, tag.get())?;
        if fixed && repr != NO_NODE {
            self.w(system, b" : ")?;
            self.declare(system, nodes, repr, &Text::new())?;
        }
        if head_only {
            return Ok(());
        }
        self.w(system, b" {")?;
        let mut has_dot = false;
        let mut ni = 0;
        let nb = name.get();
        while ni < nb.len() {
            if nb[ni] == b'.' {
                has_dot = true;
                break;
            }
            ni += 1;
        }
        let prefix_enum = repr != NO_NODE && !scoped && !fixed && !has_dot;
        let mut c = first(system, nodes, part)?;
        while c != NO_NODE {
            let constant = match symbol(system, nodes, c)? {
                Some(n) => n,
                None => return Err(self.uncovered(&[b"an enumerator without a name"])),
            };
            let v = next(system, nodes, c)?;
            self.w(system, b" ")?;
            if prefix_enum {
                self.w(system, tag.get())?;
                self.w(system, b"_")?;
            }
            self.write_name(system, &constant)?;
            let implicit = match symbol(system, nodes, v)? {
                Some(u) => u.is(b"_"),
                None => false,
            };
            if !implicit {
                self.w(system, b" = ")?;
                self.expression(system, nodes, v)?;
            }
            self.w(system, b",")?;
            c = next(system, nodes, v)?;
        }
        self.w(system, b" }")
    }

    fn enum_opaque(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<bool, Fault> {
        let map = child(system, nodes, 0, 2)?;
        if !is_map(system, nodes, map)? {
            return Ok(false);
        }
        Ok(lookup(system, nodes, map, b":cpp/scoped")? != NO_NODE
            || lookup(system, nodes, map, b":cpp/fixed")? != NO_NODE)
    }

    fn keep_record(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        union: bool,
    ) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let saved = self.capture_start();
        let r = self.record(system, nodes, union);
        let range = self.capture_end(saved);
        r?;
        if self.kept_count == KEPT {
            return Err(Fault::new(
                b"R010",
                b"more than 1024 string literals and static locals",
            ));
        }
        self.kept[self.kept_count] = Kept {
            name: held(),
            local: name,
            start: range.0,
            length: range.1 - range.0,
        };
        self.kept_count += 1;
        self.held = true;
        Ok(())
    }

    pub fn place_held(
        &mut self,
        system: &mut System,
        f: &Name,
        places: usize,
    ) -> Result<(), Fault> {
        if !self.held {
            return Ok(());
        }
        self.held = false;
        let mark = held();
        let mut count = 0;
        let mut i = 0;
        while i < self.kept_count {
            let k = self.kept[i];
            if !k.local.is_empty() && (k.name == mark || (k.name == *f && !f.is_empty())) {
                count += 1;
            }
            i += 1;
        }
        let inside = !f.is_empty() && count <= places;
        let mut i = 0;
        while i < self.kept_count {
            if self.kept[i].name == mark {
                if inside {
                    self.kept[i].name = *f;
                } else {
                    let k = self.kept[i];
                    let mut copy = [0u8; 4096];
                    let n = if k.length > 4096 { 4096 } else { k.length };
                    copy[..n].copy_from_slice(&self.arena[k.start..k.start + n]);
                    self.w(system, &copy[..n])?;
                    self.kept[i].name = Name::new();
                }
            }
            i += 1;
        }
        Ok(())
    }

    fn constant(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let t = child(system, nodes, 0, 2)?;
        let v = next(system, nodes, t)?;
        if self.cpp && self.cpp_enumerator(system, nodes, &name, t, v)? {
            return Ok(());
        }
        if self.cpp {
            self.w(system, b"constexpr ")?;
            let mut d = Text::new();
            let c = self.cname(&name)?;
            d.put(c.get());
            self.declare(system, nodes, t, &d)?;
            self.w(system, b" = ")?;
            self.expression(system, nodes, v)?;
            return self.w(system, b";\n");
        }
        if let Some(s) = symbol(system, nodes, t)?
            && s.is(b"i32")
        {
            self.w(system, b"enum { ")?;
            self.write_name(system, &name)?;
            self.w(system, b" = ")?;
            self.expression(system, nodes, v)?;
            return self.w(system, b" };\n");
        }
        self.w(system, b"static const ")?;
        let mut d = Text::new();
        let c = self.cname(&name)?;
        d.put(c.get());
        self.declare(system, nodes, t, &d)?;
        self.w(system, b" = ")?;
        self.expression(system, nodes, v)?;
        self.w(system, b";\n")
    }

    fn attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        before: bool,
    ) -> Result<bool, Fault> {
        if map == NO_NODE {
            return Ok(false);
        }
        let mut k = first(system, nodes, map)?;
        let mut open = false;
        while k != NO_NODE {
            let v = next(system, nodes, k)?;
            let key = match symbol(system, nodes, k)? {
                Some(s) => s,
                None => Name::new(),
            };
            let kw = key.get();
            if before {
                if kw == b":private" {
                    self.w(system, b"static ")?;
                }
                if kw == b":cpp/inline" {
                    self.w(system, b"inline ")?;
                }
                if kw == b":const"
                    && self.cpp
                    && lookup(system, nodes, map, b":cpp/constexpr")? == NO_NODE
                {
                    self.w(system, b"constexpr ")?;
                }
                if kw == b":cpp/constexpr" {
                    let mut b = [0u8; 16];
                    if let Some(len) = crate::typing::source::bytes(system, nodes, v, &mut b)? {
                        self.w(system, &b[..len])?;
                        self.w(system, b" ")?;
                    }
                }
            } else {
                let mut piece = Text::new();
                match kw {
                    b":inline" => {
                        if let Some(s) = symbol(system, nodes, v)? {
                            piece.put(if s.is(b":always") {
                                b"always_inline"
                            } else {
                                b"noinline"
                            });
                        }
                    }
                    b":used" | b":weak" | b":naked" | b":noreturn" | b":cold" | b":hot" => {
                        piece.put(&kw[1..])
                    }
                    b":section" | b":alias" | b":align" => {
                        piece.put(if kw == b":align" {
                            b"aligned"
                        } else {
                            &kw[1..]
                        });
                        piece.put(b"(");
                    }
                    b":compartment" => piece.put(b"cheri_compartment("),
                    b":entry" => {}
                    b":static" | b":private" | b":const" | b":abi" | b":reads" | b":writes"
                    | b":retains" | b":frees" | b":returns" | b":result-size"
                    | b":zero-terminated" | b":nullable" | b":variadic" | b":repr"
                    | b":noexcept" | b":async" | b":gen" | b":unsafe" | b":allocates"
                    | b":acquires" | b":releases" | b":destructor" | b":allow" | b":doc"
                    | b":regions" | b":derive" | b":cfg" | b":must_use" => {}
                    _ if kw.starts_with(b":cpp/") || kw.starts_with(b":rust/") => {}
                    _ => return Err(self.uncovered(&[b"attribute `", kw, b"`"])),
                }
                if piece.length > 0 {
                    self.w(system, if open { b", " } else { b" __attribute__((" })?;
                    open = true;
                    self.w(system, piece.get())?;
                    if piece.get()[piece.length - 1] == b'(' {
                        self.raw(system, nodes, v)?;
                        self.w(system, b")")?;
                    }
                }
            }
            k = next(system, nodes, v)?;
        }
        if open {
            self.w(system, b"))")?;
        }
        Ok(open)
    }

    fn prototype(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        foreign: bool,
    ) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        let mut map = NO_NODE;
        if is_map(system, nodes, part)? {
            map = part;
            part = next(system, nodes, part)?;
        }
        let params = part;
        let result = next(system, nodes, params)?;
        let variadic = map != NO_NODE && lookup(system, nodes, map, b":variadic")? != NO_NODE;
        self.cpp_linkage(system, nodes, &name, map)?;
        if foreign && map != NO_NODE {
            self.w(system, b"/* ")?;
            self.raw(system, nodes, map)?;
            self.w(system, b" */\n")?;
        }
        if map != NO_NODE && !foreign {
            self.attributes(system, nodes, map, true)?;
        }
        let saved = self.capture_start();
        let r = self.signature(system, nodes, &name, params, result, variadic);
        let range = self.capture_end(saved);
        r?;
        let mut copy = [0u8; 1024];
        let n = range.1 - range.0;
        if n > 1024 {
            return Err(Fault::new(b"R010", b"a prototype too long"));
        }
        copy[..n].copy_from_slice(&self.arena[range.0..range.1]);
        if self.prototype_count < PROTOTYPES {
            self.prototypes[self.prototype_count] = Kept {
                name,
                local: Name::new(),
                start: range.0,
                length: n,
            };
            self.prototype_count += 1;
        } else {
            self.arena_length = range.0;
        }
        self.w(system, &copy[..n])?;
        if self.cpp && map != NO_NODE {
            self.cpp_trailing_clause(system, nodes)?;
        }
        if map != NO_NODE {
            self.attributes(system, nodes, map, false)?;
        }
        if !foreign && !self.cpp {
            self.access_attributes(system, nodes, params)?;
        }
        self.w(system, b";\n")
    }

    fn access_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
    ) -> Result<(), Fault> {
        let mut p = first(system, nodes, params)?;
        let mut i = 1;
        while p != NO_NODE {
            let t = next(system, nodes, p)?;
            let mut after = next(system, nodes, t)?;
            if is_map(system, nodes, after)? {
                let by = lookup(system, nodes, after, b":counted-by")?;
                if by != NO_NODE {
                    let mut size = 0;
                    let mut one = false;
                    if let Some(n) = symbol(system, nodes, by)? {
                        size = parameter_number(system, nodes, params, &n)?;
                    } else {
                        one = literal(system, nodes, by)? == Some(1);
                    }
                    if size > 0 || one {
                        let ro = is_head(system, nodes, t, b"slice")?;
                        let mut attr = Text::new();
                        attr.put(if ro {
                            b" __attribute__((access(read_only, "
                        } else {
                            b" __attribute__((access(read_write, "
                        });
                        attr.number(i);
                        if size > 0 {
                            attr.put(b", ");
                            attr.number(size);
                        }
                        attr.put(b")))");
                        self.w(system, attr.get())?;
                    }
                }
                after = next(system, nodes, after)?;
            }
            p = after;
            i += 1;
        }
        Ok(())
    }

    pub fn parameter_list(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut p: u32,
        d: &mut Text,
    ) -> Result<usize, Fault> {
        let mut i = 0;
        while p != NO_NODE {
            let t = next(system, nodes, p)?;
            if i > 0 {
                d.put(b", ");
            }
            let pname = match symbol(system, nodes, p)? {
                Some(s) => s,
                None => return Err(self.uncovered(&[b"a parameter without a name"])),
            };
            let mut pd = Text::new();
            if !(self.cpp && pname.is(b"_")) {
                let pc = self.cname(&pname)?;
                pd.put(pc.get());
                if self.cpp
                    && (is_head(system, nodes, t, b"lease")? || is_head(system, nodes, t, b"rref")?)
                {
                    self.cpp_lease(pname);
                }
            }
            let saved = self.capture_start();
            let map = next(system, nodes, t)?;
            self.pending = self.const_mask(system, nodes, map, b":cpp/const")?;
            let r = self.declare(system, nodes, t, &pd);
            self.pending = 0;
            let range = self.capture_end(saved);
            r?;
            d.put(&self.arena[range.0..range.1]);
            self.arena_length = range.0;
            self.cpp_default_argument(system, nodes, map, d)?;
            let mut after = next(system, nodes, t)?;
            if is_map(system, nodes, after)? {
                after = next(system, nodes, after)?;
            }
            p = after;
            i += 1;
        }
        Ok(i)
    }

    fn signature(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        params: u32,
        result: u32,
        variadic: bool,
    ) -> Result<(), Fault> {
        if self.cpp_signature(system, nodes, name, params, result)? {
            return Ok(());
        }
        let mut d = Text::new();
        let c = self.cname(name)?;
        d.put(c.get());
        d.put(b"(");
        let p = first(system, nodes, params)?;
        let i = self.parameter_list(system, nodes, p, &mut d)?;
        if variadic {
            d.put(if i > 0 { b", ..." } else { b"..." });
        } else if i == 0 {
            d.put(b"void");
        }
        d.put(b")");
        if d.full {
            return Err(Fault::new(b"R010", b"a signature too long"));
        }
        self.pending = self.result_const(system, nodes, params)?;
        let r = self.declare(system, nodes, result, &d);
        self.pending = 0;
        r
    }

    fn alias(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        let mut weak = false;
        if is_map(system, nodes, part)? {
            weak = lookup(system, nodes, part, b":weak")? != NO_NODE;
            part = next(system, nodes, part)?;
        }
        let target = match symbol(system, nodes, part)? {
            Some(s) => s,
            None => return Err(self.uncovered(&[b"a `defalias` without a target"])),
        };
        let mut i = 0;
        let mut found = KEPT;
        while i < self.prototype_count {
            if self.prototypes[i].name == target {
                found = i;
            }
            i += 1;
        }
        if found == KEPT {
            return Err(self.uncovered(&[
                b"an alias of `",
                target.get(),
                b"`, not a function of this file",
            ]));
        }
        let p = self.prototypes[found];
        let tc = self.cname(&target)?;
        let hc = self.cname(&name)?;
        let text = &self.arena[p.start..p.start + p.length];
        let mut out = Text::new();
        let t = tc.get();
        let mut at = 0;
        let mut done = false;
        while at < text.len() {
            if !done
                && at + t.len() < text.len()
                && &text[at..at + t.len()] == t
                && text[at + t.len()] == b'('
                && (at == 0 || !word(text[at - 1]))
            {
                out.put(hc.get());
                at += t.len();
                done = true;
            } else {
                out.put(&text[at..at + 1]);
                at += 1;
            }
        }
        self.w(system, out.get())?;
        self.w(system, b" __attribute__((")?;
        if weak {
            self.w(system, b"weak, ")?;
        }
        self.w(system, b"alias(\"")?;
        self.w(system, tc.get())?;
        self.w(system, b"\")));\n")
    }

    fn global(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        let mut map = NO_NODE;
        if is_map(system, nodes, part)? {
            map = part;
            part = next(system, nodes, part)?;
        }
        let t = part;
        let init = next(system, nodes, t)?;
        let w = name.get();
        let string = w.len() > 4 && &w[..4] == b"str." && map != NO_NODE;
        let mut dot = 0;
        while dot < w.len() && w[dot] != b'.' {
            dot += 1;
        }
        let local = !string
            && dot > 0
            && dot < w.len()
            && map != NO_NODE
            && lookup(system, nodes, map, b":static")? != NO_NODE;
        if string {
            if self.first {
                return self.keep_string(system, nodes, &name, init);
            }
            return Ok(());
        }
        if local {
            if self.first {
                self.pending = self.const_mask(system, nodes, map, b":cpp/const")?;
                let r = self.keep_static(system, nodes, &name, dot, t, init);
                self.pending = 0;
                return r;
            }
            return Ok(());
        }
        if !self.in_generic_body() {
            self.after_function = true;
        }
        if self.first {
            if t != NO_NODE
                && is_head(system, nodes, t, b"volatile")?
                && self.volatile_count < self.volatiles.len()
            {
                self.volatiles[self.volatile_count] = name;
                self.volatile_count += 1;
            }
            return Ok(());
        }
        self.attributes(system, nodes, map, true)?;
        let mut d = Text::new();
        let c = self.cname(&name)?;
        d.put(c.get());
        self.pending = self.const_mask(system, nodes, map, b":cpp/const")?;
        let r = self.declare(system, nodes, t, &d);
        self.pending = 0;
        r?;
        self.attributes(system, nodes, map, false)?;
        if self.cpp
            && symbol(system, nodes, t)?.is_some()
            && is_head(system, nodes, init, b"make")?
            && child(system, nodes, init, 2)? == NO_NODE
        {
            return self.w(system, b";\n");
        }
        let name_node = child(system, nodes, 0, 1)?;
        let is_const = is_head(system, nodes, name_node, b"meta")?
            || (map != NO_NODE && lookup(system, nodes, map, b":const")? != NO_NODE);
        if !is_const && is_head(system, nodes, init, b"repeat")? {
            let val = child(system, nodes, init, 2)?;
            if self.is_zero_expr(system, nodes, val)? {
                return self.w(system, b";\n");
            }
        }
        self.w(system, b" = ")?;
        self.initializer(system, nodes, init)?;
        self.w(system, b";\n")
    }

    fn keep_string(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        init: u32,
    ) -> Result<(), Fault> {
        if !is_head(system, nodes, init, b"make")? {
            return Err(self.uncovered(&[b"a string global that is not `make`"]));
        }
        let saved = self.capture_start();
        let mut b = child(system, nodes, init, 2)?;
        let mut r = Ok(());
        while b != NO_NODE {
            let next_b = next(system, nodes, b)?;
            let n = get(system, nodes, b)?;
            if n.kind != Atom::Integer {
                r = Err(self.uncovered(&[b"a string global of values that are not bytes"]));
                break;
            }
            let v = match crate::typing::source::literal(system, nodes, b)? {
                Some(v) => v,
                None => 0,
            };
            if next_b != NO_NODE {
                let mut esc = [0u8; 4];
                let k = string_byte(Language::C, v as u8, &mut esc);
                if let Err(e) = self.w(system, &esc[..k]) {
                    r = Err(e);
                    break;
                }
            }
            b = next_b;
        }
        let range = self.capture_end(saved);
        r?;
        if self.kept_count == KEPT {
            return Err(Fault::new(
                b"R010",
                b"more than 1024 string literals and static locals",
            ));
        }
        self.kept[self.kept_count] = Kept {
            name: *name,
            local: Name::new(),
            start: range.0,
            length: range.1 - range.0,
        };
        self.kept_count += 1;
        Ok(())
    }

    fn keep_static(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        dot: usize,
        t: u32,
        init: u32,
    ) -> Result<(), Fault> {
        let w = name.get();
        let f = match Name::from(&w[..dot]) {
            Some(n) => n,
            None => return Err(Fault::new(b"R010", b"a name too long")),
        };
        let l = match Name::from(&w[dot + 1..]) {
            Some(n) => n,
            None => return Err(Fault::new(b"R010", b"a name too long")),
        };
        let saved = self.capture_start();
        let mut d = Text::new();
        d.put(l.get());
        let mut r = self.w(system, b"static ");
        if r.is_ok() {
            r = self.declare(system, nodes, t, &d);
        }
        if r.is_ok() {
            r = self.w(system, b" = ");
        }
        if r.is_ok() {
            r = self.initializer(system, nodes, init);
        }
        if r.is_ok() {
            r = self.w(system, b";");
        }
        let range = self.capture_end(saved);
        r?;
        if self.kept_count == KEPT {
            return Err(Fault::new(
                b"R010",
                b"more than 1024 string literals and static locals",
            ));
        }
        self.kept[self.kept_count] = Kept {
            name: f,
            local: l,
            start: range.0,
            length: range.1 - range.0,
        };
        self.kept_count += 1;
        Ok(())
    }

    pub fn string_of(&self, name: &Name) -> Option<Kept> {
        let mut i = 0;
        while i < self.kept_count {
            if self.kept[i].name == *name && self.kept[i].local.is_empty() {
                return Some(self.kept[i]);
            }
            i += 1;
        }
        None
    }

    fn defun(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = name_at(system, nodes, 0, 1)?;
        let mut part = child(system, nodes, 0, 2)?;
        let mut map = NO_NODE;
        if is_map(system, nodes, part)? {
            map = part;
            part = next(system, nodes, part)?;
        }
        let params = part;
        let result = next(system, nodes, params)?;
        let body = next(system, nodes, result)?;
        self.function = name;
        self.flat = NO_NODE;
        self.deferred_count = 0;
        self.flat_binding_count = 0;
        self.bound_count = 0;
        self.param_count = 0;
        self.rename_count = 0;
        self.slice_count = 0;
        if !self.cpp {
            self.lease_count = 0;
        }
        let mut p = first(system, nodes, params)?;
        while p != NO_NODE {
            let t = next(system, nodes, p)?;
            if let Some(s) = symbol(system, nodes, p)? {
                if self.param_count < 64 {
                    self.params[self.param_count] = s;
                    self.param_count += 1;
                }
                if !self.cpp
                    && self.lease_count < 64
                    && let Some(th) = head(system, nodes, t)?
                    && (th.is(b"lease") || th.is(b"own") || th.is(b"ptr"))
                {
                    self.leases[self.lease_count] = s;
                    self.lease_count += 1;
                }
                if !self.c_or_cpp_ns && self.slice_count < 32 {
                    let is_sl = match symbol(system, nodes, t)? {
                        Some(ts) => ts.is(b"str"),
                        None => match head(system, nodes, t)? {
                            Some(th) => th.is(b"slice") || th.is(b"slice-mut") || th.is(b"str"),
                            None => false,
                        },
                    };
                    if is_sl {
                        self.slices[self.slice_count] = s;
                        self.slice_count += 1;
                    }
                }
            }
            let mut after = next(system, nodes, t)?;
            if is_map(system, nodes, after)? {
                after = next(system, nodes, after)?;
            }
            p = after;
        }
        self.cpp_linkage(system, nodes, &name, map)?;
        if self.attributes(system, nodes, map, false)? {
            self.w(system, b" ")?;
        }
        let variadic = map != NO_NODE && lookup(system, nodes, map, b":variadic")? != NO_NODE;
        self.attributes(system, nodes, map, true)?;
        self.signature(system, nodes, &name, params, result, variadic)?;
        self.cpp_trailing_clause(system, nodes)?;
        self.w(system, b" {\n")?;
        let mut statics = 0;
        let mut i = 0;
        while i < self.kept_count {
            if self.kept[i].name == name && !self.kept[i].local.is_empty() {
                statics += 1;
            }
            i += 1;
        }
        let mut places = 0;
        let mut c = body;
        while c != NO_NODE {
            places += self.empty_begins(system, nodes, c)?;
            c = next(system, nodes, c)?;
        }
        self.next_kept = 0;
        self.statics_at_places = statics > 0 && places >= statics;
        if statics > 0 && !self.statics_at_places {
            while self.next_static_index() < KEPT {
                self.next_static(system)?;
                self.w(system, b"\n")?;
            }
        }
        let returns = match symbol(system, nodes, result)? {
            Some(s) => !s.is(b"unit") && !s.is(b"never") && !s.is(b"void"),
            None => true,
        };
        let saved_volatiles = self.volatile_count;
        self.items(system, nodes, body, true, returns)?;
        self.volatile_count = saved_volatiles;
        self.w(system, b"}\n")?;
        self.function = Name::new();
        self.statics_at_places = false;
        Ok(())
    }

    fn next_static_index(&self) -> usize {
        let mut i = self.next_kept;
        while i < self.kept_count {
            if self.kept[i].name == self.function && !self.kept[i].local.is_empty() {
                return i;
            }
            i += 1;
        }
        KEPT
    }

    pub fn next_static(&mut self, system: &mut System) -> Result<(), Fault> {
        let i = self.next_static_index();
        if i == KEPT {
            return self.w(system, b";");
        }
        self.next_kept = i + 1;
        let k = self.kept[i];
        let mut copy = [0u8; 4096];
        let n = if k.length > 4096 { 4096 } else { k.length };
        copy[..n].copy_from_slice(&self.arena[k.start..k.start + n]);
        self.w(system, &copy[..n])
    }

    pub fn empty_begins(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<usize, Fault> {
        let n = get(system, nodes, index)?;
        if n.kind != Atom::List {
            return Ok(0);
        }
        let f = first(system, nodes, index)?;
        if f == NO_NODE {
            return Ok(0);
        }
        if let Some(h) = symbol(system, nodes, f)? {
            if h.is(b"begin") && next(system, nodes, f)? == NO_NODE {
                return Ok(1);
            }
            if !(h.is(b"begin")
                || is_mut_let(system, nodes, index)?
                || h.is(b"if")
                || h.is(b"while")
                || h.is(b"loop")
                || h.is(b"switch")
                || h.is(b"case")
                || h.is(b"default")
                || h.is(b"tagbody"))
            {
                return Ok(0);
            }
        }
        let mut total = 0;
        let mut c = next(system, nodes, f)?;
        if symbol(system, nodes, f)? == Name::from(b"loop") {
            return self.empty_begins(system, nodes, c);
        }
        while c != NO_NODE {
            total += self.empty_begins(system, nodes, c)?;
            c = next(system, nodes, c)?;
        }
        Ok(total)
    }
}

fn held() -> Name {
    match Name::from(b" held") {
        Some(n) => n,
        None => Name::new(),
    }
}

pub fn name_at(system: &mut System, nodes: &mut Nodes, index: u32, n: u32) -> Result<Name, Fault> {
    let c = child(system, nodes, index, n)?;
    match symbol(system, nodes, c)? {
        Some(s) => Ok(s),
        None => Err(Fault::new(b"X005", b"export: a form without a name")),
    }
}

pub fn text_of(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    out: &mut [u8],
) -> Result<usize, Fault> {
    let n = get(system, nodes, index)?;
    let mut k = 0;
    while (k as u64) < n.length && k < out.len() {
        out[k] = match nodes.source_byte(system, n.start.offset + k as u64) {
            Ok(b) => b,
            Err(e) => return Err(lisp(e)),
        };
        k += 1;
    }
    Ok(k)
}

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub fn vector(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Fault> {
    is_vector(system, nodes, index)
}

fn parameter_number(
    system: &mut System,
    nodes: &mut Nodes,
    params: u32,
    name: &Name,
) -> Result<i64, Fault> {
    let mut p = first(system, nodes, params)?;
    let mut i = 1;
    while p != NO_NODE {
        if let Some(n) = symbol(system, nodes, p)?
            && n == *name
        {
            return Ok(i);
        }
        let t = next(system, nodes, p)?;
        let mut after = next(system, nodes, t)?;
        if is_map(system, nodes, after)? {
            after = next(system, nodes, after)?;
        }
        p = after;
        i += 1;
    }
    Ok(0)
}
