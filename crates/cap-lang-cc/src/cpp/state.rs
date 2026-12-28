// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::arena::{
    BINDING_BYTES, C_FN_BYTES, CLASS_BYTES, CLASS_ENUM_BYTES, DeductionGuide, FUNCTION_BYTES,
    GLOBAL_BYTES, GUIDE_BYTES, INSTANCE_BYTES, LEFT_OUT_BYTES, MEMBER_BYTES, NS_BYTES, SPAN_BYTES,
    TEMPLATE_BYTES, TYPEDEF_BYTES, USING_BYTES, arena_read, arena_write, decode_binding,
    decode_c_fn, decode_class, decode_class_enum, decode_function, decode_global, decode_guide,
    decode_instance, decode_left_out, decode_member, decode_namespace, decode_template,
    decode_typedef_meta, decode_using, encode_binding, encode_c_fn, encode_class,
    encode_class_enum, encode_function, encode_global, encode_guide, encode_instance,
    encode_left_out, encode_member, encode_namespace, encode_template, encode_typedef,
    encode_using, pool_get, pool_put,
};
use super::support::Line;
use crate::buffer::Buffer;
use crate::error::Error;
use crate::lex::token::Token;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::window::arena::{Arena, BytePool};

pub const BASES: usize = 16;

pub const CLASSES: usize = 4096;
pub const MEMBERS: usize = 8192;
pub const FUNCTIONS: usize = 2048;
pub const TEMPLATES: usize = 8192;
pub const INSTANCES: usize = 4096;
pub const VARIABLES: usize = 1024;
pub const FRAMES: usize = 256;
pub const BLOCKS: usize = 512;
pub const NAME: usize = 512;
pub const CLASS_ENUMERATORS: usize = 4096;

#[derive(Clone, Copy)]
pub struct ClassEnumerator {
    pub class: usize,
    pub name: [u8; NAME],
    pub length: usize,
    pub value: i128,
    pub known: bool,
    pub symbol: (u64, u64),
    pub ty: (u64, u64),
    pub init_tokens: Range,
    pub elem_class: usize,
}

impl ClassEnumerator {
    pub fn new() -> ClassEnumerator {
        ClassEnumerator {
            class: NONE,
            name: [0; NAME],
            length: 0,
            value: 0,
            known: false,
            symbol: (0, 0),
            ty: (0, 0),
            init_tokens: Range::new(),
            elem_class: NONE,
        }
    }
}
pub const ASM_NAMES: usize = 1024;
pub const MANGLED: usize = 256;
pub const PARAMETERS: usize = 32;
pub const AUTOS: usize = 256;
pub const TYPEDEFS: usize = 8192;
pub const LEFT_OUT: usize = 4096;

#[derive(Clone, Copy)]
pub struct LeftOut {
    pub class: bool,
    pub owner: usize,
    pub name: [u8; NAME],
    pub length: usize,
}

impl LeftOut {
    pub const NEW: LeftOut = LeftOut {
        class: false,
        owner: NONE,
        name: [0; NAME],
        length: 0,
    };

    pub fn new() -> LeftOut {
        LeftOut::NEW
    }
}
pub const TAGS: usize = 128;
pub const TYPE: usize = 1024;
pub const NONE: usize = usize::MAX;
pub const PARAMS: usize = 16;
pub const NO_PARAM: u32 = u32::MAX;
pub const BY_VALUE: u32 = 1;
pub const BY_POINTER: u32 = 2;
pub const BY_LEASE: u32 = 3;
pub const BY_COPY: u32 = 4;
pub const FULLS: usize = 32;
pub const TEMPS: usize = 64;
pub const TOKEN_WINDOW: u64 = 256 << 20;
pub const NAMESPACES: usize = 256;
pub const OPEN: usize = 32;
pub const USINGS: usize = 256;
pub const CANDIDATES: usize = 16;
pub const GLOBALS: usize = 512;
pub const DOTTED: usize = 256;
pub const GLOBAL: usize = NONE;
pub const USING_STEPS: usize = 4;
pub const BINDINGS: usize = 1024;
pub const BOUND: &[u8] = b"__cap_bound_";
pub const WARNINGS: usize = 128;

#[derive(Clone, Copy)]
pub struct Qualified {
    pub found: bool,
    pub pending: bool,
    pub destructor: bool,
    pub explicit: bool,
    pub class: usize,
    pub template: usize,
    pub member: usize,
    pub role: Role,
    pub name: [u8; NAME],
    pub length: usize,
    pub signature: (u64, u64),
    pub token: Token,
}

impl Qualified {
    pub fn new() -> Qualified {
        Qualified {
            found: false,
            pending: false,
            destructor: false,
            explicit: false,
            class: NONE,
            template: NONE,
            member: NONE,
            role: Role::Method,
            name: [0; NAME],
            length: 0,
            signature: (0, 0),
            token: Token::new(crate::lex::kind::Kind::End),
        }
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.length]
    }
}

#[derive(Clone, Copy)]
pub struct Binding {
    pub name: u32,
    pub lisp: [u8; TYPE],
    pub length: usize,
}

impl Binding {
    pub fn lisp(&self) -> &[u8] {
        &self.lisp[..self.length]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub start: u64,
    pub end: u64,
}

impl Range {
    pub fn new() -> Range {
        Range { start: 0, end: 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
}

#[derive(Clone, Copy)]
pub struct Namespace {
    pub name: [u8; NAME],
    pub length: usize,
    pub parent: usize,
    pub inline_: bool,
    pub anonymous: bool,
}

impl Namespace {
    pub fn name(&self) -> &[u8] {
        &self.name[..self.length]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    Namespace,
    Linkage,
    LinkageCpp,
    Export,
}

#[derive(Clone, Copy)]
pub struct Open {
    pub kind: Opened,
    pub namespace: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Use {
    Directive,
    Declaration,
    Alias,
}

#[derive(Clone, Copy)]
pub struct Using {
    pub kind: Use,
    pub scope: usize,
    pub depth: usize,
    pub target: usize,
    pub name: [u8; NAME],
    pub length: usize,
}

impl Using {
    pub fn name(&self) -> &[u8] {
        &self.name[..self.length]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Field,
    Method,
    Constructor,
    Destructor,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Plain,
    Value,
    Pointer,
    Reference,
    Own,
    Array,
    RvalueRef,
}

#[derive(Clone, Copy)]
pub struct Class {
    pub name: [u8; NAME],
    pub length: usize,
    pub base: usize,
    pub vptr: bool,
    pub polymorphic: bool,
    pub destructor: bool,
    pub user_destructor: bool,
    pub copyable: bool,
    pub lambda: bool,
    pub outer: usize,
    pub self_copy: bool,
    pub constructor: usize,
    pub construct: bool,
    pub slots: u32,
    pub complete: bool,
    pub forward: bool,
    pub final_: bool,
    pub union: bool,
    pub namespace: usize,
    pub lisp: [u8; DOTTED],
    pub lisp_length: usize,
    pub template: usize,
    pub args: [u8; TYPE],
    pub args_length: usize,
    pub bases: [usize; BASES],
    pub base_count: usize,
    pub virtual_bases: u16,
    pub friends: (u64, u64),
    pub rtti: bool,
    pub unnamed: bool,
    pub local: bool,
    pub packed: bool,
    pub align: u32,
    pub using_targets: [u16; 4],
    pub using_target_count: u8,
}

impl Class {
    pub fn new() -> Class {
        Class {
            name: [0; NAME],
            length: 0,
            base: NONE,
            vptr: false,
            polymorphic: false,
            destructor: false,
            user_destructor: false,
            copyable: true,
            lambda: false,
            outer: NONE,
            self_copy: false,
            constructor: NONE,
            construct: false,
            slots: 0,
            final_: false,
            union: false,
            complete: false,
            forward: false,
            namespace: GLOBAL,
            lisp: [0; DOTTED],
            lisp_length: 0,
            template: NONE,
            args: [0; TYPE],
            args_length: 0,
            bases: [NONE; BASES],
            base_count: 0,
            virtual_bases: 0,
            friends: (0, 0),
            rtti: false,
            unnamed: false,
            local: false,
            packed: false,
            align: 0,
            using_targets: [0; 4],
            using_target_count: 0,
        }
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.length]
    }

    pub fn lisp(&self) -> &[u8] {
        &self.lisp[..self.lisp_length]
    }

    pub fn args(&self) -> &[u8] {
        &self.args[..self.args_length]
    }
}

#[derive(Clone, Copy)]
pub struct Global {
    pub name: [u8; NAME],
    pub length: usize,
    pub namespace: usize,
    pub enumerator: bool,
}

impl Global {
    pub fn name(&self) -> &[u8] {
        &self.name[..self.length]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Found {
    Nothing,
    Class(usize),
    Typedef(usize),
    Tag(usize),
}

#[derive(Clone, Copy)]
pub struct Member {
    pub class: usize,
    pub name: [u8; NAME],
    pub length: usize,
    pub role: Role,
    pub virtual_: bool,
    pub pure: bool,
    pub final_: bool,
    pub slot: u32,
    pub constant: bool,
    pub volatile_: bool,
    pub field_class: usize,
    pub field_reach: Reach,
    pub mangled: [u8; MANGLED],
    pub mangled_length: usize,
    pub signature: (u64, u64),
    pub body: (u64, u64),
    pub references: u32,
    pub reads: u32,
    pub classes: [u32; PARAMS],
    pub token: Token,
    pub deferred: bool,
    pub used: bool,
    pub written: bool,
    pub static_: bool,
    pub template: usize,
    pub instance: usize,
    pub capture: u8,
    pub mutable_: bool,
    pub no_unique_address: bool,
    pub explicit_this: bool,
    pub noexcept_: bool,
    pub override_: bool,
    pub explicit_: bool,
    pub ref_qual: u8,
    pub defaulted: bool,
    pub deleted: bool,
    pub constexpr_: bool,
    pub always_inline: bool,
    pub inherited: usize,
}

impl Member {
    pub fn new() -> Member {
        Member {
            class: NONE,
            name: [0; NAME],
            length: 0,
            role: Role::Field,
            virtual_: false,
            pure: false,
            final_: false,
            slot: 0,
            constant: false,
            volatile_: false,
            field_class: NONE,
            field_reach: Reach::Plain,
            mangled: [0; MANGLED],
            mangled_length: 0,
            signature: (0, 0),
            body: (0, 0),
            references: 0,
            reads: 0,
            classes: [NO_PARAM; PARAMS],
            token: Token::new(crate::lex::kind::Kind::End),
            deferred: false,
            used: false,
            written: false,
            static_: false,
            template: NONE,
            instance: NONE,
            capture: 0,
            mutable_: false,
            no_unique_address: false,
            explicit_this: false,
            noexcept_: false,
            override_: false,
            explicit_: false,
            ref_qual: 0,
            defaulted: false,
            deleted: false,
            constexpr_: false,
            always_inline: false,
            inherited: NONE,
        }
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.length]
    }

    pub fn mangled(&self) -> &[u8] {
        &self.mangled[..self.mangled_length]
    }
}

#[derive(Clone, Copy)]
pub struct Function {
    pub name: [u8; NAME],
    pub length: usize,
    pub mangled: [u8; MANGLED],
    pub mangled_length: usize,
    pub references: u32,
    pub reads: u32,
    pub classes: [u32; PARAMS],
    pub namespace: usize,
    pub count: usize,
    pub variadic: bool,
    pub result: (u64, u64),
    pub defaults: (u64, u64),
    pub signature: (u64, u64),
    pub noexcept_: bool,
    pub coroutine: bool,
    pub exported: bool,
}

impl Function {
    pub fn new() -> Function {
        Function {
            name: [0; NAME],
            length: 0,
            mangled: [0; MANGLED],
            mangled_length: 0,
            references: 0,
            reads: 0,
            classes: [NO_PARAM; PARAMS],
            namespace: GLOBAL,
            count: 0,
            variadic: false,
            result: (0, 0),
            defaults: (0, 0),
            signature: (0, 0),
            noexcept_: false,
            coroutine: false,
            exported: false,
        }
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.length]
    }

    pub fn mangled(&self) -> &[u8] {
        &self.mangled[..self.mangled_length]
    }
}

#[derive(Clone, Copy)]
pub struct Candidates {
    pub found: [usize; CANDIDATES],
    pub count: usize,
    pub overflow: bool,
}

impl Candidates {
    pub fn new() -> Candidates {
        Candidates {
            found: [NONE; CANDIDATES],
            count: 0,
            overflow: false,
        }
    }

    pub fn add(&mut self, f: usize) {
        let mut i = 0;
        while i < self.count {
            if self.found[i] == f {
                return;
            }
            i += 1;
        }
        if self.count == CANDIDATES {
            self.overflow = true;
            return;
        }
        self.found[self.count] = f;
        self.count += 1;
    }
}

#[derive(Clone, Copy)]
pub struct Template {
    pub name: [u8; NAME],
    pub length: usize,
    pub refused: bool,
    pub parameters: [u32; PARAMETERS],
    pub count: usize,
    pub tokens: Range,
    pub namespace: usize,
    pub signature: (u64, u64),
    pub references: u32,
    pub reads: u32,
    pub token: Token,
    pub end: u64,
    pub class: bool,
    pub defined: bool,
    pub defaults: [Range; PARAMETERS],
    pub primary: usize,
    pub pattern: [u8; TYPE],
    pub pattern_length: usize,
    pub pattern_tokens: Range,
    pub member_of: usize,
    pub overload: usize,
    pub owner: usize,
    pub member: usize,
    pub specialises: usize,
    pub pack: usize,
    pub expanded_from: usize,
    pub arity: usize,
    pub mangle_with: usize,
    pub values: u32,
    pub value_types: [(u64, u64); PARAMETERS],
    pub value_of: [usize; PARAMETERS],
    pub concept: bool,
    pub variable: bool,
    pub alias: bool,
    pub requires: Range,
    pub trailing: Range,
    pub constraints: [usize; PARAMETERS],
    pub constraint_args: [Range; PARAMETERS],
    pub template_params: u32,
    pub pack_after: bool,
    pub always_inline: bool,
    pub pack_mask: u32,
    pub nested_owner: usize,
}

impl Template {
    pub fn new(token: Token, namespace: usize) -> Template {
        Template {
            name: [0; NAME],
            length: 0,
            refused: false,
            parameters: [0; PARAMETERS],
            count: 0,
            tokens: Range::new(),
            namespace,
            signature: (0, 0),
            references: 0,
            reads: 0,
            token,
            end: 0,
            class: false,
            defined: false,
            defaults: [Range::new(); PARAMETERS],
            primary: NONE,
            pattern: [0; TYPE],
            pattern_length: 0,
            pattern_tokens: Range::new(),
            member_of: NONE,
            overload: 0,
            owner: NONE,
            member: NONE,
            specialises: NONE,
            pack: NONE,
            expanded_from: NONE,
            arity: 0,
            mangle_with: NONE,
            values: 0,
            value_types: [(0, 0); PARAMETERS],
            value_of: [NONE; PARAMETERS],
            concept: false,
            variable: false,
            alias: false,
            requires: Range::new(),
            trailing: Range::new(),
            constraints: [NONE; PARAMETERS],
            constraint_args: [Range::new(); PARAMETERS],
            template_params: 0,
            pack_after: false,
            always_inline: false,
            pack_mask: 0,
            nested_owner: NONE,
        }
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.length]
    }

    pub fn pattern(&self) -> &[u8] {
        &self.pattern[..self.pattern_length]
    }
}

#[derive(Clone, Copy)]
pub struct Instance {
    pub template: usize,
    pub mangled: [u8; MANGLED],
    pub mangled_length: usize,
    pub bindings: [usize; PARAMETERS],
    pub done: bool,
    pub token: Token,
    pub class: usize,
    pub result: (u64, u64),
    pub signature: (u64, u64),
}

impl Instance {
    pub fn new(template: usize, token: Token) -> Instance {
        Instance {
            template,
            mangled: [0; MANGLED],
            mangled_length: 0,
            bindings: [NONE; PARAMETERS],
            done: true,
            token,
            class: NONE,
            result: (0, 0),
            signature: (0, 0),
        }
    }

    pub fn mangled(&self) -> &[u8] {
        &self.mangled[..self.mangled_length]
    }
}

#[derive(Clone, Copy)]
pub struct Full {
    pub at: u64,
    pub first: usize,
    pub conditional: u32,
}

#[derive(Clone, Copy)]
pub struct Temp {
    pub number: u64,
    pub copy: bool,
    pub class: usize,
    pub at: u64,
    pub end: u64,
}

#[derive(Clone, Copy)]
pub struct Variable {
    pub name: u32,
    pub depth: usize,
    pub class: usize,
    pub reach: Reach,
    pub destroy: bool,
    pub ty: (u64, u64),
    pub namespace: usize,
    pub static_symbol: (u64, u64),
    pub const_val: Option<i128>,
    pub local_fn: usize,
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub at: u64,
    pub end: u64,
    pub instance: usize,
}

#[derive(Clone, Copy)]
pub struct Operand {
    pub at: u64,
    pub end: u64,
    pub class: usize,
    pub reach: Reach,
}

pub struct Cpp {
    pub pool: Option<BytePool>,
    pub class_enum_arena: Option<Arena>,
    pub class_enumerator_count: usize,
    pub class_arena: Option<Arena>,
    pub class_count: usize,
    pub member_arena: Option<Arena>,
    pub member_count: usize,
    pub function_arena: Option<Arena>,
    pub function_count: usize,
    pub current_function: usize,
    pub template_arena: Option<Arena>,
    pub template_count: usize,
    pub instance_arena: Option<Arena>,
    pub instance_count: usize,
    pub variables: [Variable; VARIABLES],
    pub variable_count: usize,
    pub variable_floor: usize,
    pub typedef_floor: usize,
    pub using_floor: usize,
    pub frames: [Frame; FRAMES],
    pub frame_count: usize,
    pub floor: usize,
    pub blocks: [usize; BLOCKS],
    pub block_count: usize,
    pub tokens: Option<Buffer>,
    pub text: Option<Buffer>,
    pub recording: bool,
    pub record_depth: u32,
    pub saved: u64,
    pub last: u64,
    pub ns_arena: Option<Arena>,
    pub namespace_count: usize,
    pub namespace: usize,
    pub outside_namespace: Option<usize>,
    pub static_definition: bool,
    pub asm_names: [u32; ASM_NAMES],
    pub asm_name_count: usize,
    pub opened: [Open; OPEN],
    pub open_count: usize,
    pub using_arena: Option<Arena>,
    pub using_count: usize,
    pub c_linkage: bool,
    pub c_fn_arena: Option<Arena>,
    pub c_count: usize,
    pub ranges: u64,
    pub structured: u64,
    pub structuring: bool,
    pub local_mark: &'static [u8],
    pub arguments_of: usize,
    pub warnings: [Error; WARNINGS],
    pub warning_count: usize,
    pub warnings_dropped: usize,
    pub linkage_block: bool,
    pub count: u64,
    pub returned: u64,
    pub item: u64,
    pub method: usize,
    pub class: usize,
    pub instance: usize,
    pub making: usize,
    pub generic_owner: usize,
    pub nested_outer: usize,
    pub outside_row: usize,
    pub outside_probing: bool,
    pub in_param_spec: bool,
    pub forwards: usize,
    pub explicit_at: u64,
    pub generic: bool,
    pub trailing: Range,
    pub dependent: bool,
    pub function_depth: usize,
    pub result: (u64, u64),
    pub minimum_stack: u64,
    pub arguments: (u64, u64),
    pub direct: bool,
    pub direct_full: bool,
    pub argument_bounds: [(u64, u64); PARAMS],
    pub argument_count: usize,
    pub argument_types: Line,
    pub noting_arguments: bool,
    pub clause_parameters: bool,
    pub initialized: bool,
    pub after_colon: bool,
    pub declared_read: bool,
    pub operand: Operand,
    pub temporaries: u64,
    pub lambda_parameters: bool,
    pub forward_parameter: bool,
    pub saw_noexcept: bool,
    pub member_of_type: bool,
    pub uncovered: [u8; 240],
    pub uncovered_length: usize,
    pub poisoned_arena: Option<Arena>,
    pub poisoned_count: usize,
    pub left_out_arena: Option<Arena>,
    pub left_out_count: usize,
    pub pattern_parameters: [u32; PARAMETERS],
    pub pattern_count: usize,
    pub plain: bool,
    pub enum_next: i128,
    pub enum_next_known: bool,
    pub fulls: [Full; FULLS],
    pub full_count: usize,
    pub temps: [Temp; TEMPS],
    pub temp_count: usize,
    pub conditional: u32,
    pub copying: bool,
    pub member_always_inline: bool,
    pub runtime: bool,
    pub typedef_arena: Option<Arena>,
    pub typedef_count: usize,
    pub member_typedef: usize,
    pub global_arena: Option<Arena>,
    pub global_count: usize,
    pub tags: [([u8; NAME], &'static [u8], usize); TAGS],
    pub tag_count: usize,
    pub tag_spaces: [usize; TAGS],
    pub tag_classes: [usize; TAGS],
    pub nested_tags: [u16; 256],
    pub nested_tag_count: usize,
    pub tag_scoped: [bool; TAGS],
    pub tag_underlying: [(u64, u64); TAGS],
    pub scoped_enum: usize,
    pub current_enum: usize,
    pub scoped_cases: Line,
    pub enum_owner: usize,
    pub binding_arena: Option<Arena>,
    pub binding_count: usize,
    pub qualified: Qualified,
    pub declaring: [u32; PARAMETERS],
    pub declaring_count: usize,
    pub specialising: bool,
    pub conversion: Line,
    pub class_in_declaration: bool,
    pub ref_shrink: u64,
    pub special_pattern: Range,
    pub special_member: usize,
    pub evaluation: super::evaluate::Evaluation,
    pub trial_unknown: bool,
    pub trial: bool,
    pub autos: [(u64, u8); AUTOS],
    pub auto_count: usize,
    pub thread_local: bool,
    pub exporting: bool,
    pub export_block: bool,
    pub module_name: [u8; 256],
    pub module_name_length: usize,
    pub module_partition: [u8; 128],
    pub module_partition_length: usize,
    pub private_module: bool,
    pub sfinae: bool,
    pub in_coroutine: bool,
    pub fn_noexcept: bool,
    pub anon_classes: u64,
    pub guide_arena: Option<Arena>,
    pub guide_count: usize,
    pub deducing_this: bool,
    pub in_pattern: bool,
    pub instantiating: [usize; 64],
    pub instantiating_count: usize,
    pub pending_friends: [(usize, (u64, u64)); 128],
    pub pending_friend_count: usize,
    pub template_hashes: [u16; HASH_CAP],
    pub template_owner: [u16; HASH_CAP],
    pub template_primary: [u16; HASH_CAP],
    pub template_member_of: [u16; HASH_CAP],
    pub class_hashes: [u16; HASH_CAP],
    pub class_lisp_hashes: [u16; HASH_CAP],
    pub class_forward: [bool; HASH_CAP],
    pub class_enclosing: [u16; HASH_CAP],
    pub member_inherited: [u16; HASH_CAP],
    pub member_bits: [u8; HASH_CAP],
    pub member_hashes: [u16; HASH_CAP],
    pub member_class: [u16; HASH_CAP],
    pub member_pending: [bool; HASH_CAP],
    pub instance_done: [bool; HASH_CAP],
    pub instance_class: [u16; HASH_CAP],
    pub instance_copies: [u32; HASH_CAP],
    pub function_hashes: [u16; HASH_CAP],
    pub typedef_hashes: [u16; HASH_CAP],
    pub typedef_full_hashes: [u16; HASH_CAP],
    pub typedef_type_hashes: [u16; HASH_CAP],
    pub typedef_class_owner: [u16; HASH_CAP],
    pub typedef_depth: [u16; HASH_CAP],
    pub left_out_hashes: [u16; HASH_CAP],
    pub class_enum_hashes: [u16; HASH_CAP],
    pub global_hashes: [u16; HASH_CAP],
    pub poisoned_hashes: [u16; HASH_CAP],
    pub poisoned_ns: [u16; HASH_CAP],
    pub binding_hashes: [u16; HASH_CAP],
    pub using_scope: [u16; 1024],
    pub using_hashes: [u16; 1024],
    pub using_kind: [u8; 1024],
    pub ns_parent: [usize; 256],
    pub ns_transparent: [bool; 256],
    pub ns_hashes: [u16; 256],
    pub completed_classes: [u16; HASH_CAP],
    pub completed_forward: [bool; HASH_CAP],
    pub completed_count: usize,
    pub written_members: [u32; HASH_CAP],
    pub written_log_count: usize,
}

pub const HASH_CAP: usize = 8192;
pub const NO_U16: u16 = u16::MAX;

#[inline]
pub fn idx_u16(i: usize) -> u16 {
    if i == NONE || i >= (u16::MAX as usize) {
        NO_U16
    } else {
        i as u16
    }
}

#[inline]
pub fn name_hash(bytes: &[u8]) -> u16 {
    let mut h: u32 = 2166136261;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u32;
        h = h.wrapping_mul(16777619);
        i += 1;
    }
    ((h ^ (h >> 16)) & 0xffff) as u16
}

impl Cpp {
    pub fn new() -> Cpp {
        Cpp {
            pool: None,
            class_enum_arena: None,
            class_enumerator_count: 0,
            class_arena: None,
            class_count: 0,
            member_arena: None,
            member_count: 0,
            function_arena: None,
            function_count: 0,
            template_arena: None,
            template_count: 0,
            instance_arena: None,
            instance_count: 0,
            variables: [Variable {
                name: 0,
                depth: 0,
                class: NONE,
                reach: Reach::Plain,
                destroy: false,
                ty: (0, 0),
                namespace: GLOBAL,
                static_symbol: (0, 0),
                const_val: None,
                local_fn: NONE,
            }; VARIABLES],
            variable_count: 0,
            variable_floor: 0,
            typedef_floor: 0,
            using_floor: 0,
            frames: [Frame {
                at: 0,
                end: 0,
                instance: NONE,
            }; FRAMES],
            frame_count: 0,
            floor: 0,
            blocks: [0; BLOCKS],
            block_count: 0,
            tokens: None,
            text: None,
            recording: false,
            record_depth: 0,
            saved: u64::MAX,
            last: 0,
            ns_arena: None,
            namespace_count: 0,
            namespace: GLOBAL,
            outside_namespace: None,
            static_definition: false,
            asm_names: [0; ASM_NAMES],
            asm_name_count: 0,
            opened: [Open {
                kind: Opened::Namespace,
                namespace: GLOBAL,
            }; OPEN],
            open_count: 0,
            using_arena: None,
            using_count: 0,
            c_linkage: false,
            c_fn_arena: None,
            c_count: 0,
            ranges: 0,
            structured: 0,
            structuring: false,
            local_mark: b"",
            arguments_of: NONE,
            warnings: [Error::new(b"W017", &[]); WARNINGS],
            warning_count: 0,
            warnings_dropped: 0,
            linkage_block: false,
            count: 0,
            returned: 0,
            item: 0,
            method: NONE,
            current_function: NONE,
            class: NONE,
            instance: NONE,
            making: NONE,
            generic_owner: NONE,
            nested_outer: NONE,
            outside_row: NONE,
            outside_probing: false,
            in_param_spec: false,
            forwards: 0,
            explicit_at: u64::MAX,
            autos: [(0, 0); AUTOS],
            auto_count: 0,
            generic: false,
            trailing: Range::new(),
            dependent: false,
            function_depth: 0,
            result: (0, 0),
            minimum_stack: 0,
            arguments: (0, 0),
            direct: false,
            direct_full: false,
            argument_bounds: [(0, 0); PARAMS],
            argument_count: 0,
            argument_types: Line::new(),
            noting_arguments: false,
            clause_parameters: false,
            initialized: false,
            after_colon: false,
            declared_read: false,
            operand: Operand {
                at: u64::MAX,
                end: 0,
                class: NONE,
                reach: Reach::Plain,
            },
            temporaries: 0,
            lambda_parameters: false,
            forward_parameter: false,
            saw_noexcept: false,
            member_of_type: false,
            uncovered: [0; 240],
            uncovered_length: 0,
            poisoned_arena: None,
            poisoned_count: 0,
            left_out_arena: None,
            left_out_count: 0,
            pattern_parameters: [0; PARAMETERS],
            pattern_count: 0,
            plain: false,
            enum_next: 0,
            enum_next_known: true,
            fulls: [Full {
                at: 0,
                first: 0,
                conditional: 0,
            }; FULLS],
            full_count: 0,
            temps: [Temp {
                number: 0,
                copy: false,
                class: NONE,
                at: 0,
                end: 0,
            }; TEMPS],
            temp_count: 0,
            conditional: 0,
            copying: false,
            member_always_inline: false,
            runtime: false,
            typedef_arena: None,
            trial_unknown: false,
            trial: false,
            typedef_count: 0,
            member_typedef: NONE,
            global_arena: None,
            global_count: 0,
            tags: [([0; NAME], b"", 0); TAGS],
            tag_count: 0,
            tag_spaces: [GLOBAL; TAGS],
            tag_classes: [NONE; TAGS],
            nested_tags: [0; 256],
            nested_tag_count: 0,
            tag_scoped: [false; TAGS],
            tag_underlying: [(0, 0); TAGS],
            scoped_enum: NONE,
            current_enum: NONE,
            scoped_cases: Line::new(),
            enum_owner: NONE,
            binding_arena: None,
            binding_count: 0,
            qualified: Qualified::new(),
            declaring: [0; PARAMETERS],
            declaring_count: 0,
            specialising: false,
            conversion: Line::new(),
            class_in_declaration: false,
            ref_shrink: 0,
            special_pattern: Range::new(),
            special_member: NONE,
            evaluation: super::evaluate::Evaluation::new(),
            thread_local: false,
            exporting: false,
            export_block: false,
            module_name: [0; 256],
            module_name_length: 0,
            module_partition: [0; 128],
            module_partition_length: 0,
            private_module: false,
            sfinae: false,
            in_coroutine: false,
            fn_noexcept: false,
            anon_classes: 0,
            guide_arena: None,
            guide_count: 0,
            deducing_this: false,
            in_pattern: false,
            instantiating: [NONE; 64],
            instantiating_count: 0,
            pending_friends: [(NONE, (0, 0)); 128],
            pending_friend_count: 0,
            template_hashes: [0; HASH_CAP],
            template_owner: [NO_U16; HASH_CAP],
            template_primary: [NO_U16; HASH_CAP],
            template_member_of: [NO_U16; HASH_CAP],
            class_hashes: [0; HASH_CAP],
            class_lisp_hashes: [0; HASH_CAP],
            class_forward: [false; HASH_CAP],
            class_enclosing: [NO_U16; HASH_CAP],
            member_inherited: [NO_U16; HASH_CAP],
            member_bits: [0; HASH_CAP],
            member_hashes: [0; HASH_CAP],
            member_class: [NO_U16; HASH_CAP],
            member_pending: [false; HASH_CAP],
            instance_done: [true; HASH_CAP],
            instance_class: [NO_U16; HASH_CAP],
            instance_copies: [0; HASH_CAP],
            function_hashes: [0; HASH_CAP],
            typedef_hashes: [0; HASH_CAP],
            typedef_full_hashes: [0; HASH_CAP],
            typedef_type_hashes: [0; HASH_CAP],
            typedef_class_owner: [NO_U16; HASH_CAP],
            typedef_depth: [0; HASH_CAP],
            left_out_hashes: [0; HASH_CAP],
            class_enum_hashes: [0; HASH_CAP],
            global_hashes: [0; HASH_CAP],
            poisoned_hashes: [0; HASH_CAP],
            poisoned_ns: [NO_U16; HASH_CAP],
            binding_hashes: [0; HASH_CAP],
            using_scope: [NO_U16; 1024],
            using_hashes: [0; 1024],
            using_kind: [0; 1024],
            ns_parent: [GLOBAL; 256],
            ns_transparent: [false; 256],
            ns_hashes: [0; 256],
            completed_classes: [NO_U16; HASH_CAP],
            completed_forward: [false; HASH_CAP],
            completed_count: 0,
            written_members: [0; HASH_CAP],
            written_log_count: 0,
        }
    }

    pub fn open(&mut self, system: &mut System, directory: &[u8], pages: u32) -> Result<(), Error> {
        self.tokens = Some(Buffer::new(system, directory, pages)?);
        self.text = Some(Buffer::new(system, directory, pages)?);
        self.pool = match BytePool::new(65536) {
            Some(p) => Some(p),
            None => return Err(closed()),
        };
        self.class_enum_arena = match Arena::new(CLASS_ENUM_BYTES, 32) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.class_arena = match Arena::new(CLASS_BYTES, 64) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.member_arena = match Arena::new(MEMBER_BYTES, 64) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.function_arena = match Arena::new(FUNCTION_BYTES, 32) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.template_arena = match Arena::new(TEMPLATE_BYTES, 64) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.instance_arena = match Arena::new(INSTANCE_BYTES, 64) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.ns_arena = match Arena::new(NS_BYTES, 32) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.using_arena = match Arena::new(USING_BYTES, 32) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.c_fn_arena = match Arena::new(C_FN_BYTES, 32) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.poisoned_arena = match Arena::new(SPAN_BYTES, 32) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.left_out_arena = match Arena::new(LEFT_OUT_BYTES, 32) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.typedef_arena = match Arena::new(TYPEDEF_BYTES, 64) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.global_arena = match Arena::new(GLOBAL_BYTES, 32) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.binding_arena = match Arena::new(BINDING_BYTES, 64) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        self.guide_arena = match Arena::new(GUIDE_BYTES, 16) {
            Some(a) => Some(a),
            None => return Err(closed()),
        };
        Ok(())
    }

    pub fn finish(&mut self, system: &mut System) {
        if let Some(b) = &mut self.tokens {
            b.finish(system);
        }
        if let Some(b) = &mut self.text {
            b.finish(system);
        }
        if let Some(p) = &mut self.pool {
            p.free();
        }
        if let Some(a) = &mut self.class_enum_arena {
            a.free();
        }
        if let Some(a) = &mut self.class_arena {
            a.free();
        }
        if let Some(a) = &mut self.member_arena {
            a.free();
        }
        if let Some(a) = &mut self.function_arena {
            a.free();
        }
        if let Some(a) = &mut self.template_arena {
            a.free();
        }
        if let Some(a) = &mut self.instance_arena {
            a.free();
        }
        if let Some(a) = &mut self.ns_arena {
            a.free();
        }
        if let Some(a) = &mut self.using_arena {
            a.free();
        }
        if let Some(a) = &mut self.c_fn_arena {
            a.free();
        }
        if let Some(a) = &mut self.poisoned_arena {
            a.free();
        }
        if let Some(a) = &mut self.left_out_arena {
            a.free();
        }
        if let Some(a) = &mut self.typedef_arena {
            a.free();
        }
        if let Some(a) = &mut self.global_arena {
            a.free();
        }
        if let Some(a) = &mut self.binding_arena {
            a.free();
        }
        if let Some(a) = &mut self.guide_arena {
            a.free();
        }
    }

    pub fn is_instantiating(&self, c: usize) -> bool {
        let mut i = 0;
        while i < self.instantiating_count {
            if self.instantiating[i] == c {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn enclosing_is_instance(&self, c: usize) -> bool {
        let mut cur = c;
        let mut steps = 0;
        while cur != NONE && steps < 16 {
            if self.class_at(cur).template != NONE {
                return true;
            }
            cur = if cur < HASH_CAP && self.class_enclosing[cur] != NO_U16 {
                self.class_enclosing[cur] as usize
            } else {
                NONE
            };
            steps += 1;
        }
        false
    }

    pub fn enclosing_of(&self, c: usize) -> usize {
        if c == NONE {
            return NONE;
        }
        if c < HASH_CAP && self.class_enclosing[c] != NO_U16 {
            return self.class_enclosing[c] as usize;
        }
        self.class_at(c).outer
    }

    pub fn enclosing_template_class(&self, c: usize, t: usize) -> usize {
        let mut cur = c;
        let mut steps = 0;
        while cur != NONE && steps < 16 {
            if self.class_at(cur).template == t {
                return cur;
            }
            cur = if cur < HASH_CAP && self.class_enclosing[cur] != NO_U16 {
                self.class_enclosing[cur] as usize
            } else {
                NONE
            };
            steps += 1;
        }
        NONE
    }

    pub fn nested_class_of(&self, owner: usize, name: &[u8]) -> usize {
        let o16 = idx_u16(owner);
        let h = name_hash(name);
        let mut i = 0;
        while i < self.class_count {
            if i < HASH_CAP && (self.class_enclosing[i] != o16 || self.class_hashes[i] != h) {
                i += 1;
                continue;
            }
            let c = self.class_at(i);
            if c.template == NONE && c.name() == name {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn nested_class_visible(&self, c: usize, name: &[u8]) -> usize {
        let mut cur = c;
        let mut steps = 0;
        while cur != NONE && steps < 16 {
            if cur != c && self.class_at(cur).name() == name {
                return cur;
            }
            let found = self.nested_class_of(cur, name);
            if found != NONE {
                return found;
            }
            let mut b = self.class_at(cur).base;
            let mut bsteps = 0;
            while b != NONE && bsteps < 16 {
                let bf = self.nested_class_of(b, name);
                if bf != NONE {
                    return bf;
                }
                b = self.class_at(b).base;
                bsteps += 1;
            }
            cur = if cur < HASH_CAP && self.class_enclosing[cur] != NO_U16 {
                self.class_enclosing[cur] as usize
            } else {
                NONE
            };
            steps += 1;
        }
        NONE
    }

    pub fn active(&self) -> bool {
        self.tokens.is_some()
    }

    pub fn class_at(&self, i: usize) -> Class {
        let mut rec = [0u8; CLASS_BYTES];
        if arena_read(&self.class_arena, i, &mut rec) {
            decode_class(&self.pool, &rec)
        } else {
            Class::new()
        }
    }

    pub fn set_class(&mut self, i: usize, c: &Class) -> bool {
        let mut rec = [0u8; CLASS_BYTES];
        encode_class(&mut self.pool, c, &mut rec);
        if arena_write(&mut self.class_arena, i, &rec) {
            if i < HASH_CAP {
                self.class_hashes[i] = name_hash(c.name());
                self.class_lisp_hashes[i] = name_hash(c.lisp());
                self.class_forward[i] = c.forward;
            }
            true
        } else {
            false
        }
    }

    pub fn push_class(&mut self, c: &Class) -> Option<usize> {
        let i = self.class_count;
        if i < HASH_CAP {
            self.class_enclosing[i] = NO_U16;
        }
        if self.set_class(i, c) {
            self.class_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn member_at(&self, i: usize) -> Member {
        let mut rec = [0u8; MEMBER_BYTES];
        if arena_read(&self.member_arena, i, &mut rec) {
            decode_member(&self.pool, &rec)
        } else {
            Member::new()
        }
    }

    pub fn set_member(&mut self, i: usize, m: &Member) -> bool {
        let mut rec = [0u8; MEMBER_BYTES];
        encode_member(&mut self.pool, m, &mut rec);
        if arena_write(&mut self.member_arena, i, &rec) {
            if i < HASH_CAP {
                self.member_hashes[i] = name_hash(m.name());
                self.member_class[i] = idx_u16(m.class);
                self.member_pending[i] = m.used && !m.written;
            }
            true
        } else {
            false
        }
    }

    pub fn push_member(&mut self, m: &Member) -> Option<usize> {
        let i = self.member_count;
        if self.set_member(i, m) {
            if i < HASH_CAP {
                self.member_inherited[i] = NO_U16;
                self.member_bits[i] = 0;
            }
            self.member_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn template_at(&self, i: usize) -> Template {
        let mut rec = [0u8; TEMPLATE_BYTES];
        if arena_read(&self.template_arena, i, &mut rec) {
            decode_template(&self.pool, &rec)
        } else {
            Template::new(Token::new(crate::lex::kind::Kind::End), GLOBAL)
        }
    }

    pub fn set_template(&mut self, i: usize, tp: &Template) -> bool {
        let mut rec = [0u8; TEMPLATE_BYTES];
        encode_template(&mut self.pool, tp, &mut rec);
        if arena_write(&mut self.template_arena, i, &rec) {
            if i < HASH_CAP {
                self.template_hashes[i] = name_hash(tp.name());
                self.template_owner[i] = idx_u16(tp.owner);
                self.template_primary[i] = idx_u16(tp.primary);
                self.template_member_of[i] = idx_u16(tp.member_of);
            }
            true
        } else {
            false
        }
    }

    pub fn push_template(&mut self, tp: &Template) -> Option<usize> {
        let i = self.template_count;
        if self.set_template(i, tp) {
            self.template_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn instance_at(&self, i: usize) -> Instance {
        let mut rec = [0u8; INSTANCE_BYTES];
        if arena_read(&self.instance_arena, i, &mut rec) {
            decode_instance(&self.pool, &rec)
        } else {
            Instance::new(NONE, Token::new(crate::lex::kind::Kind::End))
        }
    }

    pub fn set_instance(&mut self, i: usize, inst: &Instance) -> bool {
        let mut rec = [0u8; INSTANCE_BYTES];
        encode_instance(&mut self.pool, inst, &mut rec);
        if arena_write(&mut self.instance_arena, i, &rec) {
            if i < HASH_CAP {
                self.instance_done[i] = inst.done;
                self.instance_class[i] = idx_u16(inst.class);
            }
            true
        } else {
            false
        }
    }

    pub fn push_instance(&mut self, inst: &Instance) -> Option<usize> {
        let i = self.instance_count;
        if self.set_instance(i, inst) {
            if i < HASH_CAP {
                self.instance_copies[i] = 0;
            }
            self.instance_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn function_at(&self, i: usize) -> Function {
        let mut rec = [0u8; FUNCTION_BYTES];
        if arena_read(&self.function_arena, i, &mut rec) {
            decode_function(&self.pool, &rec)
        } else {
            Function::new()
        }
    }

    pub fn set_function(&mut self, i: usize, f: &Function) -> bool {
        let mut rec = [0u8; FUNCTION_BYTES];
        encode_function(&mut self.pool, f, &mut rec);
        if arena_write(&mut self.function_arena, i, &rec) {
            if i < HASH_CAP {
                self.function_hashes[i] = name_hash(f.name());
            }
            true
        } else {
            false
        }
    }

    pub fn push_function(&mut self, f: &Function) -> Option<usize> {
        let i = self.function_count;
        if self.set_function(i, f) {
            self.function_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn namespace_at(&self, i: usize) -> Namespace {
        let mut rec = [0u8; NS_BYTES];
        if arena_read(&self.ns_arena, i, &mut rec) {
            decode_namespace(&self.pool, &rec)
        } else {
            Namespace {
                name: [0; NAME],
                length: 0,
                parent: GLOBAL,
                inline_: false,
                anonymous: false,
            }
        }
    }

    pub fn set_namespace(&mut self, i: usize, n: &Namespace) -> bool {
        let mut rec = [0u8; NS_BYTES];
        encode_namespace(&mut self.pool, n, &mut rec);
        if arena_write(&mut self.ns_arena, i, &rec) {
            if i < 256 {
                self.ns_parent[i] = n.parent;
                self.ns_transparent[i] = n.inline_ || n.anonymous;
                self.ns_hashes[i] = name_hash(n.name());
            }
            true
        } else {
            false
        }
    }

    pub fn push_namespace(&mut self, n: &Namespace) -> Option<usize> {
        let i = self.namespace_count;
        if self.set_namespace(i, n) {
            self.namespace_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn using_at(&self, i: usize) -> Using {
        let mut rec = [0u8; USING_BYTES];
        if arena_read(&self.using_arena, i, &mut rec) {
            decode_using(&self.pool, &rec)
        } else {
            Using {
                kind: Use::Directive,
                scope: GLOBAL,
                depth: 0,
                target: GLOBAL,
                name: [0; NAME],
                length: 0,
            }
        }
    }

    pub fn push_using(&mut self, u: &Using) -> Option<usize> {
        let i = self.using_count;
        let mut rec = [0u8; USING_BYTES];
        encode_using(&mut self.pool, u, &mut rec);
        if arena_write(&mut self.using_arena, i, &rec) {
            if i < 1024 {
                self.using_scope[i] = idx_u16(u.scope);
                self.using_hashes[i] = name_hash(u.name());
                self.using_kind[i] = match u.kind {
                    Use::Directive => 0,
                    Use::Declaration => 1,
                    Use::Alias => 2,
                };
            }
            self.using_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn binding_at(&self, i: usize) -> Binding {
        let mut rec = [0u8; BINDING_BYTES];
        if arena_read(&self.binding_arena, i, &mut rec) {
            decode_binding(&self.pool, &rec)
        } else {
            Binding {
                name: 0,
                lisp: [0; TYPE],
                length: 0,
            }
        }
    }

    pub fn push_binding(&mut self, b: &Binding) -> Option<usize> {
        let i = self.binding_count;
        let mut rec = [0u8; BINDING_BYTES];
        encode_binding(&mut self.pool, b, &mut rec);
        if arena_write(&mut self.binding_arena, i, &rec) {
            if i < HASH_CAP {
                self.binding_hashes[i] = name_hash(b.lisp());
            }
            self.binding_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn class_enum_at(&self, i: usize) -> ClassEnumerator {
        let mut rec = [0u8; CLASS_ENUM_BYTES];
        if arena_read(&self.class_enum_arena, i, &mut rec) {
            decode_class_enum(&self.pool, &rec)
        } else {
            ClassEnumerator::new()
        }
    }

    pub fn set_class_enum(&mut self, i: usize, e: &ClassEnumerator) -> bool {
        let mut rec = [0u8; CLASS_ENUM_BYTES];
        encode_class_enum(&mut self.pool, e, &mut rec);
        if arena_write(&mut self.class_enum_arena, i, &rec) {
            if i < HASH_CAP {
                self.class_enum_hashes[i] = name_hash(&e.name[..e.length]);
            }
            true
        } else {
            false
        }
    }

    pub fn push_class_enum(&mut self, e: &ClassEnumerator) -> Option<usize> {
        let i = self.class_enumerator_count;
        if self.set_class_enum(i, e) {
            self.class_enumerator_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn left_out_at(&self, i: usize) -> LeftOut {
        let mut rec = [0u8; LEFT_OUT_BYTES];
        if arena_read(&self.left_out_arena, i, &mut rec) {
            decode_left_out(&self.pool, &rec)
        } else {
            LeftOut::NEW
        }
    }

    pub fn push_left_out(&mut self, l: &LeftOut) -> Option<usize> {
        let i = self.left_out_count;
        let mut rec = [0u8; LEFT_OUT_BYTES];
        encode_left_out(&mut self.pool, l, &mut rec);
        if arena_write(&mut self.left_out_arena, i, &rec) {
            if i < HASH_CAP {
                self.left_out_hashes[i] = name_hash(&l.name[..l.length]);
            }
            self.left_out_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn global_at(&self, i: usize) -> Global {
        let mut rec = [0u8; GLOBAL_BYTES];
        if arena_read(&self.global_arena, i, &mut rec) {
            decode_global(&self.pool, &rec)
        } else {
            Global {
                name: [0; NAME],
                length: 0,
                namespace: GLOBAL,
                enumerator: false,
            }
        }
    }

    pub fn push_global(&mut self, g: &Global) -> Option<usize> {
        let i = self.global_count;
        let mut rec = [0u8; GLOBAL_BYTES];
        encode_global(&mut self.pool, g, &mut rec);
        if arena_write(&mut self.global_arena, i, &rec) {
            if i < HASH_CAP {
                self.global_hashes[i] = name_hash(g.name());
            }
            self.global_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn poisoned_eq(&self, i: usize, name: &[u8]) -> bool {
        let mut rec = [0u8; SPAN_BYTES];
        if !arena_read(&self.poisoned_arena, i, &mut rec) {
            return false;
        }
        let off = Field::get32(&rec, 0);
        let len = Field::get32(&rec, 4) as usize;
        if len != name.len() || len > NAME {
            return false;
        }
        let mut buf = [0u8; NAME];
        let n = pool_get(&self.pool, off, len as u32, &mut buf);
        n == len && &buf[..n] == name
    }

    pub fn push_poisoned(&mut self, ns: usize, name: &[u8]) -> Option<usize> {
        let i = self.poisoned_count;
        let (off, len) = pool_put(&mut self.pool, name);
        let mut rec = [0u8; SPAN_BYTES];
        Field::put32(&mut rec, 0, off);
        Field::put32(&mut rec, 4, len);
        if arena_write(&mut self.poisoned_arena, i, &rec) {
            if i < HASH_CAP {
                self.poisoned_hashes[i] = name_hash(name);
                self.poisoned_ns[i] = idx_u16(ns);
            }
            self.poisoned_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn push_c_fn(&mut self, name: &[u8], result: (u64, u64), sig: (u64, u64)) -> Option<usize> {
        let i = self.c_count;
        let mut rec = [0u8; C_FN_BYTES];
        encode_c_fn(&mut self.pool, name, result, sig, &mut rec);
        if arena_write(&mut self.c_fn_arena, i, &rec) {
            self.c_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn c_fn_result(&self, name: &[u8]) -> Option<(u64, u64)> {
        let mut i = self.c_count;
        let mut rec = [0u8; C_FN_BYTES];
        let mut buf = [0u8; NAME];
        while i > 0 {
            i -= 1;
            if !arena_read(&self.c_fn_arena, i, &mut rec) {
                continue;
            }
            let (off, len, r, _) = decode_c_fn(&rec);
            if r.1 > r.0 && len as usize == name.len() && (len as usize) <= NAME {
                let n = pool_get(&self.pool, off, len, &mut buf);
                if n == name.len() && &buf[..n] == name {
                    return Some(r);
                }
            }
        }
        None
    }

    pub fn c_fn_sig(&self, name: &[u8]) -> Option<(u64, u64)> {
        let mut i = self.c_count;
        let mut rec = [0u8; C_FN_BYTES];
        let mut buf = [0u8; NAME];
        while i > 0 {
            i -= 1;
            if !arena_read(&self.c_fn_arena, i, &mut rec) {
                continue;
            }
            let (off, len, _, s) = decode_c_fn(&rec);
            if s.1 > s.0 && len as usize == name.len() && (len as usize) <= NAME {
                let n = pool_get(&self.pool, off, len, &mut buf);
                if n == name.len() && &buf[..n] == name {
                    return Some(s);
                }
            }
        }
        None
    }

    pub fn c_fn_exists(&self, name: &[u8]) -> bool {
        let mut i = self.c_count;
        let mut rec = [0u8; C_FN_BYTES];
        let mut buf = [0u8; NAME];
        while i > 0 {
            i -= 1;
            if !arena_read(&self.c_fn_arena, i, &mut rec) {
                continue;
            }
            let (off, len, _, _) = decode_c_fn(&rec);
            if len as usize == name.len() && (len as usize) <= NAME {
                let n = pool_get(&self.pool, off, len, &mut buf);
                if n == name.len() && &buf[..n] == name {
                    return true;
                }
            }
        }
        false
    }

    pub fn qualified_c_fn(&self, ns: usize, name: &[u8]) -> bool {
        if !self.c_fn_exists(name) {
            return false;
        }
        if ns == GLOBAL {
            return true;
        }
        let h = name_hash(name);
        let mut i = 0;
        while i < self.using_count {
            if i < 1024 {
                let k = self.using_kind[i];
                if k == 2 || (k == 1 && self.using_hashes[i] != h) {
                    i += 1;
                    continue;
                }
            }
            let u = self.using_at(i);
            if self.member_of(u.scope, ns)
                && u.depth == 0
                && u.kind == Use::Declaration
                && u.target == GLOBAL
                && u.name() == name
            {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn typedef_add(
        &mut self,
        name: &[u8],
        ty: &[u8],
        space: usize,
        short: usize,
        class: usize,
    ) -> Option<usize> {
        if self.pool.is_none() {
            self.pool = BytePool::new(65536);
        }
        if self.typedef_arena.is_none() {
            self.typedef_arena = Arena::new(TYPEDEF_BYTES, 64);
        }
        let i = self.typedef_count;
        let mut rec = [0u8; TYPEDEF_BYTES];
        encode_typedef(&mut self.pool, name, ty, space, short, class, &mut rec);
        if arena_write(&mut self.typedef_arena, i, &rec) {
            if i < HASH_CAP {
                self.typedef_full_hashes[i] = name_hash(name);
                if short <= name.len() {
                    self.typedef_hashes[i] = name_hash(&name[short..]);
                }
                self.typedef_type_hashes[i] = name_hash(ty);
                self.typedef_class_owner[i] = idx_u16(class);
                self.typedef_depth[i] = 0;
            }
            self.typedef_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn typedef_set_type(&mut self, i: usize, ty: &[u8]) -> bool {
        let mut rec = [0u8; TYPEDEF_BYTES];
        if !arena_read(&self.typedef_arena, i, &mut rec) {
            return false;
        }
        let (to, tl) = pool_put(&mut self.pool, ty);
        Field::put32(&mut rec, 8, to);
        Field::put32(&mut rec, 12, tl);
        if arena_write(&mut self.typedef_arena, i, &rec) {
            if i < HASH_CAP {
                self.typedef_type_hashes[i] = name_hash(ty);
            }
            true
        } else {
            false
        }
    }

    pub fn typedef_name(&self, i: usize, out: &mut [u8; NAME]) -> usize {
        let mut rec = [0u8; TYPEDEF_BYTES];
        if !arena_read(&self.typedef_arena, i, &mut rec) {
            return 0;
        }
        let (no, nl, _, _, _, _, _) = decode_typedef_meta(&rec);
        pool_get(&self.pool, no, nl, out)
    }

    pub fn typedef_in(&self, ns: usize, name: &[u8]) -> usize {
        let h = name_hash(name);
        let mut buf = [0u8; NAME];
        let mut i = self.typedef_count;
        while i > 0 {
            i -= 1;
            if i < HASH_CAP
                && (self.typedef_depth[i] == NO_U16
                    || self.typedef_class_owner[i] != NO_U16
                    || self.typedef_hashes[i] != h)
            {
                continue;
            }
            let (space, short, class) = self.typedef_meta(i);
            if class != NONE || !self.member_of(space, ns) {
                continue;
            }
            let len = self.typedef_name(i, &mut buf);
            if short <= len && &buf[short..len] == name {
                return i;
            }
        }
        NONE
    }

    pub fn typedef_by_full_name(&self, name: &[u8]) -> usize {
        let h = name_hash(name);
        let mut buf = [0u8; NAME];
        let mut i = self.typedef_count;
        while i > 0 {
            i -= 1;
            if i < HASH_CAP && (self.typedef_depth[i] == NO_U16 || self.typedef_full_hashes[i] != h)
            {
                continue;
            }
            let len = self.typedef_name(i, &mut buf);
            if len == name.len() && &buf[..len] == name {
                return i;
            }
        }
        NONE
    }

    pub fn local_typedef(&self, name: &[u8]) -> usize {
        let h = name_hash(name);
        let mut buf = [0u8; NAME];
        let mut i = self.typedef_count;
        while i > 0 {
            i -= 1;
            if i >= HASH_CAP {
                continue;
            }
            let d = self.typedef_depth[i];
            if d == 0
                || d == NO_U16
                || self.typedef_class_owner[i] != NO_U16
                || self.typedef_hashes[i] != h
            {
                continue;
            }
            let len = self.typedef_name(i, &mut buf);
            let (_, short, _) = self.typedef_meta(i);
            if short <= len && &buf[short..len] == name {
                return i;
            }
        }
        NONE
    }

    pub fn drop_typedefs(&mut self, depth: usize) {
        let cap = if self.typedef_count < HASH_CAP {
            self.typedef_count
        } else {
            HASH_CAP
        };
        let mut i = self.typedef_floor;
        while i < cap {
            let d = self.typedef_depth[i];
            if d != NO_U16 && self.typedef_class_owner[i] == NO_U16 && (d as usize) > depth {
                self.typedef_depth[i] = NO_U16;
            }
            i += 1;
        }
        while self.typedef_count > self.typedef_floor
            && self.typedef_count <= HASH_CAP
            && self.typedef_depth[self.typedef_count - 1] == NO_U16
        {
            self.typedef_count -= 1;
        }
    }

    pub fn typedef_type(&self, i: usize, out: &mut [u8; TYPE]) -> usize {
        let mut rec = [0u8; TYPEDEF_BYTES];
        if !arena_read(&self.typedef_arena, i, &mut rec) {
            return 0;
        }
        let (_, _, to, tl, _, _, _) = decode_typedef_meta(&rec);
        pool_get(&self.pool, to, tl, out)
    }

    pub fn typedef_meta(&self, i: usize) -> (usize, usize, usize) {
        let mut rec = [0u8; TYPEDEF_BYTES];
        if !arena_read(&self.typedef_arena, i, &mut rec) {
            return (GLOBAL, 0, NONE);
        }
        let (_, _, _, _, space, short, class) = decode_typedef_meta(&rec);
        (space, short, class)
    }

    pub fn guide_at(&self, i: usize) -> DeductionGuide {
        let mut rec = [0u8; GUIDE_BYTES];
        if arena_read(&self.guide_arena, i, &mut rec) {
            decode_guide(&rec)
        } else {
            DeductionGuide::new()
        }
    }

    pub fn push_guide(&mut self, g: &DeductionGuide) -> Option<usize> {
        let i = self.guide_count;
        let mut rec = [0u8; GUIDE_BYTES];
        encode_guide(g, &mut rec);
        if arena_write(&mut self.guide_arena, i, &rec) {
            self.guide_count += 1;
            Some(i)
        } else {
            None
        }
    }

    pub fn mark_member_used(&mut self, i: usize) {
        let mut m = self.member_at(i);
        m.used = true;
        self.set_member(i, &m);
    }

    pub fn mark_member_written(&mut self, i: usize) {
        let mut m = self.member_at(i);
        if !m.written && self.written_log_count < HASH_CAP {
            self.written_members[self.written_log_count] = i as u32;
            self.written_log_count += 1;
        }
        m.written = true;
        self.set_member(i, &m);
    }

    pub fn mark_member_deferred(&mut self, i: usize) {
        let mut m = self.member_at(i);
        m.deferred = true;
        self.set_member(i, &m);
    }

    pub fn set_instance_binding(&mut self, row: usize, slot: usize, b: usize) {
        let mut it = self.instance_at(row);
        it.bindings[slot] = b;
        self.set_instance(row, &it);
    }

    pub fn set_instance_done(&mut self, row: usize, done: bool) {
        let mut it = self.instance_at(row);
        it.done = done;
        self.set_instance(row, &it);
    }

    pub fn set_class_forward(&mut self, c: usize, forward: bool) {
        let mut cl = self.class_at(c);
        cl.forward = forward;
        self.set_class(c, &cl);
    }

    pub fn class(&self, name: &[u8]) -> usize {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.class_count {
            if i < HASH_CAP && self.class_lisp_hashes[i] != h {
                i += 1;
                continue;
            }
            let c = self.class_at(i);
            if c.lisp() == name {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn class_unqualified(&self, name: &[u8]) -> usize {
        let mut s = name;
        loop {
            if s.starts_with(b"(const ") && s.ends_with(b")") {
                s = &s[7..s.len() - 1];
            } else if s.starts_with(b"(volatile ") && s.ends_with(b")") {
                s = &s[10..s.len() - 1];
            } else {
                break;
            }
        }
        self.class(s)
    }

    pub fn class_named(&self, name: &[u8], depth: usize) -> usize {
        match self.type_named(name, depth) {
            Found::Class(c) => c,
            _ => NONE,
        }
    }

    pub fn class_here(&self, name: &[u8]) -> usize {
        let h = name_hash(name);
        let enc16 = idx_u16(self.class);
        let mut i = 0;
        while i < self.class_count {
            if i < HASH_CAP && (self.class_enclosing[i] != enc16 || self.class_hashes[i] != h) {
                i += 1;
                continue;
            }
            let c = self.class_at(i);
            if c.template == NONE && c.namespace == self.namespace && c.name() == name {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn class_template_in(&self, ns: usize, name: &[u8]) -> usize {
        self.type_template_in(ns, name, false)
    }

    pub fn member_class_template(&self, owner: usize, name: &[u8]) -> usize {
        let h = name_hash(name);
        let mut cur = owner;
        let mut guard = 0usize;
        while cur != NONE && guard < 32 {
            let mut base = cur;
            let mut bguard = 0usize;
            while base != NONE && bguard < 32 {
                let base16 = idx_u16(base);
                let mut i = 0;
                while i < self.template_count {
                    if i < HASH_CAP
                        && (self.template_hashes[i] != h || self.template_owner[i] != base16)
                    {
                        i += 1;
                        continue;
                    }
                    let t = self.template_at(i);
                    if t.class
                        && !t.alias
                        && t.primary == NONE
                        && t.owner == base
                        && t.name() == name
                    {
                        return i;
                    }
                    i += 1;
                }
                base = self.class_at(base).base;
                bguard += 1;
            }
            cur = if cur < HASH_CAP && self.class_enclosing[cur] != NO_U16 {
                self.class_enclosing[cur] as usize
            } else {
                NONE
            };
            guard += 1;
        }
        NONE
    }

    pub fn member_alias_template(&self, owner: usize, name: &[u8]) -> usize {
        let h = name_hash(name);
        let mut cur = owner;
        let mut guard = 0usize;
        while cur != NONE && guard < 32 {
            let mut base = cur;
            let mut bguard = 0usize;
            while base != NONE && bguard < 32 {
                let base16 = idx_u16(base);
                let mut i = 0;
                while i < self.template_count {
                    if i < HASH_CAP
                        && (self.template_hashes[i] != h || self.template_owner[i] != base16)
                    {
                        i += 1;
                        continue;
                    }
                    let t = self.template_at(i);
                    if t.class
                        && t.alias
                        && t.primary == NONE
                        && t.owner == base
                        && t.name() == name
                    {
                        return i;
                    }
                    i += 1;
                }
                base = self.class_at(base).base;
                bguard += 1;
            }
            cur = if cur < HASH_CAP && self.class_enclosing[cur] != NO_U16 {
                self.class_enclosing[cur] as usize
            } else {
                NONE
            };
            guard += 1;
        }
        NONE
    }

    pub fn enclosing_static_member(&self, owner: usize, name: &[u8]) -> usize {
        let mut cur = if owner < HASH_CAP && self.class_enclosing[owner] != NO_U16 {
            self.class_enclosing[owner] as usize
        } else {
            NONE
        };
        let mut guard = 0usize;
        while cur != NONE && guard < 16 {
            let (k, _) = self.member(cur, name);
            if k != NONE && self.member_at(k).static_ && self.member_at(k).template == NONE {
                return k;
            }
            cur = if cur < HASH_CAP && self.class_enclosing[cur] != NO_U16 {
                self.class_enclosing[cur] as usize
            } else {
                NONE
            };
            guard += 1;
        }
        NONE
    }

    pub fn static_member_template(&self, owner: usize, name: &[u8]) -> usize {
        let h = name_hash(name);
        let mut cur = owner;
        let mut guard = 0usize;
        while cur != NONE && guard < 32 {
            let mut base = cur;
            let mut bguard = 0usize;
            while base != NONE && bguard < 32 {
                let base16 = idx_u16(base);
                let mut i = self.template_count;
                while i > 0 {
                    i -= 1;
                    if i < HASH_CAP
                        && (self.template_hashes[i] != h || self.template_owner[i] != base16)
                    {
                        continue;
                    }
                    let t = self.template_at(i);
                    if !t.class
                        && !t.concept
                        && !t.variable
                        && t.member == NONE
                        && t.specialises == NONE
                        && t.expanded_from == NONE
                        && t.owner == base
                        && t.name() == name
                    {
                        return i;
                    }
                }
                base = self.class_at(base).base;
                bguard += 1;
            }
            cur = if cur < HASH_CAP && self.class_enclosing[cur] != NO_U16 {
                self.class_enclosing[cur] as usize
            } else {
                NONE
            };
            guard += 1;
        }
        NONE
    }

    pub fn class_has_fields(&self, c: usize) -> bool {
        let cls16 = idx_u16(c);
        let mut i = 0;
        while i < self.member_count {
            if i < HASH_CAP && self.member_class[i] != cls16 {
                i += 1;
                continue;
            }
            let m = self.member_at(i);
            if m.class == c && m.role == Role::Field {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn type_template_in(&self, ns: usize, name: &[u8], alias: bool) -> usize {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.template_count {
            if i < HASH_CAP && self.template_hashes[i] != h {
                i += 1;
                continue;
            }
            let t = self.template_at(i);
            if t.class
                && t.alias == alias
                && t.primary == NONE
                && t.owner == NONE
                && t.name() == name
                && self.member_of(t.namespace, ns)
            {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn class_template(&self, name: &[u8]) -> usize {
        self.type_template(name, false)
    }

    #[inline]
    pub fn ns_parent_of(&self, ns: usize) -> usize {
        if ns < 256 {
            self.ns_parent[ns]
        } else {
            self.namespace_at(ns).parent
        }
    }

    pub fn type_template(&self, name: &[u8], alias: bool) -> usize {
        if self.class != NONE {
            let mt = if alias {
                self.member_alias_template(self.class, name)
            } else {
                self.member_class_template(self.class, name)
            };
            if mt != NONE {
                return mt;
            }
        }
        let mut s = self.namespace;
        loop {
            let t = self.type_template_in(s, name, alias);
            if t != NONE {
                return t;
            }
            let s16 = idx_u16(s);
            let mut ui = self.using_count;
            while ui > 0 {
                ui -= 1;
                if ui < 1024 && self.using_scope[ui] != s16 {
                    continue;
                }
                let u = self.using_at(ui);
                if u.scope != s {
                    continue;
                }
                match u.kind {
                    Use::Declaration if u.name() == name => {
                        let ut = self.type_template_in(u.target, name, alias);
                        if ut != NONE {
                            return ut;
                        }
                    }
                    Use::Directive => {
                        let ut = self.type_template_in(u.target, name, alias);
                        if ut != NONE {
                            return ut;
                        }
                    }
                    _ => {}
                }
            }
            if s == GLOBAL {
                return NONE;
            }
            s = self.ns_parent_of(s);
        }
    }

    pub fn member(&self, c: usize, name: &[u8]) -> (usize, usize) {
        let h = name_hash(name);
        let mut class = c;
        let mut steps = 0;
        while class != NONE && steps < CLASSES {
            if self.is_left_out(true, class, name) {
                return (NONE, 0);
            }
            let cls16 = idx_u16(class);
            let mut i = 0;
            while i < self.member_count {
                if i < HASH_CAP && (self.member_class[i] != cls16 || self.member_hashes[i] != h) {
                    i += 1;
                    continue;
                }
                let m = self.member_at(i);
                if m.class == class
                    && m.name() == name
                    && (m.role == Role::Field || (m.role == Role::Method && m.instance == NONE))
                {
                    return (i, steps);
                }
                i += 1;
            }
            let cl = self.class_at(class);
            let mut b = 1;
            while b < cl.base_count {
                let sub = cl.bases[b];
                if sub != NONE {
                    let (found, sub_steps) = self.member(sub, name);
                    if found != NONE {
                        return (found, steps + 1 + sub_steps);
                    }
                }
                b += 1;
            }
            class = cl.base;
            steps += 1;
        }
        (NONE, 0)
    }

    pub fn member_prefer(&self, c: usize, name: &[u8], want_template: bool) -> (usize, usize) {
        let h = name_hash(name);
        let mut class = c;
        let mut steps = 0;
        while class != NONE && steps < CLASSES {
            if self.is_left_out(true, class, name) {
                return (NONE, 0);
            }
            let cls16 = idx_u16(class);
            let mut i = 0;
            while i < self.member_count {
                if i < HASH_CAP && (self.member_class[i] != cls16 || self.member_hashes[i] != h) {
                    i += 1;
                    continue;
                }
                let m = self.member_at(i);
                if m.class == class
                    && m.name() == name
                    && m.instance == NONE
                    && (m.role == Role::Field || m.role == Role::Method)
                    && (m.template != NONE) == want_template
                {
                    return (i, steps);
                }
                i += 1;
            }
            let cl = self.class_at(class);
            let mut b = 1;
            while b < cl.base_count {
                let sub = cl.bases[b];
                if sub != NONE {
                    let (found, sub_steps) = self.member_prefer(sub, name, want_template);
                    if found != NONE {
                        return (found, steps + 1 + sub_steps);
                    }
                }
                b += 1;
            }
            class = cl.base;
            steps += 1;
        }
        self.member(c, name)
    }

    pub fn overloads(&self, k: usize) -> Candidates {
        let mut found = Candidates::new();
        let m = self.member_at(k);
        let cls16 = idx_u16(m.class);
        let mut i = 0;
        while i < self.member_count {
            if i < HASH_CAP && self.member_class[i] != cls16 {
                i += 1;
                continue;
            }
            let o = self.member_at(i);
            if o.class == m.class
                && o.role == m.role
                && (o.role == Role::Constructor || o.name() == m.name())
                && o.instance == NONE
                && o.template == NONE
            {
                if found.count == CANDIDATES {
                    found.overflow = true;
                } else {
                    found.found[found.count] = i;
                    found.count += 1;
                }
            }
            i += 1;
        }
        found
    }

    pub fn overload_index(&self, k: usize) -> usize {
        let found = self.overloads(k);
        let mut i = 0;
        while i < found.count {
            if found.found[i] == k {
                return i;
            }
            i += 1;
        }
        0
    }

    pub fn special(&self, c: usize, role: Role) -> usize {
        let cls16 = idx_u16(c);
        let mut i = 0;
        while i < self.member_count {
            if i < HASH_CAP && self.member_class[i] != cls16 {
                i += 1;
                continue;
            }
            let m = self.member_at(i);
            if m.class == c && m.role == role {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn function(&self, name: &[u8]) -> usize {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.function_count {
            if i < HASH_CAP && self.function_hashes[i] != h {
                i += 1;
                continue;
            }
            let f = self.function_at(i);
            if f.name() == name {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn function_by_mangled(&self, mangled: &[u8]) -> usize {
        let mut i = 0;
        while i < self.function_count {
            let f = self.function_at(i);
            if f.mangled() == mangled {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn instance_by_mangled(&self, mangled: &[u8]) -> usize {
        let mut i = 0;
        while i < self.instance_count {
            let it = self.instance_at(i);
            if it.class == NONE && it.mangled() == mangled {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn member_of(&self, inner: usize, outer: usize) -> bool {
        let mut n = inner;
        loop {
            if n == outer {
                return true;
            }
            if n == GLOBAL {
                return false;
            }
            if n < 256 {
                if !self.ns_transparent[n] {
                    return false;
                }
                n = self.ns_parent[n];
            } else {
                let ns = self.namespace_at(n);
                if !(ns.inline_ || ns.anonymous) {
                    return false;
                }
                n = ns.parent;
            }
        }
    }

    pub fn visible_from(&self, ns: usize, here: usize) -> bool {
        let mut e = here;
        loop {
            if self.member_of(ns, e) {
                return true;
            }
            let e16 = idx_u16(e);
            let mut i = 0;
            while i < self.using_count {
                if i < 1024
                    && (self.using_kind[i] != 0
                        || (self.using_scope[i] != e16
                            && !self.member_of(self.using_scope[i] as usize, e)))
                {
                    i += 1;
                    continue;
                }
                let u = self.using_at(i);
                if u.kind == Use::Directive
                    && self.member_of(u.scope, e)
                    && self.member_of(ns, u.target)
                {
                    return true;
                }
                i += 1;
            }
            if e == GLOBAL {
                return false;
            }
            e = self.ns_parent_of(e);
        }
    }

    pub fn encloses(&self, outer: usize, inner: usize) -> bool {
        let mut n = inner;
        loop {
            if n == outer {
                return true;
            }
            if n == GLOBAL {
                return false;
            }
            n = self.ns_parent_of(n);
        }
    }

    pub fn namespace_in(&self, parent: usize, name: &[u8]) -> usize {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.namespace_count {
            if i < 256 && self.ns_hashes[i] != h {
                i += 1;
                continue;
            }
            let n = self.namespace_at(i);
            if !n.anonymous && n.name() == name && self.member_of(n.parent, parent) {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn namespace_named(&self, name: &[u8], depth: usize) -> usize {
        let h = name_hash(name);
        let mut s = self.namespace;
        loop {
            let n = self.namespace_in(s, name);
            if n != NONE {
                return n;
            }
            let s16 = idx_u16(s);
            let mut i = self.using_count;
            while i > 0 {
                i -= 1;
                if i < 1024
                    && (self.using_kind[i] != 2
                        || self.using_scope[i] != s16
                        || self.using_hashes[i] != h)
                {
                    continue;
                }
                let u = self.using_at(i);
                if u.kind == Use::Alias
                    && u.scope == s
                    && (u.depth <= depth || i < self.using_floor)
                    && u.name() == name
                {
                    return u.target;
                }
            }
            if s == GLOBAL {
                return NONE;
            }
            s = self.ns_parent_of(s);
        }
    }

    fn functions_in(&self, ns: usize, name: &[u8], into: &mut Candidates) {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.function_count {
            if i < HASH_CAP && self.function_hashes[i] != h {
                i += 1;
                continue;
            }
            let f = self.function_at(i);
            if f.name() == name && self.member_of(f.namespace, ns) {
                into.add(i);
            }
            i += 1;
        }
    }

    pub fn any_function(&self, name: &[u8]) -> bool {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.function_count {
            if i < HASH_CAP && self.function_hashes[i] != h {
                i += 1;
                continue;
            }
            if self.function_at(i).name() == name {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn qualified(&self, ns: usize, name: &[u8], into: &mut Candidates, steps: usize) {
        self.functions_in(ns, name, into);
        let h = name_hash(name);
        let mut i = 0;
        while i < self.using_count {
            if i < 1024 {
                let k = self.using_kind[i];
                if k == 2 || (k == 1 && self.using_hashes[i] != h) {
                    i += 1;
                    continue;
                }
            }
            let u = self.using_at(i);
            if self.member_of(u.scope, ns) && u.depth == 0 {
                if u.kind == Use::Declaration && u.name() == name {
                    self.functions_in(u.target, name, into);
                } else if u.kind == Use::Directive && steps > 0 && u.target != ns {
                    self.qualified(u.target, name, into, steps - 1);
                }
            }
            i += 1;
        }
    }

    pub fn lookup(&self, name: &[u8], depth: usize) -> Candidates {
        let mut found = Candidates::new();
        let h = name_hash(name);
        let mut s = self.namespace;
        loop {
            self.functions_in(s, name, &mut found);
            let s16 = idx_u16(s);
            let mut i = 0;
            while i < self.using_count {
                if i < 1024 {
                    let k = self.using_kind[i];
                    if (self.using_scope[i] != s16
                        && !self.member_of(self.using_scope[i] as usize, s))
                        || k == 2
                        || (k == 1 && self.using_hashes[i] != h)
                    {
                        i += 1;
                        continue;
                    }
                }
                let u = self.using_at(i);
                if self.member_of(u.scope, s)
                    && (u.depth == 0 || u.depth <= depth || i < self.using_floor)
                {
                    if u.kind == Use::Declaration && u.name() == name {
                        self.functions_in(u.target, name, &mut found);
                    } else if u.kind == Use::Directive {
                        self.qualified(u.target, name, &mut found, USING_STEPS);
                    }
                }
                i += 1;
            }
            if found.count > 0 || s == GLOBAL {
                return found;
            }
            s = self.ns_parent_of(s);
        }
    }

    pub fn associated(&self, name: &[u8], classes: &[usize], count: usize, into: &mut Candidates) {
        let mut i = 0;
        while i < count {
            let c = classes[i];
            if c != NONE {
                self.associated_class(name, c, into, 0);
            }
            i += 1;
        }
    }

    fn associated_class(&self, name: &[u8], c: usize, into: &mut Candidates, depth: usize) {
        if c == NONE || depth >= 16 {
            return;
        }
        let cl = self.class_at(c);
        self.functions_in(cl.namespace, name, into);
        if cl.base_count > 0 {
            let mut b = 0;
            while b < cl.base_count {
                self.associated_class(name, cl.bases[b], into, depth + 1);
                b += 1;
            }
        } else if cl.base != NONE {
            self.associated_class(name, cl.base, into, depth + 1);
        }
    }

    pub fn type_named(&self, name: &[u8], depth: usize) -> Found {
        let mut cur = if self.class != NONE {
            self.class
        } else if self.qualified.found {
            self.qualified.class
        } else {
            NONE
        };
        let mut steps = 0usize;
        while cur != NONE && steps < 8 {
            if self.class_at(cur).name() == name {
                return Found::Class(cur);
            }
            if self.class == NONE && self.qualified.found {
                let td = self.member_typedef_of(cur, name);
                if td != NONE {
                    return Found::Typedef(td);
                }
            }
            let nested = self.nested_class_visible(cur, name);
            if nested != NONE {
                return Found::Class(nested);
            }
            if self.nested_tag_count > 0 {
                let mut bc = cur;
                let mut bsteps = 0usize;
                while bc != NONE && bsteps < 8 {
                    let mut ni = 0;
                    while ni < self.nested_tag_count {
                        let ti = self.nested_tags[ni] as usize;
                        if self.tag_classes[ti] == bc {
                            let (t, _, n) = self.tags[ti];
                            if &t[..n] == name {
                                return Found::Tag(ti);
                            }
                        }
                        ni += 1;
                    }
                    bc = self.class_at(bc).base;
                    bsteps += 1;
                }
            }
            cur = self.enclosing_of(cur);
            steps += 1;
        }
        let mut s = self.namespace;
        loop {
            if self.is_left_out(false, s, name) {
                return Found::Nothing;
            }
            let f = self.type_in(s, name, depth, USING_STEPS);
            if f != Found::Nothing || s == GLOBAL {
                return f;
            }
            s = self.ns_parent_of(s);
        }
    }

    pub fn is_left_out(&self, class: bool, owner: usize, name: &[u8]) -> bool {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.left_out_count {
            if i < HASH_CAP && self.left_out_hashes[i] != h {
                i += 1;
                continue;
            }
            let l = self.left_out_at(i);
            if l.class == class && l.owner == owner && &l.name[..l.length] == name {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn is_left_out_in(&self, ns: usize, name: &[u8]) -> bool {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.left_out_count {
            if i < HASH_CAP && self.left_out_hashes[i] != h {
                i += 1;
                continue;
            }
            let l = self.left_out_at(i);
            if !l.class && self.member_of(l.owner, ns) && &l.name[..l.length] == name {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn is_left_out_any(&self, name: &[u8]) -> bool {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.left_out_count {
            if i < HASH_CAP && self.left_out_hashes[i] != h {
                i += 1;
                continue;
            }
            let l = self.left_out_at(i);
            if !l.class && &l.name[..l.length] == name {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn member_left_out(&self, c: usize, name: &[u8]) -> bool {
        let mut k = c;
        let mut steps = 0;
        while k != NONE && steps < CLASSES {
            if self.is_left_out(true, k, name) {
                return true;
            }
            let cl = self.class_at(k);
            let mut b = 1;
            while b < cl.base_count {
                if cl.bases[b] != NONE && self.member_left_out(cl.bases[b], name) {
                    return true;
                }
                b += 1;
            }
            k = cl.base;
            steps += 1;
        }
        false
    }

    pub fn note_asm_label(&mut self, n: u32) {
        if n == crate::lex::token::NO_NAME
            || self.asm_labelled(n)
            || self.asm_name_count == ASM_NAMES
        {
            return;
        }
        self.asm_names[self.asm_name_count] = n;
        self.asm_name_count += 1;
    }

    pub fn asm_labelled(&self, n: u32) -> bool {
        n != crate::lex::token::NO_NAME && self.asm_names[..self.asm_name_count].contains(&n)
    }

    pub fn class_constant(&self, c: usize, name: &[u8]) -> usize {
        let mut k = c;
        let mut steps = 0;
        while k != NONE && steps < CLASSES {
            if self.is_left_out(true, k, name) {
                return NONE;
            }
            let h = name_hash(name);
            let mut i = self.class_enumerator_count;
            while i > 0 {
                i -= 1;
                if i < HASH_CAP && self.class_enum_hashes[i] != h {
                    continue;
                }
                let e = self.class_enum_at(i);
                if e.class == k && &e.name[..e.length] == name {
                    return i;
                }
            }
            let cl = self.class_at(k);
            let mut b = 1;
            while b < cl.base_count {
                if cl.bases[b] != NONE {
                    let found = self.class_constant(cl.bases[b], name);
                    if found != NONE {
                        return found;
                    }
                }
                b += 1;
            }
            k = cl.base;
            steps += 1;
        }
        NONE
    }

    pub fn member_typedef_visible(&self, c: usize, name: &[u8]) -> usize {
        let mut cur = c;
        let mut steps = 0;
        while cur != NONE && steps < 16 {
            let td = self.member_typedef_of(cur, name);
            if td != NONE {
                return td;
            }
            cur = if cur < HASH_CAP && self.class_enclosing[cur] != NO_U16 {
                self.class_enclosing[cur] as usize
            } else {
                NONE
            };
            steps += 1;
        }
        NONE
    }

    pub fn member_typedef_of(&self, c: usize, name: &[u8]) -> usize {
        let mut k = c;
        let mut steps = 0;
        let mut buf = [0u8; NAME];
        while k != NONE && steps < CLASSES {
            if self.is_left_out(true, k, name) {
                return NONE;
            }
            let h = name_hash(name);
            let k16 = idx_u16(k);
            let mut i = 0;
            while i < self.typedef_count {
                if i < HASH_CAP
                    && (self.typedef_class_owner[i] != k16 || self.typedef_hashes[i] != h)
                {
                    i += 1;
                    continue;
                }
                let (_, short, cls) = self.typedef_meta(i);
                if cls == k {
                    let len = self.typedef_name(i, &mut buf);
                    if short <= len && &buf[short..len] == name {
                        return i;
                    }
                }
                i += 1;
            }
            let cl = self.class_at(k);
            let mut b = 1;
            while b < cl.base_count {
                if cl.bases[b] != NONE {
                    let found = self.member_typedef_of(cl.bases[b], name);
                    if found != NONE {
                        return found;
                    }
                }
                b += 1;
            }
            k = cl.base;
            steps += 1;
        }
        NONE
    }

    pub fn type_in(&self, ns: usize, name: &[u8], depth: usize, steps: usize) -> Found {
        self.type_through(ns, name, depth, steps, USING_STEPS)
    }

    fn type_through(
        &self,
        ns: usize,
        name: &[u8],
        depth: usize,
        steps: usize,
        hops: usize,
    ) -> Found {
        let h = name_hash(name);
        let mut i = self.class_count;
        while i > 0 {
            i -= 1;
            if i < HASH_CAP && (self.class_enclosing[i] != NO_U16 || self.class_hashes[i] != h) {
                continue;
            }
            let c = self.class_at(i);
            if c.template == NONE && c.name() == name && self.member_of(c.namespace, ns) {
                return Found::Class(i);
            }
        }
        let mut buf = [0u8; NAME];
        i = self.typedef_count;
        while i > 0 {
            i -= 1;
            if i < HASH_CAP
                && (self.typedef_depth[i] == NO_U16
                    || self.typedef_class_owner[i] != NO_U16
                    || self.typedef_hashes[i] != h)
            {
                continue;
            }
            let (space, short, cls) = self.typedef_meta(i);
            if cls == NONE && self.member_of(space, ns) {
                let len = self.typedef_name(i, &mut buf);
                if short <= len && &buf[short..len] == name {
                    return Found::Typedef(i);
                }
            }
        }
        i = 0;
        while i < self.tag_count {
            let (t, _, n) = self.tags[i];
            if self.tag_classes[i] == NONE
                && &t[..n] == name
                && self.member_of(self.tag_spaces[i], ns)
            {
                return Found::Tag(i);
            }
            i += 1;
        }
        let ns16 = idx_u16(ns);
        i = 0;
        while i < self.using_count {
            if i < 1024 {
                let k = self.using_kind[i];
                if (self.using_scope[i] != ns16
                    && !self.member_of(self.using_scope[i] as usize, ns))
                    || k == 2
                    || (k == 1 && self.using_hashes[i] != h)
                {
                    i += 1;
                    continue;
                }
            }
            let u = self.using_at(i);
            if self.member_of(u.scope, ns) && (u.depth <= depth || i < self.using_floor) {
                let f =
                    if u.kind == Use::Declaration && u.name() == name && u.target != ns && hops > 0
                    {
                        self.type_through(u.target, name, depth, 0, hops - 1)
                    } else if u.kind == Use::Directive && steps > 0 && u.target != ns {
                        self.type_through(u.target, name, depth, steps - 1, hops)
                    } else {
                        Found::Nothing
                    };
                if f != Found::Nothing {
                    return f;
                }
            }
            i += 1;
        }
        Found::Nothing
    }

    pub fn global_named(&self, name: &[u8], depth: usize) -> usize {
        let mut s = self.namespace;
        loop {
            if self.is_left_out(false, s, name) {
                return NONE;
            }
            let n = self.global_in(s, name, depth, USING_STEPS);
            if n != NONE || s == GLOBAL {
                return n;
            }
            s = self.ns_parent_of(s);
        }
    }

    pub fn global_in(&self, ns: usize, name: &[u8], depth: usize, steps: usize) -> usize {
        self.global_through(ns, name, depth, steps, USING_STEPS)
    }

    fn global_through(
        &self,
        ns: usize,
        name: &[u8],
        depth: usize,
        steps: usize,
        hops: usize,
    ) -> usize {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.global_count {
            if i < HASH_CAP && self.global_hashes[i] != h {
                i += 1;
                continue;
            }
            let g = self.global_at(i);
            if g.name() == name && self.member_of(g.namespace, ns) {
                return g.namespace;
            }
            i += 1;
        }
        let ns16 = idx_u16(ns);
        i = 0;
        while i < self.using_count {
            if i < 1024 {
                let k = self.using_kind[i];
                if (self.using_scope[i] != ns16
                    && !self.member_of(self.using_scope[i] as usize, ns))
                    || k == 2
                    || (k == 1 && self.using_hashes[i] != h)
                {
                    i += 1;
                    continue;
                }
            }
            let u = self.using_at(i);
            if self.member_of(u.scope, ns) && (u.depth <= depth || i < self.using_floor) {
                let n =
                    if u.kind == Use::Declaration && u.name() == name && u.target != ns && hops > 0
                    {
                        self.global_through(u.target, name, depth, 0, hops - 1)
                    } else if u.kind == Use::Directive && steps > 0 && u.target != ns {
                        self.global_through(u.target, name, depth, steps - 1, hops)
                    } else {
                        NONE
                    };
                if n != NONE {
                    return n;
                }
            }
            i += 1;
        }
        NONE
    }

    pub fn enumerator(&self, ns: usize, name: &[u8]) -> bool {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.global_count {
            if i < HASH_CAP && self.global_hashes[i] != h {
                i += 1;
                continue;
            }
            let g = self.global_at(i);
            if g.namespace == ns && g.name() == name {
                return g.enumerator;
            }
            i += 1;
        }
        false
    }

    pub fn drop_usings(&mut self, depth: usize) {
        while self.using_count > self.using_floor
            && self.using_at(self.using_count - 1).depth > depth
        {
            self.using_count -= 1;
        }
    }

    pub fn template_in(&self, ns: usize, name: &[u8]) -> usize {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.template_count {
            if i < HASH_CAP && self.template_hashes[i] != h {
                i += 1;
                continue;
            }
            let t = self.template_at(i);
            if !t.class
                && !t.concept
                && !t.variable
                && t.member_of == NONE
                && t.owner == NONE
                && t.specialises == NONE
                && t.expanded_from == NONE
                && t.name() == name
                && self.member_of(t.namespace, ns)
            {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn template_in_scope(&self, name: &[u8]) -> usize {
        let mut s = self.namespace;
        loop {
            let t = self.template_in(s, name);
            if t != NONE {
                return t;
            }
            if s == GLOBAL {
                return NONE;
            }
            s = self.ns_parent_of(s);
        }
    }

    pub fn template(&self, name: &[u8]) -> usize {
        let t = self.template_in_scope(name);
        if t != NONE {
            return t;
        }
        let h = name_hash(name);
        let mut i = 0;
        while i < self.template_count {
            if i < HASH_CAP && self.template_hashes[i] != h {
                i += 1;
                continue;
            }
            let t = self.template_at(i);
            if !t.class
                && !t.concept
                && !t.variable
                && t.member_of == NONE
                && t.owner == NONE
                && t.specialises == NONE
                && t.expanded_from == NONE
                && t.name() == name
            {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn any_type_template_named(&self, name: &[u8], alias: bool) -> usize {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.template_count {
            if i < HASH_CAP && self.template_hashes[i] != h {
                i += 1;
                continue;
            }
            let t = self.template_at(i);
            if t.class
                && t.alias == alias
                && t.primary == NONE
                && t.owner == NONE
                && t.name() == name
            {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn any_member_template_named(&self, name: &[u8]) -> bool {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.template_count {
            if i < HASH_CAP && self.template_hashes[i] != h {
                i += 1;
                continue;
            }
            let t = self.template_at(i);
            if t.owner != NONE && t.name() == name {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn any_template_named(&self, name: &[u8]) -> bool {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.template_count {
            if i < HASH_CAP && self.template_hashes[i] != h {
                i += 1;
                continue;
            }
            if self.template_at(i).name() == name {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn variable_template(&self, name: &[u8]) -> usize {
        if self.class != NONE {
            let own = self.class_variable_template(self.class, name);
            if own != NONE {
                return own;
            }
        }
        let h = name_hash(name);
        let mut i = 0;
        while i < self.template_count {
            if i < HASH_CAP && self.template_hashes[i] != h {
                i += 1;
                continue;
            }
            let t = self.template_at(i);
            if t.variable && t.primary == NONE && t.name() == name {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn class_variable_template(&self, owner: usize, name: &[u8]) -> usize {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.template_count {
            if i < HASH_CAP && self.template_hashes[i] != h {
                i += 1;
                continue;
            }
            let t = self.template_at(i);
            if t.variable && t.owner == owner && t.primary == NONE && t.name() == name {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn concept(&self, name: &[u8]) -> usize {
        let h = name_hash(name);
        let mut i = 0;
        while i < self.template_count {
            if i < HASH_CAP && self.template_hashes[i] != h {
                i += 1;
                continue;
            }
            let t = self.template_at(i);
            if t.concept && t.name() == name {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn variable(&self, name: u32, depth: usize) -> usize {
        let mut i = self.variable_count;
        while i > self.variable_floor {
            i -= 1;
            let v = self.variables[i];
            if v.local_fn == NONE
                && v.name == name
                && v.depth <= depth
                && (v.depth > 0
                    || v.namespace == GLOBAL
                    || self.member_of(v.namespace, self.namespace))
            {
                return i;
            }
        }
        let mut g = self.variable_floor;
        while g > 0 {
            g -= 1;
            let v = self.variables[g];
            if v.local_fn == NONE
                && v.depth == 0
                && v.name == name
                && (v.namespace == GLOBAL || self.member_of(v.namespace, self.namespace))
            {
                return g;
            }
        }
        NONE
    }

    pub fn local_fn(&self, name: u32, depth: usize) -> Candidates {
        let mut out = Candidates::new();
        if depth == 0 {
            return out;
        }
        let mut found_depth = 0usize;
        let mut i = self.variable_count;
        while i > self.variable_floor {
            i -= 1;
            let v = self.variables[i];
            if v.local_fn != NONE && v.name == name && v.depth > 0 && v.depth <= depth {
                if found_depth == 0 {
                    found_depth = v.depth;
                }
                if v.depth == found_depth {
                    out.add(v.local_fn);
                }
            }
        }
        out
    }

    pub fn bound(&self, word: &[u8]) -> usize {
        if word.len() <= BOUND.len() || &word[..BOUND.len()] != BOUND {
            return NONE;
        }
        let mut v = 0usize;
        let mut i = BOUND.len();
        while i < word.len() {
            let d = word[i];
            if !d.is_ascii_digit() || v > 1_000_000 {
                return NONE;
            }
            v = v * 10 + (d - b'0') as usize;
            i += 1;
        }
        if v < self.binding_count { v } else { NONE }
    }

    pub fn bound_class(&self, b: usize) -> usize {
        if b == NONE {
            return NONE;
        }
        let bind = self.binding_at(b);
        let c = self.class(bind.lisp());
        if c != NONE {
            return c;
        }
        let mut cur = [0u8; TYPE];
        let mut len = bind.lisp().len().min(TYPE);
        cur[..len].copy_from_slice(&bind.lisp()[..len]);
        let mut depth = 0usize;
        while depth < 16 {
            let td = self.typedef_by_full_name(&cur[..len]);
            if td == NONE {
                break;
            }
            let mut next = [0u8; TYPE];
            let n = self.typedef_type(td, &mut next);
            if n == 0 {
                break;
            }
            let c2 = self.class(&next[..n]);
            if c2 != NONE {
                return c2;
            }
            cur[..n].copy_from_slice(&next[..n]);
            len = n;
            depth += 1;
        }
        NONE
    }

    pub fn specialisation(&self, t: usize, from: usize) -> usize {
        let t16 = idx_u16(t);
        let mut i = from;
        while i < self.template_count {
            if i < HASH_CAP && self.template_primary[i] != t16 {
                i += 1;
                continue;
            }
            if self.template_at(i).primary == t {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn outside(&self, t: usize, name: &[u8], overload: usize) -> usize {
        let t16 = idx_u16(t);
        let h = name_hash(name);
        let mut i = 0;
        while i < self.template_count {
            if i < HASH_CAP && (self.template_member_of[i] != t16 || self.template_hashes[i] != h) {
                i += 1;
                continue;
            }
            let tp = self.template_at(i);
            if tp.member_of == t && tp.name() == name && tp.overload == overload {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub fn instance_of(&self, c: usize) -> usize {
        let c16 = idx_u16(c);
        let mut i = self.instance_count;
        while i > 0 {
            i -= 1;
            if i < HASH_CAP && self.instance_class[i] != c16 {
                continue;
            }
            if self.instance_at(i).class == c {
                return i;
            }
        }
        NONE
    }

    pub fn typedefs(&self) -> super::mangle::Typedefs<'_> {
        super::mangle::Typedefs { cpp: self }
    }

    pub fn text(&mut self) -> Result<&mut Buffer, Error> {
        match &mut self.text {
            Some(b) => Ok(b),
            None => Err(closed()),
        }
    }

    pub fn tokens(&mut self) -> Result<&mut Buffer, Error> {
        match &mut self.tokens {
            Some(b) => Ok(b),
            None => Err(closed()),
        }
    }
}

fn closed() -> Error {
    Error::new(b"R010", &[b"the C++ tables are not open"])
}

pub fn keep(to: &mut [u8], length: &mut usize, bytes: &[u8]) -> bool {
    if bytes.len() > to.len() {
        return false;
    }
    to[..bytes.len()].copy_from_slice(bytes);
    *length = bytes.len();
    true
}
