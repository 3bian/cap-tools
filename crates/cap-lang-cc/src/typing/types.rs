// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_infer::text::{Name, Text};

use crate::typing::fault::Fault;

pub const TYPES: usize = 32768;
pub const PARAMS: usize = 32768;
pub const NO_LENGTH: u64 = u64::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Void,
    Bool,
    Int,
    Float,
    Pointer,
    Array,
    Record,
    Union,
    Function,
    Label,
    Complex,
    Imaginary,
    Vla,
    Fam,
    VaList,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Type {
    pub kind: Kind,
    pub signed: bool,
    pub size: u64,
    pub align: u64,
    pub inner: u32,
    pub length: u64,
    pub name: Name,
    pub plain: bool,
    pub typedef: bool,
    pub first: u32,
    pub count: u32,
    pub variadic: bool,
    pub complete: bool,
    pub word: bool,
    pub owner: u8,
    pub spelling: u8,
    pub intcap: bool,
    pub volatile: bool,
    pub atomic: bool,
    pub callback: bool,
    pub alias: u32,
    pub enumeration: bool,
    pub has_lease: bool,
    pub forward: bool,
    pub emitted: bool,
}

impl Type {
    pub fn new(kind: Kind) -> Type {
        Type {
            kind,
            signed: false,
            size: 0,
            align: 1,
            inner: 0,
            length: 0,
            name: Name::new(),
            plain: false,
            typedef: false,
            first: 0,
            count: 0,
            variadic: false,
            complete: true,
            word: false,
            owner: 0,
            spelling: 0,
            intcap: false,
            volatile: false,
            atomic: false,
            callback: false,
            alias: 0,
            enumeration: false,
            has_lease: false,
            forward: false,
            emitted: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub long: u64,
    pub pointer: u64,
    pub char_signed: bool,
    pub short_wchar: bool,
    pub cheriot: bool,
}

pub const VOID: u32 = 0;
pub const BOOL: u32 = 1;
pub const I8: u32 = 2;
pub const U8: u32 = 3;
pub const I16: u32 = 4;
pub const U16: u32 = 5;
pub const I32: u32 = 6;
pub const U32: u32 = 7;
pub const I64: u32 = 8;
pub const U64: u32 = 9;
pub const I128: u32 = 10;
pub const U128: u32 = 11;
pub const F32: u32 = 12;
pub const F64: u32 = 13;
pub const USIZE: u32 = 14;
pub const ISIZE: u32 = 15;
pub const LABEL: u32 = 16;
pub const INTCAP: u32 = 24;
pub const UINTCAP: u32 = 25;
pub const F128: u32 = 26;
pub const CF32: u32 = 27;
pub const CF64: u32 = 28;
pub const CF128: u32 = 29;
pub const VA_LIST: u32 = 30;

const RENAMES: usize = 1024;
const INTERN_BUCKETS: usize = 8192;
const FN_BUCKETS: usize = 4096;
const TAG_BUCKETS: usize = 4096;
const NO_TYPE: u32 = u32::MAX;

fn kind_code(k: Kind) -> u32 {
    match k {
        Kind::Void => 0,
        Kind::Bool => 1,
        Kind::Int => 2,
        Kind::Float => 3,
        Kind::Pointer => 4,
        Kind::Array => 5,
        Kind::Record => 6,
        Kind::Union => 7,
        Kind::Function => 8,
        Kind::Label => 9,
        Kind::Complex => 10,
        Kind::Imaginary => 11,
        Kind::Vla => 12,
        Kind::Fam => 13,
        Kind::VaList => 14,
    }
}

fn fnv_u32(mut h: u32, v: u32) -> u32 {
    h ^= v & 0xff;
    h = h.wrapping_mul(16777619);
    h ^= (v >> 8) & 0xff;
    h = h.wrapping_mul(16777619);
    h ^= (v >> 16) & 0xff;
    h = h.wrapping_mul(16777619);
    h ^= (v >> 24) & 0xff;
    h.wrapping_mul(16777619)
}

fn fnv_bytes(mut h: u32, bytes: &[u8]) -> u32 {
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u32;
        h = h.wrapping_mul(16777619);
        i += 1;
    }
    h
}

fn hash_type(t: &Type) -> usize {
    let mut h: u32 = 2166136261;
    h = fnv_u32(h, kind_code(t.kind));
    h = fnv_u32(h, t.inner);
    h = fnv_u32(h, t.length as u32);
    h = fnv_u32(h, (t.length >> 32) as u32);
    h = fnv_u32(h, t.size as u32);
    h = fnv_u32(h, t.align as u32);
    h = fnv_u32(h, t.alias);
    h = fnv_u32(h, t.first);
    h = fnv_u32(h, t.count);
    let flags: u32 = (t.signed as u32)
        | ((t.plain as u32) << 1)
        | ((t.typedef as u32) << 2)
        | ((t.variadic as u32) << 3)
        | ((t.complete as u32) << 4)
        | ((t.word as u32) << 5)
        | ((t.intcap as u32) << 6)
        | ((t.volatile as u32) << 7)
        | ((t.atomic as u32) << 8)
        | ((t.callback as u32) << 9)
        | ((t.enumeration as u32) << 10)
        | ((t.has_lease as u32) << 11)
        | ((t.forward as u32) << 12)
        | ((t.emitted as u32) << 13)
        | ((t.owner as u32) << 16)
        | ((t.spelling as u32) << 24);
    h = fnv_u32(h, flags);
    if !t.name.get().is_empty() {
        h = fnv_bytes(h, t.name.get());
    }
    (h as usize) & (INTERN_BUCKETS - 1)
}

fn hash_fn(result: u32, params: &[u32], variadic: bool) -> usize {
    let mut h: u32 = 2166136261;
    h = fnv_u32(h, result);
    h = fnv_u32(h, (params.len() as u32) | ((variadic as u32) << 31));
    let mut k = 0;
    while k < params.len() {
        h = fnv_u32(h, params[k]);
        k += 1;
    }
    (h as usize) & (FN_BUCKETS - 1)
}

fn hash_tag(kind: Kind, name: &Name) -> usize {
    let mut h: u32 = 2166136261;
    h = fnv_u32(h, kind_code(kind));
    h = fnv_bytes(h, name.get());
    (h as usize) & (TAG_BUCKETS - 1)
}

pub struct Types {
    pub target: Target,
    entries: [Type; TYPES],
    count: usize,
    params: [u32; PARAMS],
    param_count: usize,
    renames: [(Name, Name); RENAMES],
    rename_count: usize,
    record_names: [(Name, u32); RENAMES],
    record_name_written: [bool; RENAMES],
    record_name_count: usize,
    intern_heads: [u32; INTERN_BUCKETS],
    intern_next: [u32; TYPES],
    fn_heads: [u32; FN_BUCKETS],
    fn_next: [u32; TYPES],
    tag_heads: [u32; TAG_BUCKETS],
    tag_next: [u32; TYPES],
}

fn full() -> Fault {
    Fault::new(b"R010", b"more than 32768 distinct C types in one file")
}

impl Types {
    pub fn blank(target: Target) -> Types {
        Types {
            target,
            entries: [Type::new(Kind::Void); TYPES],
            count: 0,
            params: [0; PARAMS],
            param_count: 0,
            renames: [(Name::new(), Name::new()); RENAMES],
            rename_count: 0,
            record_names: [(Name::new(), 0); RENAMES],
            record_name_written: [false; RENAMES],
            record_name_count: 0,
            intern_heads: [NO_TYPE; INTERN_BUCKETS],
            intern_next: [NO_TYPE; TYPES],
            fn_heads: [NO_TYPE; FN_BUCKETS],
            fn_next: [NO_TYPE; TYPES],
            tag_heads: [NO_TYPE; TAG_BUCKETS],
            tag_next: [NO_TYPE; TYPES],
        }
    }

    pub fn init(&mut self, target: Target) {
        self.target = target;
        self.entries[0] = Type::new(Kind::Void);
        let mut b = Type::new(Kind::Bool);
        b.size = 1;
        self.entries[1] = b;
        let sizes = [1u64, 2, 4, 8, 16];
        let mut i = 0;
        while i < sizes.len() {
            let mut s = Type::new(Kind::Int);
            s.size = sizes[i];
            s.align = sizes[i];
            s.signed = true;
            self.entries[2 + 2 * i] = s;
            s.signed = false;
            self.entries[3 + 2 * i] = s;
            i += 1;
        }
        let mut f = Type::new(Kind::Float);
        f.size = 4;
        f.align = 4;
        self.entries[12] = f;
        f.size = 8;
        f.align = 8;
        self.entries[13] = f;
        let mut w = Type::new(Kind::Int);
        w.size = target.long;
        w.align = target.long;
        w.word = true;
        self.entries[14] = w;
        w.signed = true;
        self.entries[15] = w;
        let mut l = Type::new(Kind::Label);
        l.size = target.pointer;
        l.align = target.pointer;
        self.entries[16] = l;
        let a = self.aliases();
        let mut k = 0;
        while k < a.len() {
            let mut e = self.entries[a[k].1 as usize];
            e.spelling = a[k].0;
            self.entries[17 + k] = e;
            k += 1;
        }
        let a = self.characters();
        k = 0;
        while k < a.len() {
            let mut e = self.entries[a[k].1 as usize];
            e.spelling = a[k].0;
            self.entries[a[k].3 as usize] = e;
            k += 1;
        }
        let mut c = Type::new(Kind::Int);
        c.size = target.pointer;
        c.align = target.pointer;
        c.intcap = true;
        c.signed = true;
        self.entries[INTCAP as usize] = c;
        c.signed = false;
        self.entries[UINTCAP as usize] = c;
        let f128_align = if 16 > 2 * target.long {
            2 * target.long
        } else {
            16
        };
        let mut f128 = Type::new(Kind::Float);
        f128.size = 16;
        f128.align = f128_align;
        self.entries[F128 as usize] = f128;
        let mut cf = Type::new(Kind::Complex);
        cf.inner = F32;
        cf.size = 8;
        cf.align = 4;
        self.entries[CF32 as usize] = cf;
        cf.inner = F64;
        cf.size = 16;
        cf.align = 8;
        self.entries[CF64 as usize] = cf;
        cf.inner = F128;
        cf.size = 32;
        cf.align = f128_align;
        self.entries[CF128 as usize] = cf;
        let mut va = Type::new(Kind::VaList);
        va.size = target.pointer;
        va.align = target.pointer;
        self.entries[VA_LIST as usize] = va;
        self.count = 31;
        let mut h = 0;
        while h < INTERN_BUCKETS {
            self.intern_heads[h] = NO_TYPE;
            h += 1;
        }
        h = 0;
        while h < FN_BUCKETS {
            self.fn_heads[h] = NO_TYPE;
            h += 1;
        }
        h = 0;
        while h < TAG_BUCKETS {
            self.tag_heads[h] = NO_TYPE;
            h += 1;
        }
        let mut idx = 0;
        while idx < self.count {
            let b = hash_type(&self.entries[idx]);
            self.intern_next[idx] = self.intern_heads[b];
            self.intern_heads[b] = idx as u32;
            idx += 1;
        }
    }

    pub fn new(target: Target) -> Types {
        let mut t = Types::blank(target);
        t.init(target);
        t
    }

    pub fn get(&self, t: u32) -> Type {
        self.entries[t as usize]
    }

    pub fn integer(size: u64, signed: bool) -> u32 {
        let base = match size {
            1 => I8,
            2 => I16,
            4 => I32,
            8 => I64,
            _ => I128,
        };
        if signed { base } else { base + 1 }
    }

    pub fn int(&self) -> u32 {
        I32
    }

    pub fn long(&self, signed: bool) -> u32 {
        Types::integer(self.target.long, signed)
    }

    pub fn member_ptr(&mut self, field_ty: u32) -> Result<u32, Fault> {
        let mut e = self.get(self.long(true));
        e.inner = field_ty;
        self.intern(&e)
    }

    pub fn size_t(&self) -> u32 {
        self.long(false)
    }

    pub fn ptrdiff_t(&self) -> u32 {
        self.long(true)
    }

    pub fn char(&self) -> u32 {
        19
    }

    pub fn aliases(&self) -> [(u8, u32, &'static [u8], u32); 3] {
        let c = if self.target.char_signed { I8 } else { U8 };
        if self.target.long == 4 {
            [
                (b'l', I32, b"long", 17),
                (b'm', U32, b"unsigned-long", 18),
                (b'c', c, b"char", 19),
            ]
        } else {
            [
                (b'x', I64, b"long-long", 17),
                (b'y', U64, b"unsigned-long-long", 18),
                (b'c', c, b"char", 19),
            ]
        }
    }

    pub fn characters(&self) -> [(u8, u32, &'static [u8], u32); 4] {
        let w = if self.target.short_wchar { U16 } else { I32 };
        [
            (b'w', w, b"wchar_t", 20),
            (b'8', U8, b"char8_t", 21),
            (b'6', U16, b"char16_t", 22),
            (b'3', U32, b"char32_t", 23),
        ]
    }

    pub fn alias(&mut self, name: &[u8], t: u32) -> Result<Option<u32>, Fault> {
        let mut e = self.get(t);
        let kind = match e.kind {
            Kind::Int => !e.word && e.spelling == 0 && !e.intcap,
            Kind::Float => true,
            Kind::Pointer => e.owner == 0,
            _ => false,
        };
        let primitive = match name {
            b"i8" | b"u8" | b"i16" | b"u16" | b"i32" | b"u32" | b"i64" | b"u64" | b"i128"
            | b"u128" | b"isize" | b"usize" | b"f32" | b"f64" | b"f128" | b"bool" | b"unit"
            | b"label" => true,
            _ => false,
        };
        if !kind || primitive || e.alias != 0 || e.volatile || e.atomic {
            return Ok(None);
        }
        e.name = match Name::from(name) {
            Some(n) => n,
            None => return Ok(None),
        };
        e.alias = t + 1;
        Ok(Some(self.intern(&e)?))
    }

    pub fn enumeration(&mut self, name: &[u8], t: u32) -> Result<Option<u32>, Fault> {
        let mut e = self.get(self.plain(t));
        e.name = match Name::from(name) {
            Some(n) => n,
            None => return Ok(None),
        };
        e.alias = self.plain(t) + 1;
        e.enumeration = true;
        Ok(Some(self.intern(&e)?))
    }

    pub fn is_enumeration(&self, t: u32) -> bool {
        self.get(t).enumeration
    }

    pub fn name_record(&mut self, name: &[u8], t: u32) -> Result<bool, Fault> {
        let k = self.get(t).kind;
        if k != Kind::Record && k != Kind::Union {
            return Ok(false);
        }
        let n = match Name::from(name) {
            Some(n) => n,
            None => return Ok(false),
        };
        if self.named_record(name) == Some(t) {
            return Ok(true);
        }
        if self.record_name_count == RENAMES {
            return Err(Fault::new(b"R010", b"too many typedef names of records"));
        }
        self.record_names[self.record_name_count] = (n, t);
        self.record_name_count += 1;
        Ok(true)
    }

    pub fn record_typedefs(&mut self, t: u32, out: &mut Text, written: bool) {
        let mut own = Text::new();
        self.spell(t, &mut own);
        let mut i = 0;
        while i < self.record_name_count {
            if self.record_names[i].1 == t && self.record_names[i].0.get() != own.get() {
                self.record_name_written[i] |= written;
                out.put(b"(deftype ");
                out.put(self.record_names[i].0.get());
                out.put(b" ");
                self.spell(t, out);
                out.put(b")\n");
            }
            i += 1;
        }
    }

    pub fn record_name_written(&mut self, name: &[u8]) {
        let mut i = 0;
        while i < self.record_name_count {
            if self.record_names[i].0.get() == name {
                self.record_name_written[i] = true;
            }
            i += 1;
        }
    }

    pub fn spelled_record(&self, name: &[u8]) -> Option<u32> {
        let mut i = 0;
        while i < self.record_name_count {
            if self.record_names[i].0.get() == name && self.record_name_written[i] {
                return Some(self.record_names[i].1);
            }
            i += 1;
        }
        None
    }

    pub fn named_record(&self, name: &[u8]) -> Option<u32> {
        let mut i = 0;
        while i < self.record_name_count {
            if self.record_names[i].0.get() == name {
                return Some(self.record_names[i].1);
            }
            i += 1;
        }
        None
    }

    pub fn plain(&self, t: u32) -> u32 {
        let e = self.get(t);
        if e.alias != 0 { e.alias - 1 } else { t }
    }

    pub fn intern(&mut self, t: &Type) -> Result<u32, Fault> {
        if t.kind == Kind::Record || t.kind == Kind::Union {
            let b = hash_tag(t.kind, &t.name);
            let mut idx = self.tag_heads[b];
            let mut best = NO_TYPE;
            while idx != NO_TYPE {
                if self.entries[idx as usize] == *t && idx < best {
                    best = idx;
                }
                idx = self.tag_next[idx as usize];
            }
            if best != NO_TYPE {
                return Ok(best);
            }
            if self.count == TYPES {
                return Err(full());
            }
            let pos = self.count;
            self.entries[pos] = *t;
            self.tag_next[pos] = self.tag_heads[b];
            self.tag_heads[b] = pos as u32;
            self.count += 1;
            return Ok(pos as u32);
        }
        let b = hash_type(t);
        let mut idx = self.intern_heads[b];
        while idx != NO_TYPE {
            if self.entries[idx as usize] == *t {
                return Ok(idx);
            }
            idx = self.intern_next[idx as usize];
        }
        if self.count == TYPES {
            return Err(full());
        }
        let pos = self.count;
        self.entries[pos] = *t;
        self.intern_next[pos] = self.intern_heads[b];
        self.intern_heads[b] = pos as u32;
        self.count += 1;
        Ok(pos as u32)
    }

    pub fn pointer(&mut self, to: u32) -> Result<u32, Fault> {
        let mut t = Type::new(Kind::Pointer);
        t.inner = to;
        t.size = self.target.pointer;
        t.align = self.target.pointer;
        self.intern(&t)
    }

    pub fn array(&mut self, of: u32, length: u64) -> Result<u32, Fault> {
        let e = self.get(of);
        let mut t = Type::new(Kind::Array);
        t.inner = of;
        t.length = length;
        t.size = if length == NO_LENGTH {
            0
        } else {
            e.size.saturating_mul(length)
        };
        t.align = e.align;
        t.complete = length != NO_LENGTH && e.complete;
        self.intern(&t)
    }

    pub fn complex(&mut self, of: u32) -> Result<u32, Fault> {
        let of = self.plain(of);
        if of == F32 {
            return Ok(CF32);
        }
        if of == F64 {
            return Ok(CF64);
        }
        if of == F128 {
            return Ok(CF128);
        }
        let e = self.get(of);
        let mut t = Type::new(Kind::Complex);
        t.inner = of;
        t.size = e.size.saturating_mul(2);
        t.align = e.align;
        self.intern(&t)
    }

    pub fn imaginary(&mut self, of: u32) -> Result<u32, Fault> {
        let of = self.plain(of);
        let e = self.get(of);
        let mut t = Type::new(Kind::Imaginary);
        t.inner = of;
        t.size = e.size;
        t.align = e.align;
        self.intern(&t)
    }

    pub fn vla(&mut self, of: u32, len: &[u8]) -> Result<u32, Fault> {
        let mut t = Type::new(Kind::Vla);
        t.inner = of;
        t.size = self.target.pointer.saturating_mul(2);
        t.align = self.target.pointer;
        t.name = match Name::from(len) {
            Some(n) => n,
            None => Name::new(),
        };
        t.complete = true;
        self.intern(&t)
    }

    pub fn fam(&mut self, of: u32) -> Result<u32, Fault> {
        let e = self.get(of);
        let mut t = Type::new(Kind::Fam);
        t.inner = of;
        t.size = 0;
        t.align = e.align;
        t.complete = true;
        self.intern(&t)
    }

    pub fn function(&mut self, result: u32, params: &[u32], variadic: bool) -> Result<u32, Fault> {
        let fb = hash_fn(result, params, variadic);
        let mut idx = self.fn_heads[fb];
        while idx != NO_TYPE {
            let e = self.entries[idx as usize];
            if e.kind == Kind::Function
                && e.inner == result
                && e.variadic == variadic
                && e.count as usize == params.len()
                && self.same_params(e.first as usize, params)
            {
                return Ok(idx);
            }
            idx = self.fn_next[idx as usize];
        }
        if self.param_count + params.len() > PARAMS {
            return Err(full());
        }
        let first = self.param_count;
        let mut k = 0;
        while k < params.len() {
            self.params[first + k] = params[k];
            k += 1;
        }
        self.param_count += params.len();
        let mut t = Type::new(Kind::Function);
        t.inner = result;
        t.first = first as u32;
        t.count = params.len() as u32;
        t.variadic = variadic;
        if self.count == TYPES {
            return Err(full());
        }
        let pos = self.count;
        self.entries[pos] = t;
        self.fn_next[pos] = self.fn_heads[fb];
        self.fn_heads[fb] = pos as u32;
        let ib = hash_type(&t);
        self.intern_next[pos] = self.intern_heads[ib];
        self.intern_heads[ib] = pos as u32;
        self.count += 1;
        Ok(pos as u32)
    }

    pub fn with_result(&mut self, f: u32, result: u32) -> Result<u32, Fault> {
        let e = self.get(f);
        let mut list = [0u32; 64];
        let n = if (e.count as usize) < 64 {
            e.count as usize
        } else {
            64
        };
        let mut i = 0;
        while i < n {
            list[i] = self.params[e.first as usize + i];
            i += 1;
        }
        self.function(result, &list[..n], e.variadic)
    }

    fn same_params(&self, first: usize, params: &[u32]) -> bool {
        let mut k = 0;
        while k < params.len() {
            if self.params[first + k] != params[k] {
                return false;
            }
            k += 1;
        }
        true
    }

    pub fn param(&self, f: u32, i: u32) -> u32 {
        let e = self.get(f);
        self.params[(e.first + i) as usize]
    }

    pub fn find_tagged(&self, kind: Kind, name: &Name) -> Option<u32> {
        let b = hash_tag(kind, name);
        let mut idx = self.tag_heads[b];
        let mut best = NO_TYPE;
        while idx != NO_TYPE {
            let e = &self.entries[idx as usize];
            if e.kind == kind && e.name == *name && idx < best {
                best = idx;
            }
            idx = self.tag_next[idx as usize];
        }
        if best != NO_TYPE { Some(best) } else { None }
    }

    pub fn tagged(&mut self, kind: Kind, name: &Name) -> Result<u32, Fault> {
        if let Some(found) = self.find_tagged(kind, name) {
            return Ok(found);
        }
        let mut t = Type::new(kind);
        t.name = *name;
        t.complete = false;
        if self.count == TYPES {
            return Err(full());
        }
        let pos = self.count;
        let b = hash_tag(kind, name);
        self.entries[pos] = t;
        self.tag_next[pos] = self.tag_heads[b];
        self.tag_heads[b] = pos as u32;
        self.count += 1;
        Ok(pos as u32)
    }

    pub fn count(&self) -> u32 {
        self.count as u32
    }

    pub fn mark_forward(&mut self, t: u32) {
        let one = self.get(t);
        if (one.kind != Kind::Record && one.kind != Kind::Union) || one.complete {
            return;
        }
        let b = hash_tag(one.kind, &one.name);
        let mut idx = self.tag_heads[b];
        while idx != NO_TYPE {
            let e = &mut self.entries[idx as usize];
            if e.kind == one.kind && e.name == one.name {
                e.forward = true;
            }
            idx = self.tag_next[idx as usize];
        }
    }

    pub fn mark_emitted(&mut self, t: u32) {
        let one = self.get(t);
        if one.kind != Kind::Record && one.kind != Kind::Union {
            return;
        }
        let b = hash_tag(one.kind, &one.name);
        let mut idx = self.tag_heads[b];
        while idx != NO_TYPE {
            let e = &mut self.entries[idx as usize];
            if e.kind == one.kind && e.name == one.name {
                e.emitted = true;
            }
            idx = self.tag_next[idx as usize];
        }
    }

    pub fn type_emitted(&self, mut t: u32) -> bool {
        let mut guard = 0;
        while guard < 32 {
            t = self.plain(t);
            let e = self.get(t);
            if e.kind == Kind::Array || e.kind == Kind::Fam || e.kind == Kind::Vla {
                t = e.inner;
                guard += 1;
                continue;
            }
            if e.kind == Kind::Record || e.kind == Kind::Union {
                return e.emitted;
            }
            return true;
        }
        true
    }

    pub fn set_plain(&mut self, t: u32, typedef: bool) {
        let one = self.get(t);
        if one.kind == Kind::Record || one.kind == Kind::Union {
            let b = hash_tag(one.kind, &one.name);
            let mut idx = self.tag_heads[b];
            while idx != NO_TYPE {
                let e = &mut self.entries[idx as usize];
                if e.kind == one.kind && e.name == one.name {
                    e.plain = true;
                    e.typedef = typedef;
                }
                idx = self.tag_next[idx as usize];
            }
            return;
        }
        let mut i = 0;
        while i < self.count {
            let e = &mut self.entries[i];
            if e.kind == one.kind && e.name == one.name {
                e.plain = true;
                e.typedef = typedef;
            }
            i += 1;
        }
    }

    pub fn declared_before(&self, t: u32) -> bool {
        let one = self.get(t);
        if one.kind == Kind::Record || one.kind == Kind::Union {
            let b = hash_tag(one.kind, &one.name);
            let mut idx = self.tag_heads[b];
            while idx != NO_TYPE {
                if idx < t {
                    let e = &self.entries[idx as usize];
                    if e.kind == one.kind && e.name == one.name {
                        return true;
                    }
                }
                idx = self.tag_next[idx as usize];
            }
            return false;
        }
        let mut i = 0;
        while i < t as usize && i < self.count {
            let e = &self.entries[i];
            if e.kind == one.kind && e.name == one.name {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn record_name(&self, t: u32, out: &mut Text) {
        let e = self.get(t);
        match c_tag(e.name.get()) {
            Some((_, tag)) if e.plain => out.put(self.tag_of(tag)),
            _ => out.put(e.name.get()),
        }
    }

    pub fn tag_of<'a>(&'a self, tag: &'a [u8]) -> &'a [u8] {
        let mut i = 0;
        while i < self.rename_count {
            if self.renames[i].0.get() == tag {
                return self.renames[i].1.get();
            }
            i += 1;
        }
        tag
    }

    fn tag_conflict_candidate(&self, kind: Kind, name: &Name, cand_tag: &[u8]) -> bool {
        let prefixes: [(Kind, &[u8]); 2] = [(Kind::Record, b"struct."), (Kind::Union, b"union.")];
        let mut p = 0;
        while p < prefixes.len() {
            let (pk, pref) = prefixes[p];
            let mut full = Text::new();
            full.put(pref);
            full.put(cand_tag);
            if let Some(cname) = Name::from(full.get()) {
                let b = hash_tag(pk, &cname);
                let mut idx = self.tag_heads[b];
                while idx != NO_TYPE {
                    let o = &self.entries[idx as usize];
                    if o.kind == pk && o.name == cname && (o.kind != kind || o.name != *name) {
                        return true;
                    }
                    idx = self.tag_next[idx as usize];
                }
            }
            p += 1;
        }
        false
    }

    pub fn has_tag_conflict(&self, kind: Kind, name: &Name, tag: &[u8]) -> bool {
        if self.tag_conflict_candidate(kind, name, tag) {
            return true;
        }
        let mut i = 0;
        while i < self.rename_count {
            if self.renames[i].1.get() == tag
                && self.tag_conflict_candidate(kind, name, self.renames[i].0.get())
            {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn name_unnamed(&mut self, t: u32, name: &[u8]) {
        let e = self.get(t);
        if e.kind != Kind::Record && e.kind != Kind::Union {
            return;
        }
        let tag = match c_tag(e.name.get()) {
            Some((_, tag)) if tag.starts_with(b"anonymous-") => tag,
            _ => return,
        };
        if self.tag_of(tag) != tag || self.rename_count == RENAMES {
            return;
        }
        if let (Some(from), Some(to)) = (Name::from(tag), Name::from(name)) {
            self.renames[self.rename_count] = (from, to);
            self.rename_count += 1;
        }
    }

    pub fn complete(&mut self, t: u32, size: u64, align: u64) {
        let e = &mut self.entries[t as usize];
        e.size = size;
        e.align = align;
        e.complete = true;
    }

    pub fn set_has_lease(&mut self, t: u32, has_lease: bool) {
        self.entries[t as usize].has_lease = has_lease;
    }

    pub fn holds_lease(&self, t: u32) -> bool {
        let e = self.get(self.plain(t));
        if e.kind == Kind::Pointer
            && (e.owner == crate::typing::cpp::READ || e.owner == crate::typing::cpp::WRITE)
        {
            return true;
        }
        if e.kind == Kind::Array {
            return self.holds_lease(e.inner);
        }
        if e.kind == Kind::Record {
            return e.has_lease;
        }
        false
    }

    pub fn is_integer(&self, t: u32) -> bool {
        let k = self.get(t).kind;
        k == Kind::Int || k == Kind::Bool
    }

    pub fn is_arithmetic(&self, t: u32) -> bool {
        let k = self.get(t).kind;
        k == Kind::Int
            || k == Kind::Bool
            || k == Kind::Float
            || k == Kind::Complex
            || k == Kind::Imaginary
    }

    pub fn is_scalar(&self, t: u32) -> bool {
        self.is_arithmetic(t) || self.get(t).kind == Kind::Pointer
    }

    pub fn is_pointer(&self, t: u32) -> bool {
        self.get(t).kind == Kind::Pointer
    }

    pub fn is_volatile(&self, t: u32) -> bool {
        self.get(t).volatile
    }

    pub fn is_atomic(&self, t: u32) -> bool {
        self.get(t).atomic
    }

    pub fn atomic(&mut self, t: u32) -> Option<u32> {
        let mut e = self.get(t);
        if !self.is_volatile_leaf(t) || e.kind == Kind::Float {
            return None;
        }
        if e.atomic {
            return Some(t);
        }
        e.atomic = true;
        self.intern(&e).ok()
    }

    pub fn is_volatile_leaf(&self, t: u32) -> bool {
        let e = self.get(t);
        let scalar = match e.kind {
            Kind::Int | Kind::Bool | Kind::Float | Kind::Pointer => true,
            _ => false,
        };
        scalar && e.size >= 1 && e.size <= 8 && e.owner == 0
    }

    pub fn volatile(&mut self, t: u32) -> Result<u32, Fault> {
        let mut e = self.get(t);
        if e.volatile {
            return Ok(t);
        }
        e.volatile = true;
        self.intern(&e)
    }

    pub fn callback(&mut self, t: u32) -> Result<u32, Fault> {
        let e = self.get(t);
        if e.kind == Kind::Pointer {
            let f = self.callback(e.inner)?;
            let mut p = self.pointer(f)?;
            if e.volatile {
                p = self.volatile(p)?;
            }
            return Ok(p);
        }
        if e.kind != Kind::Function || e.callback {
            return Ok(t);
        }
        let mut c = e;
        c.callback = true;
        self.intern(&c)
    }

    pub fn unqualified(&mut self, t: u32) -> Result<u32, Fault> {
        let mut e = self.get(t);
        if !e.volatile && !e.atomic {
            return Ok(t);
        }
        e.volatile = false;
        e.atomic = false;
        self.intern(&e)
    }

    pub fn spell(&self, t: u32, out: &mut Text) {
        let e = self.get(t);
        if e.volatile && self.is_volatile_leaf(t) {
            out.put(b"(volatile ");
            self.spell_plain(t, out);
            out.put(b")");
            return;
        }
        if e.atomic {
            out.put(b"(atom ");
            self.spell_plain(t, out);
            out.put(b")");
            return;
        }
        self.spell_plain(t, out);
    }

    fn spell_plain(&self, t: u32, out: &mut Text) {
        let e = self.get(t);
        if e.alias != 0 {
            out.put(e.name.get());
            return;
        }
        match e.kind {
            Kind::Void => out.put(b"unit"),
            Kind::Bool => out.put(b"bool"),
            Kind::Label => out.put(b"label"),
            Kind::Int if e.word => out.put(if e.signed { b"isize" } else { b"usize" }),
            Kind::Int if e.intcap => out.put(if e.signed { b"intcap" } else { b"uintcap" }),
            Kind::Int if e.spelling != 0 => {
                let c = self.characters();
                let mut k = 0;
                while k < c.len() && c[k].0 != e.spelling {
                    k += 1;
                }
                if k < c.len() {
                    out.put(c[k].2);
                    return;
                }
                let a = self.aliases();
                k = 0;
                while k + 1 < a.len() && a[k].0 != e.spelling {
                    k += 1;
                }
                out.put(a[k].2);
            }
            Kind::Int => {
                out.put(if e.signed { b"i" } else { b"u" });
                out.number((e.size * 8) as i64);
            }
            Kind::Float => out.put(if e.size == 4 {
                b"f32"
            } else if e.size == 8 {
                b"f64"
            } else {
                b"f128"
            }),
            Kind::Complex => {
                out.put(b"(complex ");
                self.spell(e.inner, out);
                out.put(b")");
            }
            Kind::Imaginary => {
                out.put(b"(imaginary ");
                self.spell(e.inner, out);
                out.put(b")");
            }
            Kind::Vla => {
                out.put(b"(vla ");
                self.spell(e.inner, out);
                out.put(b" ");
                if e.name.is_empty() {
                    out.put(b"_");
                } else {
                    out.put(e.name.get());
                }
                out.put(b")");
            }
            Kind::Fam => {
                out.put(b"(fam ");
                self.spell(e.inner, out);
                out.put(b")");
            }
            Kind::VaList => out.put(b"(va-list)"),
            Kind::Pointer if e.owner != 0 => self.spell_owner(&e, out),
            Kind::Pointer => {
                let to = self.get(e.inner);
                if to.kind == Kind::Function {
                    self.spell(e.inner, out);
                } else if to.kind == Kind::Void {
                    out.put(b"(ptr u8)");
                } else if to.kind == Kind::Array && to.length == NO_LENGTH {
                    out.put(b"(ptr ");
                    self.spell(to.inner, out);
                    out.put(b")");
                } else {
                    out.put(b"(ptr ");
                    self.spell(e.inner, out);
                    out.put(b")");
                }
            }
            Kind::Array => {
                out.put(b"(array ");
                self.spell(e.inner, out);
                if e.length != NO_LENGTH {
                    out.put(b" ");
                    out.number(e.length as i64);
                }
                out.put(b")");
            }
            Kind::Record | Kind::Union => self.record_name(t, out),
            Kind::Function => {
                out.put(if e.callback && e.variadic {
                    b"(fn {:callback true, :variadic true} [" as &[u8]
                } else if e.callback {
                    b"(fn {:callback true} ["
                } else if e.variadic {
                    b"(fn {:variadic true} ["
                } else {
                    b"(fn ["
                });
                let mut i = 0;
                while i < e.count {
                    if i > 0 {
                        out.put(b" ");
                    }
                    self.spell(self.params[(e.first + i) as usize], out);
                    i += 1;
                }
                out.put(b"] ");
                self.spell(e.inner, out);
                out.put(b")");
            }
        }
    }
}

pub fn c_tag(name: &[u8]) -> Option<(&'static [u8], &[u8])> {
    let keywords: [&'static [u8]; 3] = [b"struct", b"union", b"enum"];
    let mut k = 0;
    while k < keywords.len() {
        let w = keywords[k];
        if name.len() > w.len() + 1 && &name[..w.len()] == w && name[w.len()] == b'.' {
            return Some((w, &name[w.len() + 1..]));
        }
        k += 1;
    }
    None
}
