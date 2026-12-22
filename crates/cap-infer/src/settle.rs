// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::reader::Reader;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::text::hash::Hash;
use cap_common::window::arena::Arena;

use crate::codec::{POSITION_WIDTH, put_position, take_position};
use crate::error::{Error, lisp};
use crate::leasing::Entry;
use crate::pass::Infer;
use crate::source::{child, get, head, symbol};

pub const DEFS: usize = 256;
const CALLEES: usize = 32;
const DEPTH: u32 = 64;
pub const CYCLES: usize = 16;

const WAITING: u8 = 0;
const ACTIVE: u8 = 1;
const DONE: u8 = 2;

const DEF_WIDTH: usize = 8 + POSITION_WIDTH + 4 + 3 + CALLEES * 4;
const CYCLE_WIDTH: usize = 8;

#[derive(Clone, Copy)]
struct Def {
    hash: u64,
    at: Position,
    order: u32,
    state: u8,
    twice: bool,
    again: bool,
    recursive: bool,
    count: u8,
    callees: [u32; CALLEES],
}

impl Def {
    fn new() -> Def {
        Def {
            hash: 0,
            at: Position::new(),
            order: 0,
            state: WAITING,
            twice: false,
            again: false,
            recursive: false,
            count: 0,
            callees: [0; CALLEES],
        }
    }

    fn encode(&self, b: &mut [u8; DEF_WIDTH]) {
        Field::put64(b, 0, self.hash);
        put_position(b, 8, self.at);
        let at = 8 + POSITION_WIDTH;
        Field::put32(b, at, self.order);
        b[at + 4] = self.state;
        b[at + 5] = (self.twice as u8) | ((self.again as u8) << 1) | ((self.recursive as u8) << 2);
        b[at + 6] = self.count;
        let mut i = 0;
        let base = at + 7;
        while i < CALLEES {
            Field::put32(b, base + i * 4, self.callees[i]);
            i += 1;
        }
    }

    fn decode(b: &[u8; DEF_WIDTH]) -> Def {
        let mut d = Def::new();
        d.hash = Field::get64(b, 0);
        d.at = take_position(b, 8);
        let at = 8 + POSITION_WIDTH;
        d.order = Field::get32(b, at);
        d.state = b[at + 4];
        let flags = b[at + 5];
        d.twice = flags & 1 != 0;
        d.again = flags & 2 != 0;
        d.recursive = flags & 4 != 0;
        d.count = b[at + 6];
        let mut i = 0;
        let base = at + 7;
        while i < CALLEES {
            d.callees[i] = Field::get32(b, base + i * 4);
            i += 1;
        }
        d
    }
}

pub struct Settle {
    defs: Option<Arena>,
    defined: u32,
    cycles: Option<Arena>,
}

impl Settle {
    pub fn new() -> Settle {
        Settle {
            defs: Arena::new(DEF_WIDTH, DEFS),
            defined: 0,
            cycles: Arena::new(CYCLE_WIDTH, CYCLES),
        }
    }

    pub fn finish(&mut self) {
        if let Some(a) = &mut self.defs {
            a.free();
        }
        self.defs = None;
        if let Some(a) = &mut self.cycles {
            a.free();
        }
        self.cycles = None;
    }

    pub fn clear(&mut self) {
        if let Some(a) = &mut self.defs {
            a.clear();
        }
        self.defined = 0;
        if let Some(a) = &mut self.cycles {
            a.clear();
        }
    }

    fn count(&self) -> usize {
        match &self.defs {
            Some(a) => a.length(),
            None => 0,
        }
    }

    fn get_def(&self, index: usize) -> Option<Def> {
        let a = &self.defs?;
        let mut b = [0u8; DEF_WIDTH];
        if a.get(index, &mut b) {
            Some(Def::decode(&b))
        } else {
            None
        }
    }

    fn set_def(&mut self, index: usize, d: &Def) {
        if let Some(a) = &self.defs {
            let mut b = [0u8; DEF_WIDTH];
            d.encode(&mut b);
            let _ = a.set(index, &b);
        }
    }

    fn push_def(&mut self, d: &Def) -> Option<usize> {
        let a = self.defs.as_mut()?;
        let mut b = [0u8; DEF_WIDTH];
        d.encode(&mut b);
        a.push(&b)
    }

    fn find(&self, hash: u64) -> Option<usize> {
        let a = &self.defs?;
        let n = a.length();
        let mut b = [0u8; DEF_WIDTH];
        let mut i = 0;
        while i < n {
            if a.get(i, &mut b) && Field::get64(&b, 0) == hash {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn note(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let h = match head(system, nodes, 0)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let defn = h.is(b"defn");
        if !defn && !h.is(b"declare") && !h.is(b"extern") {
            return Ok(());
        }
        let n = child(system, nodes, 0, 1)?;
        let name = match symbol(system, nodes, n)? {
            Some(s) => s,
            None => return Ok(()),
        };
        let hash = hash_of(name.get());
        let k = match self.find(hash) {
            Some(k) => k,
            None => {
                let mut d = Def::new();
                d.hash = hash;
                match self.push_def(&d) {
                    Some(idx) => idx,
                    None => return Ok(()),
                }
            }
        };
        if !defn {
            return Ok(());
        }
        let mut d = match self.get_def(k) {
            Some(d) => d,
            None => return Ok(()),
        };
        if d.order != 0 {
            d.twice = true;
            self.set_def(k, &d);
            return Ok(());
        }
        self.defined += 1;
        d.order = self.defined;
        d.at = get(system, nodes, 0)?.start;
        let mut at = child(system, nodes, 0, 2)?;
        while at != NO_NODE {
            let node = get(system, nodes, at)?;
            if node.kind == Kind::List
                && node.first != NO_NODE
                && let Some(c) = head(system, nodes, at)?
                && let Some(j) = self.find(hash_of(c.get()))
            {
                if j == k {
                    d.recursive = true;
                    at = following(system, nodes, at)?;
                    continue;
                }
                let mut i = 0;
                while i < d.count as usize && d.callees[i] as usize != j {
                    i += 1;
                }
                if i == d.count as usize && i < CALLEES {
                    d.callees[i] = j as u32;
                    d.count += 1;
                }
            }
            at = following(system, nodes, at)?;
        }
        self.set_def(k, &d);
        Ok(())
    }

    fn cycle(&mut self, k: usize) {
        let a = match &mut self.cycles {
            Some(a) => a,
            None => return,
        };
        let n = a.length();
        let mut b = [0u8; CYCLE_WIDTH];
        let mut i = 0;
        while i < n {
            if a.get(i, &mut b) && Field::get64(&b, 0) as usize == k {
                return;
            }
            i += 1;
        }
        Field::put64(&mut b, 0, k as u64);
        let _ = a.push(&b);
    }

    pub fn cycled(&self, system: &mut System, nodes: &mut Nodes) -> Result<bool, Error> {
        let n = child(system, nodes, 0, 1)?;
        let k = match symbol(system, nodes, n)? {
            Some(s) => self.find(hash_of(s.get())),
            None => None,
        };
        let a = match &self.cycles {
            Some(a) => a,
            None => return Ok(false),
        };
        let len = a.length();
        let mut b = [0u8; CYCLE_WIDTH];
        let mut i = 0;
        while i < len {
            if a.get(i, &mut b) && Some(Field::get64(&b, 0) as usize) == k {
                return Ok(true);
            }
            i += 1;
        }
        Ok(false)
    }
}

impl Infer {
    pub fn settle_all(
        &mut self,
        system: &mut System,
        reader: &mut Reader,
        nodes: &mut Nodes,
    ) -> Result<(), Error> {
        let count = self.settle.count();
        let mut k = 0;
        while k < count {
            self.settle_one(system, reader, nodes, k, 0)?;
            k += 1;
        }
        Ok(())
    }

    fn settle_one(
        &mut self,
        system: &mut System,
        reader: &mut Reader,
        nodes: &mut Nodes,
        k: usize,
        depth: u32,
    ) -> Result<bool, Error> {
        let mut d = match self.settle.get_def(k) {
            Some(d) => d,
            None => return Ok(false),
        };
        if d.order == 0 || d.twice {
            return Ok(false);
        }
        if d.state == DONE {
            return Ok(d.again);
        }
        if d.state == ACTIVE {
            self.settle.cycle(k);
            return Ok(false);
        }
        if depth == DEPTH {
            return Ok(false);
        }
        d.state = ACTIVE;
        self.settle.set_def(k, &d);
        let mut again = false;
        let mut i = 0;
        while i < d.count as usize {
            let c = d.callees[i] as usize;
            let later = match self.settle.get_def(c) {
                Some(cd) => cd.order > d.order,
                None => false,
            };
            if self.settle_one(system, reader, nodes, c, depth + 1)? || later {
                again = true;
            }
            i += 1;
        }
        if again || d.recursive {
            read_at(system, reader, nodes, d.at)?;
            let n = child(system, nodes, 0, 1)?;
            let first = match symbol(system, nodes, n)? {
                Some(s) if d.recursive => self.leasing.entry(&s),
                _ => None,
            };
            match first {
                Some(f) if !f.proven => self.recursive(system, nodes, k, f)?,
                _ if again => {
                    let proven = self.analyse(system, nodes)?;
                    self.note_again(system, nodes, proven)?;
                }
                _ => {}
            }
        }
        d.state = DONE;
        d.again = again;
        self.settle.set_def(k, &d);
        Ok(again)
    }
}

impl Infer {
    fn note_again(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        proven: bool,
    ) -> Result<(), Error> {
        let initializes = self.function.initializes;
        let unread = self.function.unread;
        self.leasing.forget(system, nodes)?;
        self.leasing
            .note_function(system, nodes, proven, initializes, unread)
    }

    fn recursive(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        k: usize,
        first: Entry,
    ) -> Result<(), Error> {
        let name = first.name;
        let before = self.module.contracts.find(system, &name)?;
        let proven = self.analyse(system, nodes)?;
        let (index, c) = match before {
            Some((index, c)) if !proven && c.defined && !c.explicit => (index, c),
            _ => return self.note_again(system, nodes, proven),
        };
        let mut hypothesis = c;
        let findings = self.function.finding_count;
        self.function.finding_count = 0;
        self.function.signature(&mut hypothesis);
        self.function.finding_count = findings;
        self.module.contracts.set(system, index, &hypothesis)?;
        let mut assumed = first;
        assumed.proven = true;
        self.leasing.replace(assumed);
        let proven = self.analyse(system, nodes)?;
        self.note_again(system, nodes, proven)?;
        if !proven {
            return Ok(());
        }
        let same = match self.module.contracts.find(system, &name)? {
            Some((_, after)) => after == hypothesis,
            None => false,
        };
        if !same {
            self.module.contracts.set(system, index, &c)?;
            self.leasing.replace(first);
            self.settle.cycle(k);
        }
        Ok(())
    }
}

fn read_at(
    system: &mut System,
    reader: &mut Reader,
    nodes: &mut Nodes,
    at: Position,
) -> Result<(), Error> {
    reader.position = at;
    reader.input.replay(at.offset);
    match reader.run(system, nodes) {
        Ok(true) => Ok(()),
        Ok(false) => Err(Error::Shape(
            b"a function's form is not where the index says",
        )),
        Err(e) => Err(lisp(e)),
    }
}

fn hash_of(bytes: &[u8]) -> u64 {
    let mut h = Hash::new();
    h.add(bytes);
    h.finish()
}

fn following(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<u32, Error> {
    crate::leasing::following(system, nodes, at, 0)
}
