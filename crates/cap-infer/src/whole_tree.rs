// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod manifest_config;

use cap_common::facts::column::Column;
use cap_common::facts::kind::Kind as FactKind;
use cap_common::facts::relation::Relation;
use cap_common::facts::writer::Writer;
use cap_common::lisp::form_index::FormIndex;
use cap_common::lisp::form_index::FormKind;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::Bracket;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::reader::Reader;
use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::color::CYAN;
use cap_common::report::color::GREEN;
use cap_common::report::color::RED;
use cap_common::report::color::RESET;
use cap_common::report::color::YELLOW;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::format::Format;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::text::field::Field;
use cap_common::text::number::decimal;
use cap_common::text::path::concat;
use cap_common::text::path::dirname;
use cap_common::text::path::join;
use cap_common::window::hash_index::HashIndex;
use cap_common::window::hash_index::hash_bytes;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common::window::store::Store;
use cap_common::window::worklist::Worklist;

use crate::options::Options;
use crate::options::PATH;
use crate::purecap_port::PurecapPort;
use crate::report::Report;
use crate::report::ReportEntry;
use crate::safety::EnforcedBy;
pub use crate::whole_tree::manifest_config::ManifestConfig;

const EDGE_IN_BRANCH: u16 = 1 << 0;
const EDGE_REC: usize = 32;
const EVENT_REC: usize = 40;
const EV_CALL_ARG: u8 = 1;
const EV_DIRECT_DEREF: u8 = 2;
const EV_REASSIGN: u8 = 3;
const KIND_BOTH: u8 = 3;
const KIND_RAII: u8 = 2;
const KIND_SPATIAL: u8 = 0;
const KIND_TEMPORAL: u8 = 1;
const MAX_BFS_STEPS: u64 = 2_000_000;
const MAX_BOUNDS: usize = 8;
const MAX_FORM_NODES: u32 = 8192;
const MAX_ITERS: u32 = 4;
const MAX_LOCALS: usize = 64;
const MAX_MANIFEST_DEPTH: u32 = 8;
const MAX_ROOT_ARGS: usize = 64;
const MAX_STEPS: u64 = 16_000_000;
const MAX_WALK_DEPTH: u32 = 96;
const NAME_MAX: usize = 256;
const NONE: u32 = u32::MAX;
const PAGES: u32 = 8;
const RET_REC: usize = 8;
const SITE_REC: usize = 48;
const SYM_ALLOCATES: u16 = 1 << 3;
const SYM_DEFINED: u16 = 1 << 0;
const SYM_EXPORTED: u16 = 1 << 2;
const SYM_EXTERN: u16 = 1 << 1;
const SYM_HAS_CONTRACT: u16 = 1 << 7;
const SYM_IS_INIT: u16 = 1 << 6;
const SYM_NULL_SAFE: u16 = 1 << 5;
const SYM_PURE_BORROW: u16 = 1 << 4;
const SYM_REC: usize = 80;
const SYM_UNKNOWN_CALL_ON_PARAM: u16 = 1 << 8;
const TIER_ATTACK_SURFACE: u8 = 2;
const TIER_INIT_ONLY: u8 = 1;
const TIER_UNREACHABLE: u8 = 0;
const TOP_BLAME: usize = 10;
const UNIT_REC: usize = 16;

#[derive(Clone, Copy)]
struct CallEdge {
    caller: u32,
    callee: u32,
    unit: u32,
    next_edge: u32,
    arg_param_map: u32,
    arg_const_len: u16,
    arg_len_val: u16,
    arg_flags: u16,
}

struct FnContext {
    unit: u32,
    sym_id: u32,
    node_id: u64,
    locals: [LocalInfo; MAX_LOCALS],
    local_count: usize,
    bounds: [LoopBound; MAX_BOUNDS],
    bound_count: usize,
    seq: u32,
    visits: u32,
    retains_mask: u8,
    frees_mask: u8,
    reads_mask: u8,
    writes_mask: u8,
    counted_by_mask: u8,
    zero_term_mask: u8,
    bound_const: [u16; 4],
    counted_by_param: [u8; 4],
    null_safe: bool,
    allocates: bool,
    unknown_call_on_param: bool,
    in_unsafe_depth: u32,
    branch_depth: u16,
    saw_early_return: bool,
    active_unsafe_callee: u32,
    active_unsafe_buf_len: u16,
    active_unsafe_len_val: u16,
    active_unsafe_matched: bool,
}

#[derive(Clone, Copy)]
struct LifecycleEvent {
    caller: u32,
    callee: u32,
    alloc_callee: u32,
    unit: u32,
    offset: u64,
    seq: u32,
    local_id: u16,
    buf_len: u16,
    len_arg_val: u16,
    kind: u8,
    arg_idx: u8,
}

#[derive(Clone, Copy)]
struct LocalInfo {
    name: [u8; 64],
    name_len: usize,
    arr_len: u16,
    alloc_callee: u32,
    param_idx: u8,
    is_ptr: bool,
}

#[derive(Clone, Copy)]
struct LoopBound {
    var_name: [u8; 64],
    var_len: usize,
    param_idx: u8,
}

#[derive(Clone, Copy)]
struct SymRec {
    name_off: u64,
    name_len: u32,
    def_unit: u32,
    def_offset: u64,
    def_node: u64,
    flags: u16,
    param_count: u8,
    ptr_mask: u8,
    retains_mask: u8,
    frees_mask: u8,
    reads_mask: u8,
    writes_mask: u8,
    counted_by_mask: u8,
    zero_term_mask: u8,
    tier: u8,
    blame_max_tier: u8,
    bound_const: [u16; 4],
    counted_by_param: [u8; 4],
    edge_head: u32,
    blame_count: u32,
    may_free_mask: u8,
}

#[derive(Clone, Copy)]
struct UnsafeSite {
    unit: u32,
    caller: u32,
    callee: u32,
    node: u64,
    offset: u64,
    buf_len: u16,
    len_val: u16,
    kind: u8,
    resolved: u8,
    enforced_by_cheri: u8,
    is_foreign_so: u8,
}

struct WholeTree {
    sym_names: Bytes,
    sym_entries: Store,
    sym_index: HashIndex,
    edges: Store,
    ret_edges: Store,
    events: Store,
    sites: Store,
    unit_paths: Bytes,
    unit_meta: Store,
    visited_manifests: HashIndex,
    is_cheri_hw: bool,
    shared_lib_count: u32,
    foreign_so_count: u32,
    entry: [u8; NAME_MAX],
    entry_len: usize,
    steps: u64,
    cap_exceeded: bool,
    x001_count: u32,
    x002_count: u32,
    resolved_count: u32,
    unresolved_count: u32,
    total_sites: u32,
    defined_fns: u32,
}

impl CallEdge {
    fn decode(b: &[u8; EDGE_REC]) -> CallEdge {
        CallEdge {
            caller: Field::get32(b, 0),
            callee: Field::get32(b, 4),
            unit: Field::get32(b, 8),
            next_edge: Field::get32(b, 12),
            arg_param_map: Field::get32(b, 16),
            arg_const_len: get16(b, 20),
            arg_len_val: get16(b, 22),
            arg_flags: get16(b, 24),
        }
    }

    fn encode(&self, b: &mut [u8; EDGE_REC]) {
        Field::put32(b, 0, self.caller);
        Field::put32(b, 4, self.callee);
        Field::put32(b, 8, self.unit);
        Field::put32(b, 12, self.next_edge);
        Field::put32(b, 16, self.arg_param_map);
        put16(b, 20, self.arg_const_len);
        put16(b, 22, self.arg_len_val);
        put16(b, 24, self.arg_flags);
    }
}

impl FnContext {
    fn add_local(&mut self, name: &[u8], param_idx: u8, is_ptr: bool, arr_len: u16) -> usize {
        if let Some(existing) = self.find_local(name) {
            if arr_len > 0 {
                self.locals[existing].arr_len = arr_len;
            }
            if is_ptr {
                self.locals[existing].is_ptr = true;
            }
            return existing;
        }
        if self.local_count >= MAX_LOCALS {
            return MAX_LOCALS - 1;
        }
        let idx = self.local_count;
        let n = if name.len() > 64 { 64 } else { name.len() };
        self.locals[idx].name[..n].copy_from_slice(&name[..n]);
        self.locals[idx].name_len = n;
        self.locals[idx].param_idx = param_idx;
        self.locals[idx].is_ptr = is_ptr;
        self.locals[idx].arr_len = arr_len;
        self.locals[idx].alloc_callee = NONE;
        self.local_count += 1;
        idx
    }

    fn find_bound_param(&self, var_name: &[u8]) -> Option<u8> {
        let mut i = self.bound_count;
        while i > 0 {
            i -= 1;
            let b = &self.bounds[i];
            if b.var_len == var_name.len() && &b.var_name[..b.var_len] == var_name {
                return Some(b.param_idx);
            }
        }
        None
    }

    fn find_local(&self, name: &[u8]) -> Option<usize> {
        let mut i = self.local_count;
        while i > 0 {
            i -= 1;
            let l = &self.locals[i];
            if l.name_len == name.len() && &l.name[..l.name_len] == name {
                return Some(i);
            }
        }
        None
    }

    fn new(unit: u32, sym_id: u32, node_id: u64) -> FnContext {
        FnContext {
            unit,
            sym_id,
            node_id,
            locals: [LocalInfo::empty(); MAX_LOCALS],
            local_count: 0,
            bounds: [LoopBound::empty(); MAX_BOUNDS],
            bound_count: 0,
            seq: 0,
            visits: 0,
            retains_mask: 0,
            frees_mask: 0,
            reads_mask: 0,
            writes_mask: 0,
            counted_by_mask: 0,
            zero_term_mask: 0,
            bound_const: [0; 4],
            counted_by_param: [0xffu8; 4],
            null_safe: false,
            allocates: false,
            unknown_call_on_param: false,
            in_unsafe_depth: 0,
            branch_depth: 0,
            saw_early_return: false,
            active_unsafe_callee: NONE,
            active_unsafe_buf_len: 0,
            active_unsafe_len_val: 0,
            active_unsafe_matched: false,
        }
    }

    fn push_bound(&mut self, var_name: &[u8], param_idx: u8) {
        if self.bound_count >= MAX_BOUNDS || var_name.is_empty() {
            return;
        }
        let n = if var_name.len() > 64 {
            64
        } else {
            var_name.len()
        };
        self.bounds[self.bound_count].var_name[..n].copy_from_slice(&var_name[..n]);
        self.bounds[self.bound_count].var_len = n;
        self.bounds[self.bound_count].param_idx = param_idx;
        self.bound_count += 1;
    }
}

impl LifecycleEvent {
    fn decode(b: &[u8; EVENT_REC]) -> LifecycleEvent {
        LifecycleEvent {
            caller: Field::get32(b, 0),
            callee: Field::get32(b, 4),
            alloc_callee: Field::get32(b, 8),
            unit: Field::get32(b, 12),
            offset: Field::get64(b, 16),
            seq: Field::get32(b, 24),
            local_id: get16(b, 28),
            buf_len: get16(b, 30),
            len_arg_val: get16(b, 32),
            kind: b[34],
            arg_idx: b[35],
        }
    }

    fn encode(&self, b: &mut [u8; EVENT_REC]) {
        Field::put32(b, 0, self.caller);
        Field::put32(b, 4, self.callee);
        Field::put32(b, 8, self.alloc_callee);
        Field::put32(b, 12, self.unit);
        Field::put64(b, 16, self.offset);
        Field::put32(b, 24, self.seq);
        put16(b, 28, self.local_id);
        put16(b, 30, self.buf_len);
        put16(b, 32, self.len_arg_val);
        b[34] = self.kind;
        b[35] = self.arg_idx;
    }
}

impl LocalInfo {
    fn empty() -> LocalInfo {
        LocalInfo {
            name: [0; 64],
            name_len: 0,
            arr_len: 0,
            alloc_callee: NONE,
            param_idx: 0xff,
            is_ptr: false,
        }
    }
}

impl LoopBound {
    fn empty() -> LoopBound {
        LoopBound {
            var_name: [0; 64],
            var_len: 0,
            param_idx: 0xff,
        }
    }
}

impl SymRec {
    fn decode(b: &[u8; SYM_REC]) -> SymRec {
        let mut bound_const = [0u16; 4];
        let mut counted_by_param = [0xffu8; 4];
        let mut i = 0;
        while i < 4 {
            bound_const[i] = get16(b, 44 + i * 2);
            counted_by_param[i] = b[52 + i];
            i += 1;
        }
        SymRec {
            name_off: Field::get64(b, 0),
            name_len: Field::get32(b, 8),
            def_unit: Field::get32(b, 12),
            def_offset: Field::get64(b, 16),
            def_node: Field::get64(b, 24),
            flags: get16(b, 32),
            param_count: b[34],
            ptr_mask: b[35],
            retains_mask: b[36],
            frees_mask: b[37],
            reads_mask: b[38],
            writes_mask: b[39],
            counted_by_mask: b[40],
            zero_term_mask: b[41],
            tier: b[42],
            blame_max_tier: b[43],
            bound_const,
            counted_by_param,
            edge_head: Field::get32(b, 56),
            blame_count: Field::get32(b, 60),
            may_free_mask: b[64],
        }
    }

    fn encode(&self, b: &mut [u8; SYM_REC]) {
        Field::put64(b, 0, self.name_off);
        Field::put32(b, 8, self.name_len);
        Field::put32(b, 12, self.def_unit);
        Field::put64(b, 16, self.def_offset);
        Field::put64(b, 24, self.def_node);
        put16(b, 32, self.flags);
        b[34] = self.param_count;
        b[35] = self.ptr_mask;
        b[36] = self.retains_mask;
        b[37] = self.frees_mask;
        b[38] = self.reads_mask;
        b[39] = self.writes_mask;
        b[40] = self.counted_by_mask;
        b[41] = self.zero_term_mask;
        b[42] = self.tier;
        b[43] = self.blame_max_tier;
        let mut i = 0;
        while i < 4 {
            put16(b, 44 + i * 2, self.bound_const[i]);
            b[52 + i] = self.counted_by_param[i];
            i += 1;
        }
        Field::put32(b, 56, self.edge_head);
        Field::put32(b, 60, self.blame_count);
        b[64] = self.may_free_mask;
    }
}

impl UnsafeSite {
    fn decode(b: &[u8; SITE_REC]) -> UnsafeSite {
        UnsafeSite {
            unit: Field::get32(b, 0),
            caller: Field::get32(b, 4),
            callee: Field::get32(b, 8),
            node: Field::get64(b, 12),
            offset: Field::get64(b, 20),
            buf_len: get16(b, 28),
            len_val: get16(b, 30),
            kind: b[32],
            resolved: b[33],
            enforced_by_cheri: b[34],
            is_foreign_so: b[35],
        }
    }

    fn encode(&self, b: &mut [u8; SITE_REC]) {
        Field::put32(b, 0, self.unit);
        Field::put32(b, 4, self.caller);
        Field::put32(b, 8, self.callee);
        Field::put64(b, 12, self.node);
        Field::put64(b, 20, self.offset);
        put16(b, 28, self.buf_len);
        put16(b, 30, self.len_val);
        b[32] = self.kind;
        b[33] = self.resolved;
        b[34] = self.enforced_by_cheri;
        b[35] = self.is_foreign_so;
    }
}

impl WholeTree {
    fn add_edge(&mut self, system: &mut System, mut e: CallEdge) {
        if let Some(mut caller) = self.sym_get(system, e.caller) {
            e.next_edge = caller.edge_head;
            let mut rec = [0u8; EDGE_REC];
            e.encode(&mut rec);
            if let Ok(idx) = self.edges.add(system, &rec) {
                caller.edge_head = idx as u32;
                self.sym_set(system, e.caller, &caller);
            }
        }
    }

    fn add_event(&mut self, system: &mut System, ev: &LifecycleEvent) {
        let mut rec = [0u8; EVENT_REC];
        ev.encode(&mut rec);
        let _ = self.events.add(system, &rec);
    }

    fn add_ret_edge(&mut self, system: &mut System, caller: u32, callee: u32) {
        let mut rec = [0u8; RET_REC];
        Field::put32(&mut rec, 0, caller);
        Field::put32(&mut rec, 4, callee);
        let _ = self.ret_edges.add(system, &rec);
    }

    fn add_site(&mut self, system: &mut System, site: &UnsafeSite) {
        let mut rec = [0u8; SITE_REC];
        site.encode(&mut rec);
        let _ = self.sites.add(system, &rec);
    }

    fn add_unit(&mut self, system: &mut System, path: &[u8]) {
        if path.is_empty() {
            return;
        }
        if let Ok(off) = self.unit_paths.add(system, path) {
            let mut rec = [0u8; UNIT_REC];
            Field::put64(&mut rec, 0, off);
            Field::put32(&mut rec, 8, path.len() as u32);
            let _ = self.unit_meta.add(system, &rec);
        }
    }

    fn find_sym(&mut self, system: &mut System, raw: &[u8]) -> Option<u32> {
        let name = normalize_sym(raw);
        if name.is_empty() {
            return None;
        }
        let h = hash_bytes(name);
        let mut probe = self.sym_index.probe(h);
        let mut buf = [0u8; NAME_MAX];
        while let Ok(Some((_tag, idx))) = self.sym_index.probe_next(system, h, &mut probe) {
            let n = self.sym_name(system, idx as u32, &mut buf);
            if n == name.len() && &buf[..n] == name {
                return Some(idx as u32);
            }
        }
        None
    }

    fn finish(&mut self, system: &mut System) {
        self.sym_names.finish(system);
        self.sym_entries.finish(system);
        self.sym_index.finish(system);
        self.edges.finish(system);
        self.ret_edges.finish(system);
        self.events.finish(system);
        self.sites.finish(system);
        self.unit_paths.finish(system);
        self.unit_meta.finish(system);
        self.visited_manifests.finish(system);
    }

    fn intern_sym(&mut self, system: &mut System, raw: &[u8]) -> Option<u32> {
        let name = normalize_sym(raw);
        if name.is_empty() {
            return None;
        }
        if let Some(id) = self.find_sym(system, name) {
            return Some(id);
        }
        let off = self.sym_names.add(system, name).ok()?;
        let s = SymRec {
            name_off: off,
            name_len: name.len() as u32,
            def_unit: NONE,
            def_offset: 0,
            def_node: 0,
            flags: 0,
            param_count: 0,
            ptr_mask: 0,
            retains_mask: 0,
            frees_mask: 0,
            reads_mask: 0,
            writes_mask: 0,
            counted_by_mask: 0,
            zero_term_mask: 0,
            tier: TIER_UNREACHABLE,
            blame_max_tier: TIER_UNREACHABLE,
            bound_const: [0; 4],
            counted_by_param: [0xffu8; 4],
            edge_head: NONE,
            blame_count: 0,
            may_free_mask: 0,
        };
        let mut rec = [0u8; SYM_REC];
        s.encode(&mut rec);
        let id = self.sym_entries.add(system, &rec).ok()? as u32;
        let h = hash_bytes(name);
        let _ = self.sym_index.insert(system, h, id as u64, id as u64);
        Some(id)
    }

    fn new(system: &mut System, temp_dir: &[u8]) -> Option<WholeTree> {
        let sym_names = Bytes::new(system, temp_dir, PAGES).ok()?;
        let sym_entries = Store::new(system, temp_dir, SYM_REC, PAGES).ok()?;
        let sym_index = HashIndex::new(system, temp_dir, PAGES).ok()?;
        let edges = Store::new(system, temp_dir, EDGE_REC, PAGES).ok()?;
        let ret_edges = Store::new(system, temp_dir, RET_REC, PAGES).ok()?;
        let events = Store::new(system, temp_dir, EVENT_REC, PAGES).ok()?;
        let sites = Store::new(system, temp_dir, SITE_REC, PAGES).ok()?;
        let unit_paths = Bytes::new(system, temp_dir, PAGES).ok()?;
        let unit_meta = Store::new(system, temp_dir, UNIT_REC, PAGES).ok()?;
        let visited_manifests = HashIndex::new(system, temp_dir, 4).ok()?;
        Some(WholeTree {
            sym_names,
            sym_entries,
            sym_index,
            edges,
            ret_edges,
            events,
            sites,
            unit_paths,
            unit_meta,
            visited_manifests,
            is_cheri_hw: false,
            shared_lib_count: 0,
            foreign_so_count: 0,
            entry: [0; NAME_MAX],
            entry_len: 0,
            steps: 0,
            cap_exceeded: false,
            x001_count: 0,
            x002_count: 0,
            resolved_count: 0,
            unresolved_count: 0,
            total_sites: 0,
            defined_fns: 0,
        })
    }

    fn seed_builtins(&mut self, system: &mut System) {
        let allocs: [&[u8]; 14] = [
            b"malloc",
            b"calloc",
            b"realloc",
            b"aligned_alloc",
            b"kmalloc",
            b"kzalloc",
            b"vmalloc",
            b"vzalloc",
            b"kcalloc",
            b"krealloc",
            b"heap_allocate",
            b"heap_allocate_array",
            b"cap_alloc",
            b"alloc",
        ];
        let mut i = 0;
        while i < allocs.len() {
            if let Some(id) = self.intern_sym(system, allocs[i])
                && let Some(mut s) = self.sym_get(system, id)
            {
                s.flags |= SYM_ALLOCATES | SYM_HAS_CONTRACT;
                self.sym_set(system, id, &s);
            }
            i += 1;
        }
        let freers: [&[u8]; 7] = [
            b"free",
            b"kfree",
            b"vfree",
            b"kvfree",
            b"heap_free",
            b"cap_free",
            b"dealloc",
        ];
        i = 0;
        while i < freers.len() {
            if let Some(id) = self.intern_sym(system, freers[i])
                && let Some(mut s) = self.sym_get(system, id)
            {
                s.frees_mask |= 1;
                s.flags |= SYM_HAS_CONTRACT;
                self.sym_set(system, id, &s);
            }
            i += 1;
        }
    }

    fn sym_get(&mut self, system: &mut System, id: u32) -> Option<SymRec> {
        let mut rec = [0u8; SYM_REC];
        if self.sym_entries.get(system, id as u64, &mut rec).is_err() {
            return None;
        }
        Some(SymRec::decode(&rec))
    }

    fn sym_name(&mut self, system: &mut System, id: u32, out: &mut [u8; NAME_MAX]) -> usize {
        let s = match self.sym_get(system, id) {
            Some(s) => s,
            None => return 0,
        };
        let take = if (s.name_len as usize) > NAME_MAX {
            NAME_MAX
        } else {
            s.name_len as usize
        };
        match self.sym_names.copy(system, s.name_off, &mut out[..take]) {
            Ok(n) => n,
            Err(_) => 0,
        }
    }

    fn sym_set(&mut self, system: &mut System, id: u32, s: &SymRec) {
        let mut rec = [0u8; SYM_REC];
        s.encode(&mut rec);
        let _ = self.sym_entries.set(system, id as u64, &rec);
    }

    fn tick(&mut self) -> bool {
        self.steps += 1;
        if self.steps >= MAX_STEPS {
            self.cap_exceeded = true;
            return false;
        }
        true
    }

    fn unit_path(&mut self, system: &mut System, idx: u32, out: &mut [u8; PATH]) -> usize {
        let mut rec = [0u8; UNIT_REC];
        if self.unit_meta.get(system, idx as u64, &mut rec).is_err() {
            return 0;
        }
        let off = Field::get64(&rec, 0);
        let len = Field::get32(&rec, 8) as usize;
        let take = if len > PATH { PATH } else { len };
        match self.unit_paths.copy(system, off, &mut out[..take]) {
            Ok(n) => n,
            Err(_) => 0,
        }
    }
}

fn bfs_mark_tier(
    system: &mut System,
    wt: &mut WholeTree,
    wl: &mut Worklist,
    tier: u8,
) {
    let mut visited_edges = 0u64;
    while visited_edges < MAX_BFS_STEPS {
        let cur = match wl.pop(system) {
            Ok(Some(id)) => id,
            _ => break,
        };
        let mut s = match wt.sym_get(system, cur) {
            Some(s) => s,
            None => continue,
        };
        if s.tier < tier {
            s.tier = tier;
            wt.sym_set(system, cur, &s);
        }
        let mut eidx = s.edge_head;
        while eidx != NONE && visited_edges < MAX_BFS_STEPS {
            let mut rec = [0u8; EDGE_REC];
            if wt.edges.get(system, eidx as u64, &mut rec).is_err() {
                break;
            }
            let e = CallEdge::decode(&rec);
            visited_edges += 1;
            if let Some(callee) = wt.sym_get(system, e.callee)
                && callee.tier < tier
            {
                let _ = wl.push_if_new(system, e.callee);
            }
            eidx = e.next_edge;
        }
    }
}

fn check_condition_bounds(
    system: &mut System,
    nodes: &mut Nodes,
    fctx: &mut FnContext,
    cond_id: u32,
) {
    if cond_id == NO_NODE {
        return;
    }
    let n = match nodes.get(system, cond_id) {
        Ok(n) => n,
        Err(_) => return,
    };
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
        return;
    }
    let mut hbuf = [0u8; 32];
    let hn = node_text(system, nodes, n.first, &mut hbuf);
    let h = &hbuf[..hn];
    if h == b"lt" || h == b"le" || h == b"ne" {
        if let (Ok(Some(lhs)), Ok(Some(rhs))) = (
            nodes.child(system, cond_id, 1),
            nodes.child(system, cond_id, 2),
        ) {
            // Check `(lt i n)` where `n` is a parameter
            let mut lbuf = [0u8; 64];
            let ln = node_text(system, nodes, lhs, &mut lbuf);
            let mut rbuf = [0u8; 64];
            let rn = node_text(system, nodes, rhs, &mut rbuf);
            if let Some(ri) = fctx.find_local(&rbuf[..rn])
                && fctx.locals[ri].param_idx < 8
            {
                fctx.push_bound(&lbuf[..ln], fctx.locals[ri].param_idx);
            }
            // Check `(ne (deref p) 0)` or `(ne (index p i) 0)` -> zero-terminated
            if h == b"ne"
                && const_u16(system, nodes, rhs, 0) == Some(0)
                && let Some(li) = peel_local_ref(system, nodes, fctx, lhs, 0)
                && fctx.locals[li].param_idx < 8
            {
                fctx.zero_term_mask |= 1 << fctx.locals[li].param_idx;
            }
            // Check `(ne p nil)` / `(eq p nil)` -> null-safe
            if &rbuf[..rn] == b"nil"
                && let Some(li) = peel_local_ref(system, nodes, fctx, lhs, 0)
                && fctx.locals[li].param_idx < 8
            {
                fctx.null_safe = true;
            }
        }
    } else if h == b"eq"
        && let (Ok(Some(lhs)), Ok(Some(rhs))) = (
            nodes.child(system, cond_id, 1),
            nodes.child(system, cond_id, 2),
        )
    {
        let mut rbuf = [0u8; 32];
        let rn = node_text(system, nodes, rhs, &mut rbuf);
        if &rbuf[..rn] == b"nil"
            && let Some(li) = peel_local_ref(system, nodes, fctx, lhs, 0)
            && fctx.locals[li].param_idx < 8
        {
            fctx.null_safe = true;
        }
    }
}

fn collect_whole_tree_report(system: &mut System, wt: &mut WholeTree, report: &mut Report) {
    let mut ubuf = [0u8; PATH];
    let mut cbuf = [0u8; NAME_MAX];
    let mut kbuf = [0u8; NAME_MAX];
    let scount = wt.sites.length();
    let mut si = 0u64;
    while si < scount {
        let mut rec = [0u8; SITE_REC];
        if wt.sites.get(system, si, &mut rec).is_ok() {
            let site = UnsafeSite::decode(&rec);
            if site.resolved == 0 {
                let un = wt.unit_path(system, site.unit, &mut ubuf);
                let cn = wt.sym_name(system, site.caller, &mut cbuf);
                let kn = if site.callee != NONE {
                    wt.sym_name(system, site.callee, &mut kbuf)
                } else {
                    0
                };
                let enforced: &[u8] = if site.enforced_by_cheri != 0 {
                    b"hardware-cheri"
                } else {
                    b"none"
                };
                let domain: &[u8] = match site.kind {
                    KIND_TEMPORAL => b"temporal",
                    KIND_RAII => b"raii",
                    _ => b"spatial",
                };
                let subject: &[u8] = if kn > 0 { &kbuf[..kn] } else { &cbuf[..cn] };
                report.push(ReportEntry::new(
                    &ubuf[..un],
                    site.offset.saturating_add(1),
                    &cbuf[..cn],
                    domain,
                    b"unresolved-cross-tu",
                    b"warning",
                    b"unproven",
                    enforced,
                    subject,
                    b"unresolved cross-TU unsafe region",
                    b"add contract or narrow capability across call boundary",
                ));
            }
        }
        si += 1;
    }
}

fn const_u16(system: &mut System, nodes: &mut Nodes, expr_id: u32, depth: u32) -> Option<u16> {
    if expr_id == NO_NODE || depth > 6 {
        return None;
    }
    let n = match nodes.get(system, expr_id) {
        Ok(n) => n,
        Err(_) => return None,
    };
    if n.kind == Kind::Integer && !n.negative && n.value <= u16::MAX as u128 {
        return Some(n.value as u16);
    }
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let mut hbuf = [0u8; 32];
        let hn = node_text(system, nodes, n.first, &mut hbuf);
        if (&hbuf[..hn] == b"the" || &hbuf[..hn] == b"cast")
            && let Ok(Some(arg)) = nodes.child(system, expr_id, 2)
        {
            return const_u16(system, nodes, arg, depth + 1);
        }
    }
    None
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn default_facts_path(manifest: &[u8], out: &mut [u8; PATH]) -> usize {
    let suffix = b".build.lisp";
    if ends_with(manifest, suffix) {
        let stem = &manifest[..manifest.len() - suffix.len()];
        concat(&[stem, b".facts"], out).unwrap_or(0)
    } else {
        concat(&[manifest, b".facts"], out).unwrap_or(0)
    }
}

fn emit_diag(
    system: &mut System,
    codes: &Codes,
    reporter: &mut Reporter,
    code: &[u8],
    file: &[u8],
    msg: &[u8],
) {
    let span = Span::new(0, Position::new(), 0);
    if let Some(mut d) = Diagnostic::new(codes, Severity::Error, code, file, span) {
        d.detail(msg);
        reporter.report(system, &d, b"");
    }
}

fn ends_with(haystack: &[u8], suffix: &[u8]) -> bool {
    haystack.len() >= suffix.len() && &haystack[haystack.len() - suffix.len()..] == suffix
}

fn ensure_enforced_by(w: &mut Writer) {
    if w.relations.find(b"enforced_by").is_some() {
        return;
    }
    if let Some(mut r) = Relation::new(b"enforced_by") {
        if let Some(c) = Column::new(b"unit", FactKind::U64) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"node", FactKind::U64) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"function", FactKind::Str) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"kind", FactKind::Sym) {
            r.add(c);
        }
        if let Some(c) = Column::new(b"enforced_by", FactKind::Sym) {
            r.add(c);
        }
        r.key(b"unit");
        r.key(b"node");
        r.key(b"kind");
        w.relations.add(r);
    }
}

fn extract_call_head(
    system: &mut System,
    nodes: &mut Nodes,
    expr_id: u32,
    out: &mut [u8; NAME_MAX],
    depth: u32,
) -> usize {
    if expr_id == NO_NODE || depth > 6 {
        return 0;
    }
    let n = match nodes.get(system, expr_id) {
        Ok(n) => n,
        Err(_) => return 0,
    };
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
        return 0;
    }
    let hn = node_text(system, nodes, n.first, out);
    if &out[..hn] == b"cast" || &out[..hn] == b"the" {
        if let Ok(Some(arg)) = nodes.child(system, expr_id, 2) {
            return extract_call_head(system, nodes, arg, out, depth + 1);
        }
        return 0;
    }
    if is_lisp_special(&out[..hn]) {
        return 0;
    }
    hn
}

fn get16(b: &[u8], at: usize) -> u16 {
    Field::get(b, at, 2) as u16
}

fn is_init_name(name: &[u8]) -> bool {
    starts_with(name, b"init_")
        || starts_with(name, b"__init")
        || starts_with(name, b"do_init")
        || starts_with(name, b"early_init")
        || starts_with(name, b"start_kernel")
        || starts_with(name, b"setup_arch")
}

fn is_lisp_special(h: &[u8]) -> bool {
    let specials: [&[u8]; 66] = [
        b"begin",
        b"do",
        b"let",
        b"if",
        b"if-some",
        b"when",
        b"while",
        b"loop",
        b"recur",
        b"for",
        b"cond",
        b"switch",
        b"case",
        b"case-range",
        b"default",
        b"break",
        b"continue",
        b"return",
        b"goto",
        b"label",
        b"set!",
        b"vreset!",
        b"deref",
        b"index",
        b"field",
        b"addr-of",
        b"cast",
        b"the",
        b"sizeof",
        b"alignof",
        b"typeof",
        b"unsafe",
        b"asm",
        b"loc",
        b"with-region",
        b"drop",
        b"add",
        b"sub",
        b"mul",
        b"div",
        b"rem",
        b"mod",
        b"and",
        b"or",
        b"xor",
        b"not",
        b"shl",
        b"shr",
        b"eq",
        b"ne",
        b"lt",
        b"le",
        b"gt",
        b"ge",
        b"band",
        b"bor",
        b"bxor",
        b"bnot",
        b"neg",
        b"bit-and",
        b"bit-or",
        b"bit-xor",
        b"bit-not",
        b"member-access",
        b"call",
        b"new",
    ];
    let mut i = 0;
    while i < specials.len() {
        if h == specials[i] {
            return true;
        }
        i += 1;
    }
    contains_bytes(h, b".trap")
        || contains_bytes(h, b".wrap")
        || contains_bytes(h, b".sat")
        || starts_with(h, b"cap.")
        || starts_with(h, b"cap-")
        || starts_with(h, b"atomic.")
        || h == b"uninit"
        || h == b"size-of"
        || h == b"align-of"
}

fn is_pointer_type(system: &mut System, nodes: &mut Nodes, ty_id: u32) -> (bool, u16) {
    let n = match nodes.get(system, ty_id) {
        Ok(n) => n,
        Err(_) => return (false, 0),
    };
    if n.kind != Kind::List || n.bracket != Bracket::Round {
        return (false, 0);
    }
    let h_id = n.first;
    if h_id == NO_NODE {
        return (false, 0);
    }
    let mut hbuf = [0u8; 32];
    let hn = node_text(system, nodes, h_id, &mut hbuf);
    let h = &hbuf[..hn];
    if h == b"array" {
        if let Ok(Some(len_id)) = nodes.child(system, ty_id, 2)
            && let Ok(ln) = nodes.get(system, len_id)
            && ln.kind == Kind::Integer
            && !ln.negative
            && ln.value > 0
            && ln.value <= u16::MAX as u128
        {
            return (true, ln.value as u16);
        }
        return (true, 0);
    }
    if h == b"ptr"
        || h == b"lease"
        || h == b"own"
        || h == b"slice"
        || h == b"mut-slice"
        || h == b"ref"
        || h == b"rref"
        || h == b"cap"
    {
        return (true, 0);
    }
    (false, 0)
}

fn load_manifest(
    system: &mut System,
    wt: &mut WholeTree,
    manifest_path: &[u8],
    temp_dir: &[u8],
    follow_shared_libs: bool,
    depth: u32,
) -> bool {
    if depth > MAX_MANIFEST_DEPTH {
        return true;
    }
    let mh = hash_bytes(manifest_path);
    if let Ok(Some(_)) = wt.visited_manifests.get(system, mh, manifest_path.len() as u64) {
        return true;
    }
    let _ = wt
        .visited_manifests
        .insert(system, mh, manifest_path.len() as u64, 1);

    let fd = match system.open(manifest_path, Access::Read) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let input = match Input::new(system, fd, None, PAGES) {
        Ok(i) => i,
        Err(_) => {
            system.close(fd);
            return false;
        }
    };
    let mut reader = Reader::new(input, 0, Limits::new());
    let mut nodes = match Nodes::new(system, temp_dir, PAGES) {
        Ok(n) => n,
        Err(_) => {
            reader.input.finish();
            system.close(fd);
            return false;
        }
    };
    let ok_read = reader.run(system, &mut nodes) == Ok(true);
    if !ok_read {
        nodes.finish(system);
        reader.input.finish();
        system.close(fd);
        return false;
    }

    let mut head_buf = [0u8; 64];
    let head_id = match nodes.child(system, 0, 0) {
        Ok(Some(id)) => id,
        _ => NO_NODE,
    };
    let hlen = if head_id != NO_NODE {
        node_text(system, &mut nodes, head_id, &mut head_buf)
    } else {
        0
    };
    if &head_buf[..hlen] != b"build-manifest" {
        nodes.finish(system);
        reader.input.finish();
        system.close(fd);
        return false;
    }

    let map_id = match nodes.child(system, 0, 1) {
        Ok(Some(id)) => id,
        _ => {
            nodes.finish(system);
            reader.input.finish();
            system.close(fd);
            return false;
        }
    };

    let base_dir = dirname(manifest_path);
    if depth == 0 {
        let entry_id = map_lookup(system, &mut nodes, map_id, b":entry");
        if entry_id != NO_NODE {
            wt.entry_len = node_text(system, &mut nodes, entry_id, &mut wt.entry);
        }
        let mut tbuf = [0u8; 256];
        let cap_id = map_lookup(system, &mut nodes, map_id, b":capabilities");
        if cap_id != NO_NODE {
            let cn = node_text(system, &mut nodes, cap_id, &mut tbuf);
            if contains_bytes(&tbuf[..cn], b":format :y")
                || contains_bytes(&tbuf[..cn], b":format :cheriot")
            {
                wt.is_cheri_hw = true;
            }
        }
        let tgt_id = map_lookup(system, &mut nodes, map_id, b":target");
        if tgt_id != NO_NODE {
            let tn = node_text(system, &mut nodes, tgt_id, &mut tbuf);
            if contains_bytes(&tbuf[..tn], b"cheriot")
                || contains_bytes(&tbuf[..tn], b"imacy")
                || contains_bytes(&tbuf[..tn], b"rvy")
            {
                wt.is_cheri_hw = true;
            }
        }
    }

    let units_id = map_lookup(system, &mut nodes, map_id, b":units");
    if units_id != NO_NODE
        && let Ok(unode) = nodes.get(system, units_id)
    {
        let mut cur = unode.first;
        let mut raw_buf = [0u8; PATH];
        let mut res_buf = [0u8; PATH];
        while cur != NO_NODE {
            let src_id = map_lookup(system, &mut nodes, cur, b":source-lisp");
            if src_id != NO_NODE {
                let rn = node_text(system, &mut nodes, src_id, &mut raw_buf);
                let pn = resolve_path(base_dir, &raw_buf[..rn], &mut res_buf);
                if pn > 0 {
                    wt.add_unit(system, &res_buf[..pn]);
                }
            }
            cur = match nodes.get(system, cur) {
                Ok(n) => n.next,
                Err(_) => NO_NODE,
            };
        }
    }

    let mut sub_manifests = [[0u8; PATH]; 32];
    let mut sub_lens = [0usize; 32];
    let mut sub_count = 0usize;

    let slibs_id = map_lookup(system, &mut nodes, map_id, b":shared-libs");
    if slibs_id != NO_NODE
        && let Ok(snode) = nodes.get(system, slibs_id)
    {
        let mut cur = snode.first;
        let mut raw_buf = [0u8; PATH];
        let mut res_buf = [0u8; PATH];
        while cur != NO_NODE {
            wt.shared_lib_count += 1;
            let sm_id = map_lookup(system, &mut nodes, cur, b":manifest");
            if sm_id != NO_NODE {
                if follow_shared_libs && sub_count < 32 {
                    let rn = node_text(system, &mut nodes, sm_id, &mut raw_buf);
                    let pn = resolve_path(base_dir, &raw_buf[..rn], &mut res_buf);
                    if pn > 0 {
                        sub_manifests[sub_count][..pn].copy_from_slice(&res_buf[..pn]);
                        sub_lens[sub_count] = pn;
                        sub_count += 1;
                    }
                }
            } else {
                wt.foreign_so_count += 1;
            }
            cur = match nodes.get(system, cur) {
                Ok(n) => n.next,
                Err(_) => NO_NODE,
            };
        }
    }

    nodes.finish(system);
    reader.input.finish();
    system.close(fd);

    let mut si = 0;
    while si < sub_count {
        let _ = load_manifest(
            system,
            wt,
            &sub_manifests[si][..sub_lens[si]],
            temp_dir,
            follow_shared_libs,
            depth + 1,
        );
        si += 1;
    }
    true
}

fn map_lookup(system: &mut System, nodes: &mut Nodes, map_id: u32, key: &[u8]) -> u32 {
    let map = match nodes.get(system, map_id) {
        Ok(n) if n.kind == Kind::List && n.bracket == Bracket::Curly => n,
        _ => return NO_NODE,
    };
    let mut cur = map.first;
    let mut kbuf = [0u8; 64];
    while cur != NO_NODE {
        let kn = node_text(system, nodes, cur, &mut kbuf);
        let k_node = match nodes.get(system, cur) {
            Ok(n) => n,
            Err(_) => return NO_NODE,
        };
        let val_id = k_node.next;
        if val_id == NO_NODE {
            return NO_NODE;
        }
        if kn == key.len() && &kbuf[..kn] == key {
            return val_id;
        }
        cur = match nodes.get(system, val_id) {
            Ok(n) => n.next,
            Err(_) => return NO_NODE,
        };
    }
    NO_NODE
}

fn node_text(system: &mut System, nodes: &mut Nodes, id: u32, out: &mut [u8]) -> usize {
    let n = match nodes.get(system, id) {
        Ok(n) => n,
        Err(_) => return 0,
    };
    match nodes.text(system, &n, out) {
        Ok(k) => {
            if k > out.len() {
                out.len()
            } else {
                k
            }
        }
        Err(_) => 0,
    }
}

fn normalize_sym(raw: &[u8]) -> &[u8] {
    if raw.len() > 2 && &raw[..2] == b"c/" {
        &raw[2..]
    } else if raw.len() > 4 && &raw[..4] == b"cxx/" {
        &raw[4..]
    } else {
        raw
    }
}

fn parse_extern_contract(system: &mut System, wt: &mut WholeTree, nodes: &mut Nodes) {
    let name_id = match nodes.child(system, 0, 1) {
        Ok(Some(id)) => id,
        _ => return,
    };
    let mut nbuf = [0u8; NAME_MAX];
    let nn = node_text(system, nodes, name_id, &mut nbuf);
    if nn == 0 {
        return;
    }
    let sym_id = match wt.intern_sym(system, &nbuf[..nn]) {
        Some(id) => id,
        None => return,
    };
    let mut s = match wt.sym_get(system, sym_id) {
        Some(s) => s,
        None => return,
    };
    s.flags |= SYM_EXTERN;
    let at = match nodes.get(system, name_id) {
        Ok(n) => n.next,
        Err(_) => NO_NODE,
    };
    if at == NO_NODE {
        wt.sym_set(system, sym_id, &s);
        return;
    }
    let attr_node = match nodes.get(system, at) {
        Ok(n) => n,
        Err(_) => return,
    };
    if attr_node.kind != Kind::List || attr_node.bracket != Bracket::Curly {
        wt.sym_set(system, sym_id, &s);
        return;
    }
    let params_id = attr_node.next;
    let mut pnames = [[0u8; 64]; 8];
    let mut plens = [0usize; 8];
    let mut pcount = 0usize;
    if params_id != NO_NODE
        && let Ok(pvec) = nodes.get(system, params_id)
        && pvec.kind == Kind::List
        && pvec.bracket == Bracket::Square
    {
        let mut p = pvec.first;
        while p != NO_NODE && pcount < 8 {
            plens[pcount] = node_text(system, nodes, p, &mut pnames[pcount]);
            let t = match nodes.get(system, p) {
                Ok(n) => n.next,
                Err(_) => NO_NODE,
            };
            if t == NO_NODE {
                break;
            }
            let (is_ptr, _) = is_pointer_type(system, nodes, t);
            if is_ptr {
                s.ptr_mask |= 1 << pcount;
            }
            pcount += 1;
            let mut after = match nodes.get(system, t) {
                Ok(n) => n.next,
                Err(_) => NO_NODE,
            };
            if after != NO_NODE
                && let Ok(an) = nodes.get(system, after)
                && an.kind == Kind::List
                && an.bracket == Bracket::Curly
            {
                after = an.next;
            }
            p = after;
        }
    }
    if pcount as u8 > s.param_count {
        s.param_count = pcount as u8;
    }

    let ret_id = map_lookup(system, nodes, at, b":retains");
    if ret_id != NO_NODE {
        s.flags |= SYM_HAS_CONTRACT;
        let mut rb = [0u8; 32];
        let rn = node_text(system, nodes, ret_id, &mut rb);
        if &rb[..rn] == b":none" {
            s.retains_mask = 0;
        } else if let Ok(v) = nodes.get(system, ret_id)
            && v.kind == Kind::List
        {
            let mut cur = v.first;
            while cur != NO_NODE {
                let mut ab = [0u8; 64];
                let an = node_text(system, nodes, cur, &mut ab);
                let mut k = 0;
                while k < pcount {
                    if plens[k] == an && pnames[k][..an] == ab[..an] {
                        s.retains_mask |= 1 << k;
                    }
                    k += 1;
                }
                cur = match nodes.get(system, cur) {
                    Ok(n) => n.next,
                    Err(_) => NO_NODE,
                };
            }
        }
    }
    let frees_id = map_lookup(system, nodes, at, b":frees");
    if frees_id != NO_NODE {
        s.flags |= SYM_HAS_CONTRACT;
        if let Ok(v) = nodes.get(system, frees_id)
            && v.kind == Kind::List
        {
            let mut cur = v.first;
            while cur != NO_NODE {
                let mut ab = [0u8; 64];
                let an = node_text(system, nodes, cur, &mut ab);
                let mut k = 0;
                while k < pcount {
                    if plens[k] == an && pnames[k][..an] == ab[..an] {
                        s.frees_mask |= 1 << k;
                    }
                    k += 1;
                }
                cur = match nodes.get(system, cur) {
                    Ok(n) => n.next,
                    Err(_) => NO_NODE,
                };
            }
        }
    }
    let alloc_id = map_lookup(system, nodes, at, b":allocates");
    if alloc_id != NO_NODE {
        let mut ab = [0u8; 16];
        let an = node_text(system, nodes, alloc_id, &mut ab);
        if &ab[..an] == b"true" {
            s.flags |= SYM_ALLOCATES | SYM_HAS_CONTRACT;
        }
    }
    let zt_id = map_lookup(system, nodes, at, b":zero-terminated");
    if zt_id != NO_NODE {
        s.flags |= SYM_HAS_CONTRACT;
        s.zero_term_mask |= 1;
    }
    let reads_id = map_lookup(system, nodes, at, b":reads");
    if reads_id != NO_NODE {
        s.flags |= SYM_HAS_CONTRACT;
        s.counted_by_mask |= 1;
    }
    let writes_id = map_lookup(system, nodes, at, b":writes");
    if writes_id != NO_NODE {
        s.flags |= SYM_HAS_CONTRACT;
        s.counted_by_mask |= 1;
    }
    if (s.flags & SYM_HAS_CONTRACT) != 0 && s.retains_mask == 0 && s.frees_mask == 0 {
        s.flags |= SYM_PURE_BORROW;
    }
    wt.sym_set(system, sym_id, &s);
}

fn parse_safety_callee(safety: &[u8], out: &mut [u8; NAME_MAX]) -> usize {
    // Stage 1 patterns:
    //   "how much of `p` `callee` reads or writes is not known"
    //   "whether `callee` retains `p` is not known"
    //   "whether `callee` frees `p` is not known"
    let mut ticks = [(0usize, 0usize); 4];
    let mut tcount = 0usize;
    let mut i = 0usize;
    while i < safety.len() && tcount < 4 {
        if safety[i] == b'`' {
            let start = i + 1;
            let mut j = start;
            while j < safety.len() && safety[j] != b'`' {
                j += 1;
            }
            if j < safety.len() && j > start {
                ticks[tcount] = (start, j);
                tcount += 1;
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    let chosen = if (contains_bytes(safety, b"reads or writes is not known")
        || contains_bytes(safety, b"may be kept or freed by"))
        && tcount >= 2
    {
        Some(ticks[1])
    } else if (contains_bytes(safety, b"retains")
        || contains_bytes(safety, b"frees")
        || contains_bytes(safety, b"unknown function"))
        && tcount >= 1
    {
        Some(ticks[0])
    } else {
        None
    };
    if let Some((s, e)) = chosen {
        let len = if e - s > NAME_MAX { NAME_MAX } else { e - s };
        out[..len].copy_from_slice(&safety[s..s + len]);
        return len;
    }
    0
}

fn pass1_scan_units(
    system: &mut System,
    wt: &mut WholeTree,
    temp_dir: &[u8],
    options: &Options,
    report: &mut Report,
) {
    let scan_purecap = options.report.includes_domain(b"purecap");
    let ptr_bytes = if options.pointer_bytes > 0 {
        u64::from(options.pointer_bytes)
    } else if wt.is_cheri_hw {
        16
    } else {
        8
    };
    let mut purecap = PurecapPort::new(ptr_bytes);
    let unit_count = wt.unit_meta.length() as u32;
    let mut u = 0u32;
    let mut path_buf = [0u8; PATH];
    while u < unit_count && !wt.cap_exceeded {
        let pn = wt.unit_path(system, u, &mut path_buf);
        if pn == 0 {
            u += 1;
            continue;
        }
        let fd = match system.open(&path_buf[..pn], Access::Read) {
            Ok(f) => f,
            Err(_) => {
                u += 1;
                continue;
            }
        };
        let mut input = match Input::new(system, fd, None, PAGES) {
            Ok(i) => i,
            Err(_) => {
                system.close(fd);
                u += 1;
                continue;
            }
        };
        let mut form_index = match FormIndex::build_with_pages(system, &mut input, temp_dir, PAGES)
        {
            Ok(idx) => idx,
            Err(_) => {
                input.finish();
                system.close(fd);
                u += 1;
                continue;
            }
        };
        let mut reader = Reader::new(input, u, Limits::new());
        let mut nodes = match Nodes::new(system, temp_dir, PAGES) {
            Ok(n) => n,
            Err(_) => {
                form_index.finish(system);
                reader.input.finish();
                system.close(fd);
                u += 1;
                continue;
            }
        };
        let mut in_cheriot_compartment = false;
        let fcount = form_index.count();
        let mut fi = 0u64;
        while fi < fcount && !wt.cap_exceeded {
            let entry = match form_index.entry(system, fi) {
                Ok(e) => e,
                Err(_) => break,
            };
            if entry.kind == FormKind::Ns
                || entry.kind == FormKind::Defn
                || entry.kind == FormKind::Extern
                || entry.kind == FormKind::Declare
                || (scan_purecap
                    && (entry.kind == FormKind::Def || entry.kind == FormKind::Record))
            {
                reader.restart();
                FormIndex::seek_to_form(&mut reader.input, &entry);
                reader.position.offset = entry.byte_offset;
                if let Ok(true) = reader.run(system, &mut nodes) {
                    if scan_purecap {
                        purecap.scan_form(system, &mut nodes, &path_buf[..pn], 0, report);
                    }
                    if entry.kind == FormKind::Ns {
                        if let Ok(Some(amap)) = nodes.child(system, 0, 2)
                            && map_lookup(system, &mut nodes, amap, b":compartment") != NO_NODE
                        {
                            in_cheriot_compartment = true;
                        }
                    } else if entry.kind == FormKind::Extern || entry.kind == FormKind::Declare {
                        parse_extern_contract(system, wt, &mut nodes);
                    } else if entry.kind == FormKind::Defn {
                        scan_defn(
                            system,
                            wt,
                            &mut nodes,
                            u,
                            entry.byte_offset,
                            fi + 1,
                            in_cheriot_compartment,
                        );
                    }
                }
            }
            fi += 1;
        }
        nodes.finish(system);
        form_index.finish(system);
        reader.input.finish();
        system.close(fd);
        u += 1;
    }
}

fn pass2_evaluate_sites_and_bugs(
    system: &mut System,
    wt: &mut WholeTree,
    codes: &Codes,
    reporter: &mut Reporter,
    facts_writer: &mut Option<Writer>,
) {
    // 1. Evaluate unsafe sites (resolve safe cross-TU calls, track callee blame)
    let scount = wt.sites.length();
    wt.total_sites = scount as u32;
    let mut si = 0u64;
    while si < scount {
        let mut rec = [0u8; SITE_REC];
        if wt.sites.get(system, si, &mut rec).is_ok() {
            let mut site = UnsafeSite::decode(&rec);
            let mut resolved = false;
            if site.callee != NONE
                && !wt.cap_exceeded
                && let Some(callee) = wt.sym_get(system, site.callee)
            {
                let known = (callee.flags & (SYM_DEFINED | SYM_HAS_CONTRACT)) != 0;
                if known {
                    let temporal_ok = (callee.flags & SYM_PURE_BORROW) != 0
                        && callee.retains_mask == 0
                        && callee.frees_mask == 0
                        && callee.may_free_mask == 0;
                    let spatial_no_deref = callee.reads_mask == 0 && callee.writes_mask == 0;
                    let spatial_const_ok = callee.bound_const[0] > 0
                        && (site.buf_len == 0 || callee.bound_const[0] <= site.buf_len);
                    let spatial_counted_ok = callee.counted_by_mask != 0
                        && (site.buf_len == 0 || site.len_val <= site.buf_len);
                    let spatial_zt_ok = callee.zero_term_mask != 0;
                    let spatial_ok =
                        spatial_no_deref || spatial_const_ok || spatial_counted_ok || spatial_zt_ok;
                    resolved = match site.kind {
                        KIND_TEMPORAL => temporal_ok,
                        KIND_SPATIAL => spatial_ok,
                        KIND_BOTH => temporal_ok && spatial_ok,
                        _ => false,
                    };
                } else if wt.foreign_so_count > 0 {
                    site.is_foreign_so = 1;
                }
            }
            if wt.is_cheri_hw {
                site.enforced_by_cheri = 1;
            }
            if resolved {
                site.resolved = 1;
                wt.resolved_count += 1;
            } else {
                wt.unresolved_count += 1;
                if site.callee != NONE
                    && let Some(mut callee) = wt.sym_get(system, site.callee)
                {
                    callee.blame_count = callee.blame_count.saturating_add(1);
                    wt.sym_set(system, site.callee, &callee);
                }
            }
            site.encode(&mut rec);
            let _ = wt.sites.set(system, si, &rec);
        }
        si += 1;
    }

    // 2. Check cross-TU temporal (UAF / double-free) and spatial (proven OOB) violations over contiguous per-caller events.
    let ev_count = wt.events.length();
    let mut ei = 0u64;
    let mut cur_caller = NONE;
    let mut freed_by = [NONE; MAX_LOCALS];
    let mut alloc_by = [NONE; MAX_LOCALS];
    let mut reported_uaf = [false; MAX_LOCALS];
    let mut ubuf = [0u8; PATH];
    let mut n1 = [0u8; NAME_MAX];
    let mut n2 = [0u8; NAME_MAX];
    let mut n3 = [0u8; NAME_MAX];
    let mut n4 = [0u8; NAME_MAX];

    while ei < ev_count {
        let mut rec = [0u8; EVENT_REC];
        if wt.events.get(system, ei, &mut rec).is_err() {
            ei += 1;
            continue;
        }
        let ev = LifecycleEvent::decode(&rec);
        if ev.caller != cur_caller {
            cur_caller = ev.caller;
            freed_by = [NONE; MAX_LOCALS];
            alloc_by = [NONE; MAX_LOCALS];
            reported_uaf = [false; MAX_LOCALS];
        }
        let lid = ev.local_id as usize;
        if lid >= MAX_LOCALS {
            ei += 1;
            continue;
        }
        if ev.alloc_callee != NONE && alloc_by[lid] == NONE {
            alloc_by[lid] = ev.alloc_callee;
        }

        if ev.kind == EV_REASSIGN {
            freed_by[lid] = NONE;
            reported_uaf[lid] = false;
            if ev.alloc_callee != NONE {
                alloc_by[lid] = ev.alloc_callee;
            }
            ei += 1;
            continue;
        }

        if ev.kind == EV_CALL_ARG && ev.callee != NONE {
            if let Some(callee) = wt.sym_get(system, ev.callee) {
                let in_branch = (ev.arg_idx & 0x80) != 0;
                let a = (ev.arg_idx & 0x7f) as usize;
                let abit = if a < 8 { 1u8 << a } else { 0 };
                // Cross-TU spatial check: proven OOB when caller's buffer is smaller than callee's access.
                let mut oob = false;
                if ev.buf_len > 0
                    && a < 4
                    && (callee.bound_const[a] > ev.buf_len
                        || ((callee.counted_by_mask & abit) != 0 && ev.len_arg_val > ev.buf_len))
                {
                    oob = true;
                }
                if oob {
                    wt.x002_count += 1;
                    let un = wt.unit_path(system, ev.unit, &mut ubuf);
                    let cn = wt.sym_name(system, ev.caller, &mut n1);
                    let fn_n = wt.sym_name(system, ev.callee, &mut n2);
                    let mut msg = [0u8; 256];
                    let mut pos = 0usize;
                    push_buf(&mut msg, &mut pos, b"cross-TU out-of-bounds in `");
                    push_buf(&mut msg, &mut pos, &n1[..cn]);
                    push_buf(&mut msg, &mut pos, b"` calling `");
                    push_buf(&mut msg, &mut pos, &n2[..fn_n]);
                    push_buf(&mut msg, &mut pos, b"`");
                    emit_diag(
                        system,
                        codes,
                        reporter,
                        crate::gate::SPATIAL_VIOLATION_CODE,
                        &ubuf[..un],
                        &msg[..pos],
                    );
                    if let Some(w) = facts_writer {
                        let _ = write_violation_fact(
                            system,
                            w,
                            ev.unit as u64,
                            ev.offset,
                            &n1[..cn],
                            b"spatial",
                            b"out-of-bounds",
                        );
                    }
                }

                // Cross-TU temporal check: UAF or double-free
                if freed_by[lid] != NONE && !reported_uaf[lid] {
                    let is_free = ((callee.frees_mask | callee.may_free_mask) & abit) != 0;
                    let is_use = (callee.reads_mask & abit) != 0
                        || (callee.writes_mask & abit) != 0
                        || (a < 4 && callee.bound_const[a] > 0);
                    if is_free || is_use {
                        reported_uaf[lid] = true;
                        wt.x001_count += 1;
                        let un = wt.unit_path(system, ev.unit, &mut ubuf);
                        let cn = wt.sym_name(system, ev.caller, &mut n1);
                        let fr_n = wt.sym_name(system, freed_by[lid], &mut n2);
                        let use_n = wt.sym_name(system, ev.callee, &mut n3);
                        let mut msg = [0u8; 256];
                        let mut pos = 0usize;
                        if is_free {
                            push_buf(&mut msg, &mut pos, b"cross-TU double-free in `");
                        } else {
                            push_buf(&mut msg, &mut pos, b"cross-TU use-after-free in `");
                        }
                        push_buf(&mut msg, &mut pos, &n1[..cn]);
                        push_buf(&mut msg, &mut pos, b"`: ");
                        if alloc_by[lid] != NONE {
                            let an = wt.sym_name(system, alloc_by[lid], &mut n4);
                            push_buf(&mut msg, &mut pos, b"allocated by `");
                            push_buf(&mut msg, &mut pos, &n4[..an]);
                            push_buf(&mut msg, &mut pos, b"`, ");
                        }
                        push_buf(&mut msg, &mut pos, b"freed by `");
                        push_buf(&mut msg, &mut pos, &n2[..fr_n]);
                        push_buf(
                            &mut msg,
                            &mut pos,
                            if is_free {
                                b"`, freed again by `"
                            } else {
                                b"`, used by `"
                            },
                        );
                        push_buf(&mut msg, &mut pos, &n3[..use_n]);
                        push_buf(&mut msg, &mut pos, b"`");
                        emit_diag(
                system,
                codes,
                reporter,
                crate::gate::TEMPORAL_VIOLATION_CODE,
                &ubuf[..un],
                &msg[..pos],
            );
                        if let Some(w) = facts_writer {
                            let _ = write_violation_fact(
                                system,
                                w,
                                ev.unit as u64,
                                ev.offset,
                                &n1[..cn],
                                b"temporal",
                                if is_free {
                                    b"freed-twice"
                                } else {
                                    b"used-after-free"
                                },
                            );
                        }
                    }
                }
                if (callee.frees_mask & abit) != 0 && !in_branch {
                    freed_by[lid] = ev.callee;
                }
            }
        } else if ev.kind == EV_DIRECT_DEREF && freed_by[lid] != NONE && !reported_uaf[lid] {
            reported_uaf[lid] = true;
            wt.x001_count += 1;
            let un = wt.unit_path(system, ev.unit, &mut ubuf);
            let cn = wt.sym_name(system, ev.caller, &mut n1);
            let fr_n = wt.sym_name(system, freed_by[lid], &mut n2);
            let mut msg = [0u8; 256];
            let mut pos = 0usize;
            push_buf(&mut msg, &mut pos, b"cross-TU use-after-free in `");
            push_buf(&mut msg, &mut pos, &n1[..cn]);
            push_buf(&mut msg, &mut pos, b"`: ");
            if alloc_by[lid] != NONE {
                let an = wt.sym_name(system, alloc_by[lid], &mut n4);
                push_buf(&mut msg, &mut pos, b"allocated by `");
                push_buf(&mut msg, &mut pos, &n4[..an]);
                push_buf(&mut msg, &mut pos, b"`, ");
            }
            push_buf(&mut msg, &mut pos, b"freed by `");
            push_buf(&mut msg, &mut pos, &n2[..fr_n]);
            push_buf(&mut msg, &mut pos, b"`, dereferenced after free");
            emit_diag(
                system,
                codes,
                reporter,
                crate::gate::TEMPORAL_VIOLATION_CODE,
                &ubuf[..un],
                &msg[..pos],
            );
            if let Some(w) = facts_writer {
                let _ = write_violation_fact(
                    system,
                    w,
                    ev.unit as u64,
                    ev.offset,
                    &n1[..cn],
                    b"temporal",
                    b"used-after-free",
                );
            }
        }
        ei += 1;
    }
}

fn pass2_fixed_point(system: &mut System, wt: &mut WholeTree) {
    let mut iter = 0u32;
    while iter < MAX_ITERS && !wt.cap_exceeded {
        let mut changed = false;
        // 1. Propagate ALLOCATES along return edges
        let rcount = wt.ret_edges.length();
        let mut ri = 0u64;
        while ri < rcount && wt.tick() {
            let mut rec = [0u8; RET_REC];
            if wt.ret_edges.get(system, ri, &mut rec).is_ok() {
                let caller_id = Field::get32(&rec, 0);
                let callee_id = Field::get32(&rec, 4);
                if let (Some(mut caller), Some(callee)) =
                    (wt.sym_get(system, caller_id), wt.sym_get(system, callee_id))
                    && (callee.flags & SYM_ALLOCATES) != 0
                    && (caller.flags & SYM_ALLOCATES) == 0
                {
                    caller.flags |= SYM_ALLOCATES;
                    wt.sym_set(system, caller_id, &caller);
                    changed = true;
                }
            }
            ri += 1;
        }

        // 2. Propagate frees/retains/reads/writes/bounds along call edges
        let ecount = wt.edges.length();
        let mut ei = 0u64;
        while ei < ecount && wt.tick() {
            let mut rec = [0u8; EDGE_REC];
            if wt.edges.get(system, ei, &mut rec).is_ok() {
                let edge = CallEdge::decode(&rec);
                if let (Some(mut caller), Some(callee)) =
                    (wt.sym_get(system, edge.caller), wt.sym_get(system, edge.callee))
                {
                    let mut c_changed = false;
                    let callee_known = (callee.flags & (SYM_DEFINED | SYM_HAS_CONTRACT)) != 0;
                    let mut a = 0usize;
                    while a < 4 {
                        let p = ((edge.arg_param_map >> (a * 4)) & 0xf) as usize;
                        if p < 8 {
                            let pbit = 1u8 << p;
                            let abit = 1u8 << a;
                            if !callee_known {
                                if (caller.flags & SYM_PURE_BORROW) != 0 {
                                    caller.flags &= !SYM_PURE_BORROW;
                                    caller.flags |= SYM_UNKNOWN_CALL_ON_PARAM;
                                    c_changed = true;
                                }
                            } else {
                                let edge_cond = (edge.arg_flags & EDGE_IN_BRANCH) != 0;
                                if ((callee.frees_mask | callee.may_free_mask) & abit) != 0
                                    && (caller.may_free_mask & pbit) == 0
                                {
                                    caller.may_free_mask |= pbit;
                                    caller.flags &= !SYM_PURE_BORROW;
                                    c_changed = true;
                                }
                                if !edge_cond
                                    && (callee.frees_mask & abit) != 0
                                    && (caller.frees_mask & pbit) == 0
                                {
                                    caller.frees_mask |= pbit;
                                    caller.flags &= !SYM_PURE_BORROW;
                                    c_changed = true;
                                }
                                if (callee.retains_mask & abit) != 0
                                    && (caller.retains_mask & pbit) == 0
                                {
                                    caller.retains_mask |= pbit;
                                    caller.flags &= !SYM_PURE_BORROW;
                                    c_changed = true;
                                }
                                if (callee.reads_mask & abit) != 0 && (caller.reads_mask & pbit) == 0
                                {
                                    caller.reads_mask |= pbit;
                                    c_changed = true;
                                }
                                if (callee.writes_mask & abit) != 0
                                    && (caller.writes_mask & pbit) == 0
                                {
                                    caller.writes_mask |= pbit;
                                    c_changed = true;
                                }
                                if p < 4 && callee.bound_const[a] > caller.bound_const[p] {
                                    caller.bound_const[p] = callee.bound_const[a];
                                    c_changed = true;
                                }
                            }
                        }
                        a += 1;
                    }
                    if c_changed {
                        wt.sym_set(system, edge.caller, &caller);
                        changed = true;
                    }
                }
            }
            ei += 1;
        }
        if !changed {
            break;
        }
        iter += 1;
    }
}

fn pass3_reachability(
    system: &mut System,
    wt: &mut WholeTree,
    cfg: &ManifestConfig,
    temp_dir: &[u8],
) {
    let mut wl = match Worklist::new(system, temp_dir, PAGES) {
        Ok(w) => w,
        Err(_) => return,
    };
    let sym_count = wt.sym_entries.length() as u32;

    // 1. Seed Attack-Surface (Tier 2) roots
    let mut has_explicit_roots = false;
    if cfg.roots_length > 0 {
        let mut i = 0usize;
        let mut root_cnt = 0usize;
        while i < cfg.roots_length && root_cnt < MAX_ROOT_ARGS {
            while i < cfg.roots_length && (cfg.roots[i] == b',' || cfg.roots[i] == b' ') {
                i += 1;
            }
            let start = i;
            while i < cfg.roots_length && cfg.roots[i] != b',' && cfg.roots[i] != b' ' {
                i += 1;
            }
            if i > start {
                has_explicit_roots = true;
                root_cnt += 1;
                if let Some(id) = wt.find_sym(system, &cfg.roots[start..i]) {
                    let _ = wl.push_if_new(system, id);
                }
            }
        }
    }

    if !has_explicit_roots {
        // Check for CHERIoT compartment exports first
        let mut export_roots = 0u32;
        let mut id = 0u32;
        while id < sym_count {
            if let Some(s) = wt.sym_get(system, id)
                && (s.flags & SYM_EXPORTED) != 0
                && (s.flags & SYM_DEFINED) != 0
            {
                let _ = wl.push_if_new(system, id);
                export_roots += 1;
            }
            id += 1;
        }
        if export_roots == 0 {
            // Fall back to manifest :entry, main, and kernel syscall/packet handlers
            if wt.entry_len > 0 {
                let mut ebuf = [0u8; NAME_MAX];
                ebuf[..wt.entry_len].copy_from_slice(&wt.entry[..wt.entry_len]);
                if let Some(id) = wt.find_sym(system, &ebuf[..wt.entry_len]) {
                    let _ = wl.push_if_new(system, id);
                }
            }
            if let Some(id) = wt.find_sym(system, b"main") {
                let _ = wl.push_if_new(system, id);
            }
            let mut nbuf = [0u8; NAME_MAX];
            id = 0;
            while id < sym_count {
                if let Some(s) = wt.sym_get(system, id)
                    && (s.flags & SYM_DEFINED) != 0
                    && (s.flags & SYM_IS_INIT) == 0
                {
                    let nn = wt.sym_name(system, id, &mut nbuf);
                    let nm = &nbuf[..nn];
                    if starts_with(nm, b"__do_sys_")
                        || starts_with(nm, b"__se_sys_")
                        || starts_with(nm, b"sys_")
                        || starts_with(nm, b"handle_")
                        || starts_with(nm, b"net_")
                        || starts_with(nm, b"tcp_")
                        || starts_with(nm, b"udp_")
                        || starts_with(nm, b"ip_")
                    {
                        let _ = wl.push_if_new(system, id);
                    }
                }
                id += 1;
            }
        }
    }
    bfs_mark_tier(system, wt, &mut wl, TIER_ATTACK_SURFACE);

    // 2. Seed Init-Only (Tier 1) roots
    let _ = wl.clear(system);
    if wt.entry_len > 0 {
        let mut ebuf = [0u8; NAME_MAX];
        ebuf[..wt.entry_len].copy_from_slice(&wt.entry[..wt.entry_len]);
        if let Some(id) = wt.find_sym(system, &ebuf[..wt.entry_len])
            && let Some(s) = wt.sym_get(system, id)
            && s.tier < TIER_INIT_ONLY
        {
            let _ = wl.push_if_new(system, id);
        }
    }
    let mut id = 0u32;
    while id < sym_count {
        if let Some(s) = wt.sym_get(system, id)
            && (s.flags & SYM_IS_INIT) != 0
            && s.tier < TIER_INIT_ONLY
        {
            let _ = wl.push_if_new(system, id);
        }
        id += 1;
    }
    bfs_mark_tier(system, wt, &mut wl, TIER_INIT_ONLY);
    wl.finish(system);

    // 3. Propagate caller tiers onto blamed callees
    let scount = wt.sites.length();
    let mut si = 0u64;
    while si < scount {
        let mut rec = [0u8; SITE_REC];
        if wt.sites.get(system, si, &mut rec).is_ok() {
            let site = UnsafeSite::decode(&rec);
            if site.resolved == 0
                && site.callee != NONE
                && let (Some(caller), Some(mut callee)) =
                    (wt.sym_get(system, site.caller), wt.sym_get(system, site.callee))
                && caller.tier > callee.blame_max_tier
            {
                callee.blame_max_tier = caller.tier;
                wt.sym_set(system, site.callee, &callee);
            }
        }
        si += 1;
    }
}

fn peel_direct_local_ref(
    system: &mut System,
    nodes: &mut Nodes,
    fctx: &FnContext,
    expr_id: u32,
    depth: u32,
) -> Option<usize> {
    if expr_id == NO_NODE || depth > 12 {
        return None;
    }
    let n = match nodes.get(system, expr_id) {
        Ok(n) => n,
        Err(_) => return None,
    };
    if n.kind == Kind::Symbol {
        let mut buf = [0u8; 64];
        let k = node_text(system, nodes, expr_id, &mut buf);
        return fctx.find_local(&buf[..k]);
    }
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let mut hbuf = [0u8; 32];
        let hn = node_text(system, nodes, n.first, &mut hbuf);
        let h = &hbuf[..hn];
        if h == b"cast" || h == b"the" {
            if let Ok(Some(arg)) = nodes.child(system, expr_id, 2) {
                return peel_direct_local_ref(system, nodes, fctx, arg, depth + 1);
            }
        } else if h == b"addr-of" {
            // Only peel `(addr-of (index arr 0))` (C array-to-pointer decay), NOT `(addr-of (field ...))`
            if let Ok(Some(inner)) = nodes.child(system, expr_id, 1)
                && let Ok(in_node) = nodes.get(system, inner)
                && in_node.kind == Kind::List
                && in_node.bracket == Bracket::Round
                && in_node.first != NO_NODE
            {
                let mut ih = [0u8; 32];
                let ihn = node_text(system, nodes, in_node.first, &mut ih);
                if &ih[..ihn] == b"index"
                    && let Ok(Some(arr)) = nodes.child(system, inner, 1)
                {
                    return peel_direct_local_ref(system, nodes, fctx, arr, depth + 1);
                }
            }
        }
    }
    None
}

fn peel_local_ref(
    system: &mut System,
    nodes: &mut Nodes,
    fctx: &FnContext,
    expr_id: u32,
    depth: u32,
) -> Option<usize> {
    if expr_id == NO_NODE || depth > 12 {
        return None;
    }
    let n = match nodes.get(system, expr_id) {
        Ok(n) => n,
        Err(_) => return None,
    };
    if n.kind == Kind::Symbol {
        let mut buf = [0u8; 64];
        let k = node_text(system, nodes, expr_id, &mut buf);
        return fctx.find_local(&buf[..k]);
    }
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let mut hbuf = [0u8; 32];
        let hn = node_text(system, nodes, n.first, &mut hbuf);
        let h = &hbuf[..hn];
        if (h == b"cast" || h == b"the")
            && let Ok(Some(arg)) = nodes.child(system, expr_id, 2)
        {
            return peel_local_ref(system, nodes, fctx, arg, depth + 1);
        } else if (h == b"addr-of" || h == b"index" || h == b"deref" || h == b"field")
            && let Ok(Some(arg)) = nodes.child(system, expr_id, 1)
        {
            return peel_local_ref(system, nodes, fctx, arg, depth + 1);
        }
    }
    None
}

fn push_buf(dst: &mut [u8], pos: &mut usize, src: &[u8]) {
    let mut i = 0;
    while i < src.len() && *pos < dst.len() {
        dst[*pos] = src[i];
        *pos += 1;
        i += 1;
    }
}

fn put16(b: &mut [u8], at: usize, val: u16) {
    Field::set(b, at, 2, val as u64);
}

fn resolve_path(base_dir: &[u8], raw: &[u8], out: &mut [u8; PATH]) -> usize {
    if raw.is_empty() || raw.len() > PATH {
        return 0;
    }
    if raw[0] == b'/' || base_dir.is_empty() || base_dir == b"." {
        out[..raw.len()].copy_from_slice(raw);
        return raw.len();
    }
    join(base_dir, raw, out).unwrap_or(0)
}

pub fn run_manifest(
    system: &mut System,
    options: &Options,
    cfg: &ManifestConfig,
    codes: &Codes,
    reporter: &mut Reporter,
) -> i32 {
    let dir_slice = options.directory.get();
    let manifest_path = cfg.manifest_slice();

    let mut wt = match WholeTree::new(system, dir_slice) {
        Some(w) => w,
        None => {
            reporter.bare(system, codes, b"C006", b"whole-tree tables failed");
            return 1;
        }
    };
    let enf = options.effective_enforcement();
    if enf.spatial == EnforcedBy::HardwareY
        || enf.spatial == EnforcedBy::HardwareCheriot
        || enf.temporal == EnforcedBy::HardwareY
        || enf.temporal == EnforcedBy::HardwareCheriot
    {
        wt.is_cheri_hw = true;
    }
    wt.seed_builtins(system);

    if !load_manifest(
        system,
        &mut wt,
        manifest_path,
        dir_slice,
        cfg.follow_shared_libs,
        0,
    ) {
        wt.finish(system);
        reporter.bare(system, codes, b"C006", manifest_path);
        return 1;
    }

    // Determine facts output path
    let mut facts_buf = [0u8; PATH];
    let facts_len = if !options.facts.is_empty() {
        let s = options.facts.get();
        facts_buf[..s.len()].copy_from_slice(s);
        s.len()
    } else if !cfg.no_facts {
        default_facts_path(manifest_path, &mut facts_buf)
    } else {
        0
    };

    let mut facts_file: Option<File> = None;
    let mut facts_writer: Option<Writer> = None;
    if facts_len > 0 {
        match system.open(&facts_buf[..facts_len], Access::Write) {
            Ok(f) => {
                facts_file = Some(f);
                match Output::new(system, f, 4) {
                    Ok(o) => match Writer::new(system, dir_slice, o) {
                        Ok(w) => facts_writer = Some(w),
                        Err(_) => {
                            system.close(f);
                            wt.finish(system);
                            reporter.bare(system, codes, b"C006", &facts_buf[..facts_len]);
                            return 1;
                        }
                    },
                    Err(_) => {
                        system.close(f);
                        wt.finish(system);
                        reporter.bare(system, codes, b"C006", &facts_buf[..facts_len]);
                        return 1;
                    }
                }
            }
            Err(_) => {
                wt.finish(system);
                reporter.bare(system, codes, b"C006", &facts_buf[..facts_len]);
                return 1;
            }
        }
    }

    let mut report = Report::new();
    pass1_scan_units(system, &mut wt, dir_slice, options, &mut report);
    pass2_fixed_point(system, &mut wt);
    pass2_evaluate_sites_and_bugs(system, &mut wt, codes, reporter, &mut facts_writer);
    pass3_reachability(system, &mut wt, cfg, dir_slice);

    if options.report.is_active() {
        collect_whole_tree_report(system, &mut wt, &mut report);
    }

    if let Some(w) = &mut facts_writer {
        write_whole_tree_facts(system, &mut wt, w, manifest_path);
        if options.report.is_active() {
            report.write_facts(system, w, 0);
        }
        let _ = w.finish(system);
    }
    if let Some(f) = facts_file {
        system.close(f);
    }

    if !options.quiet {
        if options.report.is_active() {
            if options.format != Format::Lisp {
                let colored = options.color.enabled(system, File::OUTPUT);
                write_summary(
                    system,
                    &mut wt,
                    manifest_path,
                    &facts_buf[..facts_len],
                    colored,
                );
            }
            report.render(
                system,
                File::OUTPUT,
                options.report,
                options.format,
                options.color,
            );
        } else {
            let colored = options.color.enabled(system, File::OUTPUT);
            write_summary(
                system,
                &mut wt,
                manifest_path,
                &facts_buf[..facts_len],
                colored,
            );
        }
    }

    let failed = wt.x001_count > 0
        || wt.x002_count > 0
        || (cfg.strict_cross_tu && wt.unresolved_count > 0);
    wt.finish(system);
    if failed { 1 } else { 0 }
}

fn scan_defn(
    system: &mut System,
    wt: &mut WholeTree,
    nodes: &mut Nodes,
    unit_idx: u32,
    form_offset: u64,
    form_node: u64,
    in_cheriot_compartment: bool,
) {
    let name_id = match nodes.child(system, 0, 1) {
        Ok(Some(id)) => id,
        _ => return,
    };
    let mut nbuf = [0u8; NAME_MAX];
    let nn = node_text(system, nodes, name_id, &mut nbuf);
    if nn == 0 {
        return;
    }
    let sym_id = match wt.intern_sym(system, &nbuf[..nn]) {
        Some(id) => id,
        None => return,
    };
    let mut at = match nodes.get(system, name_id) {
        Ok(n) => n.next,
        Err(_) => return,
    };
    let mut attr_id = NO_NODE;
    if at != NO_NODE
        && let Ok(an) = nodes.get(system, at)
        && an.kind == Kind::List
        && an.bracket == Bracket::Curly
    {
        attr_id = at;
        at = an.next;
    }
    if at == NO_NODE {
        return;
    }
    let params_id = at;
    let params_node = match nodes.get(system, params_id) {
        Ok(n) if n.kind == Kind::List && n.bracket == Bracket::Square => n,
        _ => return,
    };
    let ret_type_id = params_node.next;
    let body_start = if ret_type_id != NO_NODE {
        match nodes.get(system, ret_type_id) {
            Ok(n) => n.next,
            Err(_) => NO_NODE,
        }
    } else {
        NO_NODE
    };

    let mut fctx = FnContext::new(unit_idx, sym_id, form_node);
    let mut param_count = 0u8;
    let mut ptr_mask = 0u8;
    let mut p = params_node.first;
    while p != NO_NODE && (param_count as usize) < 8 {
        let mut pbuf = [0u8; 64];
        let pn = node_text(system, nodes, p, &mut pbuf);
        let t = match nodes.get(system, p) {
            Ok(n) => n.next,
            Err(_) => NO_NODE,
        };
        if t == NO_NODE {
            break;
        }
        let (is_ptr, arr_len) = is_pointer_type(system, nodes, t);
        if is_ptr {
            ptr_mask |= 1 << param_count;
        }
        fctx.add_local(&pbuf[..pn], param_count, is_ptr, arr_len);
        let mut after = match nodes.get(system, t) {
            Ok(n) => n.next,
            Err(_) => NO_NODE,
        };
        if after != NO_NODE
            && let Ok(an) = nodes.get(system, after)
            && an.kind == Kind::List
            && an.bracket == Bracket::Curly
        {
            let cb = map_lookup(system, nodes, after, b":counted-by");
            if cb != NO_NODE
                && let Some(c) = const_u16(system, nodes, cb, 0)
                && (param_count as usize) < 4
            {
                fctx.bound_const[param_count as usize] = c;
            }
            after = an.next;
        }
        param_count += 1;
        p = after;
    }

    let mut cur = body_start;
    while cur != NO_NODE {
        walk_expr(system, wt, nodes, &mut fctx, cur, 0, false);
        cur = match nodes.get(system, cur) {
            Ok(n) => n.next,
            Err(_) => NO_NODE,
        };
    }

    let mut s = match wt.sym_get(system, sym_id) {
        Some(s) => s,
        None => return,
    };
    if (s.flags & SYM_DEFINED) == 0 {
        wt.defined_fns += 1;
    }
    s.flags |= SYM_DEFINED;
    s.def_unit = unit_idx;
    s.def_offset = form_offset;
    s.def_node = form_node;
    s.param_count = param_count;
    s.ptr_mask |= ptr_mask;
    s.retains_mask |= fctx.retains_mask;
    s.frees_mask |= fctx.frees_mask;
    s.reads_mask |= fctx.reads_mask;
    s.writes_mask |= fctx.writes_mask;
    s.counted_by_mask |= fctx.counted_by_mask;
    s.zero_term_mask |= fctx.zero_term_mask;
    if fctx.null_safe {
        s.flags |= SYM_NULL_SAFE;
    }
    if fctx.allocates {
        s.flags |= SYM_ALLOCATES;
    }
    let mut k = 0;
    while k < 4 {
        if fctx.bound_const[k] > s.bound_const[k] {
            s.bound_const[k] = fctx.bound_const[k];
        }
        if fctx.counted_by_param[k] != 0xff {
            s.counted_by_param[k] = fctx.counted_by_param[k];
        }
        k += 1;
    }
    if s.retains_mask == 0
        && s.frees_mask == 0
        && s.may_free_mask == 0
        && !fctx.unknown_call_on_param
    {
        s.flags |= SYM_PURE_BORROW;
    }
    let norm = normalize_sym(&nbuf[..nn]);
    if is_init_name(norm) {
        s.flags |= SYM_IS_INIT;
    }
    if attr_id != NO_NODE {
        let sec_id = map_lookup(system, nodes, attr_id, b":section");
        if sec_id != NO_NODE {
            let mut sb = [0u8; 64];
            let sn = node_text(system, nodes, sec_id, &mut sb);
            if contains_bytes(&sb[..sn], b".init") {
                s.flags |= SYM_IS_INIT;
            }
        }
        let exp_id = map_lookup(system, nodes, attr_id, b":export");
        let cexp_id = map_lookup(system, nodes, attr_id, b":compartment-export");
        let priv_id = map_lookup(system, nodes, attr_id, b":private");
        let is_priv = if priv_id != NO_NODE {
            let mut pb = [0u8; 16];
            let pn = node_text(system, nodes, priv_id, &mut pb);
            &pb[..pn] == b"true"
        } else {
            false
        };
        if exp_id != NO_NODE
            || cexp_id != NO_NODE
            || (in_cheriot_compartment
                && !is_priv
                && !starts_with(norm, b"std.")
                && !starts_with(norm, b"_ZNSt")
                && !starts_with(norm, b"_ZNKSt"))
        {
            s.flags |= SYM_EXPORTED;
        }
    }
    wt.sym_set(system, sym_id, &s);
}

fn starts_with(haystack: &[u8], prefix: &[u8]) -> bool {
    haystack.len() >= prefix.len() && &haystack[..prefix.len()] == prefix
}

fn tier_sym(tier: u8) -> &'static [u8] {
    match tier {
        TIER_ATTACK_SURFACE => b"attack-surface",
        TIER_INIT_ONLY => b"init-only",
        _ => b"unreachable",
    }
}

fn walk_expr(
    system: &mut System,
    wt: &mut WholeTree,
    nodes: &mut Nodes,
    fctx: &mut FnContext,
    expr_id: u32,
    depth: u32,
    is_write_target: bool,
) {
    if expr_id == NO_NODE || depth > MAX_WALK_DEPTH || fctx.visits >= MAX_FORM_NODES {
        return;
    }
    if !wt.tick() {
        return;
    }
    fctx.visits += 1;
    let n = match nodes.get(system, expr_id) {
        Ok(n) => n,
        Err(_) => return,
    };
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
        return;
    }
    let mut hbuf = [0u8; NAME_MAX];
    let hn = node_text(system, nodes, n.first, &mut hbuf);
    let h = &hbuf[..hn];

    if h == b"loc" || h == b"asm" {
        return;
    }

    if h == b"let" {
        let saved_locals = fctx.local_count;
        if let Ok(Some(bindings_id)) = nodes.child(system, expr_id, 1)
            && let Ok(bvec) = nodes.get(system, bindings_id)
            && bvec.kind == Kind::List
            && bvec.bracket == Bracket::Square
        {
            let mut bcur = bvec.first;
            while bcur != NO_NODE {
                let mut vname = [0u8; 64];
                let vn = node_text(system, nodes, bcur, &mut vname);
                let val_id = match nodes.get(system, bcur) {
                    Ok(x) => x.next,
                    Err(_) => NO_NODE,
                };
                if val_id == NO_NODE {
                    break;
                }
                walk_expr(system, wt, nodes, fctx, val_id, depth + 1, false);
                let mut arr_len = 0u16;
                let mut is_ptr = false;
                let mut alloc_callee = NONE;
                let mut alias_param = 0xffu8;
                // Inspect `(the T init)` or `(cast T init)` or call
                if let Ok(vn_node) = nodes.get(system, val_id)
                    && vn_node.kind == Kind::List
                    && vn_node.bracket == Bracket::Round
                    && vn_node.first != NO_NODE
                {
                    let mut vh = [0u8; 32];
                    let vhn = node_text(system, nodes, vn_node.first, &mut vh);
                    if (&vh[..vhn] == b"the" || &vh[..vhn] == b"cast")
                        && let Ok(Some(ty_id)) = nodes.child(system, val_id, 1)
                    {
                        let (p, al) = is_pointer_type(system, nodes, ty_id);
                        is_ptr = p;
                        arr_len = al;
                    }
                    let mut cname = [0u8; NAME_MAX];
                    let cn = extract_call_head(system, nodes, val_id, &mut cname, 0);
                    if cn > 0
                        && let Some(cid) = wt.intern_sym(system, &cname[..cn])
                    {
                        alloc_callee = cid;
                        is_ptr = true;
                    }
                }
                if let Some(src_loc) = peel_local_ref(system, nodes, fctx, val_id, 0) {
                    if arr_len == 0 {
                        arr_len = fctx.locals[src_loc].arr_len;
                    }
                    if alloc_callee == NONE {
                        alloc_callee = fctx.locals[src_loc].alloc_callee;
                    }
                    alias_param = fctx.locals[src_loc].param_idx;
                    is_ptr = is_ptr || fctx.locals[src_loc].is_ptr;
                }
                let li = fctx.add_local(&vname[..vn], alias_param, is_ptr, arr_len);
                if alloc_callee != NONE {
                    fctx.locals[li].alloc_callee = alloc_callee;
                }
                bcur = match nodes.get(system, val_id) {
                    Ok(x) => x.next,
                    Err(_) => NO_NODE,
                };
            }
        }
        let mut body = match nodes.child(system, expr_id, 2) {
            Ok(Some(id)) => id,
            _ => NO_NODE,
        };
        while body != NO_NODE {
            walk_expr(system, wt, nodes, fctx, body, depth + 1, false);
            body = match nodes.get(system, body) {
                Ok(x) => x.next,
                Err(_) => NO_NODE,
            };
        }
        fctx.local_count = saved_locals;
        return;
    }

    if h == b"while" || h == b"if" || h == b"when" || h == b"cond" || h == b"switch" {
        let saved_bounds = fctx.bound_count;
        if let Ok(Some(cond_id)) = nodes.child(system, expr_id, 1) {
            check_condition_bounds(system, nodes, fctx, cond_id);
            walk_expr(system, wt, nodes, fctx, cond_id, depth + 1, false);
        }
        fctx.branch_depth = fctx.branch_depth.saturating_add(1);
        let mut child_id = match nodes.child(system, expr_id, 2) {
            Ok(Some(id)) => id,
            _ => NO_NODE,
        };
        while child_id != NO_NODE {
            walk_expr(system, wt, nodes, fctx, child_id, depth + 1, false);
            child_id = match nodes.get(system, child_id) {
                Ok(x) => x.next,
                Err(_) => NO_NODE,
            };
        }
        fctx.branch_depth = fctx.branch_depth.saturating_sub(1);
        fctx.bound_count = saved_bounds;
        return;
    }

    if h == b"unsafe" {
        let attr_id = match nodes.child(system, expr_id, 1) {
            Ok(Some(id)) => id,
            _ => NO_NODE,
        };
        let mut site_kind = KIND_SPATIAL;
        let mut safety_callee = NONE;
        if attr_id != NO_NODE {
            let ign_id = map_lookup(system, nodes, attr_id, b":ignore");
            if ign_id != NO_NODE {
                let mut has_s = false;
                let mut has_t = false;
                let mut has_r = false;
                if let Ok(in_node) = nodes.get(system, ign_id) {
                    if in_node.kind == Kind::List {
                        let mut cur = in_node.first;
                        while cur != NO_NODE {
                            let mut kb = [0u8; 32];
                            let kn = node_text(system, nodes, cur, &mut kb);
                            if &kb[..kn] == b":spatial" {
                                has_s = true;
                            } else if &kb[..kn] == b":temporal" {
                                has_t = true;
                            } else if &kb[..kn] == b":raii" {
                                has_r = true;
                            }
                            cur = match nodes.get(system, cur) {
                                Ok(x) => x.next,
                                Err(_) => NO_NODE,
                            };
                        }
                    } else {
                        let mut kb = [0u8; 32];
                        let kn = node_text(system, nodes, ign_id, &mut kb);
                        if &kb[..kn] == b":spatial" {
                            has_s = true;
                        } else if &kb[..kn] == b":temporal" {
                            has_t = true;
                        } else if &kb[..kn] == b":raii" {
                            has_r = true;
                        }
                    }
                }
                site_kind = if has_s && has_t {
                    KIND_BOTH
                } else if has_t {
                    KIND_TEMPORAL
                } else if has_r {
                    KIND_RAII
                } else {
                    KIND_SPATIAL
                };
            }
            let saf_id = map_lookup(system, nodes, attr_id, b":safety");
            if saf_id != NO_NODE {
                let mut sbuf = [0u8; 256];
                let sn = node_text(system, nodes, saf_id, &mut sbuf);
                let mut cbuf = [0u8; NAME_MAX];
                let cn = parse_safety_callee(&sbuf[..sn], &mut cbuf);
                if cn > 0 && !is_lisp_special(normalize_sym(&cbuf[..cn])) {
                    safety_callee = wt.intern_sym(system, &cbuf[..cn]).unwrap_or(NONE);
                }
            }
        }
        let prev_callee = fctx.active_unsafe_callee;
        let prev_buf = fctx.active_unsafe_buf_len;
        let prev_len = fctx.active_unsafe_len_val;
        let prev_matched = fctx.active_unsafe_matched;
        fctx.in_unsafe_depth += 1;
        fctx.active_unsafe_callee = safety_callee;
        fctx.active_unsafe_buf_len = 0;
        fctx.active_unsafe_len_val = 0;
        fctx.active_unsafe_matched = false;

        let mut body = match nodes.child(system, expr_id, 2) {
            Ok(Some(id)) => id,
            _ => NO_NODE,
        };
        while body != NO_NODE {
            walk_expr(system, wt, nodes, fctx, body, depth + 1, false);
            body = match nodes.get(system, body) {
                Ok(x) => x.next,
                Err(_) => NO_NODE,
            };
        }

        let recorded_buf = fctx.active_unsafe_buf_len;
        let recorded_len = fctx.active_unsafe_len_val;
        fctx.in_unsafe_depth -= 1;
        fctx.active_unsafe_callee = prev_callee;
        fctx.active_unsafe_buf_len = prev_buf;
        fctx.active_unsafe_len_val = prev_len;
        fctx.active_unsafe_matched = prev_matched;

        let site = UnsafeSite {
            unit: fctx.unit,
            caller: fctx.sym_id,
            callee: safety_callee,
            node: fctx.node_id,
            offset: n.start.offset,
            buf_len: recorded_buf,
            len_val: recorded_len,
            kind: site_kind,
            resolved: 0,
            enforced_by_cheri: 0,
            is_foreign_so: 0,
        };
        wt.add_site(system, &site);
        return;
    }

    if h == b"set!" || h == b"vreset!" {
        if let (Ok(Some(lhs)), Ok(Some(rhs))) = (
            nodes.child(system, expr_id, 1),
            nodes.child(system, expr_id, 2),
        ) {
            walk_expr(system, wt, nodes, fctx, lhs, depth + 1, true);
            walk_expr(system, wt, nodes, fctx, rhs, depth + 1, false);
            if let Some(ri) = peel_local_ref(system, nodes, fctx, rhs, 0)
                && fctx.locals[ri].param_idx < 8
            {
                // Storing a parameter into a global or another param's field retains it.
                let lhs_local = peel_local_ref(system, nodes, fctx, lhs, 0);
                let escapes = match lhs_local {
                    None => true,
                    Some(li) => {
                        li != ri
                            && (fctx.locals[li].param_idx < 8 || fctx.locals[li].is_ptr)
                    }
                };
                if escapes {
                    fctx.retains_mask |= 1 << fctx.locals[ri].param_idx;
                }
            }
            if let Some(li) = peel_direct_local_ref(system, nodes, fctx, lhs, 0) {
                let mut cname = [0u8; NAME_MAX];
                let cn = extract_call_head(system, nodes, rhs, &mut cname, 0);
                if cn > 0
                    && let Some(cid) = wt.intern_sym(system, &cname[..cn])
                {
                    fctx.locals[li].alloc_callee = cid;
                }
                if fctx.locals[li].is_ptr {
                    fctx.seq += 1;
                    let ev = LifecycleEvent {
                        caller: fctx.sym_id,
                        callee: NONE,
                        alloc_callee: fctx.locals[li].alloc_callee,
                        unit: fctx.unit,
                        offset: n.start.offset,
                        seq: fctx.seq,
                        local_id: li as u16,
                        buf_len: fctx.locals[li].arr_len,
                        len_arg_val: fctx.branch_depth,
                        kind: EV_REASSIGN,
                        arg_idx: 0,
                    };
                    wt.add_event(system, &ev);
                }
            }
        }
        return;
    }

    if h == b"return" {
        if fctx.branch_depth > 0 {
            fctx.saw_early_return = true;
        }
        if let Ok(Some(rv)) = nodes.child(system, expr_id, 1) {
            walk_expr(system, wt, nodes, fctx, rv, depth + 1, false);
            if let Some(li) = peel_local_ref(system, nodes, fctx, rv, 0) {
                if fctx.locals[li].param_idx < 8 {
                    fctx.retains_mask |= 1 << fctx.locals[li].param_idx;
                }
                if fctx.locals[li].alloc_callee != NONE {
                    wt.add_ret_edge(system, fctx.sym_id, fctx.locals[li].alloc_callee);
                }
            } else {
                let mut cname = [0u8; NAME_MAX];
                let cn = extract_call_head(system, nodes, rv, &mut cname, 0);
                if cn > 0
                    && let Some(cid) = wt.intern_sym(system, &cname[..cn])
                {
                    wt.add_ret_edge(system, fctx.sym_id, cid);
                }
            }
        }
        return;
    }

    if h == b"deref" || h == b"index" {
        if let Ok(Some(base_id)) = nodes.child(system, expr_id, 1) {
            walk_expr(system, wt, nodes, fctx, base_id, depth + 1, false);
            if let Some(li) = peel_local_ref(system, nodes, fctx, base_id, 0) {
                let p = fctx.locals[li].param_idx;
                if p < 8 {
                    if is_write_target {
                        fctx.writes_mask |= 1 << p;
                    } else {
                        fctx.reads_mask |= 1 << p;
                    }
                    if h == b"deref" {
                        if (p as usize) < 4 && fctx.bound_const[p as usize] < 1 {
                            fctx.bound_const[p as usize] = 1;
                        }
                    } else if let Ok(Some(idx_id)) = nodes.child(system, expr_id, 2) {
                        if let Some(c) = const_u16(system, nodes, idx_id, 0) {
                            let need = c.saturating_add(1);
                            if (p as usize) < 4 && need > fctx.bound_const[p as usize] {
                                fctx.bound_const[p as usize] = need;
                            }
                        } else {
                            let mut ibuf = [0u8; 64];
                            let in_len = node_text(system, nodes, idx_id, &mut ibuf);
                            if let Some(bp) = fctx.find_bound_param(&ibuf[..in_len]) {
                                fctx.counted_by_mask |= 1 << p;
                                if (p as usize) < 4 {
                                    fctx.counted_by_param[p as usize] = bp;
                                }
                            }
                        }
                    }
                }
                if fctx.locals[li].is_ptr {
                    fctx.seq += 1;
                    let ev = LifecycleEvent {
                        caller: fctx.sym_id,
                        callee: NONE,
                        alloc_callee: fctx.locals[li].alloc_callee,
                        unit: fctx.unit,
                        offset: n.start.offset,
                        seq: fctx.seq,
                        local_id: li as u16,
                        buf_len: fctx.locals[li].arr_len,
                        len_arg_val: 0,
                        kind: EV_DIRECT_DEREF,
                        arg_idx: 0,
                    };
                    wt.add_event(system, &ev);
                }
            }
        }
        if h == b"index"
            && let Ok(Some(idx_id)) = nodes.child(system, expr_id, 2)
        {
            walk_expr(system, wt, nodes, fctx, idx_id, depth + 1, false);
        }
        return;
    }

    if is_lisp_special(h) {
        let mut cur = match nodes.get(system, n.first) {
            Ok(x) => x.next,
            Err(_) => NO_NODE,
        };
        while cur != NO_NODE {
            walk_expr(system, wt, nodes, fctx, cur, depth + 1, false);
            cur = match nodes.get(system, cur) {
                Ok(x) => x.next,
                Err(_) => NO_NODE,
            };
        }
        return;
    }

    // Function call `(callee arg0 arg1 ...)`
    let callee_sym = match wt.intern_sym(system, h) {
        Some(id) => id,
        None => return,
    };
    let mut arg_param_map: u32 = 0xffff;
    let mut arg_const_len: u16 = 0;
    let mut arg_len_val: u16 = 0;
    let mut arg_locals = [usize::MAX; 4];
    let mut arg_i = 0usize;
    let mut cur = match nodes.get(system, n.first) {
        Ok(x) => x.next,
        Err(_) => NO_NODE,
    };
    while cur != NO_NODE {
        walk_expr(system, wt, nodes, fctx, cur, depth + 1, false);
        if arg_i < 4 {
            if let Some(li) = peel_direct_local_ref(system, nodes, fctx, cur, 0) {
                arg_locals[arg_i] = li;
                let p = fctx.locals[li].param_idx;
                if p < 8 {
                    let shift = arg_i * 4;
                    arg_param_map = (arg_param_map & !(0xf << shift)) | ((p as u32) << shift);
                }
                if arg_i == 0 && fctx.locals[li].arr_len > 0 {
                    arg_const_len = fctx.locals[li].arr_len;
                }
            }
            if arg_i >= 1 && arg_len_val == 0
                && let Some(c) = const_u16(system, nodes, cur, 0)
            {
                arg_len_val = c;
            }
        }
        arg_i += 1;
        cur = match nodes.get(system, cur) {
            Ok(x) => x.next,
            Err(_) => NO_NODE,
        };
    }

    let edge = CallEdge {
        caller: fctx.sym_id,
        callee: callee_sym,
        unit: fctx.unit,
        next_edge: NONE,
        arg_param_map,
        arg_const_len,
        arg_len_val,
        arg_flags: if fctx.branch_depth > 0 || fctx.saw_early_return {
            EDGE_IN_BRANCH
        } else {
            0
        },
    };
    wt.add_edge(system, edge);

    if fctx.in_unsafe_depth > 0 && fctx.active_unsafe_callee == callee_sym {
        fctx.active_unsafe_buf_len = arg_const_len;
        fctx.active_unsafe_len_val = arg_len_val;
        fctx.active_unsafe_matched = true;
    }

    // Record lifecycle events for pointer/array local args
    let mut a = 0usize;
    while a < 4 {
        let li = arg_locals[a];
        if li != usize::MAX && (fctx.locals[li].is_ptr || fctx.locals[li].arr_len > 0) {
            fctx.seq += 1;
            let ev = LifecycleEvent {
                caller: fctx.sym_id,
                callee: callee_sym,
                alloc_callee: fctx.locals[li].alloc_callee,
                unit: fctx.unit,
                offset: n.start.offset,
                seq: fctx.seq,
                local_id: li as u16,
                buf_len: fctx.locals[li].arr_len,
                len_arg_val: arg_len_val,
                kind: EV_CALL_ARG,
                arg_idx: (a as u8) | (if fctx.branch_depth > 0 { 0x80 } else { 0 }),
            };
            wt.add_event(system, &ev);
        }
        a += 1;
    }
}

fn write_styled(system: &mut System, colored: bool, style: &[u8], text: &[u8]) {
    if colored && !style.is_empty() {
        let _ = system.write(File::OUTPUT, style);
    }
    let _ = system.write(File::OUTPUT, text);
    if colored && !style.is_empty() {
        let _ = system.write(File::OUTPUT, RESET);
    }
}

fn write_summary(
    system: &mut System,
    wt: &mut WholeTree,
    manifest_path: &[u8],
    facts_path: &[u8],
    colored: bool,
) {
    let mut tier_counts = [0u64; 3];
    let scount = wt.sites.length();
    let mut si = 0u64;
    while si < scount {
        let mut rec = [0u8; SITE_REC];
        if wt.sites.get(system, si, &mut rec).is_ok() {
            let site = UnsafeSite::decode(&rec);
            if site.resolved == 0 {
                let t = match wt.sym_get(system, site.caller) {
                    Some(c) => (c.tier as usize).min(2),
                    None => 0,
                };
                tier_counts[t] += 1;
            }
        }
        si += 1;
    }

    // Collect top-N blamed callees
    let mut top_ids = [NONE; TOP_BLAME];
    let mut top_cnt = [0u32; TOP_BLAME];
    let mut top_n = 0usize;
    let sym_count = wt.sym_entries.length() as u32;
    let mut id = 0u32;
    while id < sym_count {
        if let Some(s) = wt.sym_get(system, id)
            && s.blame_count > 0
        {
            let mut pos = top_n;
            while pos > 0 && top_cnt[pos - 1] < s.blame_count {
                if pos < TOP_BLAME {
                    top_ids[pos] = top_ids[pos - 1];
                    top_cnt[pos] = top_cnt[pos - 1];
                }
                pos -= 1;
            }
            if pos < TOP_BLAME {
                top_ids[pos] = id;
                top_cnt[pos] = s.blame_count;
                if top_n < TOP_BLAME {
                    top_n += 1;
                }
            }
        }
        id += 1;
    }

    let hdr_color = if wt.x001_count > 0 || wt.x002_count > 0 {
        RED
    } else if wt.unresolved_count > 0 {
        YELLOW
    } else {
        GREEN
    };
    write_styled(system, colored, hdr_color, b"Whole-tree audit");
    let _ = system.write(File::OUTPUT, b": ");
    let _ = system.write(File::OUTPUT, manifest_path);
    let _ = system.write(File::OUTPUT, b"\n  units: ");
    write_u64(system, wt.unit_meta.length());
    let _ = system.write(File::OUTPUT, b", functions: ");
    write_u64(system, wt.defined_fns as u64);
    let _ = system.write(File::OUTPUT, b", shared-libs: ");
    write_u64(system, wt.shared_lib_count as u64);
    let _ = system.write(File::OUTPUT, b" (foreign: ");
    write_u64(system, wt.foreign_so_count as u64);
    let _ = system.write(File::OUTPUT, b")\n  unsafe regions: ");
    write_u64(system, wt.total_sites as u64);
    let _ = system.write(File::OUTPUT, b" -> ");
    write_u64(system, wt.unresolved_count as u64);
    let _ = system.write(File::OUTPUT, b" (");
    write_u64(system, wt.resolved_count as u64);
    let _ = system.write(File::OUTPUT, b" resolved)\n  cross-TU errors: ");
    write_u64(system, wt.x001_count as u64);
    let _ = system.write(File::OUTPUT, b" ");
    let _ = system.write(File::OUTPUT, crate::gate::TEMPORAL_VIOLATION_CODE);
    let _ = system.write(File::OUTPUT, b", ");
    write_u64(system, wt.x002_count as u64);
    let _ = system.write(File::OUTPUT, b" ");
    let _ = system.write(File::OUTPUT, crate::gate::SPATIAL_VIOLATION_CODE);
    let _ = system.write(File::OUTPUT, b"\n  tiers: attack-surface=");
    write_u64(system, tier_counts[TIER_ATTACK_SURFACE as usize]);
    let _ = system.write(File::OUTPUT, b", init-only=");
    write_u64(system, tier_counts[TIER_INIT_ONLY as usize]);
    let _ = system.write(File::OUTPUT, b", unreachable=");
    write_u64(system, tier_counts[TIER_UNREACHABLE as usize]);
    let _ = system.write(File::OUTPUT, b"\n");
    if !facts_path.is_empty() {
        let _ = system.write(File::OUTPUT, b"  facts: ");
        let _ = system.write(File::OUTPUT, facts_path);
        let _ = system.write(File::OUTPUT, b"\n");
    }
    if top_n > 0 {
        let _ = system.write(File::OUTPUT, b"  top callee blame:\n");
        let mut i = 0usize;
        let mut nbuf = [0u8; NAME_MAX];
        while i < top_n {
            let nn = wt.sym_name(system, top_ids[i], &mut nbuf);
            let _ = system.write(File::OUTPUT, b"    ");
            write_u64(system, (i + 1) as u64);
            let _ = system.write(File::OUTPUT, b". ");
            write_styled(system, colored, CYAN, &nbuf[..nn]);
            let _ = system.write(File::OUTPUT, b" (");
            write_u64(system, top_cnt[i] as u64);
            let _ = system.write(File::OUTPUT, b" sites)\n");
            i += 1;
        }
    }
}

fn write_u64(system: &mut System, val: u64) {
    let mut b = [0u8; 24];
    let n = decimal(val, &mut b);
    let _ = system.write(File::OUTPUT, &b[..n]);
}

fn write_violation_fact(
    system: &mut System,
    w: &mut Writer,
    unit: u64,
    node: u64,
    func: &[u8],
    kind: &[u8],
    reason: &[u8],
) -> Result<(), cap_common::facts::error::Error> {
    w.row(system, b"verdict")?;
    w.u64(unit)?;
    w.u64(node)?;
    w.str(func)?;
    w.sym(kind)?;
    w.sym(b"violation")?;
    w.sym(reason)?;
    w.end(system)
}

fn write_whole_tree_facts(
    system: &mut System,
    wt: &mut WholeTree,
    w: &mut Writer,
    manifest_path: &[u8],
) {
    let _ = w.row(system, b"compilation");
    let _ = w.u64(0);
    let _ = w.sym(b"cap-infer");
    let _ = w.str(b"0.1.0");
    let _ = w.str(if wt.is_cheri_hw { b"cheri" } else { b"riscv" });
    let _ = w.str(manifest_path);
    let _ = w.end(system);

    ensure_enforced_by(w);

    // Emit reachability_tier for all defined functions
    let sym_count = wt.sym_entries.length() as u32;
    let mut nbuf = [0u8; NAME_MAX];
    let mut id = 0u32;
    while id < sym_count {
        if let Some(s) = wt.sym_get(system, id)
            && (s.flags & SYM_DEFINED) != 0
        {
            let nn = wt.sym_name(system, id, &mut nbuf);
            let _ = w.row(system, b"reachability_tier");
            let _ = w.u64(s.def_unit as u64);
            let _ = w.u64(s.def_node);
            let _ = w.str(&nbuf[..nn]);
            let _ = w.sym(tier_sym(s.tier));
            let _ = w.end(system);
        }
        id += 1;
    }

    // Emit remaining unresolved unsafe_region + enforced_by facts
    let scount = wt.sites.length();
    let mut si = 0u64;
    while si < scount {
        let mut rec = [0u8; SITE_REC];
        if wt.sites.get(system, si, &mut rec).is_ok() {
            let site = UnsafeSite::decode(&rec);
            if site.resolved == 0 {
                let cn = wt.sym_name(system, site.caller, &mut nbuf);
                let node_id = site.offset.saturating_add(1);
                let enforced: &[u8] = if site.enforced_by_cheri != 0 {
                    b"hardware-cheri"
                } else {
                    b"none"
                };
                if site.kind == KIND_SPATIAL || site.kind == KIND_BOTH {
                    let _ = w.row(system, b"unsafe_region");
                    let _ = w.u64(site.unit as u64);
                    let _ = w.u64(node_id);
                    let _ = w.str(&nbuf[..cn]);
                    let _ = w.sym(b"spatial");
                    let _ = w.end(system);

                    let _ = w.row(system, b"enforced_by");
                    let _ = w.u64(site.unit as u64);
                    let _ = w.u64(node_id);
                    let _ = w.str(&nbuf[..cn]);
                    let _ = w.sym(b"spatial");
                    let _ = w.sym(enforced);
                    let _ = w.end(system);
                }
                if site.kind == KIND_TEMPORAL || site.kind == KIND_BOTH {
                    let _ = w.row(system, b"unsafe_region");
                    let _ = w.u64(site.unit as u64);
                    let _ = w.u64(node_id);
                    let _ = w.str(&nbuf[..cn]);
                    let _ = w.sym(b"temporal");
                    let _ = w.end(system);

                    let _ = w.row(system, b"enforced_by");
                    let _ = w.u64(site.unit as u64);
                    let _ = w.u64(node_id);
                    let _ = w.str(&nbuf[..cn]);
                    let _ = w.sym(b"temporal");
                    let _ = w.sym(enforced);
                    let _ = w.end(system);
                }
                if site.kind == KIND_RAII {
                    let _ = w.row(system, b"unsafe_region");
                    let _ = w.u64(site.unit as u64);
                    let _ = w.u64(node_id);
                    let _ = w.str(&nbuf[..cn]);
                    let _ = w.sym(b"raii");
                    let _ = w.end(system);
                }
                let caller_tier = match wt.sym_get(system, site.caller) {
                    Some(c) => c.tier,
                    None => TIER_UNREACHABLE,
                };
                let _ = w.row(system, b"reachability_tier");
                let _ = w.u64(site.unit as u64);
                let _ = w.u64(node_id);
                let _ = w.str(&nbuf[..cn]);
                let _ = w.sym(tier_sym(caller_tier));
                let _ = w.end(system);
            }
        }
        si += 1;
    }

    // Emit callee_blame facts
    id = 0;
    while id < sym_count {
        if let Some(s) = wt.sym_get(system, id)
            && s.blame_count > 0
        {
            let nn = wt.sym_name(system, id, &mut nbuf);
            let _ = w.row(system, b"callee_blame");
            let _ = w.u64(0);
            let _ = w.str(&nbuf[..nn]);
            let _ = w.u64(s.blame_count as u64);
            let _ = w.sym(tier_sym(s.blame_max_tier));
            let _ = w.end(system);
        }
        id += 1;
    }
}
