// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind as Atom;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::quote::Quote;
use cap_common::system::system::System;
use cap_common::window::hash_index::{HashIndex, hash_bytes};
use cap_common::window::output::Output;
use cap_common::window::worklist::Worklist;
use cap_infer::text::{Name, ShortName, Text};

use crate::typing::cpp::{OWN, READ, WRITE};
use crate::typing::declarations::{Declarations, Entry, Field, Meaning};
use crate::typing::fault::Fault;

pub const CALLEES: usize = 1024;
pub const CALLEE_NAME: usize = 256;
pub const CALLEE_ATTRS: usize = 384;
pub const LEFT_OUT: usize = 512;
pub const NOTES: usize = 64;
pub const REACH: usize = 32768;
pub const REACH_BUCKETS: usize = 65536;
pub const REACH_USES: usize = 131072;
pub const REACH_TYPE_USES: usize = 131072;
pub const REACH_DTORS: usize = 1024;
pub const NO_BODY: u16 = u16::MAX;
const TYPE_USED: u8 = 1;
const TYPE_HEADER: u8 = 2;
const TYPE_MAIN: u8 = 4;
const TYPE_FIELDS_DONE: u8 = 8;

fn reach_hash(name: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    let mut i = 0;
    while i < name.len() {
        h ^= name[i] as u64;
        h = h.wrapping_mul(0x100000001b3);
        i += 1;
    }
    h
}

#[derive(Clone, Copy)]
pub struct Note {
    pub file: [u8; 256],
    pub file_length: usize,
    pub line: u32,
    pub column: u32,
    pub text: [u8; 384],
    pub text_length: usize,
}

impl Note {
    pub const NEW: Note = Note {
        file: [0; 256],
        file_length: 0,
        line: 0,
        column: 0,
        text: [0; 384],
        text_length: 0,
    };
}
use crate::typing::source::{
    bytes, child, first, get, head, is_head, is_map, is_vector, lisp, literal, lookup, next, symbol,
};
use crate::typing::types::{
    BOOL, F32, F64, F128, I8, I16, I32, I64, I128, ISIZE, Kind, NO_LENGTH, Target, Types, U8, U16,
    U32, U64, U128, USIZE, VA_LIST, VOID,
};

pub const LOCALS: usize = 1024;
pub const PENDING: usize = 65536;
pub const JUMPS: usize = 128;
pub const NESTING: u32 = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Local {
    pub name: ShortName,
    pub cap: ShortName,
    pub ty: u32,
    pub consts: u8,
    pub reg: ShortName,
    pub const_value: Option<i128>,
    pub const_sym: ShortName,
    pub const_sym_off: i128,
    pub entry_callee: u16,
    pub cleanup: ShortName,
    pub is_static: bool,
    pub scope_node: u32,
    pub decl_node: u32,
}

impl Local {
    pub fn new() -> Local {
        Local {
            name: ShortName::new(),
            cap: ShortName::new(),
            ty: VOID,
            consts: 0,
            reg: ShortName::new(),
            const_value: None,
            const_sym: ShortName::new(),
            const_sym_off: 0,
            entry_callee: u16::MAX,
            cleanup: ShortName::new(),
            is_static: false,
            scope_node: NO_NODE,
            decl_node: NO_NODE,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Jump {
    pub switch: bool,
    pub exit: ShortName,
    pub again: ShortName,
    pub number: u32,
    pub cases: u32,
    pub local_base: usize,
}

pub const INLINE_TEMPLATES: usize = 1024;
pub const MAX_SPEC_ARGS: usize = 8;
pub const MAX_SPECS: usize = 1024;
pub const DEFERRED_EXTERNS: usize = 64;

#[derive(Clone, Copy)]
pub struct InlineTemplate {
    pub name: Name,
    pub pos: u64,
}

impl InlineTemplate {
    pub fn new() -> InlineTemplate {
        InlineTemplate {
            name: Name::new(),
            pos: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct InlineSpec {
    pub template: u16,
    pub spec_name: Name,
    pub arg_count: u8,
    pub has_const: [bool; MAX_SPEC_ARGS],
    pub const_vals: [i128; MAX_SPEC_ARGS],
    pub has_sym: [bool; MAX_SPEC_ARGS],
    pub const_syms: [ShortName; MAX_SPEC_ARGS],
    pub const_sym_offs: [i128; MAX_SPEC_ARGS],
    pub ne_param: u8,
    pub ne_field: ShortName,
    pub ne_val: i128,
    pub declared: bool,
}

impl InlineSpec {
    pub fn new() -> InlineSpec {
        InlineSpec {
            template: 0,
            spec_name: Name::new(),
            arg_count: 0,
            has_const: [false; MAX_SPEC_ARGS],
            const_vals: [0; MAX_SPEC_ARGS],
            has_sym: [false; MAX_SPEC_ARGS],
            const_syms: [ShortName::new(); MAX_SPEC_ARGS],
            const_sym_offs: [0; MAX_SPEC_ARGS],
            ne_param: u8::MAX,
            ne_field: ShortName::new(),
            ne_val: 0,
            declared: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Flags {
    pub wrapv: bool,
    pub strict_aliasing: bool,
    pub prune_headers: bool,
}

pub const ACCESSES: usize = 8;
pub const DECLARED_ACCESSES: usize = 64;

pub struct Typing {
    pub types: Types,
    pub decls: Declarations,
    pub flags: Flags,
    out: Output,
    record_index: HashIndex,
    record_indexed_count: u32,
    named_record_index: HashIndex,
    pub pending: [u8; PENDING],
    pub pending_length: usize,
    pub deferred: u32,
    pub nested: [u8; PENDING],
    pub nested_length: usize,
    pub ahead: u8,
    pub deduce: bool,
    pub access: [(u32, Name); ACCESSES],
    pub access_count: usize,
    pub declaring: [u8; 256],
    pub asm_label: Text,
    pub declaring_length: usize,
    pub global_regs: [(ShortName, ShortName); 16],
    pub global_reg_count: usize,
    pub current_record: Name,
    pub in_constexpr_global: bool,
    pub callee_names: [[u8; CALLEE_NAME]; CALLEES],
    pub callee_name_lengths: [usize; CALLEES],
    pub callee_attrs: [[u8; CALLEE_ATTRS]; CALLEES],
    pub callee_attr_lengths: [usize; CALLEES],
    pub callee_count: usize,
    pub reach_hashes: [u64; REACH],
    pub reach_buckets: [u16; REACH_BUCKETS],
    pub reach_seen: [u16; REACH],
    pub reach_type_seen: [u16; crate::typing::types::TYPES],
    pub reach_epoch: u16,
    pub reach_static: [bool; REACH],
    pub reach_root: [bool; REACH],
    pub reach_used: [bool; REACH],
    pub reach_count: usize,
    pub reach_uses: [(u16, u16); REACH_USES],
    pub reach_use_count: usize,
    pub reach_type_uses: [(u16, u16); REACH_TYPE_USES],
    pub reach_type_use_count: usize,
    pub type_flags: [u8; crate::typing::types::TYPES],
    pub reach_dtor_rec: [u64; REACH_DTORS],
    pub reach_dtor_fn: [u64; REACH_DTORS],
    pub reach_dtor_count: usize,
    pub reach_full: bool,
    pub reach_body: u16,
    pub main_file: [u8; 1024],
    pub main_length: usize,
    pub left_out: [[u8; CALLEE_NAME]; LEFT_OUT],
    pub left_out_lengths: [usize; LEFT_OUT],
    pub left_out_count: usize,
    pub notes: [Note; NOTES],
    pub note_count: usize,
    pub declared_access: [(Name, u32, u32); DECLARED_ACCESSES],
    pub declared_access_count: usize,
    pub quiet: bool,
    pub locals: [Local; LOCALS],
    pub local_count: usize,
    pub jumps: [Jump; JUMPS],
    pub jump_count: usize,
    pub function: Name,
    pub result: u32,
    pub body: u32,
    pub current_scope: u32,
    pub counter: u32,
    pub strings: u32,
    pub flat: bool,
    pub function_flat: bool,
    pub hoisted: [Local; 512],
    pub hoisted_attrs: [u32; 512],
    pub hoisted_count: usize,
    pub hoisted_next: usize,
    pub static_local_names: [ShortName; 64],
    pub static_local_count: usize,
    pub local_labels: [(ShortName, ShortName); 32],
    pub local_label_count: usize,
    pub depth: u32,
    pub subst_node: u32,
    pub subst: Name,
    pub later: [u32; crate::typing::expressions::LATER],
    pub later_count: usize,
    pub message: [u8; 240],
    pub message_length: usize,
    pub file: [u8; 1024],
    pub file_length: usize,
    pub line: u32,
    pub column: u32,
    pub loc_pending: bool,
    pub in_comment: bool,
    pub pending_loc: [u8; 1200],
    pub pending_loc_len: usize,
    pub cpp: bool,
    pub cpp_consts: [(Name, [u8; CONST_SLOTS]); 8192],
    pub cpp_const_heads: [u16; 4096],
    pub cpp_const_next: [u16; 8192],
    pub cpp_const_count: usize,
    pub cpp_field_consts: [(u32, Name, u8); 2048],
    pub cpp_field_const_count: usize,
    pub deferred_externs: [(Name, Text, u32); DEFERRED_EXTERNS],
    pub deferred_extern_done: [bool; DEFERRED_EXTERNS],
    pub deferred_extern_count: usize,
    pub deferred_aliases: [(Name, Name, bool); 64],
    pub deferred_alias_count: usize,
    pub form_pos: u64,
    pub inline_templates: [InlineTemplate; INLINE_TEMPLATES],
    pub inline_template_count: usize,
    pub specs: [InlineSpec; MAX_SPECS],
    pub spec_count: usize,
    pub active_spec: u16,
    pub const_fns: [(u64, i64); 4096],
    pub const_fn_heads: [u16; 4096],
    pub const_fn_next: [u16; 4096],
    pub const_fn_count: usize,
    pub for_step_ne: (ShortName, ShortName, i128),
    pub strict_ice: bool,
}

pub const CONST_SLOTS: usize = 9;

pub struct Place {
    pub file: [u8; 1024],
    pub file_length: usize,
    pub line: u32,
    pub column: u32,
}

#[allow(clippy::match_like_matches_macro)]
fn matches_advisory_type_attr(w: &[u8]) -> bool {
    match w {
        b"warn_unused_result"
        | b"nodiscard"
        | b"unused"
        | b"maybe_unused"
        | b"deprecated"
        | b"cold"
        | b"hot"
        | b"pure"
        | b"const"
        | b"malloc"
        | b"returns_nonnull"
        | b"nonnull"
        | b"always_inline"
        | b"noinline"
        | b"nocaprelocs"
        | b"no_instrument_function"
        | b"no_profile_instrument_function"
        | b"no_sanitize"
        | b"no_sanitize_address"
        | b"no_sanitize_coverage"
        | b"no_sanitize_thread"
        | b"no_sanitize_undefined"
        | b"disable_sanitizer_instrumentation"
        | b"noclone"
        | b"noipa"
        | b"flatten"
        | b"assume_aligned"
        | b"alloc_size"
        | b"alloc_align"
        | b"section"
        | b"weak"
        | b"used"
        | b"retain"
        | b"noreturn"
        | b"format"
        | b"leaf"
        | b"nothrow"
        | b"nonstring"
        | b"may_alias"
        | b"btf_type_tag"
        | b"cheri_no_subobject_bounds"
        | b"cheri_no_provenance"
        | b"cheri_subobject_bounds_use_remaining_size"
        | b"address_space"
        | b"noderef"
        | b"force"
        | b"nocast"
        | b"counted_by"
        | b"__counted_by__"
        | b"sized_by"
        | b"__sized_by__"
        | b"ended_by"
        | b"__ended_by__"
        | b"counted_by_or_null"
        | b"__counted_by_or_null__"
        | b"sized_by_or_null"
        | b"__sized_by_or_null__"
        | b"lifetimebound"
        | b"__lifetimebound__"
        | b"lifetime_capture_by"
        | b"__lifetime_capture_by__"
        | b"noescape"
        | b"__noescape__"
        | b"owner"
        | b"__owner__"
        | b"cleanup"
        | b"__cleanup__"
        | b"consumable"
        | b"__consumable__"
        | b"param_typestate"
        | b"__param_typestate__"
        | b"return_typestate"
        | b"__return_typestate__"
        | b"callable_when"
        | b"__callable_when__"
        | b"uninitialized"
        | b"aligned"
        | b"packed"
        | b"no_stack_protector" => true,
        _ => false,
    }
}

impl Typing {
    pub fn new(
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

    pub fn finish(&mut self, system: &mut System) -> Result<(), Fault> {
        self.record_index.finish(system);
        self.named_record_index.finish(system);
        self.decls.finish(system);
        match self.out.finish(system) {
            Ok(_) => Ok(()),
            Err(e) => Err(Fault::window(e)),
        }
    }

    pub fn build_record_index(&mut self, system: &mut System) -> Result<(), Fault> {
        if let Err(e) = self.record_index.clear(system) {
            return Err(Fault::window(e));
        }
        self.record_indexed_count = 0;
        self.sync_record_index(system)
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

    pub fn location(&self) -> Place {
        Place {
            file: self.file,
            file_length: self.file_length,
            line: self.line,
            column: self.column,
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

    pub fn spell(&mut self, system: &mut System, t: u32) -> Result<(), Fault> {
        let mut text = Text::new();
        self.types.spell(t, &mut text);
        if text.full {
            return Err(Fault::new(b"R010", b"a type too long to write"));
        }
        self.w(system, text.get())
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

    pub fn uncovered(&mut self, parts: &[&[u8]]) -> Fault {
        self.set_message(parts);
        Fault::new(b"X005", b"")
    }

    pub fn callback_attribute(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
    ) -> Result<bool, Fault> {
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            if let Some(s) = symbol(system, nodes, k)?
                && s.length > 1
                && let Some(row) = crate::typing::cheriot::find(&s.get()[1..])
                && row.on == b"pointer-type"
            {
                return Ok(true);
            }
            let v = next(system, nodes, k)?;
            k = if v == NO_NODE {
                NO_NODE
            } else {
                next(system, nodes, v)?
            };
        }
        Ok(false)
    }

    fn top_asm(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let mut at = child(system, nodes, 0, 1)?;
        if at != NO_NODE && is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        let mut text = [0u8; 4096];
        let n = match bytes(system, nodes, at, &mut text)? {
            Some(n) if n <= text.len() => n,
            _ => return Err(self.uncovered(&[b"top-level `asm` without one string"])),
        };
        let text = &text[..n];
        let mut sec_name = [0u8; 128];
        let mut sec_name_len = 0usize;
        let mut sec_attrs = [0u8; 256];
        let mut sec_attrs_len = 0usize;
        let mut has_section = false;
        let mut forms = [0u8; 8192];
        let mut f = 0;
        let mut simple = true;
        let mut start = 0;
        while start <= text.len() && simple {
            let mut end = start;
            while end < text.len() && text[end] != b'\n' && text[end] != b';' {
                end += 1;
            }
            let line = trim_ascii(&text[start..end]);
            if !line.is_empty() {
                if !has_section
                    && f == 0
                    && let Some((nl, al)) = asm_section_header(line, &mut sec_name, &mut sec_attrs)
                {
                    has_section = true;
                    sec_name_len = nl;
                    sec_attrs_len = al;
                    start = end + 1;
                    continue;
                }
                match asm_line_form(line, &mut forms[f..]) {
                    Some(k) => f += k,
                    None => simple = false,
                }
            }
            start = end + 1;
        }
        if simple && has_section {
            self.w(system, b"(asm-section ")?;
            self.w(system, &sec_name[..sec_name_len])?;
            self.w(system, b" {")?;
            self.w(system, &sec_attrs[..sec_attrs_len])?;
            self.w(system, b"}")?;
            self.w(system, &forms[..f])?;
            return self.w(system, b")\n");
        }
        if simple && f > 0 {
            self.w(system, b"(asm-global")?;
            self.w(system, &forms[..f])?;
            return self.w(system, b")\n");
        }
        self.w(system, b"(asm-text {} \"")?;
        let mut ti = 0;
        while ti < text.len() {
            match text[ti] {
                b'"' => self.w(system, b"\\\"")?,
                b'\\' => self.w(system, b"\\\\")?,
                b'\n' => self.w(system, b"\\n")?,
                b'\t' => self.w(system, b"\\t")?,
                c => self.w(system, &[c])?,
            }
            ti += 1;
        }
        self.w(system, b"\")\n")
    }

    pub fn result_call_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        result: u32,
    ) -> Result<u32, Fault> {
        let mut r = result;
        while r != NO_NODE
            && (is_head(system, nodes, r, b"sealed-cap")?
                || is_head(system, nodes, r, b"const")?
                || is_head(system, nodes, r, b"volatile")?
                || is_head(system, nodes, r, b"restrict")?)
        {
            r = child(system, nodes, r, 1)?;
        }
        if r == NO_NODE || !is_head(system, nodes, r, b"attributes")? {
            return Ok(NO_NODE);
        }
        let map = child(system, nodes, r, 1)?;
        if !is_map(system, nodes, map)? || !self.function_attributes_only(system, nodes, map)? {
            return Ok(NO_NODE);
        }
        Ok(map)
    }

    fn function_attributes_only(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
    ) -> Result<bool, Fault> {
        let mut k = first(system, nodes, map)?;
        let mut any = false;
        while k != NO_NODE {
            let ok = match symbol(system, nodes, k)? {
                Some(s) if s.length > 1 => {
                    let w = &s.get()[1..];
                    match crate::typing::cheriot::find(w) {
                        Some(r) => r.on == b"function",
                        None => matches_advisory_type_attr(w),
                    }
                }
                _ => false,
            };
            if !ok {
                return Ok(false);
            }
            any = true;
            let v = next(system, nodes, k)?;
            k = if v == NO_NODE {
                NO_NODE
            } else {
                next(system, nodes, v)?
            };
        }
        Ok(any)
    }

    fn quiet_typedef_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
    ) -> Result<bool, Fault> {
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let quiet = match symbol(system, nodes, k)? {
                Some(s) if s.length > 1 => match &s.get()[1..] {
                    b"deprecated"
                    | b"unused"
                    | b"maybe_unused"
                    | b"may_alias"
                    | b"nodebug"
                    | b"gnu/nodebug"
                    | b"clang/nodebug"
                    | b"aligned"
                    | b"gnu/aligned"
                    | b"clang/aligned"
                    | b"transparent_union"
                    | b"warn_unused_result"
                    | b"nonnull"
                    | b"noreturn"
                    | b"designated_init"
                    | b"nonstring"
                    | b"btf_decl_tag"
                    | b"btf_type_tag"
                    | b"cheri_no_subobject_bounds"
                    | b"cheri_no_provenance"
                    | b"cheri_subobject_bounds_use_remaining_size" => true,
                    _ => false,
                },
                _ => false,
            };
            if !quiet {
                return Ok(false);
            }
            let v = next(system, nodes, k)?;
            k = if v == NO_NODE {
                NO_NODE
            } else {
                next(system, nodes, v)?
            };
        }
        Ok(true)
    }

    pub fn misplaced(&mut self, parts: &[&[u8]]) -> Fault {
        self.set_message(parts);
        Fault::new(b"E002", b"")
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

    pub fn short(&self, n: &Name) -> Result<ShortName, Fault> {
        match n.short() {
            Some(s) => Ok(s),
            None => Err(Fault::new(
                b"R010",
                b"a local, label or record name longer than 64 bytes",
            )),
        }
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

    fn has_pinned_attr(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        ignore_section: bool,
    ) -> Result<bool, Fault> {
        if map == NO_NODE || !is_map(system, nodes, map)? {
            return Ok(false);
        }
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let v = next(system, nodes, k)?;
            if let Some(key) = symbol(system, nodes, k)? {
                let w = key.get();
                if w == b":used"
                    || (!ignore_section && w == b":section")
                    || w == b":constructor"
                    || w == b":destructor"
                    || w == b":compartment"
                    || w == b":cheri_compartment"
                    || w == b":cheriot_compartment"
                    || w == b":entry"
                    || w == b":libcall"
                    || w == b":cheri_libcall"
                    || w == b":cheriot_libcall"
                    || w == b":alias"
                    || w == b":weak"
                    || w.starts_with(b":cap/")
                {
                    return Ok(true);
                }
            }
            k = if v == NO_NODE {
                NO_NODE
            } else {
                next(system, nodes, v)?
            };
        }
        Ok(false)
    }

    fn mark_reach_root(&mut self, name: &[u8]) -> u16 {
        let i = self.reach_index(name);
        if i != NO_BODY {
            self.reach_root[i as usize] = true;
            self.reach_static[i as usize] = false;
        }
        i
    }

    fn mark_reach_prunable(&mut self, name: &[u8]) -> u16 {
        let i = self.reach_index(name);
        if i != NO_BODY && !self.reach_root[i as usize] {
            self.reach_static[i as usize] = true;
        }
        i
    }

    pub fn mark_type_header(&mut self, t: u32) {
        let i = t as usize;
        if i < crate::typing::types::TYPES {
            self.type_flags[i] |= TYPE_HEADER;
        }
    }

    pub fn mark_type_main(&mut self, t: u32) {
        let i = t as usize;
        if i < crate::typing::types::TYPES {
            self.type_flags[i] |= TYPE_MAIN | TYPE_USED;
        }
    }

    fn mark_type_used(&mut self, t: u32) -> bool {
        let i = t as usize;
        if i < crate::typing::types::TYPES && (self.type_flags[i] & TYPE_USED) == 0 {
            self.type_flags[i] |= TYPE_USED;
            return true;
        }
        false
    }

    pub fn reach_use_type(&mut self, t: u32) {
        if !self.quiet {
            return;
        }
        self.reach_use_type_from(self.reach_body, t);
    }

    fn reach_use_type_from(&mut self, from: u16, t: u32) {
        if !self.quiet {
            return;
        }
        if from == NO_BODY {
            self.mark_type_used(t);
            return;
        }
        if (t as usize) >= crate::typing::types::TYPES {
            return;
        }
        if from == self.reach_body && self.reach_epoch != 0 {
            if self.reach_type_seen[t as usize] == self.reach_epoch {
                return;
            }
            self.reach_type_seen[t as usize] = self.reach_epoch;
        }
        if self.reach_type_use_count == REACH_TYPE_USES {
            self.reach_full = true;
            return;
        }
        self.reach_type_uses[self.reach_type_use_count] = (from, t as u16);
        self.reach_type_use_count += 1;
    }

    pub fn type_is_used(&self, t: u32) -> bool {
        let i = t as usize;
        i < crate::typing::types::TYPES && (self.type_flags[i] & (TYPE_USED | TYPE_MAIN)) != 0
    }

    pub fn should_prune_type(&self, t: u32) -> bool {
        if !self.flags.prune_headers || self.reach_full || self.main_length == 0 {
            return false;
        }
        let i = t as usize;
        if i >= crate::typing::types::TYPES {
            return false;
        }
        (self.type_flags[i] & TYPE_HEADER) != 0
            && (self.type_flags[i] & (TYPE_USED | TYPE_MAIN)) == 0
    }

    pub fn form(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        self.reach_body = NO_BODY;
        let is_defn = is_head(system, nodes, 0, b"defn")?;
        let is_def = !is_defn && is_head(system, nodes, 0, b"def")?;
        let is_rec = !is_defn
            && !is_def
            && (is_head(system, nodes, 0, b"record")? || is_head(system, nodes, 0, b"union")?);
        if is_defn {
            let name = self.name_at(system, nodes, 0, 1)?;
            let i = self.reach_index(name.get());
            if self.quiet && i != NO_BODY {
                let part = child(system, nodes, 0, 2)?;
                let has_map = is_map(system, nodes, part)?;
                let is_static_inline = has_map
                    && lookup(system, nodes, part, b":static")? != NO_NODE
                    && lookup(system, nodes, part, b":inline")? != NO_NODE;
                let pinned =
                    has_map && self.has_pinned_attr(system, nodes, part, is_static_inline)?;
                if !self.in_header() || pinned {
                    self.reach_root[i as usize] = true;
                    self.reach_static[i as usize] = false;
                } else if !self.cpp {
                    if has_map && lookup(system, nodes, part, b":static")? != NO_NODE {
                        if !self.reach_root[i as usize] {
                            self.reach_static[i as usize] = true;
                        }
                    } else {
                        self.reach_root[i as usize] = true;
                        self.reach_static[i as usize] = false;
                    }
                } else {
                    let header_inline = (has_map
                        && (lookup(system, nodes, part, b":static")? != NO_NODE
                            || lookup(system, nodes, part, b":private")? != NO_NODE
                            || lookup(system, nodes, part, b":inline")? != NO_NODE
                            || lookup(system, nodes, part, b":cpp/inline")? != NO_NODE
                            || lookup(system, nodes, part, b":cpp/in-class")? != NO_NODE
                            || lookup(system, nodes, part, b":cpp/template")? != NO_NODE
                            || lookup(system, nodes, part, b":cpp/made")? != NO_NODE
                            || lookup(system, nodes, part, b":cpp/constexpr")? != NO_NODE))
                        || name.get().starts_with(b"cxx/_ZNSt")
                        || name.get().starts_with(b"cxx/_ZNKSt")
                        || name.get().starts_with(b"cxx/_ZSt")
                        || name.get().starts_with(b"cxx/_ZN10magic_enum")
                        || name.get().ends_with(b"C1Ev")
                        || name.get().ends_with(b"D1Ev")
                        || name.get().ends_with(b"D0Ev");
                    if header_inline {
                        if !self.reach_root[i as usize] {
                            self.reach_static[i as usize] = true;
                        }
                    } else {
                        self.reach_root[i as usize] = true;
                        self.reach_static[i as usize] = false;
                    }
                }
            }
            self.reach_body = i;
        } else if is_def && self.quiet {
            let at = child(system, nodes, 0, 1)?;
            let (at, _) = const_name(system, nodes, at)?;
            if let Some(name) = symbol(system, nodes, at)? {
                let mut part = child(system, nodes, 0, 2)?;
                let has_map = is_map(system, nodes, part)?;
                let map = if has_map {
                    let m = part;
                    part = next(system, nodes, part)?;
                    m
                } else {
                    NO_NODE
                };
                let init = next(system, nodes, part)?;
                let pinned = has_map && self.has_pinned_attr(system, nodes, map, false)?;
                let is_ext = has_map && lookup(system, nodes, map, b":extern")? != NO_NODE;
                let is_stat = has_map && lookup(system, nodes, map, b":static")? != NO_NODE;
                let dyn_cpp_init = self.cpp
                    && init != NO_NODE
                    && !(has_map && lookup(system, nodes, map, b":cpp/constexpr")? != NO_NODE)
                    && !self.pure_initializer(system, nodes, init)?;
                if self.in_header()
                    && !pinned
                    && ((is_ext && init == NO_NODE) || (is_stat && !dyn_cpp_init))
                {
                    self.reach_body = self.mark_reach_prunable(name.get());
                } else {
                    self.mark_reach_root(name.get());
                    self.reach_body = NO_BODY;
                }
            }
        } else if is_rec && self.quiet && self.cpp {
            let rname = self.name_at(system, nodes, 0, 1)?;
            let part = child(system, nodes, 0, 2)?;
            if is_map(system, nodes, part)? {
                let dtor = lookup(system, nodes, part, b":destructor")?;
                if dtor != NO_NODE
                    && let Some(ds) = symbol(system, nodes, dtor)?
                    && self.reach_dtor_count < REACH_DTORS
                {
                    let di = self.reach_dtor_count;
                    self.reach_dtor_rec[di] = reach_hash(rname.get());
                    self.reach_dtor_fn[di] = reach_hash(ds.get());
                    self.reach_dtor_count += 1;
                }
            }
        } else if self.quiet {
            let part = child(system, nodes, 0, 2)?;
            if is_map(system, nodes, part)? {
                let v = lookup(system, nodes, part, b":alias")?;
                let mut target = [0u8; 4096];
                if v != NO_NODE
                    && let Some(n) = crate::typing::source::bytes(system, nodes, v, &mut target)?
                {
                    self.reach_use(&target[..n]);
                }
            }
        }
        if self.quiet && (self.reach_body != NO_BODY || is_def) {
            self.reach_epoch = self.reach_epoch.wrapping_add(1);
            if self.reach_epoch == 0 {
                let mut si = 0;
                while si < self.reach_count {
                    self.reach_seen[si] = 0;
                    si += 1;
                }
                let mut ti = 0;
                while ti < crate::typing::types::TYPES {
                    self.reach_type_seen[ti] = 0;
                    ti += 1;
                }
                self.reach_epoch = 1;
            }
        }
        let r = self.form_body(system, nodes);
        if r.is_ok() && self.quiet && (self.reach_body != NO_BODY || is_def) {
            let mut c = child(system, nodes, 0, 2)?;
            while c != NO_NODE {
                self.reach_walk(system, nodes, c, 0)?;
                c = next(system, nodes, c)?;
            }
        }
        self.reach_body = NO_BODY;
        r
    }

    pub fn reach_index(&mut self, name: &[u8]) -> u16 {
        self.reach_index_hash(reach_hash(name))
    }

    fn reach_index_hash(&mut self, h: u64) -> u16 {
        let mask = REACH_BUCKETS - 1;
        let mut slot = (h as usize) & mask;
        loop {
            let entry = self.reach_buckets[slot];
            if entry == NO_BODY {
                break;
            }
            if self.reach_hashes[entry as usize] == h {
                return entry;
            }
            slot = (slot + 1) & mask;
        }
        if self.reach_count == REACH {
            self.reach_full = true;
            return NO_BODY;
        }
        let k = self.reach_count;
        self.reach_hashes[k] = h;
        self.reach_buckets[slot] = k as u16;
        self.reach_count += 1;
        k as u16
    }

    pub fn reach_use(&mut self, name: &[u8]) {
        if !self.quiet {
            return;
        }
        self.reach_use_hash(reach_hash(name));
    }

    fn reach_use_hash(&mut self, h: u64) {
        if !self.quiet {
            return;
        }
        let to = self.reach_index_hash(h);
        if to == NO_BODY || to == self.reach_body {
            return;
        }
        if self.reach_epoch != 0 {
            if self.reach_seen[to as usize] == self.reach_epoch {
                return;
            }
            self.reach_seen[to as usize] = self.reach_epoch;
        }
        if self.reach_use_count == REACH_USES {
            self.reach_full = true;
            return;
        }
        self.reach_uses[self.reach_use_count] = (self.reach_body, to);
        self.reach_use_count += 1;
    }

    pub fn reach_walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<(), Fault> {
        if index == NO_NODE {
            return Ok(());
        }
        if depth > 256 {
            self.reach_full = true;
            return Ok(());
        }
        let node = crate::typing::source::get(system, nodes, index)?;
        if node.kind == cap_common::lisp::kind::Kind::Symbol {
            if let Some(s) = symbol(system, nodes, index)? {
                let sb = s.get();
                if !self.cpp && sb.len() > 7 && &sb[..7] == b"struct." {
                    if let Ok(t) = self.types.tagged(Kind::Record, &s) {
                        self.reach_use_type(t);
                    }
                } else if !self.cpp
                    && sb.len() > 6
                    && &sb[..6] == b"union."
                    && let Ok(t) = self.types.tagged(Kind::Union, &s)
                {
                    self.reach_use_type(t);
                }
                if self.cpp && sb.starts_with(b"cxx/") {
                    self.reach_use(sb);
                }
                if let Some(e) = self.decls.find(system, &s)? {
                    self.reach_use_type(e.ty);
                    match e.meaning {
                        Meaning::Function
                        | Meaning::Global
                        | Meaning::ConstGlobal
                        | Meaning::Constant => self.reach_use(sb),
                        Meaning::Typedef => {}
                    }
                }
                if self.cpp {
                    if let Some(t) = self.types.find_tagged(Kind::Record, &s) {
                        self.reach_use_type(t);
                    }
                    if let Some(t) = self.types.find_tagged(Kind::Union, &s) {
                        self.reach_use_type(t);
                    }
                }
                if self.cpp && self.reach_dtor_count > 0 {
                    let sh = reach_hash(sb);
                    let mut di = 0;
                    while di < self.reach_dtor_count {
                        if self.reach_dtor_rec[di] == sh {
                            self.reach_use_hash(self.reach_dtor_fn[di]);
                        }
                        di += 1;
                    }
                }
            }
            return Ok(());
        }
        if node.kind != cap_common::lisp::kind::Kind::List {
            return Ok(());
        }
        let mut c = first(system, nodes, index)?;
        while c != NO_NODE {
            self.reach_walk(system, nodes, c, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    fn enqueue_type_used(
        &mut self,
        system: &mut System,
        wl: &mut Worklist,
        t: u32,
    ) -> Result<(), Fault> {
        self.mark_type_used(t);
        if let Err(e) = wl.push_if_new(system, t) {
            return Err(Fault::window(e));
        }
        Ok(())
    }

    fn settle_reach_types(
        &mut self,
        system: &mut System,
        wl: &mut Worklist,
    ) -> Result<(), Fault> {
        let mut t = 0u32;
        while t < self.types.count() {
            if self.type_is_used(t) {
                self.enqueue_type_used(system, wl, t)?;
            }
            t += 1;
        }
        let mut tu = 0;
        while tu < self.reach_type_use_count {
            let (from, ty) = self.reach_type_uses[tu];
            if from == NO_BODY || self.reach_used[from as usize] {
                self.enqueue_type_used(system, wl, ty as u32)?;
            }
            tu += 1;
        }
        loop {
            let t = match wl.pop(system) {
                Ok(Some(id)) => id,
                Ok(None) => break,
                Err(e) => return Err(Fault::window(e)),
            };
            let e = self.types.get(t);
            if e.alias != 0 {
                self.enqueue_type_used(system, wl, e.alias - 1)?;
            }
            match e.kind {
                Kind::Pointer
                | Kind::Array
                | Kind::Fam
                | Kind::Vla
                | Kind::Complex
                | Kind::Imaginary => {
                    self.enqueue_type_used(system, wl, e.inner)?;
                }
                Kind::Function => {
                    self.enqueue_type_used(system, wl, e.inner)?;
                    let mut p = 0u32;
                    while p < e.count {
                        let param = self.types.param(t, p);
                        self.enqueue_type_used(system, wl, param)?;
                        p += 1;
                    }
                }
                Kind::Record | Kind::Union => {
                    if (e.volatile || e.atomic)
                        && let Some(base) = self.types.find_tagged(e.kind, &e.name)
                    {
                        self.enqueue_type_used(system, wl, base)?;
                    }
                    let ti = t as usize;
                    if ti < crate::typing::types::TYPES
                        && (self.type_flags[ti] & TYPE_FIELDS_DONE) == 0
                    {
                        self.type_flags[ti] |= TYPE_FIELDS_DONE;
                        let mut cursor = u32::MAX - 1;
                        let mut batch = [0u32; 64];
                        while let Ok(count) = self.decls.record_field_types(
                            system,
                            t,
                            &mut cursor,
                            &mut batch,
                        ) {
                            let mut bi = 0;
                            while bi < count {
                                self.enqueue_type_used(system, wl, batch[bi])?;
                                bi += 1;
                            }
                            if cursor == u32::MAX {
                                break;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub fn settle_reach(
        &mut self,
        system: &mut System,
        directory: &[u8],
        pages: u32,
    ) -> Result<(), Fault> {
        let mut k = 0;
        while k < self.reach_count {
            self.reach_used[k] = !self.reach_static[k];
            k += 1;
        }
        loop {
            let mut changed = false;
            let mut u = 0;
            while u < self.reach_use_count {
                let (from, to) = self.reach_uses[u];
                if (from == NO_BODY || self.reach_used[from as usize])
                    && !self.reach_used[to as usize]
                {
                    self.reach_used[to as usize] = true;
                    changed = true;
                }
                u += 1;
            }
            if !changed {
                break;
            }
        }
        let wl_pages = if pages == cap_common::window::window::DEFAULT_PAGES {
            cap_common::window::hash_index::DEFAULT_INDEX_PAGES
        } else {
            pages
        };
        let mut wl = match Worklist::new(system, directory, wl_pages) {
            Ok(w) => w,
            Err(e) => return Err(Fault::window(e)),
        };
        let r = self.settle_reach_types(system, &mut wl);
        wl.finish(system);
        r
    }

    pub fn unreached(&self, name: &[u8]) -> bool {
        if !self.flags.prune_headers || self.reach_full {
            return false;
        }
        let h = reach_hash(name);
        let mask = REACH_BUCKETS - 1;
        let mut slot = (h as usize) & mask;
        loop {
            let entry = self.reach_buckets[slot];
            if entry == NO_BODY {
                return false;
            }
            let k = entry as usize;
            if self.reach_hashes[k] == h {
                return self.reach_static[k] && !self.reach_used[k];
            }
            slot = (slot + 1) & mask;
        }
    }

    fn form_body(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        self.depth = 0;
        let h = match head(system, nodes, 0)? {
            Some(h) => h,
            None => return Err(self.uncovered(&[b"a top-level form that is not a list"])),
        };
        let r = if h.is(b"ns") {
            self.cpp = crate::typing::cpp::is_cpp(system, nodes)?;
            self.raw(system, nodes, 0)?;
            self.w(system, b"\n")?;
            self.opaque_records(system)?;
            self.aliases(system)
        } else if h.is(b"loc") {
            self.loc(system, nodes, 0)?;
            if !self.quiet && self.flags.prune_headers && self.in_header() {
                self.save_pending_loc();
                Ok(())
            } else {
                self.loc_pending = false;
                self.raw(system, nodes, 0)?;
                self.w(system, b"\n")
            }
        } else if self.cpp && crate::typing::cpp::is_cpp_marker(&h) {
            self.raw(system, nodes, 0)?;
            self.w(system, b"\n")
        } else if h.is(b"declare-record") && self.cpp {
            if self.quiet {
                return Ok(());
            }
            let mut already = false;
            let mut pruned = false;
            let c1 = child(system, nodes, 0, 1)?;
            if let Some(want) = symbol(system, nodes, c1)?
                && let Some(t) = self.find_record_by_name(system, want.get())?
            {
                already = true;
                if self.should_prune_type(t) {
                    pruned = true;
                }
            }
            if already || pruned {
                return Ok(());
            }
            self.raw(system, nodes, 0)?;
            self.w(system, b"\n")
        } else if !self.cpp
            && self.in_header()
            && (h.is(b"deftype")
                || h.is(b"record")
                || h.is(b"union")
                || h.is(b"declare")
                || h.is(b"def"))
        {
            let before = (self.out.length(), self.pending_length, self.nested_length);
            let lengths = self.decls.lengths();
            let (deferred, strings, callees) = (self.deferred, self.strings, self.callee_count);
            let r = if h.is(b"deftype") {
                self.deftype(system, nodes, 0)
            } else if h.is(b"def") {
                self.global(system, nodes)
            } else if h.is(b"declare") {
                self.declare(system, nodes)
            } else {
                self.record(system, nodes, 0, h.is(b"union"))
            };
            match r {
                Err(e)
                    if e.code == b"X005"
                        && before
                            == (self.out.length(), self.pending_length, self.nested_length) =>
                {
                    self.decls.truncate(system, lengths);
                    self.deferred = deferred;
                    self.strings = strings;
                    self.callee_count = callees;
                    let name = self.name_at(system, nodes, 0, 1)?;
                    if (h.is(b"declare") || h.is(b"def")) && !self.note_left_out(name.get()) {
                        return Err(e);
                    }
                    self.w(system, b";; left out, not covered: (")?;
                    self.w(system, h.get())?;
                    self.w(system, b" ")?;
                    self.w(system, name.get())?;
                    self.w(system, b" ..)\n")?;
                    self.note(&[b"`", name.get(), b"` is left out: "]);
                    Ok(())
                }
                r => r,
            }
        } else if !self.quiet && h.is(b"defn") && self.in_header() {
            self.header_function(system, nodes)
        } else if h.is(b"deftype") {
            self.deftype(system, nodes, 0)
        } else if h.is(b"record") || h.is(b"union") {
            self.record(system, nodes, 0, h.is(b"union"))
        } else if h.is(b"enum") {
            self.enumeration(system, nodes, 0)
        } else if h.is(b"def") {
            self.global(system, nodes)
        } else if h.is(b"declare") {
            self.declare(system, nodes)
        } else if h.is(b"defn") {
            self.defun(system, nodes)
        } else if h.is(b"static-assert") {
            self.static_assert(system, nodes, 0)
        } else if h.is(b"asm") {
            self.top_asm(system, nodes)
        } else if h.is(b"defun-not-a-function") {
            Err(self.uncovered(&[b"a function body after a declarator that is not a function"]))
        } else {
            Err(self.uncovered(&[b"top-level `", h.get(), b"`"]))
        };
        r?;
        self.flush(system)
    }

    pub fn in_header(&self) -> bool {
        self.main_length > 0
            && self.file_length > 0
            && self.file[..self.file_length] != self.main_file[..self.main_length]
    }

    fn header_function(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = self.name_at(system, nodes, 0, 1)?;
        let part = child(system, nodes, 0, 2)?;
        let private = (is_map(system, nodes, part)?
            && (lookup(system, nodes, part, b":static")? != NO_NODE
                || (self.cpp
                    && (lookup(system, nodes, part, b":inline")? != NO_NODE
                        || lookup(system, nodes, part, b":cpp/made")? != NO_NODE))))
            || (self.cpp && name.get().starts_with(b"cxx/"));
        if !private {
            return self.defun(system, nodes);
        }
        if self.unreached(name.get()) {
            self.w(system, b";; not reached, not written: (defn ")?;
            self.w(system, name.get())?;
            self.w(system, b" ..)\n")?;
            return Ok(());
        }
        let before = (self.out.length(), self.pending_length, self.nested_length);
        let lengths = self.decls.lengths();
        let (deferred, strings, callees) = (self.deferred, self.strings, self.callee_count);
        match self.defun(system, nodes) {
            Err(e) if e.code == b"X005" && self.out.length() == before.0 => {
                self.pending_length = before.1;
                self.nested_length = before.2;
                self.decls.truncate(system, lengths);
                self.deferred = deferred;
                self.strings = strings;
                self.callee_count = callees;
                self.ahead = 0;
                self.deduce = false;
                let name = self.name_at(system, nodes, 0, 1)?;
                let w = name.get();
                if !self.note_left_out(w) {
                    return Err(e);
                }
                let mut why = [0u8; 256];
                let n = self.message_length.min(why.len());
                why[..n].copy_from_slice(&self.message[..n]);
                self.w(system, b";; left out, not covered: (defn ")?;
                self.w(system, w)?;
                self.w(system, b" ..): ")?;
                let mut i = 0;
                while i < n {
                    if why[i] == b'\n' {
                        why[i] = b' ';
                    }
                    i += 1;
                }
                self.w(system, &why[..n])?;
                self.w(system, b"\n")?;
                self.note(&[b"`", w, b"` is left out: "]);
                Ok(())
            }
            r => r,
        }
    }

    fn note(&mut self, parts: &[&[u8]]) {
        if self.quiet || self.note_count == NOTES {
            return;
        }
        let mut n = Note::NEW;
        let f = self.file_length.min(n.file.len());
        n.file[..f].copy_from_slice(&self.file[..f]);
        n.file_length = f;
        n.line = self.line;
        n.column = self.column;
        let mut l = 0;
        let mut pi = 0;
        while pi < parts.len() {
            let p = parts[pi];
            let k = p.len().min(n.text.len() - l);
            n.text[l..l + k].copy_from_slice(&p[..k]);
            l += k;
            pi += 1;
        }
        let msg = &self.message[..self.message_length];
        let k = msg.len().min(n.text.len() - l);
        n.text[l..l + k].copy_from_slice(&msg[..k]);
        l += k;
        n.text_length = l;
        self.notes[self.note_count] = n;
        self.note_count += 1;
    }

    fn note_left_out(&mut self, w: &[u8]) -> bool {
        if self.is_left_out(w) {
            return true;
        }
        if self.left_out_count == LEFT_OUT || w.len() > CALLEE_NAME {
            return false;
        }
        let k = self.left_out_count;
        self.left_out[k][..w.len()].copy_from_slice(w);
        self.left_out_lengths[k] = w.len();
        self.left_out_count += 1;
        true
    }

    pub fn is_left_out(&self, name: &[u8]) -> bool {
        let mut k = 0;
        while k < self.left_out_count {
            if &self.left_out[k][..self.left_out_lengths[k]] == name {
                return true;
            }
            k += 1;
        }
        false
    }

    pub fn flush_deferred_aliases(&mut self, system: &mut System) -> Result<(), Fault> {
        let mut i = 0;
        while i < self.deferred_alias_count {
            let (cap, t, weak) = self.deferred_aliases[i];
            self.w(system, b"(defalias ")?;
            self.w(system, cap.get())?;
            if weak {
                self.w(system, b" {:weak true}")?;
            }
            self.w(system, b" ")?;
            self.w(system, t.get())?;
            self.w(system, b")\n")?;
            i += 1;
        }
        self.deferred_alias_count = 0;
        Ok(())
    }

    pub fn flush_deferred_externs(&mut self, system: &mut System) -> Result<(), Fault> {
        let mut i = 0;
        while i < self.deferred_extern_count {
            if !self.deferred_extern_done[i] {
                let (cap, attrs, ty) = self.deferred_externs[i];
                if self.types.type_emitted(ty) {
                    self.deferred_extern_done[i] = true;
                    self.foreign_def(system, cap, &attrs, ty)?;
                }
            }
            i += 1;
        }
        Ok(())
    }

    pub fn add_const_fn(&mut self, name: &[u8], val: i128) {
        if val < i64::MIN as i128 || val > i64::MAX as i128 {
            return;
        }
        let h = fnv1a_name(name);
        let b = (h as usize) & 4095;
        let v = val as i64;
        let mut idx = self.const_fn_heads[b];
        while idx != u16::MAX {
            if self.const_fns[idx as usize].0 == h {
                self.const_fns[idx as usize].1 = v;
                return;
            }
            idx = self.const_fn_next[idx as usize];
        }
        if self.const_fn_count < self.const_fns.len() {
            let pos = self.const_fn_count;
            self.const_fns[pos] = (h, v);
            self.const_fn_next[pos] = self.const_fn_heads[b];
            self.const_fn_heads[b] = pos as u16;
            self.const_fn_count += 1;
        }
    }

    pub fn find_const_fn(&self, name: &Name) -> Option<i128> {
        let h = fnv1a_name(name.get());
        let b = (h as usize) & 4095;
        let mut idx = self.const_fn_heads[b];
        while idx != u16::MAX {
            if self.const_fns[idx as usize].0 == h {
                return Some(self.const_fns[idx as usize].1 as i128);
            }
            idx = self.const_fn_next[idx as usize];
        }
        None
    }

    pub fn node_mentions_symbol(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        target: &Name,
        depth: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE || depth > 96 {
            return Ok(true);
        }
        let n = get(system, nodes, index)?;
        if n.kind == Atom::Symbol {
            return Ok(match symbol(system, nodes, index)? {
                Some(s) => s == *target,
                None => false,
            });
        }
        if n.kind != Atom::List {
            return Ok(false);
        }
        let mut c = first(system, nodes, index)?;
        while c != NO_NODE {
            if self.node_mentions_symbol(system, nodes, c, target, depth + 1)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    pub fn const_return_body(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<Option<i128>, Fault> {
        if index == NO_NODE || depth > 16 {
            return Ok(None);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(None),
        };
        match h.get() {
            b"begin" => {
                let mut c = child(system, nodes, index, 1)?;
                while c != NO_NODE {
                    if is_head(system, nodes, c, b"loc")? {
                        c = next(system, nodes, c)?;
                        continue;
                    }
                    if is_head(system, nodes, c, b"return")? {
                        let e = child(system, nodes, c, 1)?;
                        return if e == NO_NODE {
                            Ok(None)
                        } else {
                            self.constant_value(system, nodes, e)
                        };
                    }
                    if is_head(system, nodes, c, b"if")? {
                        let cond = child(system, nodes, c, 1)?;
                        let then_b = next(system, nodes, cond)?;
                        let else_b = next(system, nodes, then_b)?;
                        if let Some(cv) = self.constant_value(system, nodes, cond)? {
                            let taken = if cv != 0 { then_b } else { else_b };
                            if taken != NO_NODE
                                && let Some(rv) =
                                    self.const_return_body(system, nodes, taken, depth + 1)?
                            {
                                return Ok(Some(rv));
                            }
                            if taken == NO_NODE || self.pure(system, nodes, taken)? {
                                c = next(system, nodes, c)?;
                                continue;
                            }
                        }
                    }
                    if is_head(system, nodes, c, b"begin")? {
                        if let Some(rv) = self.const_return_body(system, nodes, c, depth + 1)? {
                            return Ok(Some(rv));
                        }
                        if child(system, nodes, c, 1)? == NO_NODE {
                            c = next(system, nodes, c)?;
                            continue;
                        }
                    }
                    return Ok(None);
                }
                Ok(None)
            }
            b"return" => {
                let e = child(system, nodes, index, 1)?;
                if e == NO_NODE {
                    Ok(None)
                } else {
                    self.constant_value(system, nodes, e)
                }
            }
            _ => Ok(None),
        }
    }

    pub fn find_inline_template(&self, name: &Name) -> Option<usize> {
        let mut i = 0;
        while i < self.inline_template_count {
            if self.inline_templates[i].name == *name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn add_inline_template(&mut self, name: Name, pos: u64) {
        if self.find_inline_template(&name).is_some() {
            return;
        }
        if self.inline_template_count < INLINE_TEMPLATES {
            let i = self.inline_template_count;
            self.inline_templates[i] = InlineTemplate { name, pos };
            self.inline_template_count += 1;
        }
    }

    fn is_literal_node(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE || depth > 16 {
            return Ok(false);
        }
        let n = get(system, nodes, index)?;
        if n.kind == Atom::Integer || n.kind == Atom::Boolean {
            return Ok(true);
        }
        if n.kind == Atom::List
            && let Some(h) = head(system, nodes, index)?
        {
            if h.is(b"the") || h.is(b"cast") {
                let inner = child(system, nodes, index, 2)?;
                return self.is_literal_node(system, nodes, inner, depth + 1);
            }
            if h.is(b"neg") || h.is(b"not") || h.is(b"bit-not") {
                let inner = child(system, nodes, index, 1)?;
                return self.is_literal_node(system, nodes, inner, depth + 1);
            }
        }
        Ok(false)
    }

    pub fn needs_inline_template(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<bool, Fault> {
        if index == NO_NODE || depth > 128 {
            return Ok(false);
        }
        let n = get(system, nodes, index)?;
        if n.kind != Atom::List {
            return Ok(false);
        }
        if let Some(h) = head(system, nodes, index)? {
            if h.is(b"asm") {
                let mut part = child(system, nodes, index, 1)?;
                if is_map(system, nodes, part)? {
                    part = next(system, nodes, part)?;
                }
                let outputs = if part != NO_NODE {
                    next(system, nodes, part)?
                } else {
                    NO_NODE
                };
                let inputs = if outputs != NO_NODE {
                    next(system, nodes, outputs)?
                } else {
                    NO_NODE
                };
                if inputs != NO_NODE && is_vector(system, nodes, inputs)? {
                    let mut o = first(system, nodes, inputs)?;
                    while o != NO_NODE {
                        let mut p = first(system, nodes, o)?;
                        if symbol(system, nodes, p)?.is_some() {
                            p = next(system, nodes, p)?;
                        }
                        let mut cbuf = [0u8; 16];
                        if let Ok(Some(cl)) = bytes(system, nodes, p, &mut cbuf)
                            && (crate::typing::gnu::immediate_constraint(&cbuf[..cl])
                                || (cl == 1 && cbuf[0] == b'S'))
                        {
                            let expr = next(system, nodes, p)?;
                            if expr != NO_NODE && !self.is_literal_node(system, nodes, expr, 0)? {
                                return Ok(true);
                            }
                        }
                        o = next(system, nodes, o)?;
                    }
                }
                return Ok(false);
            }
            if h.is(b"switch") {
                let cond = child(system, nodes, index, 1)?;
                if symbol(system, nodes, cond)?.is_some() {
                    return Ok(true);
                }
            }
            if h.is(b"call") {
                let callee = child(system, nodes, index, 1)?;
                if let Some(s) = symbol(system, nodes, callee)?
                    && self.find_inline_template(&s).is_some()
                {
                    let mut arg = next(system, nodes, callee)?;
                    while arg != NO_NODE {
                        if !self.is_literal_node(system, nodes, arg, 0)? {
                            return Ok(true);
                        }
                        arg = next(system, nodes, arg)?;
                    }
                }
            }
        }
        let mut c = first(system, nodes, index)?;
        while c != NO_NODE {
            if self.needs_inline_template(system, nodes, c, depth + 1)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        Ok(false)
    }

    pub fn symbolic_address_offset(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut index: u32,
    ) -> Result<Option<(ShortName, i128)>, Fault> {
        let mut depth = 0u32;
        let mut off: i128 = 0;
        while index != NO_NODE && depth < 16 {
            depth += 1;
            if is_head(system, nodes, index, b"cast")? {
                index = child(system, nodes, index, 2)?;
                continue;
            }
            if is_head(system, nodes, index, b"add")? || is_head(system, nodes, index, b"sub")? {
                let is_sub = is_head(system, nodes, index, b"sub")?;
                let a = child(system, nodes, index, 1)?;
                let b = next(system, nodes, a)?;
                if let Some(cv) = self.constant_value(system, nodes, b)? {
                    let ta = self.type_of(system, nodes, a)?;
                    let ta = self.decay(ta)?;
                    let step = if self.types.is_pointer(ta) {
                        let s = self.types.get(self.types.get(ta).inner).size;
                        if s == 0 { 1 } else { s as i128 }
                    } else {
                        1
                    };
                    off += if is_sub { -cv * step } else { cv * step };
                    index = a;
                    continue;
                }
                return Ok(None);
            }
            if is_head(system, nodes, index, b"addr-of")? {
                let mut inner = child(system, nodes, index, 1)?;
                let mut fdepth = 0u32;
                while inner != NO_NODE && fdepth < 16 {
                    fdepth += 1;
                    if is_head(system, nodes, inner, b"field")? {
                        let base = child(system, nodes, inner, 1)?;
                        let fname_node = next(system, nodes, base)?;
                        let bt = self.type_of(system, nodes, base)?;
                        let fsym = match symbol(system, nodes, fname_node)? {
                            Some(s) => s,
                            None => return Ok(None),
                        };
                        let fname = match Name::from(fsym.get()) {
                            Some(n) => n,
                            None => return Ok(None),
                        };
                        match self.field_offset(system, bt, &fname, 0)? {
                            Some((_, fo)) => {
                                off += fo as i128;
                                inner = base;
                                continue;
                            }
                            None => return Ok(None),
                        }
                    }
                    if is_head(system, nodes, inner, b"index")? {
                        let base = child(system, nodes, inner, 1)?;
                        let idx_node = next(system, nodes, base)?;
                        let idx_val = match self.constant_value(system, nodes, idx_node)? {
                            Some(v) => v,
                            None => return Ok(None),
                        };
                        let bt = self.type_of(system, nodes, base)?;
                        let elem = self.types.get(self.types.get(bt).inner).size;
                        off += idx_val * (if elem == 0 { 1 } else { elem as i128 });
                        inner = base;
                        continue;
                    }
                    if is_head(system, nodes, inner, b"deref")? {
                        index = child(system, nodes, inner, 1)?;
                        inner = NO_NODE;
                        break;
                    }
                    break;
                }
                if inner == NO_NODE {
                    continue;
                }
                if let Some(s) = symbol(system, nodes, inner)? {
                    if let Some(l) = self.local(&s) {
                        if l.is_static {
                            return Ok(Some((l.cap, off)));
                        }
                        return Ok(None);
                    }
                    if let Some(sn) = ShortName::from(s.get()) {
                        return Ok(Some((sn, off)));
                    }
                }
                return Ok(None);
            }
            if let Some(s) = symbol(system, nodes, index)? {
                if let Some(l) = self.local(&s) {
                    if !l.const_sym.is_empty() {
                        return Ok(Some((l.const_sym, l.const_sym_off + off)));
                    }
                    return Ok(None);
                }
                if let Some(e) = self.decls.find(system, &s)?
                    && (e.meaning == Meaning::Function || self.types.get(e.ty).kind == Kind::Array)
                    && let Some(sn) = ShortName::from(s.get())
                {
                    return Ok(Some((sn, off)));
                }
            }
            break;
        }
        Ok(None)
    }

    pub fn symbolic_address(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<ShortName>, Fault> {
        match self.symbolic_address_offset(system, nodes, index)? {
            Some((sym, 0)) => Ok(Some(sym)),
            _ => Ok(None),
        }
    }

    pub fn get_or_add_spec(
        &mut self,
        template_idx: usize,
        base_name: &Name,
        arg_count: u8,
        has_const: &[bool; MAX_SPEC_ARGS],
        const_vals: &[i128; MAX_SPEC_ARGS],
        has_sym: &[bool; MAX_SPEC_ARGS],
        const_syms: &[ShortName; MAX_SPEC_ARGS],
        const_sym_offs: &[i128; MAX_SPEC_ARGS],
        ne_param: u8,
        ne_field: ShortName,
        ne_val: i128,
    ) -> Option<usize> {
        let mut i = 0;
        while i < self.spec_count {
            let s = &self.specs[i];
            if s.template as usize == template_idx
                && s.arg_count == arg_count
                && s.ne_param == ne_param
                && (ne_param == u8::MAX || (s.ne_field == ne_field && s.ne_val == ne_val))
            {
                let mut same = true;
                let mut k = 0usize;
                while k < arg_count as usize && k < MAX_SPEC_ARGS {
                    if s.has_const[k] != has_const[k]
                        || (has_const[k] && s.const_vals[k] != const_vals[k])
                        || s.has_sym[k] != has_sym[k]
                        || (has_sym[k]
                            && (s.const_syms[k] != const_syms[k]
                                || s.const_sym_offs[k] != const_sym_offs[k]))
                    {
                        same = false;
                        break;
                    }
                    k += 1;
                }
                if same {
                    return Some(i);
                }
            }
            i += 1;
        }
        if self.spec_count >= MAX_SPECS {
            return None;
        }
        let idx = self.spec_count;
        let mut nbuf = Text::new();
        nbuf.put(base_name.get());
        nbuf.put(b"__s");
        nbuf.number(idx as i64);
        let spec_name = Name::from(nbuf.get())?;
        self.specs[idx] = InlineSpec {
            template: template_idx as u16,
            spec_name,
            arg_count,
            has_const: *has_const,
            const_vals: *const_vals,
            has_sym: *has_sym,
            const_syms: *const_syms,
            const_sym_offs: *const_sym_offs,
            ne_param,
            ne_field,
            ne_val,
            declared: false,
        };
        self.spec_count += 1;
        Some(idx)
    }

    fn opaque_records(&mut self, system: &mut System) -> Result<(), Fault> {
        if self.cpp {
            let mut recs = [0u32; 256];
            let mut count = 0;
            let mut overflow = false;
            let mut t = 0;
            while t < self.types.count() {
                let e = self.types.get(t);
                if e.kind == Kind::Record
                    && !e.volatile
                    && !e.atomic
                    && !self.types.declared_before(t)
                    && !self.should_prune_type(t)
                {
                    let mut name = Text::new();
                    self.types.record_name(t, &mut name);
                    let nb = name.get();
                    if !nb.is_empty() && !nb.contains(&b' ') {
                        if count < 256 {
                            recs[count] = t;
                            count += 1;
                        } else {
                            overflow = true;
                        }
                    }
                }
                t += 1;
            }
            if !overflow {
                let mut i = 1;
                while i < count {
                    let key = recs[i];
                    let mut kn = Text::new();
                    self.types.record_name(key, &mut kn);
                    let mut j = i;
                    while j > 0 {
                        let mut prev = Text::new();
                        self.types.record_name(recs[j - 1], &mut prev);
                        if prev.get() > kn.get() {
                            recs[j] = recs[j - 1];
                            j -= 1;
                        } else {
                            break;
                        }
                    }
                    recs[j] = key;
                    i += 1;
                }
                let mut i = 0;
                while i < count {
                    let mut name = Text::new();
                    self.types.record_name(recs[i], &mut name);
                    self.w(system, b"(declare-record ")?;
                    self.w(system, name.get())?;
                    self.w(system, b")\n")?;
                    i += 1;
                }
                return Ok(());
            }
            let mut t = 0;
            while t < self.types.count() {
                let e = self.types.get(t);
                if e.kind == Kind::Record
                    && !e.volatile
                    && !e.atomic
                    && !self.types.declared_before(t)
                    && !self.should_prune_type(t)
                {
                    let mut name = Text::new();
                    self.types.record_name(t, &mut name);
                    let nb = name.get();
                    if !nb.is_empty() && !nb.contains(&b' ') {
                        self.w(system, b"(declare-record ")?;
                        self.w(system, nb)?;
                        self.w(system, b")\n")?;
                    }
                }
                t += 1;
            }
            return Ok(());
        }
        let mut t = 0;
        while t < self.types.count() {
            let e = self.types.get(t);
            if (e.kind == Kind::Record || e.kind == Kind::Union)
                && (!e.complete || e.forward)
                && !e.volatile
                && !e.atomic
                && !self.types.declared_before(t)
                && !self.should_prune_type(t)
            {
                let mut name = Text::new();
                self.types.record_name(t, &mut name);
                let nb = name.get();
                if !nb.is_empty() && !nb.contains(&b' ') {
                    self.w(system, b"(declare-record ")?;
                    self.w(system, nb)?;
                    if !e.complete && e.typedef {
                        self.w(system, b" {:c/typedef true}")?;
                    }
                    self.w(system, b")\n")?;
                }
            }
            t += 1;
        }
        Ok(())
    }

    fn aliases(&mut self, system: &mut System) -> Result<(), Fault> {
        let a = self.types.aliases();
        let mut k = 0;
        while k < a.len() {
            self.alias_form(system, a[k].2, a[k].1)?;
            k += 1;
        }
        let c = self.types.characters();
        k = 0;
        while self.cpp && k < c.len() {
            self.alias_form(system, c[k].2, c[k].1)?;
            k += 1;
        }
        Ok(())
    }

    fn alias_form(&mut self, system: &mut System, name: &[u8], t: u32) -> Result<(), Fault> {
        self.w(system, b"(deftype ")?;
        self.w(system, name)?;
        self.w(system, b" ")?;
        self.spell(system, t)?;
        self.w(system, b")\n")
    }

    pub fn loc(&mut self, system: &mut System, nodes: &mut Nodes, index: u32) -> Result<(), Fault> {
        let f = child(system, nodes, index, 1)?;
        let mut name = [0u8; 1024];
        if f != NO_NODE
            && let Ok(Some(k)) = bytes(system, nodes, f, &mut name)
        {
            self.file[..k].copy_from_slice(&name[..k]);
            self.file_length = k;
        }
        let l = child(system, nodes, index, 2)?;
        if let Some(l) = literal(system, nodes, l)? {
            self.line = l as u32;
        }
        let c = child(system, nodes, index, 3)?;
        if let Some(c) = literal(system, nodes, c)? {
            self.column = c as u32;
        }
        Ok(())
    }

    fn static_assert(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Fault> {
        let e = child(system, nodes, index, 1)?;
        match self.constant_value(system, nodes, e)? {
            Some(0) => Err(Fault::new(b"X006", b"static assertion failed")),
            Some(_) => Ok(()),
            None if self.cpp => Ok(()),
            None => Err(self.uncovered(&[b"a `_Static_assert` whose condition is not constant"])),
        }
    }

    pub fn deftype(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
    ) -> Result<(), Fault> {
        let name = self.name_at(system, nodes, at, 1)?;
        let mut t = child(system, nodes, at, 2)?;
        let mut callback = false;
        if is_map(system, nodes, t)? {
            if self.callback_attribute(system, nodes, t)? {
                callback = true;
            } else if !self.quiet_typedef_attributes(system, nodes, t)? {
                return Err(self.uncovered(&[b"an attribute on the typedef `", name.get(), b"`"]));
            }
            t = next(system, nodes, t)?;
        }
        let ty = if name.is(b"size_t") {
            USIZE
        } else if name.is(b"ptrdiff_t") || name.is(b"ssize_t") {
            ISIZE
        } else {
            self.ctype(system, nodes, t)?
        };
        let ty = if callback {
            self.types.callback(ty)?
        } else {
            ty
        };
        if !self.cpp {
            self.types.name_unnamed(ty, name.get());
        }
        let value = self.cpp_const_levels(system, nodes, t)? as i64;
        let mut ty = ty;
        if value == 0
            && at == 0
            && let Some(a) = self.types.alias(name.get(), ty)?
        {
            if self.quiet {
                if self.in_header() {
                    self.mark_type_header(a);
                } else {
                    self.mark_type_main(a);
                }
            } else if !self.should_prune_type(a) {
                self.w(system, b"(deftype ")?;
                self.w(system, name.get())?;
                self.w(system, b" ")?;
                self.spell(system, ty)?;
                self.w(system, b")\n")?;
            }
            ty = a;
        } else if value == 0 && at == 0 {
            let tag = self.types.get(ty).name;
            let w = tag.get();
            let own = if w.starts_with(b"struct.") {
                &w[7..]
            } else if w.starts_with(b"union.") {
                &w[6..]
            } else {
                w
            };
            let mut spelled = Text::new();
            self.types.spell(ty, &mut spelled);
            if own != name.get()
                && spelled.get() != name.get()
                && self.name_record(system, name.get(), ty)?
                && !self.types.get(ty).complete
            {
                if self.quiet {
                    if self.in_header() {
                        self.mark_type_header(ty);
                    } else {
                        self.mark_type_main(ty);
                    }
                } else if !self.should_prune_type(ty) {
                    self.w(system, b"(deftype ")?;
                    self.w(system, name.get())?;
                    self.w(system, b" ")?;
                    self.spell(system, ty)?;
                    self.w(system, b")\n")?;
                    self.mark_record_name_written(system, name.get())?;
                }
            }
        }
        self.decls.add(
            system,
            &Entry {
                name,
                cap: name,
                meaning: Meaning::Typedef,
                ty,
                value,
            },
        )
    }

    pub fn name_at(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        n: u32,
    ) -> Result<Name, Fault> {
        let c = child(system, nodes, index, n)?;
        match symbol(system, nodes, c)? {
            Some(s) => Ok(s),
            None => Err(self.uncovered(&[b"a form without a name"])),
        }
    }

    pub fn settle_tags(&mut self, system: &mut System) -> Result<(), Fault> {
        let mut t = 0;
        while t < self.types.count() {
            let e = self.types.get(t);
            let kind = if self.cpp {
                e.kind == Kind::Union
            } else {
                e.kind == Kind::Record || e.kind == Kind::Union
            };
            let opaque = !self.cpp && e.kind == Kind::Record && !e.complete;
            if kind && (e.complete || opaque) && !e.plain {
                self.settle_tag(system, t)?;
            }
            t += 1;
        }
        Ok(())
    }

    fn settle_tag(&mut self, system: &mut System, t: u32) -> Result<(), Fault> {
        let e = self.types.get(t);
        let tag = match crate::typing::types::c_tag(e.name.get()) {
            Some((_, tag)) => Name::from(self.types.tag_of(tag)),
            None => None,
        };
        let tag = match tag {
            Some(tag)
                if !cap_common::lisp::forms::is_built_in_type(tag.get())
                    && !cap_common::lisp::forms::is_head(tag.get()) =>
            {
                tag
            }
            _ => return Ok(()),
        };
        if self.types.has_tag_conflict(e.kind, &e.name, tag.get()) {
            return Ok(());
        }
        let free = match self.decls.find(system, &tag)? {
            None => Some(false),
            Some(d) => {
                let named = self.types.get(d.ty);
                match d.meaning {
                    Meaning::Typedef if named.kind == e.kind && named.name == e.name => Some(true),
                    Meaning::Function
                        if !self.decls.marked(system, &tag, false)? || cap_name(&tag) != tag =>
                    {
                        Some(false)
                    }
                    Meaning::Global if d.cap != tag => Some(false),
                    _ => None,
                }
            }
        };
        if let Some(typedef) = free {
            self.types.set_plain(t, typedef);
        }
        Ok(())
    }

    pub fn record(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        union: bool,
    ) -> Result<(), Fault> {
        let name = self.name_at(system, nodes, at, 1)?;
        let kind = if union { Kind::Union } else { Kind::Record };
        let t = self.types.tagged(kind, &name)?;
        if self.quiet && at == 0 {
            if self.in_header() {
                self.mark_type_header(t);
            } else {
                self.mark_type_main(t);
            }
        }
        let mut part = child(system, nodes, at, 2)?;
        let mut packed = false;
        let mut pack_align = 0u64;
        let mut aligned = 0u64;
        if is_map(system, nodes, part)? {
            self.record_attributes(
                system,
                nodes,
                part,
                &mut packed,
                &mut pack_align,
                &mut aligned,
            )?;
            part = next(system, nodes, part)?;
        }
        if part == NO_NODE {
            return Ok(());
        }
        if !is_vector(system, nodes, part)? {
            return Err(self.uncovered(&[b"a record without a field vector: `", name.get(), b"`"]));
        }
        let fresh = !self.decls.has_fields(system, t)?;
        if fresh && (!self.quiet || self.ahead != 0) && (!self.cpp || union) {
            self.settle_tag(system, t)?;
        }
        let mut size = 0u64;
        let mut bits = 0u64;
        let mut align = 1u64;
        let mut c = first(system, nodes, part)?;
        let mut has_lease = false;
        let mut k = 0;
        let saved_record = self.current_record;
        self.current_record = name;
        while c != NO_NODE {
            let mut fname = match symbol(system, nodes, c)? {
                Some(s) => s,
                None => {
                    self.current_record = saved_record;
                    return Err(self.uncovered(&[b"a field without a name"]));
                }
            };
            let tn = next(system, nodes, c)?;
            let mut ft = match self.ctype(system, nodes, tn) {
                Ok(v) => v,
                Err(e) => {
                    self.current_record = saved_record;
                    return Err(e);
                }
            };
            let mut after = next(system, nodes, tn)?;
            let mut bits_width: Option<u64> = None;
            let mut anonymous_field = false;
            let mut field_aligned = 0u64;
            if is_map(system, nodes, after)? {
                let bn = lookup(system, nodes, after, b":bits")?;
                if bn != NO_NODE
                    && let Some(bv) = self.constant_value(system, nodes, bn)?
                    && bv >= 0
                {
                    bits_width = Some(bv as u64);
                }
                if lookup(system, nodes, after, b":anonymous")? != NO_NODE {
                    anonymous_field = true;
                }
                field_aligned = self.field_alignment(system, nodes, after)?;
                after = next(system, nodes, after)?;
            }
            if (anonymous_field || bits_width.is_some()) && fname.get() == b"_" {
                let mut abuf = [0u8; 32];
                let prefix: &[u8] = if anonymous_field {
                    b"__anon_"
                } else {
                    b"__pad_"
                };
                abuf[..prefix.len()].copy_from_slice(prefix);
                let mut d = [0u8; 20];
                let dn = cap_common::text::number::decimal(k as u64, &mut d);
                abuf[prefix.len()..prefix.len() + dn].copy_from_slice(&d[..dn]);
                if let Some(an) = Name::from(&abuf[..prefix.len() + dn]) {
                    fname = an;
                }
            }
            let mut f = self.types.get(ft);
            let is_fam = f.kind == Kind::Fam || (f.kind == Kind::Array && f.length == NO_LENGTH);
            if !f.complete && !is_fam {
                self.current_record = saved_record;
                return Err(self.uncovered(&[b"field `", fname.get(), b"` of incomplete type"]));
            }
            if is_fam {
                if union || k == 0 || after != NO_NODE {
                    self.current_record = saved_record;
                    return Err(self.uncovered(&[b"flexible array member `", fname.get(), b"`"]));
                }
                if f.kind != Kind::Fam {
                    ft = self.types.fam(f.inner)?;
                    f = self.types.get(ft);
                }
            }
            let mut fa = if packed {
                1
            } else if pack_align > 0 && pack_align < f.align {
                pack_align
            } else {
                f.align
            };
            if field_aligned > fa {
                fa = field_aligned;
            }
            let mut offset = 0;
            if union {
                if f.size > size {
                    size = f.size;
                }
            } else if let Some(w) = bits_width {
                let unit = fa * 8;
                if w == 0 {
                    if unit > 0 {
                        bits = bits.div_ceil(unit) * unit;
                    }
                    offset = bits / 8;
                } else {
                    if !packed
                        && pack_align == 0
                        && unit > 0
                        && bits / unit != (bits + w - 1) / unit
                    {
                        bits = bits.div_ceil(unit) * unit;
                    }
                    offset = bits / 8;
                    bits += w;
                    let used = bits.div_ceil(8);
                    if used > size {
                        size = used;
                    }
                }
            } else {
                offset = bits.div_ceil(8).div_ceil(fa) * fa;
                bits = (offset + f.size) * 8;
                if offset + f.size > size {
                    size = offset + f.size;
                }
            }
            if fa > align {
                align = fa;
            }
            if !union && self.types.holds_lease(ft) {
                has_lease = true;
            }
            if fresh {
                self.decls.add_field(
                    system,
                    &Field {
                        record: t,
                        name: fname,
                        ty: ft,
                        offset: offset as u32,
                    },
                )?;
                let mask = self.cpp_const_levels(system, nodes, tn)?;
                if mask != 0 {
                    self.cpp_note_field_consts(t, &fname, mask)?;
                }
            }
            k += 1;
            c = after;
        }
        if aligned > align {
            align = aligned;
        }
        size = size.div_ceil(align) * align;
        self.types.complete(t, size, align);
        if has_lease {
            self.types.set_has_lease(t, true);
        }
        let writing = !(self.quiet
            || (self.ahead == 1 && self.deferred == 0)
            || (self.ahead == 2 && self.deferred > 0)
            || (at == 0 && self.should_prune_type(t)));
        if writing {
            self.w(system, if union { b"(union " } else { b"(record " })?;
            let mut written = Text::new();
            self.types.record_name(t, &mut written);
            self.w(system, written.get())?;
            self.w(system, b" {:repr :c")?;
            if self.types.get(t).typedef {
                self.w(system, b", :c/typedef true")?;
            }
            if has_lease {
                self.w(system, b", :regions [a]")?;
            }
            self.cpp_record_attributes(system, nodes, at)?;
            if packed {
                self.w(system, b", :packed true")?;
            } else if pack_align > 0 {
                self.w(system, b", :packed ")?;
                self.number(system, pack_align as i128)?;
            }
            if aligned > 0 {
                self.w(system, b", :align ")?;
                self.number(system, aligned as i128)?;
            }
            self.w(system, b"} [")?;
            let mut c2 = first(system, nodes, part)?;
            let mut k2 = 0usize;
            while c2 != NO_NODE {
                let mut fname = match symbol(system, nodes, c2)? {
                    Some(s) => s,
                    None => {
                        self.current_record = saved_record;
                        return Err(self.uncovered(&[b"a field without a name"]));
                    }
                };
                let tn = next(system, nodes, c2)?;
                let mut ft = match self.ctype(system, nodes, tn) {
                    Ok(v) => v,
                    Err(e) => {
                        self.current_record = saved_record;
                        return Err(e);
                    }
                };
                let mut after = next(system, nodes, tn)?;
                let mut capture = Name::new();
                let mut default_val = NO_NODE;
                let mut bits_width: Option<u64> = None;
                let mut anonymous_field = false;
                let mut field_aligned = 0u64;
                let mut field_map = NO_NODE;
                if is_map(system, nodes, after)? {
                    field_map = after;
                    if self.cpp {
                        let v = lookup(system, nodes, after, b":cpp/capture")?;
                        if v != NO_NODE
                            && let Some(s) = symbol(system, nodes, v)?
                        {
                            capture = s;
                        }
                        let dv = lookup(system, nodes, after, b":cpp/default")?;
                        if dv != NO_NODE {
                            default_val = dv;
                        }
                    }
                    let bn = lookup(system, nodes, after, b":bits")?;
                    if bn != NO_NODE
                        && let Some(bv) = self.constant_value(system, nodes, bn)?
                        && bv >= 0
                    {
                        bits_width = Some(bv as u64);
                    }
                    if lookup(system, nodes, after, b":anonymous")? != NO_NODE {
                        anonymous_field = true;
                    }
                    field_aligned = self.field_alignment(system, nodes, after)?;
                    after = next(system, nodes, after)?;
                }
                if (anonymous_field || bits_width.is_some()) && fname.get() == b"_" {
                    let mut abuf = [0u8; 32];
                    let prefix: &[u8] = if anonymous_field {
                        b"__anon_"
                    } else {
                        b"__pad_"
                    };
                    abuf[..prefix.len()].copy_from_slice(prefix);
                    let mut d = [0u8; 20];
                    let dn = cap_common::text::number::decimal(k2 as u64, &mut d);
                    abuf[prefix.len()..prefix.len() + dn].copy_from_slice(&d[..dn]);
                    if let Some(an) = Name::from(&abuf[..prefix.len() + dn]) {
                        fname = an;
                    }
                }
                let f = self.types.get(ft);
                let is_fam =
                    f.kind == Kind::Fam || (f.kind == Kind::Array && f.length == NO_LENGTH);
                if is_fam && f.kind != Kind::Fam {
                    ft = self.types.fam(f.inner)?;
                }
                let mut field_text = Text::new();
                if k2 > 0 {
                    field_text.put(b", ");
                }
                field_text.put(fname.get());
                field_text.put(b" ");
                self.types.spell(ft, &mut field_text);
                let mask = self.cpp_const_levels(system, nodes, tn)?;
                let mut keys = Text::new();
                if is_restrict(system, nodes, tn)? {
                    keys.put(b", :restrict true");
                }
                if !capture.get().is_empty() {
                    keys.put(b", :cpp/capture ");
                    keys.put(capture.get());
                }
                if default_val != NO_NODE
                    && let Some(cv) = self.constant_value(system, nodes, default_val)?
                {
                    keys.put(b", :cpp/default ");
                    let mut dbuf = [0u8; 32];
                    let dn = if cv < 0 {
                        keys.put(b"-");
                        cap_common::text::number::decimal(cv.unsigned_abs() as u64, &mut dbuf)
                    } else {
                        cap_common::text::number::decimal(cv as u64, &mut dbuf)
                    };
                    keys.put(&dbuf[..dn]);
                }
                if let Some(bw) = bits_width {
                    keys.put(b", :bits ");
                    let mut d = [0u8; 20];
                    let dn = cap_common::text::number::decimal(bw, &mut d);
                    keys.put(&d[..dn]);
                }
                if field_aligned > 0 {
                    keys.put(b", :align ");
                    let mut d = [0u8; 20];
                    let dn = cap_common::text::number::decimal(field_aligned, &mut d);
                    keys.put(&d[..dn]);
                }
                if field_map != NO_NODE {
                    self.field_safety_attributes(system, nodes, field_map, &mut keys)?;
                }
                if let Some(h) = head(system, nodes, tn)?
                    && h.is(b"attributes")
                {
                    let amap = child(system, nodes, tn, 1)?;
                    if amap != NO_NODE && is_map(system, nodes, amap)? {
                        self.field_safety_attributes(system, nodes, amap, &mut keys)?;
                    }
                }
                if mask != 0 {
                    keys.put(b", ");
                    crate::typing::cpp::put_const_levels(&mut keys, b":cpp/const", mask);
                }
                self.cpp_fn_consts(system, nodes, tn, true, &mut keys)?;
                if keys.length > 0 {
                    field_text.put(b" {");
                    field_text.put(&keys.get()[2..]);
                    field_text.put(b"}");
                }
                if field_text.full {
                    self.current_record = saved_record;
                    return Err(Fault::new(b"R010", b"a record field too long to write"));
                }
                self.w(system, field_text.get())?;
                k2 += 1;
                c2 = after;
            }
            self.w(system, b"])\n")?;
            self.types.mark_emitted(t);
        }
        self.current_record = saved_record;
        if writing && self.cpp {
            let rmap = child(system, nodes, at, 2)?;
            if rmap != NO_NODE && is_map(system, nodes, rmap)? {
                let dv = lookup(system, nodes, rmap, b":destructor")?;
                if dv != NO_NODE
                    && let Some(dtor) = symbol(system, nodes, dv)?
                    && let Some(e) = self.decls.find(system, &dtor)?
                    && self.types.get(e.ty).kind == Kind::Function
                {
                    self.mention(system, &dtor, e.ty)?;
                }
            }
        }
        if writing {
            let mut names = Text::new();
            self.types.record_typedefs(t, &mut names, !self.quiet);
            self.w(system, names.get())?;
            self.flush_deferred_externs(system)?;
        }
        Ok(())
    }

    fn record_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        packed: &mut bool,
        pack_align: &mut u64,
        aligned: &mut u64,
    ) -> Result<(), Fault> {
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let key = match symbol(system, nodes, k)? {
                Some(s) => s,
                None => Name::new(),
            };
            let v = next(system, nodes, k)?;
            if key.is(b":packed") {
                let vn = get(system, nodes, v)?;
                if vn.kind == Atom::Boolean
                    || (symbol(system, nodes, v)?.is_some()
                        && self.constant_value(system, nodes, v)?.is_none())
                {
                    *packed = true;
                } else if let Some(a) = self.constant_value(system, nodes, v)? {
                    if a > 0 && (a & (a - 1)) == 0 && a <= 4096 {
                        *pack_align = a as u64;
                    } else {
                        return Err(self.uncovered(&[
                            b"a `#pragma pack` alignment that is not a power of two up to 4096",
                        ]));
                    }
                } else {
                    *packed = true;
                }
            } else if key.is(b":aligned") {
                let a = self.alignment(system, nodes, v)?;
                if a > *aligned {
                    *aligned = a;
                }
            } else if !key.is(b":may_alias")
                && !key.is(b":unused")
                && !key.is(b":designated_init")
                && !key.is(b":no_randomize_layout")
                && !key.is(b":randomize_layout")
                && !key.is(b":btf_type_tag")
                && !key.is(b":cheri_no_subobject_bounds")
                && !key.is(b":cheri_no_provenance")
                && !key.is(b":cheri_subobject_bounds_use_remaining_size")
                && !key.is(b":transparent_union")
                && !self.cpp_record_attribute(&key)
            {
                return Err(self.uncovered(&[b"attribute `", &key.get()[1..], b"` on a record"]));
            }
            k = next(system, nodes, v)?;
        }
        Ok(())
    }

    fn field_safety_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        out: &mut Text,
    ) -> Result<(), Fault> {
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let v = next(system, nodes, k)?;
            if let Some(key) = symbol(system, nodes, k)? {
                let raw = key.get();
                let word = if raw.starts_with(b":") {
                    &raw[1..]
                } else {
                    raw
                };
                let meta_key: Option<&[u8]> = match word {
                    b"counted_by" | b"__counted_by__" => Some(b"counted-by"),
                    b"sized_by" | b"__sized_by__" => Some(b"sized-by"),
                    b"ended_by" | b"__ended_by__" => Some(b"ended-by"),
                    b"counted_by_or_null" | b"__counted_by_or_null__" => {
                        Some(b"counted-by-or-null")
                    }
                    b"sized_by_or_null" | b"__sized_by_or_null__" => Some(b"sized-by-or-null"),
                    b"owner" | b"gsl/owner" => Some(b"owner"),
                    _ => None,
                };
                if let Some(mk) = meta_key {
                    let mut b = [0u8; 256];
                    if mk == b"owner" {
                        out.put(b", :owner true");
                    } else if let Ok(Some(s)) = symbol(system, nodes, v) {
                        out.put(b", :");
                        out.put(mk);
                        out.put(b" ");
                        out.put(s.get());
                    } else if let Ok(Some(n)) = bytes(system, nodes, v, &mut b)
                        && n > 0
                    {
                        out.put(b", :");
                        out.put(mk);
                        out.put(b" ");
                        out.string(&b[..n]);
                    } else if let Ok(Some(c)) = self.constant_value(system, nodes, v) {
                        out.put(b", :");
                        out.put(mk);
                        out.put(b" ");
                        out.number(c as i64);
                    }
                }
            }
            k = next(system, nodes, v)?;
        }
        Ok(())
    }

    fn field_alignment(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
    ) -> Result<u64, Fault> {
        let mut aligned = 0u64;
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let key = match symbol(system, nodes, k)? {
                Some(s) => s,
                None => Name::new(),
            };
            let v = next(system, nodes, k)?;
            if key.is(b":aligned") {
                let a = self.alignment(system, nodes, v)?;
                if a > aligned {
                    aligned = a;
                }
            }
            k = next(system, nodes, v)?;
        }
        Ok(aligned)
    }

    pub fn alignment(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        v: u32,
    ) -> Result<u64, Fault> {
        if get(system, nodes, v)?.kind == Atom::Boolean {
            return Ok(16);
        }
        if let Some(h) = symbol(system, nodes, v)?
            && h.is(b"true")
        {
            return Ok(16);
        }
        match self.constant_value(system, nodes, v)? {
            Some(a) if a > 0 && (a & (a - 1)) == 0 => Ok(a as u64),
            _ => {
                Err(self
                    .uncovered(&[b"an `aligned` attribute that is not a constant power of two"]))
            }
        }
    }

    pub fn enumeration(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
    ) -> Result<(), Fault> {
        let name = self.name_at(system, nodes, at, 1)?;
        let mut part = child(system, nodes, at, 2)?;
        let mut map = NO_NODE;
        let mut underlying = None;
        let mut scoped = false;
        let mut packed = false;
        if is_map(system, nodes, part)? {
            map = part;
            let u = lookup(system, nodes, part, b":cpp/underlying")?;
            if u != NO_NODE {
                underlying = Some(self.ctype(system, nodes, u)?);
            }
            scoped = lookup(system, nodes, part, b":cpp/scoped")? != NO_NODE;
            packed = lookup(system, nodes, part, b":packed")? != NO_NODE;
            part = next(system, nodes, part)?;
        }
        let fixed = match underlying {
            Some(t) => Some(t),
            None if scoped => Some(I32),
            None => None,
        };
        if part == NO_NODE {
            let mut ty = fixed.unwrap_or(U32);
            if self.cpp {
                let r = if self.types.get(self.types.plain(ty)).kind == Kind::Bool {
                    U8
                } else {
                    ty
                };
                ty = self.enum_type(&name, r)?;
            }
            return self.decls.add(
                system,
                &Entry {
                    name,
                    cap: name,
                    meaning: Meaning::Typedef,
                    ty,
                    value: 0,
                },
            );
        }
        let (low, high) = match fixed {
            Some(t) => self.range(t),
            None => (i64::MIN as i128, u64::MAX as i128),
        };
        let named_cpp_enum = self.cpp && !name.get().starts_with(b"enum.anonymous-");
        let mut enum_consts = [NO_BODY; 256];
        let mut enum_const_count = 0usize;
        let mut enum_const_overflow = false;
        let mut value: i128 = 0;
        let mut negative = false;
        let mut min_val: i128 = 0;
        let mut max_val: i128 = 0;
        let mut any_val = false;
        let mut c = first(system, nodes, part)?;
        while c != NO_NODE {
            let cn = get(system, nodes, c)?;
            let is_bool_enum = cn.kind == Atom::Boolean;
            let cname = if is_bool_enum {
                Name::from(if cn.value != 0 { b"true" } else { b"false" }).unwrap_or(Name::new())
            } else {
                match symbol(system, nodes, c)? {
                    Some(s) => s,
                    None => return Err(self.uncovered(&[b"an enumerator without a name"])),
                }
            };
            let v = next(system, nodes, c)?;
            if let Some(s) = symbol(system, nodes, v)?
                && s.is(b"_")
            {
            } else {
                value = match self.constant_value(system, nodes, v)? {
                    Some(x) => x,
                    None => {
                        return Err(self.uncovered(&[b"an enumerator whose value is not constant"]));
                    }
                };
            }
            if value < low || value > high {
                return Err(self.uncovered(&[b"an enumerator wider than its enum's type"]));
            }
            if !any_val {
                min_val = value;
                max_val = value;
                any_val = true;
            } else {
                if value < min_val {
                    min_val = value;
                }
                if value > max_val {
                    max_val = value;
                }
            }
            if value < 0 {
                negative = true;
            }
            if !is_bool_enum {
                let (cty, cspell): (u32, &[u8]) =
                    if value >= i32::MIN as i128 && value <= i32::MAX as i128 {
                        (I32, b" i32 ")
                    } else if value >= 0 && value <= u32::MAX as i128 {
                        (U32, b" u32 ")
                    } else if value < 0 {
                        (I64, b" i64 ")
                    } else {
                        (U64, b" u64 ")
                    };
                let cap_cname = cap_name(&cname);
                self.decls.add(
                    system,
                    &Entry {
                        name: cname,
                        cap: cap_cname,
                        meaning: Meaning::Constant,
                        ty: cty,
                        value: value as i64,
                    },
                )?;
                if self.quiet && at == 0 {
                    let ci = if self.in_header() {
                        self.mark_reach_prunable(cname.get())
                    } else {
                        self.mark_reach_root(cname.get())
                    };
                    if named_cpp_enum {
                        if enum_const_count < enum_consts.len() {
                            enum_consts[enum_const_count] = ci;
                            enum_const_count += 1;
                        } else {
                            enum_const_overflow = true;
                        }
                    }
                }
                if !named_cpp_enum
                    && !(at == 0
                        && self.flags.prune_headers
                        && self.in_header()
                        && self.unreached(cname.get()))
                {
                    self.w(system, b"(def ^:const ")?;
                    self.w(system, cap_cname.get())?;
                    self.w(system, cspell)?;
                    if cty == I32 {
                        self.number(system, value as i32 as i128)?;
                    } else {
                        self.number(system, value)?;
                    }
                    self.w(system, b")\n")?;
                }
            }
            value += 1;
            c = next(system, nodes, v)?;
        }
        let repr = match fixed {
            Some(t) => t,
            None if packed => {
                if negative {
                    if min_val >= i8::MIN as i128 && max_val <= i8::MAX as i128 {
                        I8
                    } else if min_val >= i16::MIN as i128 && max_val <= i16::MAX as i128 {
                        I16
                    } else if min_val >= i32::MIN as i128 && max_val <= i32::MAX as i128 {
                        I32
                    } else {
                        I64
                    }
                } else if max_val <= u8::MAX as i128 {
                    U8
                } else if max_val <= u16::MAX as i128 {
                    U16
                } else if max_val <= u32::MAX as i128 {
                    U32
                } else {
                    U64
                }
            }
            None if negative => {
                if min_val >= i32::MIN as i128 && max_val <= i32::MAX as i128 {
                    I32
                } else {
                    I64
                }
            }
            None => {
                if max_val <= u32::MAX as i128 {
                    U32
                } else {
                    U64
                }
            }
        };
        let repr = if named_cpp_enum && self.types.get(self.types.plain(repr)).kind == Kind::Bool {
            U8
        } else {
            repr
        };
        let ty = if named_cpp_enum {
            let ty = self.enum_type(&name, repr)?;
            if self.quiet && at == 0 {
                if self.in_header() && !enum_const_overflow {
                    self.mark_type_header(ty);
                    let mut ei = 0;
                    while ei < enum_const_count {
                        self.reach_use_type_from(enum_consts[ei], ty);
                        ei += 1;
                    }
                } else {
                    self.mark_type_main(ty);
                }
            }
            if !self.quiet && !(at == 0 && self.should_prune_type(ty)) {
                self.enum_form(system, nodes, &name, map, ty, part)?;
            }
            ty
        } else {
            repr
        };
        self.decls.add(
            system,
            &Entry {
                name,
                cap: name,
                meaning: Meaning::Typedef,
                ty,
                value: 0,
            },
        )
    }

    fn enum_type(&mut self, name: &Name, repr: u32) -> Result<u32, Fault> {
        match self.types.enumeration(name.get(), repr)? {
            Some(t) => Ok(t),
            None => Err(Fault::new(b"R010", b"an enum's name longer than 64 bytes")),
        }
    }

    fn range(&self, t: u32) -> (i128, i128) {
        let e = self.types.get(self.types.plain(t));
        let bits = if e.size >= 16 { 127 } else { e.size * 8 };
        if e.kind == Kind::Bool {
            return (0, 1);
        }
        if e.signed {
            let h = (1i128 << (bits - 1)) - 1;
            (-h - 1, h)
        } else if bits >= 127 {
            (0, i128::MAX)
        } else {
            (0, (1i128 << bits) - 1)
        }
    }

    fn enum_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        map: u32,
        ty: u32,
        cases: u32,
    ) -> Result<(), Fault> {
        let repr = self.types.plain(ty);
        let mut written = false;
        self.w(system, b"(enum ")?;
        self.w(system, name.get())?;
        self.w(system, b" {")?;
        let mut any = false;
        if map != NO_NODE {
            let mut k = first(system, nodes, map)?;
            while k != NO_NODE {
                let v = next(system, nodes, k)?;
                let skip = match symbol(system, nodes, k)? {
                    Some(s) => s.is(b":cpp/underlying"),
                    None => false,
                };
                written |= skip;
                if !skip {
                    if any {
                        self.w(system, b", ")?;
                    }
                    self.raw(system, nodes, k)?;
                    self.w(system, b" ")?;
                    self.raw(system, nodes, v)?;
                    any = true;
                }
                k = next(system, nodes, v)?;
            }
        }
        if written {
            if any {
                self.w(system, b", ")?;
            }
            self.w(system, b":cpp/fixed true")?;
        }
        self.w(system, b"} ")?;
        self.spell(system, repr)?;
        self.w(system, b" [")?;
        let mut c = first(system, nodes, cases)?;
        let mut n = 0;
        while c != NO_NODE {
            let cname = match symbol(system, nodes, c)? {
                Some(s) => s,
                None => return Err(self.uncovered(&[b"an enumerator without a name"])),
            };
            let value = match self.decls.find(system, &cname)? {
                Some(e) => e.value,
                None => 0,
            };
            let full = cname.get();
            let mut dot = full.len();
            while dot > 0 && full[dot - 1] != b'.' {
                dot -= 1;
            }
            let mut written = Text::new();
            written.put(name.get());
            written.put(b".");
            written.put(&full[dot..]);
            let cap = match Name::from(written.get()) {
                Some(c) => c,
                None => {
                    return Err(Fault::new(
                        b"R010",
                        b"an enumerator's name longer than 260 bytes",
                    ));
                }
            };
            self.decls.add(
                system,
                &Entry {
                    name: cname,
                    cap,
                    meaning: Meaning::Constant,
                    ty,
                    value,
                },
            )?;
            if n > 0 {
                self.w(system, b", ")?;
            }
            self.w(system, &written.get()[name.get().len() + 1..])?;
            self.w(system, b" ")?;
            self.number(system, value as i128)?;
            n += 1;
            let v = next(system, nodes, c)?;
            c = next(system, nodes, v)?;
        }
        self.w(system, b"])\n")
    }

    pub fn set_declaring(&mut self, name: &[u8]) {
        if name.len() <= self.declaring.len() {
            self.declaring[..name.len()].copy_from_slice(name);
            self.declaring_length = name.len();
        } else {
            self.declaring_length = 0;
        }
    }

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

    pub fn attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        on: &[u8],
        out: &mut Text,
    ) -> Result<(), Fault> {
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let key = match symbol(system, nodes, k)? {
                Some(s) => s,
                None => Name::new(),
            };
            let v = next(system, nodes, k)?;
            let word = if key.length > 0 {
                &key.get()[1..]
            } else {
                key.get()
            };
            match word {
                b"always_inline" | b"clang/always_inline" | b"gnu/always_inline" => {
                    if !self.has_key(out, b"inline") {
                        out.put(b", :inline :always");
                    }
                }
                b"noinline" | b"clang/noinline" | b"gnu/noinline" => {
                    if !self.has_key(out, b"inline") {
                        out.put(b", :inline :never");
                    }
                }
                b"static" | b"private" => {
                    if !self.has_key(out, b"private") {
                        out.put(b", :private true");
                    }
                }
                b"used" | b"weak" | b"naked" | b"noreturn" | b"_Noreturn" => {
                    if !self.has_key(out, word) {
                        out.put(b", :");
                        out.put(word);
                        out.put(b" true");
                    }
                }
                b"section" | b"alias" => {
                    let mut b = [0u8; 256];
                    match bytes(system, nodes, v, &mut b) {
                        Ok(Some(n)) => {
                            if !self.has_key(out, word) {
                                out.put(b", :");
                                out.put(word);
                                out.put(b" ");
                                out.string(&b[..n]);
                            }
                        }
                        _ => {
                            return Err(self.uncovered(&[b"`", word, b"` without a string"]));
                        }
                    }
                }
                b"aligned" | b"gnu/aligned" | b"clang/aligned" => {
                    let a = self.alignment(system, nodes, v)?;
                    if !self.has_key(out, b"align") {
                        out.put(b", :align ");
                        out.number(a as i64);
                    }
                }
                b"inline" if self.cpp && (on == b"function" || on == b"variable") => {
                    out.put(b", :cpp/inline true");
                }
                b"cpp/in-class" if self.cpp && on == b"function" => {
                    out.put(b", :cpp/in-class true");
                }
                b"cpp/template" if self.cpp && on == b"function" => {
                    out.put(b", :cpp/template true");
                }
                b"cpp/deducing-this" if self.cpp && on == b"function" => {
                    out.put(b", :cpp/deducing-this true");
                }
                b"noexcept" if self.cpp && on == b"function" => {
                    out.put(b", :noexcept true");
                }
                b"explicit" if self.cpp && on == b"function" => {
                    out.put(b", :explicit true");
                }
                b"inline"
                | b"extern"
                | b"register"
                | b"auto"
                | b"unused"
                | b"maybe_unused"
                | b"cold"
                | b"hot"
                | b"nonnull"
                | b"pure"
                | b"const"
                | b"warn_unused_result"
                | b"nodiscard"
                | b"deprecated"
                | b"format"
                | b"nothrow"
                | b"leaf"
                | b"malloc"
                | b"returns_nonnull"
                | b"unprototyped"
                | b"gnu_inline"
                | b"visibility"
                | b"noinline_hint"
                | b"no_stack_protector"
                | b"__no_stack_protector__"
                | b"clang/no_builtin"
                | b"no_builtin"
                | b"noexcept"
                | b"thunk"
                | b"this-offset"
                | b"thread-local"
                | b"coroutine"
                | b"export"
                | b"exported"
                | b"explicit"
                | b"mutable"
                | b"no-unique-address"
                | b"fallthrough"
                | b"likely"
                | b"unlikely"
                | b"nodebug"
                | b"__nodebug__"
                | b"exclude_from_explicit_instantiation"
                | b"__exclude_from_explicit_instantiation__"
                | b"abi_tag"
                | b"__abi_tag__"
                | b"enable_if"
                | b"__enable_if__"
                | b"type_visibility"
                | b"__type_visibility__"
                | b"internal_linkage"
                | b"__internal_linkage__"
                | b"diagnose_if"
                | b"__diagnose_if__"
                | b"trivial_abi"
                | b"__trivial_abi__"
                | b"preferred_name"
                | b"__preferred_name__"
                | b"standalone_debug"
                | b"__standalone_debug__"
                | b"overloadable"
                | b"__overloadable__"
                | b"clang/trivial_abi"
                | b"clang/no_destroy"
                | b"no_destroy"
                | b"noclone"
                | b"noipa"
                | b"flatten"
                | b"nonstring"
                | b"uninitialized"
                | b"retain"
                | b"assume_aligned"
                | b"alloc_size"
                | b"alloc_align"
                | b"error"
                | b"warning"
                | b"diagnose_as_builtin"
                | b"externally_visible"
                | b"copy"
                | b"latent_entropy"
                | b"no_caller_saved_registers"
                | b"preserve_most"
                | b"btf_type_tag"
                | b"hotpatch"
                | b"designated_init"
                | b"no_randomize_layout"
                | b"randomize_layout"
                | b"pass_object_size"
                | b"pass_dynamic_object_size"
                | b"may_alias"
                | b"cheri_no_provenance"
                | b"cheri_subobject_bounds_use_remaining_size"
                | b"assume"
                | b"format_arg"
                | b"sentinel"
                | b"artificial"
                | b"optimize" => {}
                b"lifetimebound" | b"__lifetimebound__" | b"clang/lifetimebound" => {
                    if !self.has_key(out, b"lifetimebound") {
                        out.put(b", :lifetimebound true");
                    }
                }
                b"noescape" | b"__noescape__" | b"clang/noescape" => {
                    if !self.has_key(out, b"noescape") {
                        out.put(b", :noescape true");
                    }
                }
                b"gsl/owner" | b"owner" | b"__owner__" => {
                    if !self.has_key(out, b"owner") {
                        out.put(b", :owner true");
                    }
                }
                b"counted_by"
                | b"__counted_by__"
                | b"clang/counted_by"
                | b"sized_by"
                | b"__sized_by__"
                | b"clang/sized_by"
                | b"ended_by"
                | b"__ended_by__"
                | b"clang/ended_by"
                | b"counted_by_or_null"
                | b"__counted_by_or_null__"
                | b"clang/counted_by_or_null"
                | b"sized_by_or_null"
                | b"__sized_by_or_null__"
                | b"clang/sized_by_or_null"
                | b"lifetime_capture_by"
                | b"__lifetime_capture_by__"
                | b"clang/lifetime_capture_by"
                | b"consumable"
                | b"__consumable__"
                | b"clang/consumable"
                | b"param_typestate"
                | b"__param_typestate__"
                | b"clang/param_typestate"
                | b"return_typestate"
                | b"__return_typestate__"
                | b"clang/return_typestate"
                | b"callable_when"
                | b"__callable_when__"
                | b"clang/callable_when" => {
                    let meta_key: &[u8] = if word.ends_with(b"counted_by_or_null")
                        || word.ends_with(b"counted_by_or_null__")
                    {
                        b"counted-by-or-null"
                    } else if word.ends_with(b"sized_by_or_null")
                        || word.ends_with(b"sized_by_or_null__")
                    {
                        b"sized-by-or-null"
                    } else if word.ends_with(b"counted_by") || word.ends_with(b"counted_by__") {
                        b"counted-by"
                    } else if word.ends_with(b"sized_by") || word.ends_with(b"sized_by__") {
                        b"sized-by"
                    } else if word.ends_with(b"ended_by") || word.ends_with(b"ended_by__") {
                        b"ended-by"
                    } else if word.ends_with(b"lifetime_capture_by")
                        || word.ends_with(b"lifetime_capture_by__")
                    {
                        b"lifetime-capture-by"
                    } else if word.ends_with(b"param_typestate")
                        || word.ends_with(b"param_typestate__")
                    {
                        b"param-typestate"
                    } else if word.ends_with(b"return_typestate")
                        || word.ends_with(b"return_typestate__")
                    {
                        b"return-typestate"
                    } else if word.ends_with(b"callable_when") || word.ends_with(b"callable_when__")
                    {
                        b"callable-when"
                    } else {
                        b"consumable"
                    };
                    if !self.has_key(out, meta_key) {
                        let mut b = [0u8; 256];
                        if let Ok(Some(s)) = symbol(system, nodes, v) {
                            out.put(b", :");
                            out.put(meta_key);
                            out.put(b" ");
                            out.put(s.get());
                        } else if let Ok(Some(n)) = bytes(system, nodes, v, &mut b)
                            && n > 0
                        {
                            out.put(b", :");
                            out.put(meta_key);
                            out.put(b" ");
                            out.string(&b[..n]);
                        } else if let Ok(Some(c)) = self.constant_value(system, nodes, v) {
                            out.put(b", :");
                            out.put(meta_key);
                            out.put(b" ");
                            out.number(c as i64);
                        }
                    }
                }
                b"no_instrument_function" | b"no_profile_instrument_function" => {
                    if on == b"function" && !self.has_key(out, b"no-instrument") {
                        out.put(b", :no-instrument true");
                    }
                }
                b"no_sanitize"
                | b"__no_sanitize__"
                | b"no_sanitize_address"
                | b"no_sanitize_thread"
                | b"no_sanitize_undefined"
                | b"disable_sanitizer_instrumentation" => {
                    if on == b"function" && !self.has_key(out, b"no-sanitize") {
                        out.put(b", :no-sanitize true");
                    }
                }
                b"no_sanitize_coverage" => {
                    if on == b"function" && !self.has_key(out, b"no-sanitize-cov") {
                        out.put(b", :no-sanitize-cov true");
                    }
                }
                b"patchable_function_entry" => {
                    if on == b"function"
                        && let Some(0) = self.constant_value(system, nodes, v).unwrap_or(None)
                        && !self.has_key(out, b"no-patchable")
                    {
                        out.put(b", :no-patchable true");
                    }
                }
                b"nocaprelocs" => {
                    if on == b"function" && !self.has_key(out, b"no-cap-relocs") {
                        out.put(b", :no-cap-relocs true");
                    }
                }
                b"cheri_no_subobject_bounds" if !self.types.target.cheriot => {}
                b"access" | b"returns_twice" => {}
                b"cleanup" | b"__cleanup__" => {
                    if let Ok(Some(s)) = symbol(system, nodes, v)
                        && !self.has_key(out, b"cleanup")
                    {
                        out.put(b", :cleanup ");
                        out.put(s.get());
                    } else {
                        return Err(self.uncovered(&[b"the `cleanup` attribute"]));
                    }
                }
                b"asm" => {
                    let mut b = [0u8; 256];
                    match bytes(system, nodes, v, &mut b) {
                        Ok(Some(n))
                            if self.declaring_length > 0
                                && b[..n] == self.declaring[..self.declaring_length] => {}
                        Ok(Some(n))
                            if (on == b"function" || on == b"variable")
                                && n > 0
                                && is_symbol_text(&b[..n]) =>
                        {
                            self.asm_label = Text::new();
                            self.asm_label.put(&b[..n]);
                        }
                        _ => {
                            return Err(self.uncovered(&[b"attribute `asm` naming another symbol"]));
                        }
                    }
                }
                _ if word.starts_with(b"cpp/") => {
                    let mut b = [0u8; 256];
                    match bytes(system, nodes, v, &mut b) {
                        Ok(Some(n))
                            if word == b"cpp/constexpr"
                                && on == b"function"
                                && &b[..n] == b"constexpr" =>
                        {
                            out.put(b", :const true");
                        }
                        Ok(Some(n)) if word == b"cpp/constexpr" && &b[..n] == b"consteval" => {
                            out.put(b", :const true, :cpp/constexpr \"consteval\"");
                        }
                        Ok(Some(n)) => {
                            out.put(b", :");
                            out.put(word);
                            out.put(b" ");
                            out.string(&b[..n]);
                        }
                        _ => return Err(self.uncovered(&[b"`:", word, b"` without a string"])),
                    }
                }
                b"cap/total" if on == b"function" => {
                    if !self.has_key(out, b"total") {
                        out.put(b", :total true");
                    }
                }
                b"cap/decreases" | b"cap/invariant" | b"cap/effects" if on == b"function" => {
                    let (key_name, key_out): (&[u8], &[u8]) = if word == b"cap/decreases" {
                        (b"decreases", b", :decreases ")
                    } else if word == b"cap/invariant" {
                        (b"invariant", b", :invariant ")
                    } else {
                        (b"effects", b", :effects ")
                    };
                    let mut b = [0u8; 512];
                    match bytes(system, nodes, v, &mut b) {
                        Ok(Some(n)) if n > 0 => {
                            if !self.has_key(out, key_name) {
                                out.put(key_out);
                                out.put(&b[..n]);
                            }
                        }
                        _ => return Err(self.uncovered(&[b"`", word, b"` without a string"])),
                    }
                }
                b"cap/requires" | b"cap/pre" | b"cap/ensures" | b"cap/post"
                    if on == b"function" =>
                {
                    let is_pre = word == b"cap/requires" || word == b"cap/pre";
                    let mut seen_before = false;
                    let mut prev = first(system, nodes, map)?;
                    while prev != NO_NODE && prev != k {
                        let pv = next(system, nodes, prev)?;
                        let pkey = match symbol(system, nodes, prev)? {
                            Some(s) => s,
                            None => Name::new(),
                        };
                        let pword = if pkey.length > 0 {
                            &pkey.get()[1..]
                        } else {
                            pkey.get()
                        };
                        let same = if is_pre {
                            pword == b"cap/requires" || pword == b"cap/pre"
                        } else {
                            pword == b"cap/ensures" || pword == b"cap/post"
                        };
                        if same {
                            seen_before = true;
                            break;
                        }
                        prev = if pv == NO_NODE {
                            NO_NODE
                        } else {
                            next(system, nodes, pv)?
                        };
                    }
                    if !seen_before {
                        out.put(if is_pre { b", :pre [" } else { b", :post [" });
                        let mut first_item = true;
                        let mut cur = k;
                        while cur != NO_NODE {
                            let cv = next(system, nodes, cur)?;
                            let ckey = match symbol(system, nodes, cur)? {
                                Some(s) => s,
                                None => Name::new(),
                            };
                            let cword = if ckey.length > 0 {
                                &ckey.get()[1..]
                            } else {
                                ckey.get()
                            };
                            let same = if is_pre {
                                cword == b"cap/requires" || cword == b"cap/pre"
                            } else {
                                cword == b"cap/ensures" || cword == b"cap/post"
                            };
                            if same && cv != NO_NODE {
                                let mut b = [0u8; 512];
                                match bytes(system, nodes, cv, &mut b) {
                                    Ok(Some(n)) if n > 0 => {
                                        if !first_item {
                                            out.put(b" ");
                                        }
                                        first_item = false;
                                        out.put(&b[..n]);
                                    }
                                    _ => {
                                        return Err(self.uncovered(&[
                                            b"`cap::",
                                            cword,
                                            b"` without a string",
                                        ]));
                                    }
                                }
                            }
                            cur = if cv == NO_NODE {
                                NO_NODE
                            } else {
                                next(system, nodes, cv)?
                            };
                        }
                        out.put(b"]");
                    }
                }
                _ => match crate::typing::cheriot::find(word) {
                    Some(row) => {
                        if row.on == b"pointer-type" {
                            if on == b"function" {
                                self.cheriot_attribute(system, nodes, word, &row, v, out)?
                            }
                        } else if row.on != on {
                            return Err(self.misplaced(&[
                                b"attribute `",
                                word,
                                b"` belongs on a ",
                                row.on,
                                b", not a ",
                                on,
                            ]));
                        } else {
                            self.cheriot_attribute(system, nodes, word, &row, v, out)?
                        }
                    }
                    None => return Err(self.uncovered(&[b"attribute `", word, b"`"])),
                },
            }
            k = next(system, nodes, v)?;
        }
        Ok(())
    }

    fn cheriot_attribute(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        word: &[u8],
        row: &crate::typing::cheriot::Row,
        v: u32,
        out: &mut Text,
    ) -> Result<(), Fault> {
        let count = crate::typing::cheriot::argument_count(row);
        let mut pieces = [Text::new(), Text::new()];
        if count > 2 {
            return Err(self.uncovered(&[b"attribute `", word, b"` with more than two arguments"]));
        }
        let mut i = 0;
        while i < count {
            let node = if count == 1 {
                v
            } else {
                child(system, nodes, v, i as u32)?
            };
            if node == NO_NODE {
                return Err(self.uncovered(&[b"attribute `", word, b"` needs its arguments"]));
            }
            let kind = crate::typing::cheriot::argument_kind(row, i);
            match kind {
                b"text" | b"permissions" => {
                    let mut b = [0u8; 256];
                    match bytes(system, nodes, node, &mut b) {
                        Ok(Some(n)) => pieces[i].string(&b[..n]),
                        _ => {
                            return Err(self.uncovered(&[
                                b"attribute `",
                                word,
                                b"` needs a string",
                            ]));
                        }
                    }
                }
                b"integer" => match self.constant_value(system, nodes, node)? {
                    Some(n) if n >= 0 => pieces[i].number(n as i64),
                    _ => {
                        return Err(self.uncovered(&[b"attribute `", word, b"` needs a constant"]));
                    }
                },
                b"word" => match symbol(system, nodes, node)? {
                    Some(s) => {
                        pieces[i].put(b":");
                        pieces[i].put(s.get());
                    }
                    None => return Err(self.uncovered(&[b"attribute `", word, b"` needs a name"])),
                },
                _ => {
                    return Err(self.uncovered(&[
                        b"attribute `",
                        word,
                        b"`: the table's argument kind is unknown",
                    ]));
                }
            }
            i += 1;
        }
        out.put(b", ");
        let lisp = row.lisp;
        let mut at = 0;
        while at < lisp.len() {
            if lisp[at] == b'%'
                && at + 1 < lisp.len()
                && (lisp[at + 1] == b'1' || lisp[at + 1] == b'2')
            {
                let p = (lisp[at + 1] - b'1') as usize;
                out.put(pieces[p].get());
                at += 2;
            } else {
                out.put(&lisp[at..at + 1]);
                at += 1;
            }
        }
        Ok(())
    }

    pub fn foreign_def(
        &mut self,
        system: &mut System,
        c: Name,
        attrs: &Text,
        ty: u32,
    ) -> Result<(), Fault> {
        let mut meta = Text::new();
        meta.put(b", :extern true");
        meta.put(attrs.get());
        self.w(system, b"(def ")?;
        self.write_meta(system, &meta)?;
        self.w(system, c.get())?;
        self.w(system, b" ")?;
        self.spell(system, ty)?;
        self.w(system, b")\n")
    }

    fn global(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let at = child(system, nodes, 0, 1)?;
        let (at, constant) = const_name(system, nodes, at)?;
        let name = match symbol(system, nodes, at)? {
            Some(s) => s,
            None => return Err(self.uncovered(&[b"a form without a name"])),
        };
        let mut part = child(system, nodes, 0, 2)?;
        let mut attrs = Text::new();
        let mut external = false;
        let mut thread = false;
        let mut map = NO_NODE;
        if is_map(system, nodes, part)? {
            external = lookup(system, nodes, part, b":extern")? != NO_NODE;
            thread = lookup(system, nodes, part, b":_Thread_local")? != NO_NODE
                || lookup(system, nodes, part, b":thread_local")? != NO_NODE;
            map = part;
            part = next(system, nodes, part)?;
        }
        if thread {
            return Err(self.uncovered(&[b"`_Thread_local`"]));
        }
        let init = next(system, nodes, part)?;
        let mut ty =
            if init != NO_NODE && crate::typing::statements::is_auto_shape(system, nodes, part)? {
                let t = self.type_of(system, nodes, init)?;
                self.decay(t)?
            } else {
                let t = self.ctype(system, nodes, part)?;
                self.sized(system, nodes, t, init)?
            };
        if map != NO_NODE {
            let on: &[u8] = if self.types.get(ty).kind == Kind::Function {
                b"function"
            } else {
                if lookup(system, nodes, map, b":cheri_ccallback")? != NO_NODE
                    || lookup(system, nodes, map, b":cheriot_ccallback")? != NO_NODE
                {
                    ty = self.types.callback(ty)?;
                }
                b"variable"
            };
            self.set_declaring(name.get());
            self.attributes(system, nodes, map, on, &mut attrs)?;
            self.declaring_length = 0;
        }
        if self.types.get(ty).kind == Kind::Function {
            let m = self.result_call_attributes(system, nodes, init)?;
            if m != NO_NODE {
                self.set_declaring(name.get());
                let r = self.attributes(system, nodes, m, b"function", &mut attrs);
                self.declaring_length = 0;
                r?;
            }
        }
        let result = self.cpp_fn_result(system, nodes, part)?;
        let (key, mask): (&[u8], u32) = if result != NO_NODE {
            (
                b":cpp/result-const",
                self.cpp_const_levels(system, nodes, result)?,
            )
        } else {
            (b":cpp/const", self.cpp_const_levels(system, nodes, part)?)
        };
        if mask != 0 && !constant {
            attrs.put(b", ");
            crate::typing::cpp::put_const_levels(&mut attrs, key, mask);
        } else if !self.cpp
            && !constant
            && init != NO_NODE
            && self.types.get(ty).kind != Kind::Function
            && self.type_const_levels(system, nodes, part)? & 1 != 0
        {
            attrs.put(b", :cpp/const [0]");
        }
        if self.types.get(ty).kind != Kind::Function {
            self.cpp_fn_consts(system, nodes, part, false, &mut attrs)?;
        }
        let levels = if result == NO_NODE {
            (mask as i64) << 8
        } else {
            0
        };
        if self.types.get(ty).kind == Kind::Function {
            return self.function_declaration(system, nodes, name, ty, attrs);
        }
        if self.quiet {
            self.reach_use_type(ty);
        }
        if is_restrict(system, nodes, part)? {
            attrs.put(b", :restrict true");
        }
        let asm_label = self.asm_label;
        self.asm_label = Text::new();
        if map != NO_NODE
            && lookup(system, nodes, map, b":register")? != NO_NODE
            && asm_label.length > 0
        {
            if let (Some(sn), Some(sr)) = (
                ShortName::from(name.get()),
                ShortName::from(asm_label.get()),
            ) {
                self.add_global_reg(sn, sr);
            }
            if self.decls.find(system, &name)?.is_none() {
                self.decls.add(
                    system,
                    &Entry {
                        name,
                        cap: cap_name(&name),
                        meaning: Meaning::Global,
                        ty,
                        value: 1 | levels,
                    },
                )?;
            }
            return Ok(());
        }
        let is_weak_now = self.has_key(&attrs, b"weak");
        let prev_weak = match self.decls.find(system, &name)? {
            Some(e) => e.meaning == Meaning::Global && (e.value & (1i64 << 60)) != 0,
            None => false,
        };
        let weak_bit: i64 = if is_weak_now || prev_weak {
            1i64 << 60
        } else {
            0
        };
        if prev_weak && !is_weak_now {
            attrs.put(b", :weak true");
        }
        if let Some(target) = self.alias(&attrs) {
            let cap = cap_name(&name);
            let t = cap_name(&target);
            if !self.quiet {
                self.w(system, b"(asm-global ")?;
                if is_weak_now {
                    self.w(system, b"(.weak ")?;
                } else {
                    self.w(system, b"(.globl ")?;
                }
                self.w(system, cap.get())?;
                self.w(system, b") (.set ")?;
                self.w(system, cap.get())?;
                self.w(system, b" ")?;
                self.w(system, t.get())?;
                self.w(system, b"))\n")?;
                let mut fmeta = Text::new();
                if is_weak_now {
                    fmeta.put(b", :weak true");
                }
                self.foreign_def(system, cap, &fmeta, ty)?;
            }
            return self.decls.add(
                system,
                &Entry {
                    name,
                    cap,
                    meaning: Meaning::Global,
                    ty,
                    value: 1 | levels | weak_bit,
                },
            );
        }
        if external && init == NO_NODE {
            let mut cap = Text::new();
            cap.put(b"c/");
            if asm_label.length > 0 {
                cap.put(asm_label.get());
            } else {
                cap.put(name.get());
            }
            let c = match Name::from(cap.get()) {
                Some(c) => c,
                None => name,
            };
            let ty = if self.types.get(ty).kind == Kind::Void {
                U8
            } else {
                ty
            };
            if self.quiet {
                let te = self.types.get(ty);
                if te.kind == Kind::Record || te.kind == Kind::Union {
                    self.types.mark_forward(ty);
                }
                if let Some(prev) = self.decls.find(system, &name)? {
                    if weak_bit != 0 && (prev.value & (1i64 << 60)) == 0 {
                        let mut updated = prev;
                        updated.value |= weak_bit;
                        self.decls.add(system, &updated)?;
                    }
                    return Ok(());
                }
                return self.decls.add(
                    system,
                    &Entry {
                        name,
                        cap: c,
                        meaning: Meaning::Global,
                        ty,
                        value: 1 | levels | weak_bit,
                    },
                );
            }
            if self.decls.marked(system, &name, true)? {
                return Ok(());
            }
            if self.flags.prune_headers && self.in_header() && self.unreached(name.get()) {
                return Ok(());
            }
            let (emit_cap, mut emit_ty) = match self.decls.find(system, &name)? {
                Some(e) => {
                    let t = if self.types.get(ty).complete {
                        ty
                    } else {
                        e.ty
                    };
                    (e.cap, t)
                }
                None => {
                    self.decls.add(
                        system,
                        &Entry {
                            name,
                            cap: c,
                            meaning: Meaning::Global,
                            ty,
                            value: 1 | levels | weak_bit,
                        },
                    )?;
                    (c, ty)
                }
            };
            let ee = self.types.get(emit_ty);
            if ee.kind == Kind::Record || ee.kind == Kind::Union {
                self.types.mark_forward(emit_ty);
            } else if !ee.complete {
                if ee.kind == Kind::Array && self.types.get(ee.inner).complete {
                    emit_ty = self.types.array(ee.inner, 0)?;
                } else {
                    return Err(self.uncovered(&[
                        b"extern global `",
                        name.get(),
                        b"` of incomplete type",
                    ]));
                }
            }
            self.decls.mark(system, &name, true)?;
            if !self.quiet
                && self.types.get(emit_ty).kind == Kind::Array
                && !self.types.type_emitted(emit_ty)
            {
                if self.deferred_extern_count < DEFERRED_EXTERNS {
                    let i = self.deferred_extern_count;
                    self.deferred_externs[i] = (emit_cap, attrs, emit_ty);
                    self.deferred_extern_done[i] = false;
                    self.deferred_extern_count += 1;
                }
                return Ok(());
            }
            return self.foreign_def(system, emit_cap, &attrs, emit_ty);
        }
        if self.quiet && init != NO_NODE {
            self.decls.mark(system, &name, false)?;
        }
        if !self.quiet && init != NO_NODE {
            self.decls.mark(system, &name, true)?;
        }
        let is_constexpr =
            map != NO_NODE && lookup(system, nodes, map, b":cpp/constexpr")? != NO_NODE;
        let const_val = if self.cpp
            && init != NO_NODE
            && (mask & 1 != 0 || constant || is_constexpr)
            && self.types.is_integer(ty)
        {
            self.constant_value(system, nodes, init)?
        } else {
            None
        };
        let prev_complete_ty = if !self.quiet
            && !self.types.get(ty).complete
            && init == NO_NODE
            && self.types.get(ty).kind == Kind::Array
            && let Some(prev) = self.decls.find(system, &name)?
            && self.types.get(prev.ty).complete
        {
            Some(prev.ty)
        } else {
            None
        };
        let decl_ty = prev_complete_ty.unwrap_or(ty);
        self.decls.add(
            system,
            &Entry {
                name,
                cap: name,
                meaning: if const_val.is_some() {
                    Meaning::ConstGlobal
                } else {
                    Meaning::Global
                },
                ty: decl_ty,
                value: match const_val {
                    Some(v) => v as i64,
                    None => levels | weak_bit,
                },
            },
        )?;
        if !self.quiet
            && self.flags.prune_headers
            && self.in_header()
            && map != NO_NODE
            && lookup(system, nodes, map, b":static")? != NO_NODE
            && self.unreached(name.get())
        {
            return Ok(());
        }
        if !self.types.get(ty).complete {
            let ee = self.types.get(ty);
            if init == NO_NODE && ee.kind == Kind::Array && self.types.get(ee.inner).complete {
                let emit_ty = prev_complete_ty.unwrap_or(self.types.array(ee.inner, 0)?);
                if !self.quiet {
                    let fwd_attrs = Text::new();
                    self.foreign_def(system, name, &fwd_attrs, emit_ty)?;
                }
                return Ok(());
            }
            return Err(self.uncovered(&[b"global `", name.get(), b"` of incomplete type"]));
        }
        if !self.quiet && init == NO_NODE && self.decls.marked(system, &name, false)? {
            if !self.decls.marked(system, &name, true)? {
                self.decls.mark(system, &name, true)?;
                let fwd_attrs = Text::new();
                self.foreign_def(system, name, &fwd_attrs, ty)?;
            }
            return Ok(());
        }
        if !self.quiet {
            self.decls.mark(system, &name, true)?;
        }
        if init != NO_NODE && self.types.is_integer(ty) && only_constexpr(attrs.get()) {
            let n = get(system, nodes, init)?;
            if n.kind == Atom::Integer || n.kind == Atom::Boolean {
                let cap_nm = cap_name(&name);
                self.w(system, b"(def ^:const ")?;
                self.w(system, cap_nm.get())?;
                self.w(system, b" ")?;
                self.spell(system, ty)?;
                self.w(system, b" ")?;
                self.constant_initializer(system, nodes, init, ty)?;
                return self.w(system, b")\n");
            }
        }
        if self.ahead != 0 {
            let saved_ce = self.in_constexpr_global;
            self.in_constexpr_global = is_constexpr;
            let r = self.global_text(system, nodes, &name, constant, &attrs, ty, init);
            self.in_constexpr_global = saved_ce;
            return r;
        }
        let strings = self.strings;
        let saved_ce = self.in_constexpr_global;
        self.in_constexpr_global = is_constexpr;
        self.ahead = 1;
        let r = self.global_text(system, nodes, &name, constant, &attrs, ty, init);
        self.ahead = 0;
        self.in_constexpr_global = saved_ce;
        r?;
        self.flush(system)?;
        self.strings = strings;
        self.in_constexpr_global = is_constexpr;
        self.ahead = 2;
        let r = self.global_text(system, nodes, &name, constant, &attrs, ty, init);
        self.ahead = 0;
        self.in_constexpr_global = saved_ce;
        r?;
        if !self.quiet && asm_label.length > 0 {
            self.w(system, b"(asm-global (.globl ")?;
            self.w(system, asm_label.get())?;
            self.w(system, b") (.set ")?;
            self.w(system, asm_label.get())?;
            self.w(system, b" ")?;
            self.w(system, name.get())?;
            self.w(system, b"))\n")?;
        }
        Ok(())
    }

    fn pure_initializer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
    ) -> Result<bool, Fault> {
        if init == NO_NODE {
            return Ok(true);
        }
        if is_vector(system, nodes, init)? {
            let mut c = first(system, nodes, init)?;
            while c != NO_NODE {
                let v = if is_head(system, nodes, c, b"designate")? {
                    child(system, nodes, c, 2)?
                } else {
                    c
                };
                if !self.pure_initializer(system, nodes, v)? {
                    return Ok(false);
                }
                c = next(system, nodes, c)?;
            }
            return Ok(true);
        }
        self.pure(system, nodes, init)
    }

    #[allow(clippy::too_many_arguments)]
    fn global_text(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        constant: bool,
        attrs: &Text,
        ty: u32,
        init: u32,
    ) -> Result<(), Fault> {
        if self.cpp
            && init != NO_NODE
            && !self.in_constexpr_global
            && !self.pure_initializer(system, nodes, init)?
        {
            self.w(system, b"(def ")?;
            self.write_meta(system, attrs)?;
            self.w(system, name.get())?;
            self.w(system, b" ")?;
            self.spell(system, ty)?;
            self.w(system, b" ")?;
            self.zero(system, ty)?;
            self.w(system, b")\n")?;
            let mut sname = [0u8; 256];
            let nb = name.get();
            let mut sn = 0usize;
            while sn < nb.len() && sn < sname.len() {
                let ch = nb[sn];
                sname[sn] = if ch.is_ascii_alphanumeric() || ch == b'_' {
                    ch
                } else {
                    b'_'
                };
                sn += 1;
            }
            let saved_local = self.local_count;
            let saved_counter = self.counter;
            let saved_hoisted = self.hoisted_count;
            let saved_hoisted_next = self.hoisted_next;
            self.local_count = 0;
            self.counter = 0;
            self.hoisted_count = 0;
            self.hoisted_next = 0;
            self.w(system, b"(defn __cxx_dyn_init_")?;
            self.w(system, &sname[..sn])?;
            self.w(system, b" {:private true} [] unit\n(set! ")?;
            self.w(system, name.get())?;
            self.w(system, b" ")?;
            let r = self.initializer(system, nodes, init, ty, false);
            self.local_count = saved_local;
            self.counter = saved_counter;
            self.hoisted_count = saved_hoisted;
            self.hoisted_next = saved_hoisted_next;
            r?;
            self.w(
                system,
                b"))\n(def ^{:private true, :used true, :section \".init_array\"} __cap_dyn_init_array_",
            )?;
            self.w(system, &sname[..sn])?;
            self.w(system, b" (fn [] unit) __cxx_dyn_init_")?;
            self.w(system, &sname[..sn])?;
            return self.w(system, b")\n");
        }
        self.w(system, b"(def ")?;
        if constant {
            self.w(system, b"^:const ")?;
        } else {
            self.write_meta(system, attrs)?;
        }
        self.w(system, name.get())?;
        self.w(system, b" ")?;
        self.spell(system, ty)?;
        self.w(system, b" ")?;
        if init == NO_NODE {
            self.zero(system, ty)?;
        } else {
            self.constant_initializer(system, nodes, init, ty)?;
        }
        self.w(system, b")\n")
    }

    pub fn write_meta(&mut self, system: &mut System, attrs: &Text) -> Result<(), Fault> {
        if attrs.length == 0 {
            return Ok(());
        }
        if attrs.full {
            return Err(Fault::new(b"R010", b"an attribute map too long to write"));
        }
        self.w(system, b"^{")?;
        let mut copy = [0u8; 1024];
        let n = attrs.length - 2;
        copy[..n].copy_from_slice(&attrs.bytes[2..attrs.length]);
        self.w(system, &copy[..n])?;
        self.w(system, b"} ")
    }

    pub fn write_map(&mut self, system: &mut System, attrs: &Text) -> Result<(), Fault> {
        if attrs.length == 0 {
            return Ok(());
        }
        if attrs.full {
            return Err(Fault::new(b"R010", b"an attribute map too long to write"));
        }
        self.w(system, b" {")?;
        let mut copy = [0u8; 1024];
        let n = attrs.length - 2;
        copy[..n].copy_from_slice(&attrs.bytes[2..attrs.length]);
        self.w(system, &copy[..n])?;
        self.w(system, b"}")
    }

    fn constant_initializer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
        ty: u32,
    ) -> Result<(), Fault> {
        let plain = self.types.unqualified(ty)?;
        self.initializer(system, nodes, init, plain, true)
    }

    pub fn sized(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        ty: u32,
        init: u32,
    ) -> Result<u32, Fault> {
        let t = self.types.get(ty);
        if t.kind != Kind::Array || t.length != NO_LENGTH || init == NO_NODE {
            return Ok(ty);
        }
        let n = get(system, nodes, init)?;
        let length = if n.kind == Atom::Text || n.kind == Atom::Bytes {
            n.text_length + 1
        } else if crate::typing::source::is_head(system, nodes, init, b"wide")?
            || crate::typing::source::is_head(system, nodes, init, b"utf16")?
            || crate::typing::source::is_head(system, nodes, init, b"utf32")?
        {
            let s = child(system, nodes, init, 1)?;
            self.wide_string_len(system, nodes, s)? + 1
        } else if is_vector(system, nodes, init)? {
            let mut c = first(system, nodes, init)?;
            if c != NO_NODE && next(system, nodes, c)? == NO_NODE {
                let cn = get(system, nodes, c)?;
                let e = self.types.get(t.inner);
                if (cn.kind == Atom::Text || cn.kind == Atom::Bytes)
                    && e.kind == Kind::Int
                    && e.size == 1
                {
                    return self.types.array(t.inner, cn.text_length + 1);
                }
            }
            let mut at: u64 = 0;
            let mut high: u64 = 0;
            while c != NO_NODE {
                if crate::typing::source::is_head(system, nodes, c, b"designate")? {
                    let d = child(system, nodes, c, 1)?;
                    let d0 = first(system, nodes, d)?;
                    if crate::typing::source::is_head(system, nodes, d0, b"at")? {
                        let k = child(system, nodes, d0, 1)?;
                        let hi = next(system, nodes, k)?;
                        let bound = if hi != NO_NODE { hi } else { k };
                        match self.constant_value(system, nodes, bound)? {
                            Some(k) if k >= 0 => at = k as u64,
                            _ => {
                                return Err(self.uncovered(&[b"a designator that is not constant"]));
                            }
                        }
                    }
                }
                at += 1;
                if at > high {
                    high = at;
                }
                c = next(system, nodes, c)?;
            }
            high
        } else {
            return Ok(ty);
        };
        self.types.array(t.inner, length)
    }

    fn declare(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        self.declare_at(system, nodes, 0)
    }

    pub(crate) fn declare_at(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        root: u32,
    ) -> Result<(), Fault> {
        let name = self.name_at(system, nodes, root, 1)?;
        let mut part = child(system, nodes, root, 2)?;
        let mut attrs = Text::new();
        let mut unprototyped = false;
        if is_map(system, nodes, part)? {
            unprototyped = lookup(system, nodes, part, b":unprototyped")? != NO_NODE;
            self.set_declaring(name.get());
            let r = self.attributes(system, nodes, part, b"function", &mut attrs);
            self.declaring_length = 0;
            r?;
            let params = next(system, nodes, part)?;
            self.declared_accesses(system, nodes, &name, part, params)?;
            part = next(system, nodes, part)?;
        }
        let result = next(system, nodes, part)?;
        let m = self.result_call_attributes(system, nodes, result)?;
        if m != NO_NODE {
            self.set_declaring(name.get());
            let r = self.attributes(system, nodes, m, b"function", &mut attrs);
            self.declaring_length = 0;
            r?;
        }
        let mut ty = self.signature(system, nodes, part, result, unprototyped)?;
        if !self.quiet
            && is_deduced(system, nodes, result)?
            && let Some(prev) = self.decls.find(system, &name)?
            && prev.meaning == Meaning::Function
        {
            let prev_ret = self.types.get(prev.ty).inner;
            if prev_ret != VOID {
                let sig = self.types.get(ty);
                let mut plist = [0u32; 64];
                let mut pi = 0u32;
                while pi < sig.count {
                    plist[pi as usize] = self.types.param(ty, pi);
                    pi += 1;
                }
                ty = self
                    .types
                    .function(prev_ret, &plist[..sig.count as usize], sig.variadic)?;
            }
        }
        self.cpp_note_consts(system, nodes, &name, part, result)?;
        self.function_declaration(system, nodes, name, ty, attrs)
    }

    fn function_declaration(
        &mut self,
        system: &mut System,
        _nodes: &mut Nodes,
        name: Name,
        ty: u32,
        attrs: Text,
    ) -> Result<(), Fault> {
        if let Some(target) = self.alias(&attrs) {
            if self.quiet {
                self.decls.mark(system, &name, false)?;
            }
            let weak = self.has_key(&attrs, b"weak");
            if self.forceful_except(&attrs, b"weak") {
                return Err(self.uncovered(&[
                    b"an attribute beside `alias` on `",
                    name.get(),
                    b"` other than `weak`",
                ]));
            }
            let cap = cap_name(&name);
            let t = cap_name(&target);
            if !self.quiet {
                if self.decls.marked(system, &target, true)? {
                    self.w(system, b"(defalias ")?;
                    self.w(system, cap.get())?;
                    if weak {
                        self.w(system, b" {:weak true}")?;
                    }
                    self.w(system, b" ")?;
                    self.w(system, t.get())?;
                    self.w(system, b")\n")?;
                } else if self.deferred_alias_count < self.deferred_aliases.len() {
                    self.deferred_aliases[self.deferred_alias_count] = (cap, t, weak);
                    self.deferred_alias_count += 1;
                }
            }
            return self.decls.add(
                system,
                &Entry {
                    name,
                    cap,
                    meaning: Meaning::Function,
                    ty,
                    value: 0,
                },
            );
        }
        let mut attrs = attrs;
        if self.asm_label.length > 0 && !self.has_key(&attrs, b"cpp/mangled") {
            let mut label_attr = Text::new();
            label_attr.put(b", :cpp/mangled ");
            label_attr.string(self.asm_label.get());
            attrs.put(label_attr.get());
        }
        if let Some((call, n)) = self.call_attributes(&attrs)
            && n > 0
        {
            self.note_callee(&name, &call[..n])?;
            attrs = Text::new();
        }
        if !self.quiet
            && self.forceful_except(&attrs, b"section")
            && !self.decls.marked(system, &name, false)?
        {
            return Err(self.uncovered(&[
                b"a forceful attribute on a declaration of `",
                name.get(),
                b"` (put it on the definition)",
            ]));
        }
        let mut cap = cap_name(&name);
        if self.asm_label.length > 0 {
            let label = self.asm_label;
            self.asm_label = Text::new();
            if self.decls.marked(system, &name, false)? {
                if !self.quiet {
                    self.w(system, b"(asm-global (.globl ")?;
                    self.w(system, label.get())?;
                    self.w(system, b") (.set ")?;
                    self.w(system, label.get())?;
                    self.w(system, b" ")?;
                    self.w(system, cap.get())?;
                    self.w(system, b"))\n")?;
                }
            } else if let Some(l) = Name::from(label.get()) {
                cap = foreign_name(&l);
            }
        }
        if !self.quiet && self.decls.marked(system, &name, true)? {
            return Ok(());
        }
        self.decls.add(
            system,
            &Entry {
                name,
                cap,
                meaning: Meaning::Function,
                ty,
                value: 0,
            },
        )
    }

    pub(crate) fn call_attributes(&self, attrs: &Text) -> Option<([u8; CALLEE_ATTRS], usize)> {
        let t = attrs.get();
        let mut out = [0u8; CALLEE_ATTRS];
        let mut n = 0;
        let mut quiet = Text::new();
        let mut i = 0;
        while i < t.len() {
            let mut end = i + 3;
            while end + 2 < t.len() && !(t[end] == b',' && t[end + 1] == b' ' && t[end + 2] == b':')
            {
                end += 1;
            }
            if end + 2 >= t.len() {
                end = t.len();
            }
            let piece = &t[i..end];
            let rest = if piece.len() > 3 {
                &piece[3..]
            } else {
                &[][..]
            };
            if rest.starts_with(b"compartment ")
                || rest.starts_with(b"entry ")
                || rest.starts_with(b"libcall ")
                || rest.starts_with(b"callback ")
                || rest.starts_with(b"interrupts ")
                || rest.starts_with(b"min-stack ")
                || rest.starts_with(b"section ")
                || rest.starts_with(b"weak ")
                || rest.starts_with(b"noreturn ")
                || rest.starts_with(b"cpp/mangled ")
            {
                if n + piece.len() > CALLEE_ATTRS {
                    return None;
                }
                out[n..n + piece.len()].copy_from_slice(piece);
                n += piece.len();
            } else {
                quiet.put(piece);
            }
            i = end;
        }
        if self.forceful(&quiet) {
            return None;
        }
        Some((out, n))
    }

    pub(crate) fn note_callee(&mut self, name: &Name, call: &[u8]) -> Result<(), Fault> {
        let w = name.get();
        if w.len() > CALLEE_NAME {
            return Err(Fault::new(
                b"R010",
                b"a CHERIoT callee's name longer than 128 bytes",
            ));
        }
        let mut k = 0;
        while k < self.callee_count {
            if &self.callee_names[k][..self.callee_name_lengths[k]] == w {
                break;
            }
            k += 1;
        }
        if k == CALLEES {
            return Err(Fault::new(
                b"R010",
                b"more than 1024 CHERIoT callees declared in one unit",
            ));
        }
        if k == self.callee_count {
            self.callee_names[k][..w.len()].copy_from_slice(w);
            self.callee_name_lengths[k] = w.len();
            self.callee_count += 1;
        }
        self.callee_attrs[k][..call.len()].copy_from_slice(call);
        self.callee_attr_lengths[k] = call.len();
        Ok(())
    }

    pub(crate) fn entry_callee_index(&self, sym: &[u8]) -> u16 {
        let mut k = 0usize;
        while k < self.callee_count {
            let cname = &self.callee_names[k][..self.callee_name_lengths[k]];
            let matched = cname == sym
                || (cname.starts_with(b"c/") && &cname[2..] == sym)
                || (cname.starts_with(b"cxx/") && &cname[4..] == sym);
            if matched {
                let attrs = &self.callee_attrs[k][..self.callee_attr_lengths[k]];
                if has_bytes(attrs, b":entry true")
                    && !has_bytes(attrs, b":libcall ")
                    && !has_bytes(attrs, b":callback ")
                {
                    return k as u16;
                }
            }
            k += 1;
        }
        u16::MAX
    }

    pub(crate) fn callee_import_symbol(&self, k: usize, out: &mut Text) -> bool {
        if k >= self.callee_count {
            return false;
        }
        let attrs = &self.callee_attrs[k][..self.callee_attr_lengths[k]];
        let comp = match quoted_attr_value(attrs, b":compartment \"") {
            Some(c) => c,
            None => return false,
        };
        let sym = match quoted_attr_value(attrs, b":cpp/mangled \"") {
            Some(m) => m,
            None => {
                let cname = &self.callee_names[k][..self.callee_name_lengths[k]];
                if cname.starts_with(b"c/") {
                    &cname[2..]
                } else if cname.starts_with(b"cxx/") {
                    &cname[4..]
                } else {
                    cname
                }
            }
        };
        out.put(b"__import_");
        out.put(comp);
        out.put(b"_");
        out.put(sym);
        true
    }

    pub fn inherit_call_attributes(&self, name: &Name, attrs: &mut Text) {
        let mut found = self.call_attributes_of(name.get());
        if found.is_none()
            && name.get().starts_with(b"cxx/_Z")
            && !has_bytes(attrs.get(), b":cpp/template ")
        {
            let t = attrs.get();
            let key = b":cpp/name \"";
            let mut i = 0;
            while i + key.len() < t.len() {
                if &t[i..i + key.len()] == key {
                    let start = i + key.len();
                    let mut end = start;
                    let mut dotted = false;
                    while end < t.len() && t[end] != b'"' {
                        if t[end] == b'.' {
                            dotted = true;
                        }
                        end += 1;
                    }
                    if !dotted && end > start {
                        found = self.call_attributes_of(&t[start..end]);
                    }
                    break;
                }
                i += 1;
            }
        }
        if let Some(call) = found {
            let mut copy = [0u8; CALLEE_ATTRS];
            let clen = call.len();
            copy[..clen].copy_from_slice(call);
            let mut i = 0;
            while i < clen {
                let mut end = i + 3;
                while end + 2 < clen
                    && !(copy[end] == b',' && copy[end + 1] == b' ' && copy[end + 2] == b':')
                {
                    end += 1;
                }
                if end + 2 >= clen {
                    end = clen;
                }
                let piece = &copy[i..end];
                if piece.len() > 3 && &piece[..3] == b", :" {
                    let mut kend = 3;
                    while kend < piece.len() && piece[kend] != b' ' {
                        kend += 1;
                    }
                    let kname = &piece[3..kend];
                    if !self.has_key(attrs, kname) {
                        attrs.put(piece);
                    }
                }
                i = end;
            }
        }
    }

    pub fn call_attributes_of(&self, name: &[u8]) -> Option<&[u8]> {
        let mut k = 0;
        while k < self.callee_count {
            if &self.callee_names[k][..self.callee_name_lengths[k]] == name {
                return Some(&self.callee_attrs[k][..self.callee_attr_lengths[k]]);
            }
            k += 1;
        }
        None
    }

    fn forceful(&self, attrs: &Text) -> bool {
        self.forceful_except(attrs, b"private")
    }

    fn alias(&self, attrs: &Text) -> Option<Name> {
        let t = attrs.get();
        let key = b":alias \"";
        let mut i = 0;
        while i + key.len() < t.len() {
            if &t[i..i + key.len()] == key {
                let start = i + key.len();
                let mut end = start;
                while end < t.len() && t[end] != b'"' {
                    end += 1;
                }
                return Name::from(&t[start..end]);
            }
            i += 1;
        }
        None
    }

    pub(crate) fn has_key(&self, attrs: &Text, key: &[u8]) -> bool {
        let t = attrs.get();
        let mut i = 0;
        while i + 3 + key.len() <= t.len() {
            if &t[i..i + 3] == b", :" && &t[i + 3..i + 3 + key.len()] == key {
                return true;
            }
            i += 1;
        }
        false
    }

    fn forceful_except(&self, attrs: &Text, except: &[u8]) -> bool {
        let t = attrs.get();
        let mut i = 0;
        while i + 3 < t.len() {
            if t[i] == b',' && t[i + 1] == b' ' && t[i + 2] == b':' {
                let rest = &t[i + 3..];
                let quiet = (rest.len() >= 7 && &rest[..7] == b"private")
                    || (rest.len() >= 8 && &rest[..8] == b"noreturn")
                    || (rest.len() >= 4 && &rest[..4] == b"used")
                    || (rest.len() >= 5 && &rest[..5] == b"alias")
                    || (rest.len() >= 6 && &rest[..6] == b"inline")
                    || (rest.len() >= 4 && &rest[..4] == b"cpp/")
                    || rest.starts_with(b"no-instrument")
                    || rest.starts_with(b"no-sanitize")
                    || rest.starts_with(b"no-patchable")
                    || rest.starts_with(b"no-cap-relocs")
                    || (self.cpp
                        && (rest.starts_with(b"const true")
                            || rest.starts_with(b"noexcept true")
                            || rest.starts_with(b"explicit true")))
                    || (rest.len() >= except.len() && &rest[..except.len()] == except);
                if !quiet {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    pub fn signature(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
        result: u32,
        unprototyped: bool,
    ) -> Result<u32, Fault> {
        let r = if is_deduced(system, nodes, result)? {
            VOID
        } else {
            self.ctype(system, nodes, result)?
        };
        let mut list = [0u32; 64];
        let mut n = 0;
        let mut variadic = unprototyped;
        let mut c = first(system, nodes, params)?;
        while c != NO_NODE {
            if let Some(s) = symbol(system, nodes, c)?
                && s.is(b"...")
            {
                variadic = true;
                break;
            }
            let t = next(system, nodes, c)?;
            if n == 64 {
                return Err(Fault::new(b"R010", b"more than 64 parameters"));
            }
            let mut pty = self.parameter(system, nodes, t)?;
            c = next(system, nodes, t)?;
            if is_map(system, nodes, c)? {
                if self.callback_attribute(system, nodes, c)? {
                    pty = self.types.callback(pty)?;
                }
                c = next(system, nodes, c)?;
            }
            list[n] = pty;
            n += 1;
        }
        self.types.function(r, &list[..n], variadic)
    }

    pub fn parameter(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
    ) -> Result<u32, Fault> {
        let ty = self.ctype(system, nodes, t)?;
        let e = self.types.get(ty);
        if e.kind == Kind::Array || e.kind == Kind::Vla || e.kind == Kind::Fam {
            return self.types.pointer(e.inner);
        }
        if e.kind == Kind::Function {
            return self.types.pointer(ty);
        }
        Ok(ty)
    }

    pub fn ctype(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Fault> {
        if index == NO_NODE {
            return Err(self.uncovered(&[b"a missing type"]));
        }
        if let Some(s) = symbol(system, nodes, index)? {
            return self.base(system, &s);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Err(self.uncovered(&[b"a type that is not a name or a list"])),
        };
        let inner = child(system, nodes, index, 1)?;
        if h.is(b"ptr") {
            let t = self.ctype(system, nodes, inner)?;
            if self.quiet && !self.cpp {
                let target = self.types.plain(t);
                let te = self.types.get(target);
                if (te.kind == Kind::Record || te.kind == Kind::Union)
                    && !te.complete
                    && te.name != self.current_record
                {
                    self.types.mark_forward(target);
                }
            }
            return self.types.pointer(t);
        }
        if h.is(b"const") || h.is(b"restrict") || h.is(b"sealed-cap") {
            return self.ctype(system, nodes, inner);
        }
        if h.is(b"volatile") {
            let t = self.ctype(system, nodes, inner)?;
            return self.types.volatile(t);
        }
        if h.is(b"atomic") {
            let t = self.ctype(system, nodes, inner)?;
            return match self.types.atomic(t) {
                Some(a) => Ok(a),
                None => Err(self.uncovered(&[b"`_Atomic` on a type that is not a 1-, 2-, 4- or 8-byte integer, `bool` or pointer"])),
            };
        }
        if h.is(b"complex") {
            let t = self.ctype(system, nodes, inner)?;
            if self.types.get(self.types.plain(t)).kind != Kind::Float {
                return Err(self.uncovered(&[b"`_Complex` on a non-floating type"]));
            }
            return self.types.complex(t);
        }
        if h.is(b"imaginary") {
            let t = self.ctype(system, nodes, inner)?;
            if self.types.get(self.types.plain(t)).kind != Kind::Float {
                return Err(self.uncovered(&[b"`_Imaginary` on a non-floating type"]));
            }
            return self.types.imaginary(t);
        }
        if h.is(b"fam") {
            let t = self.ctype(system, nodes, inner)?;
            if !self.types.get(t).complete {
                return Err(self.uncovered(&[b"flexible array member of incomplete type"]));
            }
            return self.types.fam(t);
        }
        if h.is(b"vla") {
            let t = self.ctype(system, nodes, inner)?;
            if !self.types.get(t).complete {
                return Err(self.uncovered(&[b"a variable-length array of an incomplete type"]));
            }
            let n = next(system, nodes, inner)?;
            let mut len_name = Name::new();
            if n != NO_NODE
                && let Some(s) = symbol(system, nodes, n)?
                && !s.is(b"*")
            {
                len_name = s;
            }
            return self.types.vla(t, len_name.get());
        }
        if h.is(b"attributes") {
            let map = inner;
            let ty = next(system, nodes, map)?;
            if is_map(system, nodes, map)? && self.function_attributes_only(system, nodes, map)? {
                return self.ctype(system, nodes, ty);
            }
            if is_map(system, nodes, map)? && self.callback_attribute(system, nodes, map)? {
                let t = self.ctype(system, nodes, ty)?;
                return self.types.callback(t);
            }
            if is_map(system, nodes, map)? {
                let own = lookup(system, nodes, map, b":cap/own")?;
                let lease = lookup(system, nodes, map, b":cap/lease")?;
                let owner = if own != NO_NODE {
                    Some(OWN)
                } else if lease != NO_NODE {
                    match symbol(system, nodes, lease)? {
                        Some(m) if m.is(b"read") => Some(READ),
                        Some(m) if m.is(b"write") => Some(WRITE),
                        _ => {
                            return Err(self.uncovered(&[b"`cap::lease` other than read or write"]));
                        }
                    }
                } else {
                    None
                };
                if let Some(o) = owner
                    && is_head(system, nodes, ty, b"ptr")?
                {
                    let to = child(system, nodes, ty, 1)?;
                    let t = self.ctype(system, nodes, to)?;
                    return self.types.owner(t, o);
                }
            }
            return Err(self.uncovered(&[b"attributes on a type"]));
        }
        if h.is(b"array") {
            let t = self.ctype(system, nodes, inner)?;
            let n = next(system, nodes, inner)?;
            if n == NO_NODE {
                return self.types.array(t, NO_LENGTH);
            }
            if let Some(s) = symbol(system, nodes, n)?
                && s.is(b"*")
            {
                if !self.types.get(t).complete {
                    return Err(self.uncovered(&[b"a variable-length array of an incomplete type"]));
                }
                return self.types.vla(t, b"_");
            }
            return match self.constant_value(system, nodes, n)? {
                Some(k) if k >= 0 => {
                    if !self.types.get(t).complete {
                        return Err(self.uncovered(&[b"an array of an incomplete type"]));
                    }
                    self.types.array(t, k as u64)
                }
                Some(_) => Err(self.uncovered(&[b"an array of negative length"])),
                None => {
                    if !self.types.get(t).complete {
                        return Err(
                            self.uncovered(&[b"a variable-length array of an incomplete type"])
                        );
                    }
                    let mut len_name = Name::new();
                    if let Some(s) = symbol(system, nodes, n)? {
                        len_name = s;
                    }
                    self.types.vla(t, len_name.get())
                }
            };
        }
        if h.is(b"fn") {
            let mut p = inner;
            let mut unprototyped = false;
            if is_map(system, nodes, p)? {
                unprototyped = lookup(system, nodes, p, b":unprototyped")? != NO_NODE;
                p = next(system, nodes, p)?;
            }
            let r = next(system, nodes, p)?;
            return self.signature(system, nodes, p, r, unprototyped);
        }
        if h.is(b"typeof") {
            return self.type_of(system, nodes, inner);
        }
        if self.cpp && h.is(b"member-type") {
            return Ok(VOID);
        }
        if let Some(t) = self.cpp_type(system, nodes, &h, inner)? {
            return Ok(t);
        }
        Err(self.uncovered(&[b"type `", h.get(), b"`"]))
    }

    fn base(&mut self, system: &mut System, s: &Name) -> Result<u32, Fault> {
        {
            let a = self.types.aliases();
            let mut k = 0;
            while k < a.len() {
                if s.is(a[k].2) {
                    return Ok(a[k].3);
                }
                k += 1;
            }
            let c = self.types.characters();
            k = 0;
            while self.cpp && k < c.len() {
                if s.is(c[k].2) {
                    return Ok(c[k].3);
                }
                k += 1;
            }
        }
        let long = self.types.long(true);
        let ulong = self.types.long(false);
        let t = match s.get() {
            b"void" => VOID,
            b"std.nullptr_t" | b"std.__1.nullptr_t" | b"nullptr_t" => self.types.pointer(VOID)?,
            b"_Bool" | b"bool" => BOOL,
            b"char" => self.types.char(),
            b"signed-char" => I8,
            b"unsigned-char" => U8,
            b"short" => I16,
            b"unsigned-short" => U16,
            b"int" => I32,
            b"unsigned" => U32,
            b"long" => long,
            b"unsigned-long" => ulong,
            b"long-long" => I64,
            b"unsigned-long-long" => U64,
            b"__int128" => I128,
            b"unsigned-__int128" => U128,
            b"__intcap" => crate::typing::types::INTCAP,
            b"unsigned-__intcap" => crate::typing::types::UINTCAP,
            b"float" => F32,
            b"double" => F64,
            b"long-double" => F128,
            b"__builtin_va_list" => VA_LIST,
            b"__auto_type" => return Err(self.uncovered(&[b"`__auto_type` here"])),
            _ => {
                let w = s.get();
                if w.len() > 7 && &w[..7] == b"struct." {
                    let t = self.types.tagged(Kind::Record, s)?;
                    if self.quiet {
                        if self.in_header() {
                            self.mark_type_header(t);
                        } else {
                            self.mark_type_main(t);
                        }
                    }
                    return Ok(t);
                }
                if w.len() > 6 && &w[..6] == b"union." {
                    let t = self.types.tagged(Kind::Union, s)?;
                    if self.quiet {
                        if self.in_header() {
                            self.mark_type_header(t);
                        } else {
                            self.mark_type_main(t);
                        }
                    }
                    return Ok(t);
                }
                match self.decls.find(system, s)? {
                    Some(e) if e.meaning == Meaning::Typedef => e.ty,
                    _ if w.len() > 5 && &w[..5] == b"enum." => U32,
                    _ if self.cpp => {
                        if let Some(u) = self.types.find_tagged(Kind::Union, s) {
                            return Ok(u);
                        }
                        let t = self.types.tagged(Kind::Record, s)?;
                        if self.quiet {
                            if self.in_header() {
                                self.mark_type_header(t);
                            } else {
                                self.mark_type_main(t);
                            }
                        }
                        return Ok(t);
                    }
                    _ => return Err(self.uncovered(&[b"type `", w, b"`"])),
                }
            }
        };
        Ok(t)
    }

    pub(crate) fn field_offset(
        &mut self,
        system: &mut System,
        record: u32,
        name: &Name,
        depth: usize,
    ) -> Result<Option<(u32, u64)>, Fault> {
        if let Some(field) = self.decls.field(system, record, name)? {
            return Ok(Some((field.ty, field.offset as u64)));
        }
        if depth >= 12 {
            return Ok(None);
        }
        let mut n = 0u32;
        while let Some(sub) = self.decls.nth_field(system, record, n)? {
            if sub.name.get().starts_with(b"__anon_")
                && let Some((ty, off)) = self.field_offset(system, sub.ty, name, depth + 1)?
            {
                return Ok(Some((ty, sub.offset as u64 + off)));
            }
            n += 1;
        }
        Ok(None)
    }

    pub(crate) fn known_condition(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u8,
    ) -> Result<Option<bool>, Fault> {
        if index == NO_NODE || depth >= 16 {
            return Ok(None);
        }
        if let Some(cv) = self.constant_value(system, nodes, index)? {
            return Ok(Some(cv != 0));
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(None),
        };
        let a = child(system, nodes, index, 1)?;
        let b = next(system, nodes, a)?;
        match h.get() {
            b"eq" => {
                if self.constant_value(system, nodes, b)? == Some(0) {
                    return Ok(match self.known_condition(system, nodes, a, depth + 1)? {
                        Some(v) => Some(!v),
                        None => None,
                    });
                }
                if self.constant_value(system, nodes, a)? == Some(0) {
                    return Ok(match self.known_condition(system, nodes, b, depth + 1)? {
                        Some(v) => Some(!v),
                        None => None,
                    });
                }
                Ok(None)
            }
            b"ne" => {
                if self.constant_value(system, nodes, b)? == Some(0) {
                    return self.known_condition(system, nodes, a, depth + 1);
                }
                if self.constant_value(system, nodes, a)? == Some(0) {
                    return self.known_condition(system, nodes, b, depth + 1);
                }
                Ok(None)
            }
            b"and-then" => {
                let ka = self.known_condition(system, nodes, a, depth + 1)?;
                if ka == Some(false) {
                    return Ok(Some(false));
                }
                let kb = self.known_condition(system, nodes, b, depth + 1)?;
                if kb == Some(false) {
                    return Ok(Some(false));
                }
                if ka == Some(true) && kb == Some(true) {
                    return Ok(Some(true));
                }
                Ok(None)
            }
            b"or-else" => {
                let ka = self.known_condition(system, nodes, a, depth + 1)?;
                if ka == Some(true) {
                    return Ok(Some(true));
                }
                let kb = self.known_condition(system, nodes, b, depth + 1)?;
                if kb == Some(true) {
                    return Ok(Some(true));
                }
                if ka == Some(false) && kb == Some(false) {
                    return Ok(Some(false));
                }
                Ok(None)
            }
            b"and" => {
                if self.known_condition(system, nodes, a, depth + 1)? == Some(false)
                    || self.known_condition(system, nodes, b, depth + 1)? == Some(false)
                {
                    return Ok(Some(false));
                }
                Ok(None)
            }
            b"cast" => {
                let t = self.ctype(system, nodes, a)?;
                if self.types.is_integer(t) || self.types.is_pointer(t) {
                    let kb = self.known_condition(system, nodes, b, depth + 1)?;
                    if kb == Some(false) {
                        return Ok(Some(false));
                    }
                    if kb == Some(true) && self.types.get(t).kind == Kind::Bool {
                        return Ok(Some(true));
                    }
                }
                Ok(None)
            }
            b"call" => {
                if let Some(callee) = symbol(system, nodes, a)? {
                    if callee.is(b"__builtin_expect") && b != NO_NODE {
                        return self.known_condition(system, nodes, b, depth + 1);
                    }
                    if let Some(cv) = self.find_const_fn(&callee) {
                        return Ok(Some(cv != 0));
                    }
                }
                Ok(None)
            }
            b"if" => {
                let c = next(system, nodes, b)?;
                match self.known_condition(system, nodes, a, depth + 1)? {
                    Some(true) => self.known_condition(system, nodes, b, depth + 1),
                    Some(false) => self.known_condition(system, nodes, c, depth + 1),
                    None => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    pub fn constant_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<i128>, Fault> {
        if index == NO_NODE {
            return Ok(None);
        }
        let n = get(system, nodes, index)?;
        if n.kind == Atom::Integer {
            return literal(system, nodes, index);
        }
        if n.kind == Atom::Boolean {
            return Ok(Some(if n.value != 0 { 1 } else { 0 }));
        }
        if n.kind == Atom::Symbol {
            let s = match symbol(system, nodes, index)? {
                Some(s) => s,
                None => return Ok(None),
            };
            if let Some(l) = self.local(&s) {
                return Ok(l.const_value);
            }
            if let Some(e) = self.decls.find(system, &s)?
                && (e.meaning == Meaning::Constant || e.meaning == Meaning::ConstGlobal)
            {
                return Ok(Some(e.value as i128));
            }
            if !self.current_record.is_empty() {
                let rec = self.current_record.get();
                let mut end = rec.len();
                loop {
                    let mut cand = Text::new();
                    cand.put(&rec[..end]);
                    cand.put(b".");
                    cand.put(s.get());
                    if let Some(cn) = Name::from(cand.get())
                        && let Some(e) = self.decls.find(system, &cn)?
                        && (e.meaning == Meaning::Constant || e.meaning == Meaning::ConstGlobal)
                    {
                        return Ok(Some(e.value as i128));
                    }
                    let mut depth = 0u32;
                    let mut cut = 0usize;
                    let mut p = end;
                    while p > 0 {
                        p -= 1;
                        if rec[p] == b'>' {
                            depth += 1;
                        } else if rec[p] == b'<' {
                            depth = depth.saturating_sub(1);
                        } else if rec[p] == b'.' && depth == 0 {
                            cut = p;
                            break;
                        }
                    }
                    if cut == 0 {
                        break;
                    }
                    end = cut;
                }
            }
            return Ok(None);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(None),
        };
        let a = child(system, nodes, index, 1)?;
        let b = next(system, nodes, a)?;
        if h.is(b"the") {
            let t = self.ctype(system, nodes, a)?;
            if !self.types.is_integer(t) {
                return Ok(None);
            }
            return Ok(match literal(system, nodes, b)? {
                Some(v) => Some(self.wrap(t, v)),
                None => None,
            });
        }
        if h.is(b"call") {
            if let Some(n) = self.builtin_name(system, nodes, index)? {
                return self.builtin_constant(system, nodes, &n, index);
            }
            if !self.cpp
                && let Some(callee) = symbol(system, nodes, a)?
                && let Some(cv) = self.find_const_fn(&callee)
            {
                let mut pure_args = true;
                let mut arg = b;
                while arg != NO_NODE {
                    if !self.pure(system, nodes, arg)? {
                        pure_args = false;
                        break;
                    }
                    arg = next(system, nodes, arg)?;
                }
                if pure_args {
                    return Ok(Some(cv));
                }
            }
            if self.cpp
                && let Some(callee) = symbol(system, nodes, a)?
                && let Some(v) = self.cpp_numeric_limits_constant(callee.get())
            {
                return Ok(Some(v));
            }
            return Ok(None);
        }
        if h.is(b"generic") {
            let s = self.select(system, nodes, index)?;
            return self.constant_value(system, nodes, s);
        }
        if h.is(b"types-compatible?") {
            let x = self.ctype(system, nodes, a)?;
            let y = self.ctype(system, nodes, b)?;
            return Ok(Some(if self.same_generic_type(x, y) { 1 } else { 0 }));
        }
        if h.is(b"offsetof") {
            let mut t = self.ctype(system, nodes, a)?;
            let mut offset: i128 = 0;
            let mut d = b;
            while d != NO_NODE {
                if let Some(f) = symbol(system, nodes, d)? {
                    match self.field_offset(system, t, &f, 0)? {
                        Some((fty, foff)) => {
                            offset += foff as i128;
                            t = fty;
                        }
                        None => return Ok(None),
                    }
                } else if is_head(system, nodes, d, b"at")? {
                    let e = self.types.get(t);
                    if e.kind != Kind::Array && e.kind != Kind::Fam {
                        return Ok(None);
                    }
                    let inner = e.inner;
                    let x = child(system, nodes, d, 1)?;
                    let i = match self.constant_value(system, nodes, x)? {
                        Some(i) => i,
                        None => return Ok(None),
                    };
                    offset += i * self.types.get(inner).size as i128;
                    t = inner;
                } else {
                    return Ok(None);
                }
                d = next(system, nodes, d)?;
            }
            return Ok(Some(offset));
        }
        if h.is(b"sizeof") || h.is(b"alignof") {
            let t = match self.type_or_expression(system, nodes, a)? {
                Some(t) => t,
                None => return Ok(None),
            };
            let e = self.types.get(t);
            if !e.complete || (h.is(b"sizeof") && e.kind == Kind::Vla) {
                return Ok(None);
            }
            return Ok(Some(if h.is(b"sizeof") { e.size } else { e.align } as i128));
        }
        if h.is(b"cast") {
            let t = self.ctype(system, nodes, a)?;
            if !self.types.is_integer(t) && !self.types.is_pointer(t) {
                return Ok(None);
            }
            return Ok(match self.constant_value(system, nodes, b)? {
                Some(v) => {
                    if self.types.is_pointer(t) {
                        Some(self.wrap(USIZE, v))
                    } else {
                        Some(self.wrap(t, v))
                    }
                }
                None => None,
            });
        }
        if h.is(b"neg") || h.is(b"pos") || h.is(b"not") {
            let t = self.type_of(system, nodes, index)?;
            return Ok(match self.constant_value(system, nodes, a)? {
                Some(v) => {
                    let r = if h.is(b"neg") {
                        -v
                    } else if h.is(b"pos") {
                        v
                    } else {
                        !v
                    };
                    self.checked(t, r)
                }
                None => None,
            });
        }
        if h.is(b"if") {
            let c = next(system, nodes, b)?;
            return Ok(match self.constant_value(system, nodes, a)? {
                Some(0) => self.constant_value(system, nodes, c)?,
                Some(_) => self.constant_value(system, nodes, b)?,
                None => None,
            });
        }
        if h.is(b"elvis") {
            return Ok(match self.constant_value(system, nodes, a)? {
                Some(0) => self.constant_value(system, nodes, b)?,
                Some(v) => Some(v),
                None => None,
            });
        }
        let xa = self.constant_value(system, nodes, a)?;
        if h.is(b"and-then") {
            if xa == Some(0) {
                return Ok(Some(0));
            }
            if xa.is_none()
                && self.constant_value(system, nodes, b)? == Some(0)
                && self.pure(system, nodes, a)?
            {
                return Ok(Some(0));
            }
        }
        if h.is(b"or-else") {
            if let Some(v) = xa
                && v != 0
            {
                return Ok(Some(1));
            }
            if xa.is_none()
                && let Some(v) = self.constant_value(system, nodes, b)?
                && v != 0
                && self.pure(system, nodes, a)?
            {
                return Ok(Some(1));
            }
        }
        if !self.strict_ice && (h.is(b"and") || h.is(b"mul")) {
            if xa == Some(0) && self.pure(system, nodes, b)? {
                return Ok(Some(0));
            }
            if xa.is_none()
                && self.constant_value(system, nodes, b)? == Some(0)
                && self.pure(system, nodes, a)?
            {
                return Ok(Some(0));
            }
        }
        if h.is(b"sub")
            && xa.is_none()
            && let Some((sa, oa)) = self.symbolic_address_offset(system, nodes, a)?
            && let Some((sb, ob)) = self.symbolic_address_offset(system, nodes, b)?
            && sa == sb
        {
            let ta = self.type_of(system, nodes, a)?;
            let ta = self.decay(ta)?;
            let elem = if self.types.is_pointer(ta) {
                let s = self.types.get(self.types.get(ta).inner).size;
                if s == 0 { 1 } else { s as i128 }
            } else {
                1
            };
            return Ok(Some((oa - ob) / elem));
        }
        let x = match xa {
            Some(v) => v,
            None => return Ok(None),
        };
        let y = match self.constant_value(system, nodes, b)? {
            Some(v) => v,
            None => return Ok(None),
        };
        let t = self.type_of(system, nodes, index)?;
        let w = h.get();
        let ta = self.type_of(system, nodes, a)?;
        let tb = self.type_of(system, nodes, b)?;
        let (x, y) = match w {
            b"and-then" | b"or-else" => (x, y),
            b"shl" | b"shr" => {
                let p = self.promote(ta);
                (self.wrap(p, x), y)
            }
            _ => {
                let cmp = match w {
                    b"lt" | b"le" | b"gt" | b"ge" | b"eq" | b"ne" => true,
                    _ => false,
                };
                if cmp
                    && (self.types.is_integer(ta) || self.types.is_pointer(ta))
                    && (self.types.is_integer(tb) || self.types.is_pointer(tb))
                    && (self.types.is_pointer(ta) || self.types.is_pointer(tb))
                {
                    (self.wrap(USIZE, x), self.wrap(USIZE, y))
                } else {
                    if !self.types.is_integer(ta) || !self.types.is_integer(tb) {
                        return Ok(None);
                    }
                    let c = self.common(ta, tb);
                    (self.wrap(c, x), self.wrap(c, y))
                }
            }
        };
        let r = match w {
            b"add" => x + y,
            b"sub" => x - y,
            b"mul" => match x.checked_mul(y) {
                Some(v) => v,
                None => return Ok(None),
            },
            b"div" if y != 0 => x / y,
            b"rem" if y != 0 => x % y,
            b"shl" if y >= 0 && y < 64 => match x.checked_shl(y as u32) {
                Some(v) => v,
                None => return Ok(None),
            },
            b"shr" if y >= 0 && y < 128 => x >> y,
            b"and" => x & y,
            b"or" => x | y,
            b"xor" => x ^ y,
            b"lt" => (x < y) as i128,
            b"le" => (x <= y) as i128,
            b"gt" => (x > y) as i128,
            b"ge" => (x >= y) as i128,
            b"eq" => (x == y) as i128,
            b"ne" => (x != y) as i128,
            b"and-then" => (x != 0 && y != 0) as i128,
            b"or-else" => (x != 0 || y != 0) as i128,
            _ => return Ok(None),
        };
        let compare = match w {
            b"lt" | b"le" | b"gt" | b"ge" | b"eq" | b"ne" | b"and-then" | b"or-else" => true,
            _ => false,
        };
        if compare {
            return Ok(Some(r));
        }
        if w == b"shl" || self.flags.wrapv {
            return Ok(Some(self.wrap(t, r)));
        }
        Ok(self.checked(t, r))
    }

    pub(super) fn cpp_numeric_limits_constant(&self, name: &[u8]) -> Option<i128> {
        let rest = if name.starts_with(b"cxx/_ZNSt3__114numeric_limitsI") {
            &name[b"cxx/_ZNSt3__114numeric_limitsI".len()..]
        } else if name.starts_with(b"cxx/_ZNSt14numeric_limitsI") {
            &name[b"cxx/_ZNSt14numeric_limitsI".len()..]
        } else {
            return None;
        };
        if rest.len() < 2 {
            return None;
        }
        let code = rest[0];
        let suffix = &rest[1..];
        let is_max = suffix == b"E3maxEv";
        let is_min = suffix == b"E3minEv" || suffix == b"E6lowestEv";
        if !is_max && !is_min {
            return None;
        }
        let long_bits = (self.types.target.long * 8) as u32;
        let (bits, signed): (u32, bool) = match code {
            b'b' => return Some(if is_max { 1 } else { 0 }),
            b'c' => (8, self.types.target.char_signed),
            b'a' => (8, true),
            b'h' => (8, false),
            b's' => (16, true),
            b't' => (16, false),
            b'i' => (32, true),
            b'j' => (32, false),
            b'l' => (long_bits, true),
            b'm' => (long_bits, false),
            b'x' => (64, true),
            b'y' => (64, false),
            _ => return None,
        };
        if signed {
            let max = (1i128 << (bits - 1)) - 1;
            let min = -(1i128 << (bits - 1));
            Some(if is_max { max } else { min })
        } else {
            let max = (1i128 << bits) - 1;
            Some(if is_max { max } else { 0 })
        }
    }

    pub fn checked(&self, t: u32, v: i128) -> Option<i128> {
        let e = self.types.get(t);
        if e.kind != Kind::Int && e.kind != Kind::Bool {
            return None;
        }
        let w = self.wrap(t, v);
        if e.signed && w != v { None } else { Some(w) }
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

    pub fn type_or_expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<u32>, Fault> {
        if self.is_type(system, nodes, index)? {
            return Ok(Some(self.ctype(system, nodes, index)?));
        }
        Ok(Some(self.type_of(system, nodes, index)?))
    }

    pub fn is_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if let Some(s) = symbol(system, nodes, index)? {
            let w = s.get();
            let builtin = match w {
                b"void"
                | b"_Bool"
                | b"bool"
                | b"char"
                | b"signed-char"
                | b"unsigned-char"
                | b"short"
                | b"unsigned-short"
                | b"int"
                | b"unsigned"
                | b"long"
                | b"unsigned-long"
                | b"long-long"
                | b"unsigned-long-long"
                | b"__int128"
                | b"unsigned-__int128"
                | b"__intcap"
                | b"unsigned-__intcap"
                | b"float"
                | b"double"
                | b"long-double"
                | b"__builtin_va_list" => true,
                _ => false,
            };
            if builtin {
                return Ok(true);
            }
            if (w.len() > 7 && &w[..7] == b"struct.") || (w.len() > 6 && &w[..6] == b"union.") {
                return Ok(true);
            }
            if self.local(&s).is_some() {
                return Ok(false);
            }
            return Ok(match self.decls.find(system, &s)? {
                Some(e) => e.meaning == Meaning::Typedef,
                None => self.cpp,
            });
        }
        if let Some(h) = head(system, nodes, index)? {
            return Ok(match h.get() {
                b"ptr" | b"const" | b"volatile" | b"restrict" | b"sealed-cap" | b"atomic"
                | b"complex" | b"imaginary" | b"array" | b"vla" | b"fam" | b"fn" | b"typeof"
                | b"attributes" => true,
                b"own" | b"lease" | b"rref" | b"member-ptr" | b"member-fn-ptr" | b"coro-handle" => {
                    self.cpp
                }
                _ => false,
            });
        }
        Ok(false)
    }

    pub fn local(&self, name: &Name) -> Option<Local> {
        let mut i = self.local_count;
        while i > 0 {
            i -= 1;
            if self.locals[i].name.get() == name.get() {
                return Some(self.locals[i]);
            }
        }
        None
    }

    pub fn bind(&mut self, l: Local) -> Result<(), Fault> {
        if self.local_count == LOCALS {
            return Err(Fault::new(b"R010", b"more than 1024 locals in scope"));
        }
        self.locals[self.local_count] = l;
        self.local_count += 1;
        Ok(())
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

    pub fn null(&mut self, system: &mut System, _t: u32) -> Result<(), Fault> {
        self.w(system, b"nil")
    }
}

pub fn foreign_name(name: &Name) -> Name {
    if name.get().starts_with(b"c/") || name.get().starts_with(b"cxx/") {
        return *name;
    }
    let mut t = Text::new();
    t.put(b"c/");
    t.put(name.get());
    match Name::from(t.get()) {
        Some(n) => n,
        None => *name,
    }
}

pub fn is_restrict(system: &mut System, nodes: &mut Nodes, mut index: u32) -> Result<bool, Fault> {
    let mut depth = 0;
    while index != NO_NODE && depth < 16 {
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(false),
        };
        if h.is(b"restrict") || h.is(b"sealed-cap") {
            return Ok(true);
        }
        if h.is(b"const") || h.is(b"volatile") || h.is(b"atomic") {
            index = child(system, nodes, index, 1)?;
        } else if h.is(b"attributes") {
            index = child(system, nodes, index, 2)?;
        } else {
            return Ok(false);
        }
        depth += 1;
    }
    Ok(false)
}

pub(crate) fn has_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn quoted_attr_value<'a>(attrs: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let mut i = 0usize;
    while i + key.len() < attrs.len() {
        if &attrs[i..i + key.len()] == key {
            let start = i + key.len();
            let mut end = start;
            while end < attrs.len() && attrs[end] != b'"' {
                end += 1;
            }
            if end < attrs.len() && end > start {
                return Some(&attrs[start..end]);
            }
            return None;
        }
        i += 1;
    }
    None
}

fn is_symbol_text(t: &[u8]) -> bool {
    if t.is_empty() || t[0].is_ascii_digit() {
        return false;
    }
    let mut i = 0;
    while i < t.len() {
        let b = t[i];
        if !(b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'$') {
            return false;
        }
        i += 1;
    }
    true
}

fn fnv1a_name(s: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut i = 0;
    while i < s.len() {
        h ^= s[i] as u64;
        h = h.wrapping_mul(0x100000001b3);
        i += 1;
    }
    h
}

pub fn cap_name(name: &Name) -> Name {
    let w = name.get();
    let renamed = w == b"defun"
        || w == b"module"
        || w == b"defconst"
        || w == b"defglobal"
        || w == b"let-mut"
        || w == b"with-region"
        || w == b"region-alloc"
        || w == b"ghost"
        || w == b"old"
        || w == b"new"
        || w == b"with-provider"
        || w == b"fail"
        || w == b"handle"
        || w == b"spawn";
    if !renamed && !cap_common::lisp::forms::is_head(w) {
        return *name;
    }
    let mut t = Text::new();
    t.put(b"c/");
    t.put(name.get());
    match Name::from(t.get()) {
        Some(n) => n,
        None => *name,
    }
}

fn const_name(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<(u32, bool), Fault> {
    let n = get(system, nodes, at)?;
    if n.kind != Atom::List || n.quote != Quote::Meta || n.children != 3 {
        return Ok((at, false));
    }
    let meta = next(system, nodes, n.first)?;
    match symbol(system, nodes, meta)? {
        Some(s) if s.is(b":const") => Ok((next(system, nodes, meta)?, true)),
        _ => Ok((at, false)),
    }
}

fn only_constexpr(attrs: &[u8]) -> bool {
    let c: &[u8] = b", :cpp/constexpr \"constexpr\"";
    let p: &[u8] = b", :private true";
    if attrs == c {
        return true;
    }
    attrs.len() == c.len() + p.len()
        && ((attrs.starts_with(c) && attrs.ends_with(p))
            || (attrs.starts_with(p) && attrs.ends_with(c)))
}

pub fn is_deduced(system: &mut System, nodes: &mut Nodes, t: u32) -> Result<bool, Fault> {
    if t == NO_NODE {
        return Ok(false);
    }
    if is_head(system, nodes, t, b"lease")? {
        let inner = child(system, nodes, t, 2)?;
        return crate::typing::statements::is_auto_shape(system, nodes, inner);
    }
    crate::typing::statements::is_auto_shape(system, nodes, t)
}

fn trim_ascii(t: &[u8]) -> &[u8] {
    let mut a = 0;
    let mut b = t.len();
    while a < b && (t[a] == b' ' || t[a] == b'\t') {
        a += 1;
    }
    while b > a && (t[b - 1] == b' ' || t[b - 1] == b'\t') {
        b -= 1;
    }
    &t[a..b]
}

fn put_slice(out: &mut [u8], s: &[u8], w: &mut usize) -> Option<()> {
    if *w + s.len() > out.len() {
        return None;
    }
    out[*w..*w + s.len()].copy_from_slice(s);
    *w += s.len();
    Some(())
}

fn find_byte(s: &[u8], needle: u8) -> Option<usize> {
    let mut i = 0;
    while i < s.len() {
        if s[i] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn asm_directive<'a>(line: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    if line.len() > name.len()
        && line.starts_with(name)
        && (line[name.len()] == b' ' || line[name.len()] == b'\t')
    {
        Some(trim_ascii(&line[name.len()..]))
    } else {
        None
    }
}

fn is_unsigned_digits(s: &[u8]) -> bool {
    if s.is_empty() {
        return false;
    }
    let mut i = 0;
    while i < s.len() {
        if !s[i].is_ascii_digit() {
            return false;
        }
        i += 1;
    }
    true
}

fn asm_section_header(
    line: &[u8],
    name_out: &mut [u8],
    attrs_out: &mut [u8],
) -> Option<(usize, usize)> {
    let mut nw = 0;
    let mut aw = 0;
    if line == b".text" {
        put_slice(name_out, b".text", &mut nw)?;
        put_slice(attrs_out, b":flags \"ax\"", &mut aw)?;
        return Some((nw, aw));
    }
    if line == b".data" {
        put_slice(name_out, b".data", &mut nw)?;
        put_slice(attrs_out, b":flags \"aw\"", &mut aw)?;
        return Some((nw, aw));
    }
    if line == b".rodata" {
        put_slice(name_out, b".rodata", &mut nw)?;
        put_slice(attrs_out, b":flags \"a\"", &mut aw)?;
        return Some((nw, aw));
    }
    if line == b".bss" {
        put_slice(name_out, b".bss", &mut nw)?;
        put_slice(attrs_out, b":flags \"aw\", :type \"nobits\"", &mut aw)?;
        return Some((nw, aw));
    }
    let rest = asm_directive(line, b".section")?;
    let (name_raw, tail) = match find_byte(rest, b',') {
        Some(c) => (trim_ascii(&rest[..c]), Some(trim_ascii(&rest[c + 1..]))),
        None => (rest, None),
    };
    let name = if name_raw.len() >= 2 && name_raw[0] == b'"' && name_raw[name_raw.len() - 1] == b'"'
    {
        &name_raw[1..name_raw.len() - 1]
    } else {
        name_raw
    };
    if !is_symbol_text(name) {
        return None;
    }
    put_slice(name_out, name, &mut nw)?;
    if let Some(after) = tail {
        let (flags_raw, type_raw) = match find_byte(after, b',') {
            Some(c) => (trim_ascii(&after[..c]), Some(trim_ascii(&after[c + 1..]))),
            None => (after, None),
        };
        if flags_raw.len() >= 2 && flags_raw[0] == b'"' && flags_raw[flags_raw.len() - 1] == b'"' {
            put_slice(attrs_out, b":flags ", &mut aw)?;
            put_slice(attrs_out, flags_raw, &mut aw)?;
        }
        if let Some(ty) = type_raw {
            let ty = if !ty.is_empty() && (ty[0] == b'@' || ty[0] == b'%') {
                &ty[1..]
            } else {
                ty
            };
            if is_symbol_text(ty) {
                if aw > 0 {
                    put_slice(attrs_out, b", ", &mut aw)?;
                }
                put_slice(attrs_out, b":type \"", &mut aw)?;
                put_slice(attrs_out, ty, &mut aw)?;
                put_slice(attrs_out, b"\"", &mut aw)?;
            }
        }
    }
    Some((nw, aw))
}

fn asm_line_form(line: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut w = 0;
    let unary: [(&[u8], &[u8]); 6] = [
        (b".globl", b".globl"),
        (b".global", b".globl"),
        (b".weak", b".weak"),
        (b".local", b".local"),
        (b".hidden", b".hidden"),
        (b".protected", b".protected"),
    ];
    let mut ui = 0;
    while ui < unary.len() {
        let (spelled, form) = unary[ui];
        if let Some(a) = asm_directive(line, spelled) {
            if !is_symbol_text(a) {
                return None;
            }
            put_slice(out, b" (", &mut w)?;
            put_slice(out, form, &mut w)?;
            put_slice(out, b" ", &mut w)?;
            put_slice(out, a, &mut w)?;
            put_slice(out, b")", &mut w)?;
            return Some(w);
        }
        ui += 1;
    }
    let aligns: [&[u8]; 3] = [b".align", b".balign", b".p2align"];
    let mut ai = 0;
    while ai < aligns.len() {
        if let Some(a) = asm_directive(line, aligns[ai]) {
            if !is_unsigned_digits(a) {
                return None;
            }
            put_slice(out, b" (", &mut w)?;
            put_slice(out, aligns[ai], &mut w)?;
            put_slice(out, b" ", &mut w)?;
            put_slice(out, a, &mut w)?;
            put_slice(out, b")", &mut w)?;
            return Some(w);
        }
        ai += 1;
    }
    if let Some(rest) = asm_directive(line, b".type") {
        let comma = find_byte(rest, b',')?;
        let sym = trim_ascii(&rest[..comma]);
        let kind = trim_ascii(&rest[comma + 1..]);
        let kind = if !kind.is_empty() && (kind[0] == b'@' || kind[0] == b'%') {
            &kind[1..]
        } else {
            kind
        };
        if !is_symbol_text(sym) || !is_symbol_text(kind) {
            return None;
        }
        put_slice(out, b" (.type ", &mut w)?;
        put_slice(out, sym, &mut w)?;
        put_slice(out, b" :", &mut w)?;
        put_slice(out, kind, &mut w)?;
        put_slice(out, b")", &mut w)?;
        return Some(w);
    }
    let (a, b) = if let Some(rest) = match asm_directive(line, b".set") {
        Some(r) => Some(r),
        None => asm_directive(line, b".equ"),
    } {
        let comma = find_byte(rest, b',')?;
        (trim_ascii(&rest[..comma]), trim_ascii(&rest[comma + 1..]))
    } else {
        let eq = find_byte(line, b'=')?;
        (trim_ascii(&line[..eq]), trim_ascii(&line[eq + 1..]))
    };
    if !is_symbol_text(a) || !is_symbol_text(b) {
        return None;
    }
    put_slice(out, b" (.set ", &mut w)?;
    put_slice(out, a, &mut w)?;
    put_slice(out, b" ", &mut w)?;
    put_slice(out, b, &mut w)?;
    put_slice(out, b")", &mut w)?;
    Some(w)
}
