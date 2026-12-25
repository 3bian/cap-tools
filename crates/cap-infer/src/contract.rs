// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::codec::{
    NAME_WIDTH, SHORT_NAME_WIDTH, put_i64, put_name, put_short, take_i64, take_name, take_short,
};
use crate::error::Error;
use crate::length::NONE;
use crate::place::{INSERT_WIDTH, Insert};
use crate::source::{child, get, head, integer, is_map, is_vector, lookup, next, source, symbol};
use crate::text::{Name, ShortName, Text};
use crate::types::Types;
use crate::verdict::Verdict;
use cap_common::text::field::Field;

pub const PARAMS: usize = 8;
pub const SHAPE: usize = 448;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub present: bool,
    pub bytes: bool,
    pub param: u8,
    pub constant: i64,
}

impl Size {
    pub fn none() -> Size {
        Size {
            present: false,
            bytes: false,
            param: NONE,
            constant: 0,
        }
    }

    fn put(&self, b: &mut [u8], at: usize) {
        b[at] = self.present as u8;
        b[at + 1] = self.bytes as u8;
        b[at + 2] = self.param;
        put_i64(b, at + 3, self.constant);
    }

    fn take(b: &[u8], at: usize) -> Size {
        Size {
            present: b[at] != 0,
            bytes: b[at + 1] != 0,
            param: b[at + 2],
            constant: take_i64(b, at + 3),
        }
    }
}

const SIZE_WIDTH: usize = 11;

pub const RETURNS_UNSAID: u8 = 0;
pub const RETURNS_OWNED: u8 = 1;
pub const RETURNS_STATIC: u8 = 2;
pub const RETURNS_PARAM: u8 = 3;
pub const RETURNS_FIELD: u8 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Contract {
    pub name: Name,
    pub params: [Name; PARAMS],
    pub count: usize,
    pub pointers: u32,
    pub result_pointer: bool,
    pub result_one: bool,
    pub has_contract: bool,
    pub defined: bool,
    pub explicit: bool,
    pub retains_said: bool,
    pub retains: u32,
    pub frees: u32,
    pub zero_terminated: u32,
    pub nullable: u32,
    pub reads: [Size; PARAMS],
    pub writes: [Size; PARAMS],
    pub fills: u8,
    pub returns: u8,
    pub returns_param: u8,
    pub returns_owner: Name,
    pub returns_field: Name,
    pub verdict: Verdict,
    pub result_size: Size,
    pub allocates: bool,
    pub noreturn: bool,
    pub acquires: ShortName,
    pub releases: ShortName,
    pub destructor: ShortName,
    pub map: Insert,
    pub shape: [u8; SHAPE],
    pub shape_length: usize,
}

pub const WIDTH: usize = NAME_WIDTH * (PARAMS + 3)
    + 1
    + 4 * 6
    + 6
    + SIZE_WIDTH * (2 * PARAMS + 1)
    + INSERT_WIDTH
    + 3
    + SHORT_NAME_WIDTH * 3
    + SHAPE;

impl Contract {
    pub fn new(name: Name) -> Contract {
        Contract {
            name,
            params: [Name::new(); PARAMS],
            count: 0,
            pointers: 0,
            result_pointer: false,
            result_one: false,
            has_contract: false,
            defined: false,
            explicit: false,
            retains_said: false,
            retains: 0,
            frees: 0,
            zero_terminated: 0,
            nullable: 0,
            reads: [Size::none(); PARAMS],
            writes: [Size::none(); PARAMS],
            fills: 0,
            returns: RETURNS_UNSAID,
            returns_param: NONE,
            returns_owner: Name::new(),
            returns_field: Name::new(),
            verdict: Verdict::Proven,
            result_size: Size::none(),
            allocates: false,
            noreturn: false,
            acquires: ShortName::new(),
            releases: ShortName::new(),
            destructor: ShortName::new(),
            map: Insert::nowhere(),
            shape: [0; SHAPE],
            shape_length: 0,
        }
    }

    pub fn param(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.params[i].is(name) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn clear_keys(&mut self) {
        self.has_contract = false;
        self.retains_said = false;
        self.retains = 0;
        self.frees = 0;
        self.zero_terminated = 0;
        self.nullable = 0;
        self.reads = [Size::none(); PARAMS];
        self.writes = [Size::none(); PARAMS];
        self.fills = 0;
        self.returns = RETURNS_UNSAID;
        self.returns_param = NONE;
        self.returns_owner = Name::new();
        self.returns_field = Name::new();
        self.verdict = Verdict::Proven;
        self.result_size = Size::none();
        self.allocates = false;
        self.acquires = ShortName::new();
        self.releases = ShortName::new();
        self.destructor = ShortName::new();
    }

    pub fn parse(
        system: &mut System,
        nodes: &mut Nodes,
        types: &mut Types,
        form: u32,
    ) -> Result<Option<Contract>, Error> {
        let name_node = child(system, nodes, form, 1)?;
        let name = match symbol(system, nodes, name_node)? {
            Some(n) => n,
            None => return Ok(None),
        };
        let mut c = Contract::new(name);
        let mut at = next(system, nodes, name_node)?;
        let mut map = NO_NODE;
        if is_map(system, nodes, at)? {
            map = at;
            at = next(system, nodes, at)?;
        }
        c.map = Insert::at(system, nodes, map, name_node)?;
        if !is_vector(system, nodes, at)? {
            return Ok(None);
        }
        let params = at;
        let result = next(system, nodes, params)?;
        let mut p = get(system, nodes, params)?.first;
        while p != NO_NODE {
            let t = next(system, nodes, p)?;
            if c.count < PARAMS
                && let Some(n) = symbol(system, nodes, p)?
            {
                c.params[c.count] = n;
                if types.describe(system, nodes, t)?.is_pointer() {
                    c.pointers |= 1 << c.count;
                }
            }
            c.count += 1;
            let mut after = next(system, nodes, t)?;
            if is_map(system, nodes, after)? {
                after = next(system, nodes, after)?;
            }
            p = after;
        }
        if c.count > PARAMS {
            c.count = PARAMS;
        }
        if result != NO_NODE {
            let t = types.describe(system, nodes, result)?;
            c.result_pointer = t.is_pointer();
            c.result_one = t.one;
        }
        let mut shape = Text::new();
        source(system, nodes, params, &mut shape)?;
        shape.put(b" ");
        if result != NO_NODE {
            source(system, nodes, result, &mut shape)?;
        } else {
            shape.put(b"unit");
        }
        if shape.length <= SHAPE {
            c.shape[..shape.length].copy_from_slice(shape.get());
            c.shape_length = shape.length;
        }
        if map != NO_NODE {
            c.keys_from(system, nodes, map)?;
        }
        Ok(Some(c))
    }

    pub fn keys_from(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
    ) -> Result<(), Error> {
        let v = lookup(system, nodes, map, b":noreturn")?;
        if v != NO_NODE && crate::module::is_true(system, nodes, v)? {
            self.noreturn = true;
        }
        let v = lookup(system, nodes, map, b":retains")?;
        if v != NO_NODE {
            self.has_contract = true;
            self.retains_said = true;
            self.retains = self.names(system, nodes, v)?;
        }
        let v = lookup(system, nodes, map, b":frees")?;
        if v != NO_NODE {
            self.has_contract = true;
            self.frees = self.names(system, nodes, v)?;
        }
        let v = lookup(system, nodes, map, b":zero-terminated")?;
        if v != NO_NODE {
            self.has_contract = true;
            self.zero_terminated = self.names(system, nodes, v)?;
        }
        let v = lookup(system, nodes, map, b":nullable")?;
        if v != NO_NODE {
            self.has_contract = true;
            self.nullable = self.names(system, nodes, v)?;
        }
        let v = lookup(system, nodes, map, b":reads")?;
        if v != NO_NODE {
            self.has_contract = true;
            let mut sizes = self.reads;
            self.sizes(system, nodes, v, &mut sizes)?;
            self.reads = sizes;
        }
        let v = lookup(system, nodes, map, b":writes")?;
        if v != NO_NODE {
            self.has_contract = true;
            let mut sizes = self.writes;
            self.sizes(system, nodes, v, &mut sizes)?;
            self.writes = sizes;
            let mut i = 0;
            while i < PARAMS {
                if sizes[i].present {
                    self.fills |= 1 << i;
                }
                i += 1;
            }
        }
        let v = lookup(system, nodes, map, b":returns")?;
        if v != NO_NODE {
            self.has_contract = true;
            if let Some(s) = symbol(system, nodes, v)? {
                if s.is(b":owned") {
                    self.returns = RETURNS_OWNED;
                } else if s.is(b":static") {
                    self.returns = RETURNS_STATIC;
                } else if let Some(i) = self.param(s.get()) {
                    self.returns = RETURNS_PARAM;
                    self.returns_param = i as u8;
                }
            } else if let Some(h) = head(system, nodes, v)?
                && h.is(b"field")
            {
                let r = child(system, nodes, v, 1)?;
                let f = next(system, nodes, r)?;
                if let (Some(r), Some(f)) = (symbol(system, nodes, r)?, symbol(system, nodes, f)?) {
                    self.returns = RETURNS_FIELD;
                    self.returns_owner = r;
                    self.returns_field = f;
                }
            }
        }
        let v = lookup(system, nodes, map, b":verdict")?;
        if v != NO_NODE
            && let Some(s) = symbol(system, nodes, v)?
        {
            self.verdict = if s.is(b":capability") {
                Verdict::Capability
            } else if s.is(b":soft-capability") {
                Verdict::SoftCapability
            } else if s.is(b":unproven") {
                Verdict::Unproven
            } else {
                Verdict::Proven
            };
        }
        let v = lookup(system, nodes, map, b":result-size")?;
        if v != NO_NODE {
            self.has_contract = true;
            self.result_size = self.size(system, nodes, v)?;
        }
        let v = lookup(system, nodes, map, b":allocates")?;
        if v != NO_NODE {
            self.has_contract = true;
            self.allocates = crate::module::is_true(system, nodes, v)?;
            if self.allocates {
                if self.returns == RETURNS_UNSAID {
                    self.returns = RETURNS_OWNED;
                }
                if self.acquires.is_empty()
                    && let Some(h) = ShortName::from(b":heap")
                {
                    self.acquires = h;
                }
            }
        }
        let v = lookup(system, nodes, map, b":acquires")?;
        if v != NO_NODE
            && let Some(s) = symbol(system, nodes, v)?
        {
            self.has_contract = true;
            self.acquires = s.short_or_empty();
            if self.returns == RETURNS_UNSAID {
                self.returns = RETURNS_OWNED;
            }
        }
        let v = lookup(system, nodes, map, b":releases")?;
        if v != NO_NODE {
            self.has_contract = true;
            if let Some(s) = symbol(system, nodes, v)? {
                self.releases = s.short_or_empty();
                if self.frees == 0 {
                    let mut pi = 0;
                    while pi < self.count {
                        if self.pointers & (1 << pi) != 0 {
                            self.frees |= 1 << pi;
                            break;
                        }
                        pi += 1;
                    }
                }
            } else if is_vector(system, nodes, v)? {
                let first = get(system, nodes, v)?.first;
                let second = next(system, nodes, first)?;
                if let Some(p) = symbol(system, nodes, first)?
                    && let Some(pi) = self.param(p.get())
                {
                    self.frees |= 1 << pi;
                }
                if let Some(res) = symbol(system, nodes, second)? {
                    self.releases = res.short_or_empty();
                }
            }
        }
        let v = lookup(system, nodes, map, b":destructor")?;
        if v != NO_NODE
            && let Some(s) = symbol(system, nodes, v)?
        {
            self.has_contract = true;
            self.destructor = s.short_or_empty();
        }
        Ok(())
    }

    fn names(&self, system: &mut System, nodes: &mut Nodes, v: u32) -> Result<u32, Error> {
        if let Some(n) = symbol(system, nodes, v)?
            && n.is(b":none")
        {
            return Ok(0);
        }
        if !is_vector(system, nodes, v)? {
            return Err(Error::Shape(
                b"a contract names parameters as :none or [p ...]",
            ));
        }
        let mut mask = 0;
        let mut at = get(system, nodes, v)?.first;
        while at != NO_NODE {
            let i = match symbol(system, nodes, at)? {
                Some(n) => self.param(n.get()),
                None => None,
            };
            match i {
                Some(i) => mask |= 1 << i,
                None => {
                    return Err(Error::Shape(
                        b"a contract names a parameter the function does not have",
                    ));
                }
            }
            at = next(system, nodes, at)?;
        }
        Ok(mask)
    }

    fn sizes(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        v: u32,
        out: &mut [Size; PARAMS],
    ) -> Result<(), Error> {
        if !is_vector(system, nodes, v)? {
            return Ok(());
        }
        let mut at = get(system, nodes, v)?.first;
        while at != NO_NODE {
            let s = next(system, nodes, at)?;
            if let Some(n) = symbol(system, nodes, at)?
                && let Some(i) = self.param(n.get())
            {
                out[i] = self.size(system, nodes, s)?;
            }
            if s == NO_NODE {
                break;
            }
            at = next(system, nodes, s)?;
        }
        Ok(())
    }

    fn size(&self, system: &mut System, nodes: &mut Nodes, v: u32) -> Result<Size, Error> {
        let mut size = Size::none();
        let h = match head(system, nodes, v)? {
            Some(h) => h,
            None => return Ok(size),
        };
        if !h.is(b"bytes") && !h.is(b"count") {
            return Ok(size);
        }
        size.bytes = h.is(b"bytes");
        let e = child(system, nodes, v, 1)?;
        if let Some(k) = integer(system, nodes, e)? {
            size.present = true;
            size.constant = k;
        } else if let Some(n) = symbol(system, nodes, e)?
            && let Some(i) = self.param(n.get())
        {
            size.present = true;
            size.param = i as u8;
        }
        Ok(size)
    }

    fn write_names(&self, mask: u32, out: &mut Text) {
        out.put(b"[");
        let mut i = 0;
        let mut first = true;
        while i < self.count {
            if mask & (1 << i) != 0 {
                if !first {
                    out.put(b" ");
                }
                first = false;
                out.put(self.params[i].get());
            }
            i += 1;
        }
        out.put(b"]");
    }

    fn write_size(&self, s: &Size, out: &mut Text) {
        out.put(if s.bytes { b"(bytes " } else { b"(count " });
        if s.param != NONE {
            out.put(self.params[s.param as usize].get());
        } else {
            out.number(s.constant);
        }
        out.put(b")");
    }

    fn write_sizes(&self, key: &[u8], sizes: &[Size; PARAMS], out: &mut Text) {
        let mut any = false;
        let mut i = 0;
        while i < self.count {
            if sizes[i].present {
                if !any {
                    out.put(b", ");
                    out.put(key);
                    out.put(b" [");
                } else {
                    out.put(b", ");
                }
                any = true;
                out.put(self.params[i].get());
                out.put(b" ");
                self.write_size(&sizes[i], out);
            }
            i += 1;
        }
        if any {
            out.put(b"]");
        }
    }

    pub fn emittable(&self) -> bool {
        let mut i = 0;
        while i < PARAMS {
            if self.writes[i].present && self.fills & (1 << i) == 0 {
                return false;
            }
            i += 1;
        }
        self.has_contract
    }

    pub fn write(&self, out: &mut Text) {
        out.put(b"(extern ");
        out.put(self.name.get());
        out.put(b" {:abi :c");
        self.write_keys(out);
        if self.returns == RETURNS_FIELD {
            out.put(b", :returns (field ");
            out.put(self.returns_owner.get());
            out.put(b" ");
            out.put(self.returns_field.get());
            out.put(b")");
        }
        if self.verdict != Verdict::Proven {
            out.put(b", :verdict :");
            out.put(self.verdict.name());
        }
        out.put(b"} ");
        out.put(&self.shape[..self.shape_length]);
        out.put(b")\n");
    }

    pub fn write_keys(&self, out: &mut Text) {
        self.write_sizes(b":reads", &self.reads, out);
        self.write_sizes(b":writes", &self.writes, out);
        out.put(b", :retains ");
        if self.retains == 0 {
            out.put(b":none");
        } else {
            self.write_names(self.retains, out);
        }
        if self.frees != 0 {
            out.put(b", :frees ");
            self.write_names(self.frees, out);
        }
        if self.zero_terminated != 0 {
            out.put(b", :zero-terminated ");
            self.write_names(self.zero_terminated, out);
        }
        if self.nullable != 0 {
            out.put(b", :nullable ");
            self.write_names(self.nullable, out);
        }
        match self.returns {
            RETURNS_OWNED => out.put(b", :returns :owned"),
            RETURNS_STATIC => out.put(b", :returns :static"),
            RETURNS_PARAM => {
                out.put(b", :returns ");
                out.put(self.params[self.returns_param as usize].get());
            }
            _ => {}
        }
        if self.result_size.present {
            out.put(b", :result-size ");
            self.write_size(&self.result_size, out);
        }
        if self.allocates {
            out.put(b", :allocates true");
        }
        if !self.acquires.is_empty() {
            out.put(b", :acquires ");
            out.put(self.acquires.get());
        }
        if !self.releases.is_empty() {
            out.put(b", :releases ");
            out.put(self.releases.get());
        }
        if !self.destructor.is_empty() {
            out.put(b", :destructor ");
            out.put(self.destructor.get());
        }
    }

    pub fn encode(&self, b: &mut [u8; WIDTH]) {
        let mut at = 0;
        put_name(b, at, &self.name);
        at += NAME_WIDTH;
        let mut i = 0;
        while i < PARAMS {
            put_name(b, at, &self.params[i]);
            at += NAME_WIDTH;
            i += 1;
        }
        b[at] = self.count as u8;
        at += 1;
        Field::put32(b, at, self.pointers);
        Field::put32(b, at + 4, self.retains);
        Field::put32(b, at + 8, self.frees);
        Field::put32(b, at + 12, self.shape_length as u32);
        Field::put32(b, at + 16, self.zero_terminated);
        Field::put32(b, at + 20, self.nullable);
        at += 24;
        b[at] = self.result_pointer as u8
            | (self.result_one as u8) << 1
            | (self.allocates as u8) << 2
            | (self.noreturn as u8) << 3;
        b[at + 1] = self.has_contract as u8;
        b[at + 2] = self.defined as u8;
        b[at + 3] = self.retains_said as u8;
        b[at + 4] = self.returns;
        b[at + 5] = self.returns_param;
        at += 6;
        i = 0;
        while i < PARAMS {
            self.reads[i].put(b, at);
            self.writes[i].put(b, at + SIZE_WIDTH);
            at += 2 * SIZE_WIDTH;
            i += 1;
        }
        self.result_size.put(b, at);
        at += SIZE_WIDTH;
        self.map.put(b, at);
        b[at + INSERT_WIDTH] = self.explicit as u8;
        b[at + INSERT_WIDTH + 1] = self.fills;
        b[at + INSERT_WIDTH + 2] = self.verdict.code();
        at += INSERT_WIDTH + 3;
        put_name(b, at, &self.returns_owner);
        put_name(b, at + NAME_WIDTH, &self.returns_field);
        at += NAME_WIDTH * 2;
        put_short(b, at, &self.acquires);
        put_short(b, at + SHORT_NAME_WIDTH, &self.releases);
        put_short(b, at + SHORT_NAME_WIDTH * 2, &self.destructor);
        at += SHORT_NAME_WIDTH * 3;
        b[at..at + SHAPE].copy_from_slice(&self.shape);
    }

    pub fn decode(b: &[u8; WIDTH]) -> Contract {
        let mut at = 0;
        let mut c = Contract::new(take_name(b, at));
        at += NAME_WIDTH;
        let mut i = 0;
        while i < PARAMS {
            c.params[i] = take_name(b, at);
            at += NAME_WIDTH;
            i += 1;
        }
        c.count = b[at] as usize;
        at += 1;
        c.pointers = Field::get32(b, at);
        c.retains = Field::get32(b, at + 4);
        c.frees = Field::get32(b, at + 8);
        c.shape_length = Field::get32(b, at + 12) as usize;
        c.zero_terminated = Field::get32(b, at + 16);
        c.nullable = Field::get32(b, at + 20);
        at += 24;
        c.result_pointer = b[at] & 1 != 0;
        c.result_one = b[at] & 2 != 0;
        c.allocates = b[at] & 4 != 0;
        c.noreturn = b[at] & 8 != 0;
        c.has_contract = b[at + 1] != 0;
        c.defined = b[at + 2] != 0;
        c.retains_said = b[at + 3] != 0;
        c.returns = b[at + 4];
        c.returns_param = b[at + 5];
        at += 6;
        i = 0;
        while i < PARAMS {
            c.reads[i] = Size::take(b, at);
            c.writes[i] = Size::take(b, at + SIZE_WIDTH);
            at += 2 * SIZE_WIDTH;
            i += 1;
        }
        c.result_size = Size::take(b, at);
        at += SIZE_WIDTH;
        c.map = Insert::take(b, at);
        c.explicit = b[at + INSERT_WIDTH] != 0;
        c.fills = b[at + INSERT_WIDTH + 1];
        c.verdict = Verdict::from_code(b[at + INSERT_WIDTH + 2]);
        at += INSERT_WIDTH + 3;
        c.returns_owner = take_name(b, at);
        c.returns_field = take_name(b, at + NAME_WIDTH);
        at += NAME_WIDTH * 2;
        c.acquires = take_short(b, at);
        c.releases = take_short(b, at + SHORT_NAME_WIDTH);
        c.destructor = take_short(b, at + SHORT_NAME_WIDTH * 2);
        at += SHORT_NAME_WIDTH * 3;
        c.shape.copy_from_slice(&b[at..at + SHAPE]);
        c
    }
}
