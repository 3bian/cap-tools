// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Lockset data-race, AB-BA lock-order deadlock, ISR-vs-thread race, and
//! non-local unwind-bypass analysis over canonical CAP LISP `Nodes`
//! (`INF-014`, `INF-015`).

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;

use crate::error::Error;
use crate::source::{child, head, is_map, lookup, next, span, symbol};
use crate::text::{SHORT_NAME, ShortName};

pub const MAX_SHARED: usize = 64;
pub const MAX_LOCKS: usize = 32;
pub const MAX_ACCESSES: usize = 128;
pub const MAX_CONC_ISSUES: usize = 32;

fn short_of(bytes: &[u8]) -> ShortName {
    let mut s = ShortName::new();
    let n = if bytes.len() > SHORT_NAME {
        SHORT_NAME
    } else {
        bytes.len()
    };
    s.bytes[..n].copy_from_slice(&bytes[..n]);
    s.length = n;
    s
}

fn short_join_field(base: &ShortName, field: &[u8]) -> ShortName {
    let mut out = *base;
    if out.length < SHORT_NAME {
        out.bytes[out.length] = b'.';
        out.length += 1;
    }
    let rem = SHORT_NAME - out.length;
    let take = if field.len() < rem { field.len() } else { rem };
    out.bytes[out.length..out.length + take].copy_from_slice(&field[..take]);
    out.length += take;
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConcurrencyIssueKind {
    DataRace,
    LockOrderDeadlock,
    IsrRace,
    UnwindBypass,
}

impl ConcurrencyIssueKind {
    pub fn name(self) -> &'static [u8] {
        match self {
            ConcurrencyIssueKind::DataRace => b"data-race",
            ConcurrencyIssueKind::LockOrderDeadlock => b"lock-order-deadlock",
            ConcurrencyIssueKind::IsrRace => b"isr-race",
            ConcurrencyIssueKind::UnwindBypass => b"unwind-bypass",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ConcurrencyIssue {
    pub kind: ConcurrencyIssueKind,
    pub function: ShortName,
    pub subject: ShortName,
    pub other: ShortName,
    pub span: Span,
}

#[derive(Clone, Copy)]
struct SharedAccess {
    location: ShortName,
    function: ShortName,
    is_write: bool,
    locks_held: u32,
    irq_masked: bool,
    is_isr: bool,
    is_concurrent: bool,
    span: Span,
}

/// Module-level lockset, lock-order, ISR-vs-thread, and unwind-bypass analyzer.
pub struct ConcurrencyAnalysis {
    globals: [ShortName; MAX_SHARED],
    global_count: usize,
    locks: [ShortName; MAX_LOCKS],
    lock_count: usize,
    /// Adjacency bitmask: `lock_order[a] & (1 << b) != 0` means lock `b` acquired while holding `a`.
    lock_order: [u32; MAX_LOCKS],
    lock_order_fn: [ShortName; MAX_LOCKS],
    lock_order_span: [Span; MAX_LOCKS],
    accesses: [SharedAccess; MAX_ACCESSES],
    access_count: usize,
    spawned: [ShortName; 32],
    spawned_count: usize,
    pub issues: [ConcurrencyIssue; MAX_CONC_ISSUES],
    pub issue_count: usize,
}

impl ConcurrencyAnalysis {
    pub fn new() -> ConcurrencyAnalysis {
        let zero_span = Span::new(0, Position::new(), 0);
        ConcurrencyAnalysis {
            globals: [ShortName::new(); MAX_SHARED],
            global_count: 0,
            locks: [ShortName::new(); MAX_LOCKS],
            lock_count: 0,
            lock_order: [0; MAX_LOCKS],
            lock_order_fn: [ShortName::new(); MAX_LOCKS],
            lock_order_span: [zero_span; MAX_LOCKS],
            accesses: [SharedAccess {
                location: ShortName::new(),
                function: ShortName::new(),
                is_write: false,
                locks_held: 0,
                irq_masked: false,
                is_isr: false,
                is_concurrent: false,
                span: zero_span,
            }; MAX_ACCESSES],
            access_count: 0,
            spawned: [ShortName::new(); 32],
            spawned_count: 0,
            issues: [ConcurrencyIssue {
                kind: ConcurrencyIssueKind::DataRace,
                function: ShortName::new(),
                subject: ShortName::new(),
                other: ShortName::new(),
                span: zero_span,
            }; MAX_CONC_ISSUES],
            issue_count: 0,
        }
    }

    pub fn clear(&mut self) {
        self.global_count = 0;
        self.lock_count = 0;
        let mut i = 0;
        while i < MAX_LOCKS {
            self.lock_order[i] = 0;
            i += 1;
        }
        self.access_count = 0;
        self.spawned_count = 0;
        self.issue_count = 0;
    }

    fn note_global(&mut self, name: ShortName) {
        let mut i = 0;
        while i < self.global_count {
            if self.globals[i] == name {
                return;
            }
            i += 1;
        }
        if self.global_count < MAX_SHARED {
            self.globals[self.global_count] = name;
            self.global_count += 1;
        }
    }

    fn is_global(&self, name: &ShortName) -> bool {
        let mut i = 0;
        while i < self.global_count {
            if self.globals[i] == *name {
                return true;
            }
            i += 1;
        }
        false
    }

    fn intern_lock(&mut self, name: ShortName) -> Option<usize> {
        let mut i = 0;
        while i < self.lock_count {
            if self.locks[i] == name {
                return Some(i);
            }
            i += 1;
        }
        if self.lock_count >= MAX_LOCKS {
            return None;
        }
        let id = self.lock_count;
        self.locks[id] = name;
        self.lock_count += 1;
        Some(id)
    }

    fn note_spawned(&mut self, name: ShortName) {
        let mut i = 0;
        while i < self.spawned_count {
            if self.spawned[i] == name {
                return;
            }
            i += 1;
        }
        if self.spawned_count < 32 {
            self.spawned[self.spawned_count] = name;
            self.spawned_count += 1;
        }
    }

    fn is_spawned(&self, name: &ShortName) -> bool {
        let mut i = 0;
        while i < self.spawned_count {
            if self.spawned[i] == *name {
                return true;
            }
            i += 1;
        }
        false
    }

    fn push_issue(
        &mut self,
        kind: ConcurrencyIssueKind,
        function: ShortName,
        subject: ShortName,
        other: ShortName,
        sp: Span,
    ) {
        let mut i = 0;
        while i < self.issue_count {
            let ex = self.issues[i];
            if ex.kind == kind && ex.subject == subject && ex.other == other {
                return;
            }
            i += 1;
        }
        if self.issue_count < MAX_CONC_ISSUES {
            self.issues[self.issue_count] = ConcurrencyIssue {
                kind,
                function,
                subject,
                other,
                span: sp,
            };
            self.issue_count += 1;
        }
    }

    /// Observe a top-level CAP LISP form (`def`, `def-extern`, `defn`) on `Nodes`.
    pub fn note_top_form(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let h = match head(system, nodes, 0)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let w = h.get();
        if w == b"def" || w == b"def-extern" {
            let mut at = child(system, nodes, 0, 1)?;
            if let Some(mh) = head(system, nodes, at)?
                && mh.is(b"meta")
            {
                at = child(system, nodes, at, 2)?;
            }
            if let Some(gname) = symbol(system, nodes, at)? {
                self.note_global(gname.short_hashed());
            }
            return Ok(());
        }
        if w != b"defn" {
            return Ok(());
        }
        let name_node = child(system, nodes, 0, 1)?;
        let fname = match symbol(system, nodes, name_node)? {
            Some(n) => n.short_hashed(),
            None => return Ok(()),
        };
        let mut at = next(system, nodes, name_node)?;
        let mut is_isr = fname.get().starts_with(b"isr_")
            || fname.get().starts_with(b"irq_")
            || fname.get().starts_with(b"trap_");
        let mut is_concurrent = is_isr;
        if is_map(system, nodes, at)? {
            if lookup(system, nodes, at, b":isr")? != NO_NODE
                || lookup(system, nodes, at, b":interrupt")? != NO_NODE
                || lookup(system, nodes, at, b":trap-handler")? != NO_NODE
            {
                is_isr = true;
                is_concurrent = true;
            }
            if lookup(system, nodes, at, b":thread")? != NO_NODE
                || lookup(system, nodes, at, b":compartment")? != NO_NODE
                || lookup(system, nodes, at, b":shared")? != NO_NODE
            {
                is_concurrent = true;
            }
            at = next(system, nodes, at)?;
        }
        let ret_node = next(system, nodes, at)?;
        let first_body = if ret_node != NO_NODE {
            next(system, nodes, ret_node)?
        } else {
            NO_NODE
        };

        let mut held_locks: u32 = 0;
        let mut irq_masked = is_isr;
        let mut active_regions: u32 = 0;
        let mut active_drops: u32 = 0;
        let mut cur = first_body;
        while cur != NO_NODE {
            self.walk(
                system,
                nodes,
                cur,
                fname,
                is_isr,
                is_concurrent,
                &mut held_locks,
                &mut irq_masked,
                &mut active_regions,
                &mut active_drops,
                0,
            )?;
            cur = next(system, nodes, cur)?;
        }
        Ok(())
    }

    fn record_lock_acquire(
        &mut self,
        lock_name: ShortName,
        fname: ShortName,
        sp: Span,
        held_locks: &mut u32,
    ) {
        if let Some(lid) = self.intern_lock(lock_name) {
            let mut h = 0;
            while h < self.lock_count {
                if *held_locks & (1u32 << h) != 0 && h != lid {
                    self.lock_order[h] |= 1u32 << lid;
                    self.lock_order_fn[h] = fname;
                    self.lock_order_span[h] = sp;
                }
                h += 1;
            }
            *held_locks |= 1u32 << lid;
        }
    }

    fn record_lock_release(&mut self, lock_name: ShortName, held_locks: &mut u32) {
        if let Some(lid) = self.intern_lock(lock_name) {
            *held_locks &= !(1u32 << lid);
        }
    }

    fn record_access(
        &mut self,
        location: ShortName,
        function: ShortName,
        is_write: bool,
        locks_held: u32,
        irq_masked: bool,
        is_isr: bool,
        is_concurrent: bool,
        sp: Span,
    ) {
        if self.access_count < MAX_ACCESSES {
            self.accesses[self.access_count] = SharedAccess {
                location,
                function,
                is_write,
                locks_held,
                irq_masked,
                is_isr,
                is_concurrent,
                span: sp,
            };
            self.access_count += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        fname: ShortName,
        is_isr: bool,
        is_concurrent: bool,
        held_locks: &mut u32,
        irq_masked: &mut bool,
        active_regions: &mut u32,
        active_drops: &mut u32,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > 128 {
            return Ok(());
        }
        if let Some(s) = symbol(system, nodes, node)? {
            let sh = s.short_hashed();
            if self.is_global(&sh) {
                self.record_access(
                    sh,
                    fname,
                    false,
                    *held_locks,
                    *irq_masked,
                    is_isr,
                    is_concurrent,
                    span(system, nodes, node)?,
                );
            }
            return Ok(());
        }
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let w = h.get();
        if w == b"spawn" || w == b"thread-spawn" || w == b"c/pthread_create" {
            let arg = child(system, nodes, node, 1)?;
            if let Some(tname) = symbol(system, nodes, arg)? {
                self.note_spawned(tname.short_hashed());
            }
        }
        if w == b"lock"
            || w == b"mutex-lock"
            || w == b"spin-lock"
            || w == b"acquire-lock"
            || w == b"c/pthread_mutex_lock"
        {
            let arg = child(system, nodes, node, 1)?;
            if let Some(lname) = symbol(system, nodes, arg)? {
                self.record_lock_acquire(
                    lname.short_hashed(),
                    fname,
                    span(system, nodes, node)?,
                    held_locks,
                );
            }
            return Ok(());
        }
        if w == b"unlock"
            || w == b"mutex-unlock"
            || w == b"spin-unlock"
            || w == b"release-lock"
            || w == b"c/pthread_mutex_unlock"
        {
            let arg = child(system, nodes, node, 1)?;
            if let Some(lname) = symbol(system, nodes, arg)? {
                self.record_lock_release(lname.short_hashed(), held_locks);
            }
            return Ok(());
        }
        if w == b"with-lock" {
            let arg = child(system, nodes, node, 1)?;
            let prev = *held_locks;
            if let Some(lname) = symbol(system, nodes, arg)? {
                self.record_lock_acquire(
                    lname.short_hashed(),
                    fname,
                    span(system, nodes, node)?,
                    held_locks,
                );
            }
            let mut c = child(system, nodes, node, 2)?;
            while c != NO_NODE {
                self.walk(
                    system,
                    nodes,
                    c,
                    fname,
                    is_isr,
                    is_concurrent,
                    held_locks,
                    irq_masked,
                    active_regions,
                    active_drops,
                    depth + 1,
                )?;
                c = next(system, nodes, c)?;
            }
            *held_locks = prev;
            return Ok(());
        }
        if w == b"disable-irq" || w == b"irq-save" || w == b"cli" {
            *irq_masked = true;
            return Ok(());
        }
        if w == b"enable-irq" || w == b"irq-restore" || w == b"sti" {
            *irq_masked = false;
            return Ok(());
        }
        if w == b"with-irq-disabled" || w == b"critical-section" {
            let prev = *irq_masked;
            *irq_masked = true;
            let mut c = child(system, nodes, node, 1)?;
            while c != NO_NODE {
                self.walk(
                    system,
                    nodes,
                    c,
                    fname,
                    is_isr,
                    is_concurrent,
                    held_locks,
                    irq_masked,
                    active_regions,
                    active_drops,
                    depth + 1,
                )?;
                c = next(system, nodes, c)?;
            }
            *irq_masked = prev;
            return Ok(());
        }
        if w == b"with-region" {
            *active_regions += 1;
            let mut c = child(system, nodes, node, 2)?;
            while c != NO_NODE {
                self.walk(
                    system,
                    nodes,
                    c,
                    fname,
                    is_isr,
                    is_concurrent,
                    held_locks,
                    irq_masked,
                    active_regions,
                    active_drops,
                    depth + 1,
                )?;
                c = next(system, nodes, c)?;
            }
            *active_regions -= 1;
            return Ok(());
        }
        if w == b"drop" {
            *active_drops += 1;
            let arg = child(system, nodes, node, 1)?;
            return self.walk(
                system,
                nodes,
                arg,
                fname,
                is_isr,
                is_concurrent,
                held_locks,
                irq_masked,
                active_regions,
                active_drops,
                depth + 1,
            );
        }
        if w == b"longjmp"
            || w == b"c/longjmp"
            || w == b"siglongjmp"
            || w == b"compartment-fault"
            || w == b"trap-unwind"
        {
            if *active_regions > 0 || *active_drops > 0 {
                let subj = short_of(w);
                let kind_name = short_of(if *active_regions > 0 {
                    b"with-region"
                } else {
                    b"drop"
                });
                self.push_issue(
                    ConcurrencyIssueKind::UnwindBypass,
                    fname,
                    subj,
                    kind_name,
                    span(system, nodes, node)?,
                );
            }
            return Ok(());
        }
        if w == b"set!" {
            let target = child(system, nodes, node, 1)?;
            let val = child(system, nodes, node, 2)?;
            self.walk(
                system,
                nodes,
                val,
                fname,
                is_isr,
                is_concurrent,
                held_locks,
                irq_masked,
                active_regions,
                active_drops,
                depth + 1,
            )?;
            if let Some(loc) = self.extract_shared_target(system, nodes, target)? {
                self.record_access(
                    loc,
                    fname,
                    true,
                    *held_locks,
                    *irq_masked,
                    is_isr,
                    is_concurrent,
                    span(system, nodes, node)?,
                );
            }
            return Ok(());
        }
        if w == b"field" {
            let base = child(system, nodes, node, 1)?;
            let fname_n = child(system, nodes, node, 2)?;
            let inner = match head(system, nodes, base)? {
                Some(bh) if bh.is(b"deref") => child(system, nodes, base, 1)?,
                _ => base,
            };
            if let (Some(bname), Some(fld)) = (
                symbol(system, nodes, inner)?,
                symbol(system, nodes, fname_n)?,
            ) {
                let bsh = bname.short_hashed();
                if self.is_global(&bsh) {
                    let combined = short_join_field(&bsh, fld.get());
                    self.record_access(
                        combined,
                        fname,
                        false,
                        *held_locks,
                        *irq_masked,
                        is_isr,
                        is_concurrent,
                        span(system, nodes, node)?,
                    );
                    return Ok(());
                }
            }
        }
        let mut c = child(system, nodes, node, 1)?;
        while c != NO_NODE {
            self.walk(
                system,
                nodes,
                c,
                fname,
                is_isr,
                is_concurrent,
                held_locks,
                irq_masked,
                active_regions,
                active_drops,
                depth + 1,
            )?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    fn extract_shared_target(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        target: u32,
    ) -> Result<Option<ShortName>, Error> {
        if let Some(s) = symbol(system, nodes, target)? {
            let sh = s.short_hashed();
            if self.is_global(&sh) {
                return Ok(Some(sh));
            }
            return Ok(None);
        }
        if let Some(h) = head(system, nodes, target)?
            && (h.is(b"field") || h.is(b"deref") || h.is(b"index"))
        {
            let base = child(system, nodes, target, 1)?;
            let inner = match head(system, nodes, base)? {
                Some(bh) if bh.is(b"deref") => child(system, nodes, base, 1)?,
                _ => base,
            };
            if let Some(bname) = symbol(system, nodes, inner)? {
                let bsh = bname.short_hashed();
                if self.is_global(&bsh) {
                    if h.is(b"field") {
                        let fld = child(system, nodes, target, 2)?;
                        if let Some(fl) = symbol(system, nodes, fld)? {
                            return Ok(Some(short_join_field(&bsh, fl.get())));
                        }
                    }
                    return Ok(Some(bsh));
                }
            }
        }
        Ok(None)
    }

    /// Finalize module-level checks:
    /// 1. Lockset intersection for concurrent shared accesses -> `DataRace`
    /// 2. Lock-order graph cycle search -> `LockOrderDeadlock`
    /// 3. ISR-vs-thread unmasked shared accesses -> `IsrRace`
    pub fn finalize(&mut self) {
        let mut reach = self.lock_order;
        let mut k = 0;
        while k < self.lock_count {
            let mut i = 0;
            while i < self.lock_count {
                if reach[i] & (1u32 << k) != 0 {
                    reach[i] |= reach[k];
                }
                i += 1;
            }
            k += 1;
        }
        let mut a = 0;
        while a < self.lock_count {
            let mut b = a + 1;
            while b < self.lock_count {
                if (reach[a] & (1u32 << b) != 0) && (reach[b] & (1u32 << a) != 0) {
                    self.push_issue(
                        ConcurrencyIssueKind::LockOrderDeadlock,
                        self.lock_order_fn[a],
                        self.locks[a],
                        self.locks[b],
                        self.lock_order_span[a],
                    );
                }
                b += 1;
            }
            a += 1;
        }

        let mut i = 0;
        while i < self.access_count {
            let mut j = i + 1;
            while j < self.access_count {
                let a1 = self.accesses[i];
                let a2 = self.accesses[j];
                if a1.location == a2.location
                    && (a1.is_write || a2.is_write)
                    && a1.function != a2.function
                {
                    if a1.is_isr != a2.is_isr {
                        let thread_acc = if a1.is_isr { a2 } else { a1 };
                        let isr_acc = if a1.is_isr { a1 } else { a2 };
                        if !thread_acc.irq_masked {
                            self.push_issue(
                                ConcurrencyIssueKind::IsrRace,
                                thread_acc.function,
                                thread_acc.location,
                                isr_acc.function,
                                thread_acc.span,
                            );
                        }
                    } else {
                        let conc1 = a1.is_concurrent || self.is_spawned(&a1.function);
                        let conc2 = a2.is_concurrent || self.is_spawned(&a2.function);
                        if (conc1 || conc2) && (a1.locks_held & a2.locks_held) == 0 {
                            let writer = if a1.is_write { a1 } else { a2 };
                            let other = if a1.is_write { a2 } else { a1 };
                            self.push_issue(
                                ConcurrencyIssueKind::DataRace,
                                writer.function,
                                writer.location,
                                other.function,
                                writer.span,
                            );
                        }
                    }
                }
                j += 1;
            }
            i += 1;
        }
    }
}
