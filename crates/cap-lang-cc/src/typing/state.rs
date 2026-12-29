// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_infer::text::{Name, ShortName};

use super::types::VOID;

pub(super) const ACCESSES: usize = 8;
pub(super) const CALLEES: usize = 1024;
pub(super) const CALLEE_ATTRS: usize = 384;
pub(super) const CALLEE_NAME: usize = 256;
pub(super) const CONST_SLOTS: usize = 9;
pub(super) const DECLARED_ACCESSES: usize = 64;
pub(super) const DEFERRED_EXTERNS: usize = 64;
pub(super) const INLINE_TEMPLATES: usize = 1024;
pub(super) const JUMPS: usize = 128;
pub(super) const LEFT_OUT: usize = 512;
pub(super) const LOCALS: usize = 1024;
pub(super) const MAX_SPECS: usize = 1024;
pub(super) const MAX_SPEC_ARGS: usize = 8;
pub(super) const NESTING: u32 = 256;
pub(super) const NOTES: usize = 64;
pub(super) const NO_BODY: u16 = u16::MAX;
pub(super) const PENDING: usize = 65536;
pub(super) const REACH: usize = 32768;
pub(super) const REACH_BUCKETS: usize = 65536;
pub(super) const REACH_DTORS: usize = 1024;
pub(super) const REACH_TYPE_USES: usize = 131072;
pub(super) const REACH_USES: usize = 131072;
pub(super) const TYPE_FIELDS_DONE: u8 = 8;
pub(super) const TYPE_HEADER: u8 = 2;
pub(super) const TYPE_MAIN: u8 = 4;
pub(super) const TYPE_USED: u8 = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Flags {
    pub wrapv: bool,
    pub strict_aliasing: bool,
    pub prune_headers: bool,
}

#[derive(Clone, Copy)]
pub(super) struct InlineSpec {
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

#[derive(Clone, Copy)]
pub(super) struct InlineTemplate {
    pub name: Name,
    pub pos: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Jump {
    pub switch: bool,
    pub exit: ShortName,
    pub again: ShortName,
    pub number: u32,
    pub cases: u32,
    pub local_base: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Local {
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

#[derive(Clone, Copy)]
pub(crate) struct Note {
    pub file: [u8; 256],
    pub file_length: usize,
    pub line: u32,
    pub column: u32,
    pub text: [u8; 384],
    pub text_length: usize,
}

pub(crate) struct Place {
    pub file: [u8; 1024],
    pub file_length: usize,
    pub line: u32,
    pub column: u32,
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

impl InlineTemplate {
    pub fn new() -> InlineTemplate {
        InlineTemplate {
            name: Name::new(),
            pos: 0,
        }
    }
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
