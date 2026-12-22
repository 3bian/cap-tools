// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;
use cap_common::window::arena::{Arena, BytePool};

pub const CONSTRAINT_ATOMIC: u8 = 1;
pub const CONSTRAINT_AND: u8 = 2;
pub const CONSTRAINT_OR: u8 = 3;

const CONSTRAINT_REC: usize = 12;

const PARAM_REC: usize = 20;

const TEMPLATE_REC: usize = 32;

const INSTANCE_REC: usize = 16;

pub const PARAM_TYPE: u8 = 0;
pub const PARAM_CONST: u8 = 1;
pub const PARAM_TEMPLATE: u8 = 2;
pub const PARAM_PACK: u8 = 3;

pub const NO_CONSTRAINT: u32 = u32::MAX;

pub struct ConceptTable {
    nodes: Option<Arena>,
    names: Option<BytePool>,
}

impl ConceptTable {
    pub fn new() -> ConceptTable {
        ConceptTable {
            nodes: Arena::new(CONSTRAINT_REC, 64),
            names: BytePool::new(4096),
        }
    }

    pub fn finish(&mut self) {
        if let Some(mut a) = self.nodes {
            a.free();
            self.nodes = None;
        }
        if let Some(mut p) = self.names {
            p.free();
            self.names = None;
        }
    }

    pub fn atomic(&mut self, predicate: &[u8]) -> u32 {
        let mut pool = match self.names {
            Some(p) => p,
            None => return NO_CONSTRAINT,
        };
        let mut arena = match self.nodes {
            Some(a) => a,
            None => return NO_CONSTRAINT,
        };
        let off = match pool.append(predicate) {
            Some(o) => o as u32,
            None => return NO_CONSTRAINT,
        };
        let mut rec = [0u8; CONSTRAINT_REC];
        rec[0] = CONSTRAINT_ATOMIC;
        Field::put32(&mut rec, 4, off);
        Field::put32(&mut rec, 8, predicate.len() as u32);
        let id = match arena.push(&rec) {
            Some(i) => i as u32,
            None => NO_CONSTRAINT,
        };
        self.names = Some(pool);
        self.nodes = Some(arena);
        id
    }

    pub fn combine(&mut self, kind: u8, left: u32, right: u32) -> u32 {
        let mut arena = match self.nodes {
            Some(a) => a,
            None => return NO_CONSTRAINT,
        };
        let mut rec = [0u8; CONSTRAINT_REC];
        rec[0] = kind;
        Field::put32(&mut rec, 4, left);
        Field::put32(&mut rec, 8, right);
        let id = match arena.push(&rec) {
            Some(i) => i as u32,
            None => NO_CONSTRAINT,
        };
        self.nodes = Some(arena);
        id
    }

    pub fn subsumes(&self, a: u32, b: u32) -> bool {
        self.subsumes_depth(a, b, 0)
    }

    fn subsumes_depth(&self, a: u32, b: u32, depth: u32) -> bool {
        if a == NO_CONSTRAINT || b == NO_CONSTRAINT || depth > 32 {
            return false;
        }
        let arena = match self.nodes {
            Some(ar) => ar,
            None => return false,
        };
        let mut ra = [0u8; CONSTRAINT_REC];
        let mut rb = [0u8; CONSTRAINT_REC];
        if !arena.get(a as usize, &mut ra) || !arena.get(b as usize, &mut rb) {
            return false;
        }
        let ka = ra[0];
        let kb = rb[0];
        if kb == CONSTRAINT_AND {
            let l = Field::get32(&rb, 4);
            let r = Field::get32(&rb, 8);
            return self.subsumes_depth(a, l, depth + 1) && self.subsumes_depth(a, r, depth + 1);
        }
        if ka == CONSTRAINT_OR {
            let l = Field::get32(&ra, 4);
            let r = Field::get32(&ra, 8);
            return self.subsumes_depth(l, b, depth + 1) && self.subsumes_depth(r, b, depth + 1);
        }
        if kb == CONSTRAINT_OR {
            let l = Field::get32(&rb, 4);
            let r = Field::get32(&rb, 8);
            return self.subsumes_depth(a, l, depth + 1) || self.subsumes_depth(a, r, depth + 1);
        }
        if ka == CONSTRAINT_AND {
            let l = Field::get32(&ra, 4);
            let r = Field::get32(&ra, 8);
            return self.subsumes_depth(l, b, depth + 1) || self.subsumes_depth(r, b, depth + 1);
        }
        let pool = match self.names {
            Some(p) => p,
            None => return false,
        };
        let la = Field::get32(&ra, 8) as usize;
        let lb = Field::get32(&rb, 8) as usize;
        if la != lb || la > 512 {
            return false;
        }
        let mut ba = [0u8; 512];
        let mut bb = [0u8; 512];
        let na = pool.read(Field::get32(&ra, 4) as usize, la, &mut ba);
        let nb = pool.read(Field::get32(&rb, 4) as usize, lb, &mut bb);
        na == nb && ba[..na] == bb[..nb]
    }
}

pub struct Monomorphizer {
    templates: Option<Arena>,
    params: Option<Arena>,
    instances: Option<Arena>,
    pool: Option<BytePool>,
    pub concepts: ConceptTable,
}

impl Monomorphizer {
    pub fn new() -> Monomorphizer {
        Monomorphizer {
            templates: Arena::new(TEMPLATE_REC, 64),
            params: Arena::new(PARAM_REC, 128),
            instances: Arena::new(INSTANCE_REC, 128),
            pool: BytePool::new(16384),
            concepts: ConceptTable::new(),
        }
    }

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

    pub fn template_count(&self) -> usize {
        match self.templates {
            Some(a) => a.length(),
            None => 0,
        }
    }

    pub fn instance_count(&self) -> usize {
        match self.instances {
            Some(a) => a.length(),
            None => 0,
        }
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
}
