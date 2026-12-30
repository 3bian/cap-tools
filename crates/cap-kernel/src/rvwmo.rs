// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::check::{Reject, parse_usize, read_token};
use crate::expr::skip_ws;

const FENCE_R: u8 = 1;
const FENCE_RW: u8 = 3;
const FENCE_W: u8 = 2;
const MAX_EVENTS: usize = 32;
const ORD_AQ: u8 = 1;
const ORD_AQRL: u8 = 3;
const ORD_RL: u8 = 2;
const ORD_RLX: u8 = 0;

#[derive(Clone, Copy)]
struct Event {
    addr: u32,
    dep_from: u8,
    fence_pred: u8,
    fence_succ: u8,
    hart: u8,
    kind: EventKind,
    name: [u8; 16],
    name_len: u8,
    ord: u8,
    val: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EventKind {
    Amo,
    Fence,
    Load,
    Lr,
    Sc,
    Store,
}

struct Litmus {
    co: [u32; MAX_EVENTS],
    count: usize,
    events: [Event; MAX_EVENTS],
    rf: [u32; MAX_EVENTS],
    rf_src: [u8; MAX_EVENTS],
}

impl Event {
    fn empty() -> Event {
        Event {
            addr: 0,
            dep_from: u8::MAX,
            fence_pred: 0,
            fence_succ: 0,
            hart: 0,
            kind: EventKind::Load,
            name: [0; 16],
            name_len: 0,
            ord: ORD_RLX,
            val: 0,
        }
    }

    fn is_read(self) -> bool {
        match self.kind {
            EventKind::Load | EventKind::Lr | EventKind::Amo => true,
            EventKind::Store | EventKind::Sc | EventKind::Fence => false,
        }
    }

    fn is_write(self) -> bool {
        match self.kind {
            EventKind::Store | EventKind::Sc | EventKind::Amo => true,
            EventKind::Load | EventKind::Lr | EventKind::Fence => false,
        }
    }

    fn matches_fence(self, mask: u8) -> bool {
        let mut bits = 0u8;
        if self.is_read() {
            bits |= FENCE_R;
        }
        if self.is_write() {
            bits |= FENCE_W;
        }
        (bits & mask) != 0
    }
}

impl Litmus {
    fn add_co(&mut self, from: usize, to: usize) -> Result<(), Reject> {
        if from == to || from >= self.count || to >= self.count {
            return Err(Reject::BadIndex);
        }
        let a = self.events[from];
        let b = self.events[to];
        if !a.is_write() || !b.is_write() || a.addr != b.addr {
            return Err(Reject::BadGoal);
        }
        self.co[from] |= 1u32 << to;
        Ok(())
    }

    fn add_rf(&mut self, from: usize, to: usize) -> Result<(), Reject> {
        if from == to || from >= self.count || to >= self.count {
            return Err(Reject::BadIndex);
        }
        let w = self.events[from];
        let r = self.events[to];
        if !w.is_write() || !r.is_read() || w.addr != r.addr || w.val != r.val {
            return Err(Reject::BadGoal);
        }
        if self.rf_src[to] != u8::MAX {
            return Err(Reject::BadGoal);
        }
        self.rf[from] |= 1u32 << to;
        self.rf_src[to] = from as u8;
        Ok(())
    }

    fn is_forbidden(&self) -> Result<bool, Reject> {
        // Coherence order on writes must itself be acyclic.
        if closure_has_cycle(&self.co, self.count) {
            return Ok(true);
        }

        // Validate every non-zero read has an explicit rf source write.
        let mut i = 0usize;
        while i < self.count {
            let e = self.events[i];
            if e.is_read() && self.rf_src[i] == u8::MAX && e.val != 0 {
                return Err(Reject::BadGoal);
            }
            i += 1;
        }

        // Build per-location coherence + po-loc check and RVWMO preserved program order (ppo).
        let mut gmo = [0u32; MAX_EVENTS];
        let mut co_loc = [0u32; MAX_EVENTS];
        let mut a = 0usize;
        while a < self.count {
            let ea = self.events[a];
            let mut b = a + 1;
            while b < self.count {
                let eb = self.events[b];
                if ea.hart == eb.hart {
                    // Same-address program order (po-loc).
                    if ea.kind != EventKind::Fence
                        && eb.kind != EventKind::Fence
                        && ea.addr == eb.addr
                    {
                        co_loc[a] |= 1u32 << b;
                        if eb.is_write() || ea.is_write() {
                            gmo[a] |= 1u32 << b;
                        }
                    }

                    // Syntactic address/data/control dependency (RVWMO rules 9-11).
                    if eb.dep_from == a as u8 && ea.is_read() && eb.kind != EventKind::Fence {
                        gmo[a] |= 1u32 << b;
                    }

                    // Acquire/release ordering (RVWMO rules 5-7).
                    if ea.kind != EventKind::Fence && eb.kind != EventKind::Fence {
                        if (ea.ord & ORD_AQ) != 0 {
                            gmo[a] |= 1u32 << b;
                        }
                        if (eb.ord & ORD_RL) != 0 {
                            gmo[a] |= 1u32 << b;
                        }
                        // Paired lr -> sc atomicity order (RVWMO rule 8).
                        if ea.kind == EventKind::Lr
                            && eb.kind == EventKind::Sc
                            && ea.addr == eb.addr
                        {
                            gmo[a] |= 1u32 << b;
                        }
                    }

                    // Explicit fence ordering (RVWMO rule 4): a --po--> f --po--> b.
                    if ea.kind != EventKind::Fence && eb.kind != EventKind::Fence {
                        let mut f = a + 1;
                        while f < b {
                            let ef = self.events[f];
                            if ef.hart == ea.hart
                                && ef.kind == EventKind::Fence
                                && ea.matches_fence(ef.fence_pred)
                                && eb.matches_fence(ef.fence_succ)
                            {
                                gmo[a] |= 1u32 << b;
                                break;
                            }
                            f += 1;
                        }
                    }
                }
                b += 1;
            }
            a += 1;
        }

        // Add co, rf (external into gmo, all rf into co_loc), and derived from-reads (fr).
        let mut u = 0usize;
        while u < self.count {
            gmo[u] |= self.co[u];
            co_loc[u] |= self.co[u] | self.rf[u];
            let mut v = 0usize;
            while v < self.count {
                if (self.rf[u] & (1u32 << v)) != 0 && self.events[u].hart != self.events[v].hart {
                    gmo[u] |= 1u32 << v;
                }
                v += 1;
            }
            u += 1;
        }

        // From-reads (fr): if load r reads from init (rf_src == u8::MAX), r --fr--> every write w
        // to the same address. If r reads from w1, r --fr--> every w2 with w1 --co--> w2.
        let mut r = 0usize;
        while r < self.count {
            let er = self.events[r];
            if er.is_read() {
                let src = self.rf_src[r];
                let mut w = 0usize;
                while w < self.count {
                    let ew = self.events[w];
                    if ew.is_write() && ew.addr == er.addr {
                        if src == u8::MAX {
                            gmo[r] |= 1u32 << w;
                            co_loc[r] |= 1u32 << w;
                        } else if (self.co[src as usize] & (1u32 << w)) != 0 {
                            gmo[r] |= 1u32 << w;
                            co_loc[r] |= 1u32 << w;
                        }
                    }
                    w += 1;
                }
            }
            r += 1;
        }

        if closure_has_cycle(&co_loc, self.count) {
            return Ok(true);
        }
        Ok(closure_has_cycle(&gmo, self.count))
    }

    fn new() -> Litmus {
        Litmus {
            co: [0; MAX_EVENTS],
            count: 0,
            events: [Event::empty(); MAX_EVENTS],
            rf: [0; MAX_EVENTS],
            rf_src: [u8::MAX; MAX_EVENTS],
        }
    }
}

pub fn check_rvwmo_form(src: &[u8], pos: &mut usize) -> Result<(), Reject> {
    let _name = read_token(src, pos).ok_or(Reject::Syntax)?;
    let mut litmus = Litmus::new();
    let mut expect_forbidden: Option<bool> = None;

    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b')' {
            *pos += 1;
            break;
        }
        let key = read_token(src, pos).ok_or(Reject::Syntax)?;
        if key == b":events" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                let ev = parse_event(&litmus, src, pos)?;
                if litmus.count >= MAX_EVENTS {
                    return Err(Reject::CapacityExceeded);
                }
                litmus.events[litmus.count] = ev;
                litmus.count += 1;
            }
        } else if key == b":rf" {
            parse_pair_list(&mut litmus, src, pos, false)?;
        } else if key == b":co" {
            parse_pair_list(&mut litmus, src, pos, true)?;
        } else if key == b":expect" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            if tok == b"forbidden" {
                expect_forbidden = Some(true);
            } else if tok == b"allowed" {
                expect_forbidden = Some(false);
            } else {
                return Err(Reject::Syntax);
            }
        } else {
            return Err(Reject::Syntax);
        }
    }

    let want = expect_forbidden.ok_or(Reject::Syntax)?;
    let actual = litmus.is_forbidden()?;
    if actual != want {
        return Err(Reject::Rv64Failed);
    }
    Ok(())
}

fn closure_has_cycle(adj: &[u32; MAX_EVENTS], count: usize) -> bool {
    let mut reach = *adj;
    let mut k = 0usize;
    while k < count {
        let bit_k = 1u32 << k;
        let rk = reach[k];
        let mut i = 0usize;
        while i < count {
            if (reach[i] & bit_k) != 0 {
                reach[i] |= rk;
            }
            i += 1;
        }
        k += 1;
    }
    let mut i = 0usize;
    while i < count {
        if (reach[i] & (1u32 << i)) != 0 {
            return true;
        }
        i += 1;
    }
    false
}

fn find_event(litmus: &Litmus, name: &[u8]) -> Option<usize> {
    let mut i = 0usize;
    while i < litmus.count {
        let len = litmus.events[i].name_len as usize;
        if &litmus.events[i].name[..len] == name {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn parse_event(litmus: &Litmus, src: &[u8], pos: &mut usize) -> Result<Event, Reject> {
    skip_ws(src, pos);
    if *pos >= src.len() || src[*pos] != b'(' {
        return Err(Reject::Syntax);
    }
    *pos += 1;
    let name = read_token(src, pos).ok_or(Reject::Syntax)?;
    if name.is_empty() || name.len() > 16 {
        return Err(Reject::Syntax);
    }
    let mut ev = Event::empty();
    let mut k = 0usize;
    while k < name.len() {
        ev.name[k] = name[k];
        k += 1;
    }
    ev.name_len = name.len() as u8;

    let mut has_kind = false;
    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b')' {
            *pos += 1;
            break;
        }
        let field = read_token(src, pos).ok_or(Reject::Syntax)?;
        if field == b":hart" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            let h = parse_usize(tok).ok_or(Reject::Syntax)?;
            if h >= 8 {
                return Err(Reject::BadIndex);
            }
            ev.hart = h as u8;
        } else if field == b":kind" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            ev.kind = parse_kind(tok).ok_or(Reject::Syntax)?;
            has_kind = true;
        } else if field == b":addr" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            let a = parse_usize(tok).ok_or(Reject::Syntax)?;
            ev.addr = a as u32;
        } else if field == b":val" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            let v = parse_usize(tok).ok_or(Reject::Syntax)?;
            ev.val = v as u64;
        } else if field == b":ord" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            ev.ord = parse_order(tok).ok_or(Reject::Syntax)?;
        } else if field == b":pred" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            ev.fence_pred = parse_fence_mask(tok).ok_or(Reject::Syntax)?;
        } else if field == b":succ" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            ev.fence_succ = parse_fence_mask(tok).ok_or(Reject::Syntax)?;
        } else if field == b":dep" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            let src_idx = find_event(litmus, tok).ok_or(Reject::BadIndex)?;
            ev.dep_from = src_idx as u8;
        } else {
            return Err(Reject::Syntax);
        }
    }
    if !has_kind {
        return Err(Reject::Syntax);
    }
    Ok(ev)
}

fn parse_fence_mask(tok: &[u8]) -> Option<u8> {
    if tok == b"r" {
        Some(FENCE_R)
    } else if tok == b"w" {
        Some(FENCE_W)
    } else if tok == b"rw" {
        Some(FENCE_RW)
    } else {
        None
    }
}

fn parse_kind(tok: &[u8]) -> Option<EventKind> {
    if tok == b"load" {
        Some(EventKind::Load)
    } else if tok == b"store" {
        Some(EventKind::Store)
    } else if tok == b"amo" {
        Some(EventKind::Amo)
    } else if tok == b"fence" {
        Some(EventKind::Fence)
    } else if tok == b"lr" {
        Some(EventKind::Lr)
    } else if tok == b"sc" {
        Some(EventKind::Sc)
    } else {
        None
    }
}

fn parse_order(tok: &[u8]) -> Option<u8> {
    if tok == b"rlx" {
        Some(ORD_RLX)
    } else if tok == b"aq" {
        Some(ORD_AQ)
    } else if tok == b"rl" {
        Some(ORD_RL)
    } else if tok == b"aqrl" {
        Some(ORD_AQRL)
    } else {
        None
    }
}

fn parse_pair_list(
    litmus: &mut Litmus,
    src: &[u8],
    pos: &mut usize,
    is_co: bool,
) -> Result<(), Reject> {
    skip_ws(src, pos);
    if *pos >= src.len() || src[*pos] != b'[' {
        return Err(Reject::Syntax);
    }
    *pos += 1;
    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b']' {
            *pos += 1;
            return Ok(());
        }
        if src[*pos] != b'(' {
            return Err(Reject::Syntax);
        }
        *pos += 1;
        let from_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
        let to_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
        skip_ws(src, pos);
        if *pos >= src.len() || src[*pos] != b')' {
            return Err(Reject::Syntax);
        }
        *pos += 1;
        let from = find_event(litmus, from_tok).ok_or(Reject::BadIndex)?;
        let to = find_event(litmus, to_tok).ok_or(Reject::BadIndex)?;
        if is_co {
            litmus.add_co(from, to)?;
        } else {
            litmus.add_rf(from, to)?;
        }
    }
}
