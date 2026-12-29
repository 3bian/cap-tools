// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[path = "fills.rs"]
pub(crate) mod fills;
#[path = "lease_analysis.rs"]
mod lease_analysis;
#[path = "lease_graph.rs"]
mod lease_graph;
#[path = "memory_leases.rs"]
mod memory_leases;
#[path = "prefix.rs"]
mod prefix;

use cap_common::facts::writer::Writer;
use cap_common::lisp::error::Error;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::text::names::Names;
use cap_common::text::number::decimal;
use cap_common::window::store::Store;

use crate::analyze::analyze::Check;
use crate::analyze::passes::lease::Lease;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{Shape, Ty, UNKNOWN};

const ASSIGN: u8 = 4;

const BORROW: u8 = 8;

const DEAD: u8 = 10;

const DEREF: u16 = u16::MAX;

const EDGE: usize = 16;

const FREE: u8 = 7;

const GLOBALS: usize = 1024;

const HOLDER: u8 = 1;

pub(crate) const INITIALIZES: u32 = 1;

const IS_GLOBAL: u8 = 8;

const IS_PARAM: u8 = 4;

const KINDS: [&[u8]; 15] = [
    b"nop", b"use", b"read", b"write", b"assign", b"uninit", b"move", b"free", b"borrow",
    b"subset", b"dead", b"return", b"param", b"through", b"out",
];

const LBITS: usize = LOCALS / 8;

const LITERAL: u32 = u32::MAX - 1;

const LOAN: usize = 20;

const LOANS: usize = 2048;

const LOCAL: usize = 48;

const LOCALS: usize = 4096;

const LOCAL_NAME: usize = 2 * NAME_BYTES + 1;

const LOOPS: usize = 64;

const MOVE: u8 = 6;

const NBITS: usize = LOANS / 8;

const NONE: u32 = u32::MAX;

const NOP: u8 = 0;

const ORIGIN: usize = NAME_BYTES + 1 + LOCAL_NAME;

const OUT: u8 = 14;

const OWN: u8 = 2;

const PARAM: u8 = 12;

const PART_BEYOND: u8 = 4;

const PART_POINTEE: u8 = 8;

const PART_TRACKED: u8 = 1;

const PART_VAGUE: u8 = 2;

const PATH: usize = 8;

const PLACE: usize = 40;

const POINT: usize = 24;

const READ: u8 = 2;

const RETURN: u8 = 11;

const SCOPE: usize = 2048;

const SUBSET: u8 = 9;

const TAGS: usize = 512;

const THROUGH: u8 = 13;

const TRACKED: u8 = 16;

const TRACKS: usize = 32;

const TRACK_DEPTH: u8 = 4;

const TRACK_FIELDS: u32 = 64;

const UNINIT: u8 = 5;

pub(crate) const UNREAD: u32 = 8;

const USE: u8 = 1;

const WRITE: u8 = 3;

#[derive(Clone, Copy)]
struct Frame {
    head: u32,
    exit: u32,
    scope: usize,
    temp: u32,
}

pub struct Leases {
    points: Store,
    edges: Store,
    places: Store,
    loans: Store,
    locals: Store,
    live: Store,
    moved: Store,
    freed: Store,
    uninit: Store,
    reach: Store,
    holders: Store,
    types: Store,
    scope: [(u32, u32); SCOPE],
    scope_count: usize,
    frames: [Frame; LOOPS],
    frame_count: usize,
    tags: [(u32, u32, usize); TAGS],
    tag_count: usize,
    globals: [(u32, u32); GLOBALS],
    global_count: usize,
    current: u32,
    exempt: u32,
    unread: u32,
    full: bool,
    reported: [(u8, u32); 64],
    reported_count: usize,
    vague: [u8; LBITS],
    loan_count: u32,
    local_count: u32,
    result: Ty,
    point_base: u64,
    loan_base: u64,
    errors: [(&'static [u8], u32, u32); 64],
    error_count: usize,
    function: [u8; NAME_BYTES],
    function_length: usize,
    names: Names,
    directory: [u8; 1024],
    directory_length: usize,
    tracks: [Track; TRACKS],
    track_count: usize,
    group: u32,
    nil_init: [bool; 64],
    guarded_by: [(u32, u32); 16],
    guarded_count: usize,
    last_init_local: u32,
    const_int: [u8; 512],
    const_fns: [([u8; 48], usize, u8); 1024],
    const_fn_count: usize,
}

#[derive(Clone, Copy)]
struct Loan {
    place: u32,
    mode: Lease,
    param: bool,
    origin: u32,
    point: u32,
    node: u32,
}

#[derive(Clone, Copy)]
struct Place {
    root: u32,
    length: usize,
    path: [u16; PATH],
    indexed: bool,
    key: u32,
    offset: u32,
    at: u8,
    group: u32,
    part: u8,
    parts: u8,
    part_depth: u8,
    part_flags: u8,
    collapsed: bool,
}

#[derive(Clone, Copy)]
struct Point {
    kind: u8,
    exempt: bool,
    unread: bool,
    a: u32,
    b: u32,
    node: u32,
    succ: u32,
    pred: u32,
}

#[derive(Clone, Copy)]
struct Track {
    root: u32,
    deref: bool,
    returns_written: bool,
    first: u32,
    count: u32,
    depth: u8,
}

impl Check {
    fn facts_rows(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        w: &mut Writer,
        unit: u64,
    ) -> Result<(), Error> {
        let pb = self.leases.point_base;
        let lb = self.leases.loan_base + 1;
        let count = self.leases.points.length() as u32;
        let mut i = 0;
        while i < count {
            let p = self.leases.point(system, i)?;
            let mut at = if p.node == NO_NODE { 0 } else { p.node };
            let mut n = nodes.get(system, at)?;
            while !crate::facts::Facts::describes(&n) && n.parent != NO_NODE {
                at = n.parent;
                n = nodes.get(system, at)?;
            }
            let node = n.id;
            w.row(system, b"lease_point").map_err(facts_error)?;
            w.u64(unit).map_err(facts_error)?;
            w.u64(pb + i as u64).map_err(facts_error)?;
            w.u64(node).map_err(facts_error)?;
            w.sym(KINDS[p.kind as usize % KINDS.len()])
                .map_err(facts_error)?;
            w.end(system).map_err(facts_error)?;
            let mut e = p.succ;
            while e != NONE {
                let mut eb = [0u8; EDGE];
                self.leases
                    .edges
                    .get(system, e as u64, &mut eb)
                    .map_err(window)?;
                if Field::get32(&eb, 0) == i {
                    w.row(system, b"cfg_edge").map_err(facts_error)?;
                    w.u64(unit).map_err(facts_error)?;
                    w.u64(pb + i as u64).map_err(facts_error)?;
                    w.u64(pb + Field::get32(&eb, 4) as u64)
                        .map_err(facts_error)?;
                    w.end(system).map_err(facts_error)?;
                }
                e = Field::get32(&eb, 8);
            }
            let mut origin = [0u8; ORIGIN];
            match p.kind {
                BORROW | PARAM => {
                    let loan = self.leases.loan(system, p.a)?;
                    if loan.origin != NONE {
                        let n = self.origin_name(system, loan.origin, &mut origin)?;
                        w.row(system, b"loan_issued_at").map_err(facts_error)?;
                        w.u64(unit).map_err(facts_error)?;
                        w.str(&origin[..n]).map_err(facts_error)?;
                        w.u64(lb + p.a as u64).map_err(facts_error)?;
                        w.u64(pb + i as u64).map_err(facts_error)?;
                        w.end(system).map_err(facts_error)?;
                    }
                }
                SUBSET if p.a != NONE && p.b != NONE => {
                    let n = self.origin_name(system, p.a, &mut origin)?;
                    let mut sup = [0u8; ORIGIN];
                    let m = self.origin_name(system, p.b, &mut sup)?;
                    w.row(system, b"subset_base").map_err(facts_error)?;
                    w.u64(unit).map_err(facts_error)?;
                    w.str(&origin[..n]).map_err(facts_error)?;
                    w.str(&sup[..m]).map_err(facts_error)?;
                    w.u64(pb + i as u64).map_err(facts_error)?;
                    w.end(system).map_err(facts_error)?;
                }
                _ => {}
            }
            let mut l = 0;
            while l < self.leases.loan_count {
                let loan = self.leases.loan(system, l)?;
                let place = self.leases.place(system, loan.place)?;
                if p.kind == ASSIGN && place.root == p.a && place.through_deref() {
                    w.row(system, b"loan_killed_at").map_err(facts_error)?;
                    w.u64(unit).map_err(facts_error)?;
                    w.u64(lb + l as u64).map_err(facts_error)?;
                    w.u64(pb + i as u64).map_err(facts_error)?;
                    w.end(system).map_err(facts_error)?;
                }
                if !loan.param && self.invalidates(system, &p, &loan, &place)? {
                    w.row(system, b"loan_invalidated_at").map_err(facts_error)?;
                    w.u64(unit).map_err(facts_error)?;
                    w.u64(pb + i as u64).map_err(facts_error)?;
                    w.u64(lb + l as u64).map_err(facts_error)?;
                    w.end(system).map_err(facts_error)?;
                }
                l += 1;
            }
            let mut live = [0u8; LBITS];
            self.leases
                .live
                .get(system, i as u64, &mut live)
                .map_err(window)?;
            let mut h = 0;
            while h < self.leases.local_count {
                if bit(&live, h) && self.leases.local_flags(system, h)? & HOLDER != 0 {
                    let n = self.origin_name(system, h, &mut origin)?;
                    w.row(system, b"region_live_at").map_err(facts_error)?;
                    w.u64(unit).map_err(facts_error)?;
                    w.str(&origin[..n]).map_err(facts_error)?;
                    w.u64(pb + i as u64).map_err(facts_error)?;
                    w.end(system).map_err(facts_error)?;
                }
                h += 1;
            }
            i += 1;
        }
        let mut k = 0;
        while k < self.leases.error_count {
            let (code, loan, point) = self.leases.errors[k];
            w.row(system, b"lease_error").map_err(facts_error)?;
            w.u64(unit).map_err(facts_error)?;
            w.sym(code).map_err(facts_error)?;
            w.u64(if loan == NONE { 0 } else { lb + loan as u64 })
                .map_err(facts_error)?;
            w.u64(pb + point as u64).map_err(facts_error)?;
            w.end(system).map_err(facts_error)?;
            k += 1;
        }
        Ok(())
    }

    fn invalidates(
        &mut self,
        system: &mut System,
        p: &Point,
        loan: &Loan,
        place: &Place,
    ) -> Result<bool, Error> {
        Ok(match p.kind {
            READ => loan.mode == Lease::Write && self.leases.place(system, p.a)?.overlaps(place),
            WRITE => self.leases.place(system, p.a)?.written_over(place),
            MOVE | FREE | DEAD => p.a == place.root,
            BORROW => {
                let b = self.leases.loan(system, p.a)?;
                let other = self.leases.place(system, b.place)?;
                other.overlaps(place) && loan.mode.conflicts(b.mode)
            }
            _ => false,
        })
    }

    fn origin_name(
        &mut self,
        system: &mut System,
        l: u32,
        out: &mut [u8; ORIGIN],
    ) -> Result<usize, Error> {
        let f = self.leases.function_length;
        out[..f].copy_from_slice(&self.leases.function[..f]);
        out[f] = b'/';
        let mut name = [0u8; LOCAL_NAME];
        let n = self.leases.local_name(system, l, &mut name)?;
        if n > 0 {
            out[f + 1..f + 1 + n].copy_from_slice(&name[..n]);
            return Ok(f + 1 + n);
        }
        out[f + 1] = b'~';
        Ok(f + 2 + decimal(l as u64, &mut out[f + 2..]))
    }

    fn write_facts(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let mut f = match self.facts.take() {
            Some(f) => f,
            None => return Ok(()),
        };
        let unit = f.unit;
        let r = self.facts_rows(system, nodes, &mut f.writer, unit);
        self.facts = Some(f);
        r
    }
}

impl Leases {
    fn add_loan(&mut self, system: &mut System, loan: &Loan) -> Result<u32, Error> {
        if self.loan_count as usize == LOANS {
            self.full = true;
            return Ok(NONE);
        }
        let mut b = [0u8; LOAN];
        Field::put32(&mut b, 0, loan.place);
        b[4] = loan.mode.number();
        b[5] = loan.param as u8;
        Field::put32(&mut b, 8, loan.origin);
        Field::put32(&mut b, 12, loan.point);
        Field::put32(&mut b, 16, loan.node);
        self.loans.add(system, &b).map_err(window)?;
        self.loan_count += 1;
        Ok(self.loan_count - 1)
    }

    fn add_place(&mut self, system: &mut System, p: &Place) -> Result<u32, Error> {
        let mut b = [0u8; PLACE];
        p.write(&mut b);
        Ok(self.places.add(system, &b).map_err(window)? as u32)
    }

    fn assign_parts(&mut self, system: &mut System, root: u32, node: u32) -> Result<(), Error> {
        if let Some(t) = self.track_of(root) {
            let mut l = t.first;
            while l < t.first + t.count {
                self.emit(system, ASSIGN, l, 0, node)?;
                l += 1;
            }
        }
        Ok(())
    }

    fn bind(&mut self, system: &mut System, name: &[u8], l: u32) -> Result<(), Error> {
        if self.scope_count == SCOPE {
            self.full = true;
            return Ok(());
        }
        let id = self.intern(system, name)?;
        self.scope[self.scope_count] = (id, l);
        self.scope_count += 1;
        Ok(())
    }

    pub fn clear_types(&mut self) {
        self.types.truncate(0);
    }

    fn detached(
        &mut self,
        system: &mut System,
        kind: u8,
        a: u32,
        b: u32,
        node: u32,
    ) -> Result<u32, Error> {
        let p = Point {
            kind,
            exempt: self.exempt > 0,
            unread: self.unread > 0,
            a,
            b,
            node,
            succ: NONE,
            pred: NONE,
        };
        let mut r = [0u8; POINT];
        p.write(&mut r);
        Ok(self.points.add(system, &r).map_err(window)? as u32)
    }

    fn edge(&mut self, system: &mut System, from: u32, to: u32) -> Result<(), Error> {
        if from == NONE || to == NONE {
            return Ok(());
        }
        let mut f = self.point(system, from)?;
        let index = self.edges.length() as u32;
        let mut e = [0u8; EDGE];
        Field::put32(&mut e, 0, from);
        Field::put32(&mut e, 4, to);
        Field::put32(&mut e, 8, f.succ);
        Field::put32(&mut e, 12, self.point(system, to)?.pred);
        self.edges.add(system, &e).map_err(window)?;
        f.succ = index;
        self.set_point(system, from, &f)?;
        let mut t = self.point(system, to)?;
        t.pred = index;
        self.set_point(system, to, &t)
    }

    fn emit(
        &mut self,
        system: &mut System,
        kind: u8,
        a: u32,
        b: u32,
        node: u32,
    ) -> Result<u32, Error> {
        let p = self.detached(system, kind, a, b, node)?;
        let c = self.current;
        self.edge(system, c, p)?;
        self.current = p;
        self.fields_of(system, kind, a, node)?;
        Ok(p)
    }

    fn fields_of(&mut self, system: &mut System, kind: u8, a: u32, node: u32) -> Result<(), Error> {
        if self.track_count == 0 || a == NONE {
            return Ok(());
        }
        let (root, place, read_slice) = match kind {
            READ | WRITE => {
                let place = self.place(system, a)?;
                (place.root, Some(place), false)
            }
            BORROW => {
                let loan = self.loan(system, a)?;
                let place = self.place(system, loan.place)?;
                let slice = loan.mode != Lease::Write && place.indexed;
                (place.root, Some(place), slice)
            }
            ASSIGN | UNINIT => (a, None, false),
            _ => return Ok(()),
        };
        let t = match self.track_of(root) {
            Some(t) if t.deref || kind != BORROW || read_slice => t,
            _ => return Ok(()),
        };
        let (from, count, whole) = match place {
            None if t.deref => return Ok(()),
            None => (0, t.count, true),
            Some(p) => {
                if t.deref && p.length > 0 && p.path[0] != DEREF {
                    return Ok(());
                }
                if t.deref && p.length == 0 {
                    if kind == WRITE {
                        return Ok(());
                    }
                    (0, t.count, true)
                } else if p.part_flags & PART_TRACKED != 0 {
                    (
                        p.part as u32,
                        p.parts as u32,
                        p.part_flags & (PART_VAGUE | PART_BEYOND) == 0,
                    )
                } else {
                    (0, t.count, p.length == t.deref as usize && !p.indexed)
                }
            }
        };
        let what = match kind {
            READ | BORROW => READ,
            WRITE if whole => ASSIGN,
            WRITE => {
                self.vaguely(t.first + from, count);
                return Ok(());
            }
            other => other,
        };
        let mut l = t.first + from;
        while l < t.first + from + count {
            let target = if what == READ {
                self.add_place(system, &Place::new(l))?
            } else {
                l
            };
            let p = self.detached(system, what, target, 0, node)?;
            let c = self.current;
            self.edge(system, c, p)?;
            self.current = p;
            l += 1;
        }
        Ok(())
    }

    fn find(&mut self, system: &mut System, name: &[u8]) -> Result<u32, Error> {
        let id = self.interned(system, name)?;
        if id == NONE {
            return Ok(NONE);
        }
        let mut i = self.scope_count;
        while i > 0 {
            i -= 1;
            if self.scope[i].0 == id {
                return Ok(self.scope[i].1);
            }
        }
        Ok(NONE)
    }

    pub fn finish(&mut self, system: &mut System) {
        self.points.finish(system);
        self.names.finish(system);
        self.edges.finish(system);
        self.places.finish(system);
        self.loans.finish(system);
        self.locals.finish(system);
        self.live.finish(system);
        self.moved.finish(system);
        self.freed.finish(system);
        self.uninit.finish(system);
        self.reach.finish(system);
        self.holders.finish(system);
        self.types.finish(system);
    }

    fn intern(&mut self, system: &mut System, name: &[u8]) -> Result<u32, Error> {
        if name.is_empty() {
            return Ok(NONE);
        }
        let n = self
            .names
            .add(system, &self.directory[..self.directory_length], name)
            .map_err(window)?;
        Ok(n.index)
    }

    fn interned(&mut self, system: &mut System, name: &[u8]) -> Result<u32, Error> {
        if name.is_empty() {
            return Ok(NONE);
        }
        match self.names.find(system, name).map_err(window)? {
            Some(n) => Ok(n.index),
            None => Ok(NONE),
        }
    }

    fn kill_scope(&mut self, system: &mut System, mark: usize, node: u32) -> Result<(), Error> {
        let mut i = self.scope_count;
        while i > mark {
            i -= 1;
            let l = self.scope[i].1;
            if l != NONE {
                self.emit(system, DEAD, l, 0, node)?;
            }
        }
        Ok(())
    }

    fn loan(&mut self, system: &mut System, l: u32) -> Result<Loan, Error> {
        let mut b = [0u8; LOAN];
        self.loans.get(system, l as u64, &mut b).map_err(window)?;
        Ok(Loan {
            place: Field::get32(&b, 0),
            mode: Lease::from_number(b[4]),
            param: b[5] != 0,
            origin: Field::get32(&b, 8),
            point: Field::get32(&b, 12),
            node: Field::get32(&b, 16),
        })
    }

    fn local(
        &mut self,
        system: &mut System,
        name: &[u8],
        ty: Ty,
        flags: u8,
        node: u32,
    ) -> Result<u32, Error> {
        if self.local_count as usize == LOCALS {
            self.full = true;
            return Ok(NONE);
        }
        let mut b = [0u8; LOCAL];
        Field::put32(&mut b, 0, ty);
        b[4] = flags;
        Field::put32(&mut b, 8, node);
        let id = self.intern(system, name)?;
        Field::put32(&mut b, 12, id);
        self.locals.add(system, &b).map_err(window)?;
        self.local_count += 1;
        Ok(self.local_count - 1)
    }

    fn local_flags(&mut self, system: &mut System, l: u32) -> Result<u8, Error> {
        if l == NONE {
            return Ok(0);
        }
        let mut b = [0u8; LOCAL];
        self.locals.get(system, l as u64, &mut b).map_err(window)?;
        Ok(b[4])
    }

    fn local_name(
        &mut self,
        system: &mut System,
        l: u32,
        out: &mut [u8; LOCAL_NAME],
    ) -> Result<usize, Error> {
        let mut b = [0u8; LOCAL];
        self.locals.get(system, l as u64, &mut b).map_err(window)?;
        let id = Field::get32(&b, 12);
        if id == NONE {
            return Ok(0);
        }
        let n = self
            .names
            .get(system, cap_common::text::name::Name { index: id }, out)
            .map_err(window)?;
        Ok(n.min(LOCAL_NAME))
    }

    fn local_type(&mut self, system: &mut System, l: u32) -> Result<Ty, Error> {
        if l == NONE {
            return Ok(UNKNOWN);
        }
        let mut b = [0u8; LOCAL];
        self.locals.get(system, l as u64, &mut b).map_err(window)?;
        Ok(Field::get32(&b, 0))
    }

    pub fn lookup_const_fn(&self, name: &[u8]) -> u8 {
        if name.is_empty() || name.len() > 48 {
            return 0;
        }
        let mut i = 0;
        while i < self.const_fn_count {
            if self.const_fns[i].1 == name.len() && &self.const_fns[i].0[..name.len()] == name {
                return self.const_fns[i].2;
            }
            i += 1;
        }
        0
    }

    pub(crate) fn name_of(
        &mut self,
        system: &mut System,
        id: u32,
        out: &mut [u8; NAME_BYTES],
    ) -> Result<usize, Error> {
        if id == NONE {
            return Ok(0);
        }
        let n = self
            .names
            .get(system, cap_common::text::name::Name { index: id }, out)
            .map_err(window)?;
        Ok(n.min(NAME_BYTES))
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<Leases, Error> {
        let mut d = [0u8; 1024];
        let dl = directory.len().min(1024);
        d[..dl].copy_from_slice(&directory[..dl]);
        Ok(Leases {
            points: Store::new(system, directory, POINT, 2).map_err(window)?,
            edges: Store::new(system, directory, EDGE, 2).map_err(window)?,
            places: Store::new(system, directory, PLACE, 2).map_err(window)?,
            loans: Store::new(system, directory, LOAN, 2).map_err(window)?,
            locals: Store::new(system, directory, LOCAL, 2).map_err(window)?,
            live: Store::new(system, directory, LBITS, 2).map_err(window)?,
            moved: Store::new(system, directory, LBITS, 2).map_err(window)?,
            freed: Store::new(system, directory, LBITS, 2).map_err(window)?,
            uninit: Store::new(system, directory, LBITS, 2).map_err(window)?,
            reach: Store::new(system, directory, NBITS, 2).map_err(window)?,
            holders: Store::new(system, directory, LBITS, 2).map_err(window)?,
            types: Store::new(system, directory, 4, 2).map_err(window)?,
            scope: [(NONE, 0); SCOPE],
            scope_count: 0,
            frames: [Frame {
                head: NONE,
                exit: NONE,
                scope: 0,
                temp: NONE,
            }; LOOPS],
            frame_count: 0,
            tags: [(NONE, 0, 0); TAGS],
            tag_count: 0,
            globals: [(NONE, 0); GLOBALS],
            global_count: 0,
            current: NONE,
            exempt: 0,
            unread: 0,
            full: false,
            reported: [(0, 0); 64],
            reported_count: 0,
            vague: [0; LBITS],
            loan_count: 0,
            local_count: 0,
            result: UNKNOWN,
            point_base: 0,
            loan_base: 0,
            errors: [(b"", 0, 0); 64],
            error_count: 0,
            function: [0; NAME_BYTES],
            function_length: 0,
            names: Names::new(system, directory, 2).map_err(window)?,
            directory: d,
            directory_length: dl,
            tracks: [Track {
                root: NONE,
                deref: false,
                returns_written: false,
                first: 0,
                count: 0,
                depth: 0,
            }; TRACKS],
            track_count: 0,
            group: NONE,
            nil_init: [false; 64],
            guarded_by: [(NONE, NONE); 16],
            guarded_count: 0,
            last_init_local: NONE,
            const_int: [0; 512],
            const_fns: [([0; 48], 0, 0); 1024],
            const_fn_count: 0,
        })
    }

    pub fn note(&mut self, system: &mut System, index: u32, ty: Ty) -> Result<(), Error> {
        let filler = UNKNOWN.to_le_bytes();
        while self.types.length() <= index as u64 {
            self.types.add(system, &filler).map_err(window)?;
        }
        self.types
            .set(system, index as u64, &ty.to_le_bytes())
            .map_err(window)
    }

    pub fn note_const_fn(&mut self, name: &[u8], kind: u8) {
        if name.is_empty() || name.len() > 48 || kind == 0 {
            return;
        }
        let mut i = 0;
        while i < self.const_fn_count {
            if self.const_fns[i].1 == name.len() && &self.const_fns[i].0[..name.len()] == name {
                self.const_fns[i].2 = kind;
                return;
            }
            i += 1;
        }
        if self.const_fn_count < self.const_fns.len() {
            let idx = self.const_fn_count;
            self.const_fns[idx].0[..name.len()].copy_from_slice(name);
            self.const_fns[idx].1 = name.len();
            self.const_fns[idx].2 = kind;
            self.const_fn_count += 1;
        }
    }

    fn noted(&mut self, code: &'static [u8], loan: u32, point: u32) {
        if self.error_count < self.errors.len() {
            self.errors[self.error_count] = (code, loan, point);
            self.error_count += 1;
        }
    }

    fn once(&mut self, code: u8, key: u32) -> bool {
        if self.seen(code, key) {
            return false;
        }
        if self.reported_count < self.reported.len() {
            self.reported[self.reported_count] = (code, key);
            self.reported_count += 1;
        }
        true
    }

    fn part_deref(&self, place: &mut Place) {
        if place.part_flags & PART_POINTEE != 0 && place.length == 0 {
            place.part_flags &= !PART_POINTEE;
        } else {
            place.part_flags |= PART_BEYOND;
        }
    }

    fn part_locals(
        &mut self,
        system: &mut System,
        types: &mut crate::types::types::Types,
        ty: Ty,
        depth: u8,
        name: &mut [u8; LOCAL_NAME],
        length: usize,
    ) -> Result<bool, Error> {
        let info = if depth == 0 || ty == UNKNOWN {
            None
        } else {
            Some(types.info(system, ty)?)
        };
        match info {
            Some(info) if info.shape == Shape::Record => {
                let mut i = 0;
                while i < info.fields {
                    let f = types.field(system, info.first + i as u64)?;
                    let mut fname = [0u8; NAME_BYTES];
                    let fl = types.field_name(system, &f, &mut fname)?;
                    let at = append(name, length, b".");
                    let at = append(name, at, &fname[..fl]);
                    if !self.part_locals(system, types, f.ty, depth - 1, name, at)? {
                        return Ok(false);
                    }
                    i += 1;
                }
                Ok(true)
            }
            Some(info) if info.shape == Shape::Array => {
                let mut k = 0;
                while k < info.count {
                    let mut d = [0u8; 20];
                    let dl = decimal(k, &mut d);
                    let at = append(name, length, b"[");
                    let at = append(name, at, &d[..dl]);
                    let at = append(name, at, b"]");
                    if !self.part_locals(system, types, info.element, depth - 1, name, at)? {
                        return Ok(false);
                    }
                    k += 1;
                }
                Ok(true)
            }
            _ => Ok(self.local(system, &name[..length], ty, 0, NO_NODE)? != NONE),
        }
    }

    fn part_start(&self, place: &mut Place) {
        if let Some(t) = self.track_of(place.root) {
            place.part = 0;
            place.parts = t.count as u8;
            place.part_depth = t.depth;
            place.part_flags = PART_TRACKED | if t.deref { PART_POINTEE } else { 0 };
        }
    }

    fn part_step(
        &self,
        system: &mut System,
        types: &mut crate::types::types::Types,
        place: &mut Place,
        whole: Ty,
        field: Option<u64>,
        element: Option<u128>,
    ) -> Result<(), Error> {
        let flags = place.part_flags;
        if flags & PART_TRACKED == 0 || flags & (PART_VAGUE | PART_BEYOND) != 0 {
            return Ok(());
        }
        if place.part_depth == 0 || whole == UNKNOWN || flags & PART_POINTEE != 0 {
            place.part_flags |= PART_BEYOND;
            return Ok(());
        }
        let below = place.part_depth - 1;
        let info = types.info(system, whole)?;
        let (before, size) = match (info.shape, field) {
            (Shape::Record, Some(f)) if f < info.fields as u64 => {
                let mut before = 0u32;
                let mut i = 0;
                while i < f {
                    let ty = types.field(system, info.first + i)?.ty;
                    before += leaves(system, types, ty, below)?.unwrap_or(0);
                    i += 1;
                }
                let ty = types.field(system, info.first + f)?.ty;
                (before, leaves(system, types, ty, below)?.unwrap_or(0))
            }
            (Shape::Union, Some(_)) => {
                return Ok(());
            }
            (Shape::Array, None) => match element {
                Some(k) if k < info.count as u128 => {
                    let one = leaves(system, types, info.element, below)?.unwrap_or(0);
                    (one * k as u32, one)
                }
                _ => {
                    place.part_flags |= PART_VAGUE;
                    return Ok(());
                }
            },
            _ => {
                place.part_flags |= PART_BEYOND;
                return Ok(());
            }
        };
        place.part += before as u8;
        place.parts = size as u8;
        place.part_depth = below;
        Ok(())
    }

    fn place(&mut self, system: &mut System, id: u32) -> Result<Place, Error> {
        let mut b = [0u8; PLACE];
        self.places.get(system, id as u64, &mut b).map_err(window)?;
        Ok(Place::read(&b))
    }

    fn point(&mut self, system: &mut System, p: u32) -> Result<Point, Error> {
        let mut b = [0u8; POINT];
        self.points.get(system, p as u64, &mut b).map_err(window)?;
        Ok(Point::read(&b))
    }

    fn pointee_field_run(
        &self,
        system: &mut System,
        types: &mut crate::types::types::Types,
        root: u32,
        pointee: Ty,
        field: u64,
    ) -> Result<Option<(u32, u32)>, Error> {
        let t = match self.track_of(root) {
            Some(t) if t.deref => t,
            _ => return Ok(None),
        };
        let mut place = Place::new(root);
        self.part_start(&mut place);
        self.part_deref(&mut place);
        self.part_step(system, types, &mut place, pointee, Some(field), None)?;
        if place.part_flags & PART_TRACKED == 0
            || place.part_flags & (PART_VAGUE | PART_BEYOND) != 0
            || place.parts == 0
        {
            return Ok(None);
        }
        Ok(Some((t.first + place.part as u32, place.parts as u32)))
    }

    fn reset(&mut self) {
        self.points.truncate(0);
        self.edges.truncate(0);
        self.places.truncate(0);
        self.loans.truncate(0);
        self.locals.truncate(0);
        self.live.truncate(0);
        self.moved.truncate(0);
        self.freed.truncate(0);
        self.uninit.truncate(0);
        self.reach.truncate(0);
        self.holders.truncate(0);
        self.scope_count = 0;
        self.frame_count = 0;
        self.tag_count = 0;
        self.global_count = 0;
        self.current = NONE;
        self.exempt = 0;
        self.unread = 0;
        self.full = false;
        self.reported_count = 0;
        self.vague = [0; LBITS];
        self.loan_count = 0;
        self.local_count = 0;
        self.track_count = 0;
        self.error_count = 0;
        self.nil_init = [false; 64];
        self.guarded_count = 0;
        self.last_init_local = NONE;
        self.const_int = [0; 512];
    }

    fn seen(&self, code: u8, key: u32) -> bool {
        let mut i = 0;
        while i < self.reported_count {
            if self.reported[i] == (code, key) {
                return true;
            }
            i += 1;
        }
        false
    }

    fn set_loan_point(&mut self, system: &mut System, l: u32, point: u32) -> Result<(), Error> {
        let mut b = [0u8; LOAN];
        self.loans.get(system, l as u64, &mut b).map_err(window)?;
        Field::put32(&mut b, 12, point);
        self.loans.set(system, l as u64, &b).map_err(window)
    }

    fn set_point(&mut self, system: &mut System, p: u32, point: &Point) -> Result<(), Error> {
        let mut b = [0u8; POINT];
        point.write(&mut b);
        self.points.set(system, p as u64, &b).map_err(window)
    }

    fn temp(&mut self, system: &mut System, node: u32) -> Result<u32, Error> {
        self.local(system, b"", UNKNOWN, HOLDER, node)
    }

    fn track(
        &mut self,
        system: &mut System,
        types: &mut crate::types::types::Types,
        l: u32,
        name: &[u8],
        ty: Ty,
        deref: bool,
    ) -> Result<bool, Error> {
        if l == NONE || ty == UNKNOWN || self.track_count == TRACKS {
            return Ok(false);
        }
        let shape = types.info(system, ty)?.shape;
        let whole = shape != Shape::Record && shape != Shape::Array;
        if whole && !deref {
            return Ok(false);
        }
        let mut depth = TRACK_DEPTH;
        let mut count = None;
        while depth > 0 && count.is_none() {
            if let Some(n) = leaves(system, types, ty, depth)?
                && (self.local_count + n <= (LOCALS / 2) as u32
                    || depth == 1 && shape == Shape::Record)
            {
                count = Some(n);
            } else {
                depth -= 1;
            }
        }
        let count = match count {
            Some(n) => n,
            None => return Ok(false),
        };
        let first = self.local_count;
        let mut n = [0u8; LOCAL_NAME];
        let nl = append(&mut n, 0, if whole { b"*" } else { b"" });
        let nl = append(&mut n, nl, &name[..name.len().min(NAME_BYTES)]);
        if !self.part_locals(system, types, ty, depth, &mut n, nl)? {
            return Ok(false);
        }
        self.tracks[self.track_count] = Track {
            root: l,
            deref,
            returns_written: false,
            first,
            count,
            depth,
        };
        self.track_count += 1;
        let mut b = [0u8; LOCAL];
        self.locals.get(system, l as u64, &mut b).map_err(window)?;
        b[4] |= TRACKED;
        self.locals.set(system, l as u64, &b).map_err(window)?;
        Ok(true)
    }

    fn track_of(&self, root: u32) -> Option<Track> {
        let mut k = 0;
        while k < self.track_count {
            if self.tracks[k].root == root {
                return Some(self.tracks[k]);
            }
            k += 1;
        }
        None
    }

    fn track_root(&self, l: u32) -> u32 {
        let mut k = 0;
        while k < self.track_count {
            let t = self.tracks[k];
            if l >= t.first && l < t.first + t.count {
                return t.root;
            }
            k += 1;
        }
        l
    }

    pub(crate) fn type_at(&mut self, system: &mut System, index: u32) -> Result<Ty, Error> {
        if index == NO_NODE || index as u64 >= self.types.length() {
            return Ok(UNKNOWN);
        }
        let mut b = [0u8; 4];
        self.types
            .get(system, index as u64, &mut b)
            .map_err(window)?;
        Ok(u32::from_le_bytes(b))
    }

    fn vaguely(&mut self, first: u32, count: u32) {
        let mut l = first;
        while l < first + count && (l as usize) < LOCALS {
            set_bit(&mut self.vague, l);
            l += 1;
        }
    }

    fn vaguely_root(&mut self, root: u32) {
        if let Some(t) = self.track_of(root) {
            self.vaguely(t.first, t.count);
        }
    }

    fn zeros(&mut self, store_kind: u8, system: &mut System, count: u32) -> Result<(), Error> {
        let lz = [0u8; LBITS];
        let nz = [0u8; NBITS];
        let mut i = 0;
        while i < count {
            match store_kind {
                0 => self.live.add(system, &lz),
                1 => self.moved.add(system, &lz),
                2 => self.freed.add(system, &lz),
                3 => self.uninit.add(system, &lz),
                4 => self.reach.add(system, &nz),
                _ => self.holders.add(system, &lz),
            }
            .map_err(window)?;
            i += 1;
        }
        Ok(())
    }
}

impl Place {
    fn distinct_elements(&self, other: &Place) -> bool {
        self.key != NONE
            && self.group != NONE
            && self.key == other.key
            && self.group == other.group
            && self.at == other.at
            && self.offset != other.offset
            && self.length >= self.at as usize
            && other.length >= self.at as usize
    }

    fn new(root: u32) -> Place {
        Place {
            root,
            length: 0,
            path: [0; PATH],
            indexed: false,
            key: NONE,
            offset: 0,
            at: 0,
            group: NONE,
            part: 0,
            parts: 0,
            part_depth: 0,
            part_flags: 0,
            collapsed: false,
        }
    }

    fn overlaps(&self, other: &Place) -> bool {
        if self.root != other.root || self.root == NONE {
            return false;
        }
        let n = if self.length < other.length {
            self.length
        } else {
            other.length
        };
        let mut i = 0;
        while i < n {
            if self.path[i] != other.path[i] {
                return false;
            }
            i += 1;
        }
        !self.distinct_elements(other)
    }

    fn push(&mut self, c: u16) {
        if self.length < PATH {
            self.path[self.length] = c;
            self.length += 1;
        }
    }

    fn read(b: &[u8; PLACE]) -> Place {
        let mut p = Place::new(Field::get32(b, 0));
        p.length = b[4] as usize;
        p.indexed = b[5] != 0;
        p.key = Field::get32(b, 24);
        p.offset = Field::get32(b, 28);
        p.group = Field::get32(b, 32);
        p.at = b[36];
        p.part = b[6];
        p.parts = b[7];
        p.part_depth = b[37];
        p.part_flags = b[38];
        p.collapsed = b[39] != 0;
        let mut i = 0;
        while i < PATH {
            p.path[i] = u16::from_le_bytes([b[8 + 2 * i], b[9 + 2 * i]]);
            i += 1;
        }
        p
    }

    fn through_deref(&self) -> bool {
        let mut i = 0;
        while i < self.length {
            if self.path[i] == DEREF {
                return true;
            }
            i += 1;
        }
        false
    }

    fn write(&self, b: &mut [u8; PLACE]) {
        Field::put32(b, 0, self.root);
        b[4] = self.length as u8;
        b[5] = self.indexed as u8;
        Field::put32(b, 24, self.key);
        Field::put32(b, 28, self.offset);
        Field::put32(b, 32, self.group);
        b[36] = self.at;
        b[6] = self.part;
        b[7] = self.parts;
        b[37] = self.part_depth;
        b[38] = self.part_flags;
        b[39] = self.collapsed as u8;
        let mut i = 0;
        while i < PATH {
            b[8 + 2 * i..10 + 2 * i].copy_from_slice(&self.path[i].to_le_bytes());
            i += 1;
        }
    }

    fn written_over(&self, other: &Place) -> bool {
        if !self.overlaps(other) {
            return false;
        }
        let mut i = self.length;
        while i < other.length {
            if other.path[i] == DEREF {
                return false;
            }
            i += 1;
        }
        true
    }
}

impl Point {
    fn read(b: &[u8; POINT]) -> Point {
        Point {
            kind: b[0],
            exempt: b[1] != 0,
            unread: b[2] != 0,
            a: Field::get32(b, 4),
            b: Field::get32(b, 8),
            node: Field::get32(b, 12),
            succ: Field::get32(b, 16),
            pred: Field::get32(b, 20),
        }
    }

    fn write(&self, b: &mut [u8; POINT]) {
        b[0] = self.kind;
        b[1] = self.exempt as u8;
        b[2] = self.unread as u8;
        Field::put32(b, 4, self.a);
        Field::put32(b, 8, self.b);
        Field::put32(b, 12, self.node);
        Field::put32(b, 16, self.succ);
        Field::put32(b, 20, self.pred);
    }
}

fn append(name: &mut [u8; LOCAL_NAME], length: usize, text: &[u8]) -> usize {
    let n = text.len().min(LOCAL_NAME - length);
    name[length..length + n].copy_from_slice(&text[..n]);
    length + n
}

fn bit(set: &[u8], i: u32) -> bool {
    set[(i / 8) as usize] & (1 << (i % 8)) != 0
}

fn clear_bit(set: &mut [u8], i: u32) {
    set[(i / 8) as usize] &= !(1 << (i % 8));
}

fn facts_error(e: cap_common::facts::error::Error) -> Error {
    match e {
        cap_common::facts::error::Error::Lisp(l) => l,
        _ => Error::BadToken,
    }
}

fn flag(system: &mut System, nodes: &mut Nodes, at: u32, key: &[u8]) -> Result<bool, Error> {
    let ty = nodes.get(system, at)?.next;
    if ty == NO_NODE {
        return Ok(false);
    }
    let map = nodes.get(system, ty)?.next;
    if map == NO_NODE || !crate::shape::shape::is_map(&nodes.get(system, map)?) {
        return Ok(false);
    }
    let mut v = [0u8; NAME_BYTES];
    Ok(
        match crate::shape::shape::attr_text(system, nodes, map, key, &mut v)? {
            Some(4) => &v[..4] == b"true",
            _ => false,
        },
    )
}

pub(crate) fn initializes(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<bool, Error> {
    flag(system, nodes, at, b":initializes")
}

pub(crate) fn keyed_pointer(
    system: &mut System,
    types: &mut crate::types::types::Types,
    ty: Ty,
    write: bool,
) -> Result<bool, Error> {
    let info = types.info(system, ty)?;
    if !(info.shape == Shape::Ptr
        || info.shape == Shape::Lease && (!write || info.mode == crate::types::info::WRITE))
    {
        return Ok(false);
    }
    let pointee = types.info(system, info.element)?;
    Ok(pointee.sized && pointee.shape != Shape::Unit && pointee.shape != Shape::Never)
}

fn leaves(
    system: &mut System,
    types: &mut crate::types::types::Types,
    ty: Ty,
    depth: u8,
) -> Result<Option<u32>, Error> {
    if depth == 0 || ty == UNKNOWN {
        return Ok(Some(1));
    }
    let info = types.info(system, ty)?;
    match info.shape {
        Shape::Record => {
            let mut n = 0u32;
            let mut i = 0;
            while i < info.fields {
                let f = types.field(system, info.first + i as u64)?;
                match leaves(system, types, f.ty, depth - 1)? {
                    Some(k) if n + k <= TRACK_FIELDS => n += k,
                    _ => return Ok(None),
                }
                i += 1;
            }
            Ok(Some(n))
        }
        Shape::Array => {
            if info.count > TRACK_FIELDS as u64 {
                return Ok(None);
            }
            Ok(match leaves(system, types, info.element, depth - 1)? {
                Some(k) if k as u64 * info.count <= TRACK_FIELDS as u64 => {
                    Some(k * info.count as u32)
                }
                _ => None,
            })
        }
        _ => Ok(Some(1)),
    }
}

fn matches_scalar(shape: Option<Shape>) -> bool {
    match shape {
        Some(Shape::Bool)
        | Some(Shape::Signed)
        | Some(Shape::Unsigned)
        | Some(Shape::Char)
        | Some(Shape::Float)
        | Some(Shape::Unit)
        | Some(Shape::Enum) => true,
        _ => false,
    }
}

fn meets(a: &[u8], b: &[u8]) -> bool {
    let mut i = 0;
    while i < a.len() {
        if a[i] & b[i] != 0 {
            return true;
        }
        i += 1;
    }
    false
}

fn set_bit(set: &mut [u8], i: u32) {
    set[(i / 8) as usize] |= 1 << (i % 8);
}

pub(crate) fn unread(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<bool, Error> {
    flag(system, nodes, at, b":unread")
}

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
}
