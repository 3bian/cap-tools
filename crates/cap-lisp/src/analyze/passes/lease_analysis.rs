// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::text::field::Field;

use crate::analyze::analyze::Check;
use crate::analyze::passes::lease::Lease;
use crate::report::Report;
use crate::shape::message::Message;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{Shape, UNKNOWN};
use crate::types::types::{FROM, REGIONS};

use super::{
    ASSIGN, BORROW, DEAD, DEREF, EDGE, FREE, HOLDER, IS_GLOBAL, IS_PARAM, LBITS, LOCAL_NAME, Loan,
    MOVE, NBITS, NONE, OUT, PARAM, Place, Point, READ, RETURN, SUBSET, THROUGH, TRACKED, UNINIT,
    USE, WRITE, bit, clear_bit, meets, set_bit, window,
};

impl Check {
    pub(super) fn analyse(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
    ) -> Result<(), Error> {
        let count = self.leases.points.length() as u32;
        self.leases.zeros(0, system, count)?;
        self.leases.zeros(1, system, count)?;
        self.leases.zeros(2, system, count)?;
        self.leases.zeros(3, system, count)?;
        self.leases.zeros(4, system, count)?;
        self.leases.zeros(5, system, count)?;
        self.liveness(system, count)?;
        self.initialised(system, count)?;
        self.moves(system, nodes, report, count)?;
        self.unwritten_at_returns(system, nodes, report, count)?;
        self.reaching(system, count)?;
        let mut loan = 0;
        while loan < self.leases.loan_count {
            if self.candidate(system, loan, count)? {
                self.sensitive(system, loan, count)?;
                self.conflicts(system, nodes, report, loan, count)?;
            }
            loan += 1;
        }
        Ok(())
    }

    pub(super) fn candidate(
        &mut self,
        system: &mut System,
        l: u32,
        count: u32,
    ) -> Result<bool, Error> {
        let holders = self.closure(system, l, count)?;
        let mut i = 0;
        while i < count {
            let mut r = [0u8; NBITS];
            self.leases
                .reach
                .get(system, i as u64, &mut r)
                .map_err(window)?;
            if bit(&r, l) {
                let mut live = [0u8; LBITS];
                self.leases
                    .live
                    .get(system, i as u64, &mut live)
                    .map_err(window)?;
                if meets(&holders, &live) {
                    return Ok(true);
                }
            }
            i += 1;
        }
        Ok(false)
    }

    pub(super) fn carried(&mut self, system: &mut System, place: &Place) -> Result<bool, Error> {
        if place.root == NONE || !place.through_deref() {
            return Ok(false);
        }
        let flags = self.leases.local_flags(system, place.root)?;
        Ok(flags & HOLDER != 0 && flags & IS_PARAM == 0)
    }

    pub(super) fn closure(
        &mut self,
        system: &mut System,
        l: u32,
        count: u32,
    ) -> Result<[u8; LBITS], Error> {
        let loan = self.leases.loan(system, l)?;
        let mut set = [0u8; LBITS];
        if loan.origin != NONE {
            set_bit(&mut set, loan.origin);
        }
        let mut changed = true;
        while changed {
            changed = false;
            let mut i = 0;
            while i < count {
                let p = self.leases.point(system, i)?;
                if p.kind == SUBSET
                    && p.a != NONE
                    && p.b != NONE
                    && bit(&set, p.a)
                    && !bit(&set, p.b)
                {
                    set_bit(&mut set, p.b);
                    changed = true;
                }
                i += 1;
            }
        }
        Ok(set)
    }

    pub(super) fn conflicts(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        l: u32,
        count: u32,
    ) -> Result<(), Error> {
        let loan = self.leases.loan(system, l)?;
        let place = self.leases.place(system, loan.place)?;
        let carried = self.carried(system, &place)?;
        let mut returns_local = false;
        let mut i = 0;
        while i < count {
            let p = self.leases.point(system, i)?;
            if p.kind == RETURN && p.a != NONE && !p.exempt {
                let mut holders = [0u8; LBITS];
                self.incoming(system, 5, i, &p, &mut holders)?;
                let flags = self.leases.local_flags(system, place.root)?;
                if bit(&holders, p.a)
                    && !loan.param
                    && flags & (IS_PARAM | IS_GLOBAL) == 0
                    && !carried
                {
                    returns_local = true;
                }
            }
            i += 1;
        }
        let mut i = 0;
        while i < count {
            let p = self.leases.point(system, i)?;
            if p.exempt {
                i += 1;
                continue;
            }
            match p.kind {
                READ | WRITE | MOVE | FREE | BORROW if !loan.param => {
                    let (other, mode, write) = match p.kind {
                        READ | WRITE => (
                            self.leases.place(system, p.a)?,
                            Lease::Read,
                            p.kind == WRITE,
                        ),
                        BORROW => {
                            let b = self.leases.loan(system, p.a)?;
                            (
                                self.leases.place(system, b.place)?,
                                b.mode,
                                b.mode == Lease::Write,
                            )
                        }
                        _ => (Place::new(p.a), Lease::Write, true),
                    };
                    let hit = if p.kind == MOVE || p.kind == FREE {
                        other.root == place.root
                    } else if p.kind == WRITE {
                        other.written_over(&place)
                    } else {
                        other.overlaps(&place)
                    };
                    let clash = write || loan.mode.conflicts(mode);
                    if hit && clash && self.live_at(system, i, &p, true)? {
                        let code: &[u8] = if p.kind == FREE { b"L007" } else { b"L003" };
                        let key = if p.kind == FREE { 7 } else { 3 };
                        if self.leases.once(key, p.node) {
                            self.leases
                                .noted(if p.kind == FREE { b"L007" } else { b"L003" }, l, i);
                            let what: &[u8] = match p.kind {
                                READ => b"read",
                                WRITE => b"written",
                                MOVE => b"moved",
                                FREE => b"freed",
                                _ => b"leased again",
                            };
                            let kind: &[u8] = if loan.mode == Lease::Write {
                                b"write"
                            } else {
                                b"read"
                            };
                            let mut m = self.name_message(system, place.root, b"`", b"` is ")?;
                            m.put(what)
                                .put(b" while a ")
                                .put(kind)
                                .put(b" lease on it is live");
                            self.error(system, nodes, report, code, p.node, &mut m)?;
                        }
                    }
                }
                DEAD if !loan.param && p.a == place.root && !carried && !returns_local => {
                    if self.live_at(system, i, &p, false)? && self.leases.once(4, l) {
                        self.leases.noted(b"L004", l, i);
                        let mut m = self.name_message(
                            system,
                            place.root,
                            b"a lease on `",
                            b"` is still used after `",
                        )?;
                        let mut name = [0u8; LOCAL_NAME];
                        let n = self.leases.local_name(system, place.root, &mut name)?;
                        m.put(&name[..n]).put(b"` goes out of scope");
                        self.error(system, nodes, report, b"L004", loan.node, &mut m)?;
                    }
                }
                RETURN if p.a != NONE => {
                    let mut holders = [0u8; LBITS];
                    self.incoming(system, 5, i, &p, &mut holders)?;
                    if bit(&holders, p.a) {
                        self.returned(system, nodes, report, l, &loan, &place, &p, i)?;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        Ok(())
    }

    pub(super) fn incoming(
        &mut self,
        system: &mut System,
        which: u8,
        i: u32,
        p: &Point,
        out: &mut [u8; LBITS],
    ) -> Result<(), Error> {
        *out = [0u8; LBITS];
        let mut e = p.pred;
        while e != NONE {
            let mut eb = [0u8; EDGE];
            self.leases
                .edges
                .get(system, e as u64, &mut eb)
                .map_err(window)?;
            if Field::get32(&eb, 4) == i {
                let from = Field::get32(&eb, 0) as u64;
                let mut s = [0u8; LBITS];
                match which {
                    1 => self.leases.moved.get(system, from, &mut s),
                    2 => self.leases.freed.get(system, from, &mut s),
                    3 => self.leases.uninit.get(system, from, &mut s),
                    _ => self.leases.holders.get(system, from, &mut s),
                }
                .map_err(window)?;
                let mut k = 0;
                while k < LBITS {
                    out[k] |= s[k];
                    k += 1;
                }
            }
            e = Field::get32(&eb, 12);
        }
        Ok(())
    }

    pub(super) fn initialised(&mut self, system: &mut System, count: u32) -> Result<(), Error> {
        let mut changed = true;
        while changed {
            changed = false;
            let mut i = 0;
            while i < count {
                let p = self.leases.point(system, i)?;
                let mut moved = [0u8; LBITS];
                let mut freed = [0u8; LBITS];
                let mut uninit = [0u8; LBITS];
                self.incoming(system, 1, i, &p, &mut moved)?;
                self.incoming(system, 2, i, &p, &mut freed)?;
                self.incoming(system, 3, i, &p, &mut uninit)?;
                match p.kind {
                    MOVE => set_bit(&mut moved, p.a),
                    FREE => {
                        set_bit(&mut moved, p.a);
                        set_bit(&mut freed, p.a);
                    }
                    ASSIGN | PARAM | BORROW => {
                        let l = if p.kind == ASSIGN { p.a } else { p.b };
                        if l != NONE {
                            clear_bit(&mut moved, l);
                            clear_bit(&mut freed, l);
                            clear_bit(&mut uninit, l);
                        }
                    }
                    UNINIT => {
                        clear_bit(&mut moved, p.a);
                        clear_bit(&mut freed, p.a);
                        set_bit(&mut uninit, p.a);
                    }
                    _ => {}
                }
                let mut old = [0u8; LBITS];
                self.leases
                    .moved
                    .get(system, i as u64, &mut old)
                    .map_err(window)?;
                let mut old2 = [0u8; LBITS];
                self.leases
                    .freed
                    .get(system, i as u64, &mut old2)
                    .map_err(window)?;
                let mut old3 = [0u8; LBITS];
                self.leases
                    .uninit
                    .get(system, i as u64, &mut old3)
                    .map_err(window)?;
                if old != moved || old2 != freed || old3 != uninit {
                    self.leases
                        .moved
                        .set(system, i as u64, &moved)
                        .map_err(window)?;
                    self.leases
                        .freed
                        .set(system, i as u64, &freed)
                        .map_err(window)?;
                    self.leases
                        .uninit
                        .set(system, i as u64, &uninit)
                        .map_err(window)?;
                    changed = true;
                }
                i += 1;
            }
        }
        Ok(())
    }

    pub(super) fn live_at(
        &mut self,
        system: &mut System,
        i: u32,
        p: &Point,
        entry: bool,
    ) -> Result<bool, Error> {
        let mut holders = [0u8; LBITS];
        let mut live = [0u8; LBITS];
        if entry {
            self.incoming(system, 5, i, p, &mut holders)?;
            self.leases
                .live
                .get(system, i as u64, &mut live)
                .map_err(window)?;
        } else {
            self.leases
                .holders
                .get(system, i as u64, &mut holders)
                .map_err(window)?;
            let mut e = p.succ;
            while e != NONE {
                let mut eb = [0u8; EDGE];
                self.leases
                    .edges
                    .get(system, e as u64, &mut eb)
                    .map_err(window)?;
                if Field::get32(&eb, 0) == i {
                    let mut s = [0u8; LBITS];
                    self.leases
                        .live
                        .get(system, Field::get32(&eb, 4) as u64, &mut s)
                        .map_err(window)?;
                    let mut k = 0;
                    while k < LBITS {
                        live[k] |= s[k];
                        k += 1;
                    }
                }
                e = Field::get32(&eb, 8);
            }
        }
        Ok(meets(&holders, &live))
    }

    pub(super) fn liveness(&mut self, system: &mut System, count: u32) -> Result<(), Error> {
        let mut changed = true;
        while changed {
            changed = false;
            let mut i = count;
            while i > 0 {
                i -= 1;
                let p = self.leases.point(system, i)?;
                let mut out = [0u8; LBITS];
                let mut e = p.succ;
                while e != NONE {
                    let mut eb = [0u8; EDGE];
                    self.leases
                        .edges
                        .get(system, e as u64, &mut eb)
                        .map_err(window)?;
                    if Field::get32(&eb, 0) == i {
                        let mut s = [0u8; LBITS];
                        self.leases
                            .live
                            .get(system, Field::get32(&eb, 4) as u64, &mut s)
                            .map_err(window)?;
                        let mut k = 0;
                        while k < LBITS {
                            out[k] |= s[k];
                            k += 1;
                        }
                    }
                    e = Field::get32(&eb, 8);
                }
                let mut uses = [0u8; LBITS];
                let mut defs = [0u8; LBITS];
                self.uses_defs(system, &p, &mut uses, &mut defs)?;
                let mut k = 0;
                while k < LBITS {
                    out[k] = (out[k] & !defs[k]) | uses[k];
                    k += 1;
                }
                let mut old = [0u8; LBITS];
                self.leases
                    .live
                    .get(system, i as u64, &mut old)
                    .map_err(window)?;
                if old != out {
                    self.leases
                        .live
                        .set(system, i as u64, &out)
                        .map_err(window)?;
                    changed = true;
                }
            }
        }
        Ok(())
    }

    pub(super) fn moves(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        count: u32,
    ) -> Result<(), Error> {
        let mut i = 0;
        while i < count {
            let p = self.leases.point(system, i)?;
            if p.exempt {
                i += 1;
                continue;
            }
            if p.kind == THROUGH || p.kind == OUT {
                let place = self.leases.place(system, p.a)?;
                if self
                    .leases
                    .once(if p.kind == THROUGH { 13 } else { 14 }, p.node)
                {
                    self.leases.noted(b"L003", NONE, i);
                    let mut m = if p.kind == THROUGH {
                        self.name_message(system, place.root, b"`", b"` is a read lease: what it covers may change through it only in a cell")?
                    } else {
                        self.name_message(
                            system,
                            place.root,
                            b"an owner cannot be moved out through `",
                            b"`, which does not own it",
                        )?
                    };
                    self.error(system, nodes, report, b"L003", p.node, &mut m)?;
                }
                i += 1;
                continue;
            }
            let local = match p.kind {
                READ | MOVE | FREE => {
                    if p.kind == READ {
                        let place = self.leases.place(system, p.a)?;
                        place.root
                    } else {
                        p.a
                    }
                }
                WRITE => {
                    let place = self.leases.place(system, p.a)?;
                    if place.through_deref() {
                        place.root
                    } else {
                        NONE
                    }
                }
                BORROW => {
                    let loan = self.leases.loan(system, p.a)?;
                    self.leases.place(system, loan.place)?.root
                }
                _ => NONE,
            };
            if local != NONE {
                let mut moved = [0u8; LBITS];
                let mut freed = [0u8; LBITS];
                let mut uninit = [0u8; LBITS];
                self.incoming(system, 1, i, &p, &mut moved)?;
                self.incoming(system, 2, i, &p, &mut freed)?;
                self.incoming(system, 3, i, &p, &mut uninit)?;
                if bit(&freed, local) {
                    if self.leases.once(2, local) {
                        self.leases.noted(b"L002", NONE, i);
                        let mut m = self.name_message(
                            system,
                            local,
                            b"`",
                            b"` is used after (cap-free (move ...)) released it",
                        )?;
                        self.error(system, nodes, report, b"L002", p.node, &mut m)?;
                    }
                } else if bit(&moved, local) {
                    if self.leases.once(1, local) {
                        self.leases.noted(b"L001", NONE, i);
                        let mut m = self.name_message(
                            system,
                            local,
                            b"`",
                            b"` is used after it was moved",
                        )?;
                        self.error(system, nodes, report, b"L001", p.node, &mut m)?;
                    }
                } else if bit(&uninit, local)
                    && p.kind != WRITE
                    && !p.unread
                    && self.leases.local_flags(system, local)? & TRACKED == 0
                    && self.leases.once(8, self.leases.track_root(local))
                {
                    self.leases.noted(b"L008", NONE, i);
                    let mut m =
                        self.name_message(system, local, b"`", b"` is read before it is written")?;
                    self.error(system, nodes, report, b"L008", p.node, &mut m)?;
                }
            }
            i += 1;
        }
        Ok(())
    }

    pub(super) fn name_message(
        &mut self,
        system: &mut System,
        l: u32,
        before: &[u8],
        after: &[u8],
    ) -> Result<Message, Error> {
        let mut name = [0u8; LOCAL_NAME];
        let n = self.leases.local_name(system, l, &mut name)?;
        let mut m = Message::new();
        m.put(before).put(&name[..n]).put(after);
        Ok(m)
    }

    pub(super) fn reaching(&mut self, system: &mut System, count: u32) -> Result<(), Error> {
        let mut changed = true;
        while changed {
            changed = false;
            let mut i = 0;
            while i < count {
                let p = self.leases.point(system, i)?;
                let mut set = [0u8; NBITS];
                let mut e = p.pred;
                while e != NONE {
                    let mut eb = [0u8; EDGE];
                    self.leases
                        .edges
                        .get(system, e as u64, &mut eb)
                        .map_err(window)?;
                    if Field::get32(&eb, 4) == i {
                        let mut s = [0u8; NBITS];
                        self.leases
                            .reach
                            .get(system, Field::get32(&eb, 0) as u64, &mut s)
                            .map_err(window)?;
                        let mut k = 0;
                        while k < NBITS {
                            set[k] |= s[k];
                            k += 1;
                        }
                    }
                    e = Field::get32(&eb, 12);
                }
                if p.kind == BORROW || p.kind == PARAM {
                    set_bit(&mut set, p.a);
                }
                if p.kind == ASSIGN {
                    let mut l = 0;
                    while l < self.leases.loan_count {
                        if bit(&set, l) {
                            let loan = self.leases.loan(system, l)?;
                            let place = self.leases.place(system, loan.place)?;
                            if place.root == p.a && place.through_deref() {
                                clear_bit(&mut set, l);
                            }
                        }
                        l += 1;
                    }
                }
                let mut old = [0u8; NBITS];
                self.leases
                    .reach
                    .get(system, i as u64, &mut old)
                    .map_err(window)?;
                if old != set {
                    self.leases
                        .reach
                        .set(system, i as u64, &set)
                        .map_err(window)?;
                    changed = true;
                }
                i += 1;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn returned(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        l: u32,
        loan: &Loan,
        place: &Place,
        p: &Point,
        at: u32,
    ) -> Result<(), Error> {
        let flags = self.leases.local_flags(system, place.root)?;
        if flags & IS_GLOBAL != 0 || self.carried(system, place)? {
            return Ok(());
        }
        let from_param =
            flags & IS_PARAM != 0 && flags & HOLDER != 0 && (loan.param || place.through_deref());
        if !from_param {
            if place.root == NONE {
                if self.leases.once(5, l) {
                    self.leases.noted(b"L005", l, at);
                    let mut m = Message::new();
                    m.put(b"this returns a lease on a temporary value, which is gone when the function returns");
                    self.error(system, nodes, report, b"L005", p.node, &mut m)?;
                }
                return Ok(());
            }
            let ty = self.leases.local_type(system, place.root)?;
            let raw = place.length > 0
                && place.path[0] == DEREF
                && self.shape(system, ty)? == Some(Shape::Ptr);
            if self.leases.once(5, l) {
                self.leases.noted(b"L005", l, at);
                let mut m = if raw {
                    self.name_message(
                        system,
                        place.root,
                        b"this returns a lease through raw pointer `",
                        b"`, whose target the check cannot see; lease what it points to instead",
                    )?
                } else {
                    self.name_message(
                        system,
                        place.root,
                        b"this returns a lease on `",
                        b"`, which is gone when the function returns",
                    )?
                };
                self.error(system, nodes, report, b"L005", p.node, &mut m)?;
            }
            return Ok(());
        }
        let result = self.leases.result;
        if !self.types.holds_lease(system, result)? {
            return Ok(());
        }
        let mut wanted = [0u32; REGIONS];
        let (count, elided) = self.types.lease_regions(system, result, &mut wanted)?;
        let mut name = [0u8; LOCAL_NAME];
        let nl = self.leases.local_name(system, place.root, &mut name)?;
        let ty = self.leases.local_type(system, place.root)?;
        let mut have = [0u32; REGIONS];
        let (hn, _) = self.types.lease_regions(system, ty, &mut have)?;
        let me = self.types.word(system, &name[..nl.min(NAME_BYTES)])?;
        let mut ok = count == 0 || elided;
        let mut k = 0;
        while k < count {
            let w = wanted[k];
            if w & FROM != 0 {
                ok = ok || w & !FROM == me;
            } else {
                let mut j = 0;
                while j < hn {
                    ok = ok || have[j] == w;
                    j += 1;
                }
            }
            k += 1;
        }
        let mut region = [0u8; NAME_BYTES];
        let n = if count == 0 {
            0
        } else {
            let f = crate::types::info::Field::new(wanted[0] & !FROM, UNKNOWN);
            self.types.field_name(system, &f, &mut region)?
        };
        if !ok && self.leases.once(4, l) {
            self.leases.noted(b"L004", l, at);
            let mut m = Message::new();
            m.put(b"this returns a lease in the region of parameter `")
                .put(&name[..nl])
                .put(b"`, but the result is in region `")
                .put(&region[..n])
                .put(b"`");
            self.error(system, nodes, report, b"L004", p.node, &mut m)?;
        }
        Ok(())
    }

    pub(super) fn sensitive(
        &mut self,
        system: &mut System,
        l: u32,
        count: u32,
    ) -> Result<(), Error> {
        let zero = [0u8; LBITS];
        let mut i = 0;
        while i < count {
            self.leases
                .holders
                .set(system, i as u64, &zero)
                .map_err(window)?;
            i += 1;
        }
        let loan = self.leases.loan(system, l)?;
        let place = self.leases.place(system, loan.place)?;
        let mut changed = true;
        while changed {
            changed = false;
            let mut i = 0;
            while i < count {
                let p = self.leases.point(system, i)?;
                let mut set = [0u8; LBITS];
                self.incoming(system, 5, i, &p, &mut set)?;
                self.transfer(system, &p, l, &loan, &place, &mut set)?;
                let mut old = [0u8; LBITS];
                self.leases
                    .holders
                    .get(system, i as u64, &mut old)
                    .map_err(window)?;
                if old != set {
                    self.leases
                        .holders
                        .set(system, i as u64, &set)
                        .map_err(window)?;
                    changed = true;
                }
                i += 1;
            }
        }
        Ok(())
    }

    pub(super) fn transfer(
        &mut self,
        _system: &mut System,
        p: &Point,
        l: u32,
        loan: &Loan,
        place: &Place,
        set: &mut [u8; LBITS],
    ) -> Result<(), Error> {
        match p.kind {
            BORROW | PARAM => {
                if p.b != NONE {
                    clear_bit(set, p.b);
                }
                if p.a == l && loan.origin != NONE {
                    set_bit(set, loan.origin);
                }
            }
            SUBSET => {
                if p.a != NONE && p.b != NONE && bit(set, p.a) {
                    set_bit(set, p.b);
                }
            }
            ASSIGN => {
                if p.a != NONE {
                    clear_bit(set, p.a);
                    if place.root == p.a && place.through_deref() {
                        *set = [0u8; LBITS];
                    }
                }
            }
            UNINIT | DEAD if p.a != NONE => {
                clear_bit(set, p.a);
            }
            _ => {}
        }
        Ok(())
    }

    fn unwritten_at_returns(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        count: u32,
    ) -> Result<(), Error> {
        let mut i = 0;
        while i < count {
            let p = self.leases.point(system, i)?;
            if p.kind == RETURN && !p.exempt {
                let mut uninit = [0u8; LBITS];
                self.incoming(system, 3, i, &p, &mut uninit)?;
                let mut t = 0;
                while t < self.leases.track_count {
                    let tr = self.leases.tracks[t];
                    t += 1;
                    if !tr.returns_written {
                        continue;
                    }
                    let mut unwritten = NONE;
                    let mut unproven = NONE;
                    let mut f = tr.first;
                    while f < tr.first + tr.count {
                        if bit(&uninit, f) {
                            if !bit(&self.leases.vague, f) {
                                unwritten = f;
                                break;
                            }
                            if unproven == NONE {
                                unproven = f;
                            }
                        }
                        f += 1;
                    }
                    if unwritten != NONE && self.leases.once(8, tr.root) {
                        self.leases.noted(b"L010", NONE, i);
                        let mut m = self.name_message(
                            system,
                            unwritten,
                            b"`",
                            b"` is not written on every path to a return, and `{:initializes true}` says the function writes all of it",
                        )?;
                        self.error(system, nodes, report, b"L010", p.node, &mut m)?;
                    } else if unwritten == NONE
                        && unproven != NONE
                        && !self.leases.seen(8, tr.root)
                        && !self.inputs.defer_cross_tu_warnings
                        && self.leases.once(21, tr.root)
                    {
                        let mut m = self.name_message(
                            system,
                            unproven,
                            b"`",
                            b"` is written where the check cannot tell that all of it is (a loop, an index not known, a size not known), so `{:initializes true}` is not proven here",
                        )?;
                        self.warning(system, nodes, report, b"W021", p.node, &mut m)?;
                    }
                }
            }
            i += 1;
        }
        Ok(())
    }

    pub(super) fn uses_defs(
        &mut self,
        system: &mut System,
        p: &Point,
        uses: &mut [u8; LBITS],
        defs: &mut [u8; LBITS],
    ) -> Result<(), Error> {
        match p.kind {
            USE | MOVE | FREE | RETURN => {
                if p.a != NONE {
                    set_bit(uses, p.a);
                }
            }
            SUBSET => {
                if p.a != NONE {
                    set_bit(uses, p.a);
                }
            }
            READ | WRITE => {
                let place = self.leases.place(system, p.a)?;
                if place.root != NONE
                    && (p.kind == READ || place.through_deref() || place.length > 0)
                {
                    set_bit(uses, place.root);
                }
            }
            BORROW => {
                let loan = self.leases.loan(system, p.a)?;
                let place = self.leases.place(system, loan.place)?;
                if place.root != NONE {
                    set_bit(uses, place.root);
                }
                if p.b != NONE {
                    set_bit(defs, p.b);
                }
            }
            ASSIGN | UNINIT | DEAD => {
                if p.a != NONE {
                    set_bit(defs, p.a);
                }
            }
            PARAM if p.b != NONE => {
                set_bit(defs, p.b);
            }
            _ => {}
        }
        Ok(())
    }
}
