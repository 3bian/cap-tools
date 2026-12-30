// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod res_kind;

use cap_common::lisp::kind::Kind as NodeKind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;
use cap_common::window::arena::Arena;

use crate::codec::NAME_WIDTH;
use crate::codec::put_name;
use crate::codec::take_name;
use crate::contract::Contract;
use crate::contract::PARAMS;
use crate::contract::RETURNS_OWNED;
use crate::error::Error;
use crate::finding::Finding;
use crate::finding::add_entry;
use crate::finding::replace;
use crate::finding::wrap;
use crate::function::Function;
use crate::leasing::EDIT_TEXT;
use crate::leasing::Edits;
use crate::module::Module;
use crate::ownership::action;
use crate::place::Insert;
use crate::place::NOWHERE;
pub use crate::raii::res_kind::ResKind;
use crate::reason::Reason;
use crate::safety::Safety;
use crate::source::binding_name;
use crate::source::child;
use crate::source::end;
use crate::source::get;
use crate::source::head;
use crate::source::headed;
use crate::source::is_map;
use crate::source::is_vector;
use crate::source::lookup;
use crate::source::next;
use crate::source::span;
use crate::source::symbol;
use crate::text::Name;
use crate::text::ShortName;
use crate::text::Text;

pub const RESOURCES: usize = 32;

const ABSENT: u8 = 0;
const DEFERS: usize = 16;
const ESCAPED: u8 = 5;
const INITIAL_DTORS: usize = 64;
const MAYBE: u8 = 4;
const MOVED: u8 = 3;
const NESTING: u32 = 128;
const OWNED: u8 = 1;
const RECORD_DTOR_WIDTH: usize = NAME_WIDTH * 2;
const RELEASED: u8 = 2;
const ROUNDS: u32 = 32;
const TAGS: usize = 64;
const TRIES: usize = 8;

pub struct Raii {
    record_dtors: Option<Arena>,
    explicit_dtors: Option<Arena>,
    resources: [Resource; RESOURCES],
    count: usize,
    exit: RaiiState,
    tags: [Name; TAGS],
    tag_states: [RaiiState; TAGS],
    tag_count: usize,
    try_catches: [RaiiState; TRIES],
    try_count: usize,
    defers: [u32; DEFERS],
    defer_count: usize,
    quiet: u32,
    nesting: u32,
    pub had_finding: bool,
    leak_span: [Option<Span>; RESOURCES],
    leak_node: [u32; RESOURCES],
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct RaiiState {
    dead: bool,
    status: [u8; RESOURCES],
}

#[derive(Clone, Copy)]
struct Resource {
    var: Name,
    kind: ResKind,
    destructor: Name,
    acquire_span: Span,
    acquire_node: u32,
    type_node: u32,
    pointee: ShortName,
    indexed: bool,
    written: bool,
    aliased: bool,
    flagged: bool,
    release_nodes: [u32; 8],
    release_count: usize,
    transfer_nodes: [u32; 8],
    transfer_count: usize,
    let_bound: bool,
}

impl Raii {
    fn add_resource(&mut self, res: Resource) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.resources[i].acquire_node == res.acquire_node
                && self.resources[i].var == res.var
            {
                return Some(i);
            }
            i += 1;
        }
        if self.count == RESOURCES {
            return None;
        }
        let idx = self.count;
        self.resources[idx] = res;
        self.count += 1;
        Some(idx)
    }

    pub fn analyse_function(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
    ) -> Result<(), Error> {
        self.reset_function();
        let name_node = child(system, nodes, 0, 1)?;
        let mut at = next(system, nodes, name_node)?;
        if is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        if !is_vector(system, nodes, at)? {
            return Ok(());
        }
        let result = next(system, nodes, at)?;
        let body = next(system, nodes, result)?;
        if body == NO_NODE {
            return Ok(());
        }
        let mut state = RaiiState::new();
        let ret_res = self.walk_seq(system, nodes, module, function, &mut state, body)?;
        if !state.dead {
            if let Some(r) = ret_res {
                state.status[r] = MOVED;
            }
            self.run_defers(system, nodes, module, function, &mut state)?;
            self.record_leaks_on_exit(&state, body, system, nodes)?;
            self.exit = self.exit.join(&state);
        }
        let mut i = 0;
        while i < self.count {
            let res = self.resources[i];
            let st = self.exit.status[i];
            if !res.flagged && (st == OWNED || st == MAYBE) {
                if res.destructor.is_empty() && res.kind.is_unknown() {
                    self.emit_unknown_destructor(system, nodes, module, function, &res)?;
                } else {
                    let at_span = match self.leak_span[i] {
                        Some(s) => s,
                        None => res.acquire_span,
                    };
                    let at_node = if self.leak_node[i] != NO_NODE {
                        self.leak_node[i]
                    } else {
                        res.acquire_node
                    };
                    self.emit_conditional_leak(
                        system,
                        nodes,
                        function,
                        &res,
                        at_span,
                        at_node,
                        st == MAYBE,
                    )?;
                }
            }
            i += 1;
        }
        Ok(())
    }

    pub fn clear_module(&mut self) {
        if let Some(a) = &mut self.record_dtors {
            a.clear();
        }
        if let Some(a) = &mut self.explicit_dtors {
            a.clear();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_allocator_mismatch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        function: &mut Function,
        res: &Resource,
        callee: &Name,
        at_span: Span,
        call_node: u32,
    ) -> Result<(), Error> {
        self.had_finding = true;
        let mut f = Finding::unproven(Safety::Raii, Reason::AllocatorMismatch, at_span, res.var);
        let mut d = Text::new();
        d.put(b"`");
        d.put(res.var.get());
        d.put(b"` (resource ");
        d.put(res.kind.tag.get());
        d.put(b") is released by `");
        d.put(callee.get());
        d.put(b"`, expected `");
        d.put(res.destructor.get());
        d.put(b"`");
        f.detail(d.get());
        let head_node = child(system, nodes, call_node, 0)?;
        let head_span = span(system, nodes, head_node)?;
        let mut extra = Text::new();
        extra.string(res.destructor.get());
        f.fix(
            action(b":match-release", res.var.get(), extra.get()).get(),
            replace(head_span, res.destructor.get()),
        );
        function.report(f)
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_conditional_leak(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        function: &mut Function,
        res: &Resource,
        at_span: Span,
        at_node: u32,
        conditional: bool,
    ) -> Result<(), Error> {
        self.had_finding = true;
        let mut f = Finding::unproven(Safety::Raii, Reason::ConditionalLeak, at_span, res.var);
        let mut d = Text::new();
        d.put(b"`");
        d.put(res.var.get());
        if conditional {
            d.put(b"` may leak on one or more exit paths without calling `");
        } else {
            d.put(b"` is acquired here and never released via `");
        }
        if !res.destructor.is_empty() {
            d.put(res.destructor.get());
        } else {
            d.put(b"drop");
        }
        d.put(b"`");
        f.detail(d.get());
        let stmt = if at_node != NO_NODE {
            function.statement(system, nodes, at_node)?
        } else {
            NO_NODE
        };
        if stmt != NO_NODE {
            let s = span(system, nodes, stmt)?;
            let e = end(system, nodes, stmt)?;
            let mut before = Text::new();
            before.put(b"(begin ");
            if !res.destructor.is_empty() {
                before.put(b"(");
                before.put(res.destructor.get());
                before.put(b" ");
                before.put(res.var.get());
                before.put(b") ");
            } else {
                before.put(b"(drop ");
                before.put(res.var.get());
                before.put(b") ");
            }
            f.fix(
                action(b":add-drop", res.var.get(), b"").get(),
                wrap(s, e, before.get(), b")"),
            );
        }
        function.report(f)
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_escaping_owner(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        res: &Resource,
        at_span: Span,
        at_node: u32,
        member: Option<(Name, Name)>,
    ) -> Result<(), Error> {
        self.had_finding = true;
        let mut f = Finding::unproven(Safety::Raii, Reason::EscapingOwner, at_span, res.var);
        let mut d = Text::new();
        d.put(b"acquired resource `");
        d.put(res.var.get());
        d.put(b"` escapes into an untracked container, global, or closure");
        f.detail(d.get());
        if let Some((owner, field)) = member
            && let Some(m) = module.member(system, &owner, &field)?
            && m.insert.kind != NOWHERE
        {
            let mut what = Text::new();
            if !owner.is_empty() {
                what.put(owner.get());
                what.put(b".");
            }
            what.put(field.get());
            f.fix(
                action(b":add-attribute", what.get(), b"{:owned true}").get(),
                add_entry(&m.insert, b":owned true"),
            );
            return function.report(f);
        }
        function.unsafe_fix(system, nodes, &mut f, at_node)?;
        function.report(f)
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_escaping_owner_call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        res: &Resource,
        callee: &Name,
        at_span: Span,
    ) -> Result<(), Error> {
        self.had_finding = true;
        let mut f = Finding::unproven(Safety::Raii, Reason::EscapingOwner, at_span, res.var);
        let mut d = Text::new();
        d.put(b"acquired resource `");
        d.put(res.var.get());
        d.put(b"` is passed to `");
        d.put(callee.get());
        d.put(b"` which has no ownership contract");
        f.detail(d.get());
        function.contract_fix(system, nodes, module, &mut f, callee, b":retains :none")?;
        function.report(f)
    }

    fn emit_longjmp_bypass(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        function: &mut Function,
        res: &Resource,
        at_span: Span,
        call_node: u32,
    ) -> Result<(), Error> {
        self.had_finding = true;
        let mut f = Finding::unproven(Safety::Raii, Reason::LongjmpBypass, at_span, res.var);
        let mut d = Text::new();
        d.put(b"non-local `longjmp` may bypass deterministic cleanup of `");
        d.put(res.var.get());
        d.put(b"`");
        f.detail(d.get());
        function.unsafe_fix(system, nodes, &mut f, call_node)?;
        function.report(f)
    }

    fn emit_unknown_destructor(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        res: &Resource,
    ) -> Result<(), Error> {
        self.had_finding = true;
        let mut f = Finding::unproven(
            Safety::Raii,
            Reason::UnknownDestructor,
            res.acquire_span,
            res.var,
        );
        let mut d = Text::new();
        d.put(b"acquired resource `");
        d.put(res.var.get());
        d.put(b"` has no known deterministic destructor or release contract");
        f.detail(d.get());
        if let Some(callee) = head(system, nodes, res.acquire_node)? {
            function.contract_fix(
                system,
                nodes,
                module,
                &mut f,
                &callee,
                b":destructor c/free",
            )?;
        } else {
            function.unsafe_fix(system, nodes, &mut f, res.acquire_node)?;
        }
        function.report(f)
    }

    fn find_releaser_for(
        &self,
        system: &mut System,
        module: &mut Module,
        tag: &ShortName,
    ) -> Result<Name, Error> {
        let len = module.contracts.length();
        let mut i = 0;
        while i < len {
            let c: Contract = module.contracts.get(system, i)?;
            if c.releases == *tag {
                return Ok(c.name);
            }
            i += 1;
        }
        Ok(Name::new())
    }

    fn find_resource(&self, name: &Name) -> Option<usize> {
        let mut i = self.count;
        while i > 0 {
            i -= 1;
            if self.resources[i].var == *name {
                return Some(i);
            }
        }
        None
    }

    pub fn finish(&mut self) {
        if let Some(a) = &mut self.record_dtors {
            a.free();
        }
        self.record_dtors = None;
        if let Some(a) = &mut self.explicit_dtors {
            a.free();
        }
        self.explicit_dtors = None;
    }

    pub fn function_edits(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        edits: &mut Edits,
        has_violations: bool,
    ) -> Result<(), Error> {
        if has_violations || self.had_finding {
            return Ok(());
        }
        let origin = nodes.origin;
        let mut returns_raw_ptr = false;
        let mut cur = child(system, nodes, 0, 2)?;
        if cur != NO_NODE && crate::source::is_map(system, nodes, cur)? {
            cur = next(system, nodes, cur)?;
        }
        if cur != NO_NODE {
            let ret_ty = next(system, nodes, cur)?;
            if ret_ty != NO_NODE && headed(system, nodes, ret_ty, b"ptr")? {
                returns_raw_ptr = true;
            }
        }
        let mut i = 0;
        while i < self.count {
            let res = self.resources[i];
            let st = self.exit.status[i];
            i += 1;
            if !res.let_bound
                || res.flagged
                || res.aliased
                || (st != RELEASED && st != MOVED)
                || (st == MOVED && returns_raw_ptr)
                || res.type_node == NO_NODE
            {
                continue;
            }
            if headed(system, nodes, res.type_node, b"ptr")? {
                let tn = get(system, nodes, res.type_node)?;
                let mut replacement = Text::new();
                if res.indexed && !res.pointee.is_empty() {
                    if res.written {
                        replacement.put(b"(own (slice-mut ");
                    } else {
                        replacement.put(b"(own (slice ");
                    }
                    replacement.put(res.pointee.get());
                    replacement.put(b"))");
                } else if !res.pointee.is_empty() {
                    replacement.put(b"(own ");
                    replacement.put(res.pointee.get());
                    replacement.put(b")");
                }
                if replacement.length > 0 && !replacement.full && replacement.length <= EDIT_TEXT {
                    let s = tn.start.offset.saturating_sub(origin);
                    edits.push(s, s + tn.length, replacement.get());
                }
            }
            let mut r = 0;
            while r < res.release_count {
                let rn = get(system, nodes, res.release_nodes[r])?;
                let mut drop_txt = Text::new();
                drop_txt.put(b"(drop ");
                drop_txt.put(res.var.get());
                drop_txt.put(b")");
                if !drop_txt.full && drop_txt.length <= EDIT_TEXT {
                    let s = rn.start.offset.saturating_sub(origin);
                    edits.push(s, s + rn.length, drop_txt.get());
                }
                r += 1;
            }
            let mut t = 0;
            while t < res.transfer_count {
                let tn = get(system, nodes, res.transfer_nodes[t])?;
                if !headed(system, nodes, res.transfer_nodes[t], b"move")? {
                    let mut mv_txt = Text::new();
                    mv_txt.put(b"(move ");
                    mv_txt.put(res.var.get());
                    mv_txt.put(b")");
                    if !mv_txt.full && mv_txt.length <= EDIT_TEXT {
                        let s = tn.start.offset.saturating_sub(origin);
                        edits.push(s, s + tn.length, mv_txt.get());
                    }
                }
                t += 1;
            }
        }
        edits.sort();
        Ok(())
    }

    fn go_tag(&mut self, state: &RaiiState, tag: &Name) {
        let mut i = self.tag_count;
        while i > 0 {
            i -= 1;
            if self.tags[i] == *tag {
                self.tag_states[i] = self.tag_states[i].join(state);
                return;
            }
        }
    }

    fn has_explicit_dtor(&self, record: &Name) -> bool {
        let a = match &self.explicit_dtors {
            Some(a) => a,
            None => return false,
        };
        let n = a.length();
        let mut b = [0u8; NAME_WIDTH];
        let mut i = 0;
        while i < n {
            if a.get(i, &mut b) && take_name(&b, 0) == *record {
                return true;
            }
            i += 1;
        }
        false
    }

    fn is_acquire(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        node: u32,
    ) -> Result<Option<(ResKind, Name)>, Error> {
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => return Ok(None),
        };
        let raw = h.get();
        let b = strip_prefix(raw);
        if b == b"cap-alloc" {
            return Ok(Some((ResKind::from(b":cap"), name_of(b"cap-free"))));
        }
        if b == b"malloc"
            || b == b"calloc"
            || b == b"realloc"
            || b == b"strdup"
            || b == b"aligned_alloc"
        {
            let dtor = if raw.starts_with(b"c/") {
                name_of(b"c/free")
            } else {
                name_of(b"free")
            };
            return Ok(Some((ResKind::from(b":heap"), dtor)));
        }
        if b == b"fopen" || b == b"fdopen" || b == b"freopen" || b == b"tmpfile" {
            let dtor = if raw.starts_with(b"c/") {
                name_of(b"c/fclose")
            } else {
                name_of(b"fclose")
            };
            return Ok(Some((ResKind::from(b":file"), dtor)));
        }
        if b == b"popen" {
            let dtor = if raw.starts_with(b"c/") {
                name_of(b"c/pclose")
            } else {
                name_of(b"pclose")
            };
            return Ok(Some((ResKind::from(b":pipe"), dtor)));
        }
        if b == b"_Znwj" || b == b"_Znwm" || b == b"operator-new" {
            let dtor = if b == b"operator-new" {
                name_of(b"cxx/operator-delete")
            } else {
                name_of(b"cxx/_ZdlPv")
            };
            return Ok(Some((ResKind::from(b":cxx-new"), dtor)));
        }
        if b == b"_Znaj" || b == b"_Znam" || b == b"operator-new-array" || b == b"operator-new[]" {
            let dtor = if b == b"operator-new-array" || b == b"operator-new[]" {
                name_of(b"cxx/operator-delete-array")
            } else {
                name_of(b"cxx/_ZdaPv")
            };
            return Ok(Some((ResKind::from(b":cxx-new-array"), dtor)));
        }
        if let Some((_, c)) = module.contracts.find(system, &h)? {
            if !c.acquires.is_empty() {
                let kind = ResKind { tag: c.acquires };
                let dtor = if !c.destructor.is_empty() {
                    c.destructor.name()
                } else {
                    self.find_releaser_for(system, module, &c.acquires)?
                };
                return Ok(Some((kind, dtor)));
            }
            if c.allocates {
                let dtor = if !c.destructor.is_empty() {
                    c.destructor.name()
                } else {
                    name_of(b"c/free")
                };
                return Ok(Some((ResKind::from(b":heap"), dtor)));
            }
            if c.returns == RETURNS_OWNED {
                let dtor = if !c.destructor.is_empty() {
                    c.destructor.name()
                } else {
                    Name::new()
                };
                return Ok(Some((ResKind::unknown(), dtor)));
            }
        }
        Ok(None)
    }

    fn mark_explicit_dtor(&mut self, record: &Name) {
        if let Some(a) = &mut self.explicit_dtors {
            let mut b = [0u8; NAME_WIDTH];
            put_name(&mut b, 0, record);
            let _ = a.push(&b);
        }
    }

    pub fn new() -> Raii {
        Raii {
            record_dtors: Arena::new(RECORD_DTOR_WIDTH, INITIAL_DTORS),
            explicit_dtors: Arena::new(NAME_WIDTH, INITIAL_DTORS),
            resources: [Resource::empty(); RESOURCES],
            count: 0,
            exit: RaiiState::dead(),
            tags: [Name::new(); TAGS],
            tag_states: [RaiiState::dead(); TAGS],
            tag_count: 0,
            try_catches: [RaiiState::dead(); TRIES],
            try_count: 0,
            defers: [NO_NODE; DEFERS],
            defer_count: 0,
            quiet: 0,
            nesting: 0,
            had_finding: false,
            leak_span: [None; RESOURCES],
            leak_node: [NO_NODE; RESOURCES],
        }
    }

    pub fn note_top_form(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let h = match head(system, nodes, 0)? {
            Some(h) => h,
            None => return Ok(()),
        };
        if h.is(b"record") {
            let n = child(system, nodes, 0, 1)?;
            let owner = match symbol(system, nodes, n)? {
                Some(o) => o,
                None => return Ok(()),
            };
            let attr = next(system, nodes, n)?;
            if is_map(system, nodes, attr)? {
                let d = lookup(system, nodes, attr, b":destructor")?;
                if d != NO_NODE
                    && let Some(dtor) = symbol(system, nodes, d)?
                {
                    self.mark_explicit_dtor(&owner);
                    self.set_record_dtor(&owner, &dtor);
                }
            }
            return Ok(());
        }
        if h.is(b"defn") || h.is(b"declare") || h.is(b"extern") {
            let name_node = child(system, nodes, 0, 1)?;
            let fname = match symbol(system, nodes, name_node)? {
                Some(s) => s,
                None => return Ok(()),
            };
            let mut at = next(system, nodes, name_node)?;
            if is_map(system, nodes, at)? {
                at = next(system, nodes, at)?;
            }
            if !is_vector(system, nodes, at)? {
                return Ok(());
            }
            let first_p = get(system, nodes, at)?.first;
            if first_p == NO_NODE {
                return Ok(());
            }
            let p_type = next(system, nodes, first_p)?;
            let after_p = if p_type != NO_NODE {
                let n = next(system, nodes, p_type)?;
                if n != NO_NODE && is_map(system, nodes, n)? {
                    next(system, nodes, n)?
                } else {
                    n
                }
            } else {
                NO_NODE
            };
            if p_type != NO_NODE
                && after_p == NO_NODE
                && let Some(rec) = pointed_record(system, nodes, p_type)?
                && is_destructor_name(fname.get(), rec.get())
            {
                self.set_record_dtor(&rec, &fname);
            }
        }
        Ok(())
    }

    pub fn record_dtor(&self, record: &Name) -> Option<Name> {
        let a = &self.record_dtors?;
        let n = a.length();
        let mut b = [0u8; RECORD_DTOR_WIDTH];
        let mut i = 0;
        while i < n {
            if a.get(i, &mut b) && take_name(&b, 0) == *record {
                return Some(take_name(&b, NAME_WIDTH));
            }
            i += 1;
        }
        None
    }

    pub fn record_edits(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        edits: &mut Edits,
    ) -> Result<(), Error> {
        if !headed(system, nodes, 0, b"record")? {
            return Ok(());
        }
        let n = child(system, nodes, 0, 1)?;
        let owner = match symbol(system, nodes, n)? {
            Some(o) => o,
            None => return Ok(()),
        };
        if self.has_explicit_dtor(&owner) {
            return Ok(());
        }
        let dtor = match self.record_dtor(&owner) {
            Some(d) => d,
            None => return Ok(()),
        };
        let after = next(system, nodes, n)?;
        let map = if is_map(system, nodes, after)? {
            after
        } else {
            NO_NODE
        };
        let insert = Insert::at(system, nodes, map, n)?;
        if insert.kind == NOWHERE {
            return Ok(());
        }
        let mut entry = Text::new();
        entry.put(b":destructor ");
        entry.put(dtor.get());
        let mut text = Text::new();
        insert.text(entry.get(), &mut text);
        if !text.full && text.length <= EDIT_TEXT {
            let at = insert.position.offset.saturating_sub(nodes.origin);
            edits.push(at, at, text.get());
        }
        Ok(())
    }

    fn record_leaks_on_exit(
        &mut self,
        state: &RaiiState,
        exit_node: u32,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<(), Error> {
        let mut i = 0;
        while i < self.count {
            if state.status[i] == OWNED && self.leak_span[i].is_none() {
                if exit_node != NO_NODE {
                    self.leak_span[i] = Some(span(system, nodes, exit_node)?);
                    self.leak_node[i] = exit_node;
                } else {
                    self.leak_span[i] = Some(self.resources[i].acquire_span);
                }
            }
            i += 1;
        }
        Ok(())
    }

    fn release_info(
        &self,
        system: &mut System,
        module: &mut Module,
        callee: &Name,
    ) -> Result<(ResKind, u32, bool), Error> {
        let b = strip_prefix(callee.get());
        if b == b"cap-free" {
            return Ok((ResKind::from(b":cap"), 1, true));
        }
        if b == b"free" {
            return Ok((ResKind::from(b":heap"), 1, true));
        }
        if b == b"fclose" {
            return Ok((ResKind::from(b":file"), 1, true));
        }
        if b == b"pclose" {
            return Ok((ResKind::from(b":pipe"), 1, true));
        }
        if b == b"_ZdlPv" || b == b"_ZdlPvj" || b == b"_ZdlPvm" || b == b"operator-delete" {
            return Ok((ResKind::from(b":cxx-new"), 1, true));
        }
        if b == b"_ZdaPv"
            || b == b"_ZdaPvj"
            || b == b"_ZdaPvm"
            || b == b"operator-delete-array"
            || b == b"operator-delete[]"
        {
            return Ok((ResKind::from(b":cxx-new-array"), 1, true));
        }
        if let Some((_, c)) = module.contracts.find(system, callee)? {
            if !c.releases.is_empty() {
                let mask = if c.frees != 0 { c.frees } else { 1 };
                return Ok((ResKind { tag: c.releases }, mask, true));
            }
            if c.frees != 0 {
                return Ok((ResKind::unknown(), c.frees, false));
            }
        }
        Ok((ResKind::unknown(), 0, false))
    }

    fn reset_function(&mut self) {
        self.count = 0;
        self.exit = RaiiState::dead();
        self.tag_count = 0;
        self.try_count = 0;
        self.defer_count = 0;
        self.quiet = 0;
        self.nesting = 0;
        self.had_finding = false;
        let mut i = 0;
        while i < RESOURCES {
            self.leak_span[i] = None;
            self.leak_node[i] = NO_NODE;
            i += 1;
        }
    }

    fn run_defers(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        state: &mut RaiiState,
    ) -> Result<(), Error> {
        let mut d = self.defer_count;
        while d > 0 {
            d -= 1;
            let body = self.defers[d];
            self.walk_expr(system, nodes, module, function, state, body)?;
        }
        Ok(())
    }

    fn set_record_dtor(&mut self, record: &Name, dtor: &Name) {
        let a = match &mut self.record_dtors {
            Some(a) => a,
            None => return,
        };
        let n = a.length();
        let mut b = [0u8; RECORD_DTOR_WIDTH];
        let mut i = 0;
        while i < n {
            if a.get(i, &mut b) && take_name(&b, 0) == *record {
                return;
            }
            i += 1;
        }
        put_name(&mut b, 0, record);
        put_name(&mut b, NAME_WIDTH, dtor);
        let _ = a.push(&b);
    }

    fn walk_acquire_args(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        state: &mut RaiiState,
        acquire_node: u32,
    ) -> Result<(), Error> {
        let h = match head(system, nodes, acquire_node)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let b = strip_prefix(h.get());
        if b == b"cap-alloc" {
            let count_arg = child(system, nodes, acquire_node, 2)?;
            self.walk_expr(system, nodes, module, function, state, count_arg)?;
            return Ok(());
        }
        if b == b"realloc" || b == b"freopen" {
            let old_arg = if b == b"realloc" {
                child(system, nodes, acquire_node, 1)?
            } else {
                child(system, nodes, acquire_node, 3)?
            };
            if let Some(idx) = self.walk_expr(system, nodes, module, function, state, old_arg)? {
                state.status[idx] = RELEASED;
            }
            return Ok(());
        }
        let mut at = child(system, nodes, acquire_node, 1)?;
        while at != NO_NODE {
            self.walk_expr(system, nodes, module, function, state, at)?;
            at = next(system, nodes, at)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        state: &mut RaiiState,
        node: u32,
        callee: &Name,
    ) -> Result<Option<usize>, Error> {
        let mut arg_nodes = [NO_NODE; PARAMS];
        let mut arg_res: [Option<usize>; PARAMS] = [None; PARAMS];
        let mut argc = 0usize;
        let mut at = child(system, nodes, node, 1)?;
        while at != NO_NODE {
            let r = self.walk_expr(system, nodes, module, function, state, at)?;
            if argc < PARAMS {
                arg_nodes[argc] = at;
                arg_res[argc] = r;
                argc += 1;
            }
            at = next(system, nodes, at)?;
        }
        let (rel_kind, rel_mask, is_direct_release) = self.release_info(system, module, callee)?;
        if rel_mask != 0 {
            let mut i = 0;
            while i < argc {
                if rel_mask & (1 << i) != 0
                    && let Some(idx) = arg_res[i]
                {
                    let res = self.resources[idx];
                    if !res.kind.is_unknown() && !rel_kind.is_unknown() && res.kind != rel_kind {
                        if self.quiet == 0 && !self.resources[idx].flagged {
                            self.resources[idx].flagged = true;
                            let at_span = span(system, nodes, node)?;
                            self.emit_allocator_mismatch(
                                system, nodes, function, &res, callee, at_span, node,
                            )?;
                        }
                        state.status[idx] = RELEASED;
                    } else {
                        state.status[idx] = if is_direct_release { RELEASED } else { MOVED };
                        if is_direct_release {
                            self.resources[idx].add_release(node);
                        } else {
                            self.resources[idx].add_transfer(arg_nodes[i]);
                        }
                    }
                }
                i += 1;
            }
            return Ok(None);
        }
        let found = module.contracts.find(system, callee)?;
        let contract = match found {
            Some((_, c)) if c.has_contract => Some(c),
            _ => None,
        };
        let mut i = 0;
        while i < argc {
            if let Some(idx) = arg_res[i]
                && state.status[idx] == OWNED
            {
                match contract {
                    Some(c) => {
                        if c.retains & (1 << i) != 0 {
                            state.status[idx] = ESCAPED;
                            if self.quiet == 0 && !self.resources[idx].flagged {
                                self.resources[idx].flagged = true;
                                let res = self.resources[idx];
                                let at_span = span(system, nodes, arg_nodes[i])?;
                                self.emit_escaping_owner(
                                    system, nodes, module, function, &res, at_span, node, None,
                                )?;
                            }
                        }
                    }
                    None => {
                        if !is_builtin_safe_call(callee.get()) {
                            state.status[idx] = ESCAPED;
                            if self.quiet == 0 && !self.resources[idx].flagged {
                                self.resources[idx].flagged = true;
                                let res = self.resources[idx];
                                let at_span = span(system, nodes, arg_nodes[i])?;
                                self.emit_escaping_owner_call(
                                    system, nodes, module, function, &res, callee, at_span,
                                )?;
                            }
                        }
                    }
                }
            }
            i += 1;
        }
        if self.try_count > 0 && !is_builtin_safe_call(callee.get()) {
            let top = self.try_count - 1;
            self.try_catches[top] = self.try_catches[top].join(state);
        }
        Ok(None)
    }

    fn walk_expr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        state: &mut RaiiState,
        node: u32,
    ) -> Result<Option<usize>, Error> {
        if node == NO_NODE || state.dead {
            return Ok(None);
        }
        if self.nesting >= NESTING {
            return Ok(None);
        }
        self.nesting += 1;
        let r = self.walk_inner(system, nodes, module, function, state, node);
        self.nesting -= 1;
        r
    }

    fn walk_inner(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        state: &mut RaiiState,
        node: u32,
    ) -> Result<Option<usize>, Error> {
        let n = get(system, nodes, node)?;
        if n.kind == NodeKind::Symbol {
            if let Some(s) = symbol(system, nodes, node)? {
                return Ok(self.find_resource(&s));
            }
            return Ok(None);
        }
        if n.kind != NodeKind::List || n.first == NO_NODE {
            return Ok(None);
        }
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => {
                self.walk_seq(system, nodes, module, function, state, n.first)?;
                return Ok(None);
            }
        };
        let w = h.get();
        let a1 = child(system, nodes, node, 1)?;
        match w {
            b"unsafe" => {
                let mut body = a1;
                if is_map(system, nodes, body)? {
                    body = next(system, nodes, body)?;
                }
                self.quiet += 1;
                let r = self.walk_seq(system, nodes, module, function, state, body);
                self.quiet -= 1;
                r
            }
            b"begin" => self.walk_seq(system, nodes, module, function, state, a1),
            b"the" | b"meta" => {
                let e = next(system, nodes, a1)?;
                self.walk_expr(system, nodes, module, function, state, e)
            }
            b"move" => {
                let r = self.walk_expr(system, nodes, module, function, state, a1)?;
                if let Some(idx) = r
                    && state.status[idx] == OWNED
                {
                    state.status[idx] = MOVED;
                }
                Ok(r)
            }
            b"cast" | b"cast.ptr" | b"cast.const" | b"cast.static" | b"cast.reinterpret" => {
                let e = next(system, nodes, a1)?;
                self.walk_expr(system, nodes, module, function, state, e)
            }
            b"let" => self.walk_let(system, nodes, module, function, state, node),
            b"set!" => self.walk_set(system, nodes, module, function, state, node),
            b"index" | b"deref" => {
                if let Some(s) = symbol(system, nodes, a1)?
                    && let Some(idx) = self.find_resource(&s)
                    && w == b"index"
                {
                    self.resources[idx].indexed = true;
                }
                self.walk_seq(system, nodes, module, function, state, a1)?;
                Ok(None)
            }
            b"if" => {
                let a2 = next(system, nodes, a1)?;
                let a3 = next(system, nodes, a2)?;
                self.walk_expr(system, nodes, module, function, state, a1)?;
                let mut yes = *state;
                let r1 = self.walk_expr(system, nodes, module, function, &mut yes, a2)?;
                let r2 = self.walk_expr(system, nodes, module, function, state, a3)?;
                *state = yes.join(state);
                Ok(if r1 == r2 { r1 } else { None })
            }
            b"if-some" => {
                let a2 = next(system, nodes, a1)?;
                let a3 = next(system, nodes, a2)?;
                let mut yes = *state;
                self.walk_expr(system, nodes, module, function, &mut yes, a2)?;
                self.walk_expr(system, nodes, module, function, state, a3)?;
                *state = yes.join(state);
                Ok(None)
            }
            b"while" | b"loop" => {
                self.walk_loop(system, nodes, module, function, state, a1, w == b"while")
            }
            b"switch" => self.walk_switch(system, nodes, module, function, state, a1),
            b"tagbody" => self.walk_tagbody(system, nodes, module, function, state, a1),
            b"go" => {
                if let Some(tag) = symbol(system, nodes, a1)? {
                    self.go_tag(state, &tag);
                }
                *state = RaiiState::dead();
                Ok(None)
            }
            b"return" | b"co-return" => {
                let ret = self.walk_expr(system, nodes, module, function, state, a1)?;
                if let Some(idx) = ret {
                    state.status[idx] = MOVED;
                }
                self.run_defers(system, nodes, module, function, state)?;
                self.record_leaks_on_exit(state, node, system, nodes)?;
                self.exit = self.exit.join(state);
                *state = RaiiState::dead();
                Ok(None)
            }
            b"defer" | b"scope-exit" => {
                if self.defer_count < DEFERS {
                    self.defers[self.defer_count] = a1;
                    self.defer_count += 1;
                }
                Ok(None)
            }
            b"try" => self.walk_try(system, nodes, module, function, state, a1),
            b"throw" | b"rethrow" | b"panic" => {
                self.walk_seq(system, nodes, module, function, state, a1)?;
                if self.try_count > 0 {
                    let top = self.try_count - 1;
                    self.try_catches[top] = self.try_catches[top].join(state);
                } else {
                    self.run_defers(system, nodes, module, function, state)?;
                    self.record_leaks_on_exit(state, node, system, nodes)?;
                    self.exit = self.exit.join(state);
                }
                *state = RaiiState::dead();
                Ok(None)
            }
            b"drop" | b"drop-in-place" => {
                let target = self.walk_expr(system, nodes, module, function, state, a1)?;
                if let Some(idx) = target {
                    state.status[idx] = RELEASED;
                }
                Ok(None)
            }
            b"longjmp" | b"c/longjmp" | b"siglongjmp" | b"c/siglongjmp" => {
                self.walk_seq(system, nodes, module, function, state, a1)?;
                if self.quiet == 0 {
                    let at_span = span(system, nodes, node)?;
                    let mut i = 0;
                    while i < self.count {
                        if state.status[i] == OWNED && !self.resources[i].flagged {
                            self.resources[i].flagged = true;
                            let res = self.resources[i];
                            self.emit_longjmp_bypass(system, nodes, function, &res, at_span, node)?;
                        }
                        i += 1;
                    }
                }
                *state = RaiiState::dead();
                Ok(None)
            }
            b"lambda" => {
                let mut cur = a1;
                while cur != NO_NODE {
                    if let Some(s) = symbol(system, nodes, cur)?
                        && let Some(idx) = self.find_resource(&s)
                        && state.status[idx] == OWNED
                    {
                        state.status[idx] = ESCAPED;
                        if self.quiet == 0 && !self.resources[idx].flagged {
                            self.resources[idx].flagged = true;
                            let res = self.resources[idx];
                            let at_span = span(system, nodes, node)?;
                            self.emit_escaping_owner(
                                system, nodes, module, function, &res, at_span, node, None,
                            )?;
                        }
                    }
                    cur = next(system, nodes, cur)?;
                }
                Ok(None)
            }
            b"await" | b"co-await" | b"co-yield" | b"yield" => {
                self.walk_seq(system, nodes, module, function, state, a1)?;
                Ok(None)
            }
            b"unreachable" | b"trap" => {
                *state = RaiiState::dead();
                Ok(None)
            }
            b"loc" | b"sizeof" | b"alignof" | b"offsetof" | b"uninit" | b"asm" | b"asm-block"
            | b"break" | b"continue" => Ok(None),
            _ => self.walk_call(system, nodes, module, function, state, node, &h),
        }
    }

    fn walk_let(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        state: &mut RaiiState,
        node: u32,
    ) -> Result<Option<usize>, Error> {
        let bindings = child(system, nodes, node, 1)?;
        let body = next(system, nodes, bindings)?;
        let defer_base = self.defer_count;
        if is_vector(system, nodes, bindings)? {
            let mut b = get(system, nodes, bindings)?.first;
            while b != NO_NODE {
                let init = next(system, nodes, b)?;
                if init == NO_NODE {
                    break;
                }
                let (name_at, _) = binding_name(system, nodes, b)?;
                let var = match symbol(system, nodes, name_at)? {
                    Some(v) => v,
                    None => {
                        self.walk_expr(system, nodes, module, function, state, init)?;
                        b = next(system, nodes, init)?;
                        continue;
                    }
                };
                let mut type_node = NO_NODE;
                let mut pointee = ShortName::new();
                let mut rhs = init;
                if headed(system, nodes, init, b"the")? {
                    type_node = child(system, nodes, init, 1)?;
                    rhs = next(system, nodes, type_node)?;
                    if headed(system, nodes, type_node, b"ptr")? {
                        let inner = child(system, nodes, type_node, 1)?;
                        let mut pt = Text::new();
                        crate::source::canonical(system, nodes, inner, &mut pt)?;
                        if !pt.full
                            && let Some(sn) = ShortName::from(pt.get())
                        {
                            pointee = sn;
                        }
                    }
                }
                while headed(system, nodes, rhs, b"cast")?
                    || headed(system, nodes, rhs, b"cast.ptr")?
                    || headed(system, nodes, rhs, b"cast.static")?
                    || headed(system, nodes, rhs, b"cast.reinterpret")?
                {
                    rhs = child(system, nodes, rhs, 2)?;
                }
                if let Some((kind, dtor)) = self.is_acquire(system, nodes, module, rhs)? {
                    self.walk_acquire_args(system, nodes, module, function, state, rhs)?;
                    let mut res = Resource::empty();
                    res.var = var;
                    res.kind = kind;
                    res.destructor = dtor;
                    res.acquire_span = span(system, nodes, rhs)?;
                    res.acquire_node = rhs;
                    res.type_node = type_node;
                    res.pointee = pointee;
                    res.let_bound = true;
                    if let Some(idx) = self.add_resource(res) {
                        state.status[idx] = OWNED;
                    }
                } else {
                    let prev = self.walk_expr(system, nodes, module, function, state, init)?;
                    if let Some(idx) = prev {
                        self.resources[idx].aliased = true;
                    }
                }
                b = next(system, nodes, init)?;
            }
        }
        let ret = self.walk_seq(system, nodes, module, function, state, body)?;
        if !state.dead && self.defer_count > defer_base {
            let mut d = self.defer_count;
            while d > defer_base {
                d -= 1;
                let db = self.defers[d];
                self.walk_expr(system, nodes, module, function, state, db)?;
            }
        }
        self.defer_count = defer_base;
        Ok(ret)
    }

    fn walk_loop(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        state: &mut RaiiState,
        first: u32,
        has_cond: bool,
    ) -> Result<Option<usize>, Error> {
        let cond = if has_cond { first } else { NO_NODE };
        let body = if has_cond {
            next(system, nodes, first)?
        } else {
            first
        };
        let mut head_st = *state;
        let mut rounds = 0;
        self.quiet += 1;
        while rounds < ROUNDS {
            let mut s = head_st;
            if cond != NO_NODE {
                self.walk_expr(system, nodes, module, function, &mut s, cond)?;
            }
            self.walk_seq(system, nodes, module, function, &mut s, body)?;
            let next_st = head_st.join(&s);
            if next_st == head_st {
                break;
            }
            head_st = next_st;
            rounds += 1;
        }
        self.quiet -= 1;
        let mut s = head_st;
        if cond != NO_NODE {
            self.walk_expr(system, nodes, module, function, &mut s, cond)?;
        }
        self.walk_seq(system, nodes, module, function, &mut s, body)?;
        *state = head_st.join(&s);
        Ok(None)
    }

    fn walk_seq(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        state: &mut RaiiState,
        mut at: u32,
    ) -> Result<Option<usize>, Error> {
        let mut last = None;
        while at != NO_NODE && !state.dead {
            last = self.walk_expr(system, nodes, module, function, state, at)?;
            at = next(system, nodes, at)?;
        }
        Ok(last)
    }

    fn walk_set(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        state: &mut RaiiState,
        node: u32,
    ) -> Result<Option<usize>, Error> {
        let place = child(system, nodes, node, 1)?;
        let value = next(system, nodes, place)?;
        if let Some(ph) = head(system, nodes, place)?
            && (ph.is(b"index") || ph.is(b"deref"))
        {
            let target = child(system, nodes, place, 1)?;
            if let Some(s) = symbol(system, nodes, target)?
                && let Some(idx) = self.find_resource(&s)
            {
                self.resources[idx].written = true;
                if ph.is(b"index") {
                    self.resources[idx].indexed = true;
                }
            }
        }
        let val_res = self.walk_expr(system, nodes, module, function, state, value)?;
        if let Some(s) = symbol(system, nodes, place)? {
            if let Some(idx) = self.find_resource(&s) {
                if let Some((kind, dtor)) = self.is_acquire(system, nodes, module, value)? {
                    if (state.status[idx] == OWNED || state.status[idx] == MAYBE)
                        && self.quiet == 0
                        && !self.resources[idx].flagged
                    {
                        self.resources[idx].flagged = true;
                        let res = self.resources[idx];
                        let at_span = span(system, nodes, node)?;
                        self.emit_conditional_leak(
                            system,
                            nodes,
                            function,
                            &res,
                            at_span,
                            node,
                            state.status[idx] == MAYBE,
                        )?;
                    }
                    self.resources[idx].kind = kind;
                    self.resources[idx].destructor = dtor;
                    state.status[idx] = OWNED;
                } else {
                    self.resources[idx].aliased = true;
                }
                return Ok(None);
            }
            if let Some(idx) = val_res
                && state.status[idx] == OWNED
                && let Some(g) = module.member(system, &Name::new(), &s)?
            {
                if g.owned {
                    state.status[idx] = MOVED;
                } else {
                    state.status[idx] = ESCAPED;
                    if self.quiet == 0 && !self.resources[idx].flagged {
                        self.resources[idx].flagged = true;
                        let res = self.resources[idx];
                        let at_span = span(system, nodes, node)?;
                        self.emit_escaping_owner(
                            system,
                            nodes,
                            module,
                            function,
                            &res,
                            at_span,
                            node,
                            Some((Name::new(), s)),
                        )?;
                    }
                }
                return Ok(None);
            }
            return Ok(None);
        }
        self.walk_expr(system, nodes, module, function, state, place)?;
        if let Some(idx) = val_res
            && state.status[idx] == OWNED
        {
            let mut owned_field = false;
            let mut member_hint: Option<(Name, Name)> = None;
            if headed(system, nodes, place, b"field")? {
                let f_node = child(system, nodes, place, 2)?;
                if let Some(fname) = symbol(system, nodes, f_node)? {
                    let base = child(system, nodes, place, 1)?;
                    if let Some(owner) = field_owner(system, nodes, function, base)?
                        && let Some(m) = module.member(system, &owner, &fname)?
                    {
                        owned_field = m.owned;
                        member_hint = Some((owner, fname));
                    }
                }
            }
            if owned_field {
                state.status[idx] = MOVED;
            } else {
                state.status[idx] = ESCAPED;
                if self.quiet == 0 && !self.resources[idx].flagged {
                    self.resources[idx].flagged = true;
                    let res = self.resources[idx];
                    let at_span = span(system, nodes, node)?;
                    self.emit_escaping_owner(
                        system,
                        nodes,
                        module,
                        function,
                        &res,
                        at_span,
                        node,
                        member_hint,
                    )?;
                }
            }
        }
        Ok(None)
    }

    fn walk_switch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        state: &mut RaiiState,
        first: u32,
    ) -> Result<Option<usize>, Error> {
        self.walk_expr(system, nodes, module, function, state, first)?;
        let entry = *state;
        let mut clauses = next(system, nodes, first)?;
        if headed(system, nodes, clauses, b"begin")? && next(system, nodes, clauses)? == NO_NODE {
            clauses = child(system, nodes, clauses, 1)?;
        }
        let mut out = entry;
        let mut has_default = false;
        let mut at = clauses;
        while at != NO_NODE {
            let mut s = entry;
            if headed(system, nodes, at, b"default")? {
                has_default = true;
                let body = child(system, nodes, at, 1)?;
                self.walk_seq(system, nodes, module, function, &mut s, body)?;
            } else if headed(system, nodes, at, b"case")? {
                let body = child(system, nodes, at, 2)?;
                self.walk_seq(system, nodes, module, function, &mut s, body)?;
            } else if headed(system, nodes, at, b"case-range")? {
                let body = child(system, nodes, at, 3)?;
                self.walk_seq(system, nodes, module, function, &mut s, body)?;
            } else {
                self.walk_expr(system, nodes, module, function, &mut s, at)?;
            }
            out = if has_default && at == clauses {
                s
            } else {
                out.join(&s)
            };
            at = next(system, nodes, at)?;
        }
        if has_default {
            let mut combined = RaiiState::dead();
            let mut cur = clauses;
            while cur != NO_NODE {
                let mut s = entry;
                if headed(system, nodes, cur, b"default")? {
                    let body = child(system, nodes, cur, 1)?;
                    self.walk_seq(system, nodes, module, function, &mut s, body)?;
                } else if headed(system, nodes, cur, b"case")? {
                    let body = child(system, nodes, cur, 2)?;
                    self.walk_seq(system, nodes, module, function, &mut s, body)?;
                } else if headed(system, nodes, cur, b"case-range")? {
                    let body = child(system, nodes, cur, 3)?;
                    self.walk_seq(system, nodes, module, function, &mut s, body)?;
                }
                combined = combined.join(&s);
                cur = next(system, nodes, cur)?;
            }
            *state = combined;
        } else {
            *state = out;
        }
        Ok(None)
    }

    fn walk_tagbody(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        state: &mut RaiiState,
        first: u32,
    ) -> Result<Option<usize>, Error> {
        let base = self.tag_count;
        let mut at = first;
        while at != NO_NODE {
            if let Some(t) = symbol(system, nodes, at)?
                && self.tag_count < TAGS
            {
                self.tags[self.tag_count] = t;
                self.tag_states[self.tag_count] = RaiiState::dead();
                self.tag_count += 1;
            }
            at = next(system, nodes, at)?;
        }
        let entry = *state;
        let mut rounds = 0;
        self.quiet += 1;
        while rounds < ROUNDS {
            let before = self.tag_states;
            let mut s = entry;
            self.walk_tags_once(system, nodes, module, function, &mut s, first, base)?;
            if before == self.tag_states {
                break;
            }
            rounds += 1;
        }
        self.quiet -= 1;
        let mut s = entry;
        self.walk_tags_once(system, nodes, module, function, &mut s, first, base)?;
        self.tag_count = base;
        *state = s;
        Ok(None)
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_tags_once(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        s: &mut RaiiState,
        first: u32,
        base: usize,
    ) -> Result<(), Error> {
        let mut at = first;
        while at != NO_NODE {
            if let Some(t) = symbol(system, nodes, at)? {
                let mut i = base;
                while i < self.tag_count {
                    if self.tags[i] == t {
                        *s = s.join(&self.tag_states[i]);
                    }
                    i += 1;
                }
            } else {
                self.walk_expr(system, nodes, module, function, s, at)?;
            }
            at = next(system, nodes, at)?;
        }
        Ok(())
    }

    fn walk_try(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        function: &mut Function,
        state: &mut RaiiState,
        first: u32,
    ) -> Result<Option<usize>, Error> {
        let entry = *state;
        let pushed = self.try_count < TRIES;
        if pushed {
            self.try_catches[self.try_count] = RaiiState::dead();
            self.try_count += 1;
        }
        let mut normal = entry;
        let mut cur = first;
        let mut catch_nodes = [NO_NODE; 8];
        let mut catch_count = 0usize;
        let mut finally_node = NO_NODE;
        while cur != NO_NODE {
            if headed(system, nodes, cur, b"catch")? || headed(system, nodes, cur, b"catch-all")? {
                if catch_count < 8 {
                    catch_nodes[catch_count] = cur;
                    catch_count += 1;
                }
            } else if headed(system, nodes, cur, b"finally")? {
                finally_node = cur;
            } else {
                self.walk_expr(system, nodes, module, function, &mut normal, cur)?;
            }
            cur = next(system, nodes, cur)?;
        }
        let thrown = if pushed {
            self.try_count -= 1;
            self.try_catches[self.try_count]
        } else {
            entry
        };
        let mut out = normal;
        let mut c = 0;
        while c < catch_count {
            let mut cs = thrown.join(&entry);
            let mut cb = child(system, nodes, catch_nodes[c], 1)?;
            if is_vector(system, nodes, cb)? {
                cb = next(system, nodes, cb)?;
            }
            self.walk_seq(system, nodes, module, function, &mut cs, cb)?;
            out = out.join(&cs);
            c += 1;
        }
        if finally_node != NO_NODE {
            let fb = child(system, nodes, finally_node, 1)?;
            self.walk_seq(system, nodes, module, function, &mut out, fb)?;
        }
        *state = out;
        Ok(None)
    }
}

impl RaiiState {
    fn dead() -> RaiiState {
        let mut s = RaiiState::new();
        s.dead = true;
        s
    }

    fn join(&self, other: &RaiiState) -> RaiiState {
        if self.dead {
            return *other;
        }
        if other.dead {
            return *self;
        }
        let mut out = *self;
        let mut i = 0;
        while i < RESOURCES {
            let a = self.status[i];
            let b = other.status[i];
            out.status[i] = if a == b {
                a
            } else if a == ABSENT {
                b
            } else if b == ABSENT {
                a
            } else if a == ESCAPED || b == ESCAPED {
                ESCAPED
            } else if (a == RELEASED || a == MOVED) && (b == RELEASED || b == MOVED) {
                RELEASED
            } else {
                MAYBE
            };
            i += 1;
        }
        out
    }

    fn new() -> RaiiState {
        RaiiState {
            dead: false,
            status: [ABSENT; RESOURCES],
        }
    }
}

impl Resource {
    fn add_release(&mut self, node: u32) {
        let mut i = 0;
        while i < self.release_count {
            if self.release_nodes[i] == node {
                return;
            }
            i += 1;
        }
        if self.release_count < 8 {
            self.release_nodes[self.release_count] = node;
            self.release_count += 1;
        }
    }

    fn add_transfer(&mut self, node: u32) {
        let mut i = 0;
        while i < self.transfer_count {
            if self.transfer_nodes[i] == node {
                return;
            }
            i += 1;
        }
        if self.transfer_count < 8 {
            self.transfer_nodes[self.transfer_count] = node;
            self.transfer_count += 1;
        }
    }

    fn empty() -> Resource {
        Resource {
            var: Name::new(),
            kind: ResKind::unknown(),
            destructor: Name::new(),
            acquire_span: Span::new(0, Position::new(), 0),
            acquire_node: NO_NODE,
            type_node: NO_NODE,
            pointee: ShortName::new(),
            indexed: false,
            written: false,
            aliased: false,
            flagged: false,
            release_nodes: [NO_NODE; 8],
            release_count: 0,
            transfer_nodes: [NO_NODE; 8],
            transfer_count: 0,
            let_bound: false,
        }
    }
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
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

fn field_owner(
    system: &mut System,
    nodes: &mut Nodes,
    function: &Function,
    base: u32,
) -> Result<Option<Name>, Error> {
    let target = if headed(system, nodes, base, b"deref")? {
        child(system, nodes, base, 1)?
    } else {
        base
    };
    if let Some(s) = symbol(system, nodes, target)?
        && let Some(v) = function.find_var(&s)
    {
        let e = function.vars[v].ty.element;
        if !e.is_empty() {
            return Ok(Some(e.name()));
        }
    }
    Ok(None)
}

fn is_builtin_safe_call(w: &[u8]) -> bool {
    w.starts_with(b"add.")
        || w.starts_with(b"sub.")
        || w.starts_with(b"mul.")
        || w.starts_with(b"div")
        || w.starts_with(b"rem")
        || w.starts_with(b"shl.")
        || w.starts_with(b"shr.")
        || w.starts_with(b"sar.")
        || cap_common::text::words::one_of(
            w,
            &[
                b"and",
                b"or",
                b"xor",
                b"not",
                b"eq",
                b"ne",
                b"lt",
                b"le",
                b"gt",
                b"ge",
                b"neg",
                b"and-then",
                b"or-else",
                b"addr-of",
                b"borrow",
                b"borrow-mut",
                b"copy",
                b"field",
                b"len",
                b"slice-from-raw",
                b"ptr-offset",
                b"ptr-diff",
                b"cap-address",
                b"copy-bytes",
                b"copy-caps",
                b"make",
                b"some?",
                b"feature-present?",
            ],
        )
}

fn is_destructor_name(fname: &[u8], record: &[u8]) -> bool {
    let b = strip_prefix(fname);
    if b.starts_with(b"_ZN") && (contains_bytes(b, b"D1E") || contains_bytes(b, b"D2E")) {
        return contains_bytes(b, record);
    }
    if b.len() > record.len() && &b[..record.len()] == record {
        let rest = &b[record.len()..];
        return rest == b"-drop"
            || rest == b"_drop"
            || rest == b"-destroy"
            || rest == b"_destroy"
            || rest == b"-free"
            || rest == b"_free";
    }
    false
}

fn name_of(bytes: &[u8]) -> Name {
    match Name::from(bytes) {
        Some(n) => n,
        None => Name::new(),
    }
}

fn pointed_record(system: &mut System, nodes: &mut Nodes, t: u32) -> Result<Option<Name>, Error> {
    if t == NO_NODE {
        return Ok(None);
    }
    let h = match head(system, nodes, t)? {
        Some(h) => h,
        None => return Ok(None),
    };
    let inner = if h.is(b"ptr") || h.is(b"own") {
        child(system, nodes, t, 1)?
    } else if h.is(b"lease") {
        child(system, nodes, t, 2)?
    } else {
        return Ok(None);
    };
    symbol(system, nodes, inner)
}

fn strip_prefix(name: &[u8]) -> &[u8] {
    if name.len() > 2 && &name[..2] == b"c/" {
        return &name[2..];
    }
    if name.len() > 4 && &name[..4] == b"cxx/" {
        return &name[4..];
    }
    name
}
