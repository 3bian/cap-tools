// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;
use cap_common::window::arena::{Arena, BytePool};

pub const ITEM_METHOD: u8 = 0;
pub const ITEM_ASSOC_TYPE: u8 = 1;
pub const ITEM_ASSOC_CONST: u8 = 2;

pub const TRAIT_UNSAFE: u8 = 1;
pub const TRAIT_OBJECT_SAFE: u8 = 2;

const TRAIT_REC: usize = 28;

const ITEM_REC: usize = 24;

const VTABLE_REC: usize = 32;

const RTTI_REC: usize = 24;

pub struct TraitTable {
    traits: Option<Arena>,
    items: Option<Arena>,
    vtables: Option<Arena>,
    rtti: Option<Arena>,
    pool: Option<BytePool>,
}

impl TraitTable {
    pub fn new() -> TraitTable {
        TraitTable {
            traits: Arena::new(TRAIT_REC, 64),
            items: Arena::new(ITEM_REC, 256),
            vtables: Arena::new(VTABLE_REC, 64),
            rtti: Arena::new(RTTI_REC, 64),
            pool: BytePool::new(16384),
        }
    }

    pub fn finish(&mut self) {
        if let Some(mut a) = self.traits {
            a.free();
            self.traits = None;
        }
        if let Some(mut a) = self.items {
            a.free();
            self.items = None;
        }
        if let Some(mut a) = self.vtables {
            a.free();
            self.vtables = None;
        }
        if let Some(mut a) = self.rtti {
            a.free();
            self.rtti = None;
        }
        if let Some(mut p) = self.pool {
            p.free();
            self.pool = None;
        }
    }

    pub fn register_trait(
        &mut self,
        name: &[u8],
        is_unsafe: bool,
        method_names: &[&[u8]],
        method_sigs: &[&[u8]],
        has_receiver: &[bool],
        is_generic: &[bool],
    ) -> Option<u32> {
        let mut pool = self.pool?;
        let mut items = self.items?;
        let mut traits = self.traits?;

        let start = items.length() as u32;
        let mut object_safe = true;
        let mut i = 0usize;
        while i < method_names.len() {
            let recv = i < has_receiver.len() && has_receiver[i];
            let gen_m = i < is_generic.len() && is_generic[i];
            if !recv || gen_m {
                object_safe = false;
            }
            let noff = pool.append(method_names[i])? as u32;
            let sig = if i < method_sigs.len() {
                method_sigs[i]
            } else {
                b""
            };
            let soff = pool.append(sig)? as u32;
            let mut irec = [0u8; ITEM_REC];
            irec[0] = ITEM_METHOD;
            irec[1] = recv as u8;
            irec[2] = gen_m as u8;
            Field::put32(&mut irec, 4, noff);
            Field::put32(&mut irec, 8, method_names[i].len() as u32);
            Field::put32(&mut irec, 12, soff);
            Field::put32(&mut irec, 16, sig.len() as u32);
            Field::put32(&mut irec, 20, i as u32);
            items.push(&irec)?;
            i += 1;
        }

        let noff = pool.append(name)? as u32;
        let mut flags = 0u8;
        if is_unsafe {
            flags |= TRAIT_UNSAFE;
        }
        if object_safe {
            flags |= TRAIT_OBJECT_SAFE;
        }
        let mut trec = [0u8; TRAIT_REC];
        Field::put32(&mut trec, 0, noff);
        Field::put32(&mut trec, 4, name.len() as u32);
        trec[8] = flags;
        Field::put32(&mut trec, 12, start);
        Field::put32(&mut trec, 16, i as u32);
        let id = traits.push(&trec)? as u32;

        self.pool = Some(pool);
        self.items = Some(items);
        self.traits = Some(traits);
        Some(id)
    }

    pub fn is_object_safe(&self, trait_id: u32) -> bool {
        let traits = match self.traits {
            Some(a) => a,
            None => return false,
        };
        let mut rec = [0u8; TRAIT_REC];
        if !traits.get(trait_id as usize, &mut rec) {
            return false;
        }
        (rec[8] & TRAIT_OBJECT_SAFE) != 0
    }

    pub fn register_vtable(
        &mut self,
        vtable_name: &[u8],
        for_type: &[u8],
        target: &[u8],
        offset_to_top: i32,
        slot_count: u32,
    ) -> Option<u32> {
        let mut pool = self.pool?;
        let mut vtables = self.vtables?;
        let voff = pool.append(vtable_name)? as u32;
        let foff = pool.append(for_type)? as u32;
        let toff = pool.append(target)? as u32;
        let mut rec = [0u8; VTABLE_REC];
        Field::put32(&mut rec, 0, voff);
        Field::put32(&mut rec, 4, vtable_name.len() as u32);
        Field::put32(&mut rec, 8, foff);
        Field::put32(&mut rec, 12, for_type.len() as u32);
        Field::put32(&mut rec, 16, toff);
        Field::put32(&mut rec, 20, target.len() as u32);
        Field::put32(&mut rec, 24, offset_to_top as u32);
        Field::put32(&mut rec, 28, slot_count);
        let id = vtables.push(&rec)? as u32;
        self.pool = Some(pool);
        self.vtables = Some(vtables);
        Some(id)
    }

    pub fn register_rtti(
        &mut self,
        symbol: &[u8],
        type_name: &[u8],
        base_count: u32,
        flags: u32,
    ) -> Option<u32> {
        let mut pool = self.pool?;
        let mut rtti = self.rtti?;
        let soff = pool.append(symbol)? as u32;
        let toff = pool.append(type_name)? as u32;
        let mut rec = [0u8; RTTI_REC];
        Field::put32(&mut rec, 0, soff);
        Field::put32(&mut rec, 4, symbol.len() as u32);
        Field::put32(&mut rec, 8, toff);
        Field::put32(&mut rec, 12, type_name.len() as u32);
        Field::put32(&mut rec, 16, base_count);
        Field::put32(&mut rec, 20, flags);
        let id = rtti.push(&rec)? as u32;
        self.pool = Some(pool);
        self.rtti = Some(rtti);
        Some(id)
    }

    pub fn vtable_count(&self) -> usize {
        match self.vtables {
            Some(a) => a.length(),
            None => 0,
        }
    }

    pub fn rtti_count(&self) -> usize {
        match self.rtti {
            Some(a) => a.length(),
            None => 0,
        }
    }
}
