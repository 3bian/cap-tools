// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;
use cap_common::window::arena::{Arena, BytePool};

use crate::lex::kind::Kind;
use crate::lex::token::Token;

use super::state::{
    BASES, Binding, Class, ClassEnumerator, Function, Global, Instance, LeftOut, Member, NAME,
    NONE, Namespace, PARAMETERS, PARAMS, Range, Reach, Role, TYPE, Template, Use, Using,
};

pub const BINDING_BYTES: usize = 12;
pub const CLASS_BYTES: usize = 192;
pub const CLASS_ENUM_BYTES: usize = 84;
pub const C_FN_BYTES: usize = 40;
pub const FUNCTION_BYTES: usize = 160;
pub const GLOBAL_BYTES: usize = 16;
pub const GUIDE_BYTES: usize = 48;
pub const INSTANCE_BYTES: usize = 88 + PARAMETERS * 4 + 16;
pub const LEFT_OUT_BYTES: usize = 16;
pub const MEMBER_BYTES: usize = 200;
pub const NS_BYTES: usize = 16;
pub const SPAN_BYTES: usize = 8;
pub const TEMPLATE_BYTES: usize = 224 + PARAMETERS * 60;
pub const TOKEN_BYTES: usize = 48;
pub const TYPEDEF_BYTES: usize = 32;
pub const USING_BYTES: usize = 24;

#[derive(Clone, Copy)]
pub(crate) struct DeductionGuide {
    pub template: usize,
    pub namespace: usize,
    pub params: Range,
    pub target: Range,
    pub param_count: usize,
    pub explicit_: bool,
}

impl DeductionGuide {
    pub fn new() -> DeductionGuide {
        DeductionGuide {
            template: NONE,
            namespace: NONE,
            params: Range::new(),
            target: Range::new(),
            param_count: 0,
            explicit_: false,
        }
    }
}

pub(crate) fn arena_read(arena: &Option<Arena>, index: usize, out: &mut [u8]) -> bool {
    let a = match arena {
        Some(a) => a,
        None => return false,
    };
    a.get(index, out)
}

pub(crate) fn arena_write(arena: &mut Option<Arena>, index: usize, record: &[u8]) -> bool {
    let a = match arena {
        Some(a) => a,
        None => return false,
    };
    if index < a.length() {
        a.set(index, record)
    } else if index == a.length() {
        a.push(record).is_some()
    } else {
        false
    }
}

pub(crate) fn decode_binding(pool: &Option<BytePool>, rec: &[u8; BINDING_BYTES]) -> Binding {
    let mut b = Binding {
        name: Field::get32(rec, 0),
        lisp: [0; TYPE],
        length: 0,
    };
    b.length = pool_get(
        pool,
        Field::get32(rec, 4),
        Field::get32(rec, 8),
        &mut b.lisp,
    );
    b
}

pub(crate) fn decode_c_fn(rec: &[u8; C_FN_BYTES]) -> (u32, u32, (u64, u64), (u64, u64)) {
    (
        Field::get32(rec, 0),
        Field::get32(rec, 4),
        (Field::get64(rec, 8), Field::get64(rec, 16)),
        (Field::get64(rec, 24), Field::get64(rec, 32)),
    )
}

pub(crate) fn decode_class(pool: &Option<BytePool>, rec: &[u8; CLASS_BYTES]) -> Class {
    let mut c = Class::new();
    c.length = pool_get(
        pool,
        Field::get32(rec, 0),
        Field::get32(rec, 4),
        &mut c.name,
    );
    c.lisp_length = pool_get(
        pool,
        Field::get32(rec, 8),
        Field::get32(rec, 12),
        &mut c.lisp,
    );
    c.args_length = pool_get(
        pool,
        Field::get32(rec, 16),
        Field::get32(rec, 20),
        &mut c.args,
    );
    c.base = get_u32_idx(rec, 24);
    c.outer = get_u32_idx(rec, 28);
    c.constructor = get_u32_idx(rec, 32);
    c.slots = Field::get32(rec, 36);
    c.namespace = get_u32_idx(rec, 40);
    c.template = get_u32_idx(rec, 44);
    let flags = Field::get32(rec, 48);
    c.vptr = flags & (1 << 0) != 0;
    c.polymorphic = flags & (1 << 1) != 0;
    c.destructor = flags & (1 << 2) != 0;
    c.user_destructor = flags & (1 << 3) != 0;
    c.copyable = flags & (1 << 4) != 0;
    c.lambda = flags & (1 << 5) != 0;
    c.self_copy = flags & (1 << 6) != 0;
    c.construct = flags & (1 << 7) != 0;
    c.complete = flags & (1 << 8) != 0;
    c.forward = flags & (1 << 9) != 0;
    c.final_ = flags & (1 << 10) != 0;
    c.union = flags & (1 << 11) != 0;
    c.rtti = flags & (1 << 12) != 0;
    c.unnamed = flags & (1 << 13) != 0;
    c.local = flags & (1 << 14) != 0;
    c.packed = flags & (1 << 15) != 0;
    c.base_count = Field::get32(rec, 52) as usize;
    c.virtual_bases = Field::get32(rec, 56) as u16;
    c.align = Field::get32(rec, 60);
    c.friends = (Field::get64(rec, 64), Field::get64(rec, 72));
    let mut i = 0;
    while i < BASES {
        c.bases[i] = get_u32_idx(rec, 80 + i * 4);
        i += 1;
    }
    let after_bases = 80 + BASES * 4;
    c.using_target_count = rec[after_bases];
    let mut ui = 0;
    while ui < 4 {
        c.using_targets[ui] = Field::get32(rec, after_bases + 4 + ui * 4) as u16;
        ui += 1;
    }
    c
}

pub(crate) fn decode_class_enum(pool: &Option<BytePool>, rec: &[u8; CLASS_ENUM_BYTES]) -> ClassEnumerator {
    let mut e = ClassEnumerator {
        class: get_u32_idx(rec, 0),
        name: [0; NAME],
        length: 0,
        value: 0,
        known: Field::get32(rec, 12) != 0,
        symbol: (Field::get64(rec, 32), Field::get64(rec, 40)),
        ty: (Field::get64(rec, 48), Field::get64(rec, 56)),
        init_tokens: Range {
            start: Field::get64(rec, 64),
            end: Field::get64(rec, 72),
        },
        elem_class: get_u32_idx(rec, 80),
    };
    e.length = pool_get(
        pool,
        Field::get32(rec, 4),
        Field::get32(rec, 8),
        &mut e.name,
    );
    let lo = Field::get64(rec, 16) as u128;
    let hi = Field::get64(rec, 24) as u128;
    e.value = (lo | (hi << 64)) as i128;
    e
}

pub(crate) fn decode_function(pool: &Option<BytePool>, rec: &[u8; FUNCTION_BYTES]) -> Function {
    let mut f = Function::new();
    f.length = pool_get(
        pool,
        Field::get32(rec, 0),
        Field::get32(rec, 4),
        &mut f.name,
    );
    f.mangled_length = pool_get(
        pool,
        Field::get32(rec, 8),
        Field::get32(rec, 12),
        &mut f.mangled,
    );
    f.references = Field::get32(rec, 16);
    f.reads = Field::get32(rec, 20);
    f.namespace = get_u32_idx(rec, 24);
    f.count = Field::get32(rec, 28) as usize;
    let flags = Field::get32(rec, 32);
    f.variadic = flags & 1 != 0;
    f.noexcept_ = flags & 2 != 0;
    f.coroutine = flags & 4 != 0;
    f.exported = flags & 8 != 0;
    f.result = (Field::get64(rec, 40), Field::get64(rec, 48));
    f.defaults = (Field::get64(rec, 56), Field::get64(rec, 64));
    f.signature = (Field::get64(rec, 72), Field::get64(rec, 80));
    let mut i = 0;
    while i < PARAMS {
        f.classes[i] = Field::get32(rec, 88 + i * 4);
        i += 1;
    }
    f
}

pub(crate) fn decode_global(pool: &Option<BytePool>, rec: &[u8; GLOBAL_BYTES]) -> Global {
    let mut g = Global {
        name: [0; NAME],
        length: 0,
        namespace: get_u32_idx(rec, 8),
        enumerator: Field::get32(rec, 12) != 0,
    };
    g.length = pool_get(
        pool,
        Field::get32(rec, 0),
        Field::get32(rec, 4),
        &mut g.name,
    );
    g
}

pub(crate) fn decode_guide(rec: &[u8; GUIDE_BYTES]) -> DeductionGuide {
    DeductionGuide {
        template: get_u32_idx(rec, 0),
        namespace: get_u32_idx(rec, 4),
        params: Range {
            start: Field::get64(rec, 8),
            end: Field::get64(rec, 16),
        },
        target: Range {
            start: Field::get64(rec, 24),
            end: Field::get64(rec, 32),
        },
        param_count: Field::get32(rec, 40) as usize,
        explicit_: Field::get32(rec, 44) != 0,
    }
}

pub(crate) fn decode_instance(pool: &Option<BytePool>, rec: &[u8; INSTANCE_BYTES]) -> Instance {
    let tok = decode_token(rec, 40);
    let mut inst = Instance::new(get_u32_idx(rec, 0), tok);
    inst.mangled_length = pool_get(
        pool,
        Field::get32(rec, 4),
        Field::get32(rec, 8),
        &mut inst.mangled,
    );
    inst.done = Field::get32(rec, 12) != 0;
    inst.class = get_u32_idx(rec, 16);
    inst.result = (Field::get64(rec, 24), Field::get64(rec, 32));
    let mut i = 0;
    while i < PARAMETERS {
        inst.bindings[i] = get_u32_idx(rec, 88 + i * 4);
        i += 1;
    }
    inst.signature = (
        Field::get64(rec, 88 + PARAMETERS * 4),
        Field::get64(rec, 88 + PARAMETERS * 4 + 8),
    );
    inst
}

pub(crate) fn decode_left_out(pool: &Option<BytePool>, rec: &[u8; LEFT_OUT_BYTES]) -> LeftOut {
    let mut l = LeftOut::NEW;
    l.class = Field::get32(rec, 0) != 0;
    l.owner = get_u32_idx(rec, 4);
    l.length = pool_get(
        pool,
        Field::get32(rec, 8),
        Field::get32(rec, 12),
        &mut l.name,
    );
    l
}

pub(crate) fn decode_member(pool: &Option<BytePool>, rec: &[u8; MEMBER_BYTES]) -> Member {
    let mut m = Member::new();
    m.class = get_u32_idx(rec, 0);
    m.length = pool_get(
        pool,
        Field::get32(rec, 4),
        Field::get32(rec, 8),
        &mut m.name,
    );
    m.mangled_length = pool_get(
        pool,
        Field::get32(rec, 12),
        Field::get32(rec, 16),
        &mut m.mangled,
    );
    let flags = Field::get32(rec, 20);
    m.role = u8_to_role((flags & 0xf) as u8);
    m.field_reach = u8_to_reach(((flags >> 4) & 0xf) as u8);
    m.virtual_ = flags & (1 << 8) != 0;
    m.pure = flags & (1 << 9) != 0;
    m.final_ = flags & (1 << 10) != 0;
    m.constant = flags & (1 << 11) != 0;
    m.volatile_ = flags & (1 << 12) != 0;
    m.deferred = flags & (1 << 13) != 0;
    m.used = flags & (1 << 14) != 0;
    m.written = flags & (1 << 15) != 0;
    m.static_ = flags & (1 << 16) != 0;
    m.mutable_ = flags & (1 << 17) != 0;
    m.no_unique_address = flags & (1 << 18) != 0;
    m.explicit_this = flags & (1 << 19) != 0;
    m.noexcept_ = flags & (1 << 20) != 0;
    m.override_ = flags & (1 << 21) != 0;
    m.explicit_ = flags & (1 << 22) != 0;
    m.defaulted = flags & (1 << 23) != 0;
    m.ref_qual = ((flags >> 24) & 3) as u8;
    m.deleted = flags & (1 << 26) != 0;
    m.constexpr_ = flags & (1 << 27) != 0;
    m.always_inline = flags & (1 << 28) != 0;
    m.slot = Field::get32(rec, 24);
    m.field_class = get_u32_idx(rec, 28);
    m.references = Field::get32(rec, 32);
    m.reads = Field::get32(rec, 36);
    m.template = get_u32_idx(rec, 40);
    m.instance = get_u32_idx(rec, 44);
    m.capture = Field::get32(rec, 48) as u8;
    m.inherited = get_u32_idx(rec, 52);
    m.signature = (Field::get64(rec, 56), Field::get64(rec, 64));
    m.body = (Field::get64(rec, 72), Field::get64(rec, 80));
    m.token = decode_token(rec, 88);
    let mut i = 0;
    while i < PARAMS {
        m.classes[i] = Field::get32(rec, 136 + i * 4);
        i += 1;
    }
    m
}

pub(crate) fn decode_namespace(pool: &Option<BytePool>, rec: &[u8; NS_BYTES]) -> Namespace {
    let f = Field::get32(rec, 12);
    let mut n = Namespace {
        name: [0; NAME],
        length: 0,
        parent: get_u32_idx(rec, 8),
        inline_: f & 1 != 0,
        anonymous: f & 2 != 0,
    };
    n.length = pool_get(
        pool,
        Field::get32(rec, 0),
        Field::get32(rec, 4),
        &mut n.name,
    );
    n
}

pub(crate) fn decode_template(pool: &Option<BytePool>, rec: &[u8; TEMPLATE_BYTES]) -> Template {
    let tok = decode_token(rec, 176);
    let mut tp = Template::new(tok, get_u32_idx(rec, 20));
    tp.length = pool_get(
        pool,
        Field::get32(rec, 0),
        Field::get32(rec, 4),
        &mut tp.name,
    );
    tp.pattern_length = pool_get(
        pool,
        Field::get32(rec, 8),
        Field::get32(rec, 12),
        &mut tp.pattern,
    );
    tp.count = Field::get32(rec, 16) as usize;
    tp.references = Field::get32(rec, 24);
    tp.reads = Field::get32(rec, 28);
    let flags = Field::get32(rec, 32);
    tp.refused = flags & (1 << 0) != 0;
    tp.class = flags & (1 << 1) != 0;
    tp.defined = flags & (1 << 2) != 0;
    tp.concept = flags & (1 << 3) != 0;
    tp.variable = flags & (1 << 4) != 0;
    tp.alias = flags & (1 << 5) != 0;
    tp.pack_after = flags & (1 << 6) != 0;
    tp.always_inline = flags & (1 << 7) != 0;
    tp.pack_mask = (flags >> 8) & 0xFFFF;
    tp.values = Field::get32(rec, 36);
    tp.template_params = Field::get32(rec, 40);
    tp.primary = get_u32_idx(rec, 44);
    tp.member_of = get_u32_idx(rec, 48);
    tp.overload = get_u32_idx(rec, 52);
    tp.owner = get_u32_idx(rec, 56);
    tp.member = get_u32_idx(rec, 60);
    tp.specialises = get_u32_idx(rec, 64);
    tp.pack = get_u32_idx(rec, 68);
    tp.expanded_from = get_u32_idx(rec, 72);
    tp.arity = Field::get32(rec, 76) as usize;
    tp.mangle_with = get_u32_idx(rec, 80);
    tp.nested_owner = get_u32_idx(rec, 84);
    tp.tokens = Range {
        start: Field::get64(rec, 88),
        end: Field::get64(rec, 96),
    };
    tp.signature = (Field::get64(rec, 104), Field::get64(rec, 112));
    tp.end = Field::get64(rec, 120);
    tp.pattern_tokens = Range {
        start: Field::get64(rec, 128),
        end: Field::get64(rec, 136),
    };
    tp.requires = Range {
        start: Field::get64(rec, 144),
        end: Field::get64(rec, 152),
    };
    tp.trailing = Range {
        start: Field::get64(rec, 160),
        end: Field::get64(rec, 168),
    };
    let mut i = 0;
    while i < PARAMETERS {
        tp.parameters[i] = Field::get32(rec, 224 + i * 4);
        i += 1;
    }
    i = 0;
    while i < PARAMETERS {
        tp.defaults[i] = Range {
            start: Field::get64(rec, 224 + PARAMETERS * 4 + i * 16),
            end: Field::get64(rec, 224 + PARAMETERS * 4 + i * 16 + 8),
        };
        i += 1;
    }
    i = 0;
    while i < PARAMETERS {
        tp.value_types[i] = (
            Field::get64(rec, 224 + PARAMETERS * 20 + i * 16),
            Field::get64(rec, 224 + PARAMETERS * 20 + i * 16 + 8),
        );
        i += 1;
    }
    i = 0;
    while i < PARAMETERS {
        tp.value_of[i] = get_u32_idx(rec, 224 + PARAMETERS * 36 + i * 4);
        i += 1;
    }
    i = 0;
    while i < PARAMETERS {
        tp.constraints[i] = get_u32_idx(rec, 224 + PARAMETERS * 40 + i * 4);
        i += 1;
    }
    i = 0;
    while i < PARAMETERS {
        tp.constraint_args[i] = Range {
            start: Field::get64(rec, 224 + PARAMETERS * 44 + i * 16),
            end: Field::get64(rec, 224 + PARAMETERS * 44 + i * 16 + 8),
        };
        i += 1;
    }
    tp
}

pub(crate) fn decode_token(buf: &[u8], at: usize) -> Token {
    let mut t = Token::new(u8_to_kind(buf[at]));
    let f = buf[at + 1];
    t.c11 = f & 1 != 0;
    t.space = f & 2 != 0;
    t.first = f & 4 != 0;
    t.noexpand = f & 8 != 0;
    t.length = Field::get32(buf, at + 4) as usize;
    t.file = Field::get32(buf, at + 8);
    t.line = Field::get32(buf, at + 12);
    t.column = Field::get32(buf, at + 16);
    t.name = Field::get32(buf, at + 20);
    t.offset = Field::get64(buf, at + 24);
    t.expansion = Field::get64(buf, at + 32);
    t
}

pub(crate) fn decode_typedef_meta(rec: &[u8; TYPEDEF_BYTES]) -> (u32, u32, u32, u32, usize, usize, usize) {
    (
        Field::get32(rec, 0),
        Field::get32(rec, 4),
        Field::get32(rec, 8),
        Field::get32(rec, 12),
        get_u32_idx(rec, 16),
        Field::get32(rec, 20) as usize,
        get_u32_idx(rec, 24),
    )
}

pub(crate) fn decode_using(pool: &Option<BytePool>, rec: &[u8; USING_BYTES]) -> Using {
    let mut u = Using {
        kind: u8_to_use(Field::get32(rec, 0) as u8),
        scope: get_u32_idx(rec, 4),
        depth: Field::get32(rec, 8) as usize,
        target: get_u32_idx(rec, 12),
        name: [0; NAME],
        length: 0,
    };
    u.length = pool_get(
        pool,
        Field::get32(rec, 16),
        Field::get32(rec, 20),
        &mut u.name,
    );
    u
}

pub(crate) fn encode_binding(pool: &mut Option<BytePool>, b: &Binding, out: &mut [u8; BINDING_BYTES]) {
    let (lo, ll) = pool_put(pool, b.lisp());
    Field::put32(out, 0, b.name);
    Field::put32(out, 4, lo);
    Field::put32(out, 8, ll);
}

pub(crate) fn encode_c_fn(
    pool: &mut Option<BytePool>,
    name: &[u8],
    result: (u64, u64),
    sig: (u64, u64),
    out: &mut [u8; C_FN_BYTES],
) {
    let (no, nl) = pool_put(pool, name);
    Field::put32(out, 0, no);
    Field::put32(out, 4, nl);
    Field::put64(out, 8, result.0);
    Field::put64(out, 16, result.1);
    Field::put64(out, 24, sig.0);
    Field::put64(out, 32, sig.1);
}

pub(crate) fn encode_class(pool: &mut Option<BytePool>, c: &Class, out: &mut [u8; CLASS_BYTES]) {
    let (no, nl) = pool_put(pool, c.name());
    let (lo, ll) = pool_put(pool, c.lisp());
    let (ao, al) = pool_put(pool, c.args());
    Field::put32(out, 0, no);
    Field::put32(out, 4, nl);
    Field::put32(out, 8, lo);
    Field::put32(out, 12, ll);
    Field::put32(out, 16, ao);
    Field::put32(out, 20, al);
    put_u32_idx(out, 24, c.base);
    put_u32_idx(out, 28, c.outer);
    put_u32_idx(out, 32, c.constructor);
    Field::put32(out, 36, c.slots);
    put_u32_idx(out, 40, c.namespace);
    put_u32_idx(out, 44, c.template);
    let flags: u32 = (c.vptr as u32)
        | ((c.polymorphic as u32) << 1)
        | ((c.destructor as u32) << 2)
        | ((c.user_destructor as u32) << 3)
        | ((c.copyable as u32) << 4)
        | ((c.lambda as u32) << 5)
        | ((c.self_copy as u32) << 6)
        | ((c.construct as u32) << 7)
        | ((c.complete as u32) << 8)
        | ((c.forward as u32) << 9)
        | ((c.final_ as u32) << 10)
        | ((c.union as u32) << 11)
        | ((c.rtti as u32) << 12)
        | ((c.unnamed as u32) << 13)
        | ((c.local as u32) << 14)
        | ((c.packed as u32) << 15);
    Field::put32(out, 48, flags);
    Field::put32(out, 52, c.base_count as u32);
    Field::put32(out, 56, c.virtual_bases as u32);
    Field::put32(out, 60, c.align);
    Field::put64(out, 64, c.friends.0);
    Field::put64(out, 72, c.friends.1);
    let mut i = 0;
    while i < BASES {
        put_u32_idx(out, 80 + i * 4, c.bases[i]);
        i += 1;
    }
    let after_bases = 80 + BASES * 4;
    out[after_bases] = c.using_target_count;
    let mut ui = 0;
    while ui < 4 {
        Field::put32(out, after_bases + 4 + ui * 4, c.using_targets[ui] as u32);
        ui += 1;
    }
}

pub(crate) fn encode_class_enum(
    pool: &mut Option<BytePool>,
    e: &ClassEnumerator,
    out: &mut [u8; CLASS_ENUM_BYTES],
) {
    let (no, nl) = pool_put(pool, &e.name[..e.length]);
    put_u32_idx(out, 0, e.class);
    Field::put32(out, 4, no);
    Field::put32(out, 8, nl);
    Field::put32(out, 12, e.known as u32);
    let bits = e.value as u128;
    Field::put64(out, 16, bits as u64);
    Field::put64(out, 24, (bits >> 64) as u64);
    Field::put64(out, 32, e.symbol.0);
    Field::put64(out, 40, e.symbol.1);
    Field::put64(out, 48, e.ty.0);
    Field::put64(out, 56, e.ty.1);
    Field::put64(out, 64, e.init_tokens.start);
    Field::put64(out, 72, e.init_tokens.end);
    put_u32_idx(out, 80, e.elem_class);
}

pub(crate) fn encode_function(pool: &mut Option<BytePool>, f: &Function, out: &mut [u8; FUNCTION_BYTES]) {
    let (no, nl) = pool_put(pool, f.name());
    let (mo, ml) = pool_put(pool, f.mangled());
    Field::put32(out, 0, no);
    Field::put32(out, 4, nl);
    Field::put32(out, 8, mo);
    Field::put32(out, 12, ml);
    Field::put32(out, 16, f.references);
    Field::put32(out, 20, f.reads);
    put_u32_idx(out, 24, f.namespace);
    Field::put32(out, 28, f.count as u32);
    let flags = (f.variadic as u32)
        | ((f.noexcept_ as u32) << 1)
        | ((f.coroutine as u32) << 2)
        | ((f.exported as u32) << 3);
    Field::put32(out, 32, flags);
    Field::put64(out, 40, f.result.0);
    Field::put64(out, 48, f.result.1);
    Field::put64(out, 56, f.defaults.0);
    Field::put64(out, 64, f.defaults.1);
    Field::put64(out, 72, f.signature.0);
    Field::put64(out, 80, f.signature.1);
    let mut i = 0;
    while i < PARAMS {
        Field::put32(out, 88 + i * 4, f.classes[i]);
        i += 1;
    }
}

pub(crate) fn encode_global(pool: &mut Option<BytePool>, g: &Global, out: &mut [u8; GLOBAL_BYTES]) {
    let (no, nl) = pool_put(pool, g.name());
    Field::put32(out, 0, no);
    Field::put32(out, 4, nl);
    put_u32_idx(out, 8, g.namespace);
    Field::put32(out, 12, g.enumerator as u32);
}

pub(crate) fn encode_guide(g: &DeductionGuide, out: &mut [u8; GUIDE_BYTES]) {
    put_u32_idx(out, 0, g.template);
    put_u32_idx(out, 4, g.namespace);
    Field::put64(out, 8, g.params.start);
    Field::put64(out, 16, g.params.end);
    Field::put64(out, 24, g.target.start);
    Field::put64(out, 32, g.target.end);
    Field::put32(out, 40, g.param_count as u32);
    Field::put32(out, 44, g.explicit_ as u32);
}

pub(crate) fn encode_instance(
    pool: &mut Option<BytePool>,
    inst: &Instance,
    out: &mut [u8; INSTANCE_BYTES],
) {
    let (mo, ml) = pool_put(pool, &inst.mangled[..inst.mangled_length]);
    put_u32_idx(out, 0, inst.template);
    Field::put32(out, 4, mo);
    Field::put32(out, 8, ml);
    Field::put32(out, 12, inst.done as u32);
    put_u32_idx(out, 16, inst.class);
    Field::put64(out, 24, inst.result.0);
    Field::put64(out, 32, inst.result.1);
    encode_token(out, 40, &inst.token);
    let mut i = 0;
    while i < PARAMETERS {
        put_u32_idx(out, 88 + i * 4, inst.bindings[i]);
        i += 1;
    }
    Field::put64(out, 88 + PARAMETERS * 4, inst.signature.0);
    Field::put64(out, 88 + PARAMETERS * 4 + 8, inst.signature.1);
}

pub(crate) fn encode_left_out(pool: &mut Option<BytePool>, l: &LeftOut, out: &mut [u8; LEFT_OUT_BYTES]) {
    let (no, nl) = pool_put(pool, &l.name[..l.length]);
    Field::put32(out, 0, l.class as u32);
    put_u32_idx(out, 4, l.owner);
    Field::put32(out, 8, no);
    Field::put32(out, 12, nl);
}

pub(crate) fn encode_member(pool: &mut Option<BytePool>, m: &Member, out: &mut [u8; MEMBER_BYTES]) {
    let (no, nl) = pool_put(pool, m.name());
    let (mo, ml) = pool_put(pool, m.mangled());
    put_u32_idx(out, 0, m.class);
    Field::put32(out, 4, no);
    Field::put32(out, 8, nl);
    Field::put32(out, 12, mo);
    Field::put32(out, 16, ml);
    let flags: u32 = (role_to_u8(m.role) as u32)
        | ((reach_to_u8(m.field_reach) as u32) << 4)
        | ((m.virtual_ as u32) << 8)
        | ((m.pure as u32) << 9)
        | ((m.final_ as u32) << 10)
        | ((m.constant as u32) << 11)
        | ((m.volatile_ as u32) << 12)
        | ((m.deferred as u32) << 13)
        | ((m.used as u32) << 14)
        | ((m.written as u32) << 15)
        | ((m.static_ as u32) << 16)
        | ((m.mutable_ as u32) << 17)
        | ((m.no_unique_address as u32) << 18)
        | ((m.explicit_this as u32) << 19)
        | ((m.noexcept_ as u32) << 20)
        | ((m.override_ as u32) << 21)
        | ((m.explicit_ as u32) << 22)
        | ((m.defaulted as u32) << 23)
        | (((m.ref_qual & 3) as u32) << 24)
        | ((m.deleted as u32) << 26)
        | ((m.constexpr_ as u32) << 27)
        | ((m.always_inline as u32) << 28);
    Field::put32(out, 20, flags);
    Field::put32(out, 24, m.slot);
    put_u32_idx(out, 28, m.field_class);
    Field::put32(out, 32, m.references);
    Field::put32(out, 36, m.reads);
    put_u32_idx(out, 40, m.template);
    put_u32_idx(out, 44, m.instance);
    Field::put32(out, 48, m.capture as u32);
    put_u32_idx(out, 52, m.inherited);
    Field::put64(out, 56, m.signature.0);
    Field::put64(out, 64, m.signature.1);
    Field::put64(out, 72, m.body.0);
    Field::put64(out, 80, m.body.1);
    encode_token(out, 88, &m.token);
    let mut i = 0;
    while i < PARAMS {
        Field::put32(out, 136 + i * 4, m.classes[i]);
        i += 1;
    }
}

pub(crate) fn encode_namespace(pool: &mut Option<BytePool>, n: &Namespace, out: &mut [u8; NS_BYTES]) {
    let (no, nl) = pool_put(pool, n.name());
    Field::put32(out, 0, no);
    Field::put32(out, 4, nl);
    put_u32_idx(out, 8, n.parent);
    Field::put32(out, 12, (n.inline_ as u32) | ((n.anonymous as u32) << 1));
}

pub(crate) fn encode_template(pool: &mut Option<BytePool>, tp: &Template, out: &mut [u8; TEMPLATE_BYTES]) {
    let (no, nl) = pool_put(pool, tp.name());
    let (po, pl) = pool_put(pool, tp.pattern());
    Field::put32(out, 0, no);
    Field::put32(out, 4, nl);
    Field::put32(out, 8, po);
    Field::put32(out, 12, pl);
    Field::put32(out, 16, tp.count as u32);
    put_u32_idx(out, 20, tp.namespace);
    Field::put32(out, 24, tp.references);
    Field::put32(out, 28, tp.reads);
    let flags: u32 = (tp.refused as u32)
        | ((tp.class as u32) << 1)
        | ((tp.defined as u32) << 2)
        | ((tp.concept as u32) << 3)
        | ((tp.variable as u32) << 4)
        | ((tp.alias as u32) << 5)
        | ((tp.pack_after as u32) << 6)
        | ((tp.always_inline as u32) << 7)
        | ((tp.pack_mask & 0xFFFF) << 8);
    Field::put32(out, 32, flags);
    Field::put32(out, 36, tp.values);
    Field::put32(out, 40, tp.template_params);
    put_u32_idx(out, 44, tp.primary);
    put_u32_idx(out, 48, tp.member_of);
    put_u32_idx(out, 52, tp.overload);
    put_u32_idx(out, 56, tp.owner);
    put_u32_idx(out, 60, tp.member);
    put_u32_idx(out, 64, tp.specialises);
    put_u32_idx(out, 68, tp.pack);
    put_u32_idx(out, 72, tp.expanded_from);
    Field::put32(out, 76, tp.arity as u32);
    put_u32_idx(out, 80, tp.mangle_with);
    put_u32_idx(out, 84, tp.nested_owner);
    Field::put64(out, 88, tp.tokens.start);
    Field::put64(out, 96, tp.tokens.end);
    Field::put64(out, 104, tp.signature.0);
    Field::put64(out, 112, tp.signature.1);
    Field::put64(out, 120, tp.end);
    Field::put64(out, 128, tp.pattern_tokens.start);
    Field::put64(out, 136, tp.pattern_tokens.end);
    Field::put64(out, 144, tp.requires.start);
    Field::put64(out, 152, tp.requires.end);
    Field::put64(out, 160, tp.trailing.start);
    Field::put64(out, 168, tp.trailing.end);
    encode_token(out, 176, &tp.token);
    let mut i = 0;
    while i < PARAMETERS {
        Field::put32(out, 224 + i * 4, tp.parameters[i]);
        i += 1;
    }
    i = 0;
    while i < PARAMETERS {
        Field::put64(out, 224 + PARAMETERS * 4 + i * 16, tp.defaults[i].start);
        Field::put64(out, 224 + PARAMETERS * 4 + i * 16 + 8, tp.defaults[i].end);
        i += 1;
    }
    i = 0;
    while i < PARAMETERS {
        Field::put64(out, 224 + PARAMETERS * 20 + i * 16, tp.value_types[i].0);
        Field::put64(out, 224 + PARAMETERS * 20 + i * 16 + 8, tp.value_types[i].1);
        i += 1;
    }
    i = 0;
    while i < PARAMETERS {
        put_u32_idx(out, 224 + PARAMETERS * 36 + i * 4, tp.value_of[i]);
        i += 1;
    }
    i = 0;
    while i < PARAMETERS {
        put_u32_idx(out, 224 + PARAMETERS * 40 + i * 4, tp.constraints[i]);
        i += 1;
    }
    i = 0;
    while i < PARAMETERS {
        Field::put64(
            out,
            224 + PARAMETERS * 44 + i * 16,
            tp.constraint_args[i].start,
        );
        Field::put64(
            out,
            224 + PARAMETERS * 44 + i * 16 + 8,
            tp.constraint_args[i].end,
        );
        i += 1;
    }
}

pub(crate) fn encode_token(buf: &mut [u8], at: usize, t: &Token) {
    buf[at] = kind_to_u8(t.kind);
    buf[at + 1] =
        (t.c11 as u8) | ((t.space as u8) << 1) | ((t.first as u8) << 2) | ((t.noexpand as u8) << 3);
    Field::put32(buf, at + 4, t.length as u32);
    Field::put32(buf, at + 8, t.file);
    Field::put32(buf, at + 12, t.line);
    Field::put32(buf, at + 16, t.column);
    Field::put32(buf, at + 20, t.name);
    Field::put64(buf, at + 24, t.offset);
    Field::put64(buf, at + 32, t.expansion);
}

pub(crate) fn encode_typedef(
    pool: &mut Option<BytePool>,
    name: &[u8],
    ty: &[u8],
    space: usize,
    short: usize,
    class: usize,
    out: &mut [u8; TYPEDEF_BYTES],
) {
    let (no, nl) = pool_put(pool, name);
    let (to, tl) = pool_put(pool, ty);
    Field::put32(out, 0, no);
    Field::put32(out, 4, nl);
    Field::put32(out, 8, to);
    Field::put32(out, 12, tl);
    put_u32_idx(out, 16, space);
    Field::put32(out, 20, short as u32);
    put_u32_idx(out, 24, class);
    Field::put32(out, 28, 0);
}

pub(crate) fn encode_using(pool: &mut Option<BytePool>, u: &Using, out: &mut [u8; USING_BYTES]) {
    let (no, nl) = pool_put(pool, u.name());
    Field::put32(out, 0, use_to_u8(u.kind) as u32);
    put_u32_idx(out, 4, u.scope);
    Field::put32(out, 8, u.depth as u32);
    put_u32_idx(out, 12, u.target);
    Field::put32(out, 16, no);
    Field::put32(out, 20, nl);
}

fn get_u32_idx(buf: &[u8], at: usize) -> usize {
    let v = Field::get32(buf, at);
    if v == u32::MAX { NONE } else { v as usize }
}

fn kind_to_u8(k: Kind) -> u8 {
    match k {
        Kind::Character => 0,
        Kind::End => 1,
        Kind::Identifier => 2,
        Kind::Keyword => 3,
        Kind::Line => 4,
        Kind::Number => 5,
        Kind::Other => 6,
        Kind::Placemarker => 7,
        Kind::Punctuator => 8,
        Kind::StringLiteral => 9,
        Kind::TypedefName => 10,
    }
}

pub(crate) fn pool_get(pool: &Option<BytePool>, off: u32, len: u32, out: &mut [u8]) -> usize {
    if len == 0 {
        return 0;
    }
    let p = match pool {
        Some(p) => p,
        None => return 0,
    };
    p.read(off as usize, len as usize, out)
}

pub(crate) fn pool_put(pool: &mut Option<BytePool>, bytes: &[u8]) -> (u32, u32) {
    if bytes.is_empty() {
        return (0, 0);
    }
    let p = match pool {
        Some(p) => p,
        None => return (0, 0),
    };
    match p.append(bytes) {
        Some(off) => (off as u32, bytes.len() as u32),
        None => (0, 0),
    }
}

fn put_u32_idx(buf: &mut [u8], at: usize, v: usize) {
    Field::put32(buf, at, if v == NONE { u32::MAX } else { v as u32 });
}

fn reach_to_u8(r: Reach) -> u8 {
    match r {
        Reach::Plain => 0,
        Reach::Value => 1,
        Reach::Pointer => 2,
        Reach::Reference => 3,
        Reach::Own => 4,
        Reach::Array => 5,
        Reach::RvalueRef => 6,
    }
}

fn role_to_u8(r: Role) -> u8 {
    match r {
        Role::Field => 0,
        Role::Method => 1,
        Role::Constructor => 2,
        Role::Destructor => 3,
    }
}

fn u8_to_kind(c: u8) -> Kind {
    match c {
        0 => Kind::Character,
        1 => Kind::End,
        2 => Kind::Identifier,
        3 => Kind::Keyword,
        4 => Kind::Line,
        5 => Kind::Number,
        6 => Kind::Other,
        7 => Kind::Placemarker,
        8 => Kind::Punctuator,
        9 => Kind::StringLiteral,
        _ => Kind::TypedefName,
    }
}

fn u8_to_reach(c: u8) -> Reach {
    match c {
        1 => Reach::Value,
        2 => Reach::Pointer,
        3 => Reach::Reference,
        4 => Reach::Own,
        5 => Reach::Array,
        6 => Reach::RvalueRef,
        _ => Reach::Plain,
    }
}

fn u8_to_role(c: u8) -> Role {
    match c {
        0 => Role::Field,
        1 => Role::Method,
        2 => Role::Constructor,
        _ => Role::Destructor,
    }
}

fn u8_to_use(c: u8) -> Use {
    match c {
        1 => Use::Declaration,
        2 => Use::Alias,
        _ => Use::Directive,
    }
}

fn use_to_u8(u: Use) -> u8 {
    match u {
        Use::Directive => 0,
        Use::Declaration => 1,
        Use::Alias => 2,
    }
}
