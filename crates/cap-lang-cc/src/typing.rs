// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod atomics;
pub mod builtins;
pub mod cheriot;
pub mod contract;
pub mod contracts;
pub mod declarations;
pub mod fault;
pub mod pass;
pub mod passes;
pub mod source;
pub mod types;

pub(crate) mod cpp;
mod emit;
mod expressions;
mod forms;
mod gnu;
mod inline;
mod reach;
mod records;
mod state;
mod statements;

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::hash_index::{HashIndex, hash_bytes};
use cap_common::window::output::Output;
use cap_infer::text::{Name, ShortName, Text};

use crate::typing::declarations::Declarations;
use crate::typing::fault::Fault;
use crate::typing::source::{get, lisp};
use crate::typing::state::{
    ACCESSES, CALLEES, CALLEE_ATTRS, CALLEE_NAME, CONST_SLOTS, DECLARED_ACCESSES,
    DEFERRED_EXTERNS, Flags, INLINE_TEMPLATES, InlineSpec, InlineTemplate, JUMPS, Jump, LEFT_OUT,
    LOCALS, Local, MAX_SPECS, NESTING, NOTES, NO_BODY, Note, PENDING, Place, REACH, REACH_BUCKETS,
    REACH_DTORS, REACH_TYPE_USES, REACH_USES,
};
use crate::typing::types::{Kind, Target, Types, VOID};

pub struct Typing {
    types: Types,
    decls: Declarations,
    flags: Flags,
    out: Output,
    record_index: HashIndex,
    record_indexed_count: u32,
    named_record_index: HashIndex,
    pending: [u8; PENDING],
    pending_length: usize,
    deferred: u32,
    nested: [u8; PENDING],
    nested_length: usize,
    ahead: u8,
    deduce: bool,
    access: [(u32, Name); ACCESSES],
    access_count: usize,
    declaring: [u8; 256],
    asm_label: Text,
    declaring_length: usize,
    global_regs: [(ShortName, ShortName); 16],
    global_reg_count: usize,
    current_record: Name,
    in_constexpr_global: bool,
    callee_names: [[u8; CALLEE_NAME]; CALLEES],
    callee_name_lengths: [usize; CALLEES],
    callee_attrs: [[u8; CALLEE_ATTRS]; CALLEES],
    callee_attr_lengths: [usize; CALLEES],
    callee_count: usize,
    reach_hashes: [u64; REACH],
    reach_buckets: [u16; REACH_BUCKETS],
    reach_seen: [u16; REACH],
    reach_type_seen: [u16; crate::typing::types::TYPES],
    reach_epoch: u16,
    reach_static: [bool; REACH],
    reach_root: [bool; REACH],
    reach_real_defn: [bool; REACH],
    reach_used: [bool; REACH],
    reach_count: usize,
    reach_uses: [(u16, u16); REACH_USES],
    reach_use_count: usize,
    reach_type_uses: [(u16, u16); REACH_TYPE_USES],
    reach_type_use_count: usize,
    type_flags: [u8; crate::typing::types::TYPES],
    reach_dtor_rec: [u64; REACH_DTORS],
    reach_dtor_fn: [u64; REACH_DTORS],
    reach_dtor_count: usize,
    reach_full: bool,
    reach_body: u16,
    main_file: [u8; 1024],
    main_length: usize,
    left_out: [[u8; CALLEE_NAME]; LEFT_OUT],
    left_out_lengths: [usize; LEFT_OUT],
    left_out_count: usize,
    notes: [Note; NOTES],
    note_count: usize,
    declared_access: [(Name, u32, u32); DECLARED_ACCESSES],
    declared_access_count: usize,
    quiet: bool,
    locals: [Local; LOCALS],
    local_count: usize,
    jumps: [Jump; JUMPS],
    jump_count: usize,
    function: Name,
    result: u32,
    body: u32,
    current_scope: u32,
    counter: u32,
    strings: u32,
    flat: bool,
    function_flat: bool,
    hoisted: [Local; 512],
    hoisted_attrs: [u32; 512],
    hoisted_count: usize,
    hoisted_next: usize,
    static_local_names: [ShortName; 64],
    static_local_count: usize,
    local_labels: [(ShortName, ShortName); 32],
    local_label_count: usize,
    depth: u32,
    subst_node: u32,
    subst: Name,
    later: [u32; crate::typing::expressions::LATER],
    later_count: usize,
    message: [u8; 240],
    message_length: usize,
    file: [u8; 1024],
    file_length: usize,
    line: u32,
    column: u32,
    loc_pending: bool,
    in_comment: bool,
    pending_loc: [u8; 1200],
    pending_loc_len: usize,
    cpp: bool,
    cpp_consts: [(Name, [u8; CONST_SLOTS]); 8192],
    cpp_const_heads: [u16; 4096],
    cpp_const_next: [u16; 8192],
    cpp_const_count: usize,
    cpp_field_consts: [(u32, Name, u8); 2048],
    cpp_field_const_count: usize,
    deferred_externs: [(Name, Text, u32); DEFERRED_EXTERNS],
    deferred_extern_done: [bool; DEFERRED_EXTERNS],
    deferred_extern_count: usize,
    deferred_aliases: [(Name, Name, bool); 64],
    deferred_alias_count: usize,
    form_pos: u64,
    inline_templates: [InlineTemplate; INLINE_TEMPLATES],
    inline_template_count: usize,
    specs: [InlineSpec; MAX_SPECS],
    spec_count: usize,
    active_spec: u16,
    const_fns: [(u64, i64); 4096],
    const_fn_heads: [u16; 4096],
    const_fn_next: [u16; 4096],
    const_fn_count: usize,
    for_step_ne: (ShortName, ShortName, i128),
    strict_ice: bool,
}

impl Typing {
    pub fn add_global_reg(&mut self, name: ShortName, reg: ShortName) {
        let mut i = 0;
        while i < self.global_reg_count {
            if self.global_regs[i].0 == name {
                self.global_regs[i].1 = reg;
                return;
            }
            i += 1;
        }
        if self.global_reg_count < self.global_regs.len() {
            self.global_regs[self.global_reg_count] = (name, reg);
            self.global_reg_count += 1;
        }
    }

    pub fn build_record_index(&mut self, system: &mut System) -> Result<(), Fault> {
        if let Err(e) = self.record_index.clear(system) {
            return Err(Fault::window(e));
        }
        self.record_indexed_count = 0;
        self.sync_record_index(system)
    }

    pub fn checked(&self, t: u32, v: i128) -> Option<i128> {
        let e = self.types.get(t);
        if e.kind != Kind::Int && e.kind != Kind::Bool {
            return None;
        }
        let w = self.wrap(t, v);
        if e.signed && w != v { None } else { Some(w) }
    }

    pub fn deeper(&mut self) -> Result<(), Fault> {
        self.depth += 1;
        if self.depth > NESTING {
            return Err(Fault::new(
                b"R010",
                b"expressions or statements nested deeper than 256",
            ));
        }
        Ok(())
    }

    pub fn find_named_record(
        &mut self,
        system: &mut System,
        name: &[u8],
    ) -> Result<Option<u32>, Fault> {
        let h = hash_bytes(name);
        let mut probe = self.named_record_index.probe(h);
        let mut best_idx = usize::MAX;
        let mut best_ty: Option<u32> = None;
        loop {
            match self.named_record_index.probe_next(system, h, &mut probe) {
                Ok(Some((tag, val))) => {
                    let idx = tag as usize;
                    if self.types.record_name_at(idx) == name && idx < best_idx {
                        best_idx = idx;
                        best_ty = Some(val as u32);
                    }
                }
                Ok(None) => return Ok(best_ty),
                Err(err) => return Err(Fault::window(err)),
            }
        }
    }

    pub fn find_record_by_name(
        &mut self,
        system: &mut System,
        want: &[u8],
    ) -> Result<Option<u32>, Fault> {
        self.sync_record_index(system)?;
        let h = hash_bytes(want);
        let mut probe = self.record_index.probe(h);
        loop {
            match self.record_index.probe_next(system, h, &mut probe) {
                Ok(Some((_, val))) => {
                    let t = val as u32;
                    let mut rname = Text::new();
                    self.types.record_name(t, &mut rname);
                    if rname.get() == want {
                        return Ok(Some(t));
                    }
                }
                Ok(None) => return Ok(None),
                Err(err) => return Err(Fault::window(err)),
            }
        }
    }

    pub fn find_spelled_record(
        &mut self,
        system: &mut System,
        name: &[u8],
    ) -> Result<Option<u32>, Fault> {
        let h = hash_bytes(name);
        let mut probe = self.named_record_index.probe(h);
        let mut best_idx = usize::MAX;
        let mut best_ty: Option<u32> = None;
        loop {
            match self.named_record_index.probe_next(system, h, &mut probe) {
                Ok(Some((tag, val))) => {
                    let idx = tag as usize;
                    if self.types.record_name_at(idx) == name
                        && self.types.record_name_is_written(idx)
                        && idx < best_idx
                    {
                        best_idx = idx;
                        best_ty = Some(val as u32);
                    }
                }
                Ok(None) => return Ok(best_ty),
                Err(err) => return Err(Fault::window(err)),
            }
        }
    }

    pub fn finish(&mut self, system: &mut System) -> Result<(), Fault> {
        self.record_index.finish(system);
        self.named_record_index.finish(system);
        self.decls.finish(system);
        match self.out.finish(system) {
            Ok(_) => Ok(()),
            Err(e) => Err(Fault::window(e)),
        }
    }

    pub fn flush(&mut self, system: &mut System) -> Result<(), Fault> {
        let mut round = 0;
        while round < 2 {
            let n = if round == 1 {
                self.pending_length
            } else {
                self.nested_length
            };
            let mut at = 0;
            while at < n {
                let end = if n - at > 4096 { at + 4096 } else { n };
                let mut chunk = [0u8; 4096];
                if round == 1 {
                    chunk[..end - at].copy_from_slice(&self.pending[at..end]);
                } else {
                    chunk[..end - at].copy_from_slice(&self.nested[at..end]);
                }
                self.w(system, &chunk[..end - at])?;
                at = end;
            }
            round += 1;
        }
        self.pending_length = 0;
        self.nested_length = 0;
        Ok(())
    }

    pub fn global_reg(&self, name: &Name) -> Option<ShortName> {
        let mut i = 0;
        while i < self.global_reg_count {
            if self.global_regs[i].0.get() == name.get() {
                return Some(self.global_regs[i].1);
            }
            i += 1;
        }
        None
    }

    pub fn mark_record_name_written(
        &mut self,
        system: &mut System,
        name: &[u8],
    ) -> Result<(), Fault> {
        let h = hash_bytes(name);
        let mut probe = self.named_record_index.probe(h);
        loop {
            match self.named_record_index.probe_next(system, h, &mut probe) {
                Ok(Some((tag, _))) => {
                    let idx = tag as usize;
                    if self.types.record_name_at(idx) == name {
                        self.types.set_record_name_written(idx);
                    }
                }
                Ok(None) => return Ok(()),
                Err(err) => return Err(Fault::window(err)),
            }
        }
    }

    pub fn misplaced(&mut self, parts: &[&[u8]]) -> Fault {
        self.set_message(parts);
        Fault::new(b"E002", b"")
    }

    pub fn name_record(
        &mut self,
        system: &mut System,
        name: &[u8],
        t: u32,
    ) -> Result<bool, Fault> {
        let k = self.types.get(t).kind;
        if k != Kind::Record && k != Kind::Union {
            return Ok(false);
        }
        if self.find_named_record(system, name)? == Some(t) {
            return Ok(true);
        }
        let idx = match self.types.add_record_name(name, t)? {
            Some(i) => i,
            None => return Ok(false),
        };
        let h = hash_bytes(name);
        if let Err(err) = self
            .named_record_index
            .insert(system, h, idx as u64, t as u64)
        {
            return Err(Fault::window(err));
        }
        Ok(true)
    }

    pub fn null(&mut self, system: &mut System, _t: u32) -> Result<(), Fault> {
        self.w(system, b"nil")
    }

    pub fn number(&mut self, system: &mut System, v: i128) -> Result<(), Fault> {
        let mut digits = [0u8; 48];
        let mut n = 0;
        let mut x = v.unsigned_abs();
        loop {
            digits[47 - n] = b'0' + (x % 10) as u8;
            n += 1;
            x /= 10;
            if x == 0 {
                break;
            }
        }
        if v < 0 {
            n += 1;
            digits[48 - n] = b'-';
        }
        let mut copy = [0u8; 48];
        copy[..n].copy_from_slice(&digits[48 - n..]);
        self.w(system, &copy[..n])
    }

    pub fn raw(&mut self, system: &mut System, nodes: &mut Nodes, index: u32) -> Result<(), Fault> {
        self.raw_from(system, nodes, index, 0)
    }

    pub fn raw_from(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        start: u64,
    ) -> Result<(), Fault> {
        let n = get(system, nodes, index)?;
        let mut buffer = [0u8; 256];
        let mut at = start;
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

    pub fn resolve_label(&self, name: &Name) -> ShortName {
        if let Some(s) = name.short() {
            let mut i = self.local_label_count;
            while i > 0 {
                i -= 1;
                if self.local_labels[i].0 == s {
                    return self.local_labels[i].1;
                }
            }
            return s;
        }
        ShortName::new()
    }

    pub fn set_declaring(&mut self, name: &[u8]) {
        if name.len() <= self.declaring.len() {
            self.declaring[..name.len()].copy_from_slice(name);
            self.declaring_length = name.len();
        } else {
            self.declaring_length = 0;
        }
    }

    pub fn short(&self, n: &Name) -> Result<ShortName, Fault> {
        match n.short() {
            Some(s) => Ok(s),
            None => Err(Fault::new(
                b"R010",
                b"a local, label or record name longer than 64 bytes",
            )),
        }
    }

    pub fn spell(&mut self, system: &mut System, t: u32) -> Result<(), Fault> {
        let mut text = Text::new();
        self.types.spell(t, &mut text);
        if text.full {
            return Err(Fault::new(b"R010", b"a type too long to write"));
        }
        self.w(system, text.get())
    }

    pub fn tag(&mut self, prefix: &[u8], suffix: &[u8]) -> ShortName {
        self.counter += 1;
        let mut t = Text::new();
        t.put(prefix);
        t.put(b".");
        t.number(self.counter as i64);
        t.put(suffix);
        match ShortName::from(t.get()) {
            Some(n) => n,
            None => ShortName::new(),
        }
    }

    pub fn uncovered(&mut self, parts: &[&[u8]]) -> Fault {
        self.set_message(parts);
        Fault::new(b"X005", b"")
    }

    pub fn w(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Fault> {
        if self.quiet
            || (self.ahead == 1 && self.deferred == 0)
            || (self.ahead == 2 && self.deferred > 0)
        {
            return Ok(());
        }
        if self.deferred == 1 {
            if self.pending_length + bytes.len() > PENDING {
                return Err(Fault::new(
                    b"R010",
                    b"more than 64 KiB of string literals and externs for one form",
                ));
            }
            self.pending[self.pending_length..self.pending_length + bytes.len()]
                .copy_from_slice(bytes);
            self.pending_length += bytes.len();
            return Ok(());
        }
        if self.deferred > 1 {
            if self.nested_length + bytes.len() > PENDING {
                return Err(Fault::new(
                    b"R010",
                    b"more than 64 KiB of string literals and externs for one form",
                ));
            }
            self.nested[self.nested_length..self.nested_length + bytes.len()]
                .copy_from_slice(bytes);
            self.nested_length += bytes.len();
            return Ok(());
        }
        if !self.in_comment && bytes.starts_with(b";;") {
            self.in_comment = !bytes.ends_with(b"\n");
        } else if self.in_comment {
            if bytes.ends_with(b"\n") {
                self.in_comment = false;
            }
        } else if self.loc_pending && !bytes.is_empty() {
            self.loc_pending = false;
            if let Err(e) = self
                .out
                .write(system, &self.pending_loc[..self.pending_loc_len])
            {
                return Err(Fault::window(e));
            }
        }
        match self.out.write(system, bytes) {
            Ok(()) => Ok(()),
            Err(e) => Err(Fault::window(e)),
        }
    }

    pub fn wrap(&self, t: u32, v: i128) -> i128 {
        let e = self.types.get(t);
        if e.kind == Kind::Bool {
            return (v != 0) as i128;
        }
        let bits = if e.intcap {
            self.types.target.long * 8
        } else {
            e.size * 8
        };
        if bits >= 128 {
            return v;
        }
        let m = (1i128 << bits) - 1;
        let u = v & m;
        if e.signed && u >> (bits - 1) == 1 {
            u - (1i128 << bits)
        } else {
            u
        }
    }

    pub fn zero(&mut self, system: &mut System, t: u32) -> Result<(), Fault> {
        let e = self.types.get(t);
        if e.enumeration {
            self.w(system, b"(cast ")?;
            self.spell(system, t)?;
            self.w(system, b" ")?;
            self.zero(system, self.types.plain(t))?;
            return self.w(system, b")");
        }
        match e.kind {
            Kind::Bool => self.w(system, b"false"),
            Kind::Int => {
                let plain = self.types.unqualified(t)?;
                self.w(system, b"(the ")?;
                self.spell(system, plain)?;
                self.w(system, b" 0)")
            }
            Kind::Float => {
                let plain = self.types.unqualified(t)?;
                self.w(system, b"(the ")?;
                self.spell(system, plain)?;
                self.w(system, b" 0.0)")
            }
            Kind::Complex => {
                self.w(system, b"(complex-make ")?;
                self.zero(system, e.inner)?;
                self.w(system, b" ")?;
                self.zero(system, e.inner)?;
                self.w(system, b")")
            }
            Kind::Imaginary => self.zero(system, e.inner),
            Kind::Pointer | Kind::VaList => self.null(system, t),
            Kind::Array => {
                self.w(system, b"(repeat ")?;
                self.number(system, e.length as i128)?;
                self.w(system, b" ")?;
                let elem = self.types.unqualified(e.inner)?;
                if self.types.get(elem).kind == Kind::Pointer {
                    self.w(system, b"(cast ")?;
                    self.spell(system, elem)?;
                    self.w(system, b" nil)")?;
                } else {
                    self.zero(system, elem)?;
                }
                self.w(system, b")")
            }
            Kind::Record => {
                let plain = self.types.unqualified(t)?;
                self.w(system, b"(make ")?;
                self.spell(system, plain)?;
                let mut fi = 0u32;
                let mut any = false;
                while let Some(f) = self.decls.nth_field(system, plain, fi)? {
                    if !any {
                        self.w(system, b" {")?;
                        any = true;
                    } else {
                        self.w(system, b", ")?;
                    }
                    self.w(system, b":")?;
                    self.w(system, f.name.get())?;
                    self.w(system, b" ")?;
                    self.zero(system, f.ty)?;
                    fi += 1;
                }
                if any {
                    self.w(system, b"})")
                } else {
                    self.w(system, b")")
                }
            }
            _ => {
                self.w(system, b"(make ")?;
                self.spell(system, t)?;
                self.w(system, b")")
            }
        }
    }

    pub(crate) fn bind(&mut self, l: Local) -> Result<(), Fault> {
        if self.local_count == LOCALS {
            return Err(Fault::new(b"R010", b"more than 1024 locals in scope"));
        }
        self.locals[self.local_count] = l;
        self.local_count += 1;
        Ok(())
    }

    pub(crate) fn local(&self, name: &Name) -> Option<Local> {
        let mut i = self.local_count;
        while i > 0 {
            i -= 1;
            if self.locals[i].name.get() == name.get() {
                return Some(self.locals[i]);
            }
        }
        None
    }

    pub(crate) fn location(&self) -> Place {
        Place {
            file: self.file,
            file_length: self.file_length,
            line: self.line,
            column: self.column,
        }
    }

    pub(crate) fn new(
        decls: Declarations,
        out: Output,
        record_index: HashIndex,
        named_record_index: HashIndex,
        target: Target,
        flags: Flags,
    ) -> Typing {
        Typing {
            types: Types::blank(target),
            decls,
            flags,
            out,
            record_index,
            record_indexed_count: 0,
            named_record_index,
            pending: [0; PENDING],
            pending_length: 0,
            deferred: 0,
            nested: [0; PENDING],
            nested_length: 0,
            ahead: 0,
            deduce: false,
            access: [(0, Name::new()); ACCESSES],
            access_count: 0,
            declaring: [0; 256],
            asm_label: Text::new(),
            declaring_length: 0,
            global_regs: [(ShortName::new(), ShortName::new()); 16],
            global_reg_count: 0,
            current_record: Name::new(),
            in_constexpr_global: false,
            callee_names: [[0; CALLEE_NAME]; CALLEES],
            callee_name_lengths: [0; CALLEES],
            callee_attrs: [[0; CALLEE_ATTRS]; CALLEES],
            callee_attr_lengths: [0; CALLEES],
            callee_count: 0,
            reach_hashes: [0; REACH],
            reach_buckets: [NO_BODY; REACH_BUCKETS],
            reach_seen: [0; REACH],
            reach_type_seen: [0; crate::typing::types::TYPES],
            reach_epoch: 0,
            reach_static: [false; REACH],
            reach_root: [false; REACH],
            reach_real_defn: [false; REACH],
            reach_used: [false; REACH],
            reach_count: 0,
            reach_uses: [(0, 0); REACH_USES],
            reach_use_count: 0,
            reach_type_uses: [(0, 0); REACH_TYPE_USES],
            reach_type_use_count: 0,
            type_flags: [0; crate::typing::types::TYPES],
            reach_dtor_rec: [0; REACH_DTORS],
            reach_dtor_fn: [0; REACH_DTORS],
            reach_dtor_count: 0,
            reach_full: false,
            reach_body: NO_BODY,
            main_file: [0; 1024],
            main_length: 0,
            left_out: [[0; CALLEE_NAME]; LEFT_OUT],
            left_out_lengths: [0; LEFT_OUT],
            left_out_count: 0,
            notes: [Note::NEW; NOTES],
            note_count: 0,
            declared_access: [(Name::new(), 0, 0); DECLARED_ACCESSES],
            declared_access_count: 0,
            quiet: true,
            locals: [Local::new(); LOCALS],
            local_count: 0,
            jumps: [Jump {
                switch: false,
                exit: ShortName::new(),
                again: ShortName::new(),
                number: 0,
                cases: 0,
                local_base: 0,
            }; JUMPS],
            jump_count: 0,
            function: Name::new(),
            result: VOID,
            body: NO_NODE,
            current_scope: NO_NODE,
            counter: 0,
            strings: 0,
            flat: false,
            function_flat: false,
            hoisted: [Local::new(); 512],
            hoisted_attrs: [NO_NODE; 512],
            hoisted_count: 0,
            hoisted_next: 0,
            static_local_names: [ShortName::new(); 64],
            static_local_count: 0,
            local_labels: [(ShortName::new(), ShortName::new()); 32],
            local_label_count: 0,
            depth: 0,
            subst_node: NO_NODE,
            subst: Name::new(),
            later: [NO_NODE; crate::typing::expressions::LATER],
            later_count: 0,
            message: [0; 240],
            message_length: 0,
            file: [0; 1024],
            file_length: 0,
            line: 0,
            column: 0,
            loc_pending: false,
            in_comment: false,
            pending_loc: [0; 1200],
            pending_loc_len: 0,
            cpp: false,
            cpp_consts: [(Name::new(), [0; CONST_SLOTS]); 8192],
            cpp_const_heads: [u16::MAX; 4096],
            cpp_const_next: [u16::MAX; 8192],
            cpp_const_count: 0,
            cpp_field_consts: [(0, Name::new(), 0); 2048],
            cpp_field_const_count: 0,
            deferred_externs: [(Name::new(), Text::new(), VOID); DEFERRED_EXTERNS],
            deferred_extern_done: [false; DEFERRED_EXTERNS],
            deferred_extern_count: 0,
            deferred_aliases: [(Name::new(), Name::new(), false); 64],
            deferred_alias_count: 0,
            form_pos: 0,
            inline_templates: [InlineTemplate::new(); INLINE_TEMPLATES],
            inline_template_count: 0,
            specs: [InlineSpec::new(); MAX_SPECS],
            spec_count: 0,
            active_spec: u16::MAX,
            const_fns: [(0, 0); 4096],
            const_fn_heads: [u16::MAX; 4096],
            const_fn_next: [u16::MAX; 4096],
            const_fn_count: 0,
            for_step_ne: (ShortName::new(), ShortName::new(), 0),
            strict_ice: false,
        }
    }

    fn save_pending_loc(&mut self) {
        let mut n = 0usize;
        let prefix = b"(loc \"";
        self.pending_loc[..prefix.len()].copy_from_slice(prefix);
        n += prefix.len();
        let mut i = 0;
        while i < self.file_length && n + 2 < 1100 {
            let b = self.file[i];
            if b == b'"' || b == b'\\' {
                self.pending_loc[n] = b'\\';
                n += 1;
            }
            self.pending_loc[n] = b;
            n += 1;
            i += 1;
        }
        self.pending_loc[n] = b'"';
        self.pending_loc[n + 1] = b' ';
        n += 2;
        let mut d = [0u8; 20];
        let ln = cap_common::text::number::decimal(self.line as u64, &mut d);
        self.pending_loc[n..n + ln].copy_from_slice(&d[..ln]);
        n += ln;
        self.pending_loc[n] = b' ';
        n += 1;
        let cn = cap_common::text::number::decimal(self.column as u64, &mut d);
        self.pending_loc[n..n + cn].copy_from_slice(&d[..cn]);
        n += cn;
        self.pending_loc[n] = b')';
        self.pending_loc[n + 1] = b'\n';
        n += 2;
        self.pending_loc_len = n;
        self.loc_pending = true;
    }

    pub(crate) fn set_message(&mut self, parts: &[&[u8]]) {
        self.message_length = 0;
        let mut i = 0;
        while i < parts.len() {
            let mut j = 0;
            while j < parts[i].len() && self.message_length < 240 {
                self.message[self.message_length] = parts[i][j];
                self.message_length += 1;
                j += 1;
            }
            i += 1;
        }
    }

    fn sync_record_index(&mut self, system: &mut System) -> Result<(), Fault> {
        let mut t = self.record_indexed_count;
        let total = self.types.count();
        while t < total {
            let e = self.types.get(t);
            if e.kind == Kind::Record && !e.volatile && !e.atomic {
                let mut rname = Text::new();
                self.types.record_name(t, &mut rname);
                let nb = rname.get();
                if !nb.is_empty() {
                    let h = hash_bytes(nb);
                    let mut exists = false;
                    let mut probe = self.record_index.probe(h);
                    loop {
                        match self.record_index.probe_next(system, h, &mut probe) {
                            Ok(Some((_, val))) => {
                                let mut other = Text::new();
                                self.types.record_name(val as u32, &mut other);
                                if other.get() == nb {
                                    exists = true;
                                    break;
                                }
                            }
                            Ok(None) => break,
                            Err(err) => return Err(Fault::window(err)),
                        }
                    }
                    if !exists && let Err(err) = self.record_index.insert(system, h, t as u64, t as u64) {
                        return Err(Fault::window(err));
                    }
                }
            }
            t += 1;
        }
        self.record_indexed_count = total;
        Ok(())
    }
}
