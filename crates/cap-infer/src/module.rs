// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::store::Store;

use crate::codec::{NAME_WIDTH, put_i64, put_name, take_i64, take_name};
use crate::contract::Contract;
use crate::contracts::Contracts;
use crate::error::{Error, lisp, window};
use crate::place::{INSERT_WIDTH, Insert, NOWHERE};
use crate::safety::Safety;
use crate::source::{child, get, head, integer, is_map, is_vector, lookup, next, symbol};
use crate::text::{Name, Text};
use crate::types::{TYPE_WIDTH, TypeInfo, Types};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Member {
    pub owner: Name,
    pub name: Name,
    pub ty: TypeInfo,
    pub counted_by: Name,
    pub counted_constant: i64,
    pub counted: bool,
    pub owned: bool,
    pub in_union: bool,
    pub capability: bool,
    pub capability_used: bool,
    pub lifetime: bool,
    pub lifetime_used: bool,
    pub zero_ended: bool,
    pub is_extern: bool,
    pub insert: Insert,
}

const WIDTH: usize = NAME_WIDTH * 3 + TYPE_WIDTH + 8 + 2 + INSERT_WIDTH;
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

impl Member {
    fn new(owner: Name, name: Name, ty: TypeInfo) -> Member {
        Member {
            owner,
            name,
            ty,
            counted_by: Name::new(),
            counted_constant: 0,
            counted: false,
            owned: false,
            in_union: false,
            capability: false,
            capability_used: false,
            lifetime: false,
            lifetime_used: false,
            zero_ended: false,
            is_extern: false,
            insert: Insert::nowhere(),
        }
    }

    fn encode(&self, b: &mut [u8; WIDTH]) {
        put_name(b, 0, &self.owner);
        put_name(b, NAME_WIDTH, &self.name);
        put_name(b, NAME_WIDTH * 2, &self.counted_by);
        let mut at = NAME_WIDTH * 3;
        self.ty.put(b, at);
        at += TYPE_WIDTH;
        put_i64(b, at, self.counted_constant);
        b[at + 8] = self.counted as u8;
        b[at + 9] = self.owned as u8
            | (self.in_union as u8) << 1
            | (self.capability as u8) << 2
            | (self.capability_used as u8) << 3
            | (self.lifetime as u8) << 4
            | (self.lifetime_used as u8) << 5
            | (self.zero_ended as u8) << 6
            | (self.is_extern as u8) << 7;
        self.insert.put(b, at + 10);
    }

    fn decode(b: &[u8; WIDTH]) -> Member {
        let mut at = NAME_WIDTH * 3;
        let ty = TypeInfo::take(b, at);
        at += TYPE_WIDTH;
        Member {
            owner: take_name(b, 0),
            name: take_name(b, NAME_WIDTH),
            counted_by: take_name(b, NAME_WIDTH * 2),
            ty,
            counted_constant: take_i64(b, at),
            counted: b[at + 8] != 0,
            owned: b[at + 9] & 1 != 0,
            in_union: b[at + 9] & 2 != 0,
            capability: b[at + 9] & 4 != 0,
            capability_used: b[at + 9] & 8 != 0,
            lifetime: b[at + 9] & 16 != 0,
            lifetime_used: b[at + 9] & 32 != 0,
            zero_ended: b[at + 9] & 64 != 0,
            is_extern: b[at + 9] & 128 != 0,
            insert: Insert::take(b, at + 10),
        }
    }
}

pub struct Module {
    pub types: Types,
    pub contracts: Contracts,
    members: Store,
    owner_heads: [u32; BUCKETS],
}

impl Module {
    pub fn new(system: &mut System, directory: &[u8], pointer_bytes: u64) -> Result<Module, Error> {
        let types = Types::new(system, directory, pointer_bytes)?;
        let contracts = Contracts::new(system, directory)?;
        let members = match Store::new(system, directory, ENTRY_WIDTH, 32) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        Ok(Module {
            types,
            contracts,
            members,
            owner_heads: [NO_LINK; BUCKETS],
        })
    }

    pub fn finish(&mut self, system: &mut System) {
        self.types.finish(system);
        self.contracts.finish(system);
        self.members.finish(system);
    }

    pub fn declare(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let h = match head(system, nodes, 0)? {
            Some(h) => h,
            None => return Ok(()),
        };
        if h.is(b"deftype") {
            let n = child(system, nodes, 0, 1)?;
            if let Some(name) = symbol(system, nodes, n)? {
                let t = child(system, nodes, 0, 2)?;
                let ty = self.types.describe(system, nodes, t)?;
                self.types.define(system, &name, &ty)?;
            }
        } else if h.is(b"record") || h.is(b"union") {
            self.record(system, nodes, h.is(b"union"))?;
        } else if h.is(b"def") {
            let constant = match cap_common::lisp::shape::is_const_def(system, nodes, 0) {
                Ok(c) => c,
                Err(e) => return Err(lisp(e)),
            };
            if !constant {
                self.global(system, nodes)?;
            }
        } else if (h.is(b"declare") || h.is(b"extern") || h.is(b"defn"))
            && let Some(mut c) = Contract::parse(system, nodes, &mut self.types, 0)?
        {
            c.defined = h.is(b"defn");
            c.explicit = c.defined && c.has_contract;
            self.contracts.add(system, &c)?;
        }
        Ok(())
    }

    fn record(&mut self, system: &mut System, nodes: &mut Nodes, union: bool) -> Result<(), Error> {
        let n = child(system, nodes, 0, 1)?;
        let owner = match symbol(system, nodes, n)? {
            Some(o) => o,
            None => return Ok(()),
        };
        let mut at = next(system, nodes, n)?;
        if is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        if !is_vector(system, nodes, at)? {
            return Ok(());
        }
        let mut f = get(system, nodes, at)?.first;
        while f != NO_NODE {
            let t = next(system, nodes, f)?;
            if t == NO_NODE {
                break;
            }
            let mut after = next(system, nodes, t)?;
            let mut map = NO_NODE;
            if is_map(system, nodes, after)? {
                map = after;
                after = next(system, nodes, after)?;
            }
            if let Some(name) = symbol(system, nodes, f)? {
                let ty = self.types.describe(system, nodes, t)?;
                let mut m = Member::new(owner, name, ty);
                m.in_union = union;
                self.attributes(system, nodes, map, t, &mut m)?;
                self.add(system, &m)?;
            }
            f = after;
        }
        Ok(())
    }

    fn global(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let n = child(system, nodes, 0, 1)?;
        let name = match symbol(system, nodes, n)? {
            Some(o) => o,
            None => return Ok(()),
        };
        let mut t = next(system, nodes, n)?;
        let mut map = NO_NODE;
        if is_map(system, nodes, t)? {
            map = t;
            t = next(system, nodes, t)?;
        }
        let ty = self.types.describe(system, nodes, t)?;
        let mut m = Member::new(Name::new(), name, ty);
        let meta = if let Some(mh) = head(system, nodes, n)?
            && mh.is(b"meta")
        {
            child(system, nodes, n, 1)?
        } else {
            NO_NODE
        };
        m.is_extern = (meta != NO_NODE && lookup(system, nodes, meta, b":extern")? != NO_NODE)
            || (map != NO_NODE && lookup(system, nodes, map, b":extern")? != NO_NODE);
        self.attributes(system, nodes, map, n, &mut m)?;
        if name.get().starts_with(b"str.") && ty.shape == crate::types::Shape::Array {
            let value = next(system, nodes, t)?;
            let is_make = match crate::source::head(system, nodes, value)? {
                Some(h) => h.is(b"make"),
                None => false,
            };
            if value != NO_NODE && is_make {
                let mut last = NO_NODE;
                let mut e = child(system, nodes, value, 1)?;
                while e != NO_NODE {
                    last = e;
                    e = next(system, nodes, e)?;
                }
                if last != NO_NODE && integer(system, nodes, last)? == Some(0) {
                    m.zero_ended = true;
                }
            }
        }
        self.add(system, &m)
    }

    fn attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        after: u32,
        m: &mut Member,
    ) -> Result<(), Error> {
        m.insert = Insert::at(system, nodes, map, after)?;
        if map == NO_NODE {
            return Ok(());
        }
        let mut c = lookup(system, nodes, map, b":counted-by")?;
        if c == NO_NODE {
            c = lookup(system, nodes, map, b":sized-by")?;
        }
        if c == NO_NODE {
            c = lookup(system, nodes, map, b":counted-by-or-null")?;
        }
        if c == NO_NODE {
            c = lookup(system, nodes, map, b":sized-by-or-null")?;
        }
        if c == NO_NODE {
            c = lookup(system, nodes, map, b":ended-by")?;
        }
        if c != NO_NODE {
            if let Some(k) = integer(system, nodes, c)? {
                m.counted = true;
                m.counted_constant = k;
            } else if let Some(f) = symbol(system, nodes, c)? {
                m.counted = true;
                m.counted_by = f;
            }
        }
        let o = lookup(system, nodes, map, b":owned")?;
        if o != NO_NODE {
            m.owned = is_true(system, nodes, o)?;
        }
        let b = lookup(system, nodes, map, b":bounds")?;
        if b != NO_NODE
            && let Some(k) = symbol(system, nodes, b)?
        {
            m.capability = k.is(b":capability");
        }
        let l = lookup(system, nodes, map, b":lifetime")?;
        if l != NO_NODE
            && let Some(k) = symbol(system, nodes, l)?
        {
            m.lifetime = k.is(b":capability");
        }
        Ok(())
    }

    fn add(&mut self, system: &mut System, m: &Member) -> Result<(), Error> {
        let bucket = if m.owner.is_empty() {
            hash_bytes(m.name.get())
        } else {
            hash_bytes(m.owner.get())
        };
        let prev = self.owner_heads[bucket];
        let mut raw = [0u8; WIDTH];
        m.encode(&mut raw);
        let mut b = [0u8; ENTRY_WIDTH];
        b[..WIDTH].copy_from_slice(&raw);
        cap_common::text::field::Field::put32(&mut b, WIDTH, prev);
        match self.members.add(system, &b) {
            Ok(idx) => {
                self.owner_heads[bucket] = idx as u32;
                Ok(())
            }
            Err(e) => Err(window(e)),
        }
    }

    pub fn member(
        &mut self,
        system: &mut System,
        owner: &Name,
        field: &Name,
    ) -> Result<Option<Member>, Error> {
        let bucket = if owner.is_empty() {
            hash_bytes(field.get())
        } else {
            hash_bytes(owner.get())
        };
        let mut cur = self.owner_heads[bucket];
        let mut b = [0u8; ENTRY_WIDTH];
        while cur != NO_LINK {
            if let Err(e) = self.members.get(system, cur as u64, &mut b) {
                return Err(window(e));
            }
            if take_name(&b, NAME_WIDTH) == *field && take_name(&b, 0) == *owner {
                let mut raw = [0u8; WIDTH];
                raw.copy_from_slice(&b[..WIDTH]);
                return Ok(Some(Member::decode(&raw)));
            }
            cur = cap_common::text::field::Field::get32(&b, WIDTH);
        }
        Ok(None)
    }

    pub fn capability_checked(
        &mut self,
        system: &mut System,
        owner: &Name,
        field: &Name,
        safety: Safety,
    ) -> Result<bool, Error> {
        if owner.is_empty() {
            return Ok(false);
        }
        let bucket = if owner.is_empty() {
            hash_bytes(field.get())
        } else {
            hash_bytes(owner.get())
        };
        let mut cur = self.owner_heads[bucket];
        let mut b = [0u8; ENTRY_WIDTH];
        while cur != NO_LINK {
            let idx = cur as u64;
            if let Err(e) = self.members.get(system, idx, &mut b) {
                return Err(window(e));
            }
            if take_name(&b, NAME_WIDTH) == *field && take_name(&b, 0) == *owner {
                let mut raw = [0u8; WIDTH];
                raw.copy_from_slice(&b[..WIDTH]);
                let mut m = Member::decode(&raw);
                let used = match safety {
                    Safety::Spatial if m.ty.is_pointer() && !m.counted => &mut m.capability_used,
                    Safety::Temporal if m.ty.is_pointer() && !m.owned => &mut m.lifetime_used,
                    _ => return Ok(false),
                };
                if !*used {
                    *used = true;
                    m.encode(&mut raw);
                    b[..WIDTH].copy_from_slice(&raw);
                    if let Err(e) = self.members.set(system, idx, &b) {
                        return Err(window(e));
                    }
                }
                return Ok(true);
            }
            cur = cap_common::text::field::Field::get32(&b, WIDTH);
        }
        Ok(false)
    }

    pub fn capability_edits(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        edits: &mut crate::leasing::Edits,
    ) -> Result<(), Error> {
        let record = match head(system, nodes, 0)? {
            Some(h) => h.is(b"record") || h.is(b"union"),
            None => false,
        };
        if !record {
            return Ok(());
        }
        let n = child(system, nodes, 0, 1)?;
        let owner = match symbol(system, nodes, n)? {
            Some(o) => o,
            None => return Ok(()),
        };
        let origin = nodes.origin;
        let mut indices = [0u32; 512];
        let mut count = 0usize;
        let mut cur = self.owner_heads[hash_bytes(owner.get())];
        let mut b = [0u8; ENTRY_WIDTH];
        while cur != NO_LINK {
            if let Err(e) = self.members.get(system, cur as u64, &mut b) {
                return Err(window(e));
            }
            if take_name(&b, 0) == owner && count < indices.len() {
                indices[count] = cur;
                count += 1;
            }
            cur = cap_common::text::field::Field::get32(&b, WIDTH);
        }
        let mut k = count;
        while k > 0 {
            k -= 1;
            if let Err(e) = self.members.get(system, indices[k] as u64, &mut b) {
                return Err(window(e));
            }
            let mut raw = [0u8; WIDTH];
            raw.copy_from_slice(&b[..WIDTH]);
            let m = Member::decode(&raw);
            let bounds = m.capability_used && !m.capability;
            let lifetime = m.lifetime_used && !m.lifetime;
            if (bounds || lifetime) && m.insert.kind != NOWHERE {
                let entry: &[u8] = match (bounds, lifetime) {
                    (true, true) => b":bounds :capability, :lifetime :capability",
                    (true, false) => b":bounds :capability",
                    _ => b":lifetime :capability",
                };
                let mut text = Text::new();
                m.insert.text(entry, &mut text);
                let at = m.insert.position.offset.saturating_sub(origin);
                edits.push(at, at, text.get());
            }
        }
        Ok(())
    }

    pub fn has_fields(&mut self, system: &mut System, owner: &Name) -> Result<bool, Error> {
        let mut cur = self.owner_heads[hash_bytes(owner.get())];
        let mut b = [0u8; ENTRY_WIDTH];
        while cur != NO_LINK {
            if let Err(e) = self.members.get(system, cur as u64, &mut b) {
                return Err(window(e));
            }
            if take_name(&b, 0) == *owner {
                return Ok(true);
            }
            cur = cap_common::text::field::Field::get32(&b, WIDTH);
        }
        Ok(false)
    }

    pub fn field_position(
        &mut self,
        system: &mut System,
        owner: &Name,
        field: &Name,
    ) -> Result<Option<(u32, u32)>, Error> {
        let mut cur = self.owner_heads[hash_bytes(owner.get())];
        let mut count = 0u32;
        let mut rev_pos = None;
        let mut b = [0u8; ENTRY_WIDTH];
        while cur != NO_LINK {
            if let Err(e) = self.members.get(system, cur as u64, &mut b) {
                return Err(window(e));
            }
            if take_name(&b, 0) == *owner {
                let mut raw = [0u8; WIDTH];
                raw.copy_from_slice(&b[..WIDTH]);
                let m = Member::decode(&raw);
                if m.in_union {
                    return Ok(None);
                }
                if m.name == *field {
                    rev_pos = Some(count);
                }
                count += 1;
            }
            cur = cap_common::text::field::Field::get32(&b, WIDTH);
        }
        Ok(match rev_pos {
            Some(k) if count <= 64 => Some((count - 1 - k, count)),
            _ => None,
        })
    }

    pub fn integer_field(
        &mut self,
        system: &mut System,
        owner: &Name,
    ) -> Result<Option<Name>, Error> {
        let mut cur = self.owner_heads[hash_bytes(owner.get())];
        let mut found = None;
        let mut b = [0u8; ENTRY_WIDTH];
        while cur != NO_LINK {
            if let Err(e) = self.members.get(system, cur as u64, &mut b) {
                return Err(window(e));
            }
            if take_name(&b, 0) == *owner {
                let mut raw = [0u8; WIDTH];
                raw.copy_from_slice(&b[..WIDTH]);
                let m = Member::decode(&raw);
                if m.ty.is_integer() {
                    found = Some(m.name);
                }
            }
            cur = cap_common::text::field::Field::get32(&b, WIDTH);
        }
        Ok(found)
    }
}

pub fn is_true(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Error> {
    let v = get(system, nodes, index)?;
    if v.kind == cap_common::lisp::kind::Kind::Boolean {
        return Ok(v.value != 0);
    }
    match symbol(system, nodes, index)? {
        Some(s) => Ok(s.is(b"true")),
        None => Ok(false),
    }
}
