// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::worklist::Worklist;

use crate::typing::declarations::Meaning;
use crate::typing::fault::Fault;
use crate::typing::source::{child, first, is_map, lookup, next, symbol};
use crate::typing::state::{
    CALLEE_NAME, LEFT_OUT, NOTES, NO_BODY, Note, REACH, REACH_BUCKETS, REACH_TYPE_USES, REACH_USES,
    TYPE_FIELDS_DONE, TYPE_HEADER, TYPE_MAIN, TYPE_USED,
};
use crate::typing::types::Kind;

use super::Typing;

impl Typing {
    pub fn flush_deferred_aliases(&mut self, system: &mut System) -> Result<(), Fault> {
        let mut i = 0;
        while i < self.deferred_alias_count {
            let (cap, t, weak) = self.deferred_aliases[i];
            self.w(system, b"(defalias ")?;
            self.w(system, cap.get())?;
            if weak {
                self.w(system, b" {:weak true}")?;
            }
            self.w(system, b" ")?;
            self.w(system, t.get())?;
            self.w(system, b")\n")?;
            i += 1;
        }
        self.deferred_alias_count = 0;
        Ok(())
    }

    pub fn flush_deferred_externs(&mut self, system: &mut System) -> Result<(), Fault> {
        let mut i = 0;
        while i < self.deferred_extern_count {
            if !self.deferred_extern_done[i] {
                let (cap, attrs, ty) = self.deferred_externs[i];
                if self.types.type_emitted(ty) {
                    self.deferred_extern_done[i] = true;
                    self.foreign_def(system, cap, &attrs, ty)?;
                }
            }
            i += 1;
        }
        Ok(())
    }

    pub fn in_header(&self) -> bool {
        self.main_length > 0
            && self.file_length > 0
            && self.file[..self.file_length] != self.main_file[..self.main_length]
    }

    pub fn is_left_out(&self, name: &[u8]) -> bool {
        let mut k = 0;
        while k < self.left_out_count {
            if &self.left_out[k][..self.left_out_lengths[k]] == name {
                return true;
            }
            k += 1;
        }
        false
    }

    pub fn mark_type_header(&mut self, t: u32) {
        let i = t as usize;
        if i < crate::typing::types::TYPES {
            self.type_flags[i] |= TYPE_HEADER;
        }
    }

    pub fn mark_type_main(&mut self, t: u32) {
        let i = t as usize;
        if i < crate::typing::types::TYPES {
            self.type_flags[i] |= TYPE_MAIN | TYPE_USED;
        }
    }

    pub fn reach_index(&mut self, name: &[u8]) -> u16 {
        self.reach_index_hash(reach_hash(name))
    }

    pub fn reach_use(&mut self, name: &[u8]) {
        if !self.quiet {
            return;
        }
        self.reach_use_hash(reach_hash(name));
    }

    pub fn reach_use_type(&mut self, t: u32) {
        if !self.quiet {
            return;
        }
        self.reach_use_type_from(self.reach_body, t);
    }

    pub fn reach_walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<(), Fault> {
        if index == NO_NODE {
            return Ok(());
        }
        if depth > 256 {
            self.reach_full = true;
            return Ok(());
        }
        let node = crate::typing::source::get(system, nodes, index)?;
        if node.kind == cap_common::lisp::kind::Kind::Symbol {
            if let Some(s) = symbol(system, nodes, index)? {
                let sb = s.get();
                if !self.cpp && sb.len() > 7 && &sb[..7] == b"struct." {
                    if let Ok(t) = self.types.tagged(Kind::Record, &s) {
                        self.reach_use_type(t);
                    }
                } else if !self.cpp
                    && sb.len() > 6
                    && &sb[..6] == b"union."
                    && let Ok(t) = self.types.tagged(Kind::Union, &s)
                {
                    self.reach_use_type(t);
                }
                if self.cpp && sb.starts_with(b"cxx/") {
                    self.reach_use(sb);
                }
                if let Some(e) = self.decls.find(system, &s)? {
                    self.reach_use_type(e.ty);
                    match e.meaning {
                        Meaning::Function
                        | Meaning::Global
                        | Meaning::ConstGlobal
                        | Meaning::Constant => self.reach_use(sb),
                        Meaning::Typedef => {}
                    }
                }
                if self.cpp {
                    if let Some(t) = self.types.find_tagged(Kind::Record, &s) {
                        self.reach_use_type(t);
                    }
                    if let Some(t) = self.types.find_tagged(Kind::Union, &s) {
                        self.reach_use_type(t);
                    }
                }
                if self.cpp && self.reach_dtor_count > 0 {
                    let sh = reach_hash(sb);
                    let mut di = 0;
                    while di < self.reach_dtor_count {
                        if self.reach_dtor_rec[di] == sh {
                            self.reach_use_hash(self.reach_dtor_fn[di]);
                        }
                        di += 1;
                    }
                }
            }
            return Ok(());
        }
        if node.kind != cap_common::lisp::kind::Kind::List {
            return Ok(());
        }
        let mut c = first(system, nodes, index)?;
        while c != NO_NODE {
            self.reach_walk(system, nodes, c, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    pub fn settle_reach(
        &mut self,
        system: &mut System,
        directory: &[u8],
        pages: u32,
    ) -> Result<(), Fault> {
        let mut k = 0;
        while k < self.reach_count {
            self.reach_used[k] = !self.reach_static[k];
            k += 1;
        }
        loop {
            let mut changed = false;
            let mut u = 0;
            while u < self.reach_use_count {
                let (from, to) = self.reach_uses[u];
                if (from == NO_BODY || self.reach_used[from as usize])
                    && !self.reach_used[to as usize]
                {
                    self.reach_used[to as usize] = true;
                    changed = true;
                }
                u += 1;
            }
            if !changed {
                break;
            }
        }
        let wl_pages = if pages == cap_common::window::window::DEFAULT_PAGES {
            cap_common::window::hash_index::DEFAULT_INDEX_PAGES
        } else {
            pages
        };
        let mut wl = match Worklist::new(system, directory, wl_pages) {
            Ok(w) => w,
            Err(e) => return Err(Fault::window(e)),
        };
        let r = self.settle_reach_types(system, &mut wl);
        wl.finish(system);
        r
    }

    pub fn should_prune_type(&self, t: u32) -> bool {
        if !self.flags.prune_headers || self.reach_full || self.main_length == 0 {
            return false;
        }
        let i = t as usize;
        if i >= crate::typing::types::TYPES {
            return false;
        }
        (self.type_flags[i] & TYPE_HEADER) != 0
            && (self.type_flags[i] & (TYPE_USED | TYPE_MAIN)) == 0
    }

    pub fn type_is_used(&self, t: u32) -> bool {
        let i = t as usize;
        i < crate::typing::types::TYPES && (self.type_flags[i] & (TYPE_USED | TYPE_MAIN)) != 0
    }

    pub fn unreached(&self, name: &[u8]) -> bool {
        if !self.flags.prune_headers || self.reach_full {
            return false;
        }
        let h = reach_hash(name);
        let mask = REACH_BUCKETS - 1;
        let mut slot = (h as usize) & mask;
        loop {
            let entry = self.reach_buckets[slot];
            if entry == NO_BODY {
                return false;
            }
            let k = entry as usize;
            if self.reach_hashes[k] == h {
                return self.reach_static[k] && !self.reach_used[k];
            }
            slot = (slot + 1) & mask;
        }
    }

    fn enqueue_type_used(
        &mut self,
        system: &mut System,
        wl: &mut Worklist,
        t: u32,
    ) -> Result<(), Fault> {
        self.mark_type_used(t);
        if let Err(e) = wl.push_if_new(system, t) {
            return Err(Fault::window(e));
        }
        Ok(())
    }

    pub(super) fn has_pinned_attr(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        ignore_section: bool,
    ) -> Result<bool, Fault> {
        if map == NO_NODE || !is_map(system, nodes, map)? {
            return Ok(false);
        }
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let v = next(system, nodes, k)?;
            if let Some(key) = symbol(system, nodes, k)? {
                let w = key.get();
                if w == b":used"
                    || (!ignore_section && w == b":section")
                    || w == b":constructor"
                    || w == b":destructor"
                    || w == b":compartment"
                    || w == b":cheri_compartment"
                    || w == b":cheriot_compartment"
                    || w == b":entry"
                    || w == b":libcall"
                    || w == b":cheri_libcall"
                    || w == b":cheriot_libcall"
                    || w == b":alias"
                    || w == b":weak"
                    || w.starts_with(b":cap/")
                {
                    return Ok(true);
                }
            }
            k = if v == NO_NODE {
                NO_NODE
            } else {
                next(system, nodes, v)?
            };
        }
        Ok(false)
    }

    pub(super) fn header_function(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let name = self.name_at(system, nodes, 0, 1)?;
        let part = child(system, nodes, 0, 2)?;
        let private = (is_map(system, nodes, part)?
            && (lookup(system, nodes, part, b":static")? != NO_NODE
                || (!self.cpp
                    && lookup(system, nodes, part, b":extern")? != NO_NODE
                    && lookup(system, nodes, part, b":inline")? != NO_NODE)
                || (self.cpp
                    && (lookup(system, nodes, part, b":inline")? != NO_NODE
                        || lookup(system, nodes, part, b":cpp/made")? != NO_NODE))))
            || (self.cpp && name.get().starts_with(b"cxx/"));
        if !private {
            return self.defun(system, nodes);
        }
        if self.unreached(name.get()) {
            self.w(system, b";; not reached, not written: (defn ")?;
            self.w(system, name.get())?;
            self.w(system, b" ..)\n")?;
            return Ok(());
        }
        let before = (self.out.length(), self.pending_length, self.nested_length);
        let lengths = self.decls.lengths();
        let (deferred, strings, callees) = (self.deferred, self.strings, self.callee_count);
        match self.defun(system, nodes) {
            Err(e) if e.code == b"X005" && self.out.length() == before.0 => {
                self.pending_length = before.1;
                self.nested_length = before.2;
                self.decls.truncate(system, lengths);
                self.deferred = deferred;
                self.strings = strings;
                self.callee_count = callees;
                self.ahead = 0;
                self.deduce = false;
                let name = self.name_at(system, nodes, 0, 1)?;
                let w = name.get();
                if !self.note_left_out(w) {
                    return Err(e);
                }
                let mut why = [0u8; 256];
                let n = self.message_length.min(why.len());
                why[..n].copy_from_slice(&self.message[..n]);
                self.w(system, b";; left out, not covered: (defn ")?;
                self.w(system, w)?;
                self.w(system, b" ..): ")?;
                let mut i = 0;
                while i < n {
                    if why[i] == b'\n' {
                        why[i] = b' ';
                    }
                    i += 1;
                }
                self.w(system, &why[..n])?;
                self.w(system, b"\n")?;
                self.note(&[b"`", w, b"` is left out: "]);
                Ok(())
            }
            r => r,
        }
    }

    pub(super) fn mark_reach_prunable(&mut self, name: &[u8]) -> u16 {
        let i = self.reach_index(name);
        if i != NO_BODY && !self.reach_root[i as usize] {
            self.reach_static[i as usize] = true;
        }
        i
    }

    pub(super) fn mark_reach_root(&mut self, name: &[u8]) -> u16 {
        let i = self.reach_index(name);
        if i != NO_BODY {
            self.reach_root[i as usize] = true;
            self.reach_static[i as usize] = false;
        }
        i
    }

    fn mark_type_used(&mut self, t: u32) -> bool {
        let i = t as usize;
        if i < crate::typing::types::TYPES && (self.type_flags[i] & TYPE_USED) == 0 {
            self.type_flags[i] |= TYPE_USED;
            return true;
        }
        false
    }

    pub(super) fn note(&mut self, parts: &[&[u8]]) {
        if self.quiet || self.note_count == NOTES {
            return;
        }
        let mut n = Note::NEW;
        let f = self.file_length.min(n.file.len());
        n.file[..f].copy_from_slice(&self.file[..f]);
        n.file_length = f;
        n.line = self.line;
        n.column = self.column;
        let mut l = 0;
        let mut pi = 0;
        while pi < parts.len() {
            let p = parts[pi];
            let k = p.len().min(n.text.len() - l);
            n.text[l..l + k].copy_from_slice(&p[..k]);
            l += k;
            pi += 1;
        }
        let msg = &self.message[..self.message_length];
        let k = msg.len().min(n.text.len() - l);
        n.text[l..l + k].copy_from_slice(&msg[..k]);
        l += k;
        n.text_length = l;
        self.notes[self.note_count] = n;
        self.note_count += 1;
    }

    pub(super) fn note_left_out(&mut self, w: &[u8]) -> bool {
        if self.is_left_out(w) {
            return true;
        }
        if self.left_out_count == LEFT_OUT || w.len() > CALLEE_NAME {
            return false;
        }
        let k = self.left_out_count;
        self.left_out[k][..w.len()].copy_from_slice(w);
        self.left_out_lengths[k] = w.len();
        self.left_out_count += 1;
        true
    }

    fn reach_index_hash(&mut self, h: u64) -> u16 {
        let mask = REACH_BUCKETS - 1;
        let mut slot = (h as usize) & mask;
        loop {
            let entry = self.reach_buckets[slot];
            if entry == NO_BODY {
                break;
            }
            if self.reach_hashes[entry as usize] == h {
                return entry;
            }
            slot = (slot + 1) & mask;
        }
        if self.reach_count == REACH {
            self.reach_full = true;
            return NO_BODY;
        }
        let k = self.reach_count;
        self.reach_hashes[k] = h;
        self.reach_buckets[slot] = k as u16;
        self.reach_count += 1;
        k as u16
    }

    fn reach_use_hash(&mut self, h: u64) {
        if !self.quiet {
            return;
        }
        let to = self.reach_index_hash(h);
        if to == NO_BODY || to == self.reach_body {
            return;
        }
        if self.reach_epoch != 0 {
            if self.reach_seen[to as usize] == self.reach_epoch {
                return;
            }
            self.reach_seen[to as usize] = self.reach_epoch;
        }
        if self.reach_use_count == REACH_USES {
            self.reach_full = true;
            return;
        }
        self.reach_uses[self.reach_use_count] = (self.reach_body, to);
        self.reach_use_count += 1;
    }

    pub(super) fn reach_use_type_from(&mut self, from: u16, t: u32) {
        if !self.quiet {
            return;
        }
        if from == NO_BODY {
            self.mark_type_used(t);
            return;
        }
        if (t as usize) >= crate::typing::types::TYPES {
            return;
        }
        if from == self.reach_body && self.reach_epoch != 0 {
            if self.reach_type_seen[t as usize] == self.reach_epoch {
                return;
            }
            self.reach_type_seen[t as usize] = self.reach_epoch;
        }
        if self.reach_type_use_count == REACH_TYPE_USES {
            self.reach_full = true;
            return;
        }
        self.reach_type_uses[self.reach_type_use_count] = (from, t as u16);
        self.reach_type_use_count += 1;
    }

    fn settle_reach_types(
        &mut self,
        system: &mut System,
        wl: &mut Worklist,
    ) -> Result<(), Fault> {
        let mut t = 0u32;
        while t < self.types.count() {
            if self.type_is_used(t) {
                self.enqueue_type_used(system, wl, t)?;
            }
            t += 1;
        }
        let mut tu = 0;
        while tu < self.reach_type_use_count {
            let (from, ty) = self.reach_type_uses[tu];
            if from == NO_BODY || self.reach_used[from as usize] {
                self.enqueue_type_used(system, wl, ty as u32)?;
            }
            tu += 1;
        }
        loop {
            let t = match wl.pop(system) {
                Ok(Some(id)) => id,
                Ok(None) => break,
                Err(e) => return Err(Fault::window(e)),
            };
            let e = self.types.get(t);
            if e.alias != 0 {
                self.enqueue_type_used(system, wl, e.alias - 1)?;
            }
            match e.kind {
                Kind::Pointer
                | Kind::Array
                | Kind::Fam
                | Kind::Vla
                | Kind::Complex
                | Kind::Imaginary => {
                    self.enqueue_type_used(system, wl, e.inner)?;
                }
                Kind::Function => {
                    self.enqueue_type_used(system, wl, e.inner)?;
                    let mut p = 0u32;
                    while p < e.count {
                        let param = self.types.param(t, p);
                        self.enqueue_type_used(system, wl, param)?;
                        p += 1;
                    }
                }
                Kind::Record | Kind::Union => {
                    if (e.volatile || e.atomic)
                        && let Some(base) = self.types.find_tagged(e.kind, &e.name)
                    {
                        self.enqueue_type_used(system, wl, base)?;
                    }
                    let ti = t as usize;
                    if ti < crate::typing::types::TYPES
                        && (self.type_flags[ti] & TYPE_FIELDS_DONE) == 0
                    {
                        self.type_flags[ti] |= TYPE_FIELDS_DONE;
                        let mut cursor = u32::MAX - 1;
                        let mut batch = [0u32; 64];
                        while let Ok(count) = self.decls.record_field_types(
                            system,
                            t,
                            &mut cursor,
                            &mut batch,
                        ) {
                            let mut bi = 0;
                            while bi < count {
                                self.enqueue_type_used(system, wl, batch[bi])?;
                                bi += 1;
                            }
                            if cursor == u32::MAX {
                                break;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

pub(super) fn reach_hash(name: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    let mut i = 0;
    while i < name.len() {
        h ^= name[i] as u64;
        h = h.wrapping_mul(0x100000001b3);
        i += 1;
    }
    h
}
