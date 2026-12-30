// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::lex::literal::Literal;
use crate::lex::token::NO_NAME;
use crate::parse::parser::Parser;

use super::lisp::{Lisp, NIL, Shape};
use super::state::{NONE, PARAMS, Range, Role};
use super::support::Line;

pub const CALLS: usize = 128;
pub const CONSTANTS: usize = 2048;
pub const CONSTEVAL: u8 = 2;
pub const CONSTEXPR: u8 = 1;
pub const CONSTEXPRS: usize = 1024;
pub const CONSTINIT: u8 = 3;
pub const CONST_STRUCTS: usize = 128;
pub const LOCALS: usize = 512;
pub const STEPS: u64 = 1 << 20;
pub const STRUCT_FIELDS: usize = 8;
pub const STR_PTR_BASE: i128 = 0x4000_0000;
const ADD: u8 = 14;
const AND: u8 = 2;

const ASSIGNMENTS: [(&[u8], u8); 11] = [
    (b"=", 0),
    (b"+=", ADD),
    (b"-=", SUB),
    (b"*=", MUL),
    (b"/=", DIV),
    (b"%=", REM),
    (b"<<=", SHL),
    (b">>=", SHR),
    (b"&=", BIT_AND),
    (b"|=", BIT_OR),
    (b"^=", XOR),
];

const BIT_AND: u8 = 5;
const BIT_OR: u8 = 3;
const DIV: u8 = 17;
const EQ: u8 = 6;
const GE: u8 = 11;
const GT: u8 = 9;
const LE: u8 = 10;
const LEVELS: usize = 10;
const LT: u8 = 8;
const MUL: u8 = 16;
const NE: u8 = 7;
const NESTING: usize = 8;

const OPERATORS: [(&[u8], u8, usize); 19] = [
    (b"||", OR, 0),
    (b"&&", AND, 1),
    (b"|", BIT_OR, 2),
    (b"^", XOR, 3),
    (b"&", BIT_AND, 4),
    (b"==", EQ, 5),
    (b"!=", NE, 5),
    (b"<", LT, 6),
    (b">", GT, 6),
    (b"<=", LE, 6),
    (b">=", GE, 6),
    (b"<=>", SPACESHIP, 6),
    (b"<<", SHL, 7),
    (b">>", SHR, 7),
    (b"+", ADD, 8),
    (b"-", SUB, 8),
    (b"*", MUL, 9),
    (b"/", DIV, 9),
    (b"%", REM, 9),
];

const OR: u8 = 1;
const REM: u8 = 18;
const SHL: u8 = 12;
const SHR: u8 = 13;
const SPACESHIP: u8 = 19;
const SUB: u8 = 15;
const XOR: u8 = 4;

#[derive(Clone, Copy)]
pub(crate) struct ConstStruct {
    pub name: u32,
    pub class: usize,
    pub owner: usize,
    pub fields: [Value; STRUCT_FIELDS],
    pub count: usize,
    pub parent_var: u32,
    pub parent_field: usize,
    pub is_proxy: bool,
    pub proxy_field_cls: usize,
    pub elem_classes: [usize; STRUCT_FIELDS],
}

#[derive(Clone, Copy)]
pub(crate) struct Constant {
    pub name: u32,
    pub namespace: usize,
    pub depth: usize,
    pub value: Value,
}

#[derive(Clone, Copy)]
pub(crate) struct Constexpr {
    pub name: u32,
    pub namespace: usize,
    pub params: [u32; PARAMS],
    pub kinds: [Value; PARAMS],
    pub count: usize,
    pub result: Value,
    pub body: Range,
    pub ref_mask: u32,
    pub is_void: bool,
    pub is_consteval: bool,
    pub str_mask: u32,
    pub default_str: [u8; 32],
    pub default_str_len: usize,
    pub mangled: [u8; 128],
    pub mangled_len: usize,
}

pub(crate) struct Evaluation {
    pub specifier: u8,
    pub folded: bool,
    pub fold: Value,
    pub constants: [Constant; CONSTANTS],
    pub constant_count: usize,
    pub functions: [Constexpr; CONSTEXPRS],
    pub function_count: usize,
    locals: [Local; LOCALS],
    pub(crate) local_count: usize,
    calls: usize,
    steps: u64,
    pub active: bool,
    place: usize,
    pub(crate) unknown: Option<&'static [u8]>,
    pub(crate) returned: Value,
    init_list_param: u32,
    init_list_vals: [Value; 32],
    init_list_len: usize,
    str_param: u32,
    str_buf: [u8; 64],
    str_len: usize,
    const_arrays: [(u32, [Value; 32], usize); 32],
    const_array_classes: [usize; 32],
    const_array_count: usize,
    last_array: [Value; 32],
    pub(crate) last_array_len: usize,
    last_array_class: usize,
    array_id: u32,
    pending_lambda: Option<Constexpr>,
    pub non_scalar: bool,
    pub const_structs: [ConstStruct; CONST_STRUCTS],
    pub const_struct_count: usize,
    pub last_struct: Option<ConstStruct>,
    pub this_struct: Option<ConstStruct>,
    pub field_place: (u32, usize),
    pub last_expr_val: Value,
    pub last_enum_tag: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flow {
    Normal,
    Return,
    Break,
    Continue,
}

#[derive(Clone, Copy)]
struct Local {
    name: u32,
    value: Value,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Value {
    pub v: i128,
    pub bits: u8,
    pub signed: bool,
}

impl ConstStruct {
    pub(crate) fn empty() -> ConstStruct {
        ConstStruct {
            name: NO_NAME,
            class: NONE,
            owner: NONE,
            fields: [Value::int(0); STRUCT_FIELDS],
            count: 0,
            parent_var: NO_NAME,
            parent_field: NONE,
            is_proxy: false,
            proxy_field_cls: NONE,
            elem_classes: [NONE; STRUCT_FIELDS],
        }
    }
}

impl Evaluation {
    pub(crate) fn leave(&mut self, depth: usize) {
        while self.constant_count > 0
            && self.constants[self.constant_count - 1].depth >= depth
            && depth > 0
        {
            self.constant_count -= 1;
        }
    }

    fn local(&self, name: u32) -> usize {
        let mut i = self.local_count;
        while i > 0 {
            i -= 1;
            if self.locals[i].name == name {
                return i;
            }
        }
        NONE
    }

    pub(crate) fn new() -> Evaluation {
        let zero = Value::int(0);
        Evaluation {
            specifier: 0,
            folded: false,
            fold: zero,
            constants: [Constant {
                name: NO_NAME,
                namespace: 0,
                depth: 0,
                value: zero,
            }; CONSTANTS],
            constant_count: 0,
            functions: [Constexpr {
                name: NO_NAME,
                namespace: 0,
                params: [NO_NAME; PARAMS],
                kinds: [zero; PARAMS],
                count: 0,
                result: zero,
                body: Range::new(),
                ref_mask: 0,
                is_void: false,
                is_consteval: false,
                str_mask: 0,
                default_str: [0; 32],
                default_str_len: 0,
                mangled: [0; 128],
                mangled_len: 0,
            }; CONSTEXPRS],
            function_count: 0,
            locals: [Local {
                name: NO_NAME,
                value: zero,
            }; LOCALS],
            local_count: 0,
            calls: 0,
            steps: 0,
            active: false,
            place: NONE,
            unknown: None,
            returned: zero,
            init_list_param: NO_NAME,
            init_list_vals: [zero; 32],
            init_list_len: 0,
            str_param: NO_NAME,
            str_buf: [0; 64],
            str_len: 0,
            const_arrays: [(NO_NAME, [zero; 32], 0); 32],
            const_array_classes: [NONE; 32],
            const_array_count: 0,
            last_array: [zero; 32],
            last_array_len: 0,
            last_array_class: NONE,
            array_id: NO_NAME,
            pending_lambda: None,
            non_scalar: false,
            const_structs: [ConstStruct::empty(); CONST_STRUCTS],
            const_struct_count: 0,
            last_struct: None,
            this_struct: None,
            field_place: (NO_NAME, NONE),
            last_expr_val: zero,
            last_enum_tag: NONE,
        }
    }
}

impl Parser {
    pub fn constexpr_specifier(&mut self, system: &mut System) -> Result<bool, Error> {
        if self.cpp_is(b"thread_local") {
            self.cpp.thread_local = true;
            self.advance(system)?;
            return Ok(true);
        }
        let which = if self.cpp_is(b"constexpr") {
            CONSTEXPR
        } else if self.cpp_is(b"consteval") {
            CONSTEVAL
        } else if self.cpp_is(b"constinit") {
            CONSTINIT
        } else {
            return Ok(false);
        };
        self.cpp.evaluation.specifier = which;
        self.advance(system)?;
        Ok(true)
    }

    pub fn if_constexpr(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        self.expect(system, b"(")?;
        let start = self.cpp_record(system)?;
        self.cpp_skip_until(system, b")", b")")?;
        let r = self.cpp_range(start);
        let v = match self.cpp_evaluate(system, r)? {
            Some(v) => v,
            None if self.cpp.dependent => return self.if_constexpr_generic(system, r),
            None => return Err(self.cpp_unknown(b"an `if constexpr` condition")),
        };
        self.expect(system, b")")?;
        if v.truth() {
            self.statement(system)?;
            if self.is_keyword(Keyword::Else) {
                self.advance(system)?;
                self.cpp_skip_statement(system)?;
            }
        } else {
            self.cpp_skip_statement(system)?;
            if self.is_keyword(Keyword::Else) {
                self.advance(system)?;
                self.statement(system)?;
            } else {
                self.write(system, b"(begin)")?;
            }
        }
        Ok(())
    }

    pub fn static_assertion(&mut self, system: &mut System, in_class: bool) -> Result<(), Error> {
        let start = self.cpp_record(system)?;
        let at = self.t;
        self.advance(system)?;
        if !self.is(b"(") {
            self.cpp_stop();
            return Err(self.expected(b"`(`"));
        }
        self.advance(system)?;
        let first = self.cpp.last;
        self.cpp_skip_until(system, b",", b")")?;
        let condition_end = self.cpp.last;
        self.cpp_skip_until(system, b")", b")")?;
        self.advance(system)?;
        if !self.is(b";") {
            self.cpp_stop();
            return Err(self.expected(b"`;`"));
        }
        let r = self.cpp_range(start);
        if self.cpp.dependent || self.cpp.generic {
            return self.advance(system);
        }
        let header = self.cpp_in_header(&at);
        let snap = self.cpp_snapshot();
        let out_mark = self.mark();
        let hoisted_mark = self.hoisted.length();
        let after = self.cpp_keep_current(system)?;
        let eval = self.cpp_evaluate(
            system,
            Range {
                start: first,
                end: condition_end,
            },
        );
        let v = match eval {
            Ok(v) => v,
            Err(e) if header && (e.code == b"X005" || e.code == b"X006") => {
                self.cpp_restore(system, &snap)?;
                self.out.truncate(out_mark);
                self.hoisted.truncate(hoisted_mark);
                self.cpp_resume_at(system, after)?;
                let n = e.detail_length.min(160);
                let mut what = [0u8; 160];
                what[..n].copy_from_slice(&e.detail[..n]);
                self.cpp_warn(
                    b"W017",
                    &at,
                    &[b"a header `static_assert` is left out: ", &what[..n]],
                );
                return self.advance(system);
            }
            Err(e) => return Err(e),
        };
        match v {
            Some(v) if v.truth() => {}
            Some(_) => return Err(Error::at(b"X006", &at, &[b"static assertion failed"])),
            None if header => {
                self.cpp_warn(
                    b"W017",
                    &at,
                    &[b"a header `static_assert` could not be evaluated"],
                );
                return self.advance(system);
            }
            None if in_class => return Err(self.cpp_unknown(b"a `static_assert` in a class")),
            None => {
                self.cpp_replay(system, r.start, r.end, NONE)?;
                self.static_assert_declaration(system)?;
                return self.write(system, b"\n");
            }
        }
        self.advance(system)
    }

    pub fn trait_call(&mut self, system: &mut System, word: &[u8]) -> Result<(), Error> {
        if self.cpp.dependent
            && word != b"__builtin_is_constant_evaluated"
            && word != b"__builtin_constant_p"
        {
            let start = self.cpp_record(system)?;
            let mut w = [0u8; 64];
            let k = if word.len() < 64 { word.len() } else { 64 };
            w[..k].copy_from_slice(&word[..k]);
            self.advance(system)?;
            self.expect(system, b"(")?;
            if word == b"__array_extent" {
                let ty = self.eval_type(system)?;
                self.expect(system, b",")?;
                let _ = self.eval_assignment(system, false)?;
                self.expect(system, b")")?;
                let _ = self.cpp_range(start);
                let mut line = Line::new();
                line.put(b"(call __array_extent ");
                line.put(ty.get());
                line.put(b")");
                return self.cpp_write_line(system, &line);
            }
            let (types, count) = self.trait_types(system)?;
            let r = self.cpp_range(start);
            let mut i = 0;
            let mut dependent = false;
            while i < count {
                dependent = dependent || self.cpp_names_parameter(system, types[i].get())?;
                i += 1;
            }
            if dependent {
                let mut line = Line::new();
                line.put(b"(call ");
                line.put(&w[..k]);
                i = 0;
                while i < count {
                    line.put(b" ");
                    line.put(types[i].get());
                    i += 1;
                }
                line.put(b")");
                return self.cpp_write_line(system, &line);
            }
            self.cpp_replay(system, r.start, r.end, NONE)?;
        }
        let saved = self.cpp.evaluation.unknown;
        self.cpp.evaluation.unknown = None;
        let v = self.eval_trait(system, true, word)?;
        if self.cpp.evaluation.unknown.is_some() {
            return Err(self.cpp_unknown(b"a type trait"));
        }
        self.cpp.evaluation.unknown = saved;
        self.write(system, if v.truth() { b"true" } else { b"false" })
    }

    fn binary_operator(&self, level: usize) -> u8 {
        if self.t.kind != Kind::Punctuator {
            return 0;
        }
        let mut i = 0;
        while i < OPERATORS.len() {
            if OPERATORS[i].2 == level && self.text() == OPERATORS[i].0 {
                return OPERATORS[i].1;
            }
            i += 1;
        }
        0
    }

    fn class_has_field(&self, c: usize) -> bool {
        let mut i = 0;
        while i < self.cpp.member_count {
            let m = self.cpp.member_at(i);
            if m.class == c && m.role == Role::Field {
                return true;
            }
            i += 1;
        }
        false
    }

    fn class_has_pure(&self, c: usize) -> bool {
        let mut i = 0;
        while i < self.cpp.member_count {
            let m = self.cpp.member_at(i);
            if m.class == c && m.pure {
                return true;
            }
            i += 1;
        }
        false
    }

    fn class_virtual_destructor(&self, c: usize) -> bool {
        let mut x = c;
        while x != NONE {
            let d = self.cpp.special(x, Role::Destructor);
            if d != NONE && self.cpp.member_at(d).virtual_ {
                return true;
            }
            x = self.cpp.class_at(x).base;
        }
        false
    }

    fn combine(&self, op: u8, a: Value, b: Value) -> Result<Value, Error> {
        let (bits, signed) = if op == SHL || op == SHR {
            (promote(a).bits, promote(a).signed)
        } else {
            common(a, b)
        };
        let x = convert(a.v, bits, signed).v;
        let y = if op == SHL || op == SHR {
            b.v
        } else {
            convert(b.v, bits, signed).v
        };
        let r: i128 = match op {
            EQ => return Ok(Value::boolean(x == y)),
            NE => return Ok(Value::boolean(x != y)),
            LT => return Ok(Value::boolean(x < y)),
            GT => return Ok(Value::boolean(x > y)),
            LE => return Ok(Value::boolean(x <= y)),
            GE => return Ok(Value::boolean(x >= y)),
            SPACESHIP => {
                return Ok(Value::int(if x < y {
                    -1
                } else if x > y {
                    1
                } else {
                    0
                }));
            }
            BIT_OR => x | y,
            XOR => x ^ y,
            BIT_AND => x & y,
            ADD => x + y,
            SUB => x - y,
            MUL => x * y,
            DIV | REM => {
                if y == 0 {
                    return Err(self.ub(b"division by zero"));
                }
                if op == DIV { x / y } else { x % y }
            }
            SHL | SHR => {
                if y < 0 || y >= bits as i128 {
                    return Err(self.ub(b"a shift by more than the width"));
                }
                if op == SHL { x << y } else { x >> y }
            }
            _ => return Err(self.ub(b"an unknown operator")),
        };
        if signed {
            let max: i128 = (1i128 << (bits - 1)) - 1;
            if r > max || r < -max - 1 {
                if op == SHL {
                    return Ok(convert(r, bits, signed));
                }
                return Err(self.ub(b"signed overflow"));
            }
        }
        Ok(convert(r, bits, signed))
    }

    pub(crate) fn converts(
        &mut self,
        system: &mut System,
        from: &[u8],
        to: &[u8],
    ) -> Result<Option<bool>, Error> {
        let mut l = Lisp::new();
        let mut m = Lisp::new();
        let mut f = match self.cpp_type_node(from, &mut l) {
            Some(n) => n,
            None => return Ok(None),
        };
        let mut t = match self.cpp_type_node(to, &mut m) {
            Some(n) => n,
            None => return Ok(None),
        };
        while (l.is(f, b"lease") || l.is(f, b"rref"))
            && l.nth(f, if l.is(f, b"lease") { 2 } else { 1 }) != NIL
        {
            f = l.nth(f, if l.is(f, b"lease") { 2 } else { 1 });
        }
        while (l.is(f, b"const") || l.is(f, b"volatile")) && l.nth(f, 1) != NIL {
            f = l.nth(f, 1);
        }
        let mut to_mut_ref = false;
        if m.is(t, b"lease") && m.nth(t, 2) != NIL {
            let mode = m.nth(t, 1);
            to_mut_ref = mode != NIL && m.bytes(mode) == b"write";
            t = m.nth(t, 2);
        } else if m.is(t, b"rref") && m.nth(t, 1) != NIL {
            t = m.nth(t, 1);
        }
        while (m.is(t, b"const") || m.is(t, b"volatile")) && m.nth(t, 1) != NIL {
            t = m.nth(t, 1);
        }
        if l.bytes(f) == m.bytes(t) {
            return Ok(Some(true));
        }
        let fa = l.shape(f) == Shape::Atom;
        let ta = m.shape(t) == Shape::Atom;
        let fb: &[u8] = if fa { l.bytes(f) } else { b"" };
        let tb: &[u8] = if ta { m.bytes(t) } else { b"" };
        let fnum = fa && (self.scalar_kind(fb).is_some() || is_floating(fb));
        let tnum = ta && (self.scalar_kind(tb).is_some() || is_floating(tb));
        if fnum && tnum {
            return Ok(Some(!to_mut_ref));
        }
        if fa && (fb.starts_with(b"enum.") || self.cpp_is_enum_lisp(fb)) && tnum {
            return Ok(Some(!to_mut_ref));
        }
        let f_sealed = l.is(f, b"sealed-cap") && l.nth(f, 1) != NIL;
        let t_sealed = m.is(t, b"sealed-cap") && m.nth(t, 1) != NIL;
        let f_ptr = if f_sealed { l.nth(f, 1) } else { f };
        let t_ptr = if t_sealed { m.nth(t, 1) } else { t };
        if fa && (fb == b"nullptr_t" || fb.ends_with(b".nullptr_t")) && m.is(t_ptr, b"ptr") {
            return Ok(Some(true));
        }
        if l.is(f_ptr, b"ptr") && ta && tb == b"_Bool" && !to_mut_ref {
            return Ok(Some(true));
        }
        if l.is(f_ptr, b"ptr") && m.is(t_ptr, b"ptr") {
            let mut fe = l.nth(f_ptr, 1);
            let mut te = m.nth(t_ptr, 1);
            while fe != NIL && (l.is(fe, b"const") || l.is(fe, b"volatile")) && l.nth(fe, 1) != NIL
            {
                fe = l.nth(fe, 1);
            }
            while te != NIL && (m.is(te, b"const") || m.is(te, b"volatile")) && m.nth(te, 1) != NIL
            {
                te = m.nth(te, 1);
            }
            if te != NIL && m.shape(te) == Shape::Atom && m.bytes(te) == b"void" {
                return Ok(Some(true));
            }
            if f_sealed != t_sealed {
                return Ok(Some(false));
            }
            if fe != NIL && l.shape(fe) == Shape::Atom && l.bytes(fe) == b"void" {
                return Ok(Some(false));
            }
            if fe != NIL && te != NIL {
                if l.bytes(fe) == m.bytes(te) {
                    return Ok(Some(true));
                }
                if l.shape(fe) == Shape::Atom && m.shape(te) == Shape::Atom {
                    let fc = self.cpp.class(l.bytes(fe));
                    let tc = self.cpp.class(m.bytes(te));
                    if fc != NONE && tc != NONE && self.base_steps(fc, tc) > 0 {
                        return Ok(Some(true));
                    }
                }
            }
            return Ok(Some(false));
        }
        let mut fc = if fa { self.cpp.class(fb) } else { NONE };
        if fc == NONE && l.is(f, b"instance") {
            let at = self.t;
            let mut r = Line::new();
            if self.realise(system, l.bytes(f), &mut r, &at).is_ok() && !r.overflow {
                fc = self.cpp.class(r.get());
            }
        }
        let mut tc = if ta { self.cpp.class(tb) } else { NONE };
        if tc == NONE && m.is(t, b"instance") {
            let at = self.t;
            let mut r = Line::new();
            if self.realise(system, m.bytes(t), &mut r, &at).is_ok() && !r.overflow {
                tc = self.cpp.class(r.get());
            }
        }
        if fc != NONE && tc != NONE && self.base_steps(fc, tc) > 0 {
            return Ok(Some(true));
        }
        if fc != NONE {
            let mut cur = fc;
            let mut steps = 0usize;
            while cur != NONE && steps < 8 {
                let mut mi = 0usize;
                while mi < self.cpp.member_count {
                    let mem = self.cpp.member_at(mi);
                    if mem.class == cur
                        && mem.role == Role::Method
                        && !mem.explicit_
                        && !mem.deleted
                        && mem.name().starts_with(b"operator ")
                    {
                        if mem.template == NONE {
                            let mut msig = Line::new();
                            self.cpp_get(system, mem.signature, &mut msig)?;
                            let mut ml = Lisp::new();
                            if let Some(mf) = ml.read(msig.get()) {
                                let mps = super::classes::fn_parameters(&ml, mf);
                                let mres = if mps != NIL { ml.next(mps) } else { NIL };
                                if mres != NIL {
                                    let mut cres = Line::new();
                                    self.canonical_types(ml.bytes(mres), &mut cres, 0);
                                    if !cres.overflow {
                                        if cres.get() == m.bytes(t) {
                                            return Ok(Some(true));
                                        }
                                        if cres.get() != from
                                            && self.cpp.class(cres.get()) == NONE
                                            && self.converts(system, cres.get(), to)? == Some(true)
                                        {
                                            return Ok(Some(true));
                                        }
                                    }
                                }
                            }
                        } else if m.is(t, b"ptr") && m.nth(t, 1) != NIL {
                            let tp = self.cpp.template_at(mem.template);
                            let sig_span = if mem.signature.1 > mem.signature.0 {
                                mem.signature
                            } else {
                                tp.signature
                            };
                            if tp.count == 1 && sig_span.1 > sig_span.0 {
                                let mut msig = Line::new();
                                self.cpp_get(system, sig_span, &mut msig)?;
                                let mut ml = Lisp::new();
                                if let Some(mf) = ml.read(msig.get()) {
                                    let mps = super::classes::fn_parameters(&ml, mf);
                                    let mres = if mps != NIL { ml.next(mps) } else { NIL };
                                    if mres != NIL && ml.is(mres, b"ptr") {
                                        let mut tline = Line::new();
                                        tline.put(m.bytes(m.nth(t, 1)));
                                        if !tline.overflow {
                                            let saved_cls = self.cpp.class;
                                            let saved_ns = self.cpp.namespace;
                                            self.cpp.class = cur;
                                            self.cpp.namespace = self.cpp.class_at(cur).namespace;
                                            let holds = self.cpp_constraints_hold(
                                                system,
                                                mem.template,
                                                &tline,
                                                &tp.token,
                                            );
                                            self.cpp.class = saved_cls;
                                            self.cpp.namespace = saved_ns;
                                            if let Ok(true) = holds {
                                                return Ok(Some(true));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    mi += 1;
                }
                cur = self.cpp.class_at(cur).base;
                steps += 1;
            }
        }
        if tc != NONE && !to_mut_ref {
            let mut mi = 0usize;
            while mi < self.cpp.member_count {
                let mem = self.cpp.member_at(mi);
                if mem.class == tc
                    && mem.role == Role::Constructor
                    && !mem.explicit_
                    && !mem.deleted
                {
                    if mem.template == NONE {
                        let mut msig = Line::new();
                        self.cpp_get(system, mem.signature, &mut msig)?;
                        let mut ml = Lisp::new();
                        if let Some(mf) = ml.read(msig.get()) {
                            let mps = super::classes::fn_parameters(&ml, mf);
                            if mps != NIL {
                                let p0 = ml.first(mps);
                                let p_arg = if p0 != NIL && ml.bytes(p0) == b"this" {
                                    super::lisp::parameter(&ml, p0).1
                                } else {
                                    p0
                                };
                                if p_arg != NIL {
                                    let (p1_ty, after_p1) = super::lisp::parameter(&ml, p_arg);
                                    let rest_default = after_p1 == NIL
                                        || super::choose::default_of(&ml, ml.next(after_p1)) != NIL;
                                    if p1_ty != NIL && rest_default {
                                        let mut cp = Line::new();
                                        self.canonical_types(ml.bytes(p1_ty), &mut cp, 0);
                                        if !cp.overflow {
                                            let mut pl = Lisp::new();
                                            if let Some(mut pn) = pl.read(cp.get()) {
                                                if pl.is(pn, b"lease") && pl.nth(pn, 2) != NIL {
                                                    pn = pl.nth(pn, 2);
                                                }
                                                while (pl.is(pn, b"const")
                                                    || pl.is(pn, b"volatile"))
                                                    && pl.nth(pn, 1) != NIL
                                                {
                                                    pn = pl.nth(pn, 1);
                                                }
                                                if pl.bytes(pn) == l.bytes(f)
                                                    || (fnum
                                                        && pl.shape(pn) == Shape::Atom
                                                        && (self
                                                            .scalar_kind(pl.bytes(pn))
                                                            .is_some()
                                                            || is_floating(pl.bytes(pn))))
                                                {
                                                    return Ok(Some(true));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        let tp = self.cpp.template_at(mem.template);
                        let sig_span = if mem.signature.1 > mem.signature.0 {
                            mem.signature
                        } else {
                            tp.signature
                        };
                        if sig_span.1 > sig_span.0 && tp.pack == NONE {
                            let mut msig = Line::new();
                            self.cpp_get(system, sig_span, &mut msig)?;
                            let mut ps = self.params(system, mem.template)?;
                            let mut dargs = super::deduce::Arguments::new();
                            dargs.types.put(from);
                            dargs.count = 1;
                            let mut deduced = Line::new();
                            let none = Line::new();
                            let saved_cls = self.cpp.class;
                            let saved_ns = self.cpp.namespace;
                            self.cpp.class = tc;
                            self.cpp.namespace = self.cpp.class_at(tc).namespace;
                            let ded = self.cpp_deduce(
                                system,
                                &mut ps,
                                msig.get(),
                                &dargs,
                                (&none, 0),
                                mem.template,
                                &tp.token,
                                &mut deduced,
                            );
                            let ok = if ded.is_ok() {
                                if super::concepts::constrained(&tp) {
                                    match self.cpp_constraints_hold(
                                        system,
                                        mem.template,
                                        &deduced,
                                        &tp.token,
                                    ) {
                                        Ok(true) => true,
                                        _ => false,
                                    }
                                } else {
                                    true
                                }
                            } else {
                                false
                            };
                            self.cpp.class = saved_cls;
                            self.cpp.namespace = saved_ns;
                            if ok {
                                return Ok(Some(true));
                            }
                        }
                    }
                }
                mi += 1;
            }
        }
        Ok(Some(false))
    }

    pub(crate) fn cpp_array_bound(&mut self, system: &mut System) -> Result<bool, Error> {
        if self.cpp.recording
            || (self.cpp_namespace_here() == NONE
                && (self.t.kind != Kind::Identifier
                    || (self.eval_function(self.t.name, NONE) == NONE
                        && self.eval_constant(self.t.name, NONE).is_none())))
        {
            return Ok(false);
        }
        let start = self.cpp_record(system)?;
        if let Err(e) = self.cpp_skip_until(system, b"]", b"]") {
            self.cpp_stop();
            return Err(e);
        }
        let r = self.cpp_range(start);
        if let Some(v) = self.cpp_evaluate(system, r)? {
            let mut line = Line::new();
            if v.v < 0 {
                line.put(b"-");
                line.number((-v.v) as u64);
            } else {
                line.number(v.v as u64);
            }
            self.write(system, line.get())?;
            return Ok(true);
        }
        self.cpp_replay(system, r.start, r.end, NONE)?;
        Ok(false)
    }

    fn cpp_class_empty(&self, c: usize, depth: usize) -> bool {
        if c == NONE || depth > 8 {
            return false;
        }
        let k = self.cpp.class_at(c);
        if k.vptr {
            return false;
        }
        if k.base != NONE && !self.cpp_class_empty(k.base, depth + 1) {
            return false;
        }
        let mut i = 0;
        while i < self.cpp.member_count {
            let m = self.cpp.member_at(i);
            if m.class == c && m.role == Role::Field {
                return false;
            }
            i += 1;
        }
        true
    }

    pub(crate) fn cpp_class_enumerator_value(&self, c: usize, name: &[u8]) -> Option<i128> {
        let i = self.cpp.class_constant(c, name);
        if i == NONE {
            return None;
        }
        let e = self.cpp.class_enum_at(i);
        if e.known { Some(e.value) } else { None }
    }

    pub(crate) fn cpp_class_field_count(&self, c: usize) -> usize {
        if c == NONE {
            return 0;
        }
        let mut chain = [NONE; 16];
        let mut depth = 0usize;
        let mut cur = c;
        while cur != NONE && depth < 16 {
            chain[depth] = cur;
            depth += 1;
            cur = self.cpp.class_at(cur).base;
        }
        let mut count = 0usize;
        let mut di = depth;
        while di > 0 {
            di -= 1;
            let cls = chain[di];
            let mut mi = 0usize;
            while mi < self.cpp.member_count {
                let m = self.cpp.member_at(mi);
                if m.class == cls && m.role == Role::Field && m.instance == NONE {
                    count += 1;
                }
                mi += 1;
            }
        }
        count
    }

    pub(crate) fn cpp_class_field_index(&self, c: usize, field: &[u8]) -> Option<usize> {
        if c == NONE {
            return None;
        }
        let mut chain = [NONE; 16];
        let mut depth = 0usize;
        let mut cur = c;
        while cur != NONE && depth < 16 {
            chain[depth] = cur;
            depth += 1;
            cur = self.cpp.class_at(cur).base;
        }
        let mut idx = 0usize;
        let mut di = depth;
        while di > 0 {
            di -= 1;
            let cls = chain[di];
            let mut mi = 0usize;
            while mi < self.cpp.member_count {
                let m = self.cpp.member_at(mi);
                if m.class == cls && m.role == Role::Field && m.instance == NONE {
                    if m.name() == field {
                        return Some(idx);
                    }
                    idx += 1;
                }
                mi += 1;
            }
        }
        None
    }

    fn cpp_class_offsetof(
        &mut self,
        system: &mut System,
        c: usize,
        field: &[u8],
        nesting: usize,
    ) -> Result<Option<u64>, Error> {
        let k = self.cpp.class_at(c);
        let mut cur_bit = 0u64;
        if k.vptr {
            cur_bit = self.cpp_pointer_bytes(system)? * 8;
        }
        if k.base != NONE && !self.cpp_class_empty(k.base, 0) {
            if let Some(off) = self.cpp_class_offsetof(system, k.base, field, nesting + 1)? {
                let mut b = Line::new();
                b.put(self.cpp.class_at(k.base).lisp());
                if let Some((_, a)) = self.cpp_size(system, b.get(), nesting + 1)? {
                    return Ok(Some(cur_bit.div_ceil(8).div_ceil(a) * a + off));
                }
            }
            let mut b = Line::new();
            b.put(self.cpp.class_at(k.base).lisp());
            match self.cpp_size(system, b.get(), nesting + 1)? {
                Some((s, a)) => {
                    let off = cur_bit.div_ceil(8).div_ceil(a) * a;
                    cur_bit = (off + s) * 8;
                }
                None => return Ok(None),
            }
        }
        let mut i = 0;
        while i < self.cpp.member_count {
            let m = self.cpp.member_at(i);
            if m.class == c && m.role == Role::Field {
                let mut t = Line::new();
                self.cpp_get(system, m.signature, &mut t)?;
                let bits = if i < super::state::HASH_CAP {
                    self.cpp.member_bits[i]
                } else {
                    0
                };
                match self.cpp_size(system, t.get(), nesting + 1)? {
                    Some((s, a)) => {
                        if k.union {
                            if m.name() == field {
                                return Ok(Some(0));
                            }
                        } else if bits == 255 {
                            let unit_bits = a * 8;
                            if unit_bits > 0 {
                                cur_bit = cur_bit.div_ceil(unit_bits) * unit_bits;
                            }
                        } else if bits > 0 {
                            let w = bits as u64;
                            let unit_bits = s * 8;
                            if unit_bits > 0 && cur_bit / unit_bits != (cur_bit + w - 1) / unit_bits
                            {
                                cur_bit = cur_bit.div_ceil(unit_bits) * unit_bits;
                            }
                            if m.name() == field {
                                return Ok(Some(cur_bit / 8));
                            }
                            cur_bit += w;
                        } else {
                            let off = cur_bit.div_ceil(8).div_ceil(a) * a;
                            if m.name() == field {
                                return Ok(Some(off));
                            }
                            cur_bit = (off + s) * 8;
                        }
                    }
                    None => return Ok(None),
                }
            }
            i += 1;
        }
        Ok(None)
    }

    fn cpp_class_size(
        &mut self,
        system: &mut System,
        c: usize,
        nesting: usize,
    ) -> Result<Option<(u64, u64)>, Error> {
        let k = self.cpp.class_at(c);
        let mut cur_bit = 0u64;
        let mut union_size = 0u64;
        let mut align = 1u64;
        if k.vptr {
            let p = self.cpp_pointer_bytes(system)?;
            cur_bit = p * 8;
            align = p;
        }
        if k.base != NONE && !self.cpp_class_empty(k.base, 0) {
            let mut b = Line::new();
            let base_cl = self.cpp.class_at(k.base);
            b.put(base_cl.lisp());
            match self.cpp_size(system, b.get(), nesting + 1)? {
                Some((s, a)) => {
                    let ba = if k.packed { 1 } else { a };
                    let off = cur_bit.div_ceil(8).div_ceil(ba) * ba;
                    cur_bit = (off + s) * 8;
                    align = if ba > align { ba } else { align };
                }
                None => return Ok(None),
            }
        }
        let mut i = 0;
        while i < self.cpp.member_count {
            let m = self.cpp.member_at(i);
            if m.class == c && m.role == Role::Field {
                let mut t = Line::new();
                self.cpp_get(system, m.signature, &mut t)?;
                let bits = if i < super::state::HASH_CAP {
                    self.cpp.member_bits[i]
                } else {
                    0
                };
                match self.cpp_size(system, t.get(), nesting + 1)? {
                    Some((s, a)) => {
                        if k.union {
                            if s > union_size {
                                union_size = s;
                            }
                            if a > align {
                                align = a;
                            }
                        } else if bits == 255 {
                            let unit_bits = a * 8;
                            if unit_bits > 0 {
                                cur_bit = cur_bit.div_ceil(unit_bits) * unit_bits;
                            }
                        } else if bits > 0 {
                            let w = bits as u64;
                            let unit_bits = s * 8;
                            if unit_bits > 0 && cur_bit / unit_bits != (cur_bit + w - 1) / unit_bits
                            {
                                cur_bit = cur_bit.div_ceil(unit_bits) * unit_bits;
                            }
                            cur_bit += w;
                            if a > align {
                                align = a;
                            }
                        } else {
                            let fa = if k.packed { 1 } else { a };
                            let off = cur_bit.div_ceil(8).div_ceil(fa) * fa;
                            cur_bit = (off + s) * 8;
                            if fa > align {
                                align = fa;
                            }
                        }
                    }
                    None => return Ok(None),
                }
            }
            i += 1;
        }
        let size = if k.union {
            union_size
        } else {
            cur_bit.div_ceil(8)
        };
        if size == 0 {
            return Ok(Some((1, 1)));
        }
        Ok(Some((size.div_ceil(align) * align, align)))
    }

    pub(crate) fn cpp_consteval_call(
        &mut self,
        system: &mut System,
        m: u64,
    ) -> Result<bool, Error> {
        if !self.is(b"(") || self.cpp.recording || self.cpp.dependent || self.cpp.evaluation.active
        {
            return Ok(false);
        }
        let end_m = self.mark();
        if end_m <= m || end_m - m > 256 {
            return Ok(false);
        }
        let mut callee = Line::new();
        self.cpp_copy(system, m, end_m, &mut callee)?;
        let cb = callee.get();
        let mut f = NONE;
        if let Ok(cid) = self.pp.intern(system, cb) {
            let cand = self.eval_function(cid, NONE);
            if cand != NONE && self.cpp.evaluation.functions[cand].is_consteval {
                f = cand;
            }
        }
        if f == NONE {
            let mut i = self.cpp.evaluation.function_count;
            while i > 0 {
                i -= 1;
                let row = self.cpp.evaluation.functions[i];
                if row.is_consteval
                    && row.mangled_len > 0
                    && (&row.mangled[..row.mangled_len] == cb
                        || (cb.starts_with(b"(overload ")
                            && super::declarations::find(cb, &row.mangled[..row.mangled_len])
                                .is_some()))
                {
                    f = i;
                    break;
                }
            }
        }
        if f == NONE {
            return Ok(false);
        }
        self.cpp_consteval_eval(system, m, f)
    }

    pub(crate) fn cpp_consteval_call_named(
        &mut self,
        system: &mut System,
        m: u64,
        word: &[u8],
    ) -> Result<bool, Error> {
        if !self.is(b"(") || self.cpp.recording || self.cpp.dependent || self.cpp.evaluation.active
        {
            return Ok(false);
        }
        let mut f = NONE;
        if let Ok(cid) = self.pp.intern(system, word) {
            let cand = self.eval_function(cid, NONE);
            if cand != NONE && self.cpp.evaluation.functions[cand].is_consteval {
                f = cand;
            }
        }
        if f == NONE {
            return Ok(false);
        }
        self.cpp_consteval_eval(system, m, f)
    }

    fn cpp_consteval_eval(&mut self, system: &mut System, m: u64, f: usize) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        if let Err(e) = self.advance(system) {
            self.cpp_stop();
            return Err(e);
        }
        if let Err(e) = self.cpp_skip_until(system, b")", b")") {
            self.cpp_stop();
            return Err(e);
        }
        if let Err(e) = self.advance(system) {
            self.cpp_stop();
            return Err(e);
        }
        let r = self.cpp_range(start);
        let row = self.cpp.evaluation.functions[f];
        let outer = self.cpp.evaluation.active;
        let specifier = self.cpp.evaluation.specifier;
        self.cpp.evaluation.active = true;
        self.cpp.evaluation.unknown = None;
        self.cpp.evaluation.non_scalar = false;
        if !outer {
            self.cpp.evaluation.steps = 0;
        }
        let floor = self.cpp_bounded(system, r, NONE)?;
        let v = self.eval_call(system, true, f);
        let _ = self.cpp_bounded_end(system, floor, v.is_ok(), b"a `consteval` call");
        let unknown = self.cpp.evaluation.unknown.is_some();
        self.cpp.evaluation.active = outer;
        self.cpp.evaluation.specifier = specifier;
        if let Ok(val) = v
            && !unknown
        {
            self.out.truncate(m);
            let mut line = Line::new();
            line.put(b"(the ");
            if row.result.bits == 64 {
                line.put(if row.result.signed {
                    b"long-long "
                } else {
                    b"unsigned-long-long "
                });
            } else if row.result.bits == 32 && !row.result.signed {
                line.put(b"unsigned ");
            } else {
                line.put(b"int ");
            }
            if val.v < 0 {
                line.put(b"-");
                line.number((-val.v) as u64);
            } else {
                line.number(val.v as u64);
            }
            line.put(b")");
            self.write(system, line.get())?;
            self.cpp.operand.at = u64::MAX;
            return Ok(true);
        }
        self.cpp_replay(system, r.start, r.end, NONE)?;
        Ok(false)
    }

    pub(crate) fn cpp_constexpr_function(
        &mut self,
        system: &mut System,
        l: &Lisp,
        form: usize,
        params: usize,
        result: usize,
    ) -> Result<(), Error> {
        let mut s = self.cpp.evaluation.specifier;
        if s != CONSTEXPR && s != CONSTEVAL {
            let map = l.nth(form, 2);
            if map != NIL && l.shape(map) == Shape::Map {
                let mut k = l.first(map);
                while k != NIL {
                    let v = l.next(k);
                    if v != NIL && l.bytes(k) == b":cpp/constexpr" {
                        let b = l.bytes(v);
                        if b == b"\"constexpr\"" {
                            s = CONSTEXPR;
                        } else if b == b"\"consteval\"" {
                            s = CONSTEVAL;
                        }
                    }
                    k = if v == NIL { NIL } else { l.next(v) };
                }
            }
        }
        if (s != CONSTEXPR && s != CONSTEVAL)
            || self.cpp.class != NONE
            || self.cpp.instance != NONE
            || self.cpp.qualified.found
            || self.cpp.recording
        {
            return Ok(());
        }
        if self.cpp.evaluation.function_count == CONSTEXPRS {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"too many `constexpr` functions (CONSTEXPRS)"],
            ));
        }
        let mut short: &[u8] = l.bytes(l.nth(form, 1));
        let map = l.nth(form, 2);
        if map != NIL && l.shape(map) == Shape::Map {
            let mut k = l.first(map);
            while k != NIL {
                let v = l.next(k);
                if v != NIL && l.bytes(k) == b":cpp/name" {
                    let mut b = l.bytes(v);
                    if b.len() >= 2 && b[0] == b'"' {
                        b = &b[1..b.len() - 1];
                    }
                    let mut i = b.len();
                    while i > 0 && b[i - 1] != b'.' {
                        i -= 1;
                    }
                    short = &b[i..];
                }
                k = if v == NIL { NIL } else { l.next(v) };
            }
        }
        let mangled_bytes = l.bytes(l.nth(form, 1));
        let mut row = Constexpr {
            name: self.pp.intern(system, short)?,
            namespace: self.cpp.namespace,
            params: [NO_NAME; PARAMS],
            kinds: [Value::int(0); PARAMS],
            count: 0,
            result: Value::int(0),
            body: Range::new(),
            ref_mask: 0,
            is_void: false,
            is_consteval: s == CONSTEVAL,
            str_mask: 0,
            default_str: [0; 32],
            default_str_len: 0,
            mangled: [0; 128],
            mangled_len: 0,
        };
        let ml = mangled_bytes.len().min(row.mangled.len());
        row.mangled[..ml].copy_from_slice(&mangled_bytes[..ml]);
        row.mangled_len = ml;
        let mut evaluable = true;
        if result != NIL {
            match self.integer_kind(system, l.bytes(result))? {
                Some((bits, signed)) => row.result = Value { v: 0, bits, signed },
                None => evaluable = false,
            }
        }
        let mut p = if params == NIL { NIL } else { l.first(params) };
        while p != NIL {
            let (ty, next) = super::lisp::parameter(l, p);
            if ty == NIL || row.count == PARAMS {
                evaluable = false;
                break;
            }
            match self.integer_kind(system, l.bytes(ty))? {
                Some((bits, signed)) => row.kinds[row.count] = Value { v: 0, bits, signed },
                None if super::declarations::find(l.bytes(ty), b"initializer_list<").is_some() => {
                    row.kinds[row.count] = Value {
                        v: 0,
                        bits: 0,
                        signed: false,
                    };
                }
                None if super::declarations::find(l.bytes(ty), b"basic_string_view<").is_some()
                    || super::declarations::find(l.bytes(ty), b"string_view").is_some()
                    || super::declarations::find(l.bytes(ty), b"(ptr (const char))").is_some()
                    || super::declarations::find(l.bytes(ty), b"(ptr char)").is_some() =>
                {
                    row.kinds[row.count] = Value {
                        v: 0,
                        bits: 64,
                        signed: false,
                    };
                    if row.count < 32 {
                        row.str_mask |= 1u32 << row.count;
                    }
                    let pmap = l.next(ty);
                    if pmap != NIL && l.shape(pmap) == Shape::Map {
                        let mut mk = l.first(pmap);
                        while mk != NIL {
                            let mv = l.next(mk);
                            if mv != NIL && l.bytes(mk) == b":cpp/default" {
                                let raw = l.bytes(mv);
                                let mut qi = 0usize;
                                while qi < raw.len() && raw[qi] != b'"' {
                                    qi += 1;
                                }
                                if qi < raw.len() {
                                    let sstart = qi + 1;
                                    let mut send = sstart;
                                    while send < raw.len() && raw[send] != b'"' {
                                        if raw[send] == b'\\' && send + 1 < raw.len() {
                                            send += 2;
                                        } else {
                                            send += 1;
                                        }
                                    }
                                    if send < raw.len() {
                                        let inner = &raw[sstart..send];
                                        let dl = inner.len().min(row.default_str.len());
                                        row.default_str[..dl].copy_from_slice(&inner[..dl]);
                                        row.default_str_len = dl;
                                    }
                                }
                            }
                            mk = if mv == NIL { NIL } else { l.next(mv) };
                        }
                    }
                }
                None => evaluable = false,
            }
            row.params[row.count] = self.pp.intern(system, l.bytes(p))?;
            row.count += 1;
            p = next;
        }
        if !evaluable {
            return Ok(());
        }
        let start = self.cpp_record(system)?;
        self.cpp_skip_balanced(system)?;
        row.body = self.cpp_range(start);
        let e = &mut self.cpp.evaluation;
        e.functions[e.function_count] = row;
        e.function_count += 1;
        self.cpp_replay(system, row.body.start, row.body.end, NONE)?;
        Ok(())
    }

    pub(crate) fn cpp_constexpr_variable(
        &mut self,
        system: &mut System,
        var_name: &[u8],
        ty: &[u8],
    ) -> Result<(), Error> {
        self.cpp.evaluation.folded = false;
        let s = self.cpp.evaluation.specifier;
        if (s != CONSTEXPR && s != CONSTINIT) || !self.is(b"=") {
            return Ok(());
        }
        let kind = self.integer_kind(system, ty)?;
        let is_array = super::declarations::find(ty, b"array<").is_some()
            || super::declarations::find(ty, b"(array ").is_some()
            || super::declarations::find(ty, b".array").is_some();
        let mut ty_canon = Line::new();
        self.canonical_types(ty, &mut ty_canon, 0);
        let mut ts_strip = ty_canon.get();
        while (ts_strip.starts_with(b"(const ") || ts_strip.starts_with(b"(volatile "))
            && ts_strip.ends_with(b")")
        {
            let pref = if ts_strip.starts_with(b"(const ") {
                7
            } else {
                10
            };
            ts_strip = &ts_strip[pref..ts_strip.len() - 1];
        }
        let struct_cls = if kind.is_none() && !is_array {
            self.cpp.class(ts_strip)
        } else {
            NONE
        };
        let is_auto = kind.is_none()
            && (super::declarations::find(ty, b"__auto_type").is_some()
                || super::declarations::find(ty, b"PermissionSet").is_some()
                || is_array
                || struct_cls != NONE);
        if kind.is_none() && !is_auto {
            return Ok(());
        }
        let start = self.cpp_record(system)?;
        self.advance(system)?;
        let first = self.cpp.last;
        let is_braced = self.is(b"{");
        let is_lambda = is_auto && !is_array && self.is(b"[");
        self.cpp_skip_until(system, b",", b";")?;
        let r = self.cpp_range(start);
        let mut is_iife = false;
        if is_lambda {
            let lam_range = Range {
                start: first,
                end: r.end,
            };
            let ldepth = self.cpp_replay(system, lam_range.start, lam_range.end, NONE)?;
            let mut parsed: Option<Constexpr> = None;
            if self.is(b"[") {
                let _ = self.advance(system);
                let _ = self.cpp_skip_until(system, b"]", b"]");
                let _ = self.advance(system);
                let mut row = Constexpr {
                    name: NO_NAME,
                    namespace: self.cpp.namespace,
                    params: [NO_NAME; PARAMS],
                    kinds: [Value {
                        v: 0,
                        bits: 0,
                        signed: false,
                    }; PARAMS],
                    count: 0,
                    result: Value {
                        v: 0,
                        bits: 0,
                        signed: false,
                    },
                    body: Range::new(),
                    ref_mask: 0,
                    is_void: true,
                    is_consteval: false,
                    str_mask: 0,
                    default_str: [0; 32],
                    default_str_len: 0,
                    mangled: [0; 128],
                    mangled_len: 0,
                };
                let mut ok = true;
                if self.is(b"(") {
                    let _ = self.advance(system);
                    if !self.is(b")") {
                        loop {
                            let mut is_ref = false;
                            let mut last_name = NO_NAME;
                            let mut pdepth = 0u32;
                            while self.t.kind != Kind::End && self.cpp.frame_count > ldepth {
                                if pdepth == 0 && (self.is(b",") || self.is(b")")) {
                                    break;
                                }
                                if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                                    pdepth += 1;
                                } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                                    pdepth = pdepth.saturating_sub(1);
                                } else if pdepth == 0 && self.is(b"&") {
                                    is_ref = true;
                                } else if pdepth == 0 && self.is_name() {
                                    let (pw, pn) = self.cpp_word();
                                    last_name = self.pp.intern(system, &pw[..pn])?;
                                }
                                let _ = self.advance(system);
                            }
                            if row.count < PARAMS && last_name != NO_NAME {
                                row.params[row.count] = last_name;
                                if is_ref && row.count < 32 {
                                    row.ref_mask |= 1u32 << row.count;
                                }
                                row.count += 1;
                            } else {
                                ok = false;
                            }
                            if !self.is(b",") {
                                break;
                            }
                            let _ = self.advance(system);
                        }
                    }
                    if self.is(b")") {
                        let _ = self.advance(system);
                    } else {
                        ok = false;
                    }
                }
                while ok
                    && !self.is(b"{")
                    && self.t.kind != Kind::End
                    && self.cpp.frame_count > ldepth
                {
                    if self.is(b"(") {
                        let _ = self.skip_balanced(system);
                    } else if self.is(b"[") {
                        let _ = self.advance(system);
                        let _ = self.cpp_skip_until(system, b"]", b"]");
                        let _ = self.advance(system);
                    } else {
                        let _ = self.advance(system);
                    }
                }
                if ok && self.is(b"{") {
                    let bstart = self.cpp_record(system)?;
                    if self.skip_balanced(system).is_ok() {
                        if self.is(b"(") && struct_cls != NONE {
                            is_iife = true;
                        } else {
                            row.body = self.cpp_range(bstart);
                            parsed = Some(row);
                        }
                    } else {
                        self.cpp_stop();
                    }
                }
            }
            self.cpp_abandon(system, ldepth)?;
            if !is_iife {
                if let Some(mut ce) = parsed
                    && !var_name.is_empty()
                {
                    let index = self.pp.intern(system, var_name)?;
                    let namespace = self.cpp.namespace;
                    ce.name = index;
                    ce.namespace = namespace;
                    let e = &mut self.cpp.evaluation;
                    let mut replaced = false;
                    let mut fi = e.function_count;
                    while fi > 0 {
                        fi -= 1;
                        if e.functions[fi].name == index && e.functions[fi].namespace == namespace {
                            e.functions[fi] = ce;
                            replaced = true;
                            break;
                        }
                    }
                    if !replaced && e.function_count < CONSTEXPRS {
                        e.functions[e.function_count] = ce;
                        e.function_count += 1;
                    }
                }
                self.cpp_replay(system, r.start, r.end, NONE)?;
                return Ok(());
            }
        }
        if struct_cls != NONE && is_braced {
            let init_range = Range {
                start: first,
                end: r.end,
            };
            if let Ok(Some(mut cs)) = self.cpp_eval_struct_in(system, struct_cls, init_range, NONE)
                && !var_name.is_empty()
            {
                cs.name = self.pp.intern(system, var_name)?;
                cs.owner = self.cpp.class;
                self.record_const_struct(cs);
            }
            self.cpp_replay(system, r.start, r.end, NONE)?;
            return Ok(());
        }
        if !((is_auto && !is_array && struct_cls == NONE) && is_braced) {
            let saved_frames = self.cpp.frame_count;
            let saved_floor = self.cpp.floor;
            let saved_t = self.t;
            let saved_spell = self.cpp_keep_spelling();
            let saved_out = self.mark();
            let saved_vars = self.cpp.variable_count;
            let saved_usings = self.cpp.using_count;
            let entered_scope = self.scope.enter(&self.t).is_ok();
            self.cpp.evaluation.last_struct = None;
            let eval_res = self.cpp_evaluate(
                system,
                Range {
                    start: first,
                    end: r.end,
                },
            );
            self.out.truncate(saved_out);
            self.cpp.variable_count = saved_vars;
            self.cpp.using_count = saved_usings;
            if entered_scope {
                let _ = self.scope.leave(system);
            }
            self.cpp.drop_typedefs(self.scope.depth);
            match eval_res {
                Ok(Some(v)) => {
                    if let Some(mut cs) = self.cpp.evaluation.last_struct {
                        if struct_cls != NONE && cs.class == NONE {
                            cs.class = struct_cls;
                        }
                        if (cs.class != NONE || cs.count > 0) && !var_name.is_empty() {
                            if cs.class != NONE {
                                let fc = self.cpp_class_field_count(cs.class);
                                if cs.count < fc && fc <= STRUCT_FIELDS {
                                    cs.count = fc;
                                }
                            }
                            cs.name = self.pp.intern(system, var_name)?;
                            cs.owner = self.cpp.class;
                            self.record_const_struct(cs);
                        }
                    }
                    if let Some(k) = kind {
                        self.cpp.evaluation.fold = convert(v.v, k.0, k.1);
                        self.cpp.evaluation.folded = true;
                        self.cpp.evaluation.non_scalar = false;
                    } else if struct_cls != NONE || self.cpp.evaluation.last_struct.is_some() {
                        self.cpp.evaluation.fold = v;
                        self.cpp.evaluation.folded = true;
                        self.cpp.evaluation.non_scalar = true;
                    } else if !is_iife {
                        self.cpp.evaluation.fold = v;
                        self.cpp.evaluation.folded = true;
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    if !is_auto {
                        return Err(e);
                    }
                    self.cpp.frame_count = saved_frames;
                    self.cpp.floor = saved_floor;
                    self.t = saved_t;
                    self.cpp_restore_spelling(&saved_spell);
                }
            }
        }
        self.cpp_replay(system, r.start, r.end, NONE)?;
        Ok(())
    }

    pub(crate) fn cpp_converted(
        &mut self,
        system: &mut System,
        v: Value,
        ty: &[u8],
    ) -> Result<Value, Error> {
        Ok(match self.integer_kind(system, ty)? {
            Some((1, _)) => Value::boolean(v.v != 0),
            Some((bits, signed)) => convert(v.v, bits, signed),
            None => v,
        })
    }

    fn cpp_emit_const_struct(
        &self,
        c: usize,
        cs: &ConstStruct,
        fi: &mut usize,
        out: &mut Line,
        depth: usize,
    ) -> bool {
        if depth > 8 || out.overflow {
            return false;
        }
        let cl = self.cpp.class_at(c);
        if cl.base_count > 1 || cl.union {
            return false;
        }
        out.put(b"(make ");
        out.put(cl.lisp());
        out.put(b" {");
        let mut wrote = 0usize;
        if cl.base != NONE {
            out.put(b":__base ");
            if !self.cpp_emit_const_struct(cl.base, cs, fi, out, depth + 1) {
                return false;
            }
            wrote += 1;
        }
        let mut mi = 0usize;
        while mi < self.cpp.member_count {
            let m = self.cpp.member_at(mi);
            if m.class == c && m.role == super::state::Role::Field && m.instance == NONE {
                if wrote > 0 {
                    out.put(b", ");
                }
                out.put(b":");
                out.put(m.name());
                out.put(b" ");
                if m.field_class != NONE && m.field_reach == super::state::Reach::Value {
                    if !self.cpp_emit_const_struct(m.field_class, cs, fi, out, depth + 1) {
                        return false;
                    }
                } else if m.field_reach == super::state::Reach::Plain
                    || m.field_reach == super::state::Reach::Value
                {
                    if *fi >= cs.count {
                        return false;
                    }
                    let fv = cs.fields[*fi];
                    *fi += 1;
                    if fv.bits == 1 {
                        out.put(if fv.v != 0 { b"true" } else { b"false" });
                    } else if fv.v < 0 {
                        out.put(b"(the int -");
                        out.number(fv.v.unsigned_abs() as u64);
                        out.put(b")");
                    } else if fv.v > i32::MAX as i128 {
                        out.put(b"(the unsigned ");
                        out.number(fv.v as u64);
                        out.put(b")");
                    } else {
                        out.put(b"(the int ");
                        out.number(fv.v as u64);
                        out.put(b")");
                    }
                } else {
                    return false;
                }
                wrote += 1;
            }
            mi += 1;
        }
        out.put(b"})");
        !out.overflow && wrote > 0
    }

    pub(crate) fn cpp_enum_distinct_entries(
        &self,
        tag_row: usize,
        names: &mut [[u8; 64]; 64],
        lens: &mut [usize; 64],
        vals: &mut [i128; 64],
    ) -> usize {
        let key = 0x4000_0000 | tag_row;
        let mut count = 0usize;
        let mut i = 0;
        while i < self.cpp.class_enumerator_count && count < 64 {
            let e = self.cpp.class_enum_at(i);
            if e.class == key && e.known {
                let mut dup = false;
                let mut j = 0;
                while j < count {
                    if vals[j] == e.value {
                        dup = true;
                        break;
                    }
                    j += 1;
                }
                if !dup {
                    let n = e.length.min(64);
                    names[count][..n].copy_from_slice(&e.name[..n]);
                    lens[count] = n;
                    vals[count] = e.value;
                    count += 1;
                }
            }
            i += 1;
        }
        count
    }

    pub(crate) fn cpp_enum_tag_from_lisp(&self, ty: &[u8]) -> usize {
        let mut t = ty;
        loop {
            if t.starts_with(b"(const ") && t.ends_with(b")") {
                t = &t[7..t.len() - 1];
            } else if t.starts_with(b"(volatile ") && t.ends_with(b")") {
                t = &t[10..t.len() - 1];
            } else {
                break;
            }
        }
        let mut i = 0;
        while i < self.cpp.tag_count {
            if self.cpp.tags[i].1 == b"enum." {
                let mut line = Line::new();
                self.cpp_tag_lisp(i, &mut line);
                if line.get() == t {
                    return i;
                }
            }
            i += 1;
        }
        NONE
    }

    pub(crate) fn cpp_enumerator_next(
        &mut self,
        system: &mut System,
        in_class_or_scoped: bool,
        name: &[u8],
    ) -> Result<(), Error> {
        if in_class_or_scoped {
            let k = self.cpp.class_enumerator_count;
            if k > 0 {
                let mut e = self.cpp.class_enum_at(k - 1);
                e.value = self.cpp.enum_next;
                e.known = self.cpp.enum_next_known;
                self.cpp.set_class_enum(k - 1, &e);
            }
            if self.cpp.scoped_enum == NONE
                && self.cpp.current_enum != NONE
                && name.len() <= super::state::NAME
            {
                let mut e2 = super::state::ClassEnumerator::new();
                e2.class = 0x4000_0000 | self.cpp.current_enum;
                e2.value = self.cpp.enum_next;
                e2.known = self.cpp.enum_next_known;
                super::state::keep(&mut e2.name, &mut e2.length, name);
                let _ = self.cpp.push_class_enum(&e2);
            }
        } else {
            if self.cpp.enum_next_known {
                let index = self.pp.intern(system, name)?;
                let ns = self.cpp.namespace;
                let depth = self.scope.depth;
                let val = Value::int(self.cpp.enum_next);
                let ev = &mut self.cpp.evaluation;
                if ev.constant_count < CONSTANTS {
                    ev.constants[ev.constant_count] = Constant {
                        name: index,
                        namespace: ns,
                        depth,
                        value: val,
                    };
                    ev.constant_count += 1;
                }
            }
            if self.cpp.current_enum != NONE && name.len() <= super::state::NAME {
                let mut e = super::state::ClassEnumerator::new();
                e.class = 0x4000_0000 | self.cpp.current_enum;
                e.value = self.cpp.enum_next;
                e.known = self.cpp.enum_next_known;
                super::state::keep(&mut e.name, &mut e.length, name);
                let _ = self.cpp.push_class_enum(&e);
            }
        }
        self.cpp.enum_next += 1;
        Ok(())
    }

    pub(crate) fn cpp_enumerator_value(
        &mut self,
        system: &mut System,
        in_class_or_scoped: bool,
        name: &[u8],
    ) -> Result<(), Error> {
        let start = self.cpp_record(system)?;
        self.advance(system)?;
        let first = self.cpp.last;
        self.cpp_skip_until(system, b",", b"}")?;
        let r = self.cpp_range(start);
        let v = self.cpp_evaluate(
            system,
            Range {
                start: first,
                end: r.end,
            },
        )?;
        self.cpp_replay(system, r.start, r.end, NONE)?;
        match v {
            Some(v) => {
                self.cpp.enum_next = v.v;
                self.cpp.enum_next_known = true;
            }
            None => self.cpp.enum_next_known = false,
        }
        self.cpp_enumerator_next(system, in_class_or_scoped, name)
    }

    pub(crate) fn cpp_eval_alignas(
        &mut self,
        system: &mut System,
        r: Range,
        row: usize,
    ) -> Result<Option<u32>, Error> {
        if r.end <= r.start {
            return Ok(None);
        }
        if self.cpp.recording {
            let mark = self.cpp.tokens()?.length();
            let instances = self.cpp.instance_count;
            let kept = self.cpp_suspend();
            let v = self.cpp_eval_alignas(system, r, row);
            self.cpp_resume(kept);
            let mut reached = false;
            let mut f = 0;
            while f < self.cpp.frame_count {
                let frame = self.cpp.frames[f];
                reached |= frame.at < frame.end && frame.end > mark;
                f += 1;
            }
            if !reached && self.cpp.instance_count == instances {
                self.cpp.tokens()?.truncate(mark);
            }
            return v;
        }
        let outer = self.cpp.evaluation.active;
        let specifier = self.cpp.evaluation.specifier;
        self.cpp.evaluation.active = true;
        self.cpp.evaluation.unknown = None;
        self.cpp.evaluation.non_scalar = false;
        if !outer {
            self.cpp.evaluation.steps = 0;
        }
        let was_end = self.t.kind == Kind::End;
        let saved_end_tok = self.t;
        let floor = self.cpp_bounded(system, r, row)?;
        let mine = self.cpp.floor;
        let mut ans: Option<u32> = None;
        if self.starts_type() {
            if let Ok(ty) = self.eval_type(system)
                && ty.length > 0
                && !ty.overflow
                && let Ok(Some((_, a))) = self.cpp_size(system, ty.get(), 0)
                && a > 0
                && a <= 4096
                && (a & (a - 1)) == 0
            {
                ans = Some(a as u32);
            }
        } else if let Ok(v) = self.eval_assignment(system, true)
            && self.cpp.evaluation.unknown.is_none()
            && v.v > 0
            && v.v <= 4096
            && (v.v & (v.v - 1)) == 0
        {
            ans = Some(v.v as u32);
        }
        self.cpp.floor = floor;
        if was_end {
            if self.cpp.frame_count > mine - 2 {
                self.cpp.frame_count = mine - 2;
            }
            self.t = saved_end_tok;
        } else {
            self.cpp_abandon(system, mine - 1)?;
        }
        self.cpp.evaluation.active = outer;
        self.cpp.evaluation.specifier = specifier;
        Ok(ans)
    }

    pub(crate) fn cpp_eval_struct_in(
        &mut self,
        system: &mut System,
        c: usize,
        r: Range,
        row: usize,
    ) -> Result<Option<ConstStruct>, Error> {
        if r.start >= r.end {
            return Ok(None);
        }
        if self.cpp.recording {
            let mark = self.cpp.tokens()?.length();
            let instances = self.cpp.instance_count;
            let kept = self.cpp_suspend();
            let v = self.cpp_eval_struct_in(system, c, r, row);
            self.cpp_resume(kept);
            let mut reached = false;
            let mut f = 0;
            while f < self.cpp.frame_count {
                let frame = self.cpp.frames[f];
                reached |= frame.at < frame.end && frame.end > mark;
                f += 1;
            }
            if !reached && self.cpp.instance_count == instances {
                self.cpp.tokens()?.truncate(mark);
            }
            return v;
        }
        let saved_active = self.cpp.evaluation.active;
        let saved_spec = self.cpp.evaluation.specifier;
        let saved_unknown = self.cpp.evaluation.unknown;
        let saved_last = self.cpp.evaluation.last_struct;
        let saved_steps = self.cpp.evaluation.steps;
        self.cpp.evaluation.active = true;
        self.cpp.evaluation.unknown = None;
        self.cpp.evaluation.last_struct = None;
        if !saved_active {
            self.cpp.evaluation.steps = 0;
        }
        let floor = self.cpp_bounded(system, r, row)?;
        let res = if self.is(b"{") {
            match self.eval_struct_brace(system, c, true) {
                Ok(cs) => Ok(Some(cs)),
                Err(e) => Err(e),
            }
        } else {
            match self.eval_assignment(system, true) {
                Ok(_) => Ok(self.cpp.evaluation.last_struct),
                Err(e) => Err(e),
            }
        };
        let end = self.cpp_bounded_end(system, floor, res.is_ok(), b"a structural NTTP");
        let end_ok = self.cpp.evaluation.unknown.is_none() && end.is_ok();
        self.cpp.evaluation.active = saved_active;
        self.cpp.evaluation.specifier = saved_spec;
        self.cpp.evaluation.unknown = saved_unknown;
        self.cpp.evaluation.last_struct = saved_last;
        self.cpp.evaluation.steps = saved_steps;
        if !end_ok {
            return Ok(None);
        }
        match res {
            Ok(Some(mut cs)) => {
                if cs.class == NONE {
                    cs.class = c;
                }
                let fc = self.cpp_class_field_count(c);
                if cs.count < fc && fc <= STRUCT_FIELDS {
                    cs.count = fc;
                }
                Ok(Some(cs))
            }
            _ => Ok(None),
        }
    }

    pub(crate) fn cpp_evaluate(
        &mut self,
        system: &mut System,
        r: Range,
    ) -> Result<Option<Value>, Error> {
        self.cpp_evaluate_in(system, r, NONE)
    }

    pub(crate) fn cpp_evaluate_in(
        &mut self,
        system: &mut System,
        r: Range,
        row: usize,
    ) -> Result<Option<Value>, Error> {
        if self.cpp.recording {
            let mark = self.cpp.tokens()?.length();
            let instances = self.cpp.instance_count;
            let kept = self.cpp_suspend();
            let v = self.cpp_evaluate_in(system, r, row);
            self.cpp_resume(kept);
            let mut reached = false;
            let mut f = 0;
            while f < self.cpp.frame_count {
                let frame = self.cpp.frames[f];
                reached |= frame.at < frame.end && frame.end > mark;
                f += 1;
            }
            if !reached && self.cpp.instance_count == instances {
                self.cpp.tokens()?.truncate(mark);
            }
            return v;
        }
        let outer = self.cpp.evaluation.active;
        let specifier = self.cpp.evaluation.specifier;
        self.cpp.evaluation.active = true;
        self.cpp.evaluation.unknown = None;
        self.cpp.evaluation.non_scalar = false;
        if !outer {
            self.cpp.evaluation.steps = 0;
        }
        let floor = self.cpp_bounded(system, r, row)?;
        let v = self.eval_assignment(system, true);
        let end = self.cpp_bounded_end(system, floor, v.is_ok(), b"a constant expression");
        self.cpp.evaluation.active = outer;
        self.cpp.evaluation.specifier = specifier;
        let v = v?;
        end?;
        if self.cpp.evaluation.unknown.is_some() {
            return Ok(None);
        }
        Ok(Some(v))
    }

    pub(crate) fn cpp_expression_template_in(&self, word: &[u8], within: usize) -> usize {
        let h = super::state::name_hash(word);
        let mut i = self.cpp.template_count;
        while i > 0 {
            i -= 1;
            if i < super::state::HASH_CAP && self.cpp.template_hashes[i] != h {
                continue;
            }
            let t = self.cpp.template_at(i);
            if (t.concept || t.variable)
                && t.primary == NONE
                && t.name() == word
                && self.eval_finds(t.namespace, 0, within)
            {
                return i;
            }
        }
        NONE
    }

    pub(crate) fn cpp_fold(
        &mut self,
        system: &mut System,
        name: &[u8],
        start: u64,
    ) -> Result<(), Error> {
        if self.cpp.evaluation.pending_lambda.is_some() {
            let index = self.pp.intern(system, name)?;
            let namespace = self.cpp.namespace;
            let e = &mut self.cpp.evaluation;
            if let Some(mut ce) = e.pending_lambda {
                e.pending_lambda = None;
                e.folded = false;
                e.non_scalar = false;
                ce.name = index;
                ce.namespace = namespace;
                let mut replaced = false;
                let mut fi = e.function_count;
                while fi > 0 {
                    fi -= 1;
                    if e.functions[fi].name == index && e.functions[fi].namespace == namespace {
                        e.functions[fi] = ce;
                        replaced = true;
                        break;
                    }
                }
                if !replaced && e.function_count < CONSTEXPRS {
                    e.functions[e.function_count] = ce;
                    e.function_count += 1;
                }
            }
            return Ok(());
        }
        if !self.cpp.evaluation.folded {
            return Ok(());
        }
        self.cpp.evaluation.folded = false;
        let non_scalar = self.cpp.evaluation.non_scalar;
        self.cpp.evaluation.non_scalar = false;
        let v = self.cpp.evaluation.fold;
        if !non_scalar {
            self.out.truncate(start);
            let mut line = Line::new();
            if v.bits == 1 {
                line.put(if v.v != 0 { b"true" } else { b"false" });
            } else if v.v < 0 {
                line.put(b"-");
                line.number((-v.v) as u64);
            } else if !v.signed && v.bits == 32 && v.v > i32::MAX as i128 {
                line.put(b"(the unsigned ");
                line.number(v.v as u64);
                line.put(b")");
            } else {
                line.number(v.v as u64);
            }
            self.write(system, line.get())?;
        } else if (self.scope.depth == 0
            || self.cpp.evaluation.specifier == CONSTEXPR
            || self.cpp.evaluation.specifier == CONSTINIT)
            && self.cpp.evaluation.last_array_len == 0
        {
            let mut cs_opt = None;
            if let Ok(id) = self.pp.intern(system, name) {
                cs_opt = self.lookup_const_struct(id, self.cpp.class);
            }
            if cs_opt.is_none() {
                cs_opt = self.cpp.evaluation.last_struct;
            }
            if let Some(cs) = cs_opt
                && cs.class != NONE
                && cs.count > 0
            {
                let mut first_byte = [0u8; 1];
                let has_first = self.out.copy(system, start, &mut first_byte).unwrap_or(0) == 1;
                if !has_first || first_byte[0] != b'[' {
                    let mut line = Line::new();
                    let mut fi = 0usize;
                    if self.cpp_emit_const_struct(cs.class, &cs, &mut fi, &mut line, 0)
                        && fi == cs.count
                        && !line.overflow
                    {
                        self.out.truncate(start);
                        if self.cpp.full_count > 0
                            && self.cpp.fulls[self.cpp.full_count - 1].at == start
                        {
                            let f = self.cpp.fulls[self.cpp.full_count - 1];
                            self.cpp.temp_count = f.first;
                            if self.scope.depth == 0 {
                                self.cpp.full_count -= 1;
                            }
                        }
                        self.cpp.operand.at = u64::MAX;
                        self.write(system, line.get())?;
                    }
                }
            }
        }
        let e = &mut self.cpp.evaluation;
        if e.constant_count == CONSTANTS {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"too many `constexpr` variables in scope (CONSTANTS)"],
            ));
        }
        let index = self.pp.intern(system, name)?;
        let depth = self.scope.depth;
        let namespace = self.cpp.namespace;
        let e = &mut self.cpp.evaluation;
        if let Some(mut ce) = e.pending_lambda {
            e.pending_lambda = None;
            ce.name = index;
            ce.namespace = namespace;
            let mut replaced = false;
            let mut fi = e.function_count;
            while fi > 0 {
                fi -= 1;
                if e.functions[fi].name == index && e.functions[fi].namespace == namespace {
                    e.functions[fi] = ce;
                    replaced = true;
                    break;
                }
            }
            if !replaced && e.function_count < CONSTEXPRS {
                e.functions[e.function_count] = ce;
                e.function_count += 1;
            }
        }
        if non_scalar && e.last_array_len > 0 {
            let mut ai = e.const_array_count;
            let mut replaced = false;
            while ai > 0 {
                ai -= 1;
                if e.const_arrays[ai].0 == index {
                    e.const_arrays[ai] = (index, e.last_array, e.last_array_len);
                    e.const_array_classes[ai] = e.last_array_class;
                    replaced = true;
                    break;
                }
            }
            if !replaced && e.const_array_count < e.const_arrays.len() {
                let ca = e.const_array_count;
                e.const_arrays[ca] = (index, e.last_array, e.last_array_len);
                e.const_array_classes[ca] = e.last_array_class;
                e.const_array_count = ca + 1;
            }
            e.last_array_len = 0;
            e.last_array_class = NONE;
        }
        e.constants[e.constant_count] = Constant {
            name: index,
            namespace,
            depth,
            value: v,
        };
        e.constant_count += 1;
        Ok(())
    }

    fn cpp_is_bitpack(&self, c: usize) -> bool {
        let mut cur = c;
        let mut steps = 0usize;
        while cur != NONE && steps < 16 {
            let cl = self.cpp.class_at(cur);
            if cl.name() == b"Bitpack" {
                return true;
            }
            cur = cl.base;
            steps += 1;
        }
        false
    }

    pub(crate) fn cpp_is_enum_lisp(&self, t: &[u8]) -> bool {
        self.cpp_enum_tag_from_lisp(t) != NONE
    }

    fn cpp_pointer_bytes(&mut self, system: &mut System) -> Result<u64, Error> {
        let pure = self.pp.lookup(system, b"__CHERI_PURE_CAPABILITY__")?;
        if pure != NO_NAME && self.pp.macros.find(system, pure)?.is_some() {
            let cheriot = self.pp.lookup(system, b"__CHERIOT__")?;
            let small = cheriot != NO_NAME && self.pp.macros.find(system, cheriot)?.is_some();
            return Ok(if small { 8 } else { 16 });
        }
        Ok(if self.long64 { 8 } else { 4 })
    }

    fn cpp_size(
        &mut self,
        system: &mut System,
        ty: &[u8],
        nesting: usize,
    ) -> Result<Option<(u64, u64)>, Error> {
        if nesting == NESTING {
            return Ok(None);
        }
        let mut l = Lisp::new();
        let n = match self.cpp_type_node(ty, &mut l) {
            Some(n) => n,
            None => return Ok(None),
        };
        if l.shape(n) == Shape::Atom {
            let t = l.bytes(n);
            if t.starts_with(b"enum.") || self.cpp_is_enum_lisp(t) {
                let bare = t.strip_prefix(b"enum.").unwrap_or(t);
                let mut found = (0u64, 0u64);
                let mut ti = self.cpp.tag_count;
                while ti > 0 {
                    ti -= 1;
                    if self.cpp.tags[ti].1 == b"enum." {
                        let mut lisp = Line::new();
                        self.cpp_tag_lisp(ti, &mut lisp);
                        let tag_name = &self.cpp.tags[ti].0[..self.cpp.tags[ti].2];
                        if lisp.get() == t || tag_name == bare || tag_name == t {
                            found = self.cpp.tag_underlying[ti];
                            if found.1 > found.0 {
                                break;
                            }
                        }
                    }
                }
                if found.1 > found.0 {
                    let mut u = Line::new();
                    self.cpp_get(system, found, &mut u)?;
                    return self.cpp_size(system, u.get(), nesting + 1);
                }
                return Ok(Some((4, 4)));
            }
            if let Some((bits, _)) = self.scalar_kind(t) {
                let b = if bits == 1 { 1 } else { bits as u64 / 8 };
                return Ok(Some((b, b)));
            }
            match t {
                b"float" => return Ok(Some((4, 4))),
                b"double" => return Ok(Some((8, 8))),
                b"long-double" => return Ok(Some((16, 16))),
                _ => {}
            }
            let c = self.cpp.class(t);
            if c == NONE || !self.cpp.class_at(c).complete {
                return Ok(None);
            }
            return self.cpp_class_size(system, c, nesting);
        }
        if l.is(n, b"ptr") || l.is(n, b"own") || l.is(n, b"lease") {
            let p = self.cpp_pointer_bytes(system)?;
            return Ok(Some((p, p)));
        }
        if l.is(n, b"array") {
            let e = l.nth(n, 1);
            let k = l.nth(n, 2);
            if e == NIL || k == NIL {
                return Ok(None);
            }
            let kn = if l.is(k, b"the") && l.nth(k, 2) != NIL {
                l.nth(k, 2)
            } else {
                k
            };
            let count = match Literal::integer(l.bytes(kn)) {
                Some(i) => i.value,
                None => return Ok(None),
            };
            let mut et = Line::new();
            et.put(l.bytes(e));
            return Ok(match self.cpp_size(system, et.get(), nesting + 1)? {
                Some((s, a)) => Some((s * count, a)),
                None => None,
            });
        }
        Ok(None)
    }

    fn cpp_skip_balanced(&mut self, system: &mut System) -> Result<(), Error> {
        if !self.is(b"{") {
            return Err(self.expected(b"`{`"));
        }
        self.advance(system)?;
        self.cpp_skip_until(system, b"}", b"}")?;
        self.advance(system)
    }

    fn cpp_skip_statement(&mut self, system: &mut System) -> Result<(), Error> {
        if self.is(b"{") {
            return self.cpp_skip_balanced(system);
        }
        if self.is_keyword(Keyword::If)
            || self.is_keyword(Keyword::While)
            || self.is_keyword(Keyword::For)
            || self.is_keyword(Keyword::Switch)
        {
            let iff = self.is_keyword(Keyword::If);
            self.advance(system)?;
            if self.cpp_is(b"constexpr") {
                self.advance(system)?;
            }
            self.expect(system, b"(")?;
            self.cpp_skip_until(system, b")", b")")?;
            self.advance(system)?;
            self.cpp_skip_statement(system)?;
            if iff && self.is_keyword(Keyword::Else) {
                self.advance(system)?;
                self.cpp_skip_statement(system)?;
            }
            return Ok(());
        }
        if self.is_keyword(Keyword::Do) {
            self.advance(system)?;
            self.cpp_skip_statement(system)?;
            self.cpp_skip_until(system, b";", b";")?;
            return self.advance(system);
        }
        self.cpp_skip_until(system, b";", b";")?;
        self.advance(system)
    }

    pub(crate) fn cpp_skip_until(
        &mut self,
        system: &mut System,
        a: &[u8],
        b: &[u8],
    ) -> Result<(), Error> {
        let mut depth = 0usize;
        let mut angles = 0usize;
        let mut prev_template = false;
        loop {
            if self.t.kind == Kind::End {
                return Err(self.expected(b"the end of a constant expression"));
            }
            if depth == 0 {
                if self.is(b";") && (a == b";" || b == b";") {
                    return Ok(());
                }
                if angles == 0 && (self.is(a) || self.is(b)) {
                    return Ok(());
                }
            }
            let is_tmpl_head = self.t.kind == Kind::TypedefName
                || (self.t.kind == Kind::Identifier
                    && (self.cpp.class_template(self.text()) != NONE
                        || self.cpp.variable_template(self.text()) != NONE
                        || self.cpp.concept(self.text()) != NONE
                        || self.cpp_is_poisoned(self.text())
                        || self.cpp.is_left_out_any(self.text())));
            if self.is(b"[[") {
                depth += 2;
            } else if self.is(b"]]") {
                depth = depth.saturating_sub(2);
            } else if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                if depth == 0 {
                    return Err(self.expected(b"the end of a constant expression"));
                }
                depth -= 1;
            } else if depth == 0 && self.is(b"<") && (angles > 0 || prev_template) {
                angles += 1;
            } else if depth == 0 && angles > 0 && self.is(b">") {
                angles -= 1;
            } else if depth == 0 && angles > 0 && self.is(b">>") {
                angles = angles.saturating_sub(2);
            }
            prev_template = is_tmpl_head;
            self.advance(system)?;
        }
    }

    pub(crate) fn cpp_specifier_entry(&self, line: &mut Line) {
        let word: &[u8] = match self.cpp.evaluation.specifier {
            CONSTEXPR => b"constexpr",
            CONSTEVAL => b"consteval",
            CONSTINIT => b"constinit",
            _ => return,
        };
        line.put(b", :cpp/constexpr \"");
        line.put(word);
        line.put(b"\"");
    }

    fn cpp_type_node(&self, ty: &[u8], l: &mut Lisp) -> Option<usize> {
        let mut c = Line::new();
        self.canonical_types(ty, &mut c, 0);
        if c.overflow {
            return None;
        }
        let mut n = l.read(c.get())?;
        while l.is(n, b"const") || l.is(n, b"volatile") {
            n = l.nth(n, 1);
            if n == NIL {
                return None;
            }
        }
        Some(n)
    }

    fn cpp_unknown(&self, what: &[u8]) -> Error {
        let why: &[u8] = match self.cpp.evaluation.unknown {
            Some(w) => w,
            None => b"something not constant",
        };
        Error::at(
            b"X005",
            &self.t,
            &[
                what,
                b" that needs ",
                why,
                b" is not in the covered C++ subset (specification section 11.4)",
            ],
        )
    }

    pub(crate) fn cpp_value_in(
        &mut self,
        system: &mut System,
        v: Value,
        ty: &[u8],
    ) -> Result<i128, Error> {
        Ok(match self.integer_kind(system, ty)? {
            Some((bits, signed)) => convert(v.v, bits, signed).v,
            None => v.v,
        })
    }

    pub(crate) fn eval_assignment(
        &mut self,
        system: &mut System,
        live: bool,
    ) -> Result<Value, Error> {
        self.cpp.evaluation.place = NONE;
        self.cpp.evaluation.field_place = (NO_NAME, NONE);
        let v = self.eval_conditional(system, live)?;
        let place = self.cpp.evaluation.place;
        let lhs_struct = self.cpp.evaluation.last_struct;
        let lhs_field = self.cpp.evaluation.field_place;
        let mut op = NONE;
        let mut i = 0;
        while i < ASSIGNMENTS.len() {
            if self.is(ASSIGNMENTS[i].0) {
                op = i;
            }
            i += 1;
        }
        if op == NONE {
            return Ok(v);
        }
        self.advance(system)?;
        self.cpp.evaluation.last_struct = None;
        let r = self.eval_assignment(system, live)?;
        let rhs_struct = self.cpp.evaluation.last_struct;
        self.cpp.evaluation.place = NONE;
        self.cpp.evaluation.field_place = (NO_NAME, NONE);
        if !live {
            return Ok(r);
        }
        if let Some(ps) = lhs_struct
            && ps.is_proxy
            && ASSIGNMENTS[op].1 == 0
        {
            let min = ps.fields[1].v as u32;
            let max = ps.fields[2].v as u32;
            let width = max.saturating_sub(min) + 1;
            let vmask: i128 = if width >= 64 {
                !0u64 as i128
            } else {
                (1i128 << width) - 1
            };
            let fmask = vmask << min;
            let rhs_v = if let Some(rs) = rhs_struct
                && rs.count > 0
            {
                rs.fields[0].v
            } else {
                r.v
            };
            let new_storage = (ps.fields[0].v & !fmask) | ((rhs_v & vmask) << min);
            let new_val = Value {
                v: new_storage,
                bits: 32,
                signed: false,
            };
            self.write_back_bitpack(ps.parent_var, ps.parent_field, new_val);
            return Ok(Value {
                v: rhs_v & vmask,
                bits: 32,
                signed: false,
            });
        }
        if lhs_field.0 != NO_NAME && lhs_field.1 != NONE && ASSIGNMENTS[op].1 == 0 {
            self.write_back_bitpack(lhs_field.0, lhs_field.1, r);
            return Ok(r);
        }
        if place == NONE {
            self.eval_unknown(b"assignment through non-local lvalue in constant evaluation");
            return Ok(r);
        }
        let old = self.cpp.evaluation.locals[place].value;
        let new = if ASSIGNMENTS[op].1 == 0 {
            r
        } else {
            self.combine(ASSIGNMENTS[op].1, old, r)?
        };
        let new = convert(new.v, old.bits, old.signed);
        self.cpp.evaluation.locals[place].value = new;
        if let Some(mut rs) = rhs_struct {
            rs.name = self.cpp.evaluation.locals[place].name;
            rs.owner = NONE;
            self.record_const_struct(rs);
        }
        Ok(new)
    }

    fn eval_binary(
        &mut self,
        system: &mut System,
        live: bool,
        level: usize,
    ) -> Result<Value, Error> {
        if level == LEVELS {
            return self.eval_unary(system, live);
        }
        self.cpp.evaluation.last_struct = None;
        let mut a = self.eval_binary(system, live, level + 1)?;
        loop {
            let mut op = self.binary_operator(level);
            if op == 0 {
                return Ok(a);
            }
            let left_struct = self.cpp.evaluation.last_struct;
            self.advance(system)?;
            if op == LE && self.is(b">") {
                op = SPACESHIP;
                self.advance(system)?;
            }
            let right = live
                && match op {
                    OR => !a.truth(),
                    AND => a.truth(),
                    _ => true,
                };
            self.cpp.evaluation.last_struct = None;
            let b = self.eval_binary(system, right, level + 1)?;
            let right_struct = self.cpp.evaluation.last_struct;
            if live {
                if (op == EQ || op == NE)
                    && let (Some(ls), Some(rs)) = (left_struct, right_struct)
                    && !ls.is_proxy
                    && !rs.is_proxy
                {
                    let mut eq = ls.count == rs.count;
                    let mut fi = 0usize;
                    while eq && fi < ls.count {
                        if ls.fields[fi].v != rs.fields[fi].v {
                            eq = false;
                        }
                        fi += 1;
                    }
                    a = Value::boolean(if op == EQ { eq } else { !eq });
                    self.cpp.evaluation.last_struct = None;
                } else {
                    a = match op {
                        OR => Value::boolean(a.truth() || b.truth()),
                        AND => Value::boolean(a.truth() && b.truth()),
                        _ => self.combine(op, a, b)?,
                    };
                    self.cpp.evaluation.last_struct = None;
                }
            }
            self.cpp.evaluation.place = NONE;
        }
    }

    fn eval_bitpack_accessor_info(
        &mut self,
        system: &mut System,
        cls: usize,
        method: &[u8],
    ) -> Result<Option<(u8, u8, usize)>, Error> {
        let (mk, _) = self.cpp.member(cls, method);
        if mk == NONE {
            return Ok(None);
        }
        let mem = self.cpp.member_at(mk);
        if mem.role != Role::Method || mem.body.1 <= mem.body.0 {
            return Ok(None);
        }
        let saved_class = self.cpp.class;
        self.cpp.class = mem.class;
        let floor = self.cpp_bounded(
            system,
            Range {
                start: mem.body.0,
                end: mem.body.1,
            },
            mem.instance,
        )?;
        let mut info: Option<(u8, u8, usize)> = None;
        let mut ok = true;
        while self.t.kind != Kind::End {
            if self.cpp_is(b"member") {
                if self.advance(system).is_err() {
                    ok = false;
                    break;
                }
                if self.is(b"<") {
                    if self.advance(system).is_err() {
                        ok = false;
                        break;
                    }
                    let fty = match self.eval_type(system) {
                        Ok(t) => t,
                        Err(_) => {
                            ok = false;
                            break;
                        }
                    };
                    let mut fcanon = Line::new();
                    self.canonical_types(fty.get(), &mut fcanon, 0);
                    let fcls = {
                        let c1 = self.cpp.class(fty.get());
                        if c1 != NONE {
                            c1
                        } else {
                            self.cpp.class(fcanon.get())
                        }
                    };
                    if self.is(b",") {
                        if self.advance(system).is_err() {
                            ok = false;
                            break;
                        }
                        if self.is(b"{") {
                            if self.advance(system).is_err() {
                                ok = false;
                                break;
                            }
                            let min = match self.eval_assignment(system, true) {
                                Ok(v) => v,
                                Err(_) => {
                                    ok = false;
                                    break;
                                }
                            };
                            if self.expect(system, b",").is_err() {
                                ok = false;
                                break;
                            }
                            let max = match self.eval_assignment(system, true) {
                                Ok(v) => v,
                                Err(_) => {
                                    ok = false;
                                    break;
                                }
                            };
                            info = Some((min.v as u8, max.v as u8, fcls));
                            break;
                        }
                    }
                }
                continue;
            }
            if self.is_name() {
                let (w, n) = self.cpp_word();
                let td = self.cpp.member_typedef_visible(mem.class, &w[..n]);
                if td != NONE {
                    let mut tbuf = [0u8; super::state::TYPE];
                    let tl = self.cpp.typedef_type(td, &mut tbuf);
                    let ffield_cls = self.cpp.class(&tbuf[..tl]);
                    if ffield_cls != NONE
                        && let Ok(info_id) = self.pp.intern(system, b"Info")
                        && let Some(ics) = self.lookup_const_struct(info_id, ffield_cls)
                        && ics.count >= 2
                    {
                        let t_td = self.cpp.member_typedef_visible(ffield_cls, b"Type");
                        let fcls = if t_td != NONE {
                            let mut tb = [0u8; super::state::TYPE];
                            let tbl = self.cpp.typedef_type(t_td, &mut tb);
                            self.cpp.class(&tb[..tbl])
                        } else {
                            NONE
                        };
                        info = Some((ics.fields[0].v as u8, ics.fields[1].v as u8, fcls));
                        break;
                    }
                }
            }
            if self.advance(system).is_err() {
                ok = false;
                break;
            }
        }
        while ok && self.t.kind != Kind::End {
            if self.advance(system).is_err() {
                ok = false;
                break;
            }
        }
        let _ = self.cpp_bounded_end(system, floor, ok, b"bitpack accessor");
        self.cpp.class = saved_class;
        Ok(info)
    }

    fn eval_bitpack_field_info(
        &mut self,
        system: &mut System,
        cls: usize,
        type_lisp: &[u8],
    ) -> Result<Option<(u8, u8)>, Error> {
        let mut want = Line::new();
        self.canonical_types(type_lisp, &mut want, 0);
        let mut chosen = NONE;
        let mut cur_c = cls;
        let mut steps = 0usize;
        while cur_c != NONE && steps < 16 && chosen == NONE {
            let mut ti = self.cpp.template_count;
            while ti > 0 {
                ti -= 1;
                let s = self.cpp.template_at(ti);
                if s.owner == cur_c && s.specialises != NONE && s.name() == b"field_info_for_type" {
                    let mut pat_c = Line::new();
                    self.canonical_types(s.pattern(), &mut pat_c, 0);
                    if !want.overflow && !pat_c.overflow && want.get() == pat_c.get() {
                        chosen = ti;
                        break;
                    }
                }
            }
            cur_c = self.cpp.class_at(cur_c).base;
            steps += 1;
        }
        if chosen == NONE {
            return Ok(None);
        }
        let spec = self.cpp.template_at(chosen);
        if spec.tokens.start >= spec.tokens.end {
            return Ok(None);
        }
        let saved_class = self.cpp.class;
        let saved_locals = self.cpp.evaluation.local_count;
        let saved_returned = self.cpp.evaluation.returned;
        let saved_last = self.cpp.evaluation.last_struct;
        self.cpp.class = spec.owner;
        self.cpp.evaluation.returned = Value::int(0);
        self.cpp.evaluation.last_struct = None;
        let floor = self.cpp_bounded(system, spec.tokens, NONE)?;
        while !self.is(b"{") && !self.is(b";") && self.t.kind != Kind::End {
            self.advance(system)?;
        }
        let res = if self.is(b"{") {
            let r = self.eval_statement(system, true);
            while self.is(b";") {
                let _ = self.advance(system);
            }
            r
        } else {
            Ok(Flow::Normal)
        };
        let _ = self.cpp_bounded_end(system, floor, res.is_ok(), b"field_info_for_type");
        let got = self.cpp.evaluation.last_struct;
        self.cpp.class = saved_class;
        self.cpp.evaluation.local_count = saved_locals;
        self.cpp.evaluation.returned = saved_returned;
        self.cpp.evaluation.last_struct = saved_last;
        if let Some(cs) = got
            && cs.count >= 2
        {
            return Ok(Some((cs.fields[0].v as u8, cs.fields[1].v as u8)));
        }
        Ok(None)
    }

    fn eval_call(&mut self, system: &mut System, live: bool, f: usize) -> Result<Value, Error> {
        let row = self.cpp.evaluation.functions[f];
        self.eval_call_row(system, live, row, NONE, NONE)
    }

    fn eval_call_row(
        &mut self,
        system: &mut System,
        live: bool,
        row: Constexpr,
        class: usize,
        instance: usize,
    ) -> Result<Value, Error> {
        self.advance(system)?;
        let mut args = [Value::int(0); PARAMS];
        let mut arg_places = [NONE; PARAMS];
        let mut init_vals = [Value::int(0); 32];
        let mut init_len = 0usize;
        let mut init_arg_idx = NONE;
        let mut str_arg = [0u8; 64];
        let mut str_arg_len = 0usize;
        let mut str_arg_idx = NONE;
        let mut n = 0;
        if !self.is(b")") {
            loop {
                if self.is(b"{") {
                    self.advance(system)?;
                    init_arg_idx = n;
                    init_len = 0;
                    while !self.is(b"}") && self.t.kind != Kind::End {
                        let elem = self.eval_assignment(system, live)?;
                        if init_len < 32 {
                            init_vals[init_len] = elem;
                            init_len += 1;
                        }
                        if self.is(b",") {
                            self.advance(system)?;
                        }
                    }
                    self.expect(system, b"}")?;
                    if n < PARAMS {
                        args[n] = Value::int(0);
                    }
                } else if self.t.kind == Kind::StringLiteral
                    && n < 32
                    && (row.str_mask & (1u32 << n)) != 0
                {
                    str_arg_idx = n;
                    str_arg_len = 0;
                    while self.t.kind == Kind::StringLiteral {
                        let raw = self.text();
                        if raw.len() >= 2 && raw[0] == b'"' && raw[raw.len() - 1] == b'"' {
                            let inner = &raw[1..raw.len() - 1];
                            let mut j = 0usize;
                            while j < inner.len() && str_arg_len < str_arg.len() {
                                str_arg[str_arg_len] = inner[j];
                                str_arg_len += 1;
                                j += 1;
                            }
                        }
                        self.advance(system)?;
                    }
                    if n < PARAMS {
                        args[n] = Value {
                            v: STR_PTR_BASE,
                            bits: 64,
                            signed: false,
                        };
                    }
                } else {
                    let a = self.eval_assignment(system, live)?;
                    if n < PARAMS {
                        args[n] = a;
                        arg_places[n] = self.cpp.evaluation.place;
                    }
                }
                n += 1;
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
            }
        }
        self.expect(system, b")")?;
        self.cpp.evaluation.place = NONE;
        if !live {
            return Ok(Value::int(0));
        }
        if n < row.count && n < 32 && (row.str_mask & (1u32 << n)) != 0 && row.default_str_len > 0 {
            str_arg_idx = n;
            str_arg_len = row.default_str_len.min(str_arg.len());
            str_arg[..str_arg_len].copy_from_slice(&row.default_str[..str_arg_len]);
            if n < PARAMS {
                args[n] = Value {
                    v: STR_PTR_BASE,
                    bits: 64,
                    signed: false,
                };
            }
            n += 1;
        }
        if n != row.count {
            return Err(Error::at(
                b"X006",
                &self.t,
                &[b"a `constexpr` function called with the wrong number of arguments"],
            ));
        }
        if self.cpp.evaluation.calls == CALLS {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"`constexpr` calls nested too deeply (CALLS)"],
            ));
        }
        let mark = self.cpp.evaluation.local_count;
        if mark + n > LOCALS {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"too many locals in constant evaluation (LOCALS)"],
            ));
        }
        let mut i = 0;
        while i < n {
            let k = row.kinds[i];
            self.cpp.evaluation.locals[mark + i] = Local {
                name: row.params[i],
                value: if k.bits == 0 {
                    args[i]
                } else {
                    convert(args[i].v, k.bits, k.signed)
                },
            };
            i += 1;
        }
        let saved_il_param = self.cpp.evaluation.init_list_param;
        let saved_il_vals = self.cpp.evaluation.init_list_vals;
        let saved_il_len = self.cpp.evaluation.init_list_len;
        let saved_str_param = self.cpp.evaluation.str_param;
        let saved_str_buf = self.cpp.evaluation.str_buf;
        let saved_str_len = self.cpp.evaluation.str_len;
        if init_arg_idx < n {
            self.cpp.evaluation.init_list_param = row.params[init_arg_idx];
            self.cpp.evaluation.init_list_vals = init_vals;
            self.cpp.evaluation.init_list_len = init_len;
        }
        if str_arg_idx < n {
            self.cpp.evaluation.str_param = row.params[str_arg_idx];
            self.cpp.evaluation.str_buf = str_arg;
            self.cpp.evaluation.str_len = str_arg_len;
        }
        self.cpp.evaluation.local_count = mark + n;
        self.cpp.evaluation.calls += 1;
        self.eval_step()?;
        self.cpp_replay(system, row.body.start, row.body.end, instance)?;
        let here = self.cpp.namespace;
        let saved_class = self.cpp.class;
        self.cpp.namespace = row.namespace;
        if class != NONE {
            self.cpp.class = class;
        }
        let flow = self.eval_compound(system, true);
        self.cpp.namespace = here;
        self.cpp.class = saved_class;
        self.cpp.evaluation.init_list_param = saved_il_param;
        self.cpp.evaluation.init_list_vals = saved_il_vals;
        self.cpp.evaluation.init_list_len = saved_il_len;
        self.cpp.evaluation.str_param = saved_str_param;
        self.cpp.evaluation.str_buf = saved_str_buf;
        self.cpp.evaluation.str_len = saved_str_len;
        let flow = flow?;
        let mut ri = 0;
        while ri < n && ri < 32 {
            if (row.ref_mask & (1u32 << ri)) != 0 && arg_places[ri] != NONE && arg_places[ri] < mark
            {
                self.cpp.evaluation.locals[arg_places[ri]].value =
                    self.cpp.evaluation.locals[mark + ri].value;
            }
            ri += 1;
        }
        self.cpp.evaluation.calls -= 1;
        self.cpp.evaluation.local_count = mark;
        self.cpp.evaluation.place = NONE;
        if flow != Flow::Return {
            if row.is_void {
                return Ok(Value::int(0));
            }
            return Err(Error::at(
                b"X006",
                &self.t,
                &[b"a `constexpr` function ended without returning a value"],
            ));
        }
        let r = self.cpp.evaluation.returned;
        if row.result.bits == 0 {
            Ok(r)
        } else {
            Ok(convert(r.v, row.result.bits, row.result.signed))
        }
    }

    fn eval_cast(
        &mut self,
        system: &mut System,
        t: &[u8],
        v: Value,
        live: bool,
    ) -> Result<Value, Error> {
        self.cpp.evaluation.place = NONE;
        if !live {
            return Ok(v);
        }
        if t == b"void" {
            return Ok(Value::int(0));
        }
        match self.integer_kind(system, t)? {
            Some((bits, signed)) => {
                self.cpp.evaluation.last_struct = None;
                Ok(convert(v.v, bits, signed))
            }
            None => {
                let mut canon = Line::new();
                self.canonical_types(t, &mut canon, 0);
                let mut s = canon.get();
                loop {
                    if s.starts_with(b"(const ") && s.ends_with(b")") {
                        s = &s[7..s.len() - 1];
                    } else if s.starts_with(b"(volatile ") && s.ends_with(b")") {
                        s = &s[10..s.len() - 1];
                    } else if s.starts_with(b"(lease read ") && s.ends_with(b")") {
                        s = &s[12..s.len() - 1];
                    } else if s.starts_with(b"(lease write ") && s.ends_with(b")") {
                        s = &s[13..s.len() - 1];
                    } else if s.starts_with(b"(rref ") && s.ends_with(b")") {
                        s = &s[6..s.len() - 1];
                    } else {
                        break;
                    }
                }
                let cls = self.cpp.class(s);
                if cls != NONE {
                    if let Some(existing) = self.cpp.evaluation.last_struct
                        && existing.class == cls
                    {
                        self.cpp.evaluation.last_struct = Some(existing);
                        self.cpp.evaluation.non_scalar = true;
                        return Ok(v);
                    }
                    let mut cs = ConstStruct::empty();
                    cs.class = cls;
                    let fc = self.cpp_class_field_count(cls);
                    cs.count = if fc > 0 { fc.min(STRUCT_FIELDS) } else { 1 };
                    cs.fields[0] = v;
                    self.cpp.evaluation.last_struct = Some(cs);
                    self.cpp.evaluation.non_scalar = true;
                    return Ok(v);
                }
                self.eval_unknown(b"a conversion to a type that is not an integer");
                Ok(v)
            }
        }
    }

    fn eval_cast_ahead(&mut self, system: &mut System) -> Result<bool, Error> {
        if !self.starts_type_ahead(system)? {
            return Ok(false);
        }
        let start = self.cpp_record(system)?;
        let mut is_cast = true;
        let mut depth = 0u32;
        let mut angles = 0u32;
        let mut after_colons = false;
        while self.t.kind != Kind::End {
            if depth == 0 && angles == 0 && self.is(b")") {
                break;
            }
            if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
                after_colons = false;
            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                depth = depth.saturating_sub(1);
                after_colons = false;
            } else if depth == 0 && self.is(b"<") {
                angles += 1;
                after_colons = false;
            } else if depth == 0 && angles > 0 && self.is(b">") {
                angles -= 1;
                after_colons = false;
            } else if depth == 0 && angles > 0 && self.is(b">>") {
                angles = angles.saturating_sub(2);
                after_colons = false;
            } else if depth == 0 && angles == 0 {
                if self.is(b"&&")
                    || self.is(b"||")
                    || self.is(b"==")
                    || self.is(b"!=")
                    || self.is(b"<=")
                    || self.is(b">=")
                    || self.is(b"+")
                    || self.is(b"-")
                    || self.is(b"/")
                    || self.is(b"%")
                    || self.is(b"?")
                    || self.is(b"|")
                    || self.is(b"^")
                    || self.is(b",")
                    || self.is(b"<<")
                {
                    is_cast = false;
                    break;
                }
                if self.is(b":") {
                    self.advance(system)?;
                    if self.is(b":") {
                        after_colons = true;
                        self.advance(system)?;
                        continue;
                    }
                    is_cast = false;
                    break;
                }
                if after_colons && self.is_name() && self.text() == b"value" {
                    is_cast = false;
                    break;
                }
                after_colons = false;
            }
            self.advance(system)?;
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        Ok(is_cast)
    }

    fn eval_class_member(
        &mut self,
        system: &mut System,
        live: bool,
        within: usize,
    ) -> Result<Option<Value>, Error> {
        if self.t.kind == Kind::Identifier
            && within == NONE
            && self.t.name != NO_NAME
            && self.eval_function(self.t.name, NONE) != NONE
        {
            return Ok(None);
        }
        let (w, n) = self.cpp_word();
        let word = &w[..n];
        let found_enum = if within != NONE {
            self.cpp
                .type_in(within, word, self.scope.depth, super::state::USING_STEPS)
        } else {
            self.cpp.type_named(word, self.scope.depth)
        };
        if let super::state::Found::Tag(ti) = found_enum
            && self.cpp.tags[ti].1 == b"enum."
            && self.cpp_scope_ahead(system, NONE)?
        {
            self.advance(system)?;
            self.expect(system, b":")?;
            self.expect(system, b":")?;
            let (ew, en) = self.cpp_word();
            let val = self.cpp_class_enumerator_value(0x4000_0000 | ti, &ew[..en]);
            self.advance(system)?;
            return match val {
                Some(v) => {
                    self.cpp.evaluation.last_enum_tag = ti;
                    Ok(Some(Value::int(v)))
                }
                None => {
                    if live {
                        self.eval_unknown(b"a scoped enumerator without a known value");
                    }
                    Ok(Some(Value::int(0)))
                }
            };
        }
        let class = if within != NONE {
            match self
                .cpp
                .type_in(within, word, self.scope.depth, super::state::USING_STEPS)
            {
                super::state::Found::Class(c) => c,
                super::state::Found::Typedef(td) => {
                    let mut ty = [0u8; super::state::TYPE];
                    let tl = self.cpp.typedef_type(td, &mut ty);
                    self.cpp.class_unqualified(&ty[..tl])
                }
                _ => NONE,
            }
        } else {
            let bound = self.cpp.bound_class(self.cpp.bound(word));
            if bound != NONE {
                bound
            } else {
                self.cpp_class_or_typedef(word)
            }
        };
        let t = if class == NONE {
            if within != NONE {
                self.cpp.class_template_in(within, word)
            } else {
                let b = self.cpp.bound(word);
                if b != NONE {
                    let binding = self.cpp.binding_at(b);
                    let bt = self.cpp.class_template(binding.lisp());
                    if bt != NONE {
                        bt
                    } else {
                        let at = self.cpp.any_type_template_named(binding.lisp(), false);
                        if at != NONE {
                            at
                        } else {
                            self.cpp.class_template(word)
                        }
                    }
                } else {
                    self.cpp.class_template(word)
                }
            }
        } else {
            NONE
        };
        let alias = if class == NONE && t == NONE {
            if within != NONE {
                self.cpp.type_template_in(within, word, true)
            } else {
                let b = self.cpp.bound(word);
                if b != NONE {
                    let binding = self.cpp.binding_at(b);
                    let bt = self.cpp.type_template(binding.lisp(), true);
                    if bt != NONE {
                        bt
                    } else {
                        let at = self.cpp.any_type_template_named(binding.lisp(), true);
                        if at != NONE {
                            at
                        } else {
                            self.cpp.type_template(word, true)
                        }
                    }
                } else {
                    self.cpp.type_template(word, true)
                }
            }
        } else {
            NONE
        };
        if class != NONE {
            let start = self.cpp_record(system)?;
            let mut nested_val: Option<i128> = None;
            let mut matched_nested = false;
            self.advance(system)?;
            if self.is(b":") {
                self.advance(system)?;
                if self.is(b":") {
                    self.advance(system)?;
                    if self.is_name() {
                        let nested_tag = self.cpp_class_tag(class);
                        if nested_tag != NONE && self.cpp.tags[nested_tag].1 == b"enum." {
                            self.advance(system)?;
                            if self.is(b":") {
                                self.advance(system)?;
                                if self.is(b":") {
                                    self.advance(system)?;
                                    if self.is_name() {
                                        let (ew, en) = self.cpp_word();
                                        nested_val = self.cpp_class_enumerator_value(
                                            0x4000_0000 | nested_tag,
                                            &ew[..en],
                                        );
                                        self.advance(system)?;
                                        matched_nested = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if matched_nested {
                self.cpp_stop();
                if !live {
                    return Ok(Some(Value::int(0)));
                }
                return match nested_val {
                    Some(v) => Ok(Some(Value::int(v))),
                    None => {
                        self.eval_unknown(b"nested enum enumerator without known value");
                        Ok(Some(Value::int(0)))
                    }
                };
            }
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
        }
        if (class == NONE && t == NONE && alias == NONE) || !self.cpp_scope_ahead(system, class)? {
            return Ok(None);
        }
        let at = self.t;
        self.advance(system)?;
        let mut c = class;
        if c == NONE && alias != NONE {
            if !live || self.cpp.generic {
                self.skip_angles(system)?;
                self.expect(system, b":")?;
                self.expect(system, b":")?;
                self.advance(system)?;
                if self.is(b"(") {
                    self.skip_balanced(system)?;
                }
                if live {
                    self.eval_unknown(b"a member of an alias template in a generic read");
                }
                return Ok(Some(Value::int(0)));
            }
            let mut named = Line::new();
            self.cpp_alias_type_name(system, alias, &at, &mut named)?;
            c = self.cpp.class_unqualified(named.get());
            if c == NONE {
                self.expect(system, b":")?;
                self.expect(system, b":")?;
                self.advance(system)?;
                if self.is(b"(") {
                    self.skip_balanced(system)?;
                }
                self.eval_unknown(b"an alias template that did not resolve to a class");
                return Ok(Some(Value::int(0)));
            }
        } else if c == NONE {
            let mut types = Line::new();
            self.cpp.arguments_of = t;
            self.template_arguments(system, super::state::PARAMETERS, &mut types)?;
            if types.overflow {
                return Err(self.cpp_long());
            }
            if self.cpp.generic || self.dependent_arguments(system, types.get())? || !live {
                self.expect(system, b":")?;
                self.expect(system, b":")?;
                self.advance(system)?;
                if self.is(b"(") {
                    self.skip_balanced(system)?;
                }
                if live {
                    self.eval_unknown(b"a member of a class template instance whose arguments depend on a template parameter");
                }
                return Ok(Some(Value::int(0)));
            }
            c = self.instance_for(system, t, types.get(), &at)?;
        }
        let (w, n) = loop {
            self.expect(system, b":")?;
            self.expect(system, b":")?;
            if self.cpp_is(b"template") {
                self.advance(system)?;
            }
            let (w, n) = self.cpp_word();
            let nc = self.cpp.nested_class_visible(c, &w[..n]);
            let mtd_class = if nc == NONE {
                let td = self.cpp.member_typedef_visible(c, &w[..n]);
                if td != NONE {
                    let mut mty = [0u8; super::state::TYPE];
                    let mtl = self.cpp.typedef_type(td, &mut mty);
                    self.cpp_class_of_type(&mty[..mtl])
                } else {
                    NONE
                }
            } else {
                NONE
            };
            let nested_enum = if nc == NONE && mtd_class == NONE {
                let mut ftag = NONE;
                let mut ti = 0usize;
                while ti < self.cpp.tag_count {
                    if self.cpp.tags[ti].1 == b"enum."
                        && self.cpp.tag_classes[ti] == c
                        && self.cpp.tags[ti].0[..self.cpp.tags[ti].2] == w[..n]
                    {
                        ftag = ti;
                        break;
                    }
                    ti += 1;
                }
                ftag
            } else {
                NONE
            };
            let mct = if nc == NONE && mtd_class == NONE && nested_enum == NONE {
                self.cpp.member_class_template(c, &w[..n])
            } else {
                NONE
            };
            let mtok = self.t;
            self.advance(system)?;
            if mct != NONE && self.is(b"<") {
                let mut mtypes = Line::new();
                self.cpp.arguments_of = mct;
                self.template_arguments(system, super::state::PARAMETERS, &mut mtypes)?;
                if !live || self.cpp.generic || self.dependent_arguments(system, mtypes.get())? {
                    while self.is(b":") {
                        self.advance(system)?;
                        self.expect(system, b":")?;
                        if self.is_name() {
                            self.advance(system)?;
                        }
                    }
                    if live {
                        self.eval_unknown(
                            b"dependent member class template in constant evaluation",
                        );
                    }
                    return Ok(Some(Value::int(0)));
                }
                let inst = self.instance_for(system, mct, mtypes.get(), &mtok)?;
                if self.is(b":") {
                    c = inst;
                    continue;
                }
            }
            if nested_enum != NONE && self.is(b":") {
                self.advance(system)?;
                self.expect(system, b":")?;
                let (ew, en) = self.cpp_word();
                let ev = self.cpp_class_enumerator_value(0x4000_0000 | nested_enum, &ew[..en]);
                self.advance(system)?;
                if !live {
                    return Ok(Some(Value::int(0)));
                }
                return match ev {
                    Some(v) => {
                        self.cpp.evaluation.last_enum_tag = nested_enum;
                        Ok(Some(Value::int(v)))
                    }
                    None => {
                        self.eval_unknown(b"nested enum enumerator without known value");
                        Ok(Some(Value::int(0)))
                    }
                };
            }
            if nc != NONE && self.is(b":") {
                c = nc;
                continue;
            }
            if mtd_class != NONE && self.is(b":") {
                c = mtd_class;
                continue;
            }
            if nc != NONE && (self.is(b"{") || self.is(b"(")) {
                let close: &[u8] = if self.is(b"{") { b"}" } else { b")" };
                self.advance(system)?;
                let mut elems = [Value::int(0); STRUCT_FIELDS];
                let mut elem_count = 0usize;
                let fv = if self.is(close) {
                    Value::int(0)
                } else {
                    let first = self.eval_assignment(system, live)?;
                    elems[0] = first;
                    elem_count = 1;
                    while self.is(b",") {
                        self.advance(system)?;
                        if self.is(close) {
                            break;
                        }
                        let nv = self.eval_assignment(system, live)?;
                        if elem_count < STRUCT_FIELDS {
                            elems[elem_count] = nv;
                            elem_count += 1;
                        }
                    }
                    first
                };
                self.expect(system, close)?;
                let mut cs = ConstStruct::empty();
                cs.class = nc;
                let fc = self.cpp_class_field_count(nc);
                cs.count = if fc > elem_count { fc } else { elem_count }.min(STRUCT_FIELDS);
                let mut fi = 0usize;
                while fi < elem_count && fi < STRUCT_FIELDS {
                    cs.fields[fi] = elems[fi];
                    fi += 1;
                }
                self.cpp.evaluation.last_struct = Some(cs);
                self.cpp.evaluation.non_scalar = true;
                return Ok(Some(fv));
            }
            break (w, n);
        };
        let value = self.cpp_class_enumerator_value(c, &w[..n]);
        if self.is(b"<") {
            let smt = self.cpp.static_member_template(c, &w[..n]);
            if smt != NONE {
                return Ok(Some(
                    self.eval_static_member_template_call(system, live, c, smt)?,
                ));
            }
            let vt = self.cpp.class_variable_template(c, &w[..n]);
            if vt != NONE {
                return Ok(Some(self.eval_concept_id(system, live, vt)?));
            }
        }
        if !self.is(b"(") && !self.is(b"<") {
            let mn = self.pp.intern(system, &w[..n])?;
            if let Some(cs) = self.lookup_const_struct(mn, c) {
                self.cpp.evaluation.last_struct = Some(cs);
                self.cpp.evaluation.non_scalar = true;
                return Ok(Some(if cs.count > 0 {
                    cs.fields[0]
                } else {
                    Value::int(0)
                }));
            }
            if value.is_none() {
                let crow = self.cpp.class_at(c);
                let cname = crow.name();
                if cname == b"strong_ordering"
                    || cname == b"weak_ordering"
                    || cname == b"partial_ordering"
                {
                    let ord = match &w[..n] {
                        b"less" => Some(-1i128),
                        b"equal" | b"equivalent" => Some(0i128),
                        b"greater" => Some(1i128),
                        b"unordered" => Some(-127i128),
                        _ => None,
                    };
                    if let Some(ov) = ord {
                        self.cpp.evaluation.last_struct = None;
                        return Ok(Some(Value::int(ov)));
                    }
                }
            }
        }
        if self.is(b"(") {
            let mw = &w[..n];
            if mw == b"from_raw" {
                self.advance(system)?;
                let arg = if self.is(b")") {
                    Value::int(0)
                } else {
                    self.eval_assignment(system, live)?
                };
                self.expect(system, b")")?;
                self.cpp.evaluation.non_scalar = true;
                return Ok(Some(Value {
                    v: arg.v,
                    bits: 32,
                    signed: false,
                }));
            }
            let (mk, _) = self.cpp.member(c, mw);
            if mk != NONE {
                let mem = self.cpp.member_at(mk);
                if mem.role == Role::Method
                    && mem.static_
                    && mem.template == NONE
                    && mem.body.1 > mem.body.0
                    && mem.signature.1 > mem.signature.0
                    && let Some(row) = self.eval_member_constexpr(system, mk)?
                {
                    let inst = self.cpp.instance_of(mem.class);
                    return Ok(Some(
                        self.eval_call_row(system, live, row, mem.class, inst)?,
                    ));
                }
            }
            self.skip_balanced(system)?;
            if live && (mw == b"max" || mw == b"min" || mw == b"lowest") {
                let mut nl_arg = Line::new();
                let cls_row = self.cpp.class_at(c);
                let clisp = cls_row.lisp();
                let is_nl = (t != NONE && self.cpp.template_at(t).name() == b"numeric_limits")
                    || clisp.starts_with(b"std.__1.numeric_limits<")
                    || clisp.starts_with(b"std.numeric_limits<");
                if is_nl && let Some(lt) = super::declarations::find(clisp, b"<") {
                    let inner = &clisp[lt + 1..clisp.len().saturating_sub(1)];
                    let itanium_ty: Option<&[u8]> = match inner {
                        b"b" => Some(b"_Bool"),
                        b"c" => Some(b"char"),
                        b"a" => Some(b"signed-char"),
                        b"h" => Some(b"unsigned-char"),
                        b"s" => Some(b"short"),
                        b"t" => Some(b"unsigned-short"),
                        b"i" => Some(b"int"),
                        b"j" => Some(b"unsigned"),
                        b"l" => Some(b"long"),
                        b"m" => Some(b"unsigned-long"),
                        b"x" => Some(b"long-long"),
                        b"y" => Some(b"unsigned-long-long"),
                        _ => None,
                    };
                    if let Some(ty_name) = itanium_ty {
                        nl_arg.put(ty_name);
                    }
                }
                if nl_arg.length > 0
                    && let Some((bits, signed)) = self.integer_kind(system, nl_arg.get())?
                {
                    let val: i128 = if mw == b"max" {
                        if bits == 1 {
                            1
                        } else if signed {
                            if bits >= 64 {
                                i64::MAX as i128
                            } else {
                                (1i128 << (bits - 1)) - 1
                            }
                        } else if bits >= 64 {
                            u64::MAX as i128
                        } else {
                            (1i128 << bits) - 1
                        }
                    } else if bits == 1 || !signed {
                        0
                    } else if bits >= 64 {
                        i64::MIN as i128
                    } else {
                        -(1i128 << (bits - 1))
                    };
                    return Ok(Some(Value {
                        v: val,
                        bits,
                        signed,
                    }));
                }
            }
            if live {
                self.eval_unknown(b"a static member function call in constant evaluation");
            }
            return Ok(Some(Value::int(0)));
        }
        match value {
            Some(v) => Ok(Some(Value::int(v))),
            None => {
                if live {
                    self.eval_unknown(
                        b"a class member that is not an enumerator with a known value",
                    );
                }
                Ok(Some(Value::int(0)))
            }
        }
    }

    fn eval_compound(&mut self, system: &mut System, live: bool) -> Result<Flow, Error> {
        self.expect(system, b"{")?;
        let mark = self.cpp.evaluation.local_count;
        let mut flow = Flow::Normal;
        while !self.is(b"}") {
            if self.t.kind == Kind::End {
                return Err(self.expected(b"`}`"));
            }
            let f = self.eval_statement(system, live && flow == Flow::Normal)?;
            if flow == Flow::Normal {
                flow = f;
            }
        }
        self.advance(system)?;
        self.cpp.evaluation.local_count = mark;
        Ok(flow)
    }

    fn eval_concept_id(
        &mut self,
        system: &mut System,
        live: bool,
        c: usize,
    ) -> Result<Value, Error> {
        if !live {
            self.skip_angles(system)?;
            return Ok(Value::boolean(false));
        }
        let at = self.t;
        let mut types = Line::new();
        self.cpp.arguments_of = c;
        self.template_arguments(system, super::state::PARAMETERS, &mut types)?;
        if types.overflow {
            return Err(self.cpp_long());
        }
        Ok(match self.cpp_template_value(system, c, &types, &at)? {
            Some(v) => v,
            None => {
                self.eval_unknown(
                    b"a concept-id or variable template the parse pass cannot answer",
                );
                Value::int(0)
            }
        })
    }

    fn eval_conditional(&mut self, system: &mut System, live: bool) -> Result<Value, Error> {
        let c = self.eval_binary(system, live, 0)?;
        if !self.is(b"?") {
            return Ok(c);
        }
        self.advance(system)?;
        let a = self.eval_assignment(system, live && c.truth())?;
        self.expect(system, b":")?;
        let b = self.eval_conditional(system, live && !c.truth())?;
        self.cpp.evaluation.place = NONE;
        let (bits, signed) = common(a, b);
        let pick = if c.truth() { a } else { b };
        Ok(if a.bits == 1 && b.bits == 1 {
            pick
        } else {
            convert(pick.v, bits, signed)
        })
    }

    fn eval_constant(&self, name: u32, within: usize) -> Option<Value> {
        if name == NO_NAME {
            return None;
        }
        let e = &self.cpp.evaluation;
        let mut i = e.constant_count;
        while i > 0 {
            i -= 1;
            let c = &e.constants[i];
            if c.name == name && self.eval_finds(c.namespace, c.depth, within) {
                return Some(c.value);
            }
        }
        None
    }

    fn eval_declaration(&mut self, system: &mut System, live: bool) -> Result<(), Error> {
        let m = self.mark();
        let mut s = crate::parse::specifiers::Specifiers::new(m);
        self.declaration_specifiers(system, &mut s)?;
        let mut ty = Line::new();
        self.cpp_copy(system, s.type_start, s.end, &mut ty)?;
        self.out.truncate(m);
        let auto = super::declarations::find(ty.get(), b"__auto_type").is_some();
        let is_array = super::declarations::find(ty.get(), b"array<").is_some()
            || super::declarations::find(ty.get(), b"(array ").is_some()
            || super::declarations::find(ty.get(), b".array").is_some();
        let mut ty_canon = Line::new();
        self.canonical_types(ty.get(), &mut ty_canon, 0);
        let mut ts_strip = ty_canon.get();
        while (ts_strip.starts_with(b"(const ") || ts_strip.starts_with(b"(volatile "))
            && ts_strip.ends_with(b")")
        {
            let pref = if ts_strip.starts_with(b"(const ") {
                7
            } else {
                10
            };
            ts_strip = &ts_strip[pref..ts_strip.len() - 1];
        }
        let struct_cls = if !auto && !is_array {
            self.cpp.class(ts_strip)
        } else {
            NONE
        };
        let kind = if auto || is_array || struct_cls != NONE {
            None
        } else {
            self.integer_kind(system, ty.get())?
        };
        if !auto && !is_array && struct_cls == NONE && kind.is_none() && live {
            self.eval_unknown(b"a local that is not an integer");
        }
        loop {
            let mut is_ptr = false;
            while self.is(b"*")
                || self.is(b"&")
                || self.is(b"&&")
                || self.is_keyword(Keyword::Const)
            {
                if self.is(b"*") {
                    is_ptr = true;
                }
                self.advance(system)?;
            }
            if !self.is_name() {
                if live {
                    self.eval_unknown(b"a complex declarator in constant evaluation");
                }
                self.cpp_skip_until(system, b";", b";")?;
                break;
            }
            let mut spelling = Line::new();
            spelling.put(self.text());
            let name = self.pp.intern(system, spelling.get())?;
            self.advance(system)?;
            while self.is(b"[") {
                self.advance(system)?;
                if !self.is(b"]") {
                    let _ = self.eval_assignment(system, false)?;
                }
                self.expect(system, b"]")?;
            }
            let mut v = Value::int(0);
            let mut arr = [Value::int(0); 32];
            let mut arr_len = 0usize;
            self.cpp.evaluation.last_struct = None;
            if self.is(b"=") {
                self.advance(system)?;
                if self.is(b"{") {
                    self.advance(system)?;
                    if !self.is(b"}") {
                        v = self.eval_assignment(system, live)?;
                        arr[0] = v;
                        arr_len = 1;
                        while self.is(b",") {
                            self.advance(system)?;
                            if self.is(b"}") {
                                break;
                            }
                            let elem = self.eval_assignment(system, live)?;
                            if arr_len < 32 {
                                arr[arr_len] = elem;
                                arr_len += 1;
                            }
                        }
                    }
                    self.expect(system, b"}")?;
                    if struct_cls != NONE {
                        let mut cs = ConstStruct::empty();
                        cs.name = name;
                        cs.class = struct_cls;
                        let fc = self.cpp_class_field_count(struct_cls);
                        cs.count = if fc > arr_len { fc } else { arr_len }.min(STRUCT_FIELDS);
                        let mut fi = 0;
                        while fi < arr_len && fi < STRUCT_FIELDS {
                            cs.fields[fi] = arr[fi];
                            fi += 1;
                        }
                        self.cpp.evaluation.last_struct = Some(cs);
                    }
                } else {
                    v = self.eval_assignment(system, live)?;
                }
            } else if self.is(b"{") || self.is(b"(") {
                let close: &[u8] = if self.is(b"{") { b"}" } else { b")" };
                self.advance(system)?;
                if !self.is(close) {
                    v = self.eval_assignment(system, live)?;
                    arr[0] = v;
                    arr_len = 1;
                    while self.is(b",") {
                        self.advance(system)?;
                        if self.is(close) {
                            break;
                        }
                        let elem = self.eval_assignment(system, live)?;
                        if arr_len < 32 {
                            arr[arr_len] = elem;
                            arr_len += 1;
                        }
                    }
                }
                self.expect(system, close)?;
                if struct_cls != NONE {
                    let mut cs = ConstStruct::empty();
                    cs.name = name;
                    cs.class = struct_cls;
                    let fc = self.cpp_class_field_count(struct_cls);
                    cs.count = if fc > arr_len { fc } else { arr_len }.min(STRUCT_FIELDS);
                    let mut fi = 0;
                    while fi < arr_len && fi < STRUCT_FIELDS {
                        cs.fields[fi] = arr[fi];
                        fi += 1;
                    }
                    self.cpp.evaluation.last_struct = Some(cs);
                }
            } else if struct_cls != NONE {
                let mut cs = ConstStruct::empty();
                cs.name = name;
                cs.class = struct_cls;
                cs.count = self.cpp_class_field_count(struct_cls).min(STRUCT_FIELDS);
                self.cpp.evaluation.last_struct = Some(cs);
            }
            if let Some((bits, signed)) = kind {
                if is_ptr {
                    v = Value {
                        v: v.v,
                        bits: 64,
                        signed: false,
                    };
                } else {
                    v = convert(v.v, bits, signed);
                }
            }
            if live {
                if let Some(mut cs) = self.cpp.evaluation.last_struct {
                    cs.name = name;
                    cs.owner = NONE;
                    if cs.class == NONE && struct_cls != NONE {
                        cs.class = struct_cls;
                    }
                    let fc = if cs.class != NONE {
                        self.cpp_class_field_count(cs.class)
                    } else {
                        cs.count
                    };
                    if cs.count < fc && fc <= STRUCT_FIELDS {
                        cs.count = fc;
                    }
                    self.record_const_struct(cs);
                    if cs.class != NONE && self.cpp.variable_count < super::state::VARIABLES {
                        let mut ty_line = Line::new();
                        ty_line.put(self.cpp.class_at(cs.class).lisp());
                        if !ty_line.overflow {
                            let ty_span = self.cpp_put(system, ty_line.get())?;
                            self.cpp.variables[self.cpp.variable_count] = super::state::Variable {
                                name,
                                depth: self.scope.depth,
                                class: cs.class,
                                reach: super::state::Reach::Value,
                                destroy: false,
                                ty: ty_span,
                                namespace: self.cpp.namespace,
                                static_symbol: (0, 0),
                                const_val: None,
                                local_fn: NONE,
                            };
                            self.cpp.variable_count += 1;
                        }
                    }
                }
                let e = &mut self.cpp.evaluation;
                if arr_len > 0 {
                    let mut ai = e.const_array_count;
                    let mut replaced = false;
                    while ai > 0 {
                        ai -= 1;
                        if e.const_arrays[ai].0 == name {
                            e.const_arrays[ai] = (name, arr, arr_len);
                            replaced = true;
                            break;
                        }
                    }
                    if !replaced && e.const_array_count < e.const_arrays.len() {
                        let ca = e.const_array_count;
                        e.const_arrays[ca] = (name, arr, arr_len);
                        e.const_array_count = ca + 1;
                    }
                }
                if e.local_count == LOCALS {
                    return Err(Error::at(
                        b"R010",
                        &self.t,
                        &[b"too many locals in constant evaluation (LOCALS)"],
                    ));
                }
                e.locals[e.local_count] = Local { name, value: v };
                e.local_count += 1;
            }
            if !self.is(b",") {
                break;
            }
            self.advance(system)?;
        }
        self.expect(system, b";")
    }

    fn eval_decltype_member(&mut self, system: &mut System, live: bool) -> Result<Value, Error> {
        let mut s = crate::parse::specifiers::Specifiers::new(self.mark());
        let m = self.mark();
        let d_res = self.decltype_specifier(system, &mut s);
        let mut ty = Line::new();
        if d_res.is_ok() {
            let end = self.mark();
            self.cpp_copy(system, m, end, &mut ty)?;
        }
        self.out.truncate(m);
        d_res?;
        if !live {
            while self.is(b":") {
                self.advance(system)?;
                self.expect(system, b":")?;
                if self.cpp_is(b"template") || self.cpp_is(b"typename") {
                    self.advance(system)?;
                }
                if self.is_name() {
                    self.advance(system)?;
                }
                if self.is(b"<") {
                    self.skip_angles(system)?;
                }
                if self.is(b"(") {
                    self.skip_balanced(system)?;
                }
            }
            return Ok(Value::int(0));
        }
        let mut raw_cur = ty.get();
        loop {
            if raw_cur.starts_with(b"(const ") && raw_cur.ends_with(b")") {
                raw_cur = &raw_cur[7..raw_cur.len() - 1];
            } else if raw_cur.starts_with(b"(volatile ") && raw_cur.ends_with(b")") {
                raw_cur = &raw_cur[10..raw_cur.len() - 1];
            } else if raw_cur.starts_with(b"(lease read ") && raw_cur.ends_with(b")") {
                raw_cur = &raw_cur[12..raw_cur.len() - 1];
            } else if raw_cur.starts_with(b"(lease write ") && raw_cur.ends_with(b")") {
                raw_cur = &raw_cur[13..raw_cur.len() - 1];
            } else if raw_cur.starts_with(b"(rref ") && raw_cur.ends_with(b")") {
                raw_cur = &raw_cur[6..raw_cur.len() - 1];
            } else {
                break;
            }
        }
        let mut c = self.cpp.class(raw_cur);
        if c == NONE {
            let mut canon = Line::new();
            self.canonical_types(ty.get(), &mut canon, 0);
            let mut cur = canon.get();
            loop {
                if cur.starts_with(b"(const ") && cur.ends_with(b")") {
                    cur = &cur[7..cur.len() - 1];
                } else if cur.starts_with(b"(volatile ") && cur.ends_with(b")") {
                    cur = &cur[10..cur.len() - 1];
                } else if cur.starts_with(b"(lease read ") && cur.ends_with(b")") {
                    cur = &cur[12..cur.len() - 1];
                } else if cur.starts_with(b"(lease write ") && cur.ends_with(b")") {
                    cur = &cur[13..cur.len() - 1];
                } else if cur.starts_with(b"(rref ") && cur.ends_with(b")") {
                    cur = &cur[6..cur.len() - 1];
                } else {
                    break;
                }
            }
            c = self.cpp.class(cur);
            if c == NONE && cur.starts_with(b"(instance ") {
                let tok = self.t;
                let mut realised = Line::new();
                if self.realise(system, cur, &mut realised, &tok).is_ok() && !realised.overflow {
                    c = self.cpp.class(realised.get());
                }
            }
        }
        while self.is(b":") {
            self.advance(system)?;
            self.expect(system, b":")?;
            if self.cpp_is(b"template") || self.cpp_is(b"typename") {
                self.advance(system)?;
            }
            if !self.is_name() {
                break;
            }
            let (w, n) = self.cpp_word();
            let word = &w[..n];
            self.advance(system)?;
            if self.is(b":") && c != NONE {
                let td = self.cpp.member_typedef_visible(c, word);
                if td != NONE {
                    let mut tbuf = [0u8; super::state::TYPE];
                    let tl = self.cpp.typedef_type(td, &mut tbuf);
                    let mut tc = Line::new();
                    self.canonical_types(&tbuf[..tl], &mut tc, 0);
                    let mut ts = tc.get();
                    while (ts.starts_with(b"(const ") || ts.starts_with(b"(volatile "))
                        && ts.ends_with(b")")
                    {
                        let pref = if ts.starts_with(b"(const ") { 7 } else { 10 };
                        ts = &ts[pref..ts.len() - 1];
                    }
                    let next_c = self.cpp.class(ts);
                    let outer = self.cpp.enclosing_of(c);
                    if next_c != NONE {
                        c = next_c;
                    } else if outer != NONE && self.cpp.class_at(outer).name() == word {
                        c = outer;
                    } else {
                        c = NONE;
                    }
                    continue;
                }
                let nc = self.cpp.nested_class_visible(c, word);
                if nc != NONE {
                    c = nc;
                    continue;
                }
                let outer = self.cpp.enclosing_of(c);
                if outer != NONE && self.cpp.class_at(outer).name() == word {
                    c = outer;
                    continue;
                }
            }
            if c != NONE {
                if self.is(b"<") {
                    let smt = self.cpp.static_member_template(c, word);
                    if smt != NONE {
                        return self.eval_static_member_template_call(system, live, c, smt);
                    }
                    let vt = self.cpp.class_variable_template(c, word);
                    if vt != NONE {
                        return self.eval_concept_id(system, live, vt);
                    }
                }
                let mn = self.pp.intern(system, word)?;
                if let Some(cs) = self.lookup_const_struct(mn, c) {
                    self.cpp.evaluation.last_struct = Some(cs);
                    self.cpp.evaluation.non_scalar = true;
                    return Ok(if cs.count > 0 {
                        cs.fields[0]
                    } else {
                        Value::int(0)
                    });
                }
                if let Some(v) = self.cpp_class_enumerator_value(c, word) {
                    return Ok(Value::int(v));
                }
            }
            self.eval_unknown(b"decltype member in constant evaluation");
            return Ok(Value::int(0));
        }
        if c != NONE && (self.is(b"{") || self.is(b"(")) {
            let cs = if self.is(b"{") {
                self.eval_struct_brace(system, c, live)?
            } else {
                self.advance(system)?;
                let mut cs = ConstStruct::empty();
                cs.class = c;
                if !self.is(b")") {
                    loop {
                        let elem = self.eval_assignment(system, live)?;
                        if cs.count < STRUCT_FIELDS {
                            cs.fields[cs.count] = elem;
                            cs.count += 1;
                        }
                        if !self.is(b",") {
                            break;
                        }
                        self.advance(system)?;
                    }
                }
                self.expect(system, b")")?;
                let fc = self.cpp_class_field_count(c);
                if cs.count < fc && fc <= STRUCT_FIELDS {
                    cs.count = fc;
                }
                cs
            };
            self.cpp.evaluation.last_struct = Some(cs);
            self.cpp.evaluation.non_scalar = true;
            return Ok(if cs.count > 0 {
                cs.fields[0]
            } else {
                Value::int(0)
            });
        }
        self.eval_unknown(b"decltype in constant evaluation");
        Ok(Value::int(0))
    }

    fn eval_extract_first_targ(
        &mut self,
        system: &mut System,
        r: Range,
        out: &mut Line,
    ) -> Result<(), Error> {
        let floor = self.cpp_bounded(system, r, NONE)?;
        let mut ok = false;
        if self.expect(system, b"<").is_ok() {
            if let Ok(ty) = self.eval_type(system) {
                out.put(ty.get());
                ok = true;
            }
            while self.t.kind != Kind::End {
                if self.advance(system).is_err() {
                    ok = false;
                    break;
                }
            }
        }
        let _ = self.cpp_bounded_end(system, floor, ok, b"a template argument");
        Ok(())
    }

    fn eval_finds(&self, ns: usize, depth: usize, within: usize) -> bool {
        if within != NONE {
            return depth == 0 && self.cpp.member_of(ns, within);
        }
        depth > 0 || self.cpp.visible_from(ns, self.cpp.namespace)
    }

    fn eval_for(&mut self, system: &mut System, live: bool) -> Result<Flow, Error> {
        self.advance(system)?;
        self.expect(system, b"(")?;
        let mark = self.cpp.evaluation.local_count;
        if let Some(flow) = self.eval_range_for(system, live)? {
            self.cpp.evaluation.local_count = mark;
            return Ok(flow);
        }
        if self.is(b";") {
            self.advance(system)?;
        } else if self.constexpr_specifier(system)? || self.starts_declaration() {
            self.eval_declaration(system, live)?;
        } else {
            self.eval_assignment(system, live)?;
            self.expect(system, b";")?;
        }
        let start = self.cpp_record(system)?;
        if !self.is(b";") {
            self.eval_assignment(system, false)?;
        }
        self.expect(system, b";")?;
        let step_start = self.cpp_record(system)?;
        if !self.is(b")") {
            self.eval_assignment(system, false)?;
            while self.is(b",") {
                self.advance(system)?;
                self.eval_assignment(system, false)?;
            }
        }
        let step = self.cpp_range(step_start);
        self.expect(system, b")")?;
        self.eval_statement(system, false)?;
        let r = self.cpp_range(start);
        let mut flow = Flow::Normal;
        if live {
            loop {
                self.eval_step()?;
                self.cpp_replay(system, r.start, r.end, NONE)?;
                let c = if self.is(b";") {
                    Value::boolean(true)
                } else {
                    self.eval_assignment(system, true)?
                };
                self.expect(system, b";")?;
                if !self.is(b")") {
                    self.eval_assignment(system, false)?;
                    while self.is(b",") {
                        self.advance(system)?;
                        self.eval_assignment(system, false)?;
                    }
                }
                self.expect(system, b")")?;
                let f = self.eval_statement(system, c.truth())?;
                if !c.truth() || f == Flow::Break {
                    break;
                }
                if f == Flow::Return {
                    flow = Flow::Return;
                    break;
                }
                if step.end > step.start {
                    let depth = self.cpp_replay(system, step.start, step.end, NONE)?;
                    self.eval_assignment(system, true)?;
                    while self.is(b",") {
                        self.advance(system)?;
                        self.eval_assignment(system, true)?;
                    }
                    if self.cpp.frame_count > depth {
                        return Err(Error::at(
                            b"X006",
                            &self.t,
                            &[b"unexpected tokens in a `for` step"],
                        ));
                    }
                }
            }
        }
        self.cpp.evaluation.local_count = mark;
        Ok(flow)
    }

    fn eval_function(&self, name: u32, within: usize) -> usize {
        let e = &self.cpp.evaluation;
        let mut i = e.function_count;
        while i > 0 {
            i -= 1;
            let f = &e.functions[i];
            if f.name == name && self.eval_finds(f.namespace, 0, within) {
                return i;
            }
        }
        NONE
    }

    fn eval_if(&mut self, system: &mut System, live: bool) -> Result<Flow, Error> {
        self.advance(system)?;
        let neg_consteval = if self.is(b"!") {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            let is_ce = self.cpp_is(b"consteval");
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            is_ce
        } else {
            false
        };
        if neg_consteval || self.cpp_is(b"consteval") {
            if neg_consteval {
                self.advance(system)?;
            }
            self.advance(system)?;
            let taken = live && !neg_consteval;
            let a = self.eval_statement(system, taken)?;
            let mut b = Flow::Normal;
            if self.is_keyword(Keyword::Else) {
                self.advance(system)?;
                b = self.eval_statement(system, live && neg_consteval)?;
            }
            return Ok(if taken { a } else { b });
        }
        if self.cpp_is(b"constexpr") {
            self.advance(system)?;
        }
        self.expect(system, b"(")?;
        let c = self.eval_assignment(system, live)?;
        self.expect(system, b")")?;
        let taken = live && c.truth();
        let a = self.eval_statement(system, taken)?;
        let mut b = Flow::Normal;
        if self.is_keyword(Keyword::Else) {
            self.advance(system)?;
            b = self.eval_statement(system, live && !c.truth())?;
        }
        Ok(if taken { a } else { b })
    }

    fn eval_increment(&mut self, delta: u8, live: bool, post: bool) -> Result<Value, Error> {
        let place = self.cpp.evaluation.place;
        self.cpp.evaluation.place = NONE;
        if !live {
            return Ok(Value::int(0));
        }
        if place == NONE {
            self.eval_unknown(b"`++`/`--` on non-local lvalue in constant evaluation");
            return Ok(Value::int(0));
        }
        let old = self.cpp.evaluation.locals[place].value;
        let new = if old.bits == 1 {
            Value::boolean(delta == ADD)
        } else {
            let one = Value {
                v: 1,
                bits: old.bits,
                signed: old.signed,
            };
            convert(self.combine(delta, old, one)?.v, old.bits, old.signed)
        };
        self.cpp.evaluation.locals[place].value = new;
        Ok(if post { old } else { new })
    }

    fn eval_lambda_call(&mut self, system: &mut System, live: bool) -> Result<Value, Error> {
        self.advance(system)?;
        let mut can_eval = true;
        if !self.is(b"]") {
            let default_only = self.is(b"&") || self.is(b"=");
            if default_only {
                self.advance(system)?;
                if !self.is(b"]") {
                    can_eval = false;
                    self.cpp_skip_until(system, b"]", b"]")?;
                }
            } else {
                can_eval = false;
                self.cpp_skip_until(system, b"]", b"]")?;
            }
        }
        self.expect(system, b"]")?;
        let mut pnames = [NO_NAME; PARAMS];
        let mut prefs = [false; PARAMS];
        let mut pcount = 0usize;
        if self.is(b"(") {
            self.advance(system)?;
            while !self.is(b")") && self.t.kind != Kind::End {
                let mut last_id = NO_NAME;
                let mut is_ref = false;
                let mut depth = 0u32;
                while self.t.kind != Kind::End {
                    if depth == 0 && (self.is(b",") || self.is(b")")) {
                        break;
                    }
                    if self.is(b"(") || self.is(b"[") || self.is(b"<") {
                        depth += 1;
                    } else if (self.is(b")") || self.is(b"]") || self.is(b">")) && depth > 0 {
                        depth -= 1;
                    } else if depth == 0 && (self.is(b"&") || self.is(b"&&")) {
                        is_ref = true;
                    } else if depth == 0
                        && (self.t.kind == Kind::Identifier || self.t.kind == Kind::TypedefName)
                    {
                        last_id = if self.t.name != NO_NAME {
                            self.t.name
                        } else {
                            let mut buf = [0u8; 64];
                            let n = self.text().len().min(64);
                            buf[..n].copy_from_slice(&self.text()[..n]);
                            self.pp.intern(system, &buf[..n])?
                        };
                    }
                    self.advance(system)?;
                }
                if pcount < PARAMS {
                    pnames[pcount] = last_id;
                    prefs[pcount] = is_ref;
                    pcount += 1;
                }
                if self.is(b",") {
                    self.advance(system)?;
                }
            }
            self.expect(system, b")")?;
        }
        while !self.is(b"{") && self.t.kind != Kind::End {
            if self.is(b"(") || self.is(b"[") {
                self.skip_balanced(system)?;
            } else {
                self.advance(system)?;
            }
        }
        if pcount == 0 {
            let saved_returned = self.cpp.evaluation.returned;
            let saved_locals = self.cpp.evaluation.local_count;
            let saved_structs = self.cpp.evaluation.const_struct_count;
            let saved_vars = self.cpp.variable_count;
            let saved_usings = self.cpp.using_count;
            let entered_scope = self.scope.enter(&self.t).is_ok();
            let run = live && can_eval;
            let flow_res = self.eval_statement(system, run);
            let ret = self.cpp.evaluation.returned;
            self.cpp.evaluation.returned = saved_returned;
            self.cpp.evaluation.local_count = saved_locals;
            self.pop_local_const_structs(saved_structs);
            self.cpp.variable_count = saved_vars;
            self.cpp.using_count = saved_usings;
            if entered_scope {
                let _ = self.scope.leave(system);
            }
            self.cpp.drop_typedefs(self.scope.depth);
            let flow = flow_res?;
            if self.is(b"(") {
                self.skip_balanced(system)?;
            }
            if !run {
                if live {
                    self.eval_unknown(b"lambda with captures in constant evaluation");
                }
                return Ok(Value::int(0));
            }
            return Ok(if flow == Flow::Return {
                ret
            } else {
                Value::int(0)
            });
        }
        let body_start = self.cpp_record(system)?;
        self.skip_balanced(system)?;
        let body = self.cpp_range(body_start);
        if !self.is(b"(") {
            if live {
                self.eval_unknown(b"uninvoked lambda in constant evaluation");
            }
            return Ok(Value::int(0));
        }
        self.advance(system)?;
        let mut arg_vals = [Value::int(0); PARAMS];
        let mut arg_structs: [Option<ConstStruct>; PARAMS] = [None; PARAMS];
        let mut argc = 0usize;
        while !self.is(b")") && self.t.kind != Kind::End {
            if argc > 0 {
                self.expect(system, b",")?;
            }
            self.cpp.evaluation.last_struct = None;
            let av = self.eval_assignment(system, live)?;
            if argc < PARAMS {
                arg_vals[argc] = av;
                arg_structs[argc] = self.cpp.evaluation.last_struct;
                argc += 1;
            }
        }
        self.expect(system, b")")?;
        if !live || !can_eval {
            if live {
                self.eval_unknown(b"lambda with captures in constant evaluation");
            }
            return Ok(Value::int(0));
        }
        let saved_returned = self.cpp.evaluation.returned;
        let saved_locals = self.cpp.evaluation.local_count;
        let saved_structs = self.cpp.evaluation.const_struct_count;
        let saved_vars = self.cpp.variable_count;
        let mut pi = 0usize;
        while pi < pcount && pi < argc {
            let pname = pnames[pi];
            if pname != NO_NAME {
                let loc = self.cpp.evaluation.local_count;
                if loc < LOCALS {
                    self.cpp.evaluation.locals[loc] = Local {
                        name: pname,
                        value: arg_vals[pi],
                    };
                    self.cpp.evaluation.local_count = loc + 1;
                }
                if let Some(mut cs) = arg_structs[pi] {
                    cs.name = pname;
                    cs.owner = NONE;
                    self.record_const_struct(cs);
                    if cs.class != NONE && self.cpp.variable_count < super::state::VARIABLES {
                        let mut ty_line = Line::new();
                        ty_line.put(self.cpp.class_at(cs.class).lisp());
                        let ty_span = self.cpp_put(system, ty_line.get())?;
                        self.cpp.variables[self.cpp.variable_count] = super::state::Variable {
                            name: pname,
                            depth: self.scope.depth,
                            class: cs.class,
                            reach: super::state::Reach::Value,
                            destroy: false,
                            ty: ty_span,
                            namespace: self.cpp.namespace,
                            static_symbol: (0, 0),
                            const_val: None,
                            local_fn: NONE,
                        };
                        self.cpp.variable_count += 1;
                    }
                }
            }
            pi += 1;
        }
        self.cpp_replay(system, body.start, body.end, NONE)?;
        let flow = self.eval_statement(system, true)?;
        let ret = self.cpp.evaluation.returned;
        let mut updated_refs: [Option<ConstStruct>; PARAMS] = [None; PARAMS];
        let mut rpi = 0usize;
        while rpi < pcount && rpi < argc {
            if prefs[rpi] && pnames[rpi] != NO_NAME {
                updated_refs[rpi] = self.lookup_const_struct(pnames[rpi], NONE);
            }
            rpi += 1;
        }
        self.cpp.evaluation.returned = saved_returned;
        self.cpp.evaluation.local_count = saved_locals;
        self.pop_local_const_structs(saved_structs);
        self.cpp.variable_count = saved_vars;
        rpi = 0;
        while rpi < pcount && rpi < argc {
            if prefs[rpi]
                && let Some(orig) = arg_structs[rpi]
                && orig.name != NO_NAME
                && let Some(mut upd) = updated_refs[rpi]
            {
                upd.name = orig.name;
                upd.owner = orig.owner;
                self.record_const_struct(upd);
            }
            rpi += 1;
        }
        if flow == Flow::Return {
            Ok(ret)
        } else {
            Ok(Value::int(0))
        }
    }

    fn eval_lambda_with_one_arg(
        &mut self,
        system: &mut System,
        live: bool,
        arg_v: Value,
        arg_s: Option<ConstStruct>,
    ) -> Result<Value, Error> {
        self.advance(system)?;
        if !self.is(b"]") {
            self.cpp_skip_until(system, b"]", b"]")?;
        }
        self.expect(system, b"]")?;
        let mut pname = NO_NAME;
        if self.is(b"(") {
            self.advance(system)?;
            let mut depth = 0u32;
            while self.t.kind != Kind::End {
                if depth == 0 && self.is(b")") {
                    break;
                }
                if self.is(b"(") || self.is(b"[") || self.is(b"<") {
                    depth += 1;
                } else if (self.is(b")") || self.is(b"]") || self.is(b">")) && depth > 0 {
                    depth -= 1;
                } else if depth == 0
                    && (self.t.kind == Kind::Identifier || self.t.kind == Kind::TypedefName)
                {
                    pname = if self.t.name != NO_NAME {
                        self.t.name
                    } else {
                        let mut buf = [0u8; 64];
                        let n = self.text().len().min(64);
                        buf[..n].copy_from_slice(&self.text()[..n]);
                        self.pp.intern(system, &buf[..n])?
                    };
                }
                self.advance(system)?;
            }
            self.expect(system, b")")?;
        }
        while !self.is(b"{") && self.t.kind != Kind::End {
            if self.is(b"(") || self.is(b"[") {
                self.skip_balanced(system)?;
            } else {
                self.advance(system)?;
            }
        }
        let body_start = self.cpp_record(system)?;
        self.skip_balanced(system)?;
        let body = self.cpp_range(body_start);
        if !live {
            return Ok(Value::int(0));
        }
        let saved_returned = self.cpp.evaluation.returned;
        let saved_locals = self.cpp.evaluation.local_count;
        let saved_structs = self.cpp.evaluation.const_struct_count;
        let saved_vars = self.cpp.variable_count;
        if pname != NO_NAME {
            let loc = self.cpp.evaluation.local_count;
            if loc < LOCALS {
                self.cpp.evaluation.locals[loc] = Local {
                    name: pname,
                    value: arg_v,
                };
                self.cpp.evaluation.local_count = loc + 1;
            }
            if let Some(mut cs) = arg_s {
                cs.name = pname;
                cs.owner = NONE;
                self.record_const_struct(cs);
                if cs.class != NONE && self.cpp.variable_count < super::state::VARIABLES {
                    let mut ty_line = Line::new();
                    ty_line.put(self.cpp.class_at(cs.class).lisp());
                    let ty_span = self.cpp_put(system, ty_line.get())?;
                    self.cpp.variables[self.cpp.variable_count] = super::state::Variable {
                        name: pname,
                        depth: self.scope.depth,
                        class: cs.class,
                        reach: super::state::Reach::Value,
                        destroy: false,
                        ty: ty_span,
                        namespace: self.cpp.namespace,
                        static_symbol: (0, 0),
                        const_val: None,
                        local_fn: NONE,
                    };
                    self.cpp.variable_count += 1;
                }
            }
        }
        let floor = self.cpp_bounded(system, body, NONE)?;
        let flow = self.eval_statement(system, true);
        let _ = self.cpp_bounded_end(system, floor, flow.is_ok(), b"lambda argument body");
        let ret = self.cpp.evaluation.returned;
        self.cpp.evaluation.returned = saved_returned;
        self.cpp.evaluation.local_count = saved_locals;
        self.pop_local_const_structs(saved_structs);
        self.cpp.variable_count = saved_vars;
        if flow? == Flow::Return {
            Ok(ret)
        } else {
            Ok(Value::int(0))
        }
    }

    fn eval_member_constexpr(
        &mut self,
        system: &mut System,
        mk: usize,
    ) -> Result<Option<Constexpr>, Error> {
        let mem = self.cpp.member_at(mk);
        let mut sig = Line::new();
        self.cpp_get(system, mem.signature, &mut sig)?;
        let mut l = Lisp::new();
        let form = match l.read(sig.get()) {
            Some(f) if f != NIL => f,
            _ => return Ok(None),
        };
        let params = super::classes::fn_parameters(&l, form);
        let result = if params == NIL { NIL } else { l.next(params) };
        let mut row = Constexpr {
            name: self.pp.intern(system, mem.name())?,
            namespace: self.cpp.class_at(mem.class).namespace,
            params: [NO_NAME; PARAMS],
            kinds: [Value::int(0); PARAMS],
            count: 0,
            result: Value::int(0),
            body: Range {
                start: mem.body.0,
                end: mem.body.1,
            },
            ref_mask: 0,
            is_void: false,
            is_consteval: false,
            str_mask: 0,
            default_str: [0; 32],
            default_str_len: 0,
            mangled: [0; 128],
            mangled_len: 0,
        };
        if result != NIL {
            match self.integer_kind(system, l.bytes(result))? {
                Some((bits, signed)) => row.result = Value { v: 0, bits, signed },
                None => return Ok(None),
            }
        }
        let mut p = if params == NIL { NIL } else { l.first(params) };
        while p != NIL {
            let (ty, next) = super::lisp::parameter(&l, p);
            if ty == NIL || row.count == PARAMS {
                return Ok(None);
            }
            match self.integer_kind(system, l.bytes(ty))? {
                Some((bits, signed)) => row.kinds[row.count] = Value { v: 0, bits, signed },
                None => return Ok(None),
            }
            row.params[row.count] = self.pp.intern(system, l.bytes(p))?;
            row.count += 1;
            p = next;
        }
        Ok(Some(row))
    }

    fn eval_postfix(
        &mut self,
        system: &mut System,
        live: bool,
        mut v: Value,
    ) -> Result<Value, Error> {
        loop {
            if self.is(b"++") || self.is(b"--") {
                let delta = if self.is(b"++") { ADD } else { SUB };
                self.advance(system)?;
                v = self.eval_increment(delta, live, true)?;
                continue;
            }
            if self.is(b"[") {
                let arr_id = self.cpp.evaluation.array_id;
                self.advance(system)?;
                let idx = self.eval_assignment(system, live)?;
                self.expect(system, b"]")?;
                self.cpp.evaluation.place = NONE;
                self.cpp.evaluation.array_id = NO_NAME;
                if live {
                    let mut resolved = false;
                    if arr_id != NO_NAME && idx.v >= 0 {
                        let ui = idx.v as usize;
                        let mut ai = self.cpp.evaluation.const_array_count;
                        while ai > 0 {
                            ai -= 1;
                            if self.cpp.evaluation.const_arrays[ai].0 == arr_id {
                                if ui < self.cpp.evaluation.const_arrays[ai].2 {
                                    v = self.cpp.evaluation.const_arrays[ai].1[ui];
                                    let elem_cls = self.cpp.evaluation.const_array_classes[ai];
                                    if elem_cls != NONE {
                                        let mut cs = ConstStruct::empty();
                                        cs.class = elem_cls;
                                        cs.count = 1;
                                        cs.fields[0] = v;
                                        self.cpp.evaluation.last_struct = Some(cs);
                                    } else {
                                        self.cpp.evaluation.last_struct = None;
                                    }
                                    resolved = true;
                                }
                                break;
                            }
                        }
                    }
                    if !resolved && v.v >= STR_PTR_BASE {
                        let off = (v.v - STR_PTR_BASE) + idx.v;
                        if off >= 0 && (off as usize) < self.cpp.evaluation.str_len {
                            v = Value {
                                v: self.cpp.evaluation.str_buf[off as usize] as i8 as i128,
                                bits: 8,
                                signed: true,
                            };
                            self.cpp.evaluation.last_struct = None;
                            resolved = true;
                        }
                    }
                    if !resolved {
                        self.eval_unknown(b"array subscript in constant evaluation");
                    }
                }
                continue;
            }
            if self.is(b".") || self.is(b"->") {
                let is_dot = self.is(b".");
                let place = self.cpp.evaluation.place;
                let recv_struct = self.cpp.evaluation.last_struct;
                self.advance(system)?;
                if self.cpp_is(b"template") {
                    self.advance(system)?;
                }
                let mut field_buf = [0u8; 64];
                let mut field_len = 0usize;
                if self.is_name() {
                    let (fw, fn_) = self.cpp_word();
                    field_len = fn_.min(64);
                    field_buf[..field_len].copy_from_slice(&fw[..field_len]);
                    self.advance(system)?;
                }
                let mut targ_range = Range::new();
                if self.is(b"<") {
                    let start = self.cpp_record(system)?;
                    if self.skip_angles(system).is_ok() && self.is(b"(") {
                        targ_range = self.cpp_range(start);
                    } else {
                        let r = self.cpp_range(start);
                        self.cpp_replay(system, r.start, r.end, NONE)?;
                    }
                }
                if field_len > 0
                    && !self.is(b"(")
                    && let Some(cs) = recv_struct
                    && cs.class != NONE
                    && let Some(fi) = self.cpp_class_field_index(cs.class, &field_buf[..field_len])
                    && fi < cs.count
                {
                    let owner_var = if cs.parent_var != NO_NAME {
                        cs.parent_var
                    } else {
                        cs.name
                    };
                    let owner_fi = if cs.parent_field != NONE {
                        cs.parent_field + fi
                    } else {
                        fi
                    };
                    self.cpp.evaluation.field_place = (owner_var, owner_fi);
                    self.cpp.evaluation.place = NONE;
                    v = cs.fields[fi];
                    let (mk, _) = self.cpp.member(cs.class, &field_buf[..field_len]);
                    if mk != NONE
                        && self.cpp.member_at(mk).role == Role::Field
                        && self.cpp.member_at(mk).field_class != NONE
                    {
                        let fcls = self.cpp.member_at(mk).field_class;
                        let mut child = ConstStruct::empty();
                        child.class = fcls;
                        child.count = self.cpp_class_field_count(fcls).clamp(1, STRUCT_FIELDS);
                        child.fields[0] = v;
                        child.parent_var = owner_var;
                        child.parent_field = owner_fi;
                        self.cpp.evaluation.last_struct = Some(child);
                    } else {
                        self.cpp.evaluation.last_struct = None;
                    }
                    continue;
                }
                if is_dot && place != NONE && field_len > 0 && !self.is(b"(") {
                    let var_id = self.cpp.evaluation.locals[place].name;
                    let mut vbuf = [0u8; 64];
                    let vn = self.pp.spelling(system, var_id, &mut vbuf)?.min(64);
                    let mut syn = [0u8; 130];
                    syn[..vn].copy_from_slice(&vbuf[..vn]);
                    syn[vn] = b'.';
                    syn[vn + 1..vn + 1 + field_len].copy_from_slice(&field_buf[..field_len]);
                    let syn_id = self.pp.intern(system, &syn[..vn + 1 + field_len])?;
                    let fl = self.cpp.evaluation.local(syn_id);
                    if fl != NONE {
                        self.cpp.evaluation.place = fl;
                        v = self.cpp.evaluation.locals[fl].value;
                        continue;
                    }
                }
                if self.is(b"(") {
                    let fname = &field_buf[..field_len];
                    if is_dot
                        && place != NONE
                        && self.cpp.evaluation.str_param != NO_NAME
                        && self.cpp.evaluation.locals[place].name == self.cpp.evaluation.str_param
                        && (fname == b"data" || fname == b"length" || fname == b"size")
                    {
                        self.advance(system)?;
                        self.expect(system, b")")?;
                        self.cpp.evaluation.place = NONE;
                        self.cpp.evaluation.last_struct = None;
                        v = if fname == b"data" {
                            Value {
                                v: STR_PTR_BASE,
                                bits: 64,
                                signed: false,
                            }
                        } else {
                            Value {
                                v: self.cpp.evaluation.str_len as i128,
                                bits: 64,
                                signed: false,
                            }
                        };
                        continue;
                    }
                    if is_dot && fname == b"size" && self.cpp.evaluation.array_id != NO_NAME {
                        let arr_id = self.cpp.evaluation.array_id;
                        self.advance(system)?;
                        self.expect(system, b")")?;
                        self.cpp.evaluation.place = NONE;
                        self.cpp.evaluation.array_id = NO_NAME;
                        let mut ai = self.cpp.evaluation.const_array_count;
                        while ai > 0 {
                            ai -= 1;
                            if self.cpp.evaluation.const_arrays[ai].0 == arr_id {
                                v = Value {
                                    v: self.cpp.evaluation.const_arrays[ai].2 as i128,
                                    bits: 32,
                                    signed: false,
                                };
                                break;
                            }
                        }
                        continue;
                    }
                    if is_dot
                        && recv_struct.is_none()
                        && (fname == b"without"
                            || fname == b"with"
                            || fname == b"can_derive_from"
                            || fname == b"as_raw")
                    {
                        self.advance(system)?;
                        let mut arg = Value::int(0);
                        if !self.is(b")") {
                            arg = self.eval_assignment(system, live)?;
                            while self.is(b",") {
                                self.advance(system)?;
                                if self.is(b")") {
                                    break;
                                }
                                let _ = self.eval_assignment(system, live)?;
                            }
                        }
                        self.expect(system, b")")?;
                        self.cpp.evaluation.place = NONE;
                        if live {
                            if fname == b"without" {
                                self.cpp.evaluation.non_scalar = true;
                                v = Value {
                                    v: v.v & !(1i128 << (arg.v as u32 & 31)),
                                    bits: 32,
                                    signed: false,
                                };
                            } else if fname == b"with" {
                                self.cpp.evaluation.non_scalar = true;
                                v = Value {
                                    v: v.v | (1i128 << (arg.v as u32 & 31)),
                                    bits: 32,
                                    signed: false,
                                };
                            } else if fname == b"can_derive_from" {
                                v = Value::boolean((v.v & arg.v) == v.v);
                            } else {
                                v = Value {
                                    v: v.v,
                                    bits: 32,
                                    signed: false,
                                };
                            }
                        }
                        continue;
                    }
                    if let Some(cs) = recv_struct
                        && cs.is_proxy
                        && field_len > 0
                    {
                        let min = cs.fields[1].v as u32;
                        let max = cs.fields[2].v as u32;
                        let width = max.saturating_sub(min) + 1;
                        let vmask: i128 = if width >= 64 {
                            !0u64 as i128
                        } else {
                            (1i128 << width) - 1
                        };
                        let fmask = vmask << min;
                        let cur_field = (cs.fields[0].v >> min) & vmask;
                        if fname == b"raw" || fname == b"rawer" {
                            self.skip_balanced(system)?;
                            self.cpp.evaluation.last_struct = None;
                            v = Value {
                                v: cur_field,
                                bits: 32,
                                signed: false,
                            };
                            continue;
                        }
                        if fname == b"with" || fname == b"alter" {
                            self.advance(system)?;
                            let new_field = if self.is(b"[") {
                                let arg_s = if cs.proxy_field_cls != NONE {
                                    let mut fs = ConstStruct::empty();
                                    fs.class = cs.proxy_field_cls;
                                    fs.count = 1;
                                    fs.fields[0] = Value {
                                        v: cur_field,
                                        bits: 32,
                                        signed: false,
                                    };
                                    Some(fs)
                                } else {
                                    None
                                };
                                self.eval_lambda_with_one_arg(
                                    system,
                                    live,
                                    Value {
                                        v: cur_field,
                                        bits: 32,
                                        signed: false,
                                    },
                                    arg_s,
                                )?
                            } else if self.is(b"{") {
                                self.advance(system)?;
                                let ev = if self.is(b"}") {
                                    Value::int(0)
                                } else {
                                    self.eval_assignment(system, live)?
                                };
                                self.expect(system, b"}")?;
                                ev
                            } else if !self.is(b")") {
                                self.eval_assignment(system, live)?
                            } else {
                                Value::int(0)
                            };
                            self.expect(system, b")")?;
                            let new_storage =
                                (cs.fields[0].v & !fmask) | ((new_field.v & vmask) << min);
                            let nv = Value {
                                v: new_storage,
                                bits: 32,
                                signed: false,
                            };
                            if fname == b"alter" {
                                if live {
                                    self.write_back_bitpack(cs.parent_var, cs.parent_field, nv);
                                }
                                self.cpp.evaluation.last_struct = None;
                                v = Value::int(0);
                            } else {
                                let mut res = ConstStruct::empty();
                                res.class = cs.class;
                                res.count = 1;
                                res.fields[0] = nv;
                                self.cpp.evaluation.last_struct = Some(res);
                                self.cpp.evaluation.non_scalar = true;
                                v = nv;
                            }
                            continue;
                        }
                    }
                    if let Some(cs) = recv_struct
                        && cs.class != NONE
                        && !cs.is_proxy
                        && field_len > 0
                        && self.cpp_is_bitpack(cs.class)
                    {
                        if fname == b"raw" {
                            self.skip_balanced(system)?;
                            self.cpp.evaluation.last_struct = None;
                            v = Value {
                                v: cs.fields[0].v,
                                bits: 32,
                                signed: false,
                            };
                            continue;
                        }
                        if fname == b"read" {
                            self.skip_balanced(system)?;
                            let mut res = cs;
                            res.parent_var = NO_NAME;
                            res.parent_field = NONE;
                            self.cpp.evaluation.last_struct = Some(res);
                            v = cs.fields[0];
                            continue;
                        }
                        if fname == b"with" || fname == b"set" {
                            self.advance(system)?;
                            self.cpp.evaluation.last_struct = None;
                            self.cpp.evaluation.last_enum_tag = NONE;
                            let arg_v = if self.is(b"{") {
                                self.advance(system)?;
                                let ev = if self.is(b"}") {
                                    Value::int(0)
                                } else {
                                    self.eval_assignment(system, live)?
                                };
                                self.expect(system, b"}")?;
                                ev
                            } else if !self.is(b")") {
                                self.eval_assignment(system, live)?
                            } else {
                                Value::int(0)
                            };
                            let arg_s = self.cpp.evaluation.last_struct;
                            let arg_etag = self.cpp.evaluation.last_enum_tag;
                            self.expect(system, b")")?;
                            let mut ft_line = Line::new();
                            if targ_range.end > targ_range.start {
                                self.eval_extract_first_targ(system, targ_range, &mut ft_line)?;
                            } else if let Some(as_) = arg_s
                                && as_.class != NONE
                            {
                                ft_line.put(self.cpp.class_at(as_.class).lisp());
                            } else if arg_etag != NONE {
                                self.cpp_tag_lisp(arg_etag, &mut ft_line);
                            }
                            if live
                                && ft_line.length > 0
                                && let Some((min, max)) =
                                    self.eval_bitpack_field_info(system, cs.class, ft_line.get())?
                            {
                                let width = (max as u32).saturating_sub(min as u32) + 1;
                                let vmask: i128 = if width >= 64 {
                                    !0u64 as i128
                                } else {
                                    (1i128 << width) - 1
                                };
                                let fmask = vmask << (min as u32);
                                let new_storage =
                                    (cs.fields[0].v & !fmask) | ((arg_v.v & vmask) << (min as u32));
                                let nv = Value {
                                    v: new_storage,
                                    bits: 32,
                                    signed: false,
                                };
                                if fname == b"set" {
                                    let pvar = if cs.parent_var != NO_NAME {
                                        cs.parent_var
                                    } else {
                                        cs.name
                                    };
                                    self.write_back_bitpack(pvar, cs.parent_field, nv);
                                    self.cpp.evaluation.last_struct = None;
                                    v = Value::int(0);
                                } else {
                                    let mut res = ConstStruct::empty();
                                    res.class = cs.class;
                                    res.count = 1;
                                    res.fields[0] = nv;
                                    self.cpp.evaluation.last_struct = Some(res);
                                    self.cpp.evaluation.non_scalar = true;
                                    v = nv;
                                }
                                continue;
                            }
                            if live {
                                self.eval_unknown(b"Bitpack::with/set in constant evaluation");
                            }
                            continue;
                        }
                        if fname == b"get" && targ_range.end > targ_range.start {
                            self.skip_balanced(system)?;
                            let mut ft_line = Line::new();
                            self.eval_extract_first_targ(system, targ_range, &mut ft_line)?;
                            if live
                                && ft_line.length > 0
                                && let Some((min, max)) =
                                    self.eval_bitpack_field_info(system, cs.class, ft_line.get())?
                            {
                                let width = (max as u32).saturating_sub(min as u32) + 1;
                                let vmask: i128 = if width >= 64 {
                                    !0u64 as i128
                                } else {
                                    (1i128 << width) - 1
                                };
                                let fv = (cs.fields[0].v >> (min as u32)) & vmask;
                                self.cpp.evaluation.last_struct = None;
                                v = Value {
                                    v: fv,
                                    bits: 32,
                                    signed: false,
                                };
                                continue;
                            }
                            if live {
                                self.eval_unknown(b"Bitpack::get in constant evaluation");
                            }
                            continue;
                        }
                        if fname == b"member" && targ_range.end > targ_range.start {
                            self.skip_balanced(system)?;
                            let mut ft_line = Line::new();
                            self.eval_extract_first_targ(system, targ_range, &mut ft_line)?;
                            if live
                                && ft_line.length > 0
                                && let Some((min, max)) =
                                    self.eval_bitpack_field_info(system, cs.class, ft_line.get())?
                            {
                                let width = (max as u32).saturating_sub(min as u32) + 1;
                                let vmask: i128 = if width >= 64 {
                                    !0u64 as i128
                                } else {
                                    (1i128 << width) - 1
                                };
                                let fv = (cs.fields[0].v >> (min as u32)) & vmask;
                                let mut ps = ConstStruct::empty();
                                ps.class = cs.class;
                                ps.is_proxy = true;
                                ps.count = 3;
                                ps.fields[0] = cs.fields[0];
                                ps.fields[1] = Value::int(min as i128);
                                ps.fields[2] = Value::int(max as i128);
                                ps.parent_var = if cs.parent_var != NO_NAME {
                                    cs.parent_var
                                } else {
                                    cs.name
                                };
                                ps.parent_field = cs.parent_field;
                                ps.proxy_field_cls = self.cpp.class(ft_line.get());
                                self.cpp.evaluation.last_struct = Some(ps);
                                v = Value {
                                    v: fv,
                                    bits: 32,
                                    signed: false,
                                };
                                continue;
                            }
                            if live {
                                self.eval_unknown(b"Bitpack::member in constant evaluation");
                            }
                            continue;
                        }
                        if let Some((min, max, fcls)) =
                            self.eval_bitpack_accessor_info(system, cs.class, fname)?
                        {
                            self.skip_balanced(system)?;
                            let width = (max as u32).saturating_sub(min as u32) + 1;
                            let vmask: i128 = if width >= 64 {
                                !0u64 as i128
                            } else {
                                (1i128 << width) - 1
                            };
                            let fv = (cs.fields[0].v >> (min as u32)) & vmask;
                            let mut ps = ConstStruct::empty();
                            ps.class = cs.class;
                            ps.is_proxy = true;
                            ps.count = 3;
                            ps.fields[0] = cs.fields[0];
                            ps.fields[1] = Value::int(min as i128);
                            ps.fields[2] = Value::int(max as i128);
                            ps.parent_var = if cs.parent_var != NO_NAME {
                                cs.parent_var
                            } else {
                                cs.name
                            };
                            ps.parent_field = cs.parent_field;
                            ps.proxy_field_cls = fcls;
                            self.cpp.evaluation.last_struct = Some(ps);
                            v = Value {
                                v: fv,
                                bits: 32,
                                signed: false,
                            };
                            continue;
                        }
                    }
                    if let Some(cs) = recv_struct
                        && cs.class != NONE
                        && field_len > 0
                    {
                        self.advance(system)?;
                        let mut margs = [Value::int(0); PARAMS];
                        let mut margc = 0usize;
                        if !self.is(b")") {
                            loop {
                                let av = self.eval_assignment(system, live)?;
                                if margc < PARAMS {
                                    margs[margc] = av;
                                    margc += 1;
                                }
                                if !self.is(b",") {
                                    break;
                                }
                                self.advance(system)?;
                            }
                        }
                        self.expect(system, b")")?;
                        self.cpp.evaluation.place = NONE;
                        if !live {
                            continue;
                        }
                        if let Some(res) = self.eval_struct_method(
                            system,
                            live,
                            cs,
                            &field_buf[..field_len],
                            &margs,
                            margc,
                        )? {
                            v = res;
                            continue;
                        }
                        self.eval_unknown(b"member function call in constant evaluation");
                        continue;
                    }
                    self.advance(system)?;
                    while !self.is(b")") && self.t.kind != Kind::End {
                        let _ = self.eval_assignment(system, false)?;
                        if self.is(b",") {
                            self.advance(system)?;
                        }
                    }
                    self.expect(system, b")")?;
                }
                self.cpp.evaluation.place = NONE;
                if live {
                    self.eval_unknown(b"member access on literal class in constant evaluation");
                }
                continue;
            }
            if self.is(b"(") {
                self.skip_balanced(system)?;
                self.cpp.evaluation.place = NONE;
                if live {
                    self.eval_unknown(b"indirect or parenthesized call in constant evaluation");
                }
                continue;
            }
            return Ok(v);
        }
    }

    fn eval_primary(&mut self, system: &mut System, live: bool) -> Result<Value, Error> {
        self.cpp.evaluation.place = NONE;
        self.cpp.evaluation.array_id = NO_NAME;
        if self.t.kind == Kind::Identifier && self.t.name != NO_NAME {
            let local_name = self.t.name;
            let l = self.cpp.evaluation.local(local_name);
            if l != NONE {
                self.advance(system)?;
                self.cpp.evaluation.place = l;
                self.cpp.evaluation.array_id = local_name;
                self.cpp.evaluation.last_struct = self.lookup_const_struct(local_name, NONE);
                return Ok(self.cpp.evaluation.locals[l].value);
            }
        }
        let mut within = NONE;
        loop {
            let ns = if within == NONE {
                self.cpp_namespace_here()
            } else if self.is_name() {
                let (w, k) = self.cpp_word();
                self.cpp.namespace_in(within, &w[..k])
            } else {
                NONE
            };
            if ns == NONE {
                break;
            }
            self.advance(system)?;
            self.expect(system, b":")?;
            self.expect(system, b":")?;
            within = ns;
        }
        if within == NONE && self.cpp_is(b"decltype") {
            return self.eval_decltype_member(system, live);
        }
        if within == NONE && self.cpp_is(b"requires") {
            return self.eval_requires(system, live);
        }
        if within == NONE && self.is(b"[") {
            return self.eval_lambda_call(system, live);
        }
        if within != NONE
            && self.cpp.namespace_at(within).name() == b"magic_enum"
            && self.text() == b"enum_count"
        {
            self.advance(system)?;
            if self.is(b"<") {
                self.advance(system)?;
                let ety = self.eval_type(system)?;
                self.close_angle(system)?;
                if self.is(b"(") {
                    self.skip_balanced(system)?;
                }
                if !live {
                    return Ok(Value::int(0));
                }
                let mut canon = Line::new();
                self.canonical_types(ety.get(), &mut canon, 0);
                let tag_row = self.cpp_enum_tag_from_lisp(canon.get());
                if tag_row != NONE {
                    let mut names = [[0u8; 64]; 64];
                    let mut lens = [0usize; 64];
                    let mut vals = [0i128; 64];
                    let count =
                        self.cpp_enum_distinct_entries(tag_row, &mut names, &mut lens, &mut vals);
                    return Ok(Value {
                        v: count as i128,
                        bits: 32,
                        signed: false,
                    });
                }
                self.eval_unknown(b"magic_enum::enum_count on unknown enum type");
                return Ok(Value::int(0));
            }
        }
        if within != NONE
            && (self.cpp.namespace_at(within).name() == b"std"
                || self.cpp.namespace_at(within).name() == b"__1")
            && self.text() == b"make_tuple"
        {
            self.advance(system)?;
            self.expect(system, b"(")?;
            let mut cs = ConstStruct::empty();
            while !self.is(b")") && self.t.kind != Kind::End {
                if cs.count > 0 {
                    self.expect(system, b",")?;
                }
                self.cpp.evaluation.last_struct = None;
                let ev = self.eval_assignment(system, live)?;
                let es = self.cpp.evaluation.last_struct;
                if cs.count < STRUCT_FIELDS {
                    cs.fields[cs.count] = ev;
                    cs.elem_classes[cs.count] = match es {
                        Some(s) => s.class,
                        None => NONE,
                    };
                    cs.count += 1;
                }
            }
            self.expect(system, b")")?;
            self.cpp.evaluation.last_struct = Some(cs);
            self.cpp.evaluation.non_scalar = true;
            return Ok(if cs.count > 0 {
                cs.fields[0]
            } else {
                Value::int(0)
            });
        }
        if within != NONE
            && (self.cpp.namespace_at(within).name() == b"std"
                || self.cpp.namespace_at(within).name() == b"__1")
            && self.text() == b"get"
        {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            if self.is(b"<") {
                self.advance(system)?;
                let idx = self.eval_binary(system, live, 7)?;
                if self.is(b">") || self.is(b">>") {
                    self.close_angle(system)?;
                    if self.is(b"(") {
                        self.cpp_stop();
                        self.advance(system)?;
                        self.cpp.evaluation.last_struct = None;
                        let tv = self.eval_assignment(system, live)?;
                        let ts = self.cpp.evaluation.last_struct;
                        self.expect(system, b")")?;
                        if let Some(cs) = ts
                            && idx.v >= 0
                            && (idx.v as usize) < cs.count
                        {
                            let ui = idx.v as usize;
                            let ec = cs.elem_classes[ui];
                            if ec != NONE {
                                let mut res = ConstStruct::empty();
                                res.class = ec;
                                res.count = 1;
                                res.fields[0] = cs.fields[ui];
                                self.cpp.evaluation.last_struct = Some(res);
                                self.cpp.evaluation.non_scalar = true;
                            } else {
                                self.cpp.evaluation.last_struct = None;
                            }
                            return Ok(cs.fields[ui]);
                        }
                        return Ok(tv);
                    }
                }
            }
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
        }
        if (self.t.kind == Kind::TypedefName || self.t.kind == Kind::Identifier)
            && (self.text() == b"__find_exactly_one_t"
                || self.text() == b"__find_exactly_one_checked")
        {
            self.advance(system)?;
            if self.is(b"<") {
                self.advance(system)?;
                let target = self.eval_type(system)?;
                if self.is(b"...") {
                    self.advance(system)?;
                }
                let mut target_canon = Line::new();
                self.canonical_types(target.get(), &mut target_canon, 0);
                let mut found_idx: Option<usize> = None;
                let mut idx = 0usize;
                while self.is(b",") {
                    self.advance(system)?;
                    let arg = self.eval_type(system)?;
                    if self.is(b"...") {
                        self.advance(system)?;
                    }
                    let mut arg_canon = Line::new();
                    self.canonical_types(arg.get(), &mut arg_canon, 0);
                    if !target_canon.overflow
                        && !arg_canon.overflow
                        && target_canon.get() == arg_canon.get()
                    {
                        found_idx = Some(idx);
                    }
                    idx += 1;
                }
                self.close_angle(system)?;
                if self.is(b":") {
                    self.advance(system)?;
                    self.expect(system, b":")?;
                    if self.is_name() {
                        self.advance(system)?;
                    }
                }
                if !live {
                    return Ok(Value::int(0));
                }
                if let Some(k) = found_idx {
                    return Ok(Value {
                        v: k as i128,
                        bits: 32,
                        signed: false,
                    });
                }
                self.eval_unknown(b"__find_exactly_one_t type not found");
                return Ok(Value::int(0));
            }
        }
        if (self.t.kind == Kind::TypedefName || self.t.kind == Kind::Identifier)
            && (self.text() == b"is_invocable_v"
                || self.text() == b"is_invocable"
                || self.text() == b"is_invocable_r_v"
                || self.text() == b"is_invocable_r"
                || self.text() == b"is_void_v"
                || self.text() == b"is_void"
                || self.text() == b"is_same_v"
                || self.text() == b"is_same"
                || self.text() == b"is_convertible_v"
                || self.text() == b"is_convertible"
                || self.text() == b"convertible_to")
        {
            let is_inv_r = self.text() == b"is_invocable_r_v" || self.text() == b"is_invocable_r";
            let is_inv =
                is_inv_r || self.text() == b"is_invocable_v" || self.text() == b"is_invocable";
            let is_same = self.text() == b"is_same_v" || self.text() == b"is_same";
            let is_conv = self.text() == b"is_convertible_v"
                || self.text() == b"is_convertible"
                || self.text() == b"convertible_to";
            let is_v = self.text() == b"is_invocable_v"
                || self.text() == b"is_invocable_r_v"
                || self.text() == b"is_void_v"
                || self.text() == b"is_same_v"
                || self.text() == b"is_convertible_v"
                || self.text() == b"convertible_to";
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            if self.is(b"<") {
                let _ = self.cpp_range(start);
                if !live {
                    self.skip_angles(system)?;
                    if !is_v && self.is(b":") {
                        self.advance(system)?;
                        self.expect(system, b":")?;
                        if self.is_name() {
                            self.advance(system)?;
                        }
                    }
                    return Ok(Value::boolean(false));
                }
                self.advance(system)?;
                let first_ty = self.eval_type(system)?;
                if self.is(b"...") {
                    self.advance(system)?;
                }
                let mut second_ty = Line::new();
                let mut had_second = false;
                while self.is(b",") {
                    self.advance(system)?;
                    let arg_ty = self.eval_type(system)?;
                    if !had_second {
                        second_ty = arg_ty;
                        had_second = true;
                    }
                    if self.is(b"...") {
                        self.advance(system)?;
                    }
                }
                self.close_angle(system)?;
                if !is_v && self.is(b":") {
                    self.advance(system)?;
                    self.expect(system, b":")?;
                    if self.is_name() {
                        self.advance(system)?;
                    }
                }
                if !live {
                    return Ok(Value::boolean(false));
                }
                let mut cur = Line::new();
                if is_inv_r && had_second {
                    cur.put(second_ty.get());
                } else {
                    cur.put(first_ty.get());
                }
                if cur.get().starts_with(b"(typeof ") && cur.get().ends_with(b")") {
                    let inner = &cur.get()[8..cur.get().len() - 1];
                    let mut wl = Lisp::new();
                    if let Some(wn) = wl.read(inner) {
                        let mut wt = Line::new();
                        if self.written_type(system, &wl, wn, &mut wt, 0)? && wt.length > 0 {
                            cur = wt;
                        }
                    }
                }
                let mut canon = Line::new();
                self.canonical_types(cur.get(), &mut canon, 0);
                if is_same || is_conv {
                    let mut cur2 = Line::new();
                    cur2.put(second_ty.get());
                    if cur2.get().starts_with(b"(typeof ") && cur2.get().ends_with(b")") {
                        let inner = &cur2.get()[8..cur2.get().len() - 1];
                        let mut wl = Lisp::new();
                        if let Some(wn) = wl.read(inner) {
                            let mut wt = Line::new();
                            if self.written_type(system, &wl, wn, &mut wt, 0)? && wt.length > 0 {
                                cur2 = wt;
                            }
                        }
                    }
                    let mut canon2 = Line::new();
                    self.canonical_types(cur2.get(), &mut canon2, 0);
                    if is_same {
                        return Ok(Value::boolean(canon.get() == canon2.get()));
                    }
                    let ok = match self.converts(system, canon.get(), canon2.get())? {
                        Some(v) => v,
                        None => false,
                    };
                    return Ok(Value::boolean(ok));
                }
                let mut s = canon.get();
                loop {
                    if s.starts_with(b"(const ") && s.ends_with(b")") {
                        s = &s[7..s.len() - 1];
                    } else if s.starts_with(b"(volatile ") && s.ends_with(b")") {
                        s = &s[10..s.len() - 1];
                    } else if is_inv && s.starts_with(b"(lease read ") && s.ends_with(b")") {
                        s = &s[12..s.len() - 1];
                    } else if is_inv && s.starts_with(b"(lease write ") && s.ends_with(b")") {
                        s = &s[13..s.len() - 1];
                    } else if is_inv && s.starts_with(b"(rref ") && s.ends_with(b")") {
                        s = &s[6..s.len() - 1];
                    } else if is_inv && s.starts_with(b"(ptr ") && s.ends_with(b")") {
                        s = &s[5..s.len() - 1];
                    } else {
                        break;
                    }
                }
                if is_inv {
                    let mut ok = s.starts_with(b"(fn ");
                    if !ok {
                        let c = self.cpp.class(s);
                        if c != NONE {
                            let (mk, _) = self.cpp.member(c, b"operator()");
                            if mk != NONE {
                                ok = true;
                                if !is_inv_r && had_second {
                                    let mem = self.cpp.member_at(mk);
                                    if mem.template == NONE && mem.signature.1 > mem.signature.0 {
                                        let mut msig = Line::new();
                                        self.cpp_get(system, mem.signature, &mut msig)?;
                                        let mut ml = Lisp::new();
                                        if let Some(mf) = ml.read(msig.get()) {
                                            let mps = super::classes::fn_parameters(&ml, mf);
                                            if mps != NIL {
                                                let p0 = ml.first(mps);
                                                let p_arg = if p0 != NIL && ml.bytes(p0) == b"this"
                                                {
                                                    super::lisp::parameter(&ml, p0).1
                                                } else {
                                                    p0
                                                };
                                                if p_arg != NIL {
                                                    let (p1_ty, _) =
                                                        super::lisp::parameter(&ml, p_arg);
                                                    if p1_ty != NIL {
                                                        let mut arg_c = Line::new();
                                                        self.canonical_types(
                                                            second_ty.get(),
                                                            &mut arg_c,
                                                            0,
                                                        );
                                                        let mut par_c = Line::new();
                                                        self.canonical_types(
                                                            ml.bytes(p1_ty),
                                                            &mut par_c,
                                                            0,
                                                        );
                                                        if !arg_c.overflow
                                                            && !par_c.overflow
                                                            && let Ok(Some(false)) = self.converts(
                                                                system,
                                                                arg_c.get(),
                                                                par_c.get(),
                                                            )
                                                        {
                                                            ok = false;
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return Ok(Value::boolean(ok));
                }
                return Ok(Value::boolean(s == b"void"));
            }
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
        }
        if (self.t.kind == Kind::TypedefName || self.t.kind == Kind::Identifier)
            && let Some(v) = self.eval_class_member(system, live, within)?
        {
            return Ok(v);
        }
        match self.t.kind {
            Kind::Number => {
                let text = self.text();
                if Literal::is_floating(text) {
                    self.advance(system)?;
                    if live {
                        self.eval_unknown(b"floating-point constant evaluation");
                    }
                    return Ok(Value::int(0));
                }
                let i = match Literal::integer(text) {
                    Some(i) if !i.overflow => i,
                    _ => return Err(self.expected(b"an integer constant")),
                };
                let v = i.value as i128;
                let long: u8 = if self.long64 { 64 } else { 32 };
                let decimal = i.radix == 10;
                let least: u8 = if i.longs >= 2 {
                    64
                } else if i.longs == 1 {
                    long
                } else {
                    32
                };
                let (bits, signed) = if least == 32 && !i.unsigned && v <= 0x7fff_ffff {
                    (32, true)
                } else if least == 32 && v <= 0xffff_ffff && (i.unsigned || !decimal) {
                    (32, false)
                } else if !i.unsigned && v <= i64::MAX as i128 {
                    (64, true)
                } else {
                    (64, false)
                };
                self.advance(system)?;
                Ok(Value { v, bits, signed })
            }
            Kind::Character => {
                let c = Literal::character(self.text(), self.pp.signed_char);
                self.advance(system)?;
                match c {
                    Some(c) => Ok(Value {
                        v: c as i128,
                        bits: 8,
                        signed: self.pp.signed_char,
                    }),
                    None => Err(self.expected(b"a character constant")),
                }
            }
            Kind::Identifier => {
                let (w, n) = self.cpp_word();
                let word = &w[..n];
                match word {
                    b"true" | b"false" => {
                        let b = word == b"true";
                        self.advance(system)?;
                        return Ok(Value::boolean(b));
                    }
                    b"nullptr" => {
                        self.advance(system)?;
                        return Ok(Value::int(0));
                    }
                    b"static_cast" | b"reinterpret_cast" | b"const_cast" => {
                        self.advance(system)?;
                        self.expect(system, b"<")?;
                        let t = self.eval_type(system)?;
                        self.close_angle(system)?;
                        self.expect(system, b"(")?;
                        let v = self.eval_assignment(system, live)?;
                        self.expect(system, b")")?;
                        return self.eval_cast(system, t.get(), v, live);
                    }
                    b"__builtin_bswap16" | b"__builtin_bswap32" | b"__builtin_bswap64" => {
                        let mut op = [0u8; 32];
                        let on = word.len().min(32);
                        op[..on].copy_from_slice(&word[..on]);
                        self.advance(system)?;
                        self.expect(system, b"(")?;
                        let arg = self.eval_assignment(system, live)?;
                        self.expect(system, b")")?;
                        let res: u64 = match &op[..on] {
                            b"__builtin_bswap16" => (arg.v as u16).swap_bytes() as u64,
                            b"__builtin_bswap32" => (arg.v as u32).swap_bytes() as u64,
                            _ => (arg.v as u64).swap_bytes(),
                        };
                        return Ok(Value::int(res as i128));
                    }
                    b"__builtin_clz"
                    | b"__builtin_clzl"
                    | b"__builtin_clzll"
                    | b"__builtin_ctz"
                    | b"__builtin_ctzl"
                    | b"__builtin_ctzll"
                    | b"__builtin_popcount"
                    | b"__builtin_popcountl"
                    | b"__builtin_popcountll" => {
                        let mut op = [0u8; 32];
                        let on = word.len().min(32);
                        op[..on].copy_from_slice(&word[..on]);
                        self.advance(system)?;
                        self.expect(system, b"(")?;
                        let arg = self.eval_assignment(system, live)?;
                        self.expect(system, b")")?;
                        let res: u32 = match &op[..on] {
                            b"__builtin_clz" => (arg.v as u32).leading_zeros(),
                            b"__builtin_clzl" => {
                                if self.long64 {
                                    (arg.v as u64).leading_zeros()
                                } else {
                                    (arg.v as u32).leading_zeros()
                                }
                            }
                            b"__builtin_clzll" => (arg.v as u64).leading_zeros(),
                            b"__builtin_ctz" => (arg.v as u32).trailing_zeros(),
                            b"__builtin_ctzl" => {
                                if self.long64 {
                                    (arg.v as u64).trailing_zeros()
                                } else {
                                    (arg.v as u32).trailing_zeros()
                                }
                            }
                            b"__builtin_ctzll" => (arg.v as u64).trailing_zeros(),
                            b"__builtin_popcount" => (arg.v as u32).count_ones(),
                            b"__builtin_popcountl" => {
                                if self.long64 {
                                    (arg.v as u64).count_ones()
                                } else {
                                    (arg.v as u32).count_ones()
                                }
                            }
                            _ => (arg.v as u64).count_ones(),
                        };
                        return Ok(Value::int(res as i128));
                    }
                    b"__builtin_strlen" => {
                        self.advance(system)?;
                        self.expect(system, b"(")?;
                        let mut len = 0i128;
                        if self.t.kind == Kind::StringLiteral {
                            let s = self.text();
                            if s.len() >= 2 {
                                len = (s.len() - 2) as i128;
                            }
                            self.advance(system)?;
                        } else {
                            let _ = self.eval_assignment(system, live)?;
                            if live {
                                self.eval_unknown(b"`__builtin_strlen` on non-literal");
                            }
                        }
                        self.expect(system, b")")?;
                        return Ok(Value {
                            v: len,
                            bits: 64,
                            signed: false,
                        });
                    }
                    b"__builtin_memcmp"
                    | b"__builtin_char_memchr"
                    | b"__builtin_memcpy"
                    | b"__builtin_memmove" => {
                        self.advance(system)?;
                        self.expect(system, b"(")?;
                        while !self.is(b")") && self.t.kind != Kind::End {
                            let _ = self.eval_assignment(system, false)?;
                            if self.is(b",") {
                                self.advance(system)?;
                            }
                        }
                        self.expect(system, b")")?;
                        if live {
                            self.eval_unknown(b"libc++ memory builtin in constant evaluation");
                        }
                        return Ok(Value::int(0));
                    }
                    b"new" => {
                        self.advance(system)?;
                        let _ = self.eval_type(system)?;
                        if self.is(b"[") {
                            self.advance(system)?;
                            let _ = self.eval_assignment(system, live)?;
                            self.expect(system, b"]")?;
                        }
                        if self.is(b"(") || self.is(b"{") {
                            self.skip_balanced(system)?;
                        }
                        if live {
                            self.eval_unknown(b"dynamic constexpr allocation");
                        }
                        return Ok(Value::int(1));
                    }
                    b"delete" => {
                        self.advance(system)?;
                        if self.is(b"[") {
                            self.advance(system)?;
                            self.expect(system, b"]")?;
                        }
                        let _ = self.eval_unary(system, live)?;
                        return Ok(Value::int(0));
                    }
                    b"static_assert" => {
                        self.advance(system)?;
                        if live {
                            self.eval_unknown(b"`static_assert` in constant evaluation");
                        }
                        return Ok(Value::int(0));
                    }
                    b"this" => {
                        self.advance(system)?;
                        if let Some(cs) = self.cpp.evaluation.this_struct {
                            self.cpp.evaluation.last_struct = Some(cs);
                            self.cpp.evaluation.non_scalar = true;
                            return Ok(if cs.count > 0 {
                                cs.fields[0]
                            } else {
                                Value::int(0)
                            });
                        }
                        if live {
                            self.eval_unknown(b"`this` in constant evaluation");
                        }
                        return Ok(Value::int(0));
                    }
                    _ => {}
                }
                if is_trait(word) {
                    return self.eval_trait(system, live, word);
                }
                let name = if self.t.name != NO_NAME {
                    self.t.name
                } else {
                    self.pp.lookup(system, word)?
                };
                self.advance(system)?;
                if within == NONE && !self.is(b"(") && !self.is(b":") {
                    let l = self.cpp.evaluation.local(name);
                    if l != NONE {
                        self.cpp.evaluation.place = l;
                        self.cpp.evaluation.array_id = name;
                        self.cpp.evaluation.last_struct = self.lookup_const_struct(name, NONE);
                        return Ok(self.cpp.evaluation.locals[l].value);
                    }
                }
                if self.is(b"(") {
                    let f = self.eval_function(name, within);
                    if f != NONE {
                        return self.eval_call(system, live, f);
                    }
                }
                if self.is(b"<") || self.is(b"(") {
                    if within == NONE && self.cpp.class != NONE {
                        let smt = self.cpp.static_member_template(self.cpp.class, word);
                        if smt != NONE {
                            return self.eval_template_call(system, live, smt);
                        }
                    }
                    let concept = if self.is(b"<") {
                        self.cpp_expression_template_in(word, within)
                    } else {
                        NONE
                    };
                    if concept != NONE && self.is(b"<") {
                        return self.eval_concept_id(system, live, concept);
                    }
                    if (word == b"max" || word == b"min") && within != NONE && self.is(b"(") {
                        self.advance(system)?;
                        let a = self.eval_assignment(system, live)?;
                        self.expect(system, b",")?;
                        let b = self.eval_assignment(system, live)?;
                        self.expect(system, b")")?;
                        let take_a = if word == b"max" {
                            a.v >= b.v
                        } else {
                            a.v <= b.v
                        };
                        return Ok(if take_a { a } else { b });
                    }
                    let function_template = if within != NONE {
                        self.cpp.template_in(within, word)
                    } else {
                        self.cpp.template(word)
                    };
                    if function_template != NONE && (self.is(b"<") || self.is(b"(")) {
                        let chosen = if self.cpp.template_at(function_template).owner != NONE {
                            function_template
                        } else {
                            self.cpp_value_overload(system, function_template)?
                        };
                        return self.eval_template_call(system, live, chosen);
                    }
                    if self.is(b"<") {
                        let left_out = self.cpp_is_poisoned(word)
                            || (within != NONE && self.cpp.is_left_out_in(within, word))
                            || self.cpp.is_left_out_in(self.cpp.namespace, word);
                        let template = self.cpp.class_template(word) != NONE || left_out;
                        if template {
                            self.skip_angles(system)?;
                            if self.is(b":") {
                                let start = self.cpp_record(system)?;
                                self.advance(system)?;
                                if self.is(b":") {
                                    let _ = self.cpp_range(start);
                                    self.advance(system)?;
                                    if self.is_name() {
                                        self.advance(system)?;
                                    }
                                } else {
                                    let r = self.cpp_range(start);
                                    self.cpp_replay(system, r.start, r.end, NONE)?;
                                }
                            }
                            if self.is(b"(") || self.is(b"{") {
                                self.skip_balanced(system)?;
                            }
                            if live {
                                self.eval_unknown(b"template-id in constant evaluation");
                            }
                            return Ok(Value::int(0));
                        }
                    }
                }
                if self.is(b":") {
                    let start = self.cpp_record(system)?;
                    self.advance(system)?;
                    if self.is(b":") {
                        let _ = self.cpp_range(start);
                        self.advance(system)?;
                        let mut tag_row = NONE;
                        if within == NONE && self.cpp.class != NONE {
                            let mut ti = 0;
                            while ti < self.cpp.tag_count {
                                let (tname, tkind, tlen) = self.cpp.tags[ti];
                                if self.cpp.tag_classes[ti] == self.cpp.class
                                    && tkind == b"enum."
                                    && &tname[..tlen] == word
                                {
                                    tag_row = ti;
                                }
                                ti += 1;
                            }
                        }
                        if tag_row != NONE && self.is_name() {
                            let (ew, en) = self.cpp_word();
                            let ev =
                                self.cpp_class_enumerator_value(0x4000_0000 | tag_row, &ew[..en]);
                            self.advance(system)?;
                            if !live {
                                return Ok(Value::int(0));
                            }
                            return match ev {
                                Some(v) => Ok(Value::int(v)),
                                None => {
                                    self.eval_unknown(
                                        b"nested enum enumerator without known value",
                                    );
                                    Ok(Value::int(0))
                                }
                            };
                        }
                        if self.is_name() {
                            self.advance(system)?;
                        }
                        if self.is(b"(") {
                            self.skip_balanced(system)?;
                        }
                        if live {
                            self.eval_unknown(b"qualified name in constant evaluation");
                        }
                        return Ok(Value::int(0));
                    }
                    let r = self.cpp_range(start);
                    self.cpp_replay(system, r.start, r.end, NONE)?;
                }
                if self.is(b"{") || self.is(b"(") {
                    let cls = if within != NONE {
                        match self.cpp.type_in(
                            within,
                            word,
                            self.scope.depth,
                            super::state::USING_STEPS,
                        ) {
                            super::state::Found::Class(c) => c,
                            _ => NONE,
                        }
                    } else {
                        self.cpp_class_or_typedef(word)
                    };
                    if cls != NONE {
                        let close: &[u8] = if self.is(b"{") { b"}" } else { b")" };
                        self.advance(system)?;
                        let mut elems = [Value::int(0); STRUCT_FIELDS];
                        let mut elem_count = 0usize;
                        let fv = if self.is(close) {
                            Value::int(0)
                        } else {
                            let first = self.eval_assignment(system, live)?;
                            elems[0] = first;
                            elem_count = 1;
                            while self.is(b",") {
                                self.advance(system)?;
                                if self.is(close) {
                                    break;
                                }
                                let nv = self.eval_assignment(system, live)?;
                                if elem_count < STRUCT_FIELDS {
                                    elems[elem_count] = nv;
                                    elem_count += 1;
                                }
                            }
                            first
                        };
                        self.expect(system, close)?;
                        let mut cs = ConstStruct::empty();
                        cs.class = cls;
                        let fc = self.cpp_class_field_count(cls);
                        cs.count = if fc > elem_count { fc } else { elem_count }.min(STRUCT_FIELDS);
                        let mut fi = 0usize;
                        while fi < elem_count && fi < STRUCT_FIELDS {
                            cs.fields[fi] = elems[fi];
                            fi += 1;
                        }
                        self.cpp.evaluation.last_struct = Some(cs);
                        self.cpp.evaluation.non_scalar = true;
                        return Ok(fv);
                    }
                }
                if self.is(b"(") {
                    if (word == b"max" || word == b"min") && within != NONE {
                        self.advance(system)?;
                        let a = self.eval_assignment(system, live)?;
                        self.expect(system, b",")?;
                        let b = self.eval_assignment(system, live)?;
                        self.expect(system, b")")?;
                        let take_a = if word == b"max" {
                            a.v >= b.v
                        } else {
                            a.v <= b.v
                        };
                        return Ok(if take_a { a } else { b });
                    }
                    let f = self.eval_function(name, within);
                    if f == NONE {
                        if within == NONE
                            && let Some(cs) = self.cpp.evaluation.this_struct
                            && cs.class != NONE
                            && self.cpp.member(cs.class, word).0 != NONE
                        {
                            self.advance(system)?;
                            let mut margs = [Value::int(0); PARAMS];
                            let mut margc = 0usize;
                            while !self.is(b")") && self.t.kind != Kind::End {
                                if margc > 0 {
                                    self.expect(system, b",")?;
                                }
                                let av = self.eval_assignment(system, live)?;
                                if margc < PARAMS {
                                    margs[margc] = av;
                                    margc += 1;
                                }
                            }
                            self.expect(system, b")")?;
                            if let Some(rv) =
                                self.eval_struct_method(system, live, cs, word, &margs, margc)?
                            {
                                return Ok(rv);
                            }
                            return Ok(Value::int(0));
                        }
                        if within == NONE && self.cpp.class != NONE {
                            let (mk, _) = self.cpp.member(self.cpp.class, word);
                            if mk != NONE {
                                let mem = self.cpp.member_at(mk);
                                if mem.role == Role::Method
                                    && mem.static_
                                    && mem.template == NONE
                                    && mem.body.1 > mem.body.0
                                    && mem.signature.1 > mem.signature.0
                                    && let Some(row) = self.eval_member_constexpr(system, mk)?
                                {
                                    let inst = self.cpp.instance_of(mem.class);
                                    return self.eval_call_row(system, live, row, mem.class, inst);
                                }
                            }
                        }
                        if live {
                            self.eval_unknown(b"a call of a function that is not `constexpr` (or not an integer function)");
                        }
                        self.advance(system)?;
                        self.cpp_skip_until(system, b")", b")")?;
                        self.advance(system)?;
                        return Ok(Value::int(0));
                    }
                    return self.eval_call(system, live, f);
                }
                if !live {
                    return Ok(Value::int(0));
                }
                if within == NONE && word == b"__cheriot_minimum_stack__" {
                    return Ok(Value {
                        v: self.cpp.minimum_stack as i128,
                        bits: 32,
                        signed: false,
                    });
                }
                let l = self.cpp.evaluation.local(name);
                if l != NONE {
                    self.cpp.evaluation.place = l;
                    self.cpp.evaluation.array_id = name;
                    self.cpp.evaluation.last_struct = self.lookup_const_struct(name, NONE);
                    return Ok(self.cpp.evaluation.locals[l].value);
                }
                if within == NONE
                    && self.cpp.class != NONE
                    && let Some(cs) = self.lookup_const_struct(name, self.cpp.class)
                {
                    self.cpp.evaluation.last_struct = Some(cs);
                    self.cpp.evaluation.non_scalar = true;
                    return Ok(if cs.count > 0 {
                        cs.fields[0]
                    } else {
                        Value::int(0)
                    });
                }
                if let Some(cs) = self.lookup_const_struct(name, NONE) {
                    self.cpp.evaluation.last_struct = Some(cs);
                    self.cpp.evaluation.non_scalar = true;
                    return Ok(if cs.count > 0 {
                        cs.fields[0]
                    } else {
                        Value::int(0)
                    });
                }
                if let Some(v) = self.eval_constant(name, within) {
                    self.cpp.evaluation.array_id = name;
                    return Ok(v);
                }
                if within == NONE && name != NO_NAME {
                    let vv = self.cpp.variable(name, self.scope.depth);
                    if vv != NONE {
                        let vcls = self.cpp.variables[vv].class;
                        if vcls != NONE {
                            if self.is(b".") || self.is(b"->") {
                                let saved = self.cpp_record(system)?;
                                self.advance(system)?;
                                if self.is_name() {
                                    let (mw, ml) = self.cpp_word();
                                    if let Some(iv) =
                                        self.cpp_class_enumerator_value(vcls, &mw[..ml])
                                    {
                                        self.cpp_stop();
                                        self.advance(system)?;
                                        return Ok(Value::int(iv));
                                    }
                                }
                                let r = self.cpp_range(saved);
                                self.cpp_replay(system, r.start, r.end, NONE)?;
                            }
                            let cls_row = self.cpp.class_at(vcls);
                            let cl = cls_row.lisp();
                            if (cl.starts_with(b"std.__1.integral_constant<")
                                || cl.starts_with(b"std.integral_constant<"))
                                && let Some(iv) = self.cpp_class_enumerator_value(vcls, b"value")
                            {
                                return Ok(Value::int(iv));
                            }
                        }
                    }
                }
                if within == NONE
                    && self.cpp.class != NONE
                    && let Some(v) = self.cpp_class_enumerator_value(self.cpp.class, word)
                {
                    return Ok(Value::int(v));
                }
                self.eval_unknown(b"a name that is not a `constexpr` variable or parameter");
                Ok(Value::int(0))
            }
            Kind::TypedefName => {
                let tok_name = self.t.name;
                let (w, wl) = self.cpp_word();
                let word = &w[..wl];
                if within == NONE && self.cpp.class != NONE {
                    if let Some(v) = self.cpp_class_enumerator_value(self.cpp.class, word) {
                        self.advance(system)?;
                        return Ok(Value::int(v));
                    }
                    if self.cpp.class_constant(self.cpp.class, word) != NONE {
                        self.advance(system)?;
                        if live {
                            self.eval_unknown(b"a class constant with unknown value");
                        }
                        return Ok(Value::int(0));
                    }
                }
                let mut ty = [0u8; super::state::TYPE];
                let b = self.cpp.bound(word);
                let tn = if b != NONE {
                    let bind = self.cpp.binding_at(b);
                    let bl = bind.lisp();
                    if bl.starts_with(b"(the ") && bl.ends_with(b")") {
                        if let Some(cs) = self.parse_struct_nttp(bl) {
                            self.advance(system)?;
                            self.cpp.evaluation.last_struct = Some(cs);
                            self.cpp.evaluation.non_scalar = true;
                            return Ok(if cs.count > 0 {
                                cs.fields[0]
                            } else {
                                Value::int(0)
                            });
                        }
                        let mut sp = bl.len() - 1;
                        while sp > 5 && bl[sp - 1] != b' ' {
                            sp -= 1;
                        }
                        let mut num: i128 = 0;
                        let mut neg = false;
                        let mut idx = sp;
                        if idx < bl.len() - 1 && bl[idx] == b'-' {
                            neg = true;
                            idx += 1;
                        }
                        let mut ok_num = idx < bl.len() - 1;
                        while idx < bl.len() - 1 {
                            if bl[idx].is_ascii_digit() {
                                num = num.wrapping_mul(10).wrapping_add((bl[idx] - b'0') as i128);
                            } else {
                                ok_num = false;
                                break;
                            }
                            idx += 1;
                        }
                        if ok_num {
                            self.advance(system)?;
                            self.cpp.evaluation.non_scalar = true;
                            return Ok(Value {
                                v: if neg { -num } else { num },
                                bits: 32,
                                signed: neg,
                            });
                        }
                    }
                    let l = bl.len().min(ty.len());
                    ty[..l].copy_from_slice(&bl[..l]);
                    l
                } else if within == NONE
                    && self.cpp.class != NONE
                    && self.cpp.member_typedef_visible(self.cpp.class, word) != NONE
                {
                    let td = self.cpp.member_typedef_visible(self.cpp.class, word);
                    self.cpp.typedef_type(td, &mut ty)
                } else {
                    let f = if within != NONE {
                        self.cpp
                            .type_in(within, word, self.scope.depth, super::state::USING_STEPS)
                    } else {
                        self.cpp.type_named(word, self.scope.depth)
                    };
                    if let super::state::Found::Typedef(td) = f {
                        self.cpp.typedef_type(td, &mut ty)
                    } else {
                        let l = wl.min(ty.len());
                        ty[..l].copy_from_slice(&word[..l]);
                        l
                    }
                };
                self.advance(system)?;
                if self.is(b":") {
                    let mut tag_row = NONE;
                    if within == NONE && self.cpp.class != NONE {
                        let mut ti = 0;
                        while ti < self.cpp.tag_count {
                            let (tname, tkind, tlen) = self.cpp.tags[ti];
                            if self.cpp.tag_classes[ti] == self.cpp.class
                                && tkind == b"enum."
                                && &tname[..tlen] == word
                            {
                                tag_row = ti;
                            }
                            ti += 1;
                        }
                    }
                    if tag_row == NONE {
                        let found = if within != NONE {
                            self.cpp.type_in(
                                within,
                                word,
                                self.scope.depth,
                                super::state::USING_STEPS,
                            )
                        } else {
                            self.cpp.type_named(word, self.scope.depth)
                        };
                        if let super::state::Found::Tag(ti) = found
                            && self.cpp.tags[ti].1 == b"enum."
                        {
                            tag_row = ti;
                        }
                    }
                    if tag_row != NONE {
                        self.advance(system)?;
                        self.expect(system, b":")?;
                        let (ew, en) = self.cpp_word();
                        let ev = self.cpp_class_enumerator_value(0x4000_0000 | tag_row, &ew[..en]);
                        self.advance(system)?;
                        if !live {
                            return Ok(Value::int(0));
                        }
                        return match ev {
                            Some(v) => Ok(Value::int(v)),
                            None => {
                                self.eval_unknown(b"scoped enum enumerator without known value");
                                Ok(Value::int(0))
                            }
                        };
                    }
                }
                if self.is(b"(") || self.is(b"{") {
                    let is_brace = self.is(b"{");
                    let close: &[u8] = if is_brace { b"}" } else { b")" };
                    let is_perm_set = is_brace
                        && (word == b"PermissionSet" || ty[..tn].ends_with(b"PermissionSet"));
                    self.advance(system)?;
                    if is_perm_set {
                        let mut mask: i128 = 0;
                        while !self.is(b"}") && self.t.kind != Kind::End {
                            let elem = self.eval_assignment(system, live)?;
                            if live {
                                mask |= 1i128 << (elem.v as u32 & 31);
                            }
                            if self.is(b",") {
                                self.advance(system)?;
                            } else {
                                break;
                            }
                        }
                        self.expect(system, b"}")?;
                        self.cpp.evaluation.non_scalar = true;
                        return Ok(Value {
                            v: mask,
                            bits: 32,
                            signed: false,
                        });
                    }
                    let mut elems = [Value::int(0); STRUCT_FIELDS];
                    let mut elem_count = 0usize;
                    let v = if self.is(close) {
                        Value::int(0)
                    } else {
                        let first = self.eval_assignment(system, live)?;
                        elems[0] = first;
                        elem_count = 1;
                        while self.is(b",") {
                            self.advance(system)?;
                            if self.is(close) {
                                break;
                            }
                            let next_v = self.eval_assignment(system, live)?;
                            if elem_count < STRUCT_FIELDS {
                                elems[elem_count] = next_v;
                                elem_count += 1;
                            }
                        }
                        first
                    };
                    self.expect(system, close)?;
                    let mut ccanon = Line::new();
                    self.canonical_types(&ty[..tn], &mut ccanon, 0);
                    let mut cs_cls = self.cpp.class(ccanon.get());
                    if cs_cls == NONE && within == NONE && self.cpp.class != NONE {
                        cs_cls = self.cpp.nested_class_visible(self.cpp.class, word);
                    }
                    if cs_cls != NONE {
                        let mut cs = ConstStruct::empty();
                        cs.class = cs_cls;
                        let fc = self.cpp_class_field_count(cs_cls);
                        cs.count = if fc > elem_count { fc } else { elem_count }.min(STRUCT_FIELDS);
                        let mut fi = 0;
                        while fi < elem_count && fi < STRUCT_FIELDS {
                            cs.fields[fi] = elems[fi];
                            fi += 1;
                        }
                        self.cpp.evaluation.last_struct = Some(cs);
                        self.cpp.evaluation.non_scalar = true;
                        return Ok(v);
                    }
                    return self.eval_cast(system, &ty[..tn], v, live);
                }
                if (self.cpp.generic || self.cpp.dependent) && self.cpp_declaring_name(tok_name) {
                    if live {
                        self.eval_unknown(b"a template parameter of a generic read");
                    }
                    return Ok(Value::int(0));
                }
                Err(self.expected(b"a constant expression"))
            }
            Kind::Keyword
                if match self.t.keyword {
                    Keyword::Bool
                    | Keyword::Char
                    | Keyword::Short
                    | Keyword::Int
                    | Keyword::Long
                    | Keyword::Unsigned
                    | Keyword::Signed
                    | Keyword::Int128T
                    | Keyword::Uint128T
                    | Keyword::IntcapT
                    | Keyword::UintcapT => true,
                    _ => false,
                } =>
            {
                let kw = self.t.keyword;
                self.advance(system)?;
                let close: &[u8] = if self.is(b"{") {
                    b"}"
                } else if self.is(b"(") {
                    b")"
                } else {
                    return Err(self.expected(b"a constant expression"));
                };
                self.advance(system)?;
                let v = if self.is(close) {
                    Value::int(0)
                } else {
                    self.eval_assignment(system, live)?
                };
                self.expect(system, close)?;
                let tname: &[u8] = match kw {
                    Keyword::Bool => b"_Bool",
                    Keyword::Char => b"char",
                    Keyword::Short => b"short",
                    Keyword::Int => b"int",
                    Keyword::Long => b"long",
                    Keyword::Unsigned => b"unsigned",
                    Keyword::Signed => b"int",
                    Keyword::Int128T => b"__int128",
                    Keyword::Uint128T => b"unsigned-__int128",
                    Keyword::IntcapT => b"intcap",
                    Keyword::UintcapT => b"uintcap",
                    _ => b"int",
                };
                self.eval_cast(system, tname, v, live)
            }
            Kind::Punctuator if self.is(b"{") => {
                self.advance(system)?;
                let mut mask: i128 = 0;
                let mut arr = [Value::int(0); 32];
                let mut arr_len = 0usize;
                let mut arr_cls = NONE;
                while !self.is(b"}") && self.t.kind != Kind::End {
                    self.cpp.evaluation.last_struct = None;
                    let elem = self.eval_assignment(system, live)?;
                    if live {
                        if arr_cls == NONE
                            && let Some(es) = self.cpp.evaluation.last_struct
                            && es.class != NONE
                        {
                            arr_cls = es.class;
                        }
                        mask |= 1i128 << (elem.v as u32 & 31);
                        if arr_len < arr.len() {
                            arr[arr_len] = elem;
                            arr_len += 1;
                        }
                    }
                    if self.is(b",") {
                        self.advance(system)?;
                    } else {
                        break;
                    }
                }
                self.expect(system, b"}")?;
                self.cpp.evaluation.non_scalar = true;
                if live && arr_len > 0 {
                    self.cpp.evaluation.last_array = arr;
                    self.cpp.evaluation.last_array_len = arr_len;
                    self.cpp.evaluation.last_array_class = arr_cls;
                }
                Ok(Value {
                    v: mask,
                    bits: 32,
                    signed: false,
                })
            }
            _ => Err(self.expected(b"a constant expression")),
        }
    }

    fn eval_range_for(&mut self, system: &mut System, live: bool) -> Result<Option<Flow>, Error> {
        let start = self.cpp_record(system)?;
        let mut is_range = false;
        let mut depth = 0u32;
        while self.t.kind != Kind::End {
            if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            } else if depth == 0 && self.is(b";") {
                break;
            } else if depth == 0 && self.is(b":") {
                self.advance(system)?;
                if !self.is(b":") {
                    is_range = true;
                    break;
                }
            }
            self.advance(system)?;
        }
        let header = self.cpp_range(start);
        self.cpp_replay(system, header.start, header.end, NONE)?;
        if !is_range {
            return Ok(None);
        }
        let mut var_buf = [0u8; 64];
        let mut var_len = 0usize;
        while !self.is(b":") && self.t.kind != Kind::End {
            if self.is_name() {
                let (w, n) = self.cpp_word();
                if &w[..n] != b"const" && &w[..n] != b"auto" && &w[..n] != b"volatile" {
                    let k = n.min(64);
                    var_buf[..k].copy_from_slice(&w[..k]);
                    var_len = k;
                }
            }
            self.advance(system)?;
        }
        self.expect(system, b":")?;
        let (rw, rn) = self.cpp_word();
        let mut range_buf = [0u8; 64];
        let range_len = rn.min(64);
        range_buf[..range_len].copy_from_slice(&rw[..range_len]);
        let mut magic_enum_tag = NONE;
        if &range_buf[..range_len] == b"magic_enum" {
            self.advance(system)?;
            if self.is(b":") {
                self.advance(system)?;
                if self.is(b":") {
                    self.advance(system)?;
                    if self.text() == b"enum_values" {
                        self.advance(system)?;
                        if self.is(b"<") {
                            self.advance(system)?;
                            let ety = self.eval_type(system)?;
                            self.close_angle(system)?;
                            let mut canon = Line::new();
                            self.canonical_types(ety.get(), &mut canon, 0);
                            magic_enum_tag = self.cpp_enum_tag_from_lisp(canon.get());
                            if self.is(b"(") {
                                self.skip_balanced(system)?;
                            }
                        }
                    }
                }
            }
        }
        let mut pdepth = 0u32;
        while self.t.kind != Kind::End {
            if self.is(b"(") {
                pdepth += 1;
            } else if self.is(b")") {
                if pdepth == 0 {
                    break;
                }
                pdepth -= 1;
            }
            self.advance(system)?;
        }
        self.expect(system, b")")?;
        let body_start = self.cpp_record(system)?;
        self.eval_statement(system, false)?;
        let body = self.cpp_range(body_start);
        if !live {
            return Ok(Some(Flow::Normal));
        }
        if magic_enum_tag != NONE {
            let var_id = self.pp.intern(system, &var_buf[..var_len])?;
            let mut names = [[0u8; 64]; 64];
            let mut lens = [0usize; 64];
            let mut vals = [0i128; 64];
            let count =
                self.cpp_enum_distinct_entries(magic_enum_tag, &mut names, &mut lens, &mut vals);
            let mut flow = Flow::Normal;
            let mut idx = 0usize;
            while idx < count {
                let mark = self.cpp.evaluation.local_count;
                if mark < LOCALS {
                    self.cpp.evaluation.locals[mark] = Local {
                        name: var_id,
                        value: Value::int(vals[idx]),
                    };
                    self.cpp.evaluation.local_count = mark + 1;
                }
                self.eval_step()?;
                self.cpp_replay(system, body.start, body.end, NONE)?;
                let bflow = self.eval_statement(system, true)?;
                self.cpp.evaluation.local_count = mark;
                match bflow {
                    Flow::Return => {
                        flow = Flow::Return;
                        break;
                    }
                    Flow::Break => break,
                    Flow::Continue | Flow::Normal => {}
                }
                idx += 1;
            }
            return Ok(Some(flow));
        }
        let range_id = self.pp.intern(system, &range_buf[..range_len])?;
        {
            let mut found_arr = NONE;
            let mut ai = self.cpp.evaluation.const_array_count;
            while ai > 0 {
                ai -= 1;
                if self.cpp.evaluation.const_arrays[ai].0 == range_id {
                    found_arr = ai;
                    break;
                }
            }
            if found_arr != NONE {
                let var_id = self.pp.intern(system, &var_buf[..var_len])?;
                let vals = self.cpp.evaluation.const_arrays[found_arr].1;
                let count = self.cpp.evaluation.const_arrays[found_arr].2;
                let mut flow = Flow::Normal;
                let mut idx = 0usize;
                while idx < count {
                    let mark = self.cpp.evaluation.local_count;
                    if mark < LOCALS {
                        self.cpp.evaluation.locals[mark] = Local {
                            name: var_id,
                            value: vals[idx],
                        };
                        self.cpp.evaluation.local_count = mark + 1;
                    }
                    self.eval_step()?;
                    self.cpp_replay(system, body.start, body.end, NONE)?;
                    let bflow = self.eval_statement(system, true)?;
                    self.cpp.evaluation.local_count = mark;
                    match bflow {
                        Flow::Return => {
                            flow = Flow::Return;
                            break;
                        }
                        Flow::Break => break,
                        Flow::Continue | Flow::Normal => {}
                    }
                    idx += 1;
                }
                return Ok(Some(flow));
            }
        }
        if range_id == self.cpp.evaluation.init_list_param
            && self.cpp.evaluation.init_list_param != NO_NAME
        {
            let var_id = self.pp.intern(system, &var_buf[..var_len])?;
            let count = self.cpp.evaluation.init_list_len;
            let vals = self.cpp.evaluation.init_list_vals;
            let mut flow = Flow::Normal;
            let mut idx = 0usize;
            while idx < count {
                let mark = self.cpp.evaluation.local_count;
                if mark < LOCALS {
                    self.cpp.evaluation.locals[mark] = Local {
                        name: var_id,
                        value: vals[idx],
                    };
                    self.cpp.evaluation.local_count = mark + 1;
                }
                self.eval_step()?;
                self.cpp_replay(system, body.start, body.end, NONE)?;
                let bflow = self.eval_statement(system, true)?;
                self.cpp.evaluation.local_count = mark;
                match bflow {
                    Flow::Return => {
                        flow = Flow::Return;
                        break;
                    }
                    Flow::Break => break,
                    Flow::Continue | Flow::Normal => {}
                }
                idx += 1;
            }
            return Ok(Some(flow));
        }
        let mut ce_idx = NONE;
        if self.cpp.class != NONE {
            ce_idx = self
                .cpp
                .class_constant(self.cpp.class, &range_buf[..range_len]);
        }
        if ce_idx == NONE {
            self.eval_unknown(b"range-for over unknown array in constant evaluation");
            return Ok(Some(Flow::Normal));
        }
        let ce = self.cpp.class_enum_at(ce_idx);
        if ce.init_tokens.is_empty() || ce.elem_class == NONE {
            self.eval_unknown(b"range-for over non-aggregate array in constant evaluation");
            return Ok(Some(Flow::Normal));
        }
        let mut fields = [[0u8; 64]; 16];
        let mut field_lens = [0usize; 16];
        let mut field_count = 0usize;
        let mut mi = 0;
        while mi < self.cpp.member_count && field_count < 16 {
            let m = self.cpp.member_at(mi);
            if m.class == ce.elem_class && m.role == super::state::Role::Field {
                let fnm = m.name();
                let k = fnm.len().min(64);
                fields[field_count][..k].copy_from_slice(&fnm[..k]);
                field_lens[field_count] = k;
                field_count += 1;
            }
            mi += 1;
        }
        let floor = self.cpp_bounded(system, ce.init_tokens, NONE)?;
        let mut flow = Flow::Normal;
        if self.is(b"{") {
            self.advance(system)?;
            while !self.is(b"}") && self.t.kind != Kind::End {
                if self.is(b"{") {
                    self.advance(system)?;
                    let iter_mark = self.cpp.evaluation.local_count;
                    let var_id = self.pp.intern(system, &var_buf[..var_len])?;
                    if self.cpp.evaluation.local_count < LOCALS {
                        let lc = self.cpp.evaluation.local_count;
                        self.cpp.evaluation.locals[lc] = Local {
                            name: var_id,
                            value: Value::int(0),
                        };
                        self.cpp.evaluation.local_count += 1;
                    }
                    let mut fi = 0usize;
                    while !self.is(b"}") && self.t.kind != Kind::End {
                        let fv = self.eval_assignment(system, true)?;
                        if fi < field_count {
                            let mut syn = [0u8; 130];
                            let mut pos = 0usize;
                            syn[..var_len].copy_from_slice(&var_buf[..var_len]);
                            pos += var_len;
                            syn[pos] = b'.';
                            pos += 1;
                            let fl = field_lens[fi];
                            syn[pos..pos + fl].copy_from_slice(&fields[fi][..fl]);
                            pos += fl;
                            let syn_id = self.pp.intern(system, &syn[..pos])?;
                            if self.cpp.evaluation.local_count < LOCALS {
                                let lc = self.cpp.evaluation.local_count;
                                self.cpp.evaluation.locals[lc] = Local {
                                    name: syn_id,
                                    value: fv,
                                };
                                self.cpp.evaluation.local_count += 1;
                            }
                        }
                        fi += 1;
                        if self.is(b",") {
                            self.advance(system)?;
                        }
                    }
                    if self.is(b"}") {
                        self.advance(system)?;
                    }
                    self.cpp_replay(system, body.start, body.end, NONE)?;
                    let f = self.eval_statement(system, true)?;
                    self.cpp.evaluation.local_count = iter_mark;
                    if f == Flow::Break {
                        break;
                    }
                    if f == Flow::Return {
                        flow = Flow::Return;
                        break;
                    }
                } else {
                    self.advance(system)?;
                }
                if self.is(b",") {
                    self.advance(system)?;
                }
            }
            if self.is(b"}") {
                self.advance(system)?;
            }
        }
        let _ = self.cpp_bounded_end(system, floor, true, b"a range-for initializer");
        Ok(Some(flow))
    }

    fn eval_statement(&mut self, system: &mut System, live: bool) -> Result<Flow, Error> {
        if live {
            self.eval_step()?;
        }
        if self.is(b"{") {
            return self.eval_compound(system, live);
        }
        if self.is(b";") {
            self.advance(system)?;
            return Ok(Flow::Normal);
        }
        if self.t.kind == Kind::Keyword {
            match self.t.keyword {
                Keyword::If => return self.eval_if(system, live),
                Keyword::While => return self.eval_while(system, live),
                Keyword::For => return self.eval_for(system, live),
                Keyword::Return => {
                    self.advance(system)?;
                    if !self.is(b";") {
                        if self.is(b"{") {
                            let cs = self.eval_struct_brace(system, NONE, live)?;
                            if live {
                                self.cpp.evaluation.last_struct = Some(cs);
                                self.cpp.evaluation.returned = if cs.count > 0 {
                                    cs.fields[0]
                                } else {
                                    Value::int(0)
                                };
                            }
                        } else {
                            let v = self.eval_assignment(system, live)?;
                            if live {
                                self.cpp.evaluation.returned = v;
                            }
                        }
                    }
                    self.expect(system, b";")?;
                    return Ok(if live { Flow::Return } else { Flow::Normal });
                }
                Keyword::Break | Keyword::Continue => {
                    let brk = self.is_keyword(Keyword::Break);
                    self.advance(system)?;
                    self.expect(system, b";")?;
                    return Ok(match (live, brk) {
                        (false, _) => Flow::Normal,
                        (true, true) => Flow::Break,
                        (true, false) => Flow::Continue,
                    });
                }
                Keyword::Do => {
                    self.advance(system)?;
                    let start = self.cpp_record(system)?;
                    self.eval_statement(system, false)?;
                    self.expect_keyword(system, Keyword::While, b"while")?;
                    self.expect(system, b"(")?;
                    self.eval_assignment(system, false)?;
                    self.expect(system, b")")?;
                    self.expect(system, b";")?;
                    let r = self.cpp_range(start);
                    if !live {
                        return Ok(Flow::Normal);
                    }
                    loop {
                        self.eval_step()?;
                        self.cpp_replay(system, r.start, r.end, NONE)?;
                        let f = self.eval_statement(system, true)?;
                        if f == Flow::Return {
                            return Ok(Flow::Return);
                        }
                        if f == Flow::Break {
                            return Ok(Flow::Normal);
                        }
                        self.expect_keyword(system, Keyword::While, b"while")?;
                        self.expect(system, b"(")?;
                        let c = self.eval_assignment(system, true)?;
                        self.expect(system, b")")?;
                        self.expect(system, b";")?;
                        if !c.truth() {
                            return Ok(Flow::Normal);
                        }
                    }
                }
                Keyword::Switch => {
                    self.advance(system)?;
                    self.expect(system, b"(")?;
                    let target = self.eval_assignment(system, live)?;
                    self.expect(system, b")")?;
                    self.expect(system, b"{")?;
                    let mut matched = false;
                    let mut flow = Flow::Normal;
                    while !self.is(b"}") && self.t.kind != Kind::End {
                        if self.is_keyword(Keyword::Case) {
                            self.advance(system)?;
                            let cv = self.eval_assignment(system, live)?;
                            self.expect(system, b":")?;
                            if live && cv.v == target.v {
                                matched = true;
                            }
                            continue;
                        }
                        if self.is_keyword(Keyword::Default) {
                            self.advance(system)?;
                            self.expect(system, b":")?;
                            if live {
                                matched = true;
                            }
                            continue;
                        }
                        let f =
                            self.eval_statement(system, live && matched && flow == Flow::Normal)?;
                        if f == Flow::Return {
                            flow = Flow::Return;
                        } else if f == Flow::Break {
                            matched = false;
                        }
                    }
                    self.expect(system, b"}")?;
                    return Ok(if flow == Flow::Return {
                        Flow::Return
                    } else {
                        Flow::Normal
                    });
                }
                Keyword::Goto => {
                    self.advance(system)?;
                    if self.is_name() {
                        self.advance(system)?;
                    }
                    self.expect(system, b";")?;
                    if live {
                        self.eval_unknown(b"`goto` in constant evaluation");
                    }
                    return Ok(Flow::Normal);
                }
                _ => {}
            }
        }
        if self.cpp_is(b"using") {
            self.advance(system)?;
            if self.cpp_is(b"namespace") {
                self.using_directive(system)?;
                self.expect(system, b";")?;
                return Ok(Flow::Normal);
            }
            if self.is_keyword(Keyword::Enum) {
                self.advance(system)?;
                let ety = self.eval_type(system)?;
                self.expect(system, b";")?;
                let mut ecanon = Line::new();
                self.canonical_types(ety.get(), &mut ecanon, 0);
                let tag_row = self.cpp_enum_tag_from_lisp(ecanon.get());
                if tag_row != NONE {
                    let key = 0x4000_0000 | tag_row;
                    let mut ei = 0usize;
                    while ei < self.cpp.class_enumerator_count {
                        let en = self.cpp.class_enum_at(ei);
                        if en.class == key && en.known {
                            let id = self.pp.intern(system, &en.name[..en.length])?;
                            if self.cpp.evaluation.local_count < LOCALS {
                                let lc = self.cpp.evaluation.local_count;
                                self.cpp.evaluation.locals[lc] = Local {
                                    name: id,
                                    value: Value::int(en.value),
                                };
                                self.cpp.evaluation.local_count = lc + 1;
                            }
                        }
                        ei += 1;
                    }
                }
                return Ok(Flow::Normal);
            }
            if self.is_name() {
                let at = self.t;
                let (w, n) = self.cpp_word();
                self.advance(system)?;
                if self.is(b"=") {
                    self.advance(system)?;
                    let m = self.mark();
                    let tr = self.type_name(system);
                    if tr.is_ok() {
                        let end = self.mark();
                        self.cpp_typedef(system, &w[..n], &at, m, end)?;
                        let id = self.pp.intern(system, &w[..n])?;
                        self.scope.bind(system, id, true)?;
                    }
                    self.out.truncate(m);
                    tr?;
                    self.expect(system, b";")?;
                    return Ok(Flow::Normal);
                }
            }
            self.cpp_skip_until(system, b";", b";")?;
            self.advance(system)?;
            return Ok(Flow::Normal);
        }
        if self.cpp_is(b"static_assert") {
            let at = self.t;
            let saved_last = self.cpp.evaluation.last_struct;
            self.advance(system)?;
            self.expect(system, b"(")?;
            let v = self.eval_assignment(system, live)?;
            self.cpp_skip_until(system, b")", b")")?;
            self.advance(system)?;
            self.expect(system, b";")?;
            self.cpp.evaluation.last_struct = saved_last;
            if live && !v.truth() && self.cpp.evaluation.unknown.is_none() {
                return Err(Error::at(b"X006", &at, &[b"static assertion failed"]));
            }
            return Ok(Flow::Normal);
        }
        let mut is_decl = self.constexpr_specifier(system)? || self.starts_declaration();
        if is_decl && self.t.kind == Kind::TypedefName {
            let rec = self.cpp_record(system)?;
            self.advance(system)?;
            if self.is(b":") || self.is(b"<") || self.is(b"(") || self.is(b"{") {
                if self.is(b"<") {
                    let _ = self.skip_angles(system);
                }
                while self.is(b":") {
                    self.advance(system)?;
                    if !self.is(b":") {
                        break;
                    }
                    self.advance(system)?;
                    if self.cpp_is(b"template") {
                        self.advance(system)?;
                    }
                    if self.is_name() {
                        self.advance(system)?;
                    }
                    if self.is(b"<") {
                        let _ = self.skip_angles(system);
                    }
                }
                if !self.is_name()
                    && !self.is(b"*")
                    && !self.is(b"&")
                    && !self.is(b"&&")
                    && !self.is_keyword(Keyword::Const)
                    && !self.is_keyword(Keyword::Volatile)
                {
                    is_decl = false;
                }
            }
            let r = self.cpp_range(rec);
            self.cpp_replay(system, r.start, r.end, NONE)?;
        }
        if is_decl {
            self.eval_declaration(system, live)?;
            return Ok(Flow::Normal);
        }
        let mut ev = self.eval_assignment(system, live)?;
        while self.is(b",") {
            self.advance(system)?;
            ev = self.eval_assignment(system, live)?;
        }
        self.cpp.evaluation.last_expr_val = ev;
        self.expect(system, b";")?;
        Ok(Flow::Normal)
    }

    fn eval_static_member_template_call(
        &mut self,
        system: &mut System,
        live: bool,
        c: usize,
        smt: usize,
    ) -> Result<Value, Error> {
        let tp = self.cpp.template_at(smt);
        let mut types = Line::new();
        self.cpp.arguments_of = smt;
        let _ = self.template_arguments(system, tp.count, &mut types)?;
        if self.is(b"(") {
            self.advance(system)?;
            while !self.is(b")") && self.t.kind != Kind::End {
                let _ = self.eval_assignment(system, false)?;
                if self.is(b",") {
                    self.advance(system)?;
                }
            }
            self.expect(system, b")")?;
        }
        if !live {
            return Ok(Value::int(0));
        }
        let mut want = Line::new();
        self.canonical_types(types.get(), &mut want, 0);
        let mut chosen = NONE;
        let mut cur_c = c;
        let mut steps = 0usize;
        while cur_c != NONE && steps < 16 && chosen == NONE {
            let mut ti = self.cpp.template_count;
            while ti > 0 {
                ti -= 1;
                let s = self.cpp.template_at(ti);
                if s.owner == cur_c && s.specialises != NONE && s.name() == tp.name() {
                    let mut pat_c = Line::new();
                    self.canonical_types(s.pattern(), &mut pat_c, 0);
                    if !want.overflow && !pat_c.overflow && want.get() == pat_c.get() {
                        chosen = ti;
                        break;
                    }
                }
            }
            cur_c = self.cpp.class_at(cur_c).base;
            steps += 1;
        }
        if chosen == NONE {
            chosen = smt;
        }
        let spec = self.cpp.template_at(chosen);
        if spec.tokens.start >= spec.tokens.end {
            self.eval_unknown(b"static member template without body in constant evaluation");
            return Ok(Value::int(0));
        }
        let saved_class = self.cpp.class;
        let saved_locals = self.cpp.evaluation.local_count;
        let saved_returned = self.cpp.evaluation.returned;
        self.cpp.class = spec.owner;
        self.cpp.evaluation.returned = Value::int(0);
        self.cpp.evaluation.last_struct = None;
        let floor = self.cpp_bounded(system, spec.tokens, NONE)?;
        while !self.is(b"{") && !self.is(b";") && self.t.kind != Kind::End {
            self.advance(system)?;
        }
        let res = if self.is(b"{") {
            let r = self.eval_statement(system, live);
            while self.is(b";") {
                let _ = self.advance(system);
            }
            r
        } else {
            if self.is(b";") {
                let _ = self.advance(system);
            }
            self.eval_unknown(b"deleted static member template in constant evaluation");
            Ok(Flow::Normal)
        };
        let end =
            self.cpp_bounded_end(system, floor, res.is_ok(), b"a static member template body");
        let ret = self.cpp.evaluation.returned;
        self.cpp.class = saved_class;
        self.cpp.evaluation.local_count = saved_locals;
        self.cpp.evaluation.returned = saved_returned;
        res?;
        end?;
        Ok(ret)
    }

    fn eval_step(&mut self) -> Result<(), Error> {
        self.cpp.evaluation.steps += 1;
        if self.cpp.evaluation.steps > STEPS {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"constant evaluation ran more than STEPS steps"],
            ));
        }
        Ok(())
    }

    fn eval_struct_brace(
        &mut self,
        system: &mut System,
        c: usize,
        live: bool,
    ) -> Result<ConstStruct, Error> {
        self.expect(system, b"{")?;
        let mut cs = ConstStruct::empty();
        cs.class = c;
        if !self.is(b"}") {
            loop {
                let elem = self.eval_assignment(system, live)?;
                if cs.count < STRUCT_FIELDS {
                    cs.fields[cs.count] = elem;
                    cs.count += 1;
                }
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
                if self.is(b"}") {
                    break;
                }
            }
        }
        self.expect(system, b"}")?;
        let fc = self.cpp_class_field_count(c);
        if cs.count < fc && fc <= STRUCT_FIELDS {
            cs.count = fc;
        }
        Ok(cs)
    }

    fn eval_struct_method(
        &mut self,
        system: &mut System,
        live: bool,
        cs: ConstStruct,
        method_name: &[u8],
        args: &[Value],
        argc: usize,
    ) -> Result<Option<Value>, Error> {
        let (mk, _) = self.cpp.member(cs.class, method_name);
        if mk == NONE {
            return Ok(None);
        }
        let m = self.cpp.member_at(mk);
        if m.body.1 <= m.body.0 {
            return Ok(None);
        }
        if self.cpp.evaluation.calls == CALLS {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"constant evaluation calls nested more than CALLS deep"],
            ));
        }
        let saved_locals = self.cpp.evaluation.local_count;
        let saved_structs = self.cpp.evaluation.const_struct_count;
        let saved_returned = self.cpp.evaluation.returned;
        let saved_this = self.cpp.evaluation.this_struct;
        let saved_last = self.cpp.evaluation.last_struct;
        let saved_class = self.cpp.class;
        self.cpp.evaluation.calls += 1;
        self.cpp.evaluation.this_struct = Some(cs);
        self.cpp.evaluation.last_struct = None;
        self.cpp.evaluation.returned = Value::int(0);
        self.cpp.class = m.class;
        let mut temp_inst = NONE;
        let mut eval_inst = m.instance;
        if m.explicit_this && m.template != NONE && m.instance == NONE {
            let inst = super::state::Instance::new(m.template, self.t);
            if let Some(row) = self.cpp.push_instance(&inst) {
                let mut self_ty = Line::new();
                self_ty.put(self.cpp.class_at(cs.class).lisp());
                let tok = self.t;
                if self.bind_types(system, row, self_ty.get(), 0, &tok).is_ok() {
                    temp_inst = row;
                    eval_inst = row;
                } else if self.cpp.instance_count == row + 1 {
                    self.cpp.instance_count = row;
                }
            }
        }
        let mut chain = [NONE; 16];
        let mut depth = 0usize;
        let mut cur = cs.class;
        while cur != NONE && depth < 16 {
            chain[depth] = cur;
            depth += 1;
            cur = self.cpp.class_at(cur).base;
        }
        let mut fi = 0usize;
        let mut di = depth;
        while di > 0 {
            di -= 1;
            let cls = chain[di];
            let mut mi = 0usize;
            while mi < self.cpp.member_count {
                let fm = self.cpp.member_at(mi);
                if fm.class == cls && fm.role == Role::Field && fm.instance == NONE {
                    if fi < cs.count && self.cpp.evaluation.local_count < LOCALS {
                        let fname = self.pp.intern(system, fm.name())?;
                        let lc = self.cpp.evaluation.local_count;
                        self.cpp.evaluation.locals[lc] = Local {
                            name: fname,
                            value: cs.fields[fi],
                        };
                        self.cpp.evaluation.local_count = lc + 1;
                    }
                    fi += 1;
                }
                mi += 1;
            }
        }
        let mut self_param_id = NO_NAME;
        if (argc > 0 || m.explicit_this) && m.signature.1 > m.signature.0 {
            let mut sig = Line::new();
            self.cpp_get(system, m.signature, &mut sig)?;
            let mut l = Lisp::new();
            if let Some(form) = l.read(sig.get()) {
                let params = super::classes::fn_parameters(&l, form);
                if params != NIL {
                    let mut p = l.first(params);
                    let mut ai = 0usize;
                    let mut pi = 0usize;
                    while p != NIL {
                        let pname = l.bytes(p);
                        let (_, next_p) = super::lisp::parameter(&l, p);
                        if m.explicit_this && pi == 0 {
                            let pid = self.pp.intern(system, pname)?;
                            self_param_id = pid;
                            let mut self_cs = cs;
                            self_cs.name = pid;
                            self_cs.owner = NONE;
                            self.record_const_struct(self_cs);
                            if self.cpp.evaluation.local_count < LOCALS {
                                let lc = self.cpp.evaluation.local_count;
                                self.cpp.evaluation.locals[lc] = Local {
                                    name: pid,
                                    value: if cs.count > 0 {
                                        cs.fields[0]
                                    } else {
                                        Value::int(0)
                                    },
                                };
                                self.cpp.evaluation.local_count = lc + 1;
                            }
                        } else if pname != b"this" && ai < argc {
                            if self.cpp.evaluation.local_count < LOCALS {
                                let pid = self.pp.intern(system, pname)?;
                                let lc = self.cpp.evaluation.local_count;
                                self.cpp.evaluation.locals[lc] = Local {
                                    name: pid,
                                    value: args[ai],
                                };
                                self.cpp.evaluation.local_count = lc + 1;
                            }
                            ai += 1;
                        }
                        pi += 1;
                        p = next_p;
                    }
                }
            }
        }
        let range = Range {
            start: m.body.0,
            end: m.body.1,
        };
        let floor = self.cpp_bounded(system, range, eval_inst)?;
        let res = self.eval_statement(system, live);
        let end = self.cpp_bounded_end(system, floor, res.is_ok(), b"a constexpr method body");
        if temp_inst != NONE && self.cpp.instance_count == temp_inst + 1 {
            self.cpp.instance_count = temp_inst;
        }
        let ret = self.cpp.evaluation.returned;
        let mut ret_struct = self.cpp.evaluation.last_struct;
        if self_param_id != NO_NAME
            && let Some(updated_self) = self.lookup_const_struct(self_param_id, NONE)
        {
            if cs.name != NO_NAME {
                let mut wb = updated_self;
                wb.name = cs.name;
                wb.owner = cs.owner;
                self.record_const_struct(wb);
            }
            if let Some(mut rs) = ret_struct
                && rs.name == self_param_id
            {
                rs = updated_self;
                rs.name = cs.name;
                rs.owner = cs.owner;
                ret_struct = Some(rs);
            }
        }
        self.pop_local_const_structs(saved_structs);
        self.cpp.evaluation.calls -= 1;
        self.cpp.evaluation.local_count = saved_locals;
        self.cpp.evaluation.returned = saved_returned;
        self.cpp.evaluation.this_struct = saved_this;
        self.cpp.evaluation.last_struct = if ret_struct.is_some() {
            ret_struct
        } else {
            saved_last
        };
        self.cpp.class = saved_class;
        res?;
        end?;
        Ok(Some(ret))
    }

    fn eval_template_body(
        &mut self,
        system: &mut System,
        name: &[u8],
        mark: usize,
        args: &[Value],
    ) -> Result<Option<Value>, Error> {
        if self.cpp_is(b"requires") {
            self.cpp_requires_clause(system)?;
        }
        let mut named = false;
        let mut is_void = false;
        loop {
            if self.t.kind == Kind::End || self.is(b"{") || self.is(b";") {
                return Ok(None);
            }
            if named && self.is(b"<") {
                self.skip_angles(system)?;
                continue;
            }
            if named && self.is(b"(") {
                break;
            }
            if !named && self.is_keyword(Keyword::Void) {
                is_void = true;
            }
            named = self.t.kind != Kind::Punctuator && self.text() == name;
            self.advance(system)?;
        }
        self.advance(system)?;
        let mut count = 0;
        let mut last = NO_NAME;
        let mut depth = 0usize;
        let mut defaulted = false;
        loop {
            if self.t.kind == Kind::End {
                return Ok(None);
            }
            if depth == 0 && (self.is(b",") || self.is(b")")) {
                if last != NO_NAME {
                    if count == args.len() || mark + count >= LOCALS {
                        return Ok(None);
                    }
                    self.cpp.evaluation.locals[mark + count] = Local {
                        name: last,
                        value: args[count],
                    };
                    count += 1;
                }
                last = NO_NAME;
                defaulted = false;
                if self.is(b")") {
                    break;
                }
            } else if self.is(b"(") || self.is(b"[") || self.is(b"<") {
                depth += 1;
            } else if self.is(b")") || self.is(b"]") || self.is(b">") {
                depth = depth.saturating_sub(1);
            } else if depth == 0 && self.is(b"=") {
                defaulted = true;
            } else if depth == 0
                && !defaulted
                && (self.t.kind == Kind::Identifier || self.t.kind == Kind::TypedefName)
            {
                last = self.t.name;
            }
            self.advance(system)?;
        }
        if count != args.len() {
            return Ok(None);
        }
        self.advance(system)?;
        while !self.is(b"{") {
            if self.t.kind == Kind::End || self.is(b";") {
                return Ok(None);
            }
            self.advance(system)?;
        }
        self.cpp.evaluation.local_count = mark + count;
        let flow = self.eval_compound(system, true)?;
        if flow != Flow::Return {
            if is_void {
                return Ok(Some(Value::int(0)));
            }
            return Err(Error::at(
                b"X006",
                &self.t,
                &[b"a `constexpr` function ended without returning a value"],
            ));
        }
        Ok(Some(self.cpp.evaluation.returned))
    }

    fn eval_template_call(
        &mut self,
        system: &mut System,
        live: bool,
        t: usize,
    ) -> Result<Value, Error> {
        let mut targs = [Value::int(0); PARAMS];
        let mut tn = 0;
        if self.is(b"<") {
            self.advance(system)?;
            if !self.is(b">") && !self.is(b">>") {
                loop {
                    let a = self.eval_binary(system, live, 7)?;
                    if tn < PARAMS {
                        targs[tn] = a;
                    }
                    tn += 1;
                    if !self.is(b",") {
                        break;
                    }
                    self.advance(system)?;
                }
            }
            self.close_angle(system)?;
        }
        if !self.is(b"(") {
            if live {
                self.eval_unknown(b"a function template's id that is not called");
            }
            return Ok(Value::int(0));
        }
        self.advance(system)?;
        let mut args = [Value::int(0); PARAMS];
        let mut n = 0;
        if !self.is(b")") {
            loop {
                let a = self.eval_assignment(system, live)?;
                if n < PARAMS {
                    args[n] = a;
                }
                n += 1;
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
            }
        }
        self.expect(system, b")")?;
        self.cpp.evaluation.place = NONE;
        if !live {
            return Ok(Value::int(0));
        }
        let row = self.cpp.template_at(t);
        let (mut tokens, parameters, count, namespace, owner, defaults) = (
            row.tokens,
            row.parameters,
            row.count,
            row.namespace,
            row.owner,
            row.defaults,
        );
        let mut fname = [0u8; 64];
        let fl = row.length.min(64);
        fname[..fl].copy_from_slice(&row.name[..fl]);
        if tn > count || count > PARAMS || n > PARAMS {
            self.eval_unknown(b"a function template called with more arguments than it has");
            return Ok(Value::int(0));
        }
        let owner_inst = if owner != NONE {
            self.cpp.instance_of(owner)
        } else {
            NONE
        };
        while tn < count {
            if defaults[tn].is_empty() {
                self.eval_unknown(b"missing template argument without default");
                return Ok(Value::int(0));
            }
            let saved_ns = self.cpp.namespace;
            let saved_cls = self.cpp.class;
            self.cpp.namespace = namespace;
            if owner != NONE {
                self.cpp.class = owner;
            }
            let ddepth =
                self.cpp_replay(system, defaults[tn].start, defaults[tn].end, owner_inst)?;
            let dv = self.eval_binary(system, true, 7);
            if self.cpp.frame_count > ddepth {
                self.cpp_abandon(system, ddepth)?;
            }
            self.cpp.namespace = saved_ns;
            self.cpp.class = saved_cls;
            targs[tn] = dv?;
            tn += 1;
        }
        let t_hash = super::state::name_hash(&fname[..fl]);
        let owner16 = super::state::idx_u16(owner);
        let mut si = t + 1;
        while si < self.cpp.template_count {
            if si < super::state::HASH_CAP
                && (self.cpp.template_hashes[si] != t_hash
                    || self.cpp.template_owner[si] != owner16)
            {
                si += 1;
                continue;
            }
            let sp = self.cpp.template_at(si);
            if sp.specialises == t && !sp.pattern_tokens.is_empty() {
                let saved_ns = self.cpp.namespace;
                self.cpp.namespace = namespace;
                let sp_depth =
                    self.cpp_replay(system, sp.pattern_tokens.start, sp.pattern_tokens.end, NONE)?;
                let mut matched = false;
                if self.is(b"<") {
                    self.advance(system)?;
                    let mut sp_n = 0usize;
                    let mut ok = true;
                    if !self.is(b">") && !self.is(b">>") {
                        loop {
                            let saved_unk = self.cpp.evaluation.unknown;
                            self.cpp.evaluation.unknown = None;
                            let v = self.eval_binary(system, true, 7);
                            let was_unk = self.cpp.evaluation.unknown.is_some();
                            self.cpp.evaluation.unknown = saved_unk;
                            match v {
                                Ok(val) if !was_unk && sp_n < tn && val.v == targs[sp_n].v => {}
                                _ => {
                                    ok = false;
                                    break;
                                }
                            }
                            sp_n += 1;
                            if !self.is(b",") {
                                break;
                            }
                            self.advance(system)?;
                        }
                    }
                    if ok && sp_n == tn {
                        matched = true;
                    }
                }
                self.cpp_abandon(system, sp_depth)?;
                self.cpp.namespace = saved_ns;
                if matched {
                    tokens = sp.tokens;
                    break;
                }
            }
            si += 1;
        }
        if self.cpp.evaluation.calls == CALLS {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"`constexpr` calls nested too deeply (CALLS)"],
            ));
        }
        let mark = self.cpp.evaluation.local_count;
        if mark + tn + n > LOCALS {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"too many locals in constant evaluation (LOCALS)"],
            ));
        }
        let mut i = 0;
        while i < tn {
            self.cpp.evaluation.locals[mark + i] = Local {
                name: parameters[i],
                value: targs[i],
            };
            i += 1;
        }
        self.cpp.evaluation.local_count = mark + tn;
        self.cpp.evaluation.calls += 1;
        self.eval_step()?;
        let here = self.cpp.namespace;
        let here_cls = self.cpp.class;
        self.cpp.namespace = namespace;
        if owner != NONE {
            self.cpp.class = owner;
        }
        let depth = self.cpp_replay(system, tokens.start, tokens.end, owner_inst)?;
        let read = self.eval_template_body(system, &fname[..fl], mark + tn, &args[..n]);
        self.cpp.namespace = here;
        self.cpp.class = here_cls;
        self.cpp.evaluation.calls -= 1;
        self.cpp.evaluation.local_count = mark;
        self.cpp.evaluation.place = NONE;
        match read? {
            Some(v) => Ok(v),
            None => {
                self.cpp_abandon(system, depth)?;
                self.eval_unknown(
                    b"a function template whose declaration the evaluator cannot read",
                );
                Ok(Value::int(0))
            }
        }
    }

    fn eval_trait(&mut self, system: &mut System, live: bool, word: &[u8]) -> Result<Value, Error> {
        let mut w = [0u8; 64];
        let k = if word.len() < 64 { word.len() } else { 64 };
        w[..k].copy_from_slice(&word[..k]);
        let word = &w[..k];
        self.advance(system)?;
        self.expect(system, b"(")?;
        if word == b"__builtin_is_constant_evaluated" {
            self.expect(system, b")")?;
            return Ok(Value::boolean(self.cpp.evaluation.active));
        }
        if word == b"__builtin_constant_p" {
            let saved = self.cpp.evaluation.unknown;
            self.cpp.evaluation.unknown = None;
            let active = self.cpp.evaluation.active;
            self.eval_assignment(system, live && active)?;
            let known = active && self.cpp.evaluation.unknown.is_none();
            self.cpp.evaluation.unknown = saved;
            self.expect(system, b")")?;
            return Ok(Value::boolean(known));
        }
        if word == b"__array_extent" {
            let ty = self.eval_type(system)?;
            self.expect(system, b",")?;
            let dim = self.eval_assignment(system, live)?;
            self.expect(system, b")")?;
            if !live {
                return Ok(Value::int(0));
            }
            let mut raw = Line::new();
            self.canonical_types(ty.get(), &mut raw, 0);
            let mut l = Lisp::new();
            let mut extent = 0i128;
            if let Some(mut n) = l.read(raw.get()) {
                let mut d = dim.v;
                while d >= 0 && n != NIL {
                    while l.is(n, b"const") || l.is(n, b"volatile") {
                        n = l.nth(n, 1);
                    }
                    if !l.is(n, b"array") {
                        break;
                    }
                    if d == 0 {
                        let sz = l.nth(n, 2);
                        if sz != NIL {
                            let sb = l.bytes(sz);
                            let mut val = 0i128;
                            let mut ok = !sb.is_empty();
                            let mut idx = 0;
                            while idx < sb.len() {
                                if sb[idx].is_ascii_digit() {
                                    val = val * 10 + (sb[idx] - b'0') as i128;
                                } else {
                                    ok = false;
                                    break;
                                }
                                idx += 1;
                            }
                            if ok {
                                extent = val;
                            }
                        }
                        break;
                    }
                    n = l.nth(n, 1);
                    d -= 1;
                }
            }
            return Ok(Value {
                v: extent,
                bits: 64,
                signed: false,
            });
        }
        let (types, count) = self.trait_types(system)?;
        if !live {
            return Ok(Value::boolean(false));
        }
        if count == 0 {
            return Err(Error::at(
                b"X006",
                &self.t,
                &[b"a type trait without a type"],
            ));
        }
        let answer = self.trait_answer(system, word, &types[0], &types[1], count)?;
        Ok(match answer {
            Some(b) => Value::boolean(b),
            None => {
                self.eval_unknown(b"a type trait the parse pass does not answer yet (task 4.4)");
                Value::boolean(false)
            }
        })
    }

    fn eval_type(&mut self, system: &mut System) -> Result<Line, Error> {
        let m = self.mark();
        self.type_name(system)?;
        let mut t = Line::new();
        let end = self.mark();
        self.cpp_copy(system, m, end, &mut t)?;
        self.out.truncate(m);
        Ok(t)
    }

    fn eval_unary(&mut self, system: &mut System, live: bool) -> Result<Value, Error> {
        if self.t.kind == Kind::Punctuator {
            let p = self.text();
            if p == b"!" || p == b"~" || p == b"-" || p == b"+" {
                let c = p[0];
                self.advance(system)?;
                let v = self.eval_unary(system, live)?;
                self.cpp.evaluation.place = NONE;
                if !live {
                    return Ok(v);
                }
                let w = promote(v);
                return Ok(match c {
                    b'!' => Value::boolean(!v.truth()),
                    b'~' => convert(!w.v, w.bits, w.signed),
                    b'-' => self.combine(
                        SUB,
                        Value {
                            v: 0,
                            bits: w.bits,
                            signed: w.signed,
                        },
                        w,
                    )?,
                    _ => w,
                });
            }
            if p == b"++" || p == b"--" {
                let delta = if p == b"++" { ADD } else { SUB };
                self.advance(system)?;
                self.eval_unary(system, live)?;
                return self.eval_increment(delta, live, false);
            }
            if p == b"*" {
                self.advance(system)?;
                return self.eval_unary(system, live);
            }
            if p == b"(" {
                self.advance(system)?;
                if self.is(b"{") {
                    self.advance(system)?;
                    let saved_locals = self.cpp.evaluation.local_count;
                    let saved_usings = self.cpp.using_count;
                    self.scope.enter(&self.t)?;
                    let mut last_v = Value::int(0);
                    let mut last_s = None;
                    let mut body_res = Ok(());
                    while !self.is(b"}") && self.t.kind != Kind::End {
                        self.cpp.evaluation.last_struct = None;
                        if let Err(e) = self.eval_statement(system, live) {
                            body_res = Err(e);
                            break;
                        }
                        last_v = self.cpp.evaluation.last_expr_val;
                        last_s = self.cpp.evaluation.last_struct;
                    }
                    let leave_res = self.scope.leave(system);
                    self.cpp.evaluation.local_count = saved_locals;
                    self.cpp.drop_typedefs(self.scope.depth);
                    self.cpp.using_count = saved_usings;
                    body_res?;
                    leave_res?;
                    self.expect(system, b"}")?;
                    self.expect(system, b")")?;
                    self.cpp.evaluation.last_struct = last_s;
                    return self.eval_postfix(system, live, last_v);
                }
                if self.eval_cast_ahead(system)? {
                    let t = self.eval_type(system)?;
                    self.expect(system, b")")?;
                    let v = self.eval_unary(system, live)?;
                    return self.eval_cast(system, t.get(), v, live);
                }
                let mut v = self.eval_assignment(system, live)?;
                while self.is(b",") {
                    self.advance(system)?;
                    v = self.eval_assignment(system, live)?;
                }
                self.expect(system, b")")?;
                return self.eval_postfix(system, live, v);
            }
        }
        if self.is_keyword(Keyword::BuiltinOffsetof) || self.cpp_is(b"__builtin_offsetof") {
            self.advance(system)?;
            self.expect(system, b"(")?;
            let t = self.eval_type(system)?;
            self.expect(system, b",")?;
            let (fw, fn_) = self.cpp_word();
            self.advance(system)?;
            while self.is(b".") || self.is(b"[") {
                if self.is(b".") {
                    self.advance(system)?;
                    self.advance(system)?;
                } else {
                    self.skip_balanced(system)?;
                }
            }
            self.expect(system, b")")?;
            let bits: u8 = if self.long64 { 64 } else { 32 };
            if !live {
                return Ok(Value {
                    v: 0,
                    bits,
                    signed: false,
                });
            }
            let mut l = Lisp::new();
            let c = if let Some(n) = self.cpp_type_node(t.get(), &mut l) {
                if l.shape(n) == Shape::Atom {
                    self.cpp.class(l.bytes(n))
                } else {
                    NONE
                }
            } else {
                NONE
            };
            if c != NONE
                && self.cpp.class_at(c).complete
                && let Some(off) = self.cpp_class_offsetof(system, c, &fw[..fn_], 0)?
            {
                return Ok(Value {
                    v: off as i128,
                    bits,
                    signed: false,
                });
            }
            self.eval_unknown(b"the layout of a type for `__builtin_offsetof`");
            return Ok(Value {
                v: 0,
                bits,
                signed: false,
            });
        }
        if self.is_keyword(Keyword::Sizeof)
            || self.is_keyword(Keyword::Alignof)
            || self.cpp_is(b"alignof")
        {
            let is_align = self.is_keyword(Keyword::Alignof) || self.cpp_is(b"alignof");
            self.advance(system)?;
            if !is_align && self.is(b"...") {
                self.advance(system)?;
                self.expect(system, b"(")?;
                self.cpp_skip_until(system, b")", b")")?;
                self.expect(system, b")")?;
                if live {
                    self.eval_unknown(b"`sizeof...` of an unexpanded pack");
                }
                return Ok(Value::int(0));
            }
            self.cpp.evaluation.place = NONE;
            if self.is(b"(") {
                self.advance(system)?;
                if self.starts_declaration() {
                    let t = self.eval_type(system)?;
                    self.expect(system, b")")?;
                    if !live {
                        return Ok(Value::int(0));
                    }
                    let bits: u8 = if self.long64 { 64 } else { 32 };
                    return Ok(match self.cpp_size(system, t.get(), 0)? {
                        Some((s, a)) => Value {
                            v: if is_align { a } else { s } as i128,
                            bits,
                            signed: false,
                        },
                        None => {
                            self.eval_unknown(
                                b"the layout of a type the type pass lays out (`sizeof`)",
                            );
                            Value {
                                v: 1,
                                bits,
                                signed: false,
                            }
                        }
                    });
                }
                let mut expr_size: Option<(u64, u64)> = None;
                let deref = self.is(b"*");
                if deref {
                    self.advance(system)?;
                }
                if self.is_name() {
                    let (w, n) = self.cpp_word();
                    let name_id = self.t.name;
                    self.advance(system)?;
                    if self.is(b")") && live {
                        let mut ty_line = Line::new();
                        if self.cpp.class != NONE {
                            let (mk, _) = self.cpp.member(self.cpp.class, &w[..n]);
                            if mk != NONE {
                                let mem = self.cpp.member_at(mk);
                                if mem.role == super::state::Role::Field {
                                    self.cpp_get(system, mem.signature, &mut ty_line)?;
                                }
                            }
                        }
                        if ty_line.length == 0 && name_id != crate::lex::token::NO_NAME {
                            let mut vi = self.cpp.variable_count;
                            while vi > 0 {
                                vi -= 1;
                                if self.cpp.variables[vi].name == name_id {
                                    let r = self.cpp.variables[vi].ty;
                                    if r.0 != r.1 {
                                        self.cpp_get(system, r, &mut ty_line)?;
                                    }
                                    break;
                                }
                            }
                        }
                        if ty_line.length > 0 {
                            let mut l = super::lisp::Lisp::new();
                            if let Some(mut node) = l.read(ty_line.get()) {
                                if deref {
                                    while (l.is(node, b"const") || l.is(node, b"volatile"))
                                        && l.nth(node, 1) != super::lisp::NIL
                                    {
                                        node = l.nth(node, 1);
                                    }
                                    if l.is(node, b"ptr") && l.nth(node, 1) != super::lisp::NIL {
                                        node = l.nth(node, 1);
                                        expr_size = self.cpp_size(system, l.bytes(node), 0)?;
                                    }
                                } else {
                                    expr_size = self.cpp_size(system, l.bytes(node), 0)?;
                                }
                            }
                        }
                    } else if !deref && self.is(b"<") && live && self.cpp.class != NONE {
                        let smt = self.cpp.static_member_template(self.cpp.class, &w[..n]);
                        if smt != NONE {
                            let mut targs = Line::new();
                            self.cpp.arguments_of = smt;
                            if self
                                .template_arguments(system, super::state::PARAMETERS, &mut targs)
                                .is_ok()
                            {
                                if self.is(b"(") {
                                    let _ = self.skip_balanced(system);
                                }
                                let mut al = super::lisp::Lisp::new();
                                if let Some(afirst) = al.read(targs.get()) {
                                    let mut specific_ret = Line::new();
                                    let mut fallback_ret = Line::new();
                                    let cur_cls = self.cpp.class;
                                    let mut ti = 0usize;
                                    while ti < self.cpp.template_count {
                                        let tp = self.cpp.template_at(ti);
                                        if tp.owner == cur_cls
                                            && tp.member == NONE
                                            && !tp.class
                                            && tp.name() == &w[..n]
                                            && tp.signature.1 > tp.signature.0
                                        {
                                            let mut raw_sig = Line::new();
                                            if self
                                                .cpp_get(system, tp.signature, &mut raw_sig)
                                                .is_ok()
                                            {
                                                let mut sl = super::lisp::Lisp::new();
                                                if let Some(sf) = sl.read(raw_sig.get()) {
                                                    let ps = super::classes::fn_parameters(&sl, sf);
                                                    let ret = if ps == super::lisp::NIL {
                                                        super::lisp::NIL
                                                    } else {
                                                        sl.next(ps)
                                                    };
                                                    if ps != super::lisp::NIL
                                                        && ret != super::lisp::NIL
                                                    {
                                                        let ps_bytes = sl.bytes(ps);
                                                        if super::declarations::find(
                                                            ps_bytes, b"...",
                                                        )
                                                        .is_some()
                                                        {
                                                            fallback_ret.clear();
                                                            fallback_ret.put(sl.bytes(ret));
                                                        } else {
                                                            let mut sub = Line::new();
                                                            if self
                                                                .instance_signature(
                                                                    system, ps_bytes, &tp, &al,
                                                                    afirst, &mut sub,
                                                                )
                                                                .is_ok()
                                                            {
                                                                let mut real = Line::new();
                                                                if self
                                                                    .realise(
                                                                        system,
                                                                        sub.get(),
                                                                        &mut real,
                                                                        &self.t.clone(),
                                                                    )
                                                                    .is_ok()
                                                                {
                                                                    self.cpp_member_types(
                                                                        &mut real,
                                                                    );
                                                                    if super::declarations::find(
                                                                        real.get(),
                                                                        b"(member-type ",
                                                                    )
                                                                    .is_none()
                                                                    {
                                                                        specific_ret.clear();
                                                                        specific_ret
                                                                            .put(sl.bytes(ret));
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        ti += 1;
                                    }
                                    let pick = if specific_ret.length > 0 {
                                        specific_ret.get()
                                    } else {
                                        fallback_ret.get()
                                    };
                                    if !pick.is_empty() {
                                        expr_size = self.cpp_size(system, pick, 0)?;
                                    }
                                }
                            }
                        }
                    }
                }
                if !self.is(b")") {
                    self.cpp_skip_until(system, b")", b")")?;
                }
                self.advance(system)?;
                if let Some((s, a)) = expr_size {
                    let bits: u8 = if self.long64 { 64 } else { 32 };
                    return Ok(Value {
                        v: if is_align { a } else { s } as i128,
                        bits,
                        signed: false,
                    });
                }
            } else {
                self.eval_unary(system, false)?;
            }
            if live {
                self.eval_unknown(b"the type of an expression (`sizeof e`)");
            }
            return Ok(Value::int(1));
        }
        let v = self.eval_primary(system, live)?;
        self.eval_postfix(system, live, v)
    }

    pub(crate) fn eval_unknown(&mut self, why: &'static [u8]) {
        if self.cpp.evaluation.unknown.is_none() {
            self.cpp.evaluation.unknown = Some(why);
        }
    }

    fn eval_while(&mut self, system: &mut System, live: bool) -> Result<Flow, Error> {
        self.advance(system)?;
        let start = self.cpp_record(system)?;
        self.expect(system, b"(")?;
        self.eval_assignment(system, false)?;
        self.expect(system, b")")?;
        self.eval_statement(system, false)?;
        let r = self.cpp_range(start);
        if !live {
            return Ok(Flow::Normal);
        }
        loop {
            self.eval_step()?;
            self.cpp_replay(system, r.start, r.end, NONE)?;
            self.expect(system, b"(")?;
            let c = self.eval_assignment(system, true)?;
            self.expect(system, b")")?;
            let f = self.eval_statement(system, c.truth())?;
            if !c.truth() || f == Flow::Break {
                return Ok(Flow::Normal);
            }
            if f == Flow::Return {
                return Ok(Flow::Return);
            }
        }
    }

    fn if_constexpr_generic(&mut self, system: &mut System, r: Range) -> Result<(), Error> {
        self.write(system, b"(if-constexpr ")?;
        self.cpp_replay(system, r.start, r.end, NONE)?;
        self.expression(system)?;
        self.expect(system, b")")?;
        self.write(system, b" ")?;
        self.statement(system)?;
        self.write(system, b" ")?;
        if self.is_keyword(Keyword::Else) {
            self.advance(system)?;
            self.statement(system)?;
        } else {
            self.write(system, b"(begin)")?;
        }
        self.write(system, b")")
    }

    fn integer_kind(
        &mut self,
        _system: &mut System,
        ty: &[u8],
    ) -> Result<Option<(u8, bool)>, Error> {
        let mut l = Lisp::new();
        let n = match self.cpp_type_node(ty, &mut l) {
            Some(n) => n,
            None => return Ok(None),
        };
        if l.shape(n) != Shape::Atom {
            return Ok(None);
        }
        Ok(self.scalar_kind(l.bytes(n)))
    }

    pub(crate) fn lookup_const_struct(&self, name: u32, owner: usize) -> Option<ConstStruct> {
        if name == NO_NAME {
            return None;
        }
        let e = &self.cpp.evaluation;
        if owner != NONE {
            let mut cur = owner;
            let mut steps = 0usize;
            while cur != NONE && steps < 16 {
                let mut i = e.const_struct_count;
                while i > 0 {
                    i -= 1;
                    if e.const_structs[i].name == name && e.const_structs[i].owner == cur {
                        return Some(e.const_structs[i]);
                    }
                }
                cur = self.cpp.class_at(cur).base;
                steps += 1;
            }
            return None;
        }
        let mut i = e.const_struct_count;
        while i > 0 {
            i -= 1;
            if e.const_structs[i].name == name && e.const_structs[i].owner == NONE {
                return Some(e.const_structs[i]);
            }
        }
        None
    }

    pub(crate) fn parse_struct_nttp(&self, bl: &[u8]) -> Option<ConstStruct> {
        let spos = super::declarations::find(bl, b" (struct ")?;
        if !bl.starts_with(b"(the ") || !bl.ends_with(b"))") {
            return None;
        }
        let ty_slice = &bl[5..spos];
        let cls = self.cpp.class(ty_slice);
        if cls == NONE {
            return None;
        }
        let vals_str = &bl[spos + 9..bl.len() - 2];
        let mut cs = ConstStruct::empty();
        cs.class = cls;
        let mut vi = 0usize;
        while vi < vals_str.len() && cs.count < STRUCT_FIELDS {
            while vi < vals_str.len() && vals_str[vi] == b' ' {
                vi += 1;
            }
            if vi >= vals_str.len() {
                break;
            }
            let neg = vals_str[vi] == b'-';
            if neg {
                vi += 1;
            }
            let mut num: i128 = 0;
            while vi < vals_str.len() && vals_str[vi].is_ascii_digit() {
                num = num * 10 + (vals_str[vi] - b'0') as i128;
                vi += 1;
            }
            cs.fields[cs.count] = Value::int(if neg { -num } else { num });
            cs.count += 1;
        }
        let fc = self.cpp_class_field_count(cls);
        if cs.count < fc && fc <= STRUCT_FIELDS {
            cs.count = fc;
        }
        Some(cs)
    }

    fn pop_local_const_structs(&mut self, saved: usize) {
        let e = &mut self.cpp.evaluation;
        let mut dst = saved;
        let mut src = saved;
        while src < e.const_struct_count {
            if e.const_structs[src].owner != NONE {
                if dst != src {
                    e.const_structs[dst] = e.const_structs[src];
                }
                dst += 1;
            }
            src += 1;
        }
        e.const_struct_count = dst;
    }

    pub(crate) fn record_const_struct(&mut self, cs: ConstStruct) {
        if cs.name == NO_NAME {
            return;
        }
        let e = &mut self.cpp.evaluation;
        let mut i = e.const_struct_count;
        while i > 0 {
            i -= 1;
            if e.const_structs[i].name == cs.name && e.const_structs[i].owner == cs.owner {
                e.const_structs[i] = cs;
                return;
            }
        }
        if e.const_struct_count < CONST_STRUCTS {
            let slot = e.const_struct_count;
            e.const_structs[slot] = cs;
            e.const_struct_count = slot + 1;
        }
    }

    pub(crate) fn scalar_kind(&self, t: &[u8]) -> Option<(u8, bool)> {
        let long: u8 = if self.long64 { 64 } else { 32 };
        Some(match t {
            b"_Bool" | b"bool" => (1, false),
            b"char" => (8, self.pp.signed_char),
            b"signed-char" | b"i8" => (8, true),
            b"unsigned-char" | b"u8" | b"char8_t" => (8, false),
            b"short" | b"i16" => (16, true),
            b"unsigned-short" | b"u16" | b"char16_t" => (16, false),
            b"wchar_t" if self.pp.short_wchar() => (16, false),
            b"int" | b"i32" | b"wchar_t" => (32, true),
            b"unsigned" | b"u32" | b"char32_t" => (32, false),
            b"long" | b"isize" => (long, true),
            b"unsigned-long" | b"usize" => (long, false),
            b"intcap" | b"__intcap" | b"__intcap_t" => (if self.long64 { 128 } else { 64 }, true),
            b"uintcap" | b"__uintcap" | b"__uintcap_t" | b"unsigned-__intcap" => {
                (if self.long64 { 128 } else { 64 }, false)
            }
            b"long-long" | b"i64" => (64, true),
            b"unsigned-long-long" | b"u64" => (64, false),
            _ if t.starts_with(b"enum.") || self.cpp_is_enum_lisp(t) => (32, true),
            _ => return None,
        })
    }

    fn trait_answer(
        &mut self,
        system: &mut System,
        word: &[u8],
        a: &Line,
        b: &Line,
        count: usize,
    ) -> Result<Option<bool>, Error> {
        if self.cpp.dependent
            && (self.cpp_names_parameter(system, a.get())?
                || (count > 1 && self.cpp_names_parameter(system, b.get())?))
        {
            return Ok(None);
        }
        let mut l = Lisp::new();
        let mut a_resolved = Line::new();
        let a_src = if a.get().starts_with(b"(typeof ") && a.get().ends_with(b")") {
            let expr = &a.get()[8..a.get().len() - 1];
            if self.cpp_text_type(system, expr, true, &mut a_resolved)? && !a_resolved.overflow {
                a_resolved.get()
            } else {
                a.get()
            }
        } else {
            a.get()
        };
        let mut raw = Line::new();
        self.canonical_types(a_src, &mut raw, 0);
        if count == 2
            && (word == b"__is_same"
                || word == b"__is_convertible"
                || word == b"__is_convertible_to")
        {
            let mut b_resolved = Line::new();
            let b_src = if b.get().starts_with(b"(typeof ") && b.get().ends_with(b")") {
                let expr = &b.get()[8..b.get().len() - 1];
                if self.cpp_text_type(system, expr, true, &mut b_resolved)? && !b_resolved.overflow
                {
                    b_resolved.get()
                } else {
                    b.get()
                }
            } else {
                b.get()
            };
            let mut other = Line::new();
            self.canonical_types(b_src, &mut other, 0);
            if raw.overflow || other.overflow {
                return Ok(None);
            }
            if raw.get() == other.get() {
                return Ok(Some(true));
            }
            if word == b"__is_same" {
                return Ok(Some(false));
            }
            return self.converts(system, raw.get(), other.get());
        }
        let constant = raw.get().starts_with(b"(const ");
        let volatile = raw.get().starts_with(b"(volatile ") || find_text(raw.get(), b"(volatile ");
        let n = match self.cpp_type_node(a.get(), &mut l) {
            Some(n) => n,
            None => return Ok(None),
        };
        let atom = l.shape(n) == Shape::Atom;
        let t: &[u8] = if atom { l.bytes(n) } else { b"" };
        let integral = atom && self.scalar_kind(t).is_some();
        let floating = atom && is_floating(t);
        let signed = match self.scalar_kind(t) {
            Some(kind) => atom && kind.1,
            None => floating,
        };
        let void = atom && t == b"void";
        let pointer = l.is(n, b"ptr") || l.is(n, b"own");
        let reference = l.is(n, b"lease");
        let array = l.is(n, b"array");
        let enumeration = atom && (t.starts_with(b"enum.") || self.cpp_is_enum_lisp(t));
        let union_ = atom && t.starts_with(b"union.");
        let mut c = if atom { self.cpp.class(t) } else { NONE };
        if c == NONE && l.is(n, b"instance") {
            let at = self.t;
            let mut r = Line::new();
            if self.realise(system, l.bytes(n), &mut r, &at).is_ok() && !r.overflow {
                c = self.cpp.class(r.get());
            }
        }
        if c == NONE {
            let mut plain_a = a.get();
            loop {
                if plain_a.starts_with(b"(const ") && plain_a.ends_with(b")") {
                    plain_a = &plain_a[7..plain_a.len() - 1];
                } else if plain_a.starts_with(b"(volatile ") && plain_a.ends_with(b")") {
                    plain_a = &plain_a[10..plain_a.len() - 1];
                } else {
                    break;
                }
            }
            c = self.cpp.class(plain_a);
        }
        let class = c != NONE || (atom && t.starts_with(b"struct."));
        let function = l.is(n, b"fn");
        let fundamental = void || integral || floating;
        let scalar = integral || floating || pointer || enumeration;
        let k = if c != NONE {
            Some(self.cpp.class_at(c))
        } else {
            None
        };
        let (polymorphic, final_, destructor, aggregate, mut constructible) = match k {
            Some(k) => (
                k.polymorphic,
                k.final_,
                k.destructor,
                k.constructor == NONE && !k.polymorphic,
                k.constructor == NONE || !k.construct,
            ),
            None => (false, false, false, array, true),
        };
        if c != NONE && !constructible {
            let mut mi = 0usize;
            while mi < self.cpp.member_count {
                let m = self.cpp.member_at(mi);
                if m.class == c && m.role == Role::Constructor && !m.deleted && m.template == NONE {
                    let mut msig = Line::new();
                    self.cpp_get(system, m.signature, &mut msig)?;
                    let mut ml = Lisp::new();
                    if let Some(mf) = ml.read(msig.get()) {
                        let mps = super::classes::fn_parameters(&ml, mf);
                        if mps != NIL {
                            let p0 = ml.first(mps);
                            let p_arg = if p0 != NIL && ml.bytes(p0) == b"this" {
                                super::lisp::parameter(&ml, p0).1
                            } else {
                                p0
                            };
                            if p_arg == NIL {
                                constructible = true;
                                break;
                            }
                            let (p1_ty, _) = super::lisp::parameter(&ml, p_arg);
                            if p1_ty != NIL && super::choose::default_of(&ml, ml.next(p1_ty)) != NIL
                            {
                                constructible = true;
                                break;
                            }
                        }
                    }
                }
                mi += 1;
            }
        }
        let trivial = match k {
            Some(k) => !k.polymorphic && !k.construct && !k.destructor,
            None => scalar || array,
        };
        let has_pure = c != NONE && self.class_has_pure(c);
        let virtual_destructor = c != NONE && self.class_virtual_destructor(c);
        Ok(Some(match word {
            b"__is_void" => void,
            b"__is_integral" => integral,
            b"__is_floating_point" => floating,
            b"__is_pointer" => pointer,
            b"__is_array" => array,
            b"__is_lvalue_reference" | b"__is_reference" => reference,
            b"__is_rvalue_reference" => false,
            b"__is_const" => constant,
            b"__is_volatile" => volatile,
            b"__is_enum" => enumeration,
            b"__is_union" => union_,
            b"__is_class" => class && !union_,
            b"__is_signed" => signed,
            b"__is_unsigned" => integral && !signed,
            b"__is_fundamental" => fundamental,
            b"__is_scalar" => scalar,
            b"__is_compound" => !fundamental,
            b"__is_object" => !function && !reference && !void,
            b"__is_member_pointer"
            | b"__is_member_function_pointer"
            | b"__is_member_object_pointer" => false,
            b"__is_nullptr_t" => false,
            b"__is_polymorphic" => polymorphic,
            b"__is_final" => final_,
            b"__is_abstract" => has_pure,
            b"__has_virtual_destructor" => virtual_destructor,
            b"__is_empty" => match k {
                Some(_) => {
                    let s = self.cpp_class_size(system, c, 0)?;
                    !self.cpp.class_at(c).vptr && s == Some((1, 1)) && !self.class_has_field(c)
                }
                None => false,
            },
            b"__is_aggregate" => aggregate,
            b"__is_trivially_destructible" => !reference && !void && !function && !destructor,
            b"__is_destructible" => !void && !function,
            b"__has_trivial_constructor" | b"__is_trivial" | b"__is_pod" | b"__is_literal_type" => {
                trivial
            }
            b"__is_standard_layout" => {
                !reference
                    && !void
                    && !function
                    && match k {
                        Some(cl) => !cl.vptr && cl.virtual_bases == 0,
                        None => true,
                    }
            }
            b"__is_trivially_constructible" if count == 1 => trivial,
            b"__is_trivially_constructible" if count == 2 => {
                let copy_trivial = match k {
                    Some(cl) => {
                        let mut ok = !cl.polymorphic && !cl.destructor;
                        if ok {
                            let mut mi = 0;
                            while mi < self.cpp.member_count {
                                let m = self.cpp.member_at(mi);
                                if m.class == c
                                    && m.role == super::state::Role::Constructor
                                    && !m.defaulted
                                    && self.cpp_is_copy_constructor(mi)
                                {
                                    ok = false;
                                    break;
                                }
                                mi += 1;
                            }
                        }
                        ok
                    }
                    None => trivial,
                };
                !void && !function && copy_trivial
            }
            b"__is_trivially_assignable" if count == 2 => {
                let b_raw = b.get();
                if b_raw == b"void" || raw.get().starts_with(b"(lease read ") {
                    false
                } else {
                    let (target_ok, target_cls) =
                        if raw.get().starts_with(b"(lease write ") && raw.get().ends_with(b")") {
                            let inner = &raw.get()[13..raw.get().len() - 1];
                            if inner.starts_with(b"(const ") {
                                (false, NONE)
                            } else {
                                let mut il = Lisp::new();
                                if let Some(inode) = self.cpp_type_node(inner, &mut il) {
                                    let iatom = il.shape(inode) == Shape::Atom;
                                    let it: &[u8] = if iatom { il.bytes(inode) } else { b"" };
                                    let iscalar = (iatom
                                        && (self.scalar_kind(it).is_some()
                                            || is_floating(it)
                                            || it.starts_with(b"enum.")
                                            || self.cpp_is_enum_lisp(it)))
                                        || il.is(inode, b"ptr")
                                        || il.is(inode, b"own");
                                    let icls = if iatom {
                                        self.cpp.class(it)
                                    } else {
                                        NONE
                                    };
                                    (iscalar, icls)
                                } else {
                                    (false, NONE)
                                }
                            }
                        } else if c != NONE && !constant {
                            (false, c)
                        } else {
                            (false, NONE)
                        };
                    if target_ok {
                        true
                    } else if target_cls != NONE {
                        let cl = self.cpp.class_at(target_cls);
                        let mut ok = !cl.polymorphic && !cl.destructor;
                        if ok {
                            let mut mi = 0;
                            while mi < self.cpp.member_count {
                                let m = self.cpp.member_at(mi);
                                if m.class == target_cls
                                    && m.role == super::state::Role::Method
                                    && m.name() == b"operator="
                                    && !m.defaulted
                                {
                                    ok = false;
                                    break;
                                }
                                mi += 1;
                            }
                        }
                        ok
                    } else {
                        false
                    }
                }
            }
            b"__is_constructible" | b"__is_nothrow_constructible" if count == 2 => {
                let mut same_class_copy = false;
                if c != NONE {
                    let mut b_raw = Line::new();
                    self.canonical_types(b.get(), &mut b_raw, 0);
                    let mut plain_b = b_raw.get();
                    loop {
                        if plain_b.starts_with(b"(lease read ") && plain_b.ends_with(b")") {
                            plain_b = &plain_b[12..plain_b.len() - 1];
                        } else if plain_b.starts_with(b"(lease write ") && plain_b.ends_with(b")") {
                            plain_b = &plain_b[13..plain_b.len() - 1];
                        } else if plain_b.starts_with(b"(rref ") && plain_b.ends_with(b")") {
                            plain_b = &plain_b[6..plain_b.len() - 1];
                        } else if plain_b.starts_with(b"(const ") && plain_b.ends_with(b")") {
                            plain_b = &plain_b[7..plain_b.len() - 1];
                        } else if plain_b.starts_with(b"(volatile ") && plain_b.ends_with(b")") {
                            plain_b = &plain_b[10..plain_b.len() - 1];
                        } else {
                            break;
                        }
                    }
                    if self.cpp.class(plain_b) == c {
                        let mut deleted_copy = false;
                        let mut mi = 0usize;
                        while mi < self.cpp.member_count {
                            let mm = self.cpp.member_at(mi);
                            if mm.class == c
                                && mm.deleted
                                && (self.cpp_is_copy_constructor(mi)
                                    || self.cpp_is_move_constructor(mi))
                            {
                                deleted_copy = true;
                                break;
                            }
                            mi += 1;
                        }
                        same_class_copy = !deleted_copy;
                    }
                }
                !void && !function && (trivial || constructible || same_class_copy)
            }
            b"__is_assignable" | b"__is_nothrow_assignable" if count == 2 => {
                let mut ok = !void && !function && !constant;
                let a_raw = raw.get();
                if a_raw.starts_with(b"(lease read ") {
                    ok = false;
                }
                if ok {
                    let mut b_resolved = Line::new();
                    let b_src = if b.get().starts_with(b"(typeof ") && b.get().ends_with(b")") {
                        let expr = &b.get()[8..b.get().len() - 1];
                        if self.cpp_text_type(system, expr, true, &mut b_resolved)?
                            && !b_resolved.overflow
                        {
                            b_resolved.get()
                        } else {
                            b.get()
                        }
                    } else {
                        b.get()
                    };
                    let mut b_raw = Line::new();
                    self.canonical_types(b_src, &mut b_raw, 0);
                    let mut inner_a = a_raw;
                    loop {
                        if inner_a.starts_with(b"(lease write ") && inner_a.ends_with(b")") {
                            inner_a = &inner_a[13..inner_a.len() - 1];
                        } else if inner_a.starts_with(b"(rref ") && inner_a.ends_with(b")") {
                            inner_a = &inner_a[6..inner_a.len() - 1];
                        } else if inner_a.starts_with(b"(volatile ") && inner_a.ends_with(b")") {
                            inner_a = &inner_a[10..inner_a.len() - 1];
                        } else {
                            break;
                        }
                    }
                    if inner_a.starts_with(b"(const ") {
                        ok = false;
                    }
                    let mut raw_a = a_src;
                    loop {
                        if raw_a.starts_with(b"(lease write ") && raw_a.ends_with(b")") {
                            raw_a = &raw_a[13..raw_a.len() - 1];
                        } else if raw_a.starts_with(b"(rref ") && raw_a.ends_with(b")") {
                            raw_a = &raw_a[6..raw_a.len() - 1];
                        } else if raw_a.starts_with(b"(volatile ") && raw_a.ends_with(b")") {
                            raw_a = &raw_a[10..raw_a.len() - 1];
                        } else {
                            break;
                        }
                    }
                    let mut lhs_cls = self.cpp.class(raw_a);
                    if lhs_cls == NONE {
                        lhs_cls = self.cpp.class(inner_a);
                    }
                    if lhs_cls == NONE && inner_a.starts_with(b"(instance ") {
                        let tok = self.t;
                        let mut realised = Line::new();
                        if self.realise(system, inner_a, &mut realised, &tok).is_ok()
                            && !realised.overflow
                        {
                            lhs_cls = self.cpp.class(realised.get());
                        }
                    }
                    if ok && lhs_cls != NONE {
                        let ref_td = self.cpp.member_typedef_visible(lhs_cls, b"RefType");
                        if ref_td != NONE {
                            let mut rt = [0u8; super::state::TYPE];
                            let rtl = self.cpp.typedef_type(ref_td, &mut rt);
                            let mut rcanon = Line::new();
                            self.canonical_types(&rt[..rtl], &mut rcanon, 0);
                            let rcs = rcanon.get();
                            if rcs.starts_with(b"(lease read ") || find_text(rcs, b"(const ") {
                                ok = false;
                            }
                        }
                        if ok && find_text(b_raw.get(), b"(volatile ") {
                            let (op_k, _) = self.cpp.member(lhs_cls, b"operator=");
                            if op_k != NONE {
                                let mut msig = Line::new();
                                self.cpp_get(
                                    system,
                                    self.cpp.member_at(op_k).signature,
                                    &mut msig,
                                )?;
                                if !find_text(msig.get(), b"(volatile ") {
                                    ok = false;
                                }
                            }
                        }
                    }
                }
                ok
            }
            b"__is_constructible" | b"__is_nothrow_constructible" if count == 1 => {
                !void && !function && (trivial || constructible)
            }
            b"__is_base_of" if count == 2 => {
                let d = self.cpp.class(b.get());
                if c == NONE || d == NONE {
                    false
                } else {
                    let mut x = d;
                    let mut found = false;
                    while x != NONE {
                        found = found || x == c;
                        x = self.cpp.class_at(x).base;
                    }
                    found
                }
            }
            b"__has_unique_object_representations" if integral && t != b"_Bool" && t != b"bool" => {
                true
            }
            _ => return Ok(None),
        }))
    }

    fn trait_types(&mut self, system: &mut System) -> Result<([Line; 3], usize), Error> {
        let mut types = [Line::new(), Line::new(), Line::new()];
        let mut count = 0;
        if !self.is(b")") {
            loop {
                if count == types.len() {
                    return Err(self.cpp_not_covered(b"type traits of more than three types"));
                }
                types[count] = self.eval_type(system)?;
                count += 1;
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
            }
        }
        self.expect(system, b")")?;
        Ok((types, count))
    }

    fn ub(&self, what: &[u8]) -> Error {
        Error::at(
            b"X006",
            &self.t,
            &[b"undefined behaviour in a constant expression: ", what],
        )
    }

    fn write_back_bitpack(&mut self, var_name: u32, field_idx: usize, new_val: Value) {
        if var_name == NO_NAME {
            return;
        }
        let e = &mut self.cpp.evaluation;
        let mut i = e.const_struct_count;
        while i > 0 {
            i -= 1;
            if e.const_structs[i].name == var_name && e.const_structs[i].owner == NONE {
                if field_idx == NONE {
                    e.const_structs[i].fields[0] = new_val;
                    if e.const_structs[i].count == 0 {
                        e.const_structs[i].count = 1;
                    }
                } else if field_idx < STRUCT_FIELDS {
                    e.const_structs[i].fields[field_idx] = new_val;
                    if e.const_structs[i].count <= field_idx {
                        e.const_structs[i].count = field_idx + 1;
                    }
                }
                break;
            }
        }
        if field_idx == NONE {
            let l = e.local(var_name);
            if l != NONE {
                e.locals[l].value = new_val;
            }
        }
    }
}

impl Value {
    pub(crate) fn boolean(b: bool) -> Value {
        Value {
            v: b as i128,
            bits: 1,
            signed: false,
        }
    }

    pub(crate) fn int(v: i128) -> Value {
        Value {
            v,
            bits: 32,
            signed: true,
        }
    }

    pub(crate) fn truth(&self) -> bool {
        self.v != 0
    }
}

pub fn is_trait(word: &[u8]) -> bool {
    if word.len() < 3 || word[0] != b'_' || word[1] != b'_' {
        return false;
    }
    let table = crate::typing::builtins::BUILTINS;
    let head: &[u8] = b"(builtin ";
    let tail: &[u8] = b"{:kind :trait, :lisp :evaluate";
    let mut at = 0;
    while at + head.len() + word.len() + tail.len() <= table.len() {
        if table[at] == b'(' && (at == 0 || table[at - 1] == b'\n') {
            let n = at + head.len();
            if &table[at..n] == head && &table[n..n + word.len()] == word {
                let mut p = n + word.len();
                let mut had_ws = false;
                while p < table.len()
                    && (table[p] == b' '
                        || table[p] == b'\t'
                        || table[p] == b'\n'
                        || table[p] == b'\r')
                {
                    had_ws = true;
                    p += 1;
                }
                if had_ws && p + tail.len() <= table.len() && &table[p..p + tail.len()] == tail {
                    return true;
                }
            }
        }
        at += 1;
    }
    false
}

fn common(a: Value, b: Value) -> (u8, bool) {
    let a = promote(a);
    let b = promote(b);
    if a.signed == b.signed {
        return (if a.bits > b.bits { a.bits } else { b.bits }, a.signed);
    }
    let (u, s) = if a.signed { (b, a) } else { (a, b) };
    if u.bits >= s.bits {
        (u.bits, false)
    } else {
        (s.bits, true)
    }
}

fn convert(v: i128, bits: u8, signed: bool) -> Value {
    if bits == 1 {
        return Value::boolean(v != 0);
    }
    let m: i128 = 1i128 << bits;
    let mut r = v.rem_euclid(m);
    if signed && r >= m / 2 {
        r -= m;
    }
    Value { v: r, bits, signed }
}

fn find_text(hay: &[u8], needle: &[u8]) -> bool {
    super::declarations::find(hay, needle).is_some()
}

fn is_floating(t: &[u8]) -> bool {
    t == b"float" || t == b"double" || t == b"long-double"
}

fn promote(a: Value) -> Value {
    if a.bits < 32 {
        Value {
            v: a.v,
            bits: 32,
            signed: true,
        }
    } else {
        a
    }
}
