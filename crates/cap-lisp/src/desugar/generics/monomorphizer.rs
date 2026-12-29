// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;
use cap_common::window::arena::Arena;
use cap_common::window::arena::BytePool;

use super::ConceptTable;
use super::INSTANCE_REC;
use super::NO_CONSTRAINT;
use super::PARAM_REC;
use super::TEMPLATE_REC;

pub struct Monomorphizer {
    pub(super) templates: Option<Arena>,
    pub(super) params: Option<Arena>,
    pub(super) instances: Option<Arena>,
    pub(super) pool: Option<BytePool>,
    pub concepts: ConceptTable,
}

impl Monomorphizer {
    pub fn finish(&mut self) {
        if let Some(mut a) = self.templates {
            a.free();
            self.templates = None;
        }
        if let Some(mut a) = self.params {
            a.free();
            self.params = None;
        }
        if let Some(mut a) = self.instances {
            a.free();
            self.instances = None;
        }
        if let Some(mut p) = self.pool {
            p.free();
            self.pool = None;
        }
        self.concepts.finish();
    }

    pub fn instance_count(&self) -> usize {
        match self.instances {
            Some(a) => a.length(),
            None => 0,
        }
    }

    pub fn new() -> Monomorphizer {
        Monomorphizer {
            templates: Arena::new(TEMPLATE_REC, 64),
            params: Arena::new(PARAM_REC, 128),
            instances: Arena::new(INSTANCE_REC, 128),
            pool: BytePool::new(16384),
            concepts: ConceptTable::new(),
        }
    }

    pub fn record_instance(
        &mut self,
        mangled: &[u8],
        template_id: u32,
        origin: u32,
    ) -> Option<bool> {
        let instances = self.instances?;
        let pool = self.pool?;
        let mut buf = [0u8; 512];
        let mut i = 0usize;
        while i < instances.length() {
            let mut rec = [0u8; INSTANCE_REC];
            if !instances.get(i, &mut rec) {
                break;
            }
            let ml = Field::get32(&rec, 4) as usize;
            if ml == mangled.len() && ml <= buf.len() {
                let n = pool.read(Field::get32(&rec, 0) as usize, ml, &mut buf);
                if n == ml && &buf[..n] == mangled {
                    return Some(false);
                }
            }
            i += 1;
        }
        let mut pool = self.pool?;
        let mut instances = self.instances?;
        let off = pool.append(mangled)? as u32;
        let mut rec = [0u8; INSTANCE_REC];
        Field::put32(&mut rec, 0, off);
        Field::put32(&mut rec, 4, mangled.len() as u32);
        Field::put32(&mut rec, 8, template_id);
        Field::put32(&mut rec, 12, origin);
        instances.push(&rec)?;
        self.pool = Some(pool);
        self.instances = Some(instances);
        Some(true)
    }

    pub fn register_template(
        &mut self,
        name: &[u8],
        param_kinds: &[u8],
        param_names: &[&[u8]],
        body: &[u8],
        constraint: u32,
        origin: u32,
    ) -> Option<u32> {
        let mut pool = self.pool?;
        let mut params = self.params?;
        let mut templates = self.templates?;

        let param_start = params.length() as u32;
        let mut i = 0usize;
        while i < param_names.len() && i < param_kinds.len() {
            let p_off = pool.append(param_names[i])? as u32;
            let mut pr = [0u8; PARAM_REC];
            pr[0] = param_kinds[i];
            Field::put32(&mut pr, 4, p_off);
            Field::put32(&mut pr, 8, param_names[i].len() as u32);
            params.push(&pr)?;
            i += 1;
        }

        let name_off = pool.append(name)? as u32;
        let body_off = pool.append(body)? as u32;
        let mut rec = [0u8; TEMPLATE_REC];
        Field::put32(&mut rec, 0, name_off);
        Field::put32(&mut rec, 4, name.len() as u32);
        Field::put32(&mut rec, 8, param_start);
        Field::put32(&mut rec, 12, i as u32);
        Field::put32(&mut rec, 16, body_off);
        Field::put32(&mut rec, 20, body.len() as u32);
        Field::put32(&mut rec, 24, constraint);
        Field::put32(&mut rec, 28, origin);
        let id = templates.push(&rec)? as u32;

        self.pool = Some(pool);
        self.params = Some(params);
        self.templates = Some(templates);
        Some(id)
    }

    pub fn select_most_constrained(&self, name: &[u8]) -> Option<u32> {
        let templates = self.templates?;
        let pool = self.pool?;
        let mut best: Option<(u32, u32)> = None;
        let mut nb = [0u8; 256];
        let mut i = 0usize;
        while i < templates.length() {
            let mut rec = [0u8; TEMPLATE_REC];
            if !templates.get(i, &mut rec) {
                break;
            }
            let nl = Field::get32(&rec, 4) as usize;
            if nl == name.len() && nl <= nb.len() {
                let got = pool.read(Field::get32(&rec, 0) as usize, nl, &mut nb);
                if got == nl && &nb[..got] == name {
                    let c = Field::get32(&rec, 24);
                    match best {
                        None => best = Some((i as u32, c)),
                        Some((_, bc)) => {
                            if (bc == NO_CONSTRAINT && c != NO_CONSTRAINT)
                                || (self.concepts.subsumes(c, bc) && !self.concepts.subsumes(bc, c))
                            {
                                best = Some((i as u32, c));
                            }
                        }
                    }
                }
            }
            i += 1;
        }
        match best {
            Some((id, _)) => Some(id),
            None => None,
        }
    }

    pub fn template_count(&self) -> usize {
        match self.templates {
            Some(a) => a.length(),
            None => 0,
        }
    }
}
