// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::store::Store;

use crate::codec::{NAME_WIDTH, SHORT_NAME_WIDTH, put_name, put_short, take_name, take_short};
use crate::error::{Error, window};
use crate::source::{canonical, child, get, head, integer, symbol};
use crate::text::{Name, ShortName, Text};
use cap_common::text::field::Field;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Pointer,
    Array,
    Integer,
    Uintcap,
    Record,
    Other,
}

impl Shape {
    fn number(self) -> u8 {
        match self {
            Shape::Pointer => 0,
            Shape::Array => 1,
            Shape::Integer => 2,
            Shape::Uintcap => 3,
            Shape::Record => 4,
            Shape::Other => 5,
        }
    }

    fn from_number(n: u8) -> Shape {
        match n {
            0 => Shape::Pointer,
            1 => Shape::Array,
            2 => Shape::Integer,
            3 => Shape::Uintcap,
            4 => Shape::Record,
            _ => Shape::Other,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TypeInfo {
    pub shape: Shape,
    pub signed: bool,
    pub size: u64,
    pub element: ShortName,
    pub element_size: u64,
    pub element_pointer: bool,
    pub length: u64,
    pub one: bool,
    pub is_slice: bool,
}

impl TypeInfo {
    pub fn other() -> TypeInfo {
        TypeInfo {
            shape: Shape::Other,
            signed: false,
            size: 0,
            element: ShortName::new(),
            element_size: 0,
            element_pointer: false,
            length: 0,
            one: false,
            is_slice: false,
        }
    }

    fn integer(size: u64, signed: bool) -> TypeInfo {
        let mut t = TypeInfo::other();
        t.shape = Shape::Integer;
        t.size = size;
        t.signed = signed;
        t
    }

    pub fn put(&self, b: &mut [u8], at: usize) {
        put_short(b, at, &self.element);
        let at = at + SHORT_NAME_WIDTH;
        b[at] = self.shape.number();
        b[at + 1] = self.signed as u8;
        b[at + 2] = self.element_pointer as u8 | (self.one as u8) << 1 | (self.is_slice as u8) << 2;
        Field::put64(b, at + 3, self.size);
        Field::put64(b, at + 11, self.element_size);
        Field::put64(b, at + 19, self.length);
    }

    pub fn take(b: &[u8], at: usize) -> TypeInfo {
        let element = take_short(b, at);
        let at = at + SHORT_NAME_WIDTH;
        TypeInfo {
            shape: Shape::from_number(b[at]),
            signed: b[at + 1] != 0,
            element_pointer: b[at + 2] & 1 != 0,
            one: b[at + 2] & 2 != 0,
            is_slice: b[at + 2] & 4 != 0,
            size: Field::get64(b, at + 3),
            element_size: Field::get64(b, at + 11),
            length: Field::get64(b, at + 19),
            element,
        }
    }

    pub fn is_pointer(&self) -> bool {
        self.shape == Shape::Pointer
    }

    pub fn is_integer(&self) -> bool {
        self.shape == Shape::Integer || self.shape == Shape::Uintcap
    }
}

const WIDTH: usize = NAME_WIDTH + TYPE_WIDTH;
const BUCKETS: usize = 1024;
const NO_LINK: u32 = u32::MAX;
const ENTRY_WIDTH: usize = WIDTH + 4;

fn hash_bytes(bytes: &[u8]) -> usize {
    let mut h: u32 = 2166136261;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u32;
        h = h.wrapping_mul(16777619);
        i += 1;
    }
    (h as usize) & (BUCKETS - 1)
}

pub const TYPE_WIDTH: usize = SHORT_NAME_WIDTH + 3 + 8 * 3;

pub struct Types {
    pub pointer_bytes: u64,
    pub address_bytes: u64,
    names: Store,
    heads: [u32; BUCKETS],
}

impl Types {
    pub fn new(system: &mut System, directory: &[u8], pointer_bytes: u64) -> Result<Types, Error> {
        let names = match Store::new(system, directory, ENTRY_WIDTH, 32) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        Ok(Types {
            pointer_bytes,
            address_bytes: pointer_bytes,
            names,
            heads: [NO_LINK; BUCKETS],
        })
    }

    pub fn clear(&mut self) {
        self.names.truncate(0);
        let mut i = 0;
        while i < BUCKETS {
            self.heads[i] = NO_LINK;
            i += 1;
        }
    }

    pub fn finish(&mut self, system: &mut System) {
        self.names.finish(system);
    }

    pub fn define(&mut self, system: &mut System, name: &Name, t: &TypeInfo) -> Result<(), Error> {
        let bucket = hash_bytes(name.get());
        let prev = self.heads[bucket];
        let mut b = [0u8; ENTRY_WIDTH];
        put_name(&mut b, 0, name);
        t.put(&mut b, NAME_WIDTH);
        cap_common::text::field::Field::put32(&mut b, WIDTH, prev);
        match self.names.add(system, &b) {
            Ok(idx) => {
                self.heads[bucket] = idx as u32;
                Ok(())
            }
            Err(e) => Err(window(e)),
        }
    }

    fn named(&mut self, system: &mut System, name: &Name) -> Result<Option<TypeInfo>, Error> {
        let mut cur = self.heads[hash_bytes(name.get())];
        let mut b = [0u8; ENTRY_WIDTH];
        while cur != NO_LINK {
            if let Err(e) = self.names.get(system, cur as u64, &mut b) {
                return Err(window(e));
            }
            if take_name(&b, 0) == *name {
                return Ok(Some(TypeInfo::take(&b, NAME_WIDTH)));
            }
            cur = cap_common::text::field::Field::get32(&b, WIDTH);
        }
        Ok(None)
    }

    fn primitive(&self, name: &[u8]) -> Option<TypeInfo> {
        let p = self.pointer_bytes;
        let a = self.address_bytes;
        let (size, signed) = match name {
            b"bool" | b"u8" | b"char8" => (1, false),
            b"i8" => (1, true),
            b"u16" => (2, false),
            b"i16" => (2, true),
            b"u32" | b"char32" => (4, false),
            b"i32" => (4, true),
            b"u64" => (8, false),
            b"i64" => (8, true),
            b"u128" => (16, false),
            b"i128" => (16, true),
            b"usize" | b"ptraddr" => (a, false),
            b"isize" => (a, true),
            b"uintcap" | b"intcap" => {
                let mut t = TypeInfo::integer(p, name == b"intcap");
                t.shape = Shape::Uintcap;
                return Some(t);
            }
            b"f32" => {
                let mut t = TypeInfo::other();
                t.size = 4;
                return Some(t);
            }
            b"f64" => {
                let mut t = TypeInfo::other();
                t.size = 8;
                return Some(t);
            }
            _ => return None,
        };
        Some(TypeInfo::integer(size, signed))
    }

    pub fn describe(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<TypeInfo, Error> {
        if index == NO_NODE {
            return Ok(TypeInfo::other());
        }
        if let Some(name) = symbol(system, nodes, index)? {
            if let Some(t) = self.primitive(name.get()) {
                return Ok(t);
            }
            if let Some(t) = self.named(system, &name)? {
                return Ok(t);
            }
            let mut t = TypeInfo::other();
            t.shape = Shape::Record;
            t.element = name.short_hashed();
            return Ok(t);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(TypeInfo::other()),
        };
        let first = child(system, nodes, index, 1)?;
        if h.is(b"const") || h.is(b"volatile") || h.is(b"cell") || h.is(b"atom") {
            return self.describe(system, nodes, first);
        }
        if h.is(b"ptr")
            || h.is(b"own")
            || h.is(b"cap")
            || h.is(b"lease")
            || h.is(b"slice")
            || h.is(b"slice-mut")
        {
            let pointee = if h.is(b"lease") {
                child(system, nodes, index, 2)?
            } else {
                first
            };
            let slice = h.is(b"slice") || h.is(b"slice-mut");
            let own_slice = h.is(b"own")
                && match head(system, nodes, pointee)? {
                    Some(ph) => ph.is(b"slice") || ph.is(b"slice-mut"),
                    None => false,
                };
            let mut t = TypeInfo::other();
            t.shape = Shape::Pointer;
            t.size = self.pointer_bytes;
            t.one = (h.is(b"lease") || h.is(b"own")) && !own_slice;
            t.is_slice = slice || own_slice;
            let elem_node = if own_slice {
                child(system, nodes, pointee, 1)?
            } else {
                pointee
            };
            self.element(system, nodes, elem_node, &mut t)?;
            return Ok(t);
        }
        if h.is(b"array") {
            let mut t = TypeInfo::other();
            t.shape = Shape::Array;
            self.element(system, nodes, first, &mut t)?;
            let n = child(system, nodes, index, 2)?;
            match integer(system, nodes, n)? {
                Some(k) if k >= 0 => t.length = k as u64,
                _ => t.shape = Shape::Other,
            }
            t.size = t.length * t.element_size;
            return Ok(t);
        }
        Ok(TypeInfo::other())
    }

    fn element(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        t: &mut TypeInfo,
    ) -> Result<(), Error> {
        let mut index = index;
        while let Some(h) = head(system, nodes, index)?
            && (h.is(b"const") || h.is(b"volatile"))
        {
            index = child(system, nodes, index, 1)?;
        }
        if index == NO_NODE {
            return Ok(());
        }
        let mut text = Text::new();
        canonical(system, nodes, index, &mut text)?;
        if let Some(n) = ShortName::from(text.get())
            && !text.full
        {
            t.element = n;
        }
        let n = get(system, nodes, index)?;
        let e = if n.kind == Kind::Symbol {
            self.describe(system, nodes, index)?
        } else {
            match head(system, nodes, index)? {
                Some(h) if h.is(b"ptr") || h.is(b"own") || h.is(b"cap") || h.is(b"lease") => {
                    let mut p = TypeInfo::other();
                    p.shape = Shape::Pointer;
                    p.size = self.pointer_bytes;
                    p
                }
                _ => TypeInfo::other(),
            }
        };
        t.element_size = e.size;
        t.element_pointer = e.shape == Shape::Pointer;
        if e.shape == Shape::Record {
            t.element = e.element;
        }
        Ok(())
    }
}
