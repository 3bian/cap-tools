// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::store::Store;

use super::record::{RECORD, Record};
use super::{COPY, INLINE, LINK, NEW, NONE};

pub struct Provenance {
    records: Store,
    links: Store,
}

impl Provenance {
    pub fn clear(&mut self) {
        self.records.truncate(0);
        self.links.truncate(0);
    }

    fn cover(&mut self, system: &mut System, nodes: &mut Nodes, index: u32) -> Result<(), Error> {
        while self.records.length() <= index as u64 {
            let n = nodes.get(system, self.records.length() as u32)?;
            let r = Record {
                base: COPY,
                fired: 0,
                a: n.id,
                call: 0,
                link: NONE,
            };
            let mut b = [0u8; RECORD];
            r.write(&mut b);
            self.records.add(system, &b).map_err(window)?;
        }
        Ok(())
    }

    pub fn finish(&mut self, system: &mut System) {
        self.records.finish(system);
        self.links.finish(system);
    }

    pub fn fired(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        rule: u32,
    ) -> Result<(), Error> {
        let mut r = self.get(system, nodes, index)?;
        r.fired = rule;
        self.set(system, index, &r)
    }

    pub fn get(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Record, Error> {
        self.cover(system, nodes, index)?;
        let mut b = [0u8; RECORD];
        self.records
            .get(system, index as u64, &mut b)
            .map_err(window)?;
        Ok(Record::read(&b))
    }

    pub fn inlined(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        callee: u64,
        call: u64,
    ) -> Result<(), Error> {
        let mut r = self.get(system, nodes, index)?;
        r.base = INLINE;
        r.a = callee;
        r.call = call;
        self.set(system, index, &r)
    }

    pub fn link(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        rule: u32,
        from: u64,
        role: Role,
    ) -> Result<(), Error> {
        let mut r = self.get(system, nodes, index)?;
        let mut b = [0u8; LINK];
        b[0..4].copy_from_slice(&rule.to_le_bytes());
        b[4] = match role {
            Role::Contributing => 0,
            Role::Merged => 1,
            Role::Primary => 2,
        };
        b[8..12].copy_from_slice(&r.link.to_le_bytes());
        b[16..24].copy_from_slice(&from.to_le_bytes());
        r.link = self.links.add(system, &b).map_err(window)? as u32;
        self.set(system, index, &r)
    }

    pub(crate) fn link_at(
        &mut self,
        system: &mut System,
        at: u32,
    ) -> Result<(u32, Role, u64, u32), Error> {
        let mut b = [0u8; LINK];
        self.links.get(system, at as u64, &mut b).map_err(window)?;
        let mut r = [0u8; 4];
        r.copy_from_slice(&b[0..4]);
        let mut n = [0u8; 4];
        n.copy_from_slice(&b[8..12]);
        let mut f = [0u8; 8];
        f.copy_from_slice(&b[16..24]);
        let role = match b[4] {
            0 => Role::Contributing,
            1 => Role::Merged,
            _ => Role::Primary,
        };
        Ok((
            u32::from_le_bytes(r),
            role,
            u64::from_le_bytes(f),
            u32::from_le_bytes(n),
        ))
    }

    pub fn made(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        rule: u32,
        from: u64,
    ) -> Result<(), Error> {
        let mut r = self.get(system, nodes, index)?;
        r.base = NEW;
        self.set(system, index, &r)?;
        self.link(system, nodes, index, rule, from, Role::Contributing)
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<Provenance, Error> {
        Ok(Provenance {
            records: Store::new(system, directory, RECORD, 2).map_err(window)?,
            links: Store::new(system, directory, LINK, 2).map_err(window)?,
        })
    }

    fn set(&mut self, system: &mut System, index: u32, r: &Record) -> Result<(), Error> {
        let mut b = [0u8; RECORD];
        r.write(&mut b);
        self.records.set(system, index as u64, &b).map_err(window)
    }
}

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
}
