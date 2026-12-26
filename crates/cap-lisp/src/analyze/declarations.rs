// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::names::Names;
use cap_common::window::error::Error;
use cap_common::window::store::Store;

pub const FUNCTION: u8 = 1;
pub const MACRO: u8 = 2;
pub const TYPE: u8 = 3;
pub const CONSTANT: u8 = 4;
pub const GLOBAL: u8 = 5;
pub const IMPORTED: u8 = 6;
pub const MMIO: u8 = 7;

pub const IMPORTS: usize = 64;
pub const SEALEDS: usize = 32;
pub const IMPORT_NAME: usize = 64;

#[derive(Clone, Copy)]
pub struct Sealed {
    pub global: [u8; crate::shape::shape::NAME_BYTES],
    pub global_length: usize,
    pub compartment: [u8; IMPORT_NAME],
    pub compartment_length: usize,
    pub key: [u8; IMPORT_NAME],
    pub key_length: usize,
}

#[derive(Clone, Copy)]
pub struct Import {
    pub global: [u8; crate::shape::shape::NAME_BYTES],
    pub global_length: usize,
    pub target: [u8; IMPORT_NAME],
    pub target_length: usize,
    pub shared: bool,
    pub permissions: [u8; 5],
    pub permission_length: usize,
}

pub const CONTRACT_CONFINED: u8 = 1;
pub const CONTRACT_UNCONFINED: u8 = 2;
pub const CONTRACT_NEVER_PANICS: u8 = 4;
pub const CONTRACT_EXTERN: u8 = 8;
pub const CONTRACT_HAS_NEEDS: u8 = 16;
pub const CONTRACT_HAS_FAILS: u8 = 32;
pub const CONTRACT_THREAD_BOUNDARY: u8 = 64;

pub const EFFECT_SLOTS: usize = 8;
const CONTRACT_BYTES: usize = 68;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Contract {
    pub flags: u8,
    pub needs_count: u8,
    pub fails_count: u8,
    pub needs: [u32; EFFECT_SLOTS],
    pub fails: [u32; EFFECT_SLOTS],
}

impl Contract {
    pub fn empty() -> Contract {
        Contract {
            flags: 0,
            needs_count: 0,
            fails_count: 0,
            needs: [0; EFFECT_SLOTS],
            fails: [0; EFFECT_SLOTS],
        }
    }

    pub fn has_need(&self, word: u32) -> bool {
        let mut i = 0;
        while i < self.needs_count as usize {
            if self.needs[i] == word {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn add_need(&mut self, word: u32) {
        if !self.has_need(word) && (self.needs_count as usize) < EFFECT_SLOTS {
            self.needs[self.needs_count as usize] = word;
            self.needs_count += 1;
        }
    }

    pub fn has_fail(&self, word: u32) -> bool {
        let mut i = 0;
        while i < self.fails_count as usize {
            if self.fails[i] == word {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn add_fail(&mut self, word: u32) {
        if !self.has_fail(word) && (self.fails_count as usize) < EFFECT_SLOTS {
            self.fails[self.fails_count as usize] = word;
            self.fails_count += 1;
        }
    }

    fn write(&self, b: &mut [u8; CONTRACT_BYTES]) {
        b[0] = self.flags;
        b[1] = self.needs_count;
        b[2] = self.fails_count;
        b[3] = 0;
        let mut i = 0;
        while i < EFFECT_SLOTS {
            let off = 4 + i * 4;
            b[off..off + 4].copy_from_slice(&self.needs[i].to_le_bytes());
            let foff = 36 + i * 4;
            b[foff..foff + 4].copy_from_slice(&self.fails[i].to_le_bytes());
            i += 1;
        }
    }

    fn read(b: &[u8; CONTRACT_BYTES]) -> Contract {
        let mut c = Contract::empty();
        c.flags = b[0];
        c.needs_count = if b[1] as usize > EFFECT_SLOTS {
            EFFECT_SLOTS as u8
        } else {
            b[1]
        };
        c.fails_count = if b[2] as usize > EFFECT_SLOTS {
            EFFECT_SLOTS as u8
        } else {
            b[2]
        };
        let mut i = 0;
        while i < EFFECT_SLOTS {
            let off = 4 + i * 4;
            let mut w = [0u8; 4];
            w.copy_from_slice(&b[off..off + 4]);
            c.needs[i] = u32::from_le_bytes(w);
            let foff = 36 + i * 4;
            w.copy_from_slice(&b[foff..foff + 4]);
            c.fails[i] = u32::from_le_bytes(w);
            i += 1;
        }
        c
    }
}

pub struct Declarations {
    names: Names,
    kinds: Store,
    requires: Store,
    values: Store,
    frozen: Store,
    contracts: Option<Store>,
    pub imports: [Import; IMPORTS],
    pub import_count: usize,
    pub sealeds: [Sealed; SEALEDS],
    pub sealed_count: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Value {
    pub ty: u32,
    pub params: u32,
    pub first: u64,
    pub function: bool,
    pub variadic: bool,
    pub external: bool,
}

pub const FEATURE: usize = 32;

impl Declarations {
    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Declarations, Error> {
        Ok(Declarations {
            names: Names::new(system, directory, pages)?,
            kinds: Store::new(system, directory, 1, pages)?,
            requires: Store::new(system, directory, 1 + FEATURE, pages)?,
            values: Store::new(system, directory, 17, pages)?,
            frozen: Store::new(system, directory, 4, pages)?,
            contracts: None,
            imports: [Import {
                global: [0; crate::shape::shape::NAME_BYTES],
                global_length: 0,
                target: [0; IMPORT_NAME],
                target_length: 0,
                shared: false,
                permissions: [0; 5],
                permission_length: 0,
            }; IMPORTS],
            import_count: 0,
            sealeds: [Sealed {
                global: [0; crate::shape::shape::NAME_BYTES],
                global_length: 0,
                compartment: [0; IMPORT_NAME],
                compartment_length: 0,
                key: [0; IMPORT_NAME],
                key_length: 0,
            }; SEALEDS],
            sealed_count: 0,
        })
    }

    pub fn sealed(&self, word: &[u8]) -> Option<Sealed> {
        let mut i = 0;
        while i < self.sealed_count {
            let s = &self.sealeds[i];
            if &s.global[..s.global_length] == word {
                return Some(*s);
            }
            i += 1;
        }
        None
    }

    pub fn add_sealed(&mut self, global: &[u8], compartment: &[u8], key: &[u8]) -> bool {
        let mut i = 0;
        while i < self.sealed_count {
            let s = &self.sealeds[i];
            if &s.global[..s.global_length] == global {
                return true;
            }
            i += 1;
        }
        if self.sealed_count == SEALEDS
            || global.len() > crate::shape::shape::NAME_BYTES
            || compartment.len() > IMPORT_NAME
            || key.len() > IMPORT_NAME
        {
            return false;
        }
        let s = &mut self.sealeds[self.sealed_count];
        s.global[..global.len()].copy_from_slice(global);
        s.global_length = global.len();
        s.compartment[..compartment.len()].copy_from_slice(compartment);
        s.compartment_length = compartment.len();
        s.key[..key.len()].copy_from_slice(key);
        s.key_length = key.len();
        self.sealed_count += 1;
        true
    }

    pub fn import(&self, word: &[u8]) -> Option<Import> {
        let mut i = 0;
        while i < self.import_count {
            let m = &self.imports[i];
            if &m.global[..m.global_length] == word {
                return Some(*m);
            }
            i += 1;
        }
        None
    }

    pub fn add_import(
        &mut self,
        global: &[u8],
        target: &[u8],
        shared: bool,
        permissions: &[u8],
    ) -> bool {
        if self.import_count == IMPORTS
            || global.len() > crate::shape::shape::NAME_BYTES
            || target.len() > IMPORT_NAME
            || permissions.len() > 5
        {
            return false;
        }
        let m = &mut self.imports[self.import_count];
        m.global[..global.len()].copy_from_slice(global);
        m.global_length = global.len();
        m.target[..target.len()].copy_from_slice(target);
        m.target_length = target.len();
        m.shared = shared;
        m.permissions[..permissions.len()].copy_from_slice(permissions);
        m.permission_length = permissions.len();
        self.import_count += 1;
        true
    }

    pub fn add(
        &mut self,
        system: &mut System,
        directory: &[u8],
        word: &[u8],
        kind: u8,
    ) -> Result<(), Error> {
        let name = self.names.add(system, directory, word)?;
        let index = name.index() as u64;
        while self.kinds.length() <= index {
            self.kinds.add(system, &[0])?;
        }
        self.kinds.set(system, index, &[kind])
    }

    pub fn find(&mut self, system: &mut System, word: &[u8]) -> Result<Option<u8>, Error> {
        match self.names.find(system, word)? {
            None => Ok(None),
            Some(name) => {
                let index = name.index() as u64;
                if index >= self.kinds.length() {
                    return Ok(None);
                }
                let mut k = [0u8; 1];
                self.kinds.get(system, index, &mut k)?;
                if k[0] == 0 { Ok(None) } else { Ok(Some(k[0])) }
            }
        }
    }

    pub fn set_requires(
        &mut self,
        system: &mut System,
        directory: &[u8],
        word: &[u8],
        feature: &[u8],
    ) -> Result<(), Error> {
        let index = self.names.add(system, directory, word)?.index() as u64;
        while self.requires.length() <= index {
            self.requires.add(system, &[0; 1 + FEATURE])?;
        }
        let mut b = [0u8; 1 + FEATURE];
        let n = if feature.len() > FEATURE {
            FEATURE
        } else {
            feature.len()
        };
        b[0] = n as u8;
        b[1..1 + n].copy_from_slice(&feature[..n]);
        self.requires.set(system, index, &b)
    }

    pub fn requires(
        &mut self,
        system: &mut System,
        word: &[u8],
        out: &mut [u8; FEATURE],
    ) -> Result<usize, Error> {
        let index = match self.names.find(system, word)? {
            Some(n) => n.index() as u64,
            None => return Ok(0),
        };
        if index >= self.requires.length() {
            return Ok(0);
        }
        let mut b = [0u8; 1 + FEATURE];
        self.requires.get(system, index, &mut b)?;
        let n = b[0] as usize;
        out[..n].copy_from_slice(&b[1..1 + n]);
        Ok(n)
    }

    pub fn set_value(
        &mut self,
        system: &mut System,
        directory: &[u8],
        word: &[u8],
        value: &Value,
    ) -> Result<(), Error> {
        let index = self.names.add(system, directory, word)?.index() as u64;
        let mut unset = [0u8; 17];
        unset[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        while self.values.length() <= index {
            self.values.add(system, &unset)?;
        }
        let mut b = [0u8; 17];
        b[..4].copy_from_slice(&value.ty.to_le_bytes());
        b[4..8].copy_from_slice(&value.params.to_le_bytes());
        b[8..16].copy_from_slice(&value.first.to_le_bytes());
        b[16] =
            value.function as u8 | ((value.variadic as u8) << 1) | ((value.external as u8) << 2);
        self.values.set(system, index, &b)
    }

    pub fn value(&mut self, system: &mut System, word: &[u8]) -> Result<Option<Value>, Error> {
        let index = match self.names.find(system, word)? {
            Some(n) => n.index() as u64,
            None => return Ok(None),
        };
        if index >= self.values.length() {
            return Ok(None);
        }
        let mut b = [0u8; 17];
        self.values.get(system, index, &mut b)?;
        let mut w = [0u8; 4];
        w.copy_from_slice(&b[..4]);
        let ty = u32::from_le_bytes(w);
        if ty == u32::MAX && b[16] == 0 {
            return Ok(None);
        }
        w.copy_from_slice(&b[4..8]);
        let params = u32::from_le_bytes(w);
        let mut d = [0u8; 8];
        d.copy_from_slice(&b[8..16]);
        Ok(Some(Value {
            ty,
            params,
            first: u64::from_le_bytes(d),
            function: b[16] & 1 != 0,
            variadic: b[16] & 2 != 0,
            external: b[16] & 4 != 0,
        }))
    }

    pub fn set_frozen(
        &mut self,
        system: &mut System,
        directory: &[u8],
        word: &[u8],
        scope: u32,
    ) -> Result<(), Error> {
        let index = self.names.add(system, directory, word)?.index() as u64;
        while self.frozen.length() <= index {
            self.frozen.add(system, &[0; 4])?;
        }
        self.frozen.set(system, index, &scope.to_le_bytes())
    }

    pub fn frozen(&mut self, system: &mut System, word: &[u8]) -> Result<u32, Error> {
        let index = match self.names.find(system, word)? {
            Some(n) => n.index() as u64,
            None => return Ok(0),
        };
        if index >= self.frozen.length() {
            return Ok(0);
        }
        let mut b = [0u8; 4];
        self.frozen.get(system, index, &mut b)?;
        Ok(u32::from_le_bytes(b))
    }

    pub fn set_contract(
        &mut self,
        system: &mut System,
        directory: &[u8],
        word: &[u8],
        contract: &Contract,
    ) -> Result<(), Error> {
        let empty =
            contract.flags == 0 && contract.needs_count == 0 && contract.fails_count == 0;
        if empty && self.contracts.is_none() {
            return Ok(());
        }
        let index = self.names.add(system, directory, word)?.index() as u64;
        if self.contracts.is_none() {
            self.contracts = Some(Store::new(system, directory, CONTRACT_BYTES, 2)?);
        }
        if let Some(store) = self.contracts.as_mut() {
            while store.length() <= index {
                store.add(system, &[0u8; CONTRACT_BYTES])?;
            }
            let mut b = [0u8; CONTRACT_BYTES];
            contract.write(&mut b);
            store.set(system, index, &b)?;
        }
        Ok(())
    }

    pub fn contract(&mut self, system: &mut System, word: &[u8]) -> Result<Contract, Error> {
        let store = match self.contracts.as_mut() {
            Some(s) => s,
            None => return Ok(Contract::empty()),
        };
        let index = match self.names.find(system, word)? {
            Some(n) => n.index() as u64,
            None => return Ok(Contract::empty()),
        };
        if index >= store.length() {
            return Ok(Contract::empty());
        }
        let mut b = [0u8; CONTRACT_BYTES];
        store.get(system, index, &mut b)?;
        Ok(Contract::read(&b))
    }

    pub fn finish(&mut self, system: &mut System) {
        if let Some(store) = self.contracts.as_mut() {
            store.finish(system);
        }
        self.frozen.finish(system);
        self.values.finish(system);
        self.names.finish(system);
        self.kinds.finish(system);
        self.requires.finish(system);
    }
}
