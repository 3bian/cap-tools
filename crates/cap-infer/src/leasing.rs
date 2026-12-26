// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::window::arena::Arena;

use crate::codec::{NAME_WIDTH, put_name, take_name};
use crate::contract::PARAMS;
use crate::error::Error;
use crate::length::NONE;
use crate::source::{
    binding_name, child, get, head, headed, is_map, is_vector, lookup, next, source, symbol,
};
use crate::text::{Name, Text};

pub const FUNCTIONS: usize = 256;
pub const EDITS: usize = 128;
pub const PASSED: usize = 128;

const NO_CALLER: usize = usize::MAX;

pub const RAW: u8 = 0;
pub const READ: u8 = 1;
pub const WRITE: u8 = 2;
const WHOLE: u8 = 3;

const ENTRY_WIDTH: usize = NAME_WIDTH + PARAMS * 4 + 5;
const PASSED_WIDTH: usize = 10 + NAME_WIDTH;
pub const EDIT_TEXT: usize = 96;
const EDIT_WIDTH: usize = 18 + EDIT_TEXT;

#[derive(Clone, Copy)]
struct Passed {
    caller: usize,
    param: usize,
    callee: Name,
    at: usize,
}

impl Passed {
    fn encode(&self, b: &mut [u8; PASSED_WIDTH]) {
        Field::put64(b, 0, self.caller as u64);
        b[8] = self.param as u8;
        b[9] = self.at as u8;
        put_name(b, 10, &self.callee);
    }

    fn decode(b: &[u8; PASSED_WIDTH]) -> Passed {
        Passed {
            caller: Field::get64(b, 0) as usize,
            param: b[8] as usize,
            at: b[9] as usize,
            callee: take_name(b, 10),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Entry {
    pub name: Name,
    pub lease: [u8; PARAMS],
    pub slice: [u8; PARAMS],
    pub slice_len: [u8; PARAMS],
    pub slice_called: [u8; PARAMS],
    pub proven: bool,
    pub taken: bool,
    pub from: usize,
    pub result: u8,
    pub initializes: u8,
    pub unread: u8,
    pub unproven_init: bool,
}

impl Entry {
    fn empty() -> Entry {
        Entry {
            name: Name::new(),
            lease: [RAW; PARAMS],
            slice: [RAW; PARAMS],
            slice_len: [NONE; PARAMS],
            slice_called: [0; PARAMS],
            proven: false,
            taken: false,
            from: PARAMS,
            result: RAW,
            initializes: 0,
            unread: 0,
            unproven_init: false,
        }
    }

    pub fn leased(&self, i: usize) -> u8 {
        if i >= PARAMS || !self.proven || self.taken {
            return RAW;
        }
        self.lease[i]
    }

    pub fn sliced(&self, i: usize) -> u8 {
        if i >= PARAMS
            || !self.proven
            || self.taken
            || self.lease[i] != RAW
            || self.slice_called[i] == 0
        {
            return RAW;
        }
        self.slice[i]
    }

    fn encode(&self, b: &mut [u8; ENTRY_WIDTH]) {
        put_name(b, 0, &self.name);
        let mut at = NAME_WIDTH;
        let mut i = 0;
        while i < PARAMS {
            b[at + i] = self.lease[i];
            b[at + PARAMS + i] = self.slice[i];
            b[at + PARAMS * 2 + i] = self.slice_len[i];
            b[at + PARAMS * 3 + i] = self.slice_called[i];
            i += 1;
        }
        at += PARAMS * 4;
        b[at] = (self.proven as u8) | ((self.taken as u8) << 1) | ((self.unproven_init as u8) << 2);
        b[at + 1] = self.from as u8;
        b[at + 2] = self.result;
        b[at + 3] = self.initializes;
        b[at + 4] = self.unread;
    }

    fn decode(b: &[u8; ENTRY_WIDTH]) -> Entry {
        let mut e = Entry::empty();
        e.name = take_name(b, 0);
        let mut at = NAME_WIDTH;
        let mut i = 0;
        while i < PARAMS {
            e.lease[i] = b[at + i];
            e.slice[i] = b[at + PARAMS + i];
            e.slice_len[i] = b[at + PARAMS * 2 + i];
            e.slice_called[i] = b[at + PARAMS * 3 + i];
            i += 1;
        }
        at += PARAMS * 4;
        let flags = b[at];
        e.proven = flags & 1 != 0;
        e.taken = flags & 2 != 0;
        e.unproven_init = flags & 4 != 0;
        e.from = b[at + 1] as usize;
        e.result = b[at + 2];
        e.initializes = b[at + 3];
        e.unread = b[at + 4];
        e
    }
}

#[derive(Clone, Copy)]
pub struct Edit {
    pub start: u64,
    pub stop: u64,
    pub text: [u8; EDIT_TEXT],
    pub length: usize,
}

impl Edit {
    fn encode(&self, b: &mut [u8; EDIT_WIDTH]) {
        Field::put64(b, 0, self.start);
        Field::put64(b, 8, self.stop);
        b[16] = self.length as u8;
        b[17] = (self.length >> 8) as u8;
        b[18..18 + EDIT_TEXT].copy_from_slice(&self.text);
    }

    fn decode(b: &[u8; EDIT_WIDTH]) -> Edit {
        let mut text = [0u8; EDIT_TEXT];
        text.copy_from_slice(&b[18..18 + EDIT_TEXT]);
        Edit {
            start: Field::get64(b, 0),
            stop: Field::get64(b, 8),
            length: b[16] as usize | (b[17] as usize) << 8,
            text,
        }
    }
}

pub struct Edits {
    arena: Option<Arena>,
    pub count: usize,
}

impl Edits {
    pub fn new() -> Edits {
        Edits {
            arena: Arena::new(EDIT_WIDTH, EDITS),
            count: 0,
        }
    }

    pub fn finish(&mut self) {
        if let Some(a) = &mut self.arena {
            a.free();
        }
        self.arena = None;
        self.count = 0;
    }

    pub fn clear(&mut self) {
        if let Some(a) = &mut self.arena {
            a.clear();
        }
        self.count = 0;
    }

    pub fn get(&self, index: usize) -> Option<Edit> {
        let a = &self.arena?;
        let mut b = [0u8; EDIT_WIDTH];
        if a.get(index, &mut b) {
            Some(Edit::decode(&b))
        } else {
            None
        }
    }

    fn set(&self, index: usize, e: &Edit) {
        if let Some(a) = &self.arena {
            let mut b = [0u8; EDIT_WIDTH];
            e.encode(&mut b);
            let _ = a.set(index, &b);
        }
    }

    pub fn push(&mut self, start: u64, stop: u64, text: &[u8]) -> bool {
        if text.len() > EDIT_TEXT {
            return false;
        }
        let a = match &mut self.arena {
            Some(a) => a,
            None => return false,
        };
        let mut e = Edit {
            start,
            stop,
            text: [0; EDIT_TEXT],
            length: text.len(),
        };
        e.text[..text.len()].copy_from_slice(text);
        let mut b = [0u8; EDIT_WIDTH];
        e.encode(&mut b);
        if a.push(&b).is_none() {
            return false;
        }
        self.count = a.length();
        true
    }

    pub fn sort(&mut self) {
        let mut a = 1;
        while a < self.count {
            let mut b = a;
            while b > 0 {
                let prev = match self.get(b - 1) {
                    Some(e) => e,
                    None => break,
                };
                let cur = match self.get(b) {
                    Some(e) => e,
                    None => break,
                };
                if prev.start > cur.start {
                    self.set(b - 1, &cur);
                    self.set(b, &prev);
                    b -= 1;
                } else {
                    break;
                }
            }
            a += 1;
        }
    }
}

pub struct Leasing {
    entries: Option<Arena>,
    passed: Option<Arena>,
    region_records: Option<Arena>,
    pub edits: Edits,
}

impl Leasing {
    pub fn new() -> Leasing {
        Leasing {
            entries: Arena::new(ENTRY_WIDTH, FUNCTIONS),
            passed: Arena::new(PASSED_WIDTH, PASSED),
            region_records: Arena::new(NAME_WIDTH, 64),
            edits: Edits::new(),
        }
    }

    pub fn finish(&mut self) {
        if let Some(a) = &mut self.entries {
            a.free();
        }
        self.entries = None;
        if let Some(a) = &mut self.passed {
            a.free();
        }
        self.passed = None;
        if let Some(a) = &mut self.region_records {
            a.free();
        }
        self.region_records = None;
        self.edits.finish();
    }

    pub fn note_record(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let h = match head(system, nodes, 0)? {
            Some(h) if h.is(b"record") => h,
            _ => return Ok(()),
        };
        let _ = h;
        let name_node = child(system, nodes, 0, 1)?;
        let attr_node = next(system, nodes, name_node)?;
        if !is_map(system, nodes, attr_node)? {
            return Ok(());
        }
        if lookup(system, nodes, attr_node, b":regions")? == NO_NODE {
            return Ok(());
        }
        if let Some(name) = symbol(system, nodes, name_node)?
            && !self.is_region_record(&name)
            && let Some(a) = &mut self.region_records
        {
            let mut b = [0u8; NAME_WIDTH];
            put_name(&mut b, 0, &name);
            let _ = a.push(&b);
        }
        Ok(())
    }

    fn is_region_record(&self, name: &Name) -> bool {
        let a = match &self.region_records {
            Some(a) => a,
            None => return false,
        };
        let n = a.length();
        let mut b = [0u8; NAME_WIDTH];
        let mut i = 0;
        while i < n {
            if a.get(i, &mut b) && take_name(&b, 0) == *name {
                return true;
            }
            i += 1;
        }
        false
    }

    fn count(&self) -> usize {
        match &self.entries {
            Some(a) => a.length(),
            None => 0,
        }
    }

    fn passed_count(&self) -> usize {
        match &self.passed {
            Some(a) => a.length(),
            None => 0,
        }
    }

    fn get_entry(&self, index: usize) -> Option<Entry> {
        let a = &self.entries?;
        let mut b = [0u8; ENTRY_WIDTH];
        if a.get(index, &mut b) {
            Some(Entry::decode(&b))
        } else {
            None
        }
    }

    fn set_entry(&self, index: usize, e: &Entry) {
        if let Some(a) = &self.entries {
            let mut b = [0u8; ENTRY_WIDTH];
            e.encode(&mut b);
            let _ = a.set(index, &b);
        }
    }

    fn push_entry(&mut self, e: &Entry) -> Option<usize> {
        let a = self.entries.as_mut()?;
        let mut b = [0u8; ENTRY_WIDTH];
        e.encode(&mut b);
        a.push(&b)
    }

    fn get_passed(&self, index: usize) -> Option<Passed> {
        let a = &self.passed?;
        let mut b = [0u8; PASSED_WIDTH];
        if a.get(index, &mut b) {
            Some(Passed::decode(&b))
        } else {
            None
        }
    }

    fn push_passed(&mut self, u: &Passed) -> bool {
        let a = match &mut self.passed {
            Some(a) => a,
            None => return false,
        };
        let mut b = [0u8; PASSED_WIDTH];
        u.encode(&mut b);
        a.push(&b).is_some()
    }

    fn truncate_passed(&mut self, keep: usize) {
        let old = match &self.passed {
            Some(a) if keep < a.length() => a,
            _ => return,
        };
        let mut fresh = match Arena::new(PASSED_WIDTH, keep.max(PASSED)) {
            Some(a) => a,
            None => return,
        };
        let mut b = [0u8; PASSED_WIDTH];
        let mut i = 0;
        while i < keep {
            if old.get(i, &mut b) {
                let _ = fresh.push(&b);
            }
            i += 1;
        }
        if let Some(a) = &mut self.passed {
            a.free();
        }
        self.passed = Some(fresh);
    }

    fn find(&self, name: &Name) -> Option<usize> {
        let a = &self.entries?;
        let n = a.length();
        let mut b = [0u8; ENTRY_WIDTH];
        let mut i = 0;
        while i < n {
            if a.get(i, &mut b) && take_name(&b, 0) == *name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn replace(&mut self, e: Entry) {
        if let Some(k) = self.find(&e.name) {
            self.set_entry(k, &e);
        }
    }

    pub fn entry(&self, name: &Name) -> Option<Entry> {
        match self.find(name) {
            Some(i) => self.get_entry(i),
            None => None,
        }
    }

    pub fn note_function(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        proven: bool,
        initializes: u8,
        unread: u8,
    ) -> Result<(), Error> {
        let name_node = child(system, nodes, 0, 1)?;
        let name = match symbol(system, nodes, name_node)? {
            Some(n) => n,
            None => return Ok(()),
        };
        let mut params = next(system, nodes, name_node)?;
        if is_map(system, nodes, params)? {
            params = next(system, nodes, params)?;
        }
        if params == NO_NODE {
            return Ok(());
        }
        let result = next(system, nodes, params)?;
        let body = next(system, nodes, result)?;
        let mut e = Entry::empty();
        e.name = name;
        e.proven = proven && !mentions_unsafe(system, nodes, body)?;
        e.initializes = initializes;
        e.unread = unread & !initializes;
        let lease_result = is_lease(system, nodes, result)?;
        if lease_result && let Some(m) = lease_mode(system, nodes, result)? {
            e.result = m;
        }
        let start = self.passed_count();
        let caller = match self.find(&name) {
            Some(_) => NO_CALLER,
            None => self.count(),
        };
        let mut pnames = [Name::new(); PARAMS];
        let mut pcount = 0usize;
        let mut scan_p = get(system, nodes, params)?.first;
        while scan_p != NO_NODE && pcount < PARAMS {
            let t = next(system, nodes, scan_p)?;
            if t == NO_NODE {
                break;
            }
            if let Some(pn) = symbol(system, nodes, scan_p)? {
                pnames[pcount] = pn;
            }
            let mut after = next(system, nodes, t)?;
            if is_map(system, nodes, after)? {
                after = next(system, nodes, after)?;
            }
            scan_p = after;
            pcount += 1;
        }
        let mut p = get(system, nodes, params)?.first;
        let mut i = 0;
        while p != NO_NODE && i < PARAMS {
            let t = next(system, nodes, p)?;
            if t == NO_NODE {
                break;
            }
            let mut after = next(system, nodes, t)?;
            let map = is_map(system, nodes, after)?;
            let has_initializes = map && lookup(system, nodes, after, b":initializes")? != NO_NODE;
            if has_initializes {
                if initializes & (1 << i) == 0 {
                    e.unproven_init = true;
                }
                e.initializes &= !(1 << i);
            }
            if has_initializes || map && lookup(system, nodes, after, b":unread")? != NO_NODE {
                e.unread &= !(1 << i);
            }
            let counted_node = if map {
                let mut cn = lookup(system, nodes, after, b":counted-by")?;
                if cn == NO_NODE {
                    cn = lookup(system, nodes, after, b":sized-by")?;
                }
                if cn == NO_NODE {
                    cn = lookup(system, nodes, after, b":counted-by-or-null")?;
                }
                if cn == NO_NODE {
                    cn = lookup(system, nodes, after, b":sized-by-or-null")?;
                }
                if cn == NO_NODE {
                    cn = lookup(system, nodes, after, b":ended-by")?;
                }
                cn
            } else {
                NO_NODE
            };
            if is_plain_pointer(system, nodes, t)?
                && let Some(pn) = symbol(system, nodes, p)?
            {
                let (mut class, returned) =
                    self.classify(system, nodes, body, &pn, lease_result, caller, i)?;
                if has_initializes && class != WRITE {
                    class = RAW;
                }
                e.lease[i] = class;
                if returned && class != RAW {
                    e.from = i;
                }
                if class == RAW
                    && counted_node != NO_NODE
                    && let Some(cn) = symbol(system, nodes, counted_node)?
                {
                    let mut len_idx = NONE;
                    let mut j = 0;
                    while j < pcount {
                        if pnames[j] == cn && j != i {
                            len_idx = j as u8;
                            break;
                        }
                        j += 1;
                    }
                    if len_idx != NONE {
                        let sclass = classify_slice(system, nodes, body, &pn)?;
                        if sclass != RAW {
                            e.slice[i] = sclass;
                            e.slice_len[i] = len_idx;
                        }
                    }
                }
            }
            if is_map(system, nodes, after)? {
                after = next(system, nodes, after)?;
            }
            p = after;
            i += 1;
        }
        match self.find(&name) {
            Some(k) => {
                if let Some(mut old) = self.get_entry(k) {
                    old.proven = false;
                    old.initializes = 0;
                    old.unread = 0;
                    self.set_entry(k, &old);
                }
            }
            None => {
                let _ = self.push_entry(&e);
            }
        }
        if caller >= self.count() {
            self.truncate_passed(start);
        }
        Ok(())
    }

    pub fn forget(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let name_node = child(system, nodes, 0, 1)?;
        let name = match symbol(system, nodes, name_node)? {
            Some(n) => n,
            None => return Ok(()),
        };
        if let Some(k) = self.find(&name) {
            let n = self.count();
            let mut fresh_e = match Arena::new(ENTRY_WIDTH, n.max(FUNCTIONS)) {
                Some(a) => a,
                None => return Ok(()),
            };
            let mut i = 0;
            while i < n {
                if i != k
                    && let Some(e) = self.get_entry(i)
                {
                    let mut b = [0u8; ENTRY_WIDTH];
                    e.encode(&mut b);
                    let _ = fresh_e.push(&b);
                }
                i += 1;
            }
            if let Some(a) = &mut self.entries {
                a.free();
            }
            self.entries = Some(fresh_e);

            let pn = self.passed_count();
            let mut fresh_p = match Arena::new(PASSED_WIDTH, pn.max(PASSED)) {
                Some(a) => a,
                None => return Ok(()),
            };
            i = 0;
            while i < pn {
                if let Some(mut u) = self.get_passed(i)
                    && u.caller != k
                {
                    if u.caller > k {
                        u.caller -= 1;
                    }
                    let mut b = [0u8; PASSED_WIDTH];
                    u.encode(&mut b);
                    let _ = fresh_p.push(&b);
                }
                i += 1;
            }
            if let Some(a) = &mut self.passed {
                a.free();
            }
            self.passed = Some(fresh_p);
        }
        Ok(())
    }

    pub fn settle_passed(&mut self) {
        let pn = self.passed_count();
        let mut changed = true;
        while changed {
            changed = false;
            let mut r = 0;
            while r < pn {
                let u = match self.get_passed(r) {
                    Some(u) => u,
                    None => break,
                };
                r += 1;
                let mut caller_e = match self.get_entry(u.caller) {
                    Some(e) => e,
                    None => continue,
                };
                let caller = caller_e.leased(u.param);
                let callee = self.find(&u.callee);
                let mut callee_e = match callee {
                    Some(k) => self.get_entry(k),
                    None => None,
                };
                let class = match callee_e {
                    Some(e) => e.leased(u.at),
                    None => RAW,
                };
                if caller == RAW && class != RAW {
                    if let (Some(k), Some(ce)) = (callee, &mut callee_e) {
                        ce.lease[u.at] = RAW;
                        self.set_entry(k, ce);
                        changed = true;
                    }
                } else if class == RAW && caller != RAW {
                    caller_e.lease[u.param] = RAW;
                    self.set_entry(u.caller, &caller_e);
                    changed = true;
                } else if class == WRITE && caller == READ {
                    caller_e.lease[u.param] = WRITE;
                    self.set_entry(u.caller, &caller_e);
                    changed = true;
                }
            }
        }
    }

    pub fn scan_form(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let mut caller = NO_CALLER;
        if headed(system, nodes, 0, b"defn")? {
            let name_node = child(system, nodes, 0, 1)?;
            if let Some(name) = symbol(system, nodes, name_node)?
                && let Some(k) = self.find(&name)
            {
                caller = k;
            }
        }
        let mut at = 0u32;
        while at != NO_NODE {
            let n = get(system, nodes, at)?;
            if n.kind == Kind::List && n.first != NO_NODE {
                if let Some(h) = head(system, nodes, at)?
                    && let Some(k) = self.find(&h)
                {
                    self.call(system, nodes, &n, k, caller)?;
                }
            } else if n.kind == Kind::Symbol {
                self.use_of_name(system, nodes, at, &n)?;
            }
            at = following(system, nodes, at, 0)?;
        }
        Ok(())
    }

    fn call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        n: &Node,
        k: usize,
        caller: usize,
    ) -> Result<(), Error> {
        let mut e = match self.get_entry(k) {
            Some(e) => e,
            None => return Ok(()),
        };
        let mut roots = [Name::new(); PARAMS];
        let mut arg_nodes = [NO_NODE; PARAMS];
        let mut a = get(system, nodes, n.first)?.next;
        let mut argc = 0;
        while a != NO_NODE && argc < PARAMS {
            arg_nodes[argc] = a;
            a = next(system, nodes, a)?;
            argc += 1;
        }
        let mut i = 0;
        while i < argc {
            let a = arg_nodes[i];
            let class = e.lease[i];
            if class != RAW {
                let mut root = self.addressed_root(system, nodes, a)?;
                if root.is_none() {
                    root = self.passed_whole(system, nodes, a, caller, &e.name, i)?;
                }
                match root {
                    Some((r, mode)) if mode == WRITE || mode == class => roots[i] = r,
                    _ => e.lease[i] = RAW,
                }
            }
            if e.slice[i] != RAW {
                let lp = e.slice_len[i] as usize;
                let non_nil_sym = match symbol(system, nodes, a)? {
                    Some(s) => !s.is(b"nil"),
                    None => false,
                };
                let ok_arg = lp < argc
                    && (headed(system, nodes, a, b"slice-from-raw")?
                        || headed(system, nodes, a, b"addr-of")?
                        || non_nil_sym);
                if ok_arg {
                    e.slice_called[i] = 1;
                } else {
                    e.slice[i] = RAW;
                }
            }
            i += 1;
        }
        let mut x = 0;
        while x < PARAMS {
            let mut y = x + 1;
            while y < PARAMS {
                let cx = e.lease[x];
                let cy = e.lease[y];
                if cx != RAW
                    && cy != RAW
                    && (cx == WRITE || cy == WRITE)
                    && !roots[x].is_empty()
                    && roots[x] == roots[y]
                {
                    e.lease[x] = RAW;
                    e.lease[y] = RAW;
                }
                y += 1;
            }
            x += 1;
        }
        let mut x = 0;
        while x < argc {
            if e.lease[x] == WRITE && !roots[x].is_empty() {
                let mut y = 0;
                while y < argc {
                    if y != x && subtree_mentions_symbol(system, nodes, arg_nodes[y], &roots[x], 0)?
                    {
                        e.lease[x] = RAW;
                        break;
                    }
                    y += 1;
                }
            }
            x += 1;
        }
        self.set_entry(k, &e);
        Ok(())
    }

    fn passed_whole(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
        caller: usize,
        callee: &Name,
        at: usize,
    ) -> Result<Option<(Name, u8)>, Error> {
        let name = match symbol(system, nodes, a)? {
            Some(s) if caller < self.count() => s,
            _ => return Ok(None),
        };
        let caller_e = match self.get_entry(caller) {
            Some(e) => e,
            None => return Ok(None),
        };
        let pn = self.passed_count();
        let mut r = 0;
        while r < pn {
            let u = match self.get_passed(r) {
                Some(u) => u,
                None => break,
            };
            r += 1;
            if u.caller == caller
                && u.at == at
                && u.callee == *callee
                && parameter(system, nodes, &name)? == Some(u.param)
            {
                let mode = caller_e.leased(u.param);
                return Ok(if mode == RAW {
                    None
                } else {
                    Some((name, mode))
                });
            }
        }
        Ok(None)
    }

    fn use_of_name(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        n: &Node,
    ) -> Result<(), Error> {
        let name = match symbol(system, nodes, at)? {
            Some(s) => s,
            None => return Ok(()),
        };
        let k = match self.find(&name) {
            Some(k) => k,
            None => return Ok(()),
        };
        if n.parent != NO_NODE {
            let p = get(system, nodes, n.parent)?;
            if p.first == at {
                return Ok(());
            }
            if let Some(h) = head(system, nodes, n.parent)?
                && (h.is(b"defn") || h.is(b"declare") || h.is(b"extern"))
                && child(system, nodes, n.parent, 1)? == at
            {
                return Ok(());
            }
        }
        if let Some(mut e) = self.get_entry(k) {
            e.taken = true;
            self.set_entry(k, &e);
        }
        Ok(())
    }

    pub fn edits_for(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        self.edits.clear();
        let origin = nodes.origin;
        if let Some(h) = head(system, nodes, 0)?
            && (h.is(b"defn") || h.is(b"declare") || h.is(b"extern"))
        {
            let name_node = child(system, nodes, 0, 1)?;
            let mut params = next(system, nodes, name_node)?;
            if is_map(system, nodes, params)? {
                params = next(system, nodes, params)?;
            }
            if params != NO_NODE && is_vector(system, nodes, params)? {
                let entry = match symbol(system, nodes, name_node)? {
                    Some(name) if !h.is(b"extern") => self.entry(&name),
                    _ => None,
                };
                let mut p = get(system, nodes, params)?.first;
                let mut i = 0;
                let mut from = Name::new();
                let mut lease_params = 0usize;
                let mut lease_param_ends = [0u64; 32];
                let mut raw_ptrs = [Name::new(); PARAMS];
                let mut raw_count = 0usize;
                while p != NO_NODE {
                    let t = next(system, nodes, p)?;
                    if t == NO_NODE {
                        break;
                    }
                    let (class, sclass) = match entry {
                        Some(e) if i < PARAMS => (e.leased(i), e.sliced(i)),
                        _ => (RAW, RAW),
                    };
                    if class != RAW {
                        let first = get(system, nodes, t)?.first;
                        let hn = get(system, nodes, first)?;
                        let text: &[u8] = if class == WRITE {
                            b"lease write"
                        } else {
                            b"lease read"
                        };
                        let s = hn.start.offset - origin;
                        self.edits.push(s, s + hn.length, text);
                        let tn = get(system, nodes, t)?;
                        if lease_params < lease_param_ends.len() {
                            lease_param_ends[lease_params] =
                                tn.start.offset - origin + tn.length - 1;
                            lease_params += 1;
                        }
                    } else if sclass != RAW {
                        let first = get(system, nodes, t)?.first;
                        let hn = get(system, nodes, first)?;
                        let text: &[u8] = if sclass == WRITE {
                            b"slice-mut"
                        } else {
                            b"slice"
                        };
                        let s = hn.start.offset - origin;
                        self.edits.push(s, s + hn.length, text);
                        let tn = get(system, nodes, t)?;
                        if lease_params < lease_param_ends.len() {
                            lease_param_ends[lease_params] =
                                tn.start.offset - origin + tn.length - 1;
                            lease_params += 1;
                        }
                    } else if is_lease(system, nodes, t)? {
                        let tn = get(system, nodes, t)?;
                        if lease_params < lease_param_ends.len() {
                            lease_param_ends[lease_params] =
                                tn.start.offset - origin + tn.length - 1;
                            lease_params += 1;
                        }
                    } else if raw_count < PARAMS
                        && is_plain_pointer(system, nodes, t)?
                        && let Some(pn) = symbol(system, nodes, p)?
                    {
                        raw_ptrs[raw_count] = pn;
                        raw_count += 1;
                    }
                    if let Some(e) = entry
                        && i < PARAMS
                        && i == e.from
                        && e.leased(i) != RAW
                        && let Some(pn) = symbol(system, nodes, p)?
                    {
                        from = pn;
                    }
                    let mut after = next(system, nodes, t)?;
                    let map = is_map(system, nodes, after)?;
                    if let Some(e) = entry
                        && i < PARAMS
                    {
                        if e.initializes & (1 << i) != 0
                            && !(map && lookup(system, nodes, after, b":initializes")? != NO_NODE)
                        {
                            self.key_edit(system, nodes, t, b":initializes")?;
                        }
                        if self.unread_written(&e) & (1 << i) != 0 {
                            self.key_edit(system, nodes, t, b":unread")?;
                        }
                    }
                    if map {
                        after = next(system, nodes, after)?;
                    }
                    p = after;
                    i += 1;
                }
                let result = next(system, nodes, params)?;
                let result_region_rec = !is_lease(system, nodes, result)?
                    && match symbol(system, nodes, result)? {
                        Some(ref rn) => self.is_region_record(rn),
                        None => false,
                    };
                if is_lease(system, nodes, result)? {
                    let r = get(system, nodes, result)?;
                    let end = r.start.offset - origin + r.length - 1;
                    if from.length > 0 {
                        let mut text = [0u8; 32];
                        let n = from.length + 7;
                        if n <= text.len() {
                            text[..7].copy_from_slice(b" :from ");
                            text[7..n].copy_from_slice(from.get());
                            self.edits.push(end, end, &text[..n]);
                        }
                    } else if lease_params == 0 {
                        self.edits.push(end, end, b" :region static");
                    } else if lease_params > 1 {
                        let mut li = 0;
                        while li < lease_params {
                            let pe = lease_param_ends[li];
                            self.edits.push(pe, pe, b" :region r0");
                            li += 1;
                        }
                        self.edits.push(end, end, b" :region r0");
                    }
                    if h.is(b"defn") && raw_count > 0 {
                        let body = next(system, nodes, result)?;
                        if body != NO_NODE {
                            self.wrap_raw_lease_returns(
                                system,
                                nodes,
                                body,
                                &raw_ptrs[..raw_count],
                                origin,
                            )?;
                        }
                    }
                } else if result_region_rec {
                    let r = get(system, nodes, result)?;
                    let start = r.start.offset - origin;
                    let end = start + r.length;
                    if from.length > 0 {
                        let mut text = [0u8; 40];
                        let n = from.length + 8;
                        if n <= text.len() {
                            text[..7].copy_from_slice(b" :from ");
                            text[7..7 + from.length].copy_from_slice(from.get());
                            text[7 + from.length] = b')';
                            self.edits.push(start, start, b"(");
                            self.edits.push(end, end, &text[..n]);
                        }
                    } else if lease_params == 0 {
                        self.edits.push(start, start, b"(");
                        self.edits.push(end, end, b" :region static)");
                    } else if lease_params > 1 {
                        let mut li = 0;
                        while li < lease_params {
                            let pe = lease_param_ends[li];
                            self.edits.push(pe, pe, b" :region r0");
                            li += 1;
                        }
                        self.edits.push(start, start, b"(");
                        self.edits.push(end, end, b" :region r0)");
                    }
                }
                if h.is(b"defn") {
                    let body = next(system, nodes, result)?;
                    if body != NO_NODE {
                        if let Some(e) = entry
                            && e.unproven_init
                        {
                            let first_n = get(system, nodes, body)?;
                            let mut last = body;
                            let mut cur = next(system, nodes, body)?;
                            while cur != NO_NODE {
                                last = cur;
                                cur = next(system, nodes, cur)?;
                            }
                            let last_n = get(system, nodes, last)?;
                            let start = first_n.start.offset - origin;
                            let stop = last_n.start.offset - origin + last_n.length;
                            self.edits.push(
                                start,
                                start,
                                b"(unsafe {:ignore :temporal, :safety \"unproven: partial constructor init\"} ",
                            );
                            self.edits.push(stop, stop, b" (return))");
                        } else {
                            self.wrap_uninit_raw_out_lets(system, nodes, body, origin)?;
                        }
                    } else if let Some(e) = entry
                        && e.unproven_init
                    {
                        let res_n = get(system, nodes, result)?;
                        let at = res_n.start.offset - origin + res_n.length;
                        self.edits.push(
                            at,
                            at,
                            b"\n(unsafe {:ignore :temporal, :safety \"unproven: partial constructor init\"} (return))",
                        );
                    }
                }
            }
        }
        let mut at = 0u32;
        while at != NO_NODE {
            let n = get(system, nodes, at)?;
            if n.kind == Kind::List
                && n.first != NO_NODE
                && let Some(h) = head(system, nodes, at)?
                && let Some(e) = self.entry(&h)
            {
                let mut arg_nodes = [NO_NODE; PARAMS];
                let mut a = get(system, nodes, n.first)?.next;
                let mut argc = 0;
                while a != NO_NODE && argc < PARAMS {
                    arg_nodes[argc] = a;
                    a = next(system, nodes, a)?;
                    argc += 1;
                }
                let mut i = 0;
                while i < argc {
                    let a = arg_nodes[i];
                    let class = e.leased(i);
                    let sclass = e.sliced(i);
                    if class != RAW && get(system, nodes, a)?.kind == Kind::List {
                        let first = get(system, nodes, a)?.first;
                        let hn = get(system, nodes, first)?;
                        let text: &[u8] = if class == WRITE {
                            b"borrow-mut"
                        } else {
                            b"borrow"
                        };
                        let s = hn.start.offset - origin;
                        self.edits.push(s, s + hn.length, text);
                    } else if sclass != RAW
                        && !headed(system, nodes, a, b"slice-from-raw")?
                        && (e.slice_len[i] as usize) < argc
                    {
                        let len_node = arg_nodes[e.slice_len[i] as usize];
                        let an = get(system, nodes, a)?;
                        let mut t = Text::new();
                        t.put(b"(slice-from-raw ");
                        source(system, nodes, a, &mut t)?;
                        t.put(b" ");
                        source(system, nodes, len_node, &mut t)?;
                        t.put(b")");
                        if !t.full && t.length <= EDIT_TEXT {
                            let s = an.start.offset - origin;
                            self.edits.push(s, s + an.length, t.get());
                        }
                    }
                    i += 1;
                }
            }
            at = following(system, nodes, at, 0)?;
        }
        self.edits.sort();
        Ok(())
    }
}

impl Leasing {
    fn wrap_raw_lease_returns(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        body: u32,
        raw_ptrs: &[Name],
        origin: u64,
    ) -> Result<(), Error> {
        let mut stmt = body;
        while stmt != NO_NODE {
            self.walk_raw_returns(system, nodes, stmt, raw_ptrs, origin, 0)?;
            stmt = next(system, nodes, stmt)?;
        }
        Ok(())
    }

    fn walk_raw_returns(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        raw_ptrs: &[Name],
        origin: u64,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > 256 {
            return Ok(());
        }
        let n = get(system, nodes, node)?;
        if n.kind != Kind::List {
            return Ok(());
        }
        if headed(system, nodes, node, b"unsafe")? {
            return Ok(());
        }
        if headed(system, nodes, node, b"return")? {
            let expr = child(system, nodes, node, 1)?;
            if expr != NO_NODE && borrows_raw_ptr(system, nodes, expr, raw_ptrs, 0)? {
                let start = n.start.offset - origin;
                let stop = start + n.length;
                self.edits.push(
                    start,
                    start,
                    b"(unsafe {:ignore :temporal, :safety \"unproven: lease from raw pointer\"} ",
                );
                if stop > start {
                    self.edits.push(stop - 1, stop, b"))");
                }
            }
            return Ok(());
        }
        let mut c = n.first;
        while c != NO_NODE {
            self.walk_raw_returns(system, nodes, c, raw_ptrs, origin, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    fn wrap_uninit_raw_out_lets(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        body: u32,
        origin: u64,
    ) -> Result<(), Error> {
        let mut stmt = body;
        while stmt != NO_NODE {
            self.walk_uninit_lets(system, nodes, stmt, origin, 0)?;
            stmt = next(system, nodes, stmt)?;
        }
        Ok(())
    }

    fn walk_uninit_lets(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        origin: u64,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > 256 {
            return Ok(());
        }
        let n = get(system, nodes, node)?;
        if n.kind != Kind::List {
            return Ok(());
        }
        if headed(system, nodes, node, b"unsafe")? {
            return Ok(());
        }
        if headed(system, nodes, node, b"let")? {
            let bindings = child(system, nodes, node, 1)?;
            let let_body = if bindings != NO_NODE {
                next(system, nodes, bindings)?
            } else {
                NO_NODE
            };
            if bindings != NO_NODE && let_body != NO_NODE && is_vector(system, nodes, bindings)? {
                let mut found = false;
                let mut b = get(system, nodes, bindings)?.first;
                while b != NO_NODE {
                    let v = next(system, nodes, b)?;
                    if v == NO_NODE {
                        break;
                    }
                    let (name_at, _) = binding_name(system, nodes, b)?;
                    if let Some(var_name) = symbol(system, nodes, name_at)?
                        && is_uninit_expr(system, nodes, v)?
                        && (self.passes_addr_of_raw_out(system, nodes, let_body, &var_name, 0)?
                            || self.written_in_control_flow(
                                system, nodes, let_body, &var_name, false, 0,
                            )?)
                    {
                        found = true;
                        break;
                    }
                    b = next(system, nodes, v)?;
                }
                if found {
                    let first_n = get(system, nodes, let_body)?;
                    let mut last = let_body;
                    let mut cur = next(system, nodes, let_body)?;
                    while cur != NO_NODE {
                        last = cur;
                        cur = next(system, nodes, cur)?;
                    }
                    let last_n = get(system, nodes, last)?;
                    let start = first_n.start.offset - origin;
                    let stop = last_n.start.offset - origin + last_n.length;
                    self.edits.push(
                        start,
                        start,
                        b"(unsafe {:ignore :temporal, :safety \"unproven: out-param via raw ptr\"} ",
                    );
                    self.edits.push(stop, stop, b")");
                    return Ok(());
                }
            }
        }
        let mut c = n.first;
        while c != NO_NODE {
            self.walk_uninit_lets(system, nodes, c, origin, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    fn passes_addr_of_raw_out(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        first_stmt: u32,
        var: &Name,
        depth: u32,
    ) -> Result<bool, Error> {
        if depth > 256 {
            return Ok(false);
        }
        let mut cur = first_stmt;
        while cur != NO_NODE {
            let n = get(system, nodes, cur)?;
            if n.kind == Kind::List && n.first != NO_NODE {
                let mut a = get(system, nodes, n.first)?.next;
                let mut idx = 0usize;
                while a != NO_NODE {
                    let is_addr = headed(system, nodes, a, b"addr-of")?;
                    let is_bm = !is_addr && headed(system, nodes, a, b"borrow-mut")?;
                    if is_addr || is_bm {
                        let mut target = child(system, nodes, a, 1)?;
                        while target != NO_NODE
                            && (headed(system, nodes, target, b"index")?
                                || headed(system, nodes, target, b"field")?)
                        {
                            target = child(system, nodes, target, 1)?;
                        }
                        if target != NO_NODE && symbol(system, nodes, target)? == Some(*var) {
                            let callee = match head(system, nodes, cur)? {
                                Some(h) => self.entry(&h),
                                None => None,
                            };
                            let initialized = match callee {
                                Some(e) => {
                                    (is_addr && (e.leased(idx) != RAW || e.sliced(idx) != RAW))
                                        || (idx < 8 && e.initializes & (1 << idx) != 0)
                                }
                                None => false,
                            };
                            if !initialized {
                                return Ok(true);
                            }
                        }
                    }
                    a = next(system, nodes, a)?;
                    idx += 1;
                }
                if self.passes_addr_of_raw_out(system, nodes, n.first, var, depth + 1)? {
                    return Ok(true);
                }
            }
            cur = next(system, nodes, cur)?;
        }
        Ok(false)
    }

    fn written_in_control_flow(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        first_stmt: u32,
        var: &Name,
        in_branch: bool,
        depth: u32,
    ) -> Result<bool, Error> {
        if depth > 256 {
            return Ok(false);
        }
        let mut cur = first_stmt;
        while cur != NO_NODE {
            let n = get(system, nodes, cur)?;
            if n.kind == Kind::List && n.first != NO_NODE {
                let h = head(system, nodes, cur)?;
                let is_set = match &h {
                    Some(name) => name.is(b"set!"),
                    None => false,
                };
                if is_set && in_branch {
                    let mut p = child(system, nodes, cur, 1)?;
                    while p != NO_NODE {
                        if headed(system, nodes, p, b"field")?
                            || headed(system, nodes, p, b"index")?
                        {
                            p = child(system, nodes, p, 1)?;
                        } else {
                            break;
                        }
                    }
                    if p != NO_NODE && symbol(system, nodes, p)? == Some(*var) {
                        return Ok(true);
                    }
                }
                let branch = in_branch
                    || match &h {
                        Some(name) => {
                            name.is(b"if")
                                || name.is(b"while")
                                || name.is(b"for")
                                || name.is(b"loop")
                                || name.is(b"switch")
                                || name.is(b"case")
                                || name.is(b"cond")
                        }
                        None => false,
                    };
                if self.written_in_control_flow(system, nodes, n.first, var, branch, depth + 1)? {
                    return Ok(true);
                }
            }
            cur = next(system, nodes, cur)?;
        }
        Ok(false)
    }

    fn key_edit(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
        key: &[u8],
    ) -> Result<(), Error> {
        let origin = nodes.origin;
        let after = next(system, nodes, t)?;
        let mut text = [0u8; EDIT_TEXT];
        let mut n = 0usize;
        let (at, before, rest): (u64, &[u8], &[u8]) = if is_map(system, nodes, after)? {
            let m = get(system, nodes, after)?;
            let rest: &[u8] = if m.first == NO_NODE {
                b" true"
            } else {
                b" true, "
            };
            (m.start.offset - origin + 1, b"", rest)
        } else {
            let tn = get(system, nodes, t)?;
            (tn.start.offset - origin + tn.length, b" {", b" true}")
        };
        if before.len() + key.len() + rest.len() <= EDIT_TEXT {
            text[..before.len()].copy_from_slice(before);
            n += before.len();
            text[n..n + key.len()].copy_from_slice(key);
            n += key.len();
            text[n..n + rest.len()].copy_from_slice(rest);
            n += rest.len();
            self.edits.push(at, at, &text[..n]);
        }
        Ok(())
    }

    pub fn signatures(
        &self,
        system: &mut System,
        contracts: &mut crate::contracts::Contracts,
    ) -> Result<(), Error> {
        let count = self.count();
        let mut k = 0;
        while k < count {
            let e = match self.get_entry(k) {
                Some(e) => e,
                None => break,
            };
            k += 1;
            let mut any = e.initializes != 0 || self.unread_written(&e) != 0;
            let mut i = 0;
            while i < PARAMS {
                any |= e.leased(i) != RAW || e.sliced(i) != RAW;
                i += 1;
            }
            if !any {
                continue;
            }
            if let Some((index, mut c)) = contracts.find(system, &e.name)? {
                let mut out = [0u8; crate::contract::SHAPE];
                let unread = self.unread_written(&e);
                if let Some(n) = leased_shape(&c.shape[..c.shape_length], &e, unread, &mut out) {
                    c.shape[..n].copy_from_slice(&out[..n]);
                    c.shape_length = n;
                    contracts.set(system, index, &c)?;
                }
            }
        }
        Ok(())
    }

    fn unread_written(&self, e: &Entry) -> u8 {
        if e.taken { 0 } else { e.unread }
    }
}

fn leased_shape(
    shape: &[u8],
    e: &Entry,
    unread: u8,
    out: &mut [u8; crate::contract::SHAPE],
) -> Option<usize> {
    if shape.is_empty() || shape[0] != b'[' {
        return None;
    }
    let mut o = 0usize;
    if !put(out, &mut o, b"[") {
        return None;
    }
    let mut i = 1usize;
    let mut naming = true;
    let mut param = 0usize;
    let mut name: &[u8] = b"";
    let mut from: &[u8] = b"";
    let mut pending: &[u8] = b"";
    while i < shape.len() {
        let c = shape[i];
        if c == b' ' || c == b',' || c == b'\n' {
            if !put(out, &mut o, &shape[i..i + 1]) {
                return None;
            }
            i += 1;
            continue;
        }
        if c == b']' {
            let rest = &shape[i..];
            let mut end = rest.len();
            while end > 0 && (rest[end - 1] == b' ' || rest[end - 1] == b'\n') {
                end -= 1;
            }
            let result = &rest[1..end];
            let mut r = 0;
            while r < result.len() && result[r] == b' ' {
                r += 1;
            }
            let lease = result[r..].starts_with(b"(lease ")
                && result.ends_with(b")")
                && !contains(result, b":from");
            if !from.is_empty() && lease && end > 1 {
                return if put(out, &mut o, &rest[..end - 1])
                    && put(out, &mut o, b" :from ")
                    && put(out, &mut o, from)
                    && put(out, &mut o, &rest[end - 1..])
                {
                    Some(o)
                } else {
                    None
                };
            }
            return if put(out, &mut o, rest) {
                Some(o)
            } else {
                None
            };
        }
        let end = token_end(shape, i);
        let token = &shape[i..end];
        if c == b'{' {
            if !pending.is_empty() && !contains(token, pending) {
                let empty = token.len() == 2;
                if !put(out, &mut o, b"{")
                    || !put(out, &mut o, pending)
                    || !put(out, &mut o, if empty { b" true" } else { b" true, " })
                    || !put(out, &mut o, &token[1..])
                {
                    return None;
                }
                pending = b"";
                i = end;
                continue;
            }
            pending = b"";
        } else if naming {
            naming = false;
            name = token;
        } else {
            naming = true;
            let class = e.leased(param);
            let sclass = e.sliced(param);
            if param == e.from && class != RAW {
                from = name;
            }
            let bit = if param < 8 { 1u8 << param } else { 0 };
            let key: &[u8] = if e.initializes & bit != 0 {
                b":initializes"
            } else if unread & bit != 0 {
                b":unread"
            } else {
                b""
            };
            param += 1;
            if class != RAW && token.len() > 5 && &token[..5] == b"(ptr " {
                let text: &[u8] = if class == WRITE {
                    b"(lease write "
                } else {
                    b"(lease read "
                };
                if !put(out, &mut o, text) || !put(out, &mut o, &token[5..]) {
                    return None;
                }
            } else if sclass != RAW && token.len() > 5 && &token[..5] == b"(ptr " {
                let text: &[u8] = if sclass == WRITE {
                    b"(slice-mut "
                } else {
                    b"(slice "
                };
                if !put(out, &mut o, text) || !put(out, &mut o, &token[5..]) {
                    return None;
                }
            } else if !put(out, &mut o, token) {
                return None;
            }
            i = end;
            let mut j = end;
            while j < shape.len() && (shape[j] == b' ' || shape[j] == b',' || shape[j] == b'\n') {
                j += 1;
            }
            if !key.is_empty() {
                if j < shape.len() && shape[j] == b'{' {
                    pending = key;
                } else if !put(out, &mut o, b" {")
                    || !put(out, &mut o, key)
                    || !put(out, &mut o, b" true}")
                {
                    return None;
                }
            }
            continue;
        }
        if !put(out, &mut o, token) {
            return None;
        }
        i = end;
    }
    Some(o)
}

fn contains(text: &[u8], part: &[u8]) -> bool {
    let mut i = 0;
    while i + part.len() <= text.len() {
        if &text[i..i + part.len()] == part {
            return true;
        }
        i += 1;
    }
    false
}

fn token_end(s: &[u8], i: usize) -> usize {
    let mut j = i;
    let mut depth = 0u32;
    while j < s.len() {
        let c = s[j];
        if c == b'(' || c == b'[' || c == b'{' {
            depth += 1;
        } else if c == b')' || c == b']' || c == b'}' {
            if depth == 0 {
                return j;
            }
            depth -= 1;
            if depth == 0 {
                return j + 1;
            }
        } else if depth == 0 && (c == b' ' || c == b',' || c == b'\n') {
            return j;
        } else if c == b'"' {
            j += 1;
            while j < s.len() && s[j] != b'"' {
                if s[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
        }
        j += 1;
    }
    s.len()
}

fn put(out: &mut [u8; crate::contract::SHAPE], o: &mut usize, text: &[u8]) -> bool {
    if *o + text.len() > out.len() {
        return false;
    }
    out[*o..*o + text.len()].copy_from_slice(text);
    *o += text.len();
    true
}

pub(crate) fn following(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    root: u32,
) -> Result<u32, Error> {
    let n = get(system, nodes, at)?;
    if n.kind == Kind::List && n.first != NO_NODE {
        return Ok(n.first);
    }
    let mut up = at;
    while up != root && up != NO_NODE {
        let u = get(system, nodes, up)?;
        if u.next != NO_NODE {
            return Ok(u.next);
        }
        up = u.parent;
    }
    Ok(NO_NODE)
}

fn is_plain_pointer(system: &mut System, nodes: &mut Nodes, t: u32) -> Result<bool, Error> {
    let n = get(system, nodes, t)?;
    if n.children != 2 {
        return Ok(false);
    }
    Ok(match head(system, nodes, t)? {
        Some(h) => h.is(b"ptr"),
        None => false,
    })
}

fn mentions_unsafe(system: &mut System, nodes: &mut Nodes, mut at: u32) -> Result<bool, Error> {
    while at != NO_NODE {
        let mut inner = at;
        let stop = get(system, nodes, at)?.next;
        while inner != NO_NODE && inner != stop {
            if let Some(h) = head(system, nodes, inner)?
                && h.is(b"unsafe")
            {
                return Ok(true);
            }
            inner = following(system, nodes, inner, at)?;
        }
        at = stop;
    }
    Ok(false)
}

fn classify_slice(
    system: &mut System,
    nodes: &mut Nodes,
    body: u32,
    p: &Name,
) -> Result<u8, Error> {
    let mut class = READ;
    let mut uses = 0usize;
    let mut top = body;
    while top != NO_NODE {
        let stop = get(system, nodes, top)?.next;
        let mut at = top;
        while at != NO_NODE && at != stop {
            let n = get(system, nodes, at)?;
            if n.kind == Kind::Symbol
                && let Some(s) = symbol(system, nodes, at)?
                && s == *p
            {
                uses += 1;
                let parent = n.parent;
                if parent == NO_NODE {
                    return Ok(RAW);
                }
                let ok_head = (headed(system, nodes, parent, b"index")?
                    || headed(system, nodes, parent, b"deref")?)
                    && child(system, nodes, parent, 1)? == at;
                if !ok_head {
                    return Ok(RAW);
                }
                let mut place = parent;
                loop {
                    let up = get(system, nodes, place)?.parent;
                    if up == NO_NODE {
                        break;
                    }
                    if (headed(system, nodes, up, b"field")?
                        || headed(system, nodes, up, b"index")?)
                        && child(system, nodes, up, 1)? == place
                    {
                        place = up;
                        continue;
                    }
                    if headed(system, nodes, up, b"set!")? && child(system, nodes, up, 1)? == place
                    {
                        class = WRITE;
                    } else if headed(system, nodes, up, b"addr-of")?
                        || headed(system, nodes, up, b"asm")?
                        || headed(system, nodes, up, b"unsafe")?
                    {
                        return Ok(RAW);
                    }
                    break;
                }
            }
            at = following(system, nodes, at, top)?;
        }
        top = stop;
    }
    Ok(if uses == 0 { RAW } else { class })
}

impl Leasing {
    #[allow(clippy::too_many_arguments)]
    fn classify(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        body: u32,
        p: &Name,
        lease_result: bool,
        caller: usize,
        param: usize,
    ) -> Result<(u8, bool), Error> {
        let start = self.passed_count();
        let mut class = READ;
        let mut uses = 0;
        let mut returned = false;
        let mut top = body;
        while top != NO_NODE {
            let stop = get(system, nodes, top)?.next;
            let mut at = top;
            while at != NO_NODE && at != stop {
                let n = get(system, nodes, at)?;
                if n.kind == Kind::Symbol
                    && let Some(s) = symbol(system, nodes, at)?
                    && s == *p
                {
                    uses += 1;
                    let mut c = match returned_class(system, nodes, &n, lease_result)? {
                        Some(c) => {
                            returned = true;
                            c
                        }
                        None => use_class(system, nodes, at, &n, lease_result)?,
                    };
                    if c == WHOLE && !self.pass(system, nodes, at, &n, caller, param)? {
                        c = RAW;
                    }
                    match c {
                        RAW => {
                            self.truncate_passed(start);
                            return Ok((RAW, false));
                        }
                        WRITE => class = WRITE,
                        _ => {}
                    }
                }
                at = following(system, nodes, at, top)?;
            }
            top = stop;
        }
        Ok(if uses == 0 {
            (RAW, false)
        } else {
            (class, returned)
        })
    }

    fn pass(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        n: &Node,
        caller: usize,
        param: usize,
    ) -> Result<bool, Error> {
        if caller == NO_CALLER {
            return Ok(false);
        }
        let callee = match head(system, nodes, n.parent)? {
            Some(h) => h,
            None => return Ok(false),
        };
        let first = get(system, nodes, n.parent)?.first;
        let mut a = get(system, nodes, first)?.next;
        let mut position = 0;
        while a != NO_NODE && a != at {
            a = next(system, nodes, a)?;
            position += 1;
        }
        let u = Passed {
            caller,
            param,
            callee,
            at: position,
        };
        Ok(self.push_passed(&u))
    }
}

fn parameter(system: &mut System, nodes: &mut Nodes, p: &Name) -> Result<Option<usize>, Error> {
    let name_node = child(system, nodes, 0, 1)?;
    let mut params = next(system, nodes, name_node)?;
    if is_map(system, nodes, params)? {
        params = next(system, nodes, params)?;
    }
    if params == NO_NODE || !is_vector(system, nodes, params)? {
        return Ok(None);
    }
    let mut at = get(system, nodes, params)?.first;
    let mut i = 0;
    while at != NO_NODE {
        if symbol(system, nodes, at)? == Some(*p) {
            return Ok(Some(i));
        }
        let t = next(system, nodes, at)?;
        at = next(system, nodes, t)?;
        if at != NO_NODE && is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        i += 1;
    }
    Ok(None)
}

fn returned_class(
    system: &mut System,
    nodes: &mut Nodes,
    n: &Node,
    lease_result: bool,
) -> Result<Option<u8>, Error> {
    let deref = n.parent;
    if !lease_result || deref == NO_NODE || !headed(system, nodes, deref, b"deref")? {
        return Ok(None);
    }
    let mut place = deref;
    let mut borrow = get(system, nodes, place)?.parent;
    while borrow != NO_NODE
        && (headed(system, nodes, borrow, b"field")?
            || headed(system, nodes, borrow, b"index")?
            || headed(system, nodes, borrow, b"deref")?)
        && child(system, nodes, borrow, 1)? == place
    {
        place = borrow;
        borrow = get(system, nodes, place)?.parent;
    }
    if borrow == NO_NODE || get(system, nodes, borrow)?.children != 2 {
        return Ok(None);
    }
    let write = headed(system, nodes, borrow, b"borrow-mut")?;
    if !write && !headed(system, nodes, borrow, b"borrow")? {
        return Ok(None);
    }
    let up = get(system, nodes, borrow)?.parent;
    if up == NO_NODE || !headed(system, nodes, up, b"return")? {
        return Ok(None);
    }
    Ok(Some(if write { WRITE } else { READ }))
}

fn is_lease(system: &mut System, nodes: &mut Nodes, t: u32) -> Result<bool, Error> {
    Ok(t != NO_NODE && headed(system, nodes, t, b"lease")? && get(system, nodes, t)?.children == 3)
}

fn use_class(
    system: &mut System,
    nodes: &mut Nodes,
    at: u32,
    n: &Node,
    lease_result: bool,
) -> Result<u8, Error> {
    let deref = n.parent;
    if deref == NO_NODE {
        return Ok(RAW);
    }
    if !headed(system, nodes, deref, b"deref")? {
        if headed(system, nodes, deref, b"index")? {
            return Ok(RAW);
        }
        let whole = get(system, nodes, deref)?.first != at && head(system, nodes, deref)?.is_some();
        return Ok(if whole { WHOLE } else { RAW });
    }
    let d = get(system, nodes, deref)?;
    if d.children != 2 || child(system, nodes, deref, 1)? != at {
        return Ok(RAW);
    }
    let mut place = deref;
    loop {
        let up = get(system, nodes, place)?.parent;
        if up == NO_NODE {
            return Ok(RAW);
        }
        if (headed(system, nodes, up, b"field")?
            || headed(system, nodes, up, b"index")?
            || headed(system, nodes, up, b"deref")?)
            && child(system, nodes, up, 1)? == place
        {
            place = up;
            continue;
        }
        if headed(system, nodes, up, b"set!")? && child(system, nodes, up, 1)? == place {
            return Ok(WRITE);
        }
        if lease_result
            && (headed(system, nodes, up, b"addr-of")?
                || headed(system, nodes, up, b"borrow")?
                || headed(system, nodes, up, b"borrow-mut")?)
        {
            return Ok(if headed(system, nodes, up, b"borrow")? {
                READ
            } else {
                WRITE
            });
        }
        if headed(system, nodes, up, b"addr-of")?
            || headed(system, nodes, up, b"borrow")?
            || headed(system, nodes, up, b"borrow-mut")?
            || headed(system, nodes, up, b"asm")?
            || headed(system, nodes, up, b"unsafe")?
        {
            return Ok(RAW);
        }
        if headed(system, nodes, up, b"set!")? {
            return Ok(READ);
        }
        if (headed(system, nodes, up, b"swap!")?
            || headed(system, nodes, up, b"reset!")?
            || headed(system, nodes, up, b"compare-and-set!")?
            || headed(system, nodes, up, b"compare-and-set-vals!")?)
            && child(system, nodes, up, 1)? == place
        {
            return Ok(WRITE);
        }
        return Ok(READ);
    }
}

impl Leasing {
    fn addressed_root(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
    ) -> Result<Option<(Name, u8)>, Error> {
        let n = get(system, nodes, a)?;
        if n.children != 2 || !headed(system, nodes, a, b"addr-of")? {
            return Ok(None);
        }
        let mut place = child(system, nodes, a, 1)?;
        loop {
            if let Some(s) = symbol(system, nodes, place)? {
                return Ok(Some((s, WRITE)));
            }
            if headed(system, nodes, place, b"field")? || headed(system, nodes, place, b"index")? {
                place = child(system, nodes, place, 1)?;
                continue;
            }
            if !headed(system, nodes, place, b"deref")? || get(system, nodes, place)?.children != 2
            {
                return Ok(None);
            }
            let p = child(system, nodes, place, 1)?;
            if let Some(name) = symbol(system, nodes, p)? {
                return Ok(match bound_lease(system, nodes, &name)? {
                    Some(mode) => Some((name, mode)),
                    None => None,
                });
            }
            let e = match head(system, nodes, p)? {
                Some(h) => match self.entry(&h) {
                    Some(e) if e.from < PARAMS && e.leased(e.from) != RAW && e.result != RAW => e,
                    _ => return Ok(None),
                },
                None => return Ok(None),
            };
            let callee = get(system, nodes, p)?.first;
            let mut arg = next(system, nodes, callee)?;
            let mut i = 0;
            while arg != NO_NODE && i < e.from {
                arg = next(system, nodes, arg)?;
                i += 1;
            }
            if arg == NO_NODE {
                return Ok(None);
            }
            return Ok(match self.addressed_root(system, nodes, arg)? {
                Some((r, mode)) if mode == WRITE || mode == e.result => Some((r, e.result)),
                _ => None,
            });
        }
    }
}

fn bound_lease(system: &mut System, nodes: &mut Nodes, p: &Name) -> Result<Option<u8>, Error> {
    let mut mode = None;
    let mut at = 0u32;
    while at != NO_NODE {
        let n = get(system, nodes, at)?;
        let mut element = at;
        if n.parent != NO_NODE && n.next == NO_NODE && headed(system, nodes, n.parent, b"meta")? {
            element = n.parent;
        }
        let up = get(system, nodes, element)?.parent;
        if n.kind == Kind::Symbol
            && up != NO_NODE
            && is_vector(system, nodes, up)?
            && symbol(system, nodes, at)? == Some(*p)
        {
            let mut t = get(system, nodes, element)?.next;
            if headed(system, nodes, t, b"the")? {
                t = child(system, nodes, t, 1)?;
            }
            match lease_mode(system, nodes, t)? {
                Some(m) if mode != Some(READ) => mode = Some(m),
                Some(_) => {}
                None => return Ok(None),
            }
        }
        at = following(system, nodes, at, 0)?;
    }
    Ok(mode)
}

fn lease_mode(system: &mut System, nodes: &mut Nodes, t: u32) -> Result<Option<u8>, Error> {
    if t == NO_NODE || !headed(system, nodes, t, b"lease")? {
        return Ok(None);
    }
    let mode = child(system, nodes, t, 1)?;
    Ok(match symbol(system, nodes, mode)? {
        Some(m) if m.is(b"write") => Some(WRITE),
        Some(m) if m.is(b"read") => Some(READ),
        _ => None,
    })
}

fn borrows_raw_ptr(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    raw_ptrs: &[Name],
    depth: u32,
) -> Result<bool, Error> {
    if node == NO_NODE || depth > 256 {
        return Ok(false);
    }
    let n = get(system, nodes, node)?;
    if n.kind != Kind::List || headed(system, nodes, node, b"unsafe")? {
        return Ok(false);
    }
    if headed(system, nodes, node, b"borrow")? || headed(system, nodes, node, b"borrow-mut")? {
        let mut p = child(system, nodes, node, 1)?;
        let mut saw_deref = false;
        while p != NO_NODE {
            if headed(system, nodes, p, b"deref")? {
                saw_deref = true;
                p = child(system, nodes, p, 1)?;
            } else if headed(system, nodes, p, b"field")? || headed(system, nodes, p, b"index")? {
                p = child(system, nodes, p, 1)?;
            } else {
                break;
            }
        }
        if saw_deref
            && p != NO_NODE
            && let Some(s) = symbol(system, nodes, p)?
        {
            let mut i = 0;
            while i < raw_ptrs.len() {
                if raw_ptrs[i] == s {
                    return Ok(true);
                }
                i += 1;
            }
        }
    }
    let mut c = n.first;
    while c != NO_NODE {
        if borrows_raw_ptr(system, nodes, c, raw_ptrs, depth + 1)? {
            return Ok(true);
        }
        c = next(system, nodes, c)?;
    }
    Ok(false)
}

fn is_uninit_expr(system: &mut System, nodes: &mut Nodes, mut node: u32) -> Result<bool, Error> {
    while node != NO_NODE && headed(system, nodes, node, b"the")? {
        node = child(system, nodes, node, 2)?;
    }
    Ok(node != NO_NODE && headed(system, nodes, node, b"uninit")?)
}

fn subtree_mentions_symbol(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    target: &Name,
    depth: u32,
) -> Result<bool, Error> {
    if node == NO_NODE || depth > 256 {
        return Ok(false);
    }
    let n = get(system, nodes, node)?;
    if n.kind == Kind::Symbol {
        return Ok(symbol(system, nodes, node)? == Some(*target));
    }
    if n.kind != Kind::List {
        return Ok(false);
    }
    let mut c = n.first;
    while c != NO_NODE {
        if subtree_mentions_symbol(system, nodes, c, target, depth + 1)? {
            return Ok(true);
        }
        c = next(system, nodes, c)?;
    }
    Ok(false)
}
