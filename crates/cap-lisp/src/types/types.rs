// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod parsed;

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::node::Node;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::text::name::Name;
use cap_common::text::names::Names;
use cap_common::text::number::align_up;
use cap_common::text::number::decimal;
use cap_common::window::store::Store;

use crate::macroexpand::macroexpand::Fault;
use crate::shape::message::Message;
use crate::shape::shape::NAME_BYTES;
pub use crate::types::types::parsed::Parsed;

use super::info::ATOM;
use super::info::DECIMAL;
use super::info::FIELD;
use super::info::Field;
use super::info::INFO;
use super::info::INTEGER;
use super::info::Info;
use super::info::NO_WORD;
use super::info::READ;
use super::info::Shape;
use super::info::Ty;
use super::info::UNKNOWN;
use super::info::VOLATILE;
use super::info::WRITE;
use super::key::Key;

pub const BF16: Ty = 25;
pub const BOOL: Ty = 0;
pub const BUILT_IN: [&[u8]; 29] = cap_common::lisp::forms::BUILT_IN_TYPES;
pub const CHAR16: Ty = 27;
pub const F128: Ty = 26;
pub const F16: Ty = 24;
pub const FROM: u32 = 1 << 31;
pub const INTCAP: Ty = 17;
pub const ISIZE: Ty = 14;
pub const LABEL: Ty = 22;
pub const NEVER: Ty = 19;
pub const NULLPTR_T: Ty = 28;
pub const PTRADDR: Ty = 15;
pub const REGIONS: usize = 8;
pub const SCOPED: usize = NAME_BYTES + 16;
pub const STR: Ty = 23;
pub const U32: Ty = 8;
pub const U8: Ty = 6;
pub const UINTCAP: Ty = 16;
pub const UNIT: Ty = 18;
pub const USIZE: Ty = 13;

const ALL_OWNERS: u8 = 0;
const C_WORDS: [&[u8]; 6] = [b"int", b"long", b"short", b"char", b"unsigned", b"double"];
const DESTRUCTOR: usize = 8;
const HEAP_OWNERS: u8 = 2;
const VALUE_OWNERS: u8 = 1;

pub struct Types {
    keys: Names,
    info: Store,
    fields: Store,
    parts: Store,
    cases: Store,
    destructors: Store,
    enums: Store,
    words: Names,
    users: Names,
    user_types: Store,
    constants: Names,
    constant_values: Store,
    pub xlen: u64,
    pub cap: u64,
    pub capabilities: bool,
    pub purecap: bool,
    pub wide_atoms: bool,
    pub nil: Ty,
    pub scope: u32,
    directory: [u8; 1024],
    directory_length: usize,
}

impl Types {
    pub fn add_case(&mut self, system: &mut System, field: &Field) -> Result<u64, Error> {
        let mut b = [0u8; FIELD];
        field.write(&mut b);
        self.cases.add(system, &b).map_err(window)
    }

    pub fn add_field(&mut self, system: &mut System, field: &Field) -> Result<u64, Error> {
        let mut b = [0u8; FIELD];
        field.write(&mut b);
        self.fields.add(system, &b).map_err(window)
    }

    pub fn add_part(&mut self, system: &mut System, field: &Field) -> Result<u64, Error> {
        let mut b = [0u8; FIELD];
        field.write(&mut b);
        self.parts.add(system, &b).map_err(window)
    }

    pub fn alike(&mut self, system: &mut System, a: Ty, b: Ty) -> Result<bool, Error> {
        if a == b {
            return Ok(true);
        }
        if a == UNKNOWN
            || b == UNKNOWN
            || a == INTEGER
            || b == INTEGER
            || a == DECIMAL
            || b == DECIMAL
        {
            return Ok(false);
        }
        let x = self.info(system, a)?;
        let y = self.info(system, b)?;
        if x.shape != y.shape || x.mode != y.mode || x.text != y.text {
            return Ok(false);
        }
        match x.shape {
            Shape::Record | Shape::Variant => Ok(self.base(system, a)? == self.base(system, b)?),
            Shape::Lease
            | Shape::Slice
            | Shape::Option
            | Shape::Interior
            | Shape::Own
            | Shape::Ptr
            | Shape::Uninit => self.alike(system, x.element, y.element),
            Shape::Array => Ok(x.count == y.count && self.alike(system, x.element, y.element)?),
            Shape::Tuple => {
                if x.fields != y.fields {
                    return Ok(false);
                }
                let mut i = 0;
                while i < x.fields as u64 {
                    let f = self.part(system, x.first + i)?;
                    let g = self.part(system, y.first + i)?;
                    if !self.alike(system, f.ty, g.ty)? {
                        return Ok(false);
                    }
                    i += 1;
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    pub fn array_of(&mut self, system: &mut System, element: Ty, n: u64) -> Result<Ty, Error> {
        let e = self.info(system, element)?;
        let mut key = Key::new();
        key.put(b"(array");
        self.put_type(system, &mut key, element)?;
        key.put(b" ").number(n as u128, false).put(b")");
        let mut a = Info::new(Shape::Array, e.size.saturating_mul(n), e.align);
        a.caps = e.caps;
        a.element = element;
        a.count = n;
        self.intern(system, key.get(), &a)
    }

    pub fn base(&mut self, system: &mut System, ty: Ty) -> Result<Ty, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(ty);
        }
        let info = self.info(system, ty)?;
        if (info.shape == Shape::Record || info.shape == Shape::Variant) && info.base != UNKNOWN {
            return Ok(info.base);
        }
        Ok(ty)
    }

    fn built_in(&self, i: usize) -> Info {
        let x = self.xlen;
        match i {
            0 => {
                let mut b = self.scalar(Shape::Bool, 1);
                b.bits = 1;
                b
            }
            1..=5 => self.scalar(Shape::Signed, 1 << (i - 1)),
            6..=10 => self.scalar(Shape::Unsigned, 1 << (i - 6)),
            11 => self.scalar(Shape::Float, 4),
            12 => self.scalar(Shape::Float, 8),
            13 | 15 => self.scalar(Shape::Unsigned, x),
            14 => self.scalar(Shape::Signed, x),
            16 | 17 => {
                let shape = if i == 16 {
                    Shape::Unsigned
                } else {
                    Shape::Signed
                };
                let mut c = Info::new(shape, self.cap, self.cap);
                c.bits = (x * 8) as u32;
                c.caps = self.capabilities;
                c
            }
            18 => Info::new(Shape::Unit, 0, 1),
            19 => Info::new(Shape::Never, 0, 1),
            20 => self.scalar(Shape::Char, 1),
            21 => self.scalar(Shape::Char, 4),
            22 => self.scalar(Shape::Label, x),
            23 => self.str_info(),
            24 | 25 => self.scalar(Shape::Float, 2),
            26 => self.scalar(Shape::Float, 16),
            27 => self.scalar(Shape::Char, 2),
            28 => self.pointer(Shape::Ptr, false),
            _ => self.str_info(),
        }
    }

    pub fn bytes(&mut self, system: &mut System, n: u64) -> Result<Ty, Error> {
        let mut key = Key::new();
        key.put(b"(array u8 ").number(n as u128, false).put(b")");
        let mut a = Info::new(Shape::Array, n, 1);
        a.element = U8;
        a.count = n;
        self.intern(system, key.get(), &a)
    }

    pub fn capability(
        &mut self,
        system: &mut System,
        element: Ty,
        sealed: bool,
    ) -> Result<Ty, Error> {
        let mut key = Key::new();
        key.put(if sealed { b"(sealed" } else { b"(cap" });
        self.put_type(system, &mut key, element)?;
        key.put(b")");
        let mut info = self.pointer(if sealed { Shape::Sealed } else { Shape::Cap }, true);
        info.element = element;
        self.intern(system, key.get(), &info)
    }

    pub fn capability_to(&mut self, system: &mut System, element: Ty) -> Result<Ty, Error> {
        let mut key = Key::new();
        key.put(b"(cap");
        self.put_type(system, &mut key, element)?;
        key.put(b")");
        let mut info = self.pointer(Shape::Cap, true);
        info.element = element;
        self.intern(system, key.get(), &info)
    }

    pub fn case(&mut self, system: &mut System, index: u64) -> Result<Field, Error> {
        let mut b = [0u8; FIELD];
        self.cases.get(system, index, &mut b).map_err(window)?;
        Ok(Field::read(&b))
    }

    pub fn case_count(&self) -> u64 {
        self.cases.length()
    }

    pub fn complex(&mut self, system: &mut System, element: Ty) -> Result<Ty, Error> {
        let e = self.info(system, element)?;
        let mut key = Key::new();
        key.put(b"(complex");
        self.put_type(system, &mut key, element)?;
        key.put(b")");
        let mut c = Info::new(Shape::Tuple, e.size.saturating_mul(2), e.align);
        c.element = element;
        c.fields = 2;
        self.intern(system, key.get(), &c)
    }

    pub fn constant(&mut self, system: &mut System, name: &[u8]) -> Result<Option<u64>, Error> {
        if let Some(v) = self.constant_in(system, self.scope, name)? {
            return Ok(Some(v));
        }
        Ok(match self.limit(name) {
            Some((_, v)) if v >= 0 && v <= u64::MAX as i128 => Some(v as u64),
            _ => None,
        })
    }

    pub fn constant_in(
        &mut self,
        system: &mut System,
        scope: u32,
        name: &[u8],
    ) -> Result<Option<u64>, Error> {
        let mut key = [0u8; SCOPED];
        let kl = Types::scoped(scope, name, &mut key);
        let index = match self.constants.find(system, &key[..kl]).map_err(window)? {
            Some(n) => n.index() as u64,
            None => return Ok(None),
        };
        if index >= self.constant_values.length() {
            return Ok(None);
        }
        let mut b = [0u8; 8];
        self.constant_values
            .get(system, index, &mut b)
            .map_err(window)?;
        Ok(Some(u64::from_le_bytes(b)))
    }

    pub fn datum(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        key: &mut Key,
    ) -> Result<(), Error> {
        let node = nodes.get(system, index)?;
        if node.kind == Kind::List {
            key.put(node.quote.prefix()).put(b"(");
            let mut at = node.first;
            let mut first = true;
            while at != NO_NODE {
                if !first {
                    key.put(b" ");
                }
                first = false;
                self.datum(system, nodes, at, key)?;
                at = nodes.get(system, at)?.next;
            }
            key.put(b")");
            return Ok(());
        }
        if node.text_length == 0 && node.kind == Kind::Integer {
            key.number(node.value, node.negative);
            return Ok(());
        }
        let text = node.kind == Kind::Text;
        if text {
            key.put(b"\"");
        }
        let mut i = 0;
        while i < node.text_length {
            let b = nodes.value(system, &node, i)?;
            if text && (b == b'"' || b == b'\\') {
                key.put(b"\\");
            }
            key.put(&[b]);
            i += 1;
        }
        if text {
            key.put(b"\"");
        }
        Ok(())
    }

    pub fn destructor(
        &mut self,
        system: &mut System,
        ty: Ty,
        out: &mut [u8; NAME_BYTES],
    ) -> Result<usize, Error> {
        let ty = self.base(system, ty)?;
        let mut i = self.destructors.length();
        let mut b = [0u8; DESTRUCTOR];
        while i > 0 {
            i -= 1;
            self.destructors.get(system, i, &mut b).map_err(window)?;
            let mut w = [0u8; 4];
            w.copy_from_slice(&b[..4]);
            if u32::from_le_bytes(w) == ty {
                w.copy_from_slice(&b[4..8]);
                let f = Field::new(u32::from_le_bytes(w), UNKNOWN);
                return self.field_name(system, &f, out);
            }
        }
        Ok(0)
    }

    pub fn enum_case(
        &mut self,
        system: &mut System,
        word: &[u8],
    ) -> Result<Option<(Ty, Option<i128>)>, Error> {
        let mut dot = word.len();
        while dot > 0 && word[dot - 1] != b'.' {
            dot -= 1;
        }
        if dot < 2 || dot == word.len() {
            return Ok(None);
        }
        let ty = match self.user(system, &word[..dot - 1])? {
            Some(t) => t,
            None => return Ok(None),
        };
        let info = self.info(system, ty)?;
        if info.shape != Shape::Enum {
            return Ok(None);
        }
        let first = match self.enum_cases(system, ty)? {
            Some(f) => f,
            None => return Ok(None),
        };
        let signed = self.info(system, info.element)?.shape == Shape::Signed;
        let id = self.find_word(system, &word[dot..])?;
        let mut i = 0u64;
        while i < info.count {
            let m = self.case(system, first + i)?;
            if m.name == id {
                let v = if signed {
                    m.offset as i64 as i128
                } else {
                    m.offset as i128
                };
                return Ok(Some((ty, Some(v))));
            }
            i += 1;
        }
        Ok(Some((ty, None)))
    }

    pub fn enum_case_names(
        &mut self,
        system: &mut System,
        ty: Ty,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        let info = self.info(system, ty)?;
        let first = match self.enum_cases(system, ty)? {
            Some(f) => f,
            None => return Ok(0),
        };
        let mut n = 0usize;
        let mut i = 0u64;
        while i < info.count {
            let m = self.case(system, first + i)?;
            let mut b = [0u8; NAME_BYTES];
            let bl = self.field_name(system, &m, &mut b)?;
            let name = &b[..bl];
            if n + name.len() + 2 > out.len() {
                break;
            }
            if i > 0 {
                out[n] = b',';
                out[n + 1] = b' ';
                n += 2;
            }
            out[n..n + name.len()].copy_from_slice(name);
            n += name.len();
            i += 1;
        }
        Ok(n)
    }

    fn enum_cases(&mut self, system: &mut System, ty: Ty) -> Result<Option<u64>, Error> {
        let mut i = self.enums.length();
        let mut b = [0u8; 12];
        while i > 0 {
            i -= 1;
            self.enums.get(system, i, &mut b).map_err(window)?;
            let mut w = [0u8; 4];
            w.copy_from_slice(&b[..4]);
            if u32::from_le_bytes(w) == ty {
                let mut f = [0u8; 8];
                f.copy_from_slice(&b[4..]);
                return Ok(Some(u64::from_le_bytes(f)));
            }
        }
        Ok(None)
    }

    pub fn field(&mut self, system: &mut System, index: u64) -> Result<Field, Error> {
        let mut b = [0u8; FIELD];
        self.fields.get(system, index, &mut b).map_err(window)?;
        Ok(Field::read(&b))
    }

    pub fn field_count(&self) -> u64 {
        self.fields.length()
    }

    pub fn field_name(
        &mut self,
        system: &mut System,
        f: &Field,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        if f.name == NO_WORD {
            return Ok(0);
        }
        let n = self
            .words
            .get(system, Name { index: f.name }, out)
            .map_err(window)?;
        Ok(n.min(out.len()))
    }

    pub fn find_word(&mut self, system: &mut System, name: &[u8]) -> Result<u32, Error> {
        if name.is_empty() {
            return Ok(NO_WORD);
        }
        Ok(match self.words.find(system, name).map_err(window)? {
            Some(n) => n.index(),
            None => NO_WORD - 1,
        })
    }

    pub fn finish(&mut self, system: &mut System) {
        self.keys.finish(system);
        self.info.finish(system);
        self.fields.finish(system);
        self.parts.finish(system);
        self.cases.finish(system);
        self.users.finish(system);
        self.user_types.finish(system);
        self.constants.finish(system);
        self.constant_values.finish(system);
        self.destructors.finish(system);
        self.enums.finish(system);
        self.words.finish(system);
    }

    pub fn fn_type_from_decl(
        &mut self,
        system: &mut System,
        params: u32,
        first: u64,
        result: Ty,
        variadic: bool,
    ) -> Result<Ty, Error> {
        let mut key = Key::new();
        if variadic {
            key.put(b"(fn {:variadic true} [");
        } else {
            key.put(b"(fn [");
        }
        let mut collected = [Field::new(NO_WORD, UNKNOWN); 64];
        let mut count = 0usize;
        let mut i = 0u32;
        while i < params {
            let p = self.field(system, first + i as u64)?.ty;
            if i > 0 {
                key.put(b" ");
            }
            let mut tt = [0u8; 512];
            let tn = self.text(system, p, &mut tt)?;
            key.put(&tt[..tn]);
            if count < 64 {
                collected[count] = Field::new(NO_WORD, p);
                count += 1;
            }
            i += 1;
        }
        key.put(b"]");
        self.put_type(system, &mut key, result)?;
        key.put(b")");
        let first_field = self.parts.length();
        let mut ci = 0usize;
        while ci < count {
            self.add_part(system, &collected[ci])?;
            ci += 1;
        }
        let mut f = self.pointer(Shape::Fn, false);
        f.element = result;
        f.first = first_field;
        f.fields = count as u32;
        f.variadic = variadic;
        self.intern(system, key.get(), &f)
    }

    pub fn fold(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<u64>, Error> {
        let n = nodes.get(system, index)?;
        match n.kind {
            Kind::Integer => {
                return Ok(if n.negative || n.value > u64::MAX as u128 {
                    None
                } else {
                    Some(n.value as u64)
                });
            }
            Kind::Symbol => {
                let mut w = [0u8; NAME_BYTES];
                let wl = text(system, nodes, &n, &mut w)?;
                return self.constant(system, &w[..wl]);
            }
            Kind::List => {}
            _ => return Ok(None),
        }
        if n.first == NO_NODE || n.children != 3 {
            return Ok(None);
        }
        let head = nodes.get(system, n.first)?;
        let mut h = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut h)?;
        let mut cut = 0;
        while cut < hl && h[cut] != b'.' {
            cut += 1;
        }
        let op = &h[..cut];
        if op == b"the" {
            return self.fold(system, nodes, n.last);
        }
        if op == b"cast" {
            let v = match self.fold(system, nodes, n.last)? {
                Some(v) => v,
                None => return Ok(None),
            };
            let to = nodes.get(system, head.next)?;
            let tl = text(system, nodes, &to, &mut h)?;
            let mut max = [0u8; 16];
            if to.kind != Kind::Symbol || tl + 4 > max.len() {
                return Ok(None);
            }
            max[..tl].copy_from_slice(&h[..tl]);
            max[tl..tl + 4].copy_from_slice(b".MAX");
            return Ok(match self.limit(&max[..tl + 4]) {
                Some((_, m)) if m < 0 || v as i128 <= m => Some(v),
                _ => None,
            });
        }
        let a = match self.fold(system, nodes, head.next)? {
            Some(a) => a,
            None => return Ok(None),
        };
        let b = match self.fold(system, nodes, n.last)? {
            Some(b) => b,
            None => return Ok(None),
        };
        Ok(match op {
            b"add" => a.checked_add(b),
            b"sub" => a.checked_sub(b),
            b"mul" => a.checked_mul(b),
            b"shl" if b < 64 => a.checked_mul(1u64 << b),
            b"shr" if b < 64 => Some(a >> b),
            b"div" => a.checked_div(b),
            b"rem" => a.checked_rem(b),
            _ => None,
        })
    }

    pub fn has_destructor(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        let mut d = [0u8; NAME_BYTES];
        Ok(self.destructor(system, ty, &mut d)? > 0)
    }

    pub fn holds_heap_owner(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        self.owner_walk(system, ty, HEAP_OWNERS)
    }

    pub fn holds_label(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(false);
        }
        let info = self.info(system, ty)?;
        match info.shape {
            Shape::Label => Ok(true),
            Shape::Array => self.holds_label(system, info.element),
            Shape::Tuple => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = self.part(system, info.first + i)?;
                    if self.holds_label(system, f.ty)? {
                        return Ok(true);
                    }
                    i += 1;
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    pub fn holds_lease(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(false);
        }
        let info = self.info(system, ty)?;
        match info.shape {
            Shape::Lease => Ok(true),
            Shape::Slice => Ok(info.mode == READ || info.mode == WRITE),
            Shape::Record => Ok(info.regions > 0),
            Shape::Variant if info.regions > 0 => Ok(true),
            Shape::Variant => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = self.case(system, info.first + i)?;
                    if self.holds_lease(system, f.ty)? {
                        return Ok(true);
                    }
                    i += 1;
                }
                Ok(false)
            }
            Shape::Array | Shape::Option | Shape::Interior | Shape::Uninit | Shape::Own => {
                self.holds_lease(system, info.element)
            }
            Shape::Tuple => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = self.part(system, info.first + i)?;
                    if self.holds_lease(system, f.ty)? {
                        return Ok(true);
                    }
                    i += 1;
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    pub fn holds_owner(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        self.owner_walk(system, ty, ALL_OWNERS)
    }

    pub fn holds_shared(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(false);
        }
        let info = self.info(system, ty)?;
        if info.mode >= ATOM {
            return Ok(true);
        }
        match info.shape {
            Shape::Array | Shape::Option | Shape::Interior | Shape::Uninit => {
                self.holds_shared(system, info.element)
            }
            Shape::Record | Shape::Tuple | Shape::Union => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = if info.shape == Shape::Tuple {
                        self.part(system, info.first + i)?
                    } else {
                        self.field(system, info.first + i)?
                    };
                    if !f.bitfield && self.holds_shared(system, f.ty)? {
                        return Ok(true);
                    }
                    i += 1;
                }
                Ok(false)
            }
            Shape::Variant => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = self.case(system, info.first + i)?;
                    if self.holds_shared(system, f.ty)? {
                        return Ok(true);
                    }
                    i += 1;
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    pub fn holds_tracked(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(false);
        }
        if self.holds_heap_owner(system, ty)? || self.holds_lease(system, ty)? {
            return Ok(true);
        }
        let info = self.info(system, ty)?;
        match info.shape {
            Shape::Cap | Shape::Sealed => Ok(true),
            Shape::Array | Shape::Option | Shape::Interior | Shape::Uninit => {
                self.holds_tracked(system, info.element)
            }
            Shape::Record if self.has_destructor(system, ty)? => Ok(false),
            Shape::Record | Shape::Tuple => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = if info.shape == Shape::Tuple {
                        self.part(system, info.first + i)?
                    } else {
                        self.field(system, info.first + i)?
                    };
                    if !f.bitfield && !f.ghost && self.holds_tracked(system, f.ty)? {
                        return Ok(true);
                    }
                    i += 1;
                }
                Ok(false)
            }
            Shape::Variant => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = self.case(system, info.first + i)?;
                    if self.holds_tracked(system, f.ty)? {
                        return Ok(true);
                    }
                    i += 1;
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    pub fn holds_value_owner(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        self.owner_walk(system, ty, VALUE_OWNERS)
    }

    fn in_region(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        base: Ty,
        args: u32,
        first: u32,
    ) -> Result<Parsed, Error> {
        let info = self.info(system, base)?;
        let mut bt = [0u8; 512];
        let bn = self.text(system, base, &mut bt)?.min(512);
        if (info.shape != Shape::Record && info.shape != Shape::Variant) || info.regions == 0 {
            return Ok(bad(
                b"E004",
                index,
                &[
                    b"`",
                    &bt[..bn],
                    b"` declares no regions, so it takes none; a record holding a lease declares them, {:regions [a]}",
                ],
            ));
        }
        if !args.is_multiple_of(2) || args == 0 || args / 2 > info.regions as u32 {
            return Ok(bad(
                b"E004",
                index,
                &[b"a record in a region is (R :region r), (R :from x), or one :region per declared region"],
            ));
        }
        let mut key = Key::new();
        key.put(b"(").put(&bt[..bn]);
        let mut at = first;
        while at != NO_NODE {
            let k = nodes.get(system, at)?;
            let from = nodes.is(system, &k, b":from")?;
            if !from && !nodes.is(system, &k, b":region")? {
                return Ok(bad(
                    b"E004",
                    at,
                    &[b"a record in a region is (R :region r) or (R :from x)"],
                ));
            }
            if k.next == NO_NODE || nodes.get(system, k.next)?.kind != Kind::Symbol {
                return Ok(bad(b"E004", at, &[b"a region is a symbol"]));
            }
            key.put(if from { b" :from " } else { b" :region " });
            self.datum(system, nodes, k.next, &mut key)?;
            at = nodes.get(system, k.next)?.next;
        }
        key.put(b")");
        if key.overflow {
            return Ok(bad(
                b"E004",
                index,
                &[b"a type's text is at most 512 bytes"],
            ));
        }
        let mut r = info;
        r.base = base;
        Ok(Parsed::Type(self.intern(system, key.get(), &r)?))
    }

    pub fn info(&mut self, system: &mut System, ty: Ty) -> Result<Info, Error> {
        let mut b = [0u8; INFO];
        self.info.get(system, ty as u64, &mut b).map_err(window)?;
        Ok(Info::read(&b))
    }

    pub fn intern(&mut self, system: &mut System, key: &[u8], info: &Info) -> Result<Ty, Error> {
        let directory = self.directory;
        let name = self
            .keys
            .add(system, &directory[..self.directory_length], key)
            .map_err(window)?;
        let index = name.index() as u64;
        if index == self.info.length() {
            let mut b = [0u8; INFO];
            info.write(&mut b);
            self.info.add(system, &b).map_err(window)?;
        }
        Ok(name.index())
    }

    pub fn is_built_in(name: &[u8]) -> bool {
        cap_common::lisp::forms::is_built_in_type(name)
    }

    pub fn is_send(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        self.thread_marker(system, ty, false, 0)
    }

    pub fn is_str(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(false);
        }
        Ok(self.info(system, ty)?.text)
    }

    pub fn is_sync(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        self.thread_marker(system, ty, true, 0)
    }

    pub fn lease(&mut self, system: &mut System, element: Ty, write: bool) -> Result<Ty, Error> {
        let mut key = Key::new();
        key.put(if write {
            b"(lease write"
        } else {
            b"(lease read"
        });
        self.put_type(system, &mut key, element)?;
        key.put(b")");
        let mut info = self.pointer(Shape::Lease, true);
        info.element = element;
        info.mode = if write { WRITE } else { READ };
        self.intern(system, key.get(), &info)
    }

    pub fn lease_in_region(
        &mut self,
        system: &mut System,
        element: Ty,
        write: bool,
        region: &[u8],
    ) -> Result<Ty, Error> {
        let mut key = Key::new();
        key.put(if write {
            b"(lease write"
        } else {
            b"(lease read"
        });
        self.put_type(system, &mut key, element)?;
        key.put(b" :region ");
        key.put(region);
        key.put(b")");
        let mut info = self.pointer(Shape::Lease, true);
        info.element = element;
        info.mode = if write { WRITE } else { READ };
        self.intern(system, key.get(), &info)
    }

    pub fn lease_regions(
        &mut self,
        system: &mut System,
        ty: Ty,
        out: &mut [u32; REGIONS],
    ) -> Result<(usize, bool), Error> {
        let mut count = 0;
        let mut elided = false;
        self.regions_into(system, ty, out, &mut count, &mut elided, 0)?;
        Ok((count, elided))
    }

    pub fn limit(&self, name: &[u8]) -> Option<(Ty, i128)> {
        let mut dot = name.len();
        while dot > 0 && name[dot - 1] != b'.' {
            dot -= 1;
        }
        if dot < 2 {
            return None;
        }
        let (ty, what) = (&name[..dot - 1], &name[dot..]);
        let mut i = 1;
        while i < 15 && BUILT_IN[i] != ty {
            i += 1;
        }
        let (signed, bits) = match i {
            1..=5 => (true, 8u32 << (i - 1)),
            6..=10 => (false, 8u32 << (i - 6)),
            13 => (false, (self.xlen * 8) as u32),
            14 => (true, (self.xlen * 8) as u32),
            _ => return None,
        };
        let value: i128 = match what {
            b"BITS" => return Some((8, bits as i128)),
            b"MAX" if signed && bits == 128 => i128::MAX,
            b"MAX" if signed => (1i128 << (bits - 1)) - 1,
            b"MAX" if bits == 128 => -1,
            b"MAX" => (1i128 << bits) - 1,
            b"MIN" if signed && bits == 128 => i128::MIN,
            b"MIN" if signed => -(1i128 << (bits - 1)),
            b"MIN" => 0,
            _ => return None,
        };
        Some((i as Ty, value))
    }

    pub fn new(system: &mut System, directory: &[u8], target: &Target) -> Result<Types, Error> {
        let xlen = if target.has(b"rv32") { 4 } else { 8 };
        let capabilities = target.has(b"cheri") || target.has(b"soft-caps");
        let mut t = Types {
            keys: Names::new(system, directory, 2).map_err(window)?,
            info: Store::new(system, directory, INFO, 2).map_err(window)?,
            fields: Store::new(system, directory, FIELD, 2).map_err(window)?,
            parts: Store::new(system, directory, FIELD, 2).map_err(window)?,
            cases: Store::new(system, directory, FIELD, 2).map_err(window)?,
            destructors: Store::new(system, directory, DESTRUCTOR, 2).map_err(window)?,
            enums: Store::new(system, directory, 12, 2).map_err(window)?,
            words: Names::new(system, directory, 2).map_err(window)?,
            users: Names::new(system, directory, 2).map_err(window)?,
            user_types: Store::new(system, directory, 4, 2).map_err(window)?,
            constants: Names::new(system, directory, 2).map_err(window)?,
            constant_values: Store::new(system, directory, 8, 2).map_err(window)?,
            xlen,
            cap: if capabilities { 2 * xlen } else { xlen },
            capabilities,
            purecap: target.has(b"purecap"),
            wide_atoms: xlen == 8
                || (target.has(b"cheriot")
                    && target.has(b"cheri")
                    && !target.has(b"a")
                    && !target.has(b"zalrsc")),
            nil: UNKNOWN,
            scope: 0,
            directory: [0; 1024],
            directory_length: 0,
        };
        let n = if directory.len() > 1024 {
            1024
        } else {
            directory.len()
        };
        t.directory[..n].copy_from_slice(&directory[..n]);
        t.directory_length = n;
        let mut i = 0;
        while i < BUILT_IN.len() {
            let info = t.built_in(i);
            t.intern(system, BUILT_IN[i], &info)?;
            i += 1;
        }
        let nil = t.pointer(Shape::Ptr, false);
        t.nil = t.intern(system, b"nil", &nil)?;
        Ok(t)
    }

    fn no_size(&self, index: u32, head: &[u8]) -> Parsed {
        bad(
            b"E006",
            index,
            &[
                b"(",
                head,
                b" ...) needs a type of known size here, not an opaque, scalable or incomplete one",
            ],
        )
    }

    pub fn nth_case(
        &mut self,
        system: &mut System,
        ty: Ty,
        n: u64,
    ) -> Result<Option<(u64, Field)>, Error> {
        let info = self.info(system, ty)?;
        let mut i = 0u64;
        while i < info.fields as u64 {
            let m = self.case(system, info.first + i)?;
            if m.offset == n {
                return Ok(Some((i, m)));
            }
            i += 1 + m.width as u64;
        }
        Ok(None)
    }

    pub fn owner(&mut self, system: &mut System, element: Ty) -> Result<Ty, Error> {
        let mut key = Key::new();
        key.put(b"(own");
        self.put_type(system, &mut key, element)?;
        key.put(b")");
        let mut info = self.pointer(Shape::Own, true);
        info.element = element;
        self.intern(system, key.get(), &info)
    }

    fn owner_walk(&mut self, system: &mut System, ty: Ty, which: u8) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(false);
        }
        let info = self.info(system, ty)?;
        match info.shape {
            Shape::Own => Ok(which != VALUE_OWNERS),
            Shape::Array | Shape::Option | Shape::Interior => {
                self.owner_walk(system, info.element, which)
            }
            Shape::Record if self.has_destructor(system, ty)? => Ok(which != HEAP_OWNERS),
            Shape::Record | Shape::Tuple => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = if info.shape == Shape::Record {
                        self.field(system, info.first + i)?
                    } else {
                        self.part(system, info.first + i)?
                    };
                    if !f.bitfield && !f.ghost && self.owner_walk(system, f.ty, which)? {
                        return Ok(true);
                    }
                    i += 1;
                }
                Ok(false)
            }
            Shape::Variant => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let m = self.case(system, info.first + i)?;
                    let mut k = 0;
                    while k < m.width as u64 {
                        let f = self.case(system, info.first + i + 1 + k)?;
                        if self.owner_walk(system, f.ty, which)? {
                            return Ok(true);
                        }
                        k += 1;
                    }
                    i += 1 + m.width as u64;
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    pub fn pair_of(&mut self, system: &mut System, element: Ty) -> Result<Ty, Error> {
        self.tuple_of(system, element, element)
    }

    pub fn parse(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Parsed, Error> {
        let node = nodes.get(system, index)?;
        if node.kind == Kind::Symbol {
            let mut t = [0u8; NAME_BYTES];
            let n = text(system, nodes, &node, &mut t)?;
            let word = &t[..n];
            if let Some(ty) = self.user(system, word)? {
                return Ok(Parsed::Type(ty));
            }
            if word == b"nil" {
                return Ok(Parsed::Type(self.nil));
            }
            if Types::is_built_in(word)
                && let Some(name) = self.keys.find(system, word).map_err(window)?
            {
                return Ok(Parsed::Type(name.index()));
            }
            let mut i = 0;
            while i < C_WORDS.len() {
                if C_WORDS[i] == word {
                    return Ok(bad(
                        b"E004",
                        index,
                        &[
                            b"`",
                            word,
                            b"` is not a Cap type; use a fixed width such as i32, u64 or f64",
                        ],
                    ));
                }
                i += 1;
            }
            return Ok(bad(
                b"E004",
                index,
                &[b"`", word, b"` is not a type declared before this point"],
            ));
        }
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(bad(
                b"E004",
                index,
                &[b"a type is a name or a list such as (ptr T)"],
            ));
        }
        let head = nodes.get(system, node.first)?;
        let mut h = [0u8; NAME_BYTES];
        let hn = text(system, nodes, &head, &mut h)?;
        let head_word = &h[..hn];
        let mut key = Key::new();
        key.put(b"(").put(head_word);
        let args = node.children - 1;
        let first = head.next;
        let info = match head_word {
            b"str" => {
                if args != 2 {
                    return Ok(self.shape(index, head_word));
                }
                let kn = nodes.get(system, first)?;
                let from = nodes.is(system, &kn, b":from")?;
                if !from && !nodes.is(system, &kn, b":region")? {
                    return Ok(self.shape(index, head_word));
                }
                if nodes.get(system, kn.next)?.kind != Kind::Symbol {
                    return Ok(bad(b"E004", kn.next, &[b"a region is a symbol"]));
                }
                key.put(if from { b" :from " } else { b" :region " });
                self.datum(system, nodes, kn.next, &mut key)?;
                self.str_info()
            }
            b"slice" | b"slice-mut" => {
                if args != 1 && args != 3 {
                    return Ok(self.shape(index, head_word));
                }
                let element = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, element)?;
                if self.holds_label(system, element)? {
                    return Ok(label_escapes(first));
                }
                if args == 3 {
                    let k = nodes.get(system, first)?.next;
                    let kn = nodes.get(system, k)?;
                    let from = nodes.is(system, &kn, b":from")?;
                    if !from && !nodes.is(system, &kn, b":region")? {
                        return Ok(self.shape(index, head_word));
                    }
                    if nodes.get(system, kn.next)?.kind != Kind::Symbol {
                        return Ok(bad(b"E004", kn.next, &[b"a region is a symbol"]));
                    }
                    key.put(if from { b" :from " } else { b" :region " });
                    self.datum(system, nodes, kn.next, &mut key)?;
                }
                let mut info = Info::new(Shape::Slice, 2 * self.cap, self.cap);
                info.caps = self.capabilities;
                info.element = element;
                info.mode = if head_word == b"slice-mut" {
                    WRITE
                } else {
                    READ
                };
                info
            }
            b"ptr" | b"own" | b"sealed" | b"option" | b"cell" | b"uninit" => {
                let extra_ok = (head_word == b"own" || head_word == b"sealed") && args == 2;
                if args != 1 && !extra_ok {
                    return Ok(self.shape(index, head_word));
                }
                let element = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, element)?;
                if extra_ok {
                    let second = nodes.get(system, first)?.next;
                    key.put(b" ");
                    self.datum(system, nodes, second, &mut key)?;
                }
                if head_word != b"uninit" && self.holds_label(system, element)? {
                    return Ok(label_escapes(first));
                }
                let e = self.info(system, element)?;
                let mut info = match head_word {
                    b"ptr" => self.pointer(Shape::Ptr, false),
                    b"own" => self.pointer(Shape::Own, true),
                    b"sealed" => self.pointer(Shape::Sealed, true),
                    b"option" => {
                        if !e.sized || !e.complete {
                            return Ok(self.no_size(first, head_word));
                        }
                        match e.shape {
                            Shape::Ptr
                            | Shape::Cap
                            | Shape::Own
                            | Shape::Lease
                            | Shape::Fn
                            | Shape::Sealed => {
                                let mut o = e;
                                o.shape = Shape::Option;
                                o
                            }
                            _ => {
                                let align = if e.align < 1 { 1 } else { e.align };
                                let mut o = Info::new(
                                    Shape::Option,
                                    align_up(align + e.size, align),
                                    align,
                                );
                                o.caps = e.caps;
                                o
                            }
                        }
                    }
                    _ => {
                        if !e.sized || !e.complete {
                            return Ok(self.no_size(first, head_word));
                        }
                        let mut c = e;
                        c.shape = if head_word == b"cell" {
                            Shape::Interior
                        } else {
                            Shape::Uninit
                        };
                        c
                    }
                };
                info.element = element;
                info
            }
            b"atom" | b"volatile" => {
                if args != 1 {
                    return Ok(self.shape(index, head_word));
                }
                let element = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, element)?;
                if self.holds_label(system, element)? {
                    return Ok(label_escapes(first));
                }
                let e = self.info(system, element)?;
                let atom = head_word == b"atom";
                let capability = e.caps
                    && (e.integral()
                        || e.shape == Shape::Ptr
                        || e.shape == Shape::Cap
                        || e.shape == Shape::Fn);
                let fits = e.sized
                    && e.complete
                    && e.size >= 1
                    && (e.size <= 8 || capability)
                    && e.mode < ATOM
                    && e.shape != Shape::Lease
                    && e.shape != Shape::Own;
                let kind = atom
                    && (e.integral()
                        || e.shape == Shape::Bool
                        || e.shape == Shape::Enum
                        || e.shape == Shape::Ptr)
                    && ((e.size.is_power_of_two() && (e.size <= self.xlen || self.wide_atoms))
                        || capability);
                if !fits || (atom && !kind) {
                    let what: &[u8] = if atom {
                        b"(atom T) takes an integer, bool or pointer of 1, 2, 4 or 8 bytes (8 only on RV64 and on CHERIoT without A)"
                    } else {
                        b"(volatile T) takes a type of 1 to 8 bytes, not an atom, volatile, lease or owner"
                    };
                    return Ok(bad(b"E004", first, &[what]));
                }
                let mut info = e;
                info.mode = if atom { ATOM } else { VOLATILE };
                if atom {
                    info.align = e.size;
                    if self.purecap && e.size < 4 {
                        info.size = 4;
                        info.align = 4;
                    }
                }
                info.element = element;
                info
            }
            b"cap" => {
                if args != 1 && args != 3 {
                    return Ok(self.shape(index, head_word));
                }
                let element = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, element)?;
                if args == 3 {
                    let k = nodes.get(system, first)?.next;
                    let kn = nodes.get(system, k)?;
                    if !nodes.is(system, &kn, b":permissions")? {
                        return Ok(self.shape(index, head_word));
                    }
                    key.put(b" :permissions ");
                    self.datum(system, nodes, kn.next, &mut key)?;
                }
                if self.holds_label(system, element)? {
                    return Ok(label_escapes(first));
                }
                let mut info = self.pointer(Shape::Cap, true);
                info.element = element;
                info
            }
            b"lease" => {
                if args != 2 && args != 4 {
                    return Ok(self.shape(index, head_word));
                }
                let mode = nodes.get(system, first)?;
                if !nodes.is(system, &mode, b"read")? && !nodes.is(system, &mode, b"write")? {
                    return Ok(bad(
                        b"E004",
                        first,
                        &[b"a lease is (lease read T) or (lease write T)"],
                    ));
                }
                key.put(b" ");
                self.datum(system, nodes, first, &mut key)?;
                let element = match self.parse(system, nodes, mode.next)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, element)?;
                if self.holds_label(system, element)? {
                    return Ok(label_escapes(mode.next));
                }
                let write = nodes.is(system, &mode, b"write")?;
                if args == 4 {
                    let k = nodes.get(system, mode.next)?.next;
                    let kn = nodes.get(system, k)?;
                    let from = nodes.is(system, &kn, b":from")?;
                    if !from && !nodes.is(system, &kn, b":region")? {
                        return Ok(self.shape(index, head_word));
                    }
                    if nodes.get(system, kn.next)?.kind != Kind::Symbol {
                        return Ok(bad(b"E004", kn.next, &[b"a region is a symbol"]));
                    }
                    key.put(if from { b" :from " } else { b" :region " });
                    self.datum(system, nodes, kn.next, &mut key)?;
                }
                let mut info = self.pointer(Shape::Lease, true);
                info.element = element;
                info.mode = if write { WRITE } else { READ };
                info
            }
            b"array" | b"vec" => {
                if args != 2 {
                    return Ok(self.shape(index, head_word));
                }
                let element = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, element)?;
                if head_word == b"vec" && self.holds_label(system, element)? {
                    return Ok(label_escapes(first));
                }
                let e = self.info(system, element)?;
                if !e.sized || !e.complete {
                    return Ok(self.no_size(first, head_word));
                }
                let count_index = nodes.get(system, first)?.next;
                let count = nodes.get(system, count_index)?;
                if head_word == b"vec" && nodes.is(system, &count, b"scalable")? {
                    key.put(b" scalable");
                    let mut v = Info::new(Shape::Vector, 0, e.align);
                    v.sized = false;
                    v.element = element;
                    v
                } else {
                    let mut named = None;
                    if count.kind == Kind::Symbol || count.kind == Kind::List {
                        named = self.fold(system, nodes, count_index)?;
                    }
                    if named.is_none() && (count.kind != Kind::Integer || count.negative) {
                        return Ok(bad(
                            b"E004",
                            count_index,
                            &[
                                b"the length of (",
                                head_word,
                                b" T n) is a non-negative integer",
                            ],
                        ));
                    }
                    let n = match named {
                        Some(v) => v,
                        None => count.value as u64,
                    };
                    key.put(b" ").number(n as u128, false);
                    let shape = if head_word == b"vec" {
                        Shape::Vector
                    } else {
                        Shape::Array
                    };
                    let mut a = Info::new(shape, e.size.saturating_mul(n), e.align);
                    a.caps = e.caps;
                    a.element = element;
                    a.count = n;
                    a
                }
            }
            b"result" => return self.result_type(system, nodes, index, first, args, &mut key),
            b"tag" => {
                if args != 1 {
                    return Ok(self.shape(index, head_word));
                }
                let v = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                if self.info(system, v)?.shape != Shape::Variant {
                    return Ok(bad(b"E004", first, &[b"(tag V) names a variant"]));
                }
                return Ok(Parsed::Type(self.tag_type(system, v)?));
            }
            b"tuple" => {
                let mut offset = 0u64;
                let mut align = 1u64;
                let mut caps = false;
                let mut collected = [Field::new(crate::types::info::NO_WORD, UNKNOWN); 64];
                let mut collected_count = 0usize;
                let mut at = first;
                while at != NO_NODE {
                    let element = match self.parse(system, nodes, at)? {
                        Parsed::Type(t) => t,
                        bad => return Ok(bad),
                    };
                    self.put_type(system, &mut key, element)?;
                    let e = self.info(system, element)?;
                    if !e.sized || !e.complete {
                        return Ok(self.no_size(at, head_word));
                    }
                    offset = align_up(offset, e.align);
                    let mut f = Field::new(crate::types::info::NO_WORD, element);
                    f.offset = offset * 8;
                    if collected_count < 64 {
                        collected[collected_count] = f;
                        collected_count += 1;
                    }
                    offset += e.size;
                    if e.align > align {
                        align = e.align;
                    }
                    caps = caps || e.caps;
                    at = nodes.get(system, at)?.next;
                }
                let first_field = self.parts.length();
                let mut ci = 0;
                while ci < collected_count {
                    self.add_part(system, &collected[ci])?;
                    ci += 1;
                }
                let mut t = Info::new(Shape::Tuple, align_up(offset, align), align);
                t.caps = caps;
                t.first = first_field;
                t.fields = collected_count as u32;
                t
            }
            b"fn" => {
                let f0 = nodes.get(system, first)?;
                let params_index = if args == 3 && crate::shape::shape::is_map(&f0) {
                    if f0.children > 0 {
                        key.put(b" ");
                        self.datum(system, nodes, first, &mut key)?;
                    }
                    f0.next
                } else if args == 2 {
                    first
                } else {
                    return Ok(self.shape(index, head_word));
                };
                let params = nodes.get(system, params_index)?;
                if !crate::shape::shape::is_vector(&params) {
                    return Ok(self.shape(index, head_word));
                }
                key.put(b" [");
                let mut collected = [Field::new(crate::types::info::NO_WORD, UNKNOWN); 64];
                let mut at = params.first;
                let mut count = 0usize;
                while at != NO_NODE {
                    let p = match self.parse(system, nodes, at)? {
                        Parsed::Type(t) => t,
                        bad => return Ok(bad),
                    };
                    if count > 0 {
                        key.put(b" ");
                    }
                    if self.holds_label(system, p)? {
                        return Ok(label_escapes(at));
                    }
                    let mut tt = [0u8; 512];
                    let tn = self.text(system, p, &mut tt)?;
                    key.put(&tt[..tn]);
                    if count < 64 {
                        collected[count] = Field::new(crate::types::info::NO_WORD, p);
                        count += 1;
                    }
                    at = nodes.get(system, at)?.next;
                }
                key.put(b"]");
                let result = match self.parse(system, nodes, params.next)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                if self.holds_label(system, result)? {
                    return Ok(label_escapes(params.next));
                }
                self.put_type(system, &mut key, result)?;
                let first_field = self.parts.length();
                let mut ci = 0;
                while ci < count {
                    self.add_part(system, &collected[ci])?;
                    ci += 1;
                }
                let mut f = self.pointer(Shape::Fn, false);
                f.element = result;
                f.first = first_field;
                f.fields = count as u32;
                if args == 3 {
                    let mut b = [0u8; NAME_BYTES];
                    if let Some(n) =
                        crate::shape::shape::attr_text(system, nodes, first, b":callback", &mut b)?
                        && &b[..n] == b"true"
                    {
                        f.callback = true;
                    }
                    if let Some(n) =
                        crate::shape::shape::attr_text(system, nodes, first, b":variadic", &mut b)?
                        && &b[..n] == b"true"
                    {
                        f.variadic = true;
                    }
                }
                f
            }
            b"opaque" => {
                if args != 1 && args != 2 {
                    return Ok(self.shape(index, head_word));
                }
                key.put(b" ");
                self.datum(system, nodes, first, &mut key)?;
                let mut o = Info::new(Shape::Opaque, 0, 1);
                o.sized = false;
                if args == 2 {
                    let map = nodes.get(system, first)?.next;
                    let m = nodes.get(system, map)?;
                    if !crate::shape::shape::is_map(&m) {
                        return Ok(self.shape(index, head_word));
                    }
                    let mut size = None;
                    let mut align = None;
                    let mut at = m.first;
                    while at != NO_NODE {
                        let k = nodes.get(system, at)?;
                        if k.next == NO_NODE {
                            break;
                        }
                        let is_size = nodes.is(system, &k, b":size")?;
                        let is_align = nodes.is(system, &k, b":align")?;
                        if !is_size && !is_align {
                            return Ok(bad(
                                b"E006",
                                at,
                                &[b"an opaque type's map takes :size and :align"],
                            ));
                        }
                        let v = self.fold(system, nodes, k.next)?;
                        if is_size {
                            size = v;
                        } else {
                            align = v;
                        }
                        at = nodes.get(system, k.next)?.next;
                    }
                    let (size, align) = match (size, align) {
                        (Some(s), Some(a))
                            if a != 0 && a & (a - 1) == 0 && a <= 4096 && s % a == 0 =>
                        {
                            (s, a)
                        }
                        _ => {
                            return Ok(bad(
                                b"E006",
                                map,
                                &[b"an opaque type's layout is {:size N, :align A}: constants, A a power of two up to 4096 that divides N"],
                            ));
                        }
                    };
                    key.put(b" :size ").number(size as u128, false);
                    key.put(b" :align ").number(align as u128, false);
                    o = Info::new(Shape::Opaque, size, align);
                }
                o
            }
            b"complex" | b"imaginary" => {
                if args != 1 {
                    return Ok(self.shape(index, head_word));
                }
                let element = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, element)?;
                let e = self.info(system, element)?;
                if e.shape != Shape::Float {
                    return Ok(bad(
                        b"E004",
                        first,
                        &[b"(complex T) and (imaginary T) take a floating-point type"],
                    ));
                }
                if head_word == b"imaginary" {
                    e
                } else {
                    let mut c = Info::new(Shape::Tuple, e.size.saturating_mul(2), e.align);
                    c.element = element;
                    c.fields = 2;
                    c
                }
            }
            b"vla" => {
                if args != 2 {
                    return Ok(self.shape(index, head_word));
                }
                let element = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, element)?;
                let len_node = nodes.get(system, first)?.next;
                key.put(b" ");
                self.datum(system, nodes, len_node, &mut key)?;
                let mut v = Info::new(Shape::Slice, 2 * self.cap, self.cap);
                v.caps = self.capabilities;
                v.element = element;
                v.mode = WRITE;
                v
            }
            b"fam" => {
                if args != 1 {
                    return Ok(self.shape(index, head_word));
                }
                let element = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, element)?;
                let e = self.info(system, element)?;
                let mut f = Info::new(Shape::Array, 0, e.align);
                f.caps = e.caps;
                f.element = element;
                f.count = 0;
                f
            }
            b"zst" => Info::new(Shape::Unit, 0, 1),
            b"cstr" => {
                let mut at = first;
                while at != NO_NODE {
                    key.put(b" ");
                    self.datum(system, nodes, at, &mut key)?;
                    at = nodes.get(system, at)?.next;
                }
                let mut c = self.pointer(Shape::Lease, true);
                c.element = U8;
                c.mode = READ;
                c
            }
            b"shared" | b"weak" => {
                if args != 1 {
                    return Ok(self.shape(index, head_word));
                }
                let element = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, element)?;
                let mut p = self.pointer(Shape::Ptr, true);
                p.element = element;
                p
            }
            b"rref" => {
                if args != 1 && args != 3 {
                    return Ok(self.shape(index, head_word));
                }
                let element = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, element)?;
                if args == 3 {
                    let k = nodes.get(system, first)?.next;
                    let kn = nodes.get(system, k)?;
                    key.put(b" ");
                    self.datum(system, nodes, k, &mut key)?;
                    key.put(b" ");
                    self.datum(system, nodes, kn.next, &mut key)?;
                }
                let mut r = self.pointer(Shape::Lease, true);
                r.element = element;
                r.mode = WRITE;
                r
            }
            b"pinned" | b"thread-local" => {
                if args != 1 {
                    return Ok(self.shape(index, head_word));
                }
                let element = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, element)?;
                let mut info = self.info(system, element)?;
                info.element = element;
                info
            }
            b"member-ptr" => {
                if args != 2 {
                    return Ok(self.shape(index, head_word));
                }
                let class_ty = match self.parse(system, nodes, first)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, class_ty)?;
                let field_node = nodes.get(system, first)?.next;
                let field_ty = match self.parse(system, nodes, field_node)? {
                    Parsed::Type(t) => t,
                    bad => return Ok(bad),
                };
                self.put_type(system, &mut key, field_ty)?;
                let mut m = self.scalar(Shape::Signed, self.xlen);
                m.element = field_ty;
                m
            }
            b"member-fn-ptr" => {
                let mut at = first;
                while at != NO_NODE {
                    key.put(b" ");
                    self.datum(system, nodes, at, &mut key)?;
                    at = nodes.get(system, at)?.next;
                }
                let mut m = Info::new(Shape::Tuple, 2 * self.cap, self.cap);
                m.caps = self.capabilities;
                m.fields = 2;
                m
            }
            b"jmp-buf" => {
                let size = 14 * self.cap + 12 * 8;
                let mut j = Info::new(Shape::Record, size, self.cap);
                j.caps = self.capabilities;
                j
            }
            b"va-list" => {
                let mut v = self.pointer(Shape::Ptr, false);
                v.element = U8;
                v
            }
            b"closure" => {
                let mut at = first;
                while at != NO_NODE {
                    key.put(b" ");
                    self.datum(system, nodes, at, &mut key)?;
                    at = nodes.get(system, at)?.next;
                }
                self.pointer(Shape::Fn, false)
            }
            b"dyn" => {
                let mut at = first;
                while at != NO_NODE {
                    key.put(b" ");
                    self.datum(system, nodes, at, &mut key)?;
                    at = nodes.get(system, at)?.next;
                }
                let mut d = Info::new(Shape::Slice, 2 * self.cap, self.cap);
                d.caps = self.capabilities;
                d.element = U8;
                d
            }
            b"coro-handle" => {
                let mut at = first;
                while at != NO_NODE {
                    key.put(b" ");
                    self.datum(system, nodes, at, &mut key)?;
                    at = nodes.get(system, at)?.next;
                }
                self.pointer(Shape::Ptr, true)
            }
            b"impl-trait" | b"assoc-type" | b"type-param" | b"const-param" | b"pack-param"
            | b"future" | b"generator" | b"tagged-union" => {
                let mut at = first;
                while at != NO_NODE {
                    key.put(b" ");
                    self.datum(system, nodes, at, &mut key)?;
                    at = nodes.get(system, at)?.next;
                }
                let mut o = Info::new(Shape::Opaque, 0, 1);
                o.sized = false;
                o
            }
            _ => {
                if let Some(base) = self.user(system, head_word)? {
                    return self.in_region(system, nodes, index, base, args, first);
                }
                return Ok(bad(
                    b"E004",
                    node.first,
                    &[
                        b"`",
                        head_word,
                        b"` is not a type constructor (draft section 4.4)",
                    ],
                ));
            }
        };
        key.put(b")");
        if key.overflow {
            return Ok(bad(
                b"E004",
                index,
                &[b"a type's text is at most 512 bytes"],
            ));
        }
        let ty = self.intern(system, key.get(), &info)?;
        Ok(Parsed::Type(ty))
    }

    pub fn part(&mut self, system: &mut System, index: u64) -> Result<Field, Error> {
        let mut b = [0u8; FIELD];
        self.parts.get(system, index, &mut b).map_err(window)?;
        Ok(Field::read(&b))
    }

    fn pointer(&self, shape: Shape, always_cap: bool) -> Info {
        let mut info = if (always_cap && self.capabilities) || self.purecap {
            let mut c = Info::new(shape, self.cap, self.cap);
            c.caps = true;
            c
        } else {
            Info::new(shape, self.xlen, self.xlen)
        };
        info.bits = (self.xlen * 8) as u32;
        info
    }

    pub fn pointer_to(&mut self, system: &mut System, element: Ty) -> Result<Ty, Error> {
        let mut key = Key::new();
        key.put(b"(ptr");
        self.put_type(system, &mut key, element)?;
        key.put(b")");
        let mut info = self.pointer(Shape::Ptr, false);
        info.element = element;
        self.intern(system, key.get(), &info)
    }

    fn put_type(&mut self, system: &mut System, key: &mut Key, ty: Ty) -> Result<(), Error> {
        let mut t = [0u8; 512];
        let n = self.text(system, ty, &mut t)?;
        key.put(b" ").put(&t[..n]);
        Ok(())
    }

    pub fn region(
        &mut self,
        system: &mut System,
        ty: Ty,
        out: &mut [u8; NAME_BYTES],
    ) -> Result<(bool, usize), Error> {
        let mut t = [0u8; 512];
        let n = self.text(system, ty, &mut t)?;
        let text = &t[..n];
        let mut i = n;
        while i > 0 {
            i -= 1;
            if text[i] == b':' && i > 0 && text[i - 1] == b' ' {
                let from = text[i..].starts_with(b":from ");
                let region = text[i..].starts_with(b":region ");
                if from || region {
                    let start = i + if from { 6 } else { 8 };
                    let mut end = start;
                    while end < n && text[end] != b')' && text[end] != b' ' {
                        end += 1;
                    }
                    let l = if end - start > NAME_BYTES {
                        NAME_BYTES
                    } else {
                        end - start
                    };
                    out[..l].copy_from_slice(&text[start..start + l]);
                    return Ok((from, l));
                }
                return Ok((false, 0));
            }
            if text[i] == b'(' || text[i] == b')' && i + 1 < n {
                return Ok((false, 0));
            }
        }
        Ok((false, 0))
    }

    fn regions_into(
        &mut self,
        system: &mut System,
        ty: Ty,
        out: &mut [u32; REGIONS],
        count: &mut usize,
        elided: &mut bool,
        depth: u32,
    ) -> Result<(), Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL || depth > 16 {
            return Ok(());
        }
        let info = self.info(system, ty)?;
        let named = match info.shape {
            Shape::Lease => true,
            Shape::Slice => info.mode == READ || info.mode == WRITE,
            Shape::Record | Shape::Variant => info.regions > 0,
            _ => false,
        };
        if named {
            if (info.shape == Shape::Record || info.shape == Shape::Variant) && info.base == UNKNOWN
            {
                *elided = true;
                return Ok(());
            }
            if info.shape == Shape::Record || info.shape == Shape::Variant {
                let mut t = [0u8; 512];
                let n = self.text(system, ty, &mut t)?.min(512);
                let mut i = 0;
                while i < n {
                    let from = t[i..n].starts_with(b" :from ");
                    let region = t[i..n].starts_with(b" :region ");
                    if from || region {
                        let start = i + if from { 7 } else { 9 };
                        let mut end = start;
                        while end < n && t[end] != b')' && t[end] != b' ' {
                            end += 1;
                        }
                        let mut w = self.word(system, &t[start..end])?;
                        if from {
                            w |= FROM;
                        }
                        let mut known = false;
                        let mut j = 0;
                        while j < *count {
                            known = known || out[j] == w;
                            j += 1;
                        }
                        if !known && *count < REGIONS {
                            out[*count] = w;
                            *count += 1;
                        }
                        i = end;
                    } else {
                        i += 1;
                    }
                }
                return Ok(());
            }
            let mut r = [0u8; NAME_BYTES];
            let (from, n) = self.region(system, ty, &mut r)?;
            let next = if info.shape == Shape::Lease {
                let elem = self.info(system, info.element)?;
                if elem.shape == Shape::Slice {
                    elem.element
                } else {
                    info.element
                }
            } else {
                info.element
            };
            if n == 0 {
                *elided = true;
                return self.regions_into(system, next, out, count, elided, depth + 1);
            }
            let mut w = self.word(system, &r[..n])?;
            if from {
                w |= FROM;
            }
            let mut known = false;
            let mut i = 0;
            while i < *count {
                if out[i] == w {
                    known = true;
                }
                i += 1;
            }
            if !known && *count < REGIONS {
                out[*count] = w;
                *count += 1;
            }
            return self.regions_into(system, next, out, count, elided, depth + 1);
        }
        match info.shape {
            Shape::Array | Shape::Option | Shape::Interior | Shape::Uninit | Shape::Own => {
                self.regions_into(system, info.element, out, count, elided, depth + 1)
            }
            Shape::Tuple => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = self.part(system, info.first + i)?;
                    self.regions_into(system, f.ty, out, count, elided, depth + 1)?;
                    i += 1;
                }
                Ok(())
            }
            Shape::Variant => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = self.case(system, info.first + i)?;
                    self.regions_into(system, f.ty, out, count, elided, depth + 1)?;
                    i += 1;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn result_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        first: u32,
        args: u32,
        key: &mut Key,
    ) -> Result<Parsed, Error> {
        if args != 2 {
            return Ok(self.shape(index, b"result"));
        }
        let second = nodes.get(system, first)?.next;
        let mut tys = [UNKNOWN; 2];
        let mut size = 0u64;
        let mut align = 1u64;
        let mut caps = false;
        let mut k = 0;
        while k < 2 {
            let at = if k == 0 { first } else { second };
            let t = match self.parse(system, nodes, at)? {
                Parsed::Type(t) => t,
                bad => return Ok(bad),
            };
            self.put_type(system, key, t)?;
            if self.holds_label(system, t)? {
                return Ok(label_escapes(at));
            }
            let e = self.info(system, t)?;
            if !e.sized || !e.complete {
                return Ok(self.no_size(at, b"result"));
            }
            if e.size > size {
                size = e.size;
            }
            if e.align > align {
                align = e.align;
            }
            caps = caps || e.caps;
            tys[k] = t;
            k += 1;
        }
        key.put(b")");
        if key.overflow {
            return Ok(bad(
                b"E004",
                index,
                &[b"a type's text is at most 512 bytes"],
            ));
        }
        if let Some(name) = self.keys.find(system, key.get()).map_err(window)? {
            return Ok(Parsed::Type(name.index()));
        }
        let base = align_up(1, align);
        let entries = self.cases.length();
        let mut k = 0;
        while k < 2 {
            let word = self.word(system, if k == 0 { b"ok" } else { b"err" })?;
            let mut m = Field::new(word, UNIT);
            m.offset = k as u64;
            m.width = 1;
            self.add_case(system, &m)?;
            let zero = self.word(system, b"0")?;
            let mut f = Field::new(zero, tys[k]);
            f.offset = base * 8;
            self.add_case(system, &f)?;
            k += 1;
        }
        let mut info = Info::new(Shape::Variant, align_up(base + size, align), align);
        info.caps = caps;
        info.count = 2;
        info.first = entries;
        info.fields = 4;
        info.element = tys[0];
        let ty = self.intern(system, key.get(), &info)?;
        Ok(Parsed::Type(ty))
    }

    fn scalar(&self, shape: Shape, size: u64) -> Info {
        let align = if size > 2 * self.xlen {
            2 * self.xlen
        } else {
            size
        };
        let mut info = Info::new(shape, size, align);
        info.bits = (size * 8) as u32;
        info
    }

    pub fn scoped(scope: u32, name: &[u8], out: &mut [u8; SCOPED]) -> usize {
        let n = name.len().min(NAME_BYTES);
        out[..n].copy_from_slice(&name[..n]);
        if scope == 0 {
            return n;
        }
        out[n] = b'@';
        n + 1 + decimal(scope as u64, &mut out[n + 1..])
    }

    pub fn select(
        &mut self,
        system: &mut System,
        ty: Ty,
        selector: &[u8],
    ) -> Result<Option<(u64, Field)>, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(None);
        }
        let info = self.info(system, ty)?;
        if info.shape == Shape::Tuple {
            if selector.is_empty() || selector.len() > 9 {
                return Ok(None);
            }
            let mut n = 0u64;
            let mut i = 0;
            while i < selector.len() {
                let c = selector[i];
                if !c.is_ascii_digit() {
                    return Ok(None);
                }
                n = n * 10 + (c - b'0') as u64;
                i += 1;
            }
            if n >= info.fields as u64 {
                return Ok(None);
            }
            return Ok(Some((n, self.part(system, info.first + n)?)));
        }
        if info.shape == Shape::Variant {
            let mut dot = 0;
            while dot < selector.len() && selector[dot] != b'.' {
                dot += 1;
            }
            if dot + 1 >= selector.len() {
                return Ok(None);
            }
            let (_, at, width) = match self.variant_case(system, ty, &selector[..dot])? {
                Some(c) => c,
                None => return Ok(None),
            };
            let rest = &selector[dot + 1..];
            let mut n = 0u64;
            let mut digits = rest.len() <= 9;
            let mut i = 0;
            while i < rest.len() {
                if !rest[i].is_ascii_digit() {
                    digits = false;
                } else {
                    n = n * 10 + (rest[i] - b'0') as u64;
                }
                i += 1;
            }
            let mut j = 0u64;
            while j < width as u64 {
                let f = self.case(system, info.first + at + 1 + j)?;
                if f.name == self.find_word(system, rest)? || (digits && n == j) {
                    return Ok(Some((at + 1 + j, f)));
                }
                j += 1;
            }
            return Ok(None);
        }
        if info.shape != Shape::Record && info.shape != Shape::Union {
            return Ok(None);
        }
        let mut i = 0;
        while i < info.fields as u64 {
            let f = self.field(system, info.first + i)?;
            if f.name == self.find_word(system, selector)? {
                return Ok(Some((i, f)));
            }
            i += 1;
        }
        Ok(None)
    }

    pub fn set_constant_in(
        &mut self,
        system: &mut System,
        scope: u32,
        name: &[u8],
        value: u64,
    ) -> Result<(), Error> {
        let mut key = [0u8; SCOPED];
        let kl = Types::scoped(scope, name, &mut key);
        let directory = self.directory;
        let index = self
            .constants
            .add(system, &directory[..self.directory_length], &key[..kl])
            .map_err(window)?
            .index() as u64;
        while self.constant_values.length() <= index {
            self.constant_values
                .add(system, &[0u8; 8])
                .map_err(window)?;
        }
        self.constant_values
            .set(system, index, &value.to_le_bytes())
            .map_err(window)
    }

    pub fn set_destructor(
        &mut self,
        system: &mut System,
        ty: Ty,
        name: &[u8],
    ) -> Result<(), Error> {
        let mut b = [0u8; DESTRUCTOR];
        b[..4].copy_from_slice(&ty.to_le_bytes());
        let w = self.word(system, name)?;
        b[4..8].copy_from_slice(&w.to_le_bytes());
        self.destructors.add(system, &b).map_err(window)?;
        Ok(())
    }

    pub fn set_enum_cases(&mut self, system: &mut System, ty: Ty, first: u64) -> Result<(), Error> {
        let mut b = [0u8; 12];
        b[..4].copy_from_slice(&ty.to_le_bytes());
        b[4..].copy_from_slice(&first.to_le_bytes());
        self.enums.add(system, &b).map_err(window)?;
        Ok(())
    }

    pub fn set_info(&mut self, system: &mut System, ty: Ty, info: &Info) -> Result<(), Error> {
        let mut b = [0u8; INFO];
        info.write(&mut b);
        self.info.set(system, ty as u64, &b).map_err(window)
    }

    pub fn set_user(&mut self, system: &mut System, name: &[u8], ty: Ty) -> Result<(), Error> {
        self.set_user_in(system, self.scope, name, ty)
    }

    pub fn set_user_in(
        &mut self,
        system: &mut System,
        scope: u32,
        name: &[u8],
        ty: Ty,
    ) -> Result<(), Error> {
        let mut key = [0u8; SCOPED];
        let kl = Types::scoped(scope, name, &mut key);
        let directory = self.directory;
        let index = self
            .users
            .add(system, &directory[..self.directory_length], &key[..kl])
            .map_err(window)?
            .index() as u64;
        while self.user_types.length() <= index {
            self.user_types
                .add(system, &UNKNOWN.to_le_bytes())
                .map_err(window)?;
        }
        self.user_types
            .set(system, index, &ty.to_le_bytes())
            .map_err(window)
    }

    fn shape(&self, index: u32, head: &[u8]) -> Parsed {
        let shape: &[u8] = match head {
            b"cap" => b"(cap T) or (cap T :permissions (p...))",
            b"lease" => b"(lease read T) or (lease write T :region r)",
            b"array" => b"(array T n)",
            b"vec" => b"(vec T n) or (vec T scalable)",
            b"fn" => b"(fn {attrs} [T...] R)",
            b"opaque" => b"(opaque name) or (opaque name {:size N, :align A})",
            b"result" => b"(result T E)",
            b"tag" => b"(tag V)",
            b"slice" => b"(slice T) or (slice T :region r)",
            b"slice-mut" => b"(slice-mut T) or (slice-mut T :region r)",
            b"str" => b"str or (str :region r)",
            _ => b"(HEAD T)",
        };
        bad(
            b"E004",
            index,
            &[b"this type has the wrong shape; write ", shape],
        )
    }

    pub fn slice_type(
        &mut self,
        system: &mut System,
        element: Ty,
        write: bool,
    ) -> Result<Ty, Error> {
        let mut key = Key::new();
        key.put(if write { b"(slice-mut" } else { b"(slice" });
        self.put_type(system, &mut key, element)?;
        key.put(b")");
        let mut s = Info::new(Shape::Slice, 2 * self.cap, self.cap);
        s.caps = self.capabilities;
        s.element = element;
        s.mode = if write { WRITE } else { READ };
        self.intern(system, key.get(), &s)
    }

    fn str_info(&self) -> Info {
        let mut s = Info::new(Shape::Slice, 2 * self.cap, self.cap);
        s.caps = self.capabilities;
        s.element = U8;
        s.mode = READ;
        s.text = true;
        s
    }

    pub fn tag_type(&mut self, system: &mut System, variant: Ty) -> Result<Ty, Error> {
        let variant = self.base(system, variant)?;
        let mut key = Key::new();
        key.put(b"(tag");
        self.put_type(system, &mut key, variant)?;
        key.put(b")");
        let v = self.info(system, variant)?;
        let repr: &[u8] = match tag_bytes(v.count) {
            1 => b"u8",
            2 => b"u16",
            _ => b"u32",
        };
        let element = match self.keys.find(system, repr).map_err(window)? {
            Some(n) => n.index(),
            None => return Ok(UNKNOWN),
        };
        let mut info = self.info(system, element)?;
        info.shape = Shape::Enum;
        info.element = element;
        info.first = variant as u64;
        info.count = v.count;
        self.intern(system, key.get(), &info)
    }

    pub fn tag_variant(&mut self, system: &mut System, ty: Ty) -> Result<Option<Ty>, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(None);
        }
        let info = self.info(system, ty)?;
        Ok(if info.shape == Shape::Enum && info.first != 0 {
            Some(info.first as Ty)
        } else {
            None
        })
    }

    pub fn text(
        &mut self,
        system: &mut System,
        ty: Ty,
        out: &mut [u8; 512],
    ) -> Result<usize, Error> {
        let n = self
            .keys
            .get(system, Name { index: ty }, out)
            .map_err(window)?;
        Ok(if n > 512 { 512 } else { n })
    }

    fn thread_marker(
        &mut self,
        system: &mut System,
        ty: Ty,
        sync: bool,
        depth: u32,
    ) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL || ty == UNIT || ty == NEVER || depth > 16
        {
            return Ok(true);
        }
        let info = self.info(system, ty)?;
        match info.shape {
            Shape::Bool
            | Shape::Signed
            | Shape::Unsigned
            | Shape::Char
            | Shape::Float
            | Shape::Unit
            | Shape::Never
            | Shape::Enum
            | Shape::Fn => Ok(true),
            Shape::Ptr => Ok(false),
            Shape::Cap | Shape::Sealed => Ok(true),
            Shape::Own => self.thread_marker(system, info.element, sync, depth + 1),
            Shape::Lease => {
                if info.mode == READ {
                    self.thread_marker(system, info.element, true, depth + 1)
                } else {
                    self.thread_marker(system, info.element, sync, depth + 1)
                }
            }
            Shape::Interior => {
                if info.mode == ATOM {
                    self.thread_marker(system, info.element, false, depth + 1)
                } else if sync {
                    Ok(false)
                } else {
                    self.thread_marker(system, info.element, false, depth + 1)
                }
            }
            Shape::Array | Shape::Slice | Shape::Option | Shape::Uninit | Shape::Vector => {
                self.thread_marker(system, info.element, sync, depth + 1)
            }
            Shape::Tuple => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = self.part(system, info.first + i)?;
                    if !self.thread_marker(system, f.ty, sync, depth + 1)? {
                        return Ok(false);
                    }
                    i += 1;
                }
                Ok(true)
            }
            Shape::Record | Shape::Union => {
                let explicit = if sync { info.sync } else { info.send };
                if explicit == super::info::MARKER_YES {
                    return Ok(true);
                }
                if explicit == super::info::MARKER_NO {
                    return Ok(false);
                }
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = self.field(system, info.first + i)?;
                    if !f.ghost && !self.thread_marker(system, f.ty, sync, depth + 1)? {
                        return Ok(false);
                    }
                    i += 1;
                }
                Ok(true)
            }
            Shape::Variant => {
                let explicit = if sync { info.sync } else { info.send };
                if explicit == super::info::MARKER_YES {
                    return Ok(true);
                }
                if explicit == super::info::MARKER_NO {
                    return Ok(false);
                }
                let mut i = 0;
                while i < info.fields as u64 {
                    let m = self.case(system, info.first + i)?;
                    let mut k = 0;
                    while k < m.width as u64 {
                        let f = self.case(system, info.first + i + 1 + k)?;
                        if !self.thread_marker(system, f.ty, sync, depth + 1)? {
                            return Ok(false);
                        }
                        k += 1;
                    }
                    i += 1 + m.width as u64;
                }
                Ok(true)
            }
            Shape::Opaque | Shape::Label => Ok(false),
        }
    }

    pub fn tuple_of(&mut self, system: &mut System, a: Ty, b: Ty) -> Result<Ty, Error> {
        let mut key = Key::new();
        key.put(b"(tuple");
        self.put_type(system, &mut key, a)?;
        self.put_type(system, &mut key, b)?;
        key.put(b")");
        if let Some(name) = self.keys.find(system, key.get()).map_err(window)? {
            return Ok(name.index());
        }
        let ea = self.info(system, a)?;
        let eb = self.info(system, b)?;
        let first = self.parts.length();
        let mut f = Field::new(crate::types::info::NO_WORD, a);
        self.add_part(system, &f)?;
        let second = align_up(ea.size, eb.align);
        f = Field::new(crate::types::info::NO_WORD, b);
        f.offset = second * 8;
        self.add_part(system, &f)?;
        let wider = if ea.align > eb.align {
            ea.align
        } else {
            eb.align
        };
        let align = if wider < 1 { 1 } else { wider };
        let mut t = Info::new(Shape::Tuple, align_up(second + eb.size, align), align);
        t.caps = ea.caps || eb.caps;
        t.first = first;
        t.fields = 2;
        self.intern(system, key.get(), &t)
    }

    pub fn user(&mut self, system: &mut System, name: &[u8]) -> Result<Option<Ty>, Error> {
        self.user_in(system, self.scope, name)
    }

    pub fn user_in(
        &mut self,
        system: &mut System,
        scope: u32,
        name: &[u8],
    ) -> Result<Option<Ty>, Error> {
        let mut key = [0u8; SCOPED];
        let kl = Types::scoped(scope, name, &mut key);
        let index = match self.users.find(system, &key[..kl]).map_err(window)? {
            Some(n) => n.index() as u64,
            None => return Ok(None),
        };
        if index >= self.user_types.length() {
            return Ok(None);
        }
        let mut b = [0u8; 4];
        self.user_types.get(system, index, &mut b).map_err(window)?;
        Ok(Some(u32::from_le_bytes(b)))
    }

    pub fn variant_case(
        &mut self,
        system: &mut System,
        ty: Ty,
        name: &[u8],
    ) -> Result<Option<(u64, u64, u32)>, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(None);
        }
        let info = self.info(system, ty)?;
        if info.shape != Shape::Variant {
            return Ok(None);
        }
        let id = self.find_word(system, name)?;
        let mut i = 0u64;
        while i < info.fields as u64 {
            let m = self.case(system, info.first + i)?;
            if m.name == id {
                return Ok(Some((m.offset, i, m.width)));
            }
            i += 1 + m.width as u64;
        }
        Ok(None)
    }

    pub fn word(&mut self, system: &mut System, name: &[u8]) -> Result<u32, Error> {
        if name.is_empty() {
            return Ok(NO_WORD);
        }
        let directory = self.directory;
        let n = self
            .words
            .add(system, &directory[..self.directory_length], name)
            .map_err(window)?;
        Ok(n.index())
    }

    pub fn zeroable(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(false);
        }
        let info = self.info(system, ty)?;
        match info.shape {
            Shape::Bool
            | Shape::Signed
            | Shape::Unsigned
            | Shape::Char
            | Shape::Float
            | Shape::Unit
            | Shape::Vector
            | Shape::Uninit
            | Shape::Ptr
            | Shape::Cap
            | Shape::Fn
            | Shape::Option => Ok(true),
            Shape::Array | Shape::Interior => self.zeroable(system, info.element),
            Shape::Record | Shape::Tuple | Shape::Union => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = if info.shape == Shape::Tuple {
                        self.part(system, info.first + i)?
                    } else {
                        self.field(system, info.first + i)?
                    };
                    if !f.ghost && !self.zeroable(system, f.ty)? {
                        return Ok(false);
                    }
                    i += 1;
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

pub fn bad(code: &'static [u8], node: u32, parts: &[&[u8]]) -> Parsed {
    let mut message = Message::new();
    let mut i = 0;
    while i < parts.len() {
        message.put(parts[i]);
        i += 1;
    }
    Parsed::Bad(Fault {
        code,
        node,
        message,
    })
}

pub fn label_escapes(node: u32) -> Parsed {
    bad(
        b"E005",
        node,
        &[b"a label value never leaves its function: it may be held only in locals and their arrays and tuples"],
    )
}

pub fn tag_bytes(cases: u64) -> u64 {
    if cases <= 256 {
        1
    } else if cases <= 65536 {
        2
    } else {
        4
    }
}

pub fn text(
    system: &mut System,
    nodes: &mut Nodes,
    node: &Node,
    out: &mut [u8; NAME_BYTES],
) -> Result<usize, Error> {
    let n = nodes.text(system, node, out)?;
    Ok(if n > NAME_BYTES { NAME_BYTES } else { n })
}

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
}
