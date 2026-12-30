// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::filter::Filter;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::node::Node;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::quote::Quote;
use cap_common::system::system::System;
use cap_common::target::requirement::Requirement;
use cap_common::target::target::Target;

use crate::analyze::declarations::CONSTANT;
use crate::analyze::declarations::Declarations;
use crate::analyze::declarations::FUNCTION;
use crate::analyze::declarations::GLOBAL;
use crate::analyze::declarations::IMPORTED;
use crate::analyze::declarations::MACRO;
use crate::analyze::declarations::MMIO;
use crate::analyze::declarations::TYPE;
use crate::analyze::declarations::Value;
use crate::analyze::locals::Locals;
use crate::analyze::passes::leases::Leases;
use crate::emit::capabilities::Capabilities;
use crate::emit::realisation::Realisation;
use crate::facts::Facts;
use crate::macroexpand::macroexpand::Macros;
use crate::report::Report;
use crate::shape::forms::Forms;
use crate::shape::message::Message;
use crate::shape::shape;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::Ty;
use crate::types::info::UNKNOWN;
use crate::types::types::NEVER;
use crate::types::types::Types;
use crate::types::types::UNIT;

use super::DEFINING;
use super::Kept;
use super::VALUE_NAMING;
use super::raw;
use super::text;

pub struct Check {
    pub target: Target,
    pub(super) guards: Locals,
    pub forms: Forms,
    pub declarations: Declarations,
    pub macros: Macros,
    pub(crate) edited: bool,
    pub(crate) locals: Locals,
    pub(super) module_seen: bool,
    pub(crate) own_module: u32,
    pub(crate) directory: [u8; 1024],
    pub(crate) directory_length: usize,
    pub types: Types,
    pub(crate) typed: Locals,
    pub(crate) result: Ty,
    pub(crate) partial_switch: u32,
    pub(crate) unsafe_depth: u32,
    pub(crate) atom_place: u32,
    pub(crate) whole_place: u32,
    pub leases: Leases,
    pub capabilities: Capabilities,
    pub realisation: Realisation,
    pub facts: Option<Facts>,
    pub(crate) parked_facts: Option<Facts>,
    pub inputs: crate::analyze::inputs::Inputs,
    pub scopes: crate::analyze::inputs::Scopes,
    pub links: crate::analyze::inputs::Links,
    pub aliases: crate::analyze::inputs::Aliases,
    pub(crate) spelled: cap_common::text::names::Names,
    pub(crate) deferred_imports: [(u32, u32, u32, bool); 64],
    pub(crate) deferred_imports_count: usize,
    pub(crate) deferring: bool,
    pub(crate) missing_own_type: bool,
    pub(crate) depth: u32,
    pub(crate) too_deep: bool,
    pub(crate) ghost_depth: u32,
    pub(crate) in_contract: bool,
    pub(crate) active_regions: [u32; 8],
    pub(crate) active_region_count: usize,
    pub(crate) current_contract: crate::analyze::declarations::Contract,
    pub(crate) provided: [(u32, [u8; NAME_BYTES], usize); 16],
    pub(crate) provided_count: usize,
    pub(crate) handled_fails: [u32; 16],
    pub(crate) handled_fails_count: usize,
    pub(crate) lowering: bool,
}

impl Check {
    pub(super) fn bind_local(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        index: u32,
        name: &[u8],
    ) -> Result<(), Error> {
        if !self.locals.bind(name) {
            let mut m = Message::new();
            m.put(b"a local's name is at most 64 bytes, and a function has at most 512 locals in scope");
            self.error(system, nodes, report, b"R010", index, &mut m)?;
        }
        Ok(())
    }

    pub(super) fn cond_expand(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
        kept: &mut Kept,
    ) -> Result<(), Error> {
        self.edited = true;
        let root = nodes.get(system, index)?;
        let mut clause = nodes.get(system, root.first)?.next;
        while clause != NO_NODE {
            let c = nodes.get(system, clause)?;
            let requirement = nodes.get(system, c.first)?;
            let chosen = if nodes.is(system, &requirement, b"else")? {
                true
            } else {
                match Requirement::holds(system, nodes, c.first, &self.target)? {
                    Some(b) => b,
                    None => {
                        report.error(system, nodes, b"E002", c.first, b"a requirement is a feature name, (and ...), (or ...), (not R) or (version MODULE OP \"VERSION\") with OP one of = != < <= > >=");
                        false
                    }
                }
            };
            if chosen {
                let mut at = requirement.next;
                while at != NO_NODE {
                    self.top(system, nodes, at, report, kept)?;
                    at = nodes.get(system, at)?.next;
                }
                return Ok(());
            }
            clause = c.next;
        }
        report.error(
            system,
            nodes,
            b"F001",
            index,
            b"no clause holds for this target, and there is no else clause",
        );
        Ok(())
    }

    pub(super) fn declare(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        kind: u8,
    ) -> Result<(), Error> {
        let node = nodes.get(system, index)?;
        let mut t = [0u8; NAME_BYTES];
        let n = text(system, nodes, &node, &mut t)?;
        let directory = self.directory;
        match self
            .declarations
            .add(system, &directory[..self.directory_length], &t[..n], kind)
        {
            Ok(()) => Ok(()),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub(super) fn declare_and_walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &[u8],
        index: u32,
        root: &Node,
        report: &mut Report,
    ) -> Result<(), Error> {
        let first = nodes.get(system, root.first)?;
        let name = first.next;
        match head {
            b"declare" | b"extern" => {
                self.declare(system, nodes, name, FUNCTION)?;
                self.note_requires(system, nodes, name)?;
                let _ = self.note_contract(system, nodes, name, head == b"extern")?;
                self.cheriot_attributes(system, nodes, name, report)?;
                self.signature(system, nodes, name, false, report)?;
            }
            b"defmacro" => {
                if let Some(f) = self.macros.define(system, nodes, index)? {
                    report.error(system, nodes, f.code, f.node, f.message.get());
                } else {
                    self.declare(system, nodes, name, MACRO)?;
                }
            }
            b"defmacro-rules" => {
                if let Some(f) = self.macros.define_rules(system, nodes, index)? {
                    report.error(system, nodes, f.code, f.node, f.message.get());
                } else {
                    self.declare(system, nodes, name, MACRO)?;
                }
            }
            b"record" | b"union" | b"enum" | b"variant" | b"deftype" => {
                self.declare(system, nodes, name, TYPE)?;
                self.define_type(system, nodes, head, index, report)?;
                if self.types.scope == 0 && self.deferred_imports_count > 0 {
                    self.drain_deferred_imports(system, report)?;
                }
            }
            b"declare-record" => {
                if let Some(mut f) = self.types.declare_record(system, nodes, name)? {
                    let code = f.code;
                    let at = f.node;
                    return self.error(system, nodes, report, code, at, &mut f.message);
                }
            }
            b"defalias" => {
                let attrs = nodes.get(system, name)?.next;
                let target = if attrs != NO_NODE
                    && crate::shape::shape::is_map(&nodes.get(system, attrs)?)
                {
                    nodes.get(system, attrs)?.next
                } else {
                    attrs
                };
                let tn = nodes.get(system, target)?;
                let mut t = [0u8; NAME_BYTES];
                let l = text(system, nodes, &tn, &mut t)?;
                let value = match self.declarations.value(system, &t[..l]) {
                    Ok(v) => v,
                    Err(e) => return Err(Error::Window(e)),
                };
                match value {
                    Some(v) if v.function => {
                        self.declare(system, nodes, name, FUNCTION)?;
                        let n = nodes.get(system, name)?;
                        let mut a = [0u8; NAME_BYTES];
                        let al = text(system, nodes, &n, &mut a)?;
                        self.set_value(system, &a[..al], &v)?;
                    }
                    _ => {
                        self.type_error(
                            system,
                            nodes,
                            report,
                            b"E003",
                            target,
                            &[b"`", &t[..l], b"` is not a function declared before this point; (defalias alias function)"],
                        )?;
                    }
                }
            }
            b"mmio-import" => {
                self.declare(system, nodes, name, MMIO)?;
                let t = nodes.get(system, name)?.next;
                let ty = self.read_type(system, nodes, t, report)?;
                self.value_of(system, nodes, name, ty, false)?;
            }
            b"import" => {
                let list = {
                    let t = crate::shape::shape::import_parts(system, nodes, name)?.0;
                    nodes.get(system, t)?
                };
                if !self.import_interface(system, nodes, name, report)? {
                    let mut at = list.first;
                    while at != NO_NODE {
                        self.declare(system, nodes, at, IMPORTED)?;
                        at = nodes.get(system, at)?.next;
                    }
                }
            }
            b"defconst" => {
                self.declare(system, nodes, name, CONSTANT)?;
                let t = nodes.get(system, name)?.next;
                let expr = nodes.get(system, t)?.next;
                if self.types.scope > 0 {
                    let want = self.read_type(system, nodes, t, report)?;
                    self.value_of(system, nodes, name, want, false)?;
                } else {
                    self.walk(system, nodes, expr, report)?;
                    let t = nodes.get(system, name)?.next;
                    let expr = nodes.get(system, t)?.next;
                    self.typed_value(system, nodes, name, t, expr, report)?;
                }
                let t = nodes.get(system, name)?.next;
                let expr = nodes.get(system, t)?.next;
                let mut folded = self.amount(system, nodes, expr)?;
                if folded.is_none() && expr != NO_NODE {
                    let ev = nodes.get(system, expr)?;
                    if ev.kind == Kind::Symbol {
                        let mut ew = [0u8; NAME_BYTES];
                        let ewl = text(system, nodes, &ev, &mut ew)?;
                        if let Some((_, Some(v))) = self.types.enum_case(system, &ew[..ewl])?
                            && v >= 0
                        {
                            folded = Some(v as u128);
                        }
                    }
                }
                if let Some(v) = folded
                    && v <= u64::MAX as u128
                {
                    let n = nodes.get(system, name)?;
                    let mut w = [0u8; NAME_BYTES];
                    let wl = text(system, nodes, &n, &mut w)?;
                    self.types.set_constant_in(system, 0, &w[..wl], v as u64)?;
                    if self.types.scope == 0 && self.deferred_imports_count > 0 {
                        self.drain_deferred_imports(system, report)?;
                    }
                }
            }
            b"defglobal" => {
                self.declare(system, nodes, name, GLOBAL)?;
                let attrs = nodes.get(system, name)?.next;
                self.note_frozen(system, nodes, name, attrs)?;
                self.cheriot_attributes(system, nodes, name, report)?;
                self.note_import(system, nodes, name, attrs, report)?;
                let external = crate::shape::shape::is_extern_def(system, nodes, index)?;
                let ty = nodes.get(system, attrs)?.next;
                let init = nodes.get(system, ty)?.next;
                if init == NO_NODE || self.types.scope > 0 {
                    let want = self.read_type(system, nodes, ty, report)?;
                    self.value_of(system, nodes, name, want, external)?;
                } else {
                    let want = self.read_type(system, nodes, ty, report)?;
                    self.value_of(system, nodes, name, want, external)?;
                    self.walk(system, nodes, init, report)?;
                    let init = nodes.get(system, ty)?.next;
                    let have = self.type_of(system, nodes, init, report)?;
                    self.expect(system, nodes, init, have, want, report)?;
                }
                if let crate::types::types::Parsed::Type(t) = self.types.parse(system, nodes, ty)? {
                    self.no_label(system, nodes, ty, t, report)?;
                }
            }
            b"defn" => {
                self.declare(system, nodes, name, FUNCTION)?;
                let guard_mark = self.guards.mark();
                let mut feature = [0u8; 32];
                let fl = self.note_requires(system, nodes, name)?;
                let fn_contract = self.note_contract(system, nodes, name, false)?;
                self.cheriot_attributes(system, nodes, name, report)?;
                let mut fn_name = [0u8; NAME_BYTES];
                let fn_len = {
                    let n = nodes.get(system, name)?;
                    text(system, nodes, &n, &mut fn_name)?
                };
                if !self.inputs.matches_only(&fn_name[..fn_len]) {
                    self.guards.leave(guard_mark);
                    let _ = self.signature(system, nodes, name, false, report)?;
                    return Ok(());
                }
                if fl > 0 {
                    let k =
                        match self
                            .declarations
                            .requires(system, &fn_name[..fn_len], &mut feature)
                        {
                            Ok(k) => k,
                            Err(e) => return Err(Error::Window(e)),
                        };
                    self.guards.bind(&feature[..k]);
                }
                let attrs = nodes.get(system, name)?.next;
                let prev_contract = self.current_contract;
                self.current_contract = fn_contract;
                let prev_providers = self.push_providers_from_attrs(system, nodes, attrs, None)?;
                let params = nodes.get(system, attrs)?.next;
                let mark = self.locals.mark();
                let list = nodes.get(system, params)?;
                let mut at = list.first;
                while at != NO_NODE {
                    let pn = nodes.get(system, at)?;
                    let mut t = [0u8; NAME_BYTES];
                    let n = text(system, nodes, &pn, &mut t)?;
                    self.bind_local(system, nodes, report, at, &t[..n])?;
                    at = shape::next_field(system, nodes, at)?;
                }
                let result = nodes.get(system, params)?.next;
                let mut body = nodes.get(system, result)?.next;
                while body != NO_NODE {
                    self.walk(system, nodes, body, report)?;
                    body = nodes.get(system, body)?.next;
                }
                self.locals.leave(mark);
                self.guards.leave(guard_mark);
                let typed_mark = self.typed.mark();
                let errors = report.errors;
                self.leases.clear_types();
                self.result = self.signature(system, nodes, name, true, report)?;
                self.check_defn_contracts(system, nodes, attrs, report)?;
                let mut at = nodes.get(system, result)?.next;
                let mut last = UNIT;
                let mut last_index = NO_NODE;
                while at != NO_NODE {
                    last = self.type_of(system, nodes, at, report)?;
                    last_index = at;
                    at = nodes.get(system, at)?.next;
                }
                let want = self.result;
                let tail_switch =
                    last == UNIT && last_index != NO_NODE && self.partial_switch == last_index;
                if last_index != NO_NODE
                    && want != UNIT
                    && (last != UNIT || tail_switch)
                    && last != NEVER
                {
                    self.expect(system, nodes, last_index, last, want, report)?;
                }
                self.typed.leave(typed_mark);
                self.provided_count = prev_providers;
                self.current_contract = prev_contract;
                if report.errors == errors && !self.too_deep {
                    let result_ty = self.result;
                    self.lease_check(system, nodes, index, result_ty, report)?;
                }
                self.result = UNKNOWN;
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn declared(&mut self, system: &mut System, h: &[u8]) -> Result<bool, Error> {
        match self.declarations.find(system, h) {
            Ok(k) => Ok(k.is_some()),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub(crate) fn deeper(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> bool {
        if self.depth >= shape::NESTING {
            if !self.too_deep {
                self.too_deep = true;
                report.error(
                    system,
                    nodes,
                    b"R010",
                    index,
                    b"expressions nested deeper than 512 levels after macro expansion",
                );
            }
            return false;
        }
        self.depth += 1;
        true
    }

    pub(super) fn define_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &[u8],
        index: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        let fault = match head {
            b"record" => self.types.record(system, nodes, index, false)?,
            b"union" => self.types.record(system, nodes, index, true)?,
            b"enum" => self.types.enumeration(system, nodes, index)?,
            b"variant" => self.types.variant(system, nodes, index)?,
            _ => self.types.alias(system, nodes, index)?,
        };
        if let Some(mut f) = fault {
            let code = f.code;
            let at = f.node;
            return self.error(system, nodes, report, code, at, &mut f.message);
        }
        if head == b"deftype" {
            return Ok(());
        }
        let root = nodes.get(system, index)?;
        let name = nodes.get(system, root.first)?.next;
        let n = nodes.get(system, name)?;
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &n, &mut t)?;
        let ty = match self.types.user(system, &t[..l])? {
            Some(ty) => ty,
            None => return Ok(()),
        };
        if self.types.scope == 0 && cap_common::lisp::shape::is_private(system, nodes, n.next)? {
            self.types
                .set_user_in(system, crate::analyze::inputs::PRIVATE, &t[..l], ty)?;
        }
        let info = self.types.info(system, ty)?;
        let attrs = n.next;
        self.add_attribute(system, nodes, attrs, b":size", info.size)?;
        self.add_attribute(system, nodes, attrs, b":alignment", info.align)?;
        if head != b"record" {
            return Ok(());
        }
        let fields = nodes.get(system, attrs)?.next;
        let mut at = nodes.get(system, fields)?.first;
        let mut i = 0;
        while at != NO_NODE && i < info.fields as u64 {
            let f = self.types.field(system, info.first + i)?;
            let ty = nodes.get(system, at)?.next;
            let field_attrs = nodes.get(system, ty)?.next;
            if !f.ghost && field_attrs != NO_NODE && shape::is_map(&nodes.get(system, field_attrs)?)
            {
                if f.bitfield {
                    self.add_attribute(system, nodes, field_attrs, b":bit", f.offset)?;
                } else {
                    self.add_attribute(system, nodes, field_attrs, b":offset", f.offset / 8)?;
                }
            }
            at = shape::next_field(system, nodes, at)?;
            i += 1;
        }
        if self.types.scope == 0 {
            self.check_record_contracts(system, nodes, ty, attrs, report)?;
        }
        Ok(())
    }

    pub(crate) fn error(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        code: &[u8],
        index: u32,
        message: &mut Message,
    ) -> Result<(), Error> {
        self.macros.chain(system, index, message)?;
        report.error(system, nodes, code, index, message.get());
        Ok(())
    }

    pub fn form(
        &mut self,
        system: &mut System,
        filter: &mut Filter,
        report: &mut Report,
    ) -> Result<bool, Error> {
        self.macros.clear();
        self.edited = false;
        self.too_deep = false;
        let nodes = &mut filter.nodes;
        let root = nodes.get(system, 0)?;
        let mut head_text = [0u8; NAME_BYTES];
        let mut head_length = 0;
        if root.kind == Kind::List && root.first != NO_NODE {
            let head = nodes.get(system, root.first)?;
            if head.kind == Kind::Symbol {
                head_length = text(system, nodes, &head, &mut head_text)?;
            }
        }
        let head = &head_text[..head_length];
        if !self.module_seen {
            self.module_seen = true;
            if head != b"ns" {
                if let Some(new) = crate::shape::forms::renamed(head) {
                    let mut m = crate::shape::forms::renamed_message(head, new);
                    m.put(b": (ns name {attrs})");
                    report.error(system, nodes, b"E002", 0, m.get());
                    return Ok(false);
                }
                if head == b"label" || (!head.is_empty() && head[0] == b'.') {
                    report.error(
                        system,
                        nodes,
                        b"E008",
                        0,
                        b"this is assembly LISP; `cap-lisp check` reads LISP source",
                    );
                    return Ok(false);
                }
                report.error(
                    system,
                    nodes,
                    b"E001",
                    0,
                    b"the first form must be (ns name {attrs})",
                );
            } else {
                if let Some(stage) = self.stage(system, nodes)? {
                    let mut m = Message::new();
                    m.put(b"this is ")
                        .put(stage.get())
                        .put(b" LISP; `cap-lisp check` reads LISP source");
                    report.error(system, nodes, b"E008", 0, m.get());
                    return Ok(false);
                }
                let form = match self.forms.form(b"ns") {
                    Some(f) => f,
                    None => return Err(Error::BadToken),
                };
                if let Some(bad) = self.forms.check(system, nodes, form, 0)? {
                    report.error(system, nodes, b"E002", bad.node, bad.message.get());
                    filter.write(system)?;
                    return Ok(true);
                }
                let name = nodes.get(system, root.first)?.next;
                self.note_own_module(system, nodes, name)?;
                self.write_module(system, filter, b"checked")?;
                return Ok(true);
            }
        }
        if head == b"loc" && root.children >= 2 {
            let next_id = nodes.get(system, root.first)?.next;
            let file_node = nodes.get(system, next_id)?;
            if file_node.kind == Kind::Text {
                let mut fb = [0u8; crate::analyze::inputs::PATH];
                let fl = nodes.text(system, &file_node, &mut fb)?;
                let fl = fl.min(fb.len());
                self.inputs.set_loc(&fb[..fl]);
            }
        }
        let mut kept = Kept::new();
        self.top(system, nodes, 0, report, &mut kept)?;
        if kept.count == 1 && kept.list[0] == 0 {
            if self.edited {
                self.write_tree(system, filter)?;
            } else {
                filter.write(system)?;
            }
            return Ok(true);
        }
        let nodes = &mut filter.nodes;
        let root = nodes.get(system, 0)?;
        let mut at = nodes.origin;
        while at < root.start.offset {
            let b = nodes.source_byte(system, at)?;
            raw(system, &mut filter.output, &[b])?;
            at += 1;
        }
        let mut i = 0;
        while i < kept.count {
            if i > 0 {
                raw(system, &mut filter.output, b"\n")?;
            }
            filter
                .printer
                .datum(system, nodes, kept.list[i], &mut filter.output)?;
            i += 1;
        }
        Ok(true)
    }

    pub(super) fn has_safety(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        attrs: &Node,
    ) -> Result<bool, Error> {
        if !shape::is_map(attrs) {
            return Ok(false);
        }
        let mut at = attrs.first;
        while at != NO_NODE {
            let k = nodes.get(system, at)?;
            if k.next == NO_NODE {
                return Ok(false);
            }
            if nodes.is(system, &k, b":safety")? {
                let v = nodes.get(system, k.next)?;
                return Ok(v.kind == Kind::Text && v.text_length > 0);
            }
            at = shape::next_pair(system, nodes, at)?;
        }
        Ok(false)
    }

    pub(super) fn keep(
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        kept: &mut Kept,
        index: u32,
    ) {
        if !kept.add(index) && !kept.full {
            kept.full = true;
            report.error(
                system,
                nodes,
                b"R010",
                index,
                b"a cond-expand keeps at most 256 top-level forms",
            );
        }
    }

    pub fn new(system: &mut System, directory: &[u8], target: Target) -> Result<Check, Error> {
        let forms = Forms::new(system, directory)?;
        let declarations = match Declarations::new(system, directory, 2) {
            Ok(d) => d,
            Err(e) => return Err(Error::Window(e)),
        };
        let macros = Macros::new(
            system,
            directory,
            cap_common::lisp::limits::Limits::new().expansion,
        )?;
        let types = Types::new(system, directory, &target)?;
        let capabilities = Capabilities::new(system, directory)?;
        let realisation = Realisation::of(target.capabilities);
        let mut c = Check {
            capabilities,
            realisation,
            types,
            typed: Locals::new(),
            result: UNKNOWN,
            partial_switch: NO_NODE,
            unsafe_depth: 0,
            atom_place: NO_NODE,
            whole_place: NO_NODE,
            leases: Leases::new(system, directory)?,
            facts: None,
            parked_facts: None,
            target,
            guards: Locals::new(),
            forms,
            declarations,
            macros,
            edited: false,
            locals: Locals::new(),
            module_seen: false,
            own_module: crate::analyze::inputs::NO_SPELLING,
            directory: [0; 1024],
            directory_length: 0,
            inputs: crate::analyze::inputs::Inputs::new(),
            scopes: crate::analyze::inputs::Scopes::new(system, directory)?,
            links: crate::analyze::inputs::Links::new(),
            aliases: crate::analyze::inputs::Aliases::new(),
            spelled: cap_common::text::names::Names::new(system, directory, 2)
                .map_err(Error::Window)?,
            deferred_imports: [(0, 0, 0, false); 64],
            deferred_imports_count: 0,
            deferring: false,
            missing_own_type: false,
            depth: 0,
            too_deep: false,
            ghost_depth: 0,
            in_contract: false,
            active_regions: [0; 8],
            active_region_count: 0,
            current_contract: crate::analyze::declarations::Contract::empty(),
            provided: [(0, [0; NAME_BYTES], 0); 16],
            provided_count: 0,
            handled_fails: [0; 16],
            handled_fails_count: 0,
            lowering: false,
        };
        let n = if directory.len() > 1024 {
            1024
        } else {
            directory.len()
        };
        c.directory[..n].copy_from_slice(&directory[..n]);
        c.directory_length = n;
        Ok(c)
    }

    pub(super) fn note_requires(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
    ) -> Result<usize, Error> {
        let attrs_index = nodes.get(system, name)?.next;
        {
            {
                let mut t = [0u8; NAME_BYTES];
                if let Some(fl) =
                    shape::attr_text(system, nodes, attrs_index, b":requires", &mut t)?
                {
                    let n = nodes.get(system, name)?;
                    let mut w = [0u8; NAME_BYTES];
                    let wl = text(system, nodes, &n, &mut w)?;
                    let directory = self.directory;
                    if let Err(e) = self.declarations.set_requires(
                        system,
                        &directory[..self.directory_length],
                        &w[..wl],
                        &t[..fl],
                    ) {
                        return Err(Error::Window(e));
                    }
                    return Ok(fl);
                }
            }
        }
        Ok(0)
    }

    pub(super) fn operator(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        h: &[u8],
        head: &Node,
        report: &mut Report,
    ) -> Result<(), Error> {
        match h {
            b"let" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let bindings = nodes.get(system, head.next)?;
                let mark = self.locals.mark();
                if shape::is_vector(&bindings) {
                    let mut at = bindings.first;
                    while at != NO_NODE {
                        let n = nodes.get(system, at)?;
                        if n.next == NO_NODE {
                            break;
                        }
                        self.walk(system, nodes, n.next, report)?;
                        let (name_at, _, _) = shape::binding_name_any(system, nodes, at)?;
                        let name = nodes.get(system, name_at)?;
                        let mut t = [0u8; NAME_BYTES];
                        let l = text(system, nodes, &name, &mut t)?;
                        self.bind_local(system, nodes, report, at, &t[..l])?;
                        at = shape::next_pair(system, nodes, at)?;
                    }
                }
                self.walk_from(system, nodes, bindings.next, report)?;
                self.locals.leave(mark);
                Ok(())
            }
            b"the" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let ty = nodes.get(system, head.next)?;
                if ty.next != NO_NODE {
                    self.walk(system, nodes, ty.next, report)?;
                }
                Ok(())
            }
            b"field" => {
                if head.next != NO_NODE {
                    self.walk(system, nodes, head.next, report)?;
                }
                Ok(())
            }
            b"go" | b"asm" | b"sizeof" | b"alignof" | b"offsetof" => Ok(()),
            b"label-address" | b"return-address" => Ok(()),
            b"swap!" | b"swap-vals!" | b"vswap!" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                self.walk(system, nodes, head.next, report)?;
                let f = nodes.get(system, head.next)?.next;
                if f == NO_NODE {
                    return Ok(());
                }
                let rest = nodes.get(system, f)?.next;
                self.walk_from(system, nodes, rest, report)
            }
            b"make" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let record = match self.types.parse(system, nodes, head.next)? {
                    crate::types::types::Parsed::Type(t) => {
                        self.types.info(system, t)?.shape == crate::types::info::Shape::Record
                    }
                    crate::types::types::Parsed::Bad(_) => false,
                };
                let mut at = nodes.get(system, head.next)?.next;
                while at != NO_NODE {
                    let p = nodes.get(system, at)?;
                    if record && !shape::is_map(&p) {
                        at = p.next;
                        continue;
                    }
                    if record {
                        let mut key = p.first;
                        while key != NO_NODE {
                            let value = nodes.get(system, key)?.next;
                            if value != NO_NODE {
                                self.walk(system, nodes, value, report)?;
                            }
                            key = shape::next_pair(system, nodes, key)?;
                        }
                    } else {
                        self.walk(system, nodes, at, report)?;
                    }
                    at = p.next;
                }
                Ok(())
            }
            b"if-some" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let b = nodes.get(system, head.next)?;
                let mark = self.locals.mark();
                if shape::is_vector(&b) && b.children == 2 {
                    self.walk(system, nodes, b.last, report)?;
                    let n = nodes.get(system, b.first)?;
                    let mut t = [0u8; NAME_BYTES];
                    let l = text(system, nodes, &n, &mut t)?;
                    self.bind_local(system, nodes, report, b.first, &t[..l])?;
                }
                if b.next == NO_NODE {
                    self.locals.leave(mark);
                    return Ok(());
                }
                self.walk(system, nodes, b.next, report)?;
                self.locals.leave(mark);
                let then = nodes.get(system, b.next)?;
                self.walk_from(system, nodes, then.next, report)
            }
            b"if" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let condition = nodes.get(system, head.next)?;
                self.walk(system, nodes, head.next, report)?;
                let mut feature = [0u8; NAME_BYTES];
                let mut fl = 0;
                if condition.kind == Kind::List && condition.children == 2 {
                    let h2 = nodes.get(system, condition.first)?;
                    if nodes.is(system, &h2, b"feature-present?")? {
                        let f = nodes.get(system, h2.next)?;
                        fl = text(system, nodes, &f, &mut feature)?;
                    }
                }
                if condition.next == NO_NODE {
                    return Ok(());
                }
                let mark = self.guards.mark();
                if fl > 0 {
                    self.guards.bind(&feature[..fl]);
                }
                self.walk(system, nodes, condition.next, report)?;
                self.guards.leave(mark);
                let then = nodes.get(system, condition.next)?;
                self.walk_from(system, nodes, then.next, report)
            }
            b"with-region" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let body = nodes.get(system, head.next)?.next;
                self.walk_from(system, nodes, body, report)
            }
            b"region-alloc" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let ty = nodes.get(system, head.next)?.next;
                if ty == NO_NODE {
                    return Ok(());
                }
                let init = nodes.get(system, ty)?.next;
                self.walk_from(system, nodes, init, report)
            }
            b"ghost" | b"old" | b"new" => self.walk_from(system, nodes, head.next, report),
            b"with-provider" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let saved = self.push_providers_node(system, nodes, head.next, None)?;
                let body = nodes.get(system, head.next)?.next;
                let r = self.walk_from(system, nodes, body, report);
                self.provided_count = saved;
                r
            }
            b"fail" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let rest = nodes.get(system, head.next)?.next;
                self.walk_from(system, nodes, rest, report)
            }
            b"handle" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let clauses = nodes.get(system, head.next)?;
                if shape::is_vector(&clauses) || shape::is_map(&clauses) {
                    let mut at = clauses.first;
                    while at != NO_NODE {
                        let handler = nodes.get(system, at)?.next;
                        if handler != NO_NODE {
                            self.walk(system, nodes, handler, report)?;
                        }
                        at = shape::next_pair(system, nodes, at)?;
                    }
                }
                self.walk_from(system, nodes, clauses.next, report)
            }
            b"spawn" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let rest = nodes.get(system, head.next)?.next;
                self.walk_from(system, nodes, rest, report)
            }
            b"try" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let body = nodes.get(system, head.next)?;
                self.walk(system, nodes, head.next, report)?;
                let mut clause = body.next;
                while clause != NO_NODE {
                    let cn = nodes.get(system, clause)?;
                    if cn.kind == Kind::List && cn.first != NO_NODE {
                        let ch = nodes.get(system, cn.first)?;
                        let mut ct = [0u8; NAME_BYTES];
                        let cl = text(system, nodes, &ch, &mut ct)?;
                        match &ct[..cl] {
                            b"catch" => {
                                if ch.next != NO_NODE {
                                    let bnd = nodes.get(system, ch.next)?;
                                    let mark = self.locals.mark();
                                    if shape::is_vector(&bnd) && bnd.first != NO_NODE {
                                        let vn = nodes.get(system, bnd.first)?;
                                        let mut vt = [0u8; NAME_BYTES];
                                        let vl = text(system, nodes, &vn, &mut vt)?;
                                        self.bind_local(
                                            system,
                                            nodes,
                                            report,
                                            bnd.first,
                                            &vt[..vl],
                                        )?;
                                        self.walk_from(system, nodes, bnd.next, report)?;
                                    } else {
                                        self.walk_from(system, nodes, ch.next, report)?;
                                    }
                                    self.locals.leave(mark);
                                }
                            }
                            b"catch-all" | b"finally" => {
                                self.walk_from(system, nodes, ch.next, report)?;
                            }
                            _ => self.walk(system, nodes, clause, report)?,
                        }
                    } else {
                        self.walk(system, nodes, clause, report)?;
                    }
                    clause = cn.next;
                }
                Ok(())
            }
            b"typeid" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let arg = nodes.get(system, head.next)?;
                let is_local = if arg.kind == Kind::Symbol {
                    let mut t = [0u8; NAME_BYTES];
                    let l = text(system, nodes, &arg, &mut t)?;
                    self.locals.has(&t[..l])
                } else {
                    false
                };
                if !is_local
                    && let crate::types::types::Parsed::Type(_) =
                        self.types.parse(system, nodes, head.next)?
                {
                    return Ok(());
                }
                self.walk_from(system, nodes, head.next, report)
            }
            b"unsafe" => {
                if head.next == NO_NODE {
                    return Ok(());
                }
                let attrs = nodes.get(system, head.next)?;
                if !self.has_safety(system, nodes, &attrs)? {
                    let mut m = Message::new();
                    m.put(b"say why this is correct: (unsafe {:safety \"reason\"} ...)");
                    self.error(system, nodes, report, b"E007", head.next, &mut m)?;
                }
                self.walk_from(system, nodes, attrs.next, report)
            }
            _ => self.walk_from(system, nodes, head.next, report),
        }
    }

    pub(super) fn stage(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<crate::shape::word::Word>, Error> {
        let attrs = match nodes.child(system, 0, 2)? {
            Some(a) => a,
            None => return Ok(None),
        };
        let mut t = [0u8; NAME_BYTES];
        match shape::attr_text(system, nodes, attrs, b":stage", &mut t)? {
            Some(n) => Ok(crate::shape::word::Word::new(&t[..n])),
            None => Ok(None),
        }
    }

    pub(crate) fn top(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
        kept: &mut Kept,
    ) -> Result<(), Error> {
        if index == 0 && self.types.scope == 0 && self.inputs.has_interfaces() {
            self.prefetch(system, nodes, 0, 0, report)?;
        }
        let root = nodes.get(system, index)?;
        let mut head_text = [0u8; NAME_BYTES];
        let mut head_length = 0;
        if root.kind == Kind::List && root.first != NO_NODE {
            let head = nodes.get(system, root.first)?;
            if head.kind == Kind::Symbol {
                head_length = text(system, nodes, &head, &mut head_text)?;
            }
        }
        let head = &head_text[..head_length];
        if head == b"ns" {
            report.error(
                system,
                nodes,
                b"E001",
                index,
                b"a file has one ns form, and it comes first",
            );
            Check::keep(system, nodes, report, kept, index);
            return Ok(());
        }
        let mut head = head;
        let mut form_name = head;
        if head == b"def" {
            crate::shape::shape::normalise_def(system, nodes, index)?;
            if nodes.get(system, index)?.value & 1 != 0 {
                head = b"defconst";
                form_name = b"def-const";
            } else {
                head = b"defglobal";
                if crate::shape::shape::is_extern_def(system, nodes, index)? {
                    form_name = b"def-extern";
                }
            }
        }
        let form = match self.forms.form(form_name) {
            Some(f) => f,
            None => {
                let mut m = Message::new();
                if let Some(new) = crate::shape::forms::renamed(head) {
                    m = crate::shape::forms::renamed_message(head, new);
                } else if head.is_empty() {
                    m.put(b"a top-level form is a list headed by a form name");
                } else {
                    m.put(b"`")
                        .put(head)
                        .put(b"` is not a top-level form (draft section 4.2)");
                }
                report.error(system, nodes, b"E002", index, m.get());
                Check::keep(system, nodes, report, kept, index);
                return Ok(());
            }
        };
        if self.facts.is_some() {
            self.top_facts(system, nodes, index, head)?;
        }
        if let Some(bad) = self.forms.check(system, nodes, form, index)? {
            report.error(system, nodes, b"E002", bad.node, bad.message.get());
            Check::keep(system, nodes, report, kept, index);
            return Ok(());
        }
        if head == b"cond-expand" {
            return self.cond_expand(system, nodes, index, report, kept);
        }
        if head == b"namespace"
            || head == b"template"
            || head == b"using"
            || head == b"using-namespace"
            || head == b"using-enum"
            || head == b"namespace-alias"
            || head == b"reexport"
            || head == b"concept"
        {
            self.edited = true;
            return Ok(());
        }
        if head == b"declare-type" {
            let name_at = nodes.get(system, root.first)?.next;
            self.declare(system, nodes, name_at, TYPE)?;
            if let Some(mut f) = self.types.declare_record(system, nodes, name_at)? {
                let code = f.code;
                let at = f.node;
                self.error(system, nodes, report, code, at, &mut f.message)?;
            }
            Check::keep(system, nodes, report, kept, index);
            return Ok(());
        }
        if head == b"static-assert" {
            let cond = nodes.get(system, root.first)?.next;
            if cond != NO_NODE {
                let cn = nodes.get(system, cond)?;
                if cn.kind == Kind::Symbol && nodes.is(system, &cn, b"false")? {
                    let mut m = Message::new();
                    m.put(b"static-assert failed");
                    report.error(system, nodes, b"E005", cond, m.get());
                }
            }
            self.edited = true;
            return Ok(());
        }
        if head == b"trait"
            || head == b"impl"
            || head == b"vtable"
            || head == b"rtti-info"
            || head == b"asm-section"
        {
            Check::keep(system, nodes, report, kept, index);
            return Ok(());
        }
        if VALUE_NAMING.contains(&head) {
            let name_at = nodes.get(system, root.first)?.next;
            let n = nodes.get(system, name_at)?;
            let mut t = [0u8; NAME_BYTES];
            let l = text(system, nodes, &n, &mut t)?;
            let group = self.forms.expression(&t[..l]);
            let extended = cap_common::text::words::one_of(
                &t[..l],
                &[
                    b"abs", b"min", b"max", b"select", b"clz", b"ctz", b"popcnt", b"bswap",
                    b"bitrev", b"rotl", b"rotr",
                ],
            );
            if n.kind == Kind::Symbol
                && ((group.is_some() && group != Some(b"generic") && !extended)
                    || self.forms.form(&t[..l]).is_some())
            {
                let mut m = Message::new();
                m.put(b"`").put(&t[..l]).put(
                    b"` is a built-in form, so its uses would mean that form; name it otherwise",
                );
                report.error(system, nodes, b"E002", name_at, m.get());
                Check::keep(system, nodes, report, kept, index);
                return Ok(());
            }
        }
        self.declare_and_walk(system, nodes, head, index, &root, report)?;
        Check::keep(system, nodes, report, kept, index);
        Ok(())
    }

    pub(super) fn type_head(h: &[u8]) -> bool {
        cap_common::lisp::forms::is_type_constructor(h)
    }

    pub(super) fn typed_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
        ty_index: u32,
        value: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        let want = self.read_type(system, nodes, ty_index, report)?;
        let have = self.type_of(system, nodes, value, report)?;
        self.expect(system, nodes, value, have, want, report)?;
        self.value_of(system, nodes, name, want, false)
    }

    pub(super) fn value_of(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: u32,
        ty: Ty,
        external: bool,
    ) -> Result<(), Error> {
        let n = nodes.get(system, name)?;
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &n, &mut t)?;
        let value = Value {
            ty,
            params: 0,
            first: 0,
            function: false,
            variadic: false,
            external,
        };
        self.set_value(system, &t[..l], &value)
    }

    pub(crate) fn walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        if !self.deeper(system, nodes, index, report) {
            return Ok(());
        }
        let r = self.walk_node(system, nodes, index, report);
        self.depth -= 1;
        r
    }

    pub(super) fn walk_from(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        let mut at = index;
        while at != NO_NODE {
            self.walk(system, nodes, at, report)?;
            at = nodes.get(system, at)?.next;
        }
        Ok(())
    }

    pub(super) fn walk_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> Result<(), Error> {
        let node = nodes.get(system, index)?;
        if node.kind != Kind::List || node.first == NO_NODE || node.quote == Quote::Quote {
            return Ok(());
        }
        let meta = cap_common::lisp::shape::form_meta_wrapper(system, nodes, index)?;
        if meta != NO_NODE {
            if !cap_common::lisp::shape::meta_keys_kept(system, nodes, meta, false)? {
                let mut m = Message::new();
                m.put(b"form metadata keys are namespaced: a front end's (`:c/...`, `:cpp/...`, `:rust/...`) or a neutral one lowering reads (`:atom/call`)");
                return self.error(system, nodes, report, b"E002", meta, &mut m);
            }
            let form = cap_common::lisp::shape::fold_form_meta(system, nodes, index)?;
            if form == index {
                return Ok(());
            }
            return self.walk_node(system, nodes, form, report);
        }
        let head = nodes.get(system, node.first)?;
        if head.kind != Kind::Symbol {
            return self.walk_from(system, nodes, node.first, report);
        }
        let mut t = [0u8; NAME_BYTES];
        let n = text(system, nodes, &head, &mut t)?;
        let h = &t[..n];
        if h.is_empty() || h[0] == b':' || h == b"loc" || Check::type_head(h) {
            return Ok(());
        }
        if h == b"using" || h == b"using-namespace" || h == b"using-enum" || h == b"namespace-alias"
        {
            let at = nodes.add_value(system, b"begin")?;
            let mut first = head;
            first.text = at;
            first.text_length = 5;
            first.next = NO_NODE;
            nodes.set(system, node.first, &first)?;
            let mut whole = node;
            whole.children = 1;
            whole.last = node.first;
            nodes.set(system, index, &whole)?;
            self.edited = true;
            return Ok(());
        }
        if !self.locals.has(h) && self.macros.is_macro(system, h)? {
            match self.macros.expand(system, nodes, index, h, &self.locals)? {
                Some(mut f) => {
                    let code = f.code;
                    let at = f.node;
                    self.error(system, nodes, report, code, at, &mut f.message)?;
                    return Ok(());
                }
                None => {
                    self.edited = true;
                    return self.walk(system, nodes, index, report);
                }
            }
        }
        if self.forms.expression(h).is_none()
            && !self.locals.has(h)
            && self.capabilities.find(h).is_some()
        {
            return self.capability_walk(system, nodes, h, node.first, report);
        }
        if h == b"meta" && head.next != NO_NODE {
            let val = nodes.get(system, head.next)?.next;
            return if val != NO_NODE {
                self.walk(system, nodes, val, report)
            } else {
                Ok(())
            };
        }
        let named = self.forms.expression(h) == Some(b"generic")
            && (self.locals.has(h) || self.declared(system, h)?);
        let group = if named {
            None
        } else {
            self.forms.expression(h)
        };
        match group {
            Some(b"generic") => {
                let mut m = Message::new();
                m.put(b"`")
                    .put(h)
                    .put(b"` is a generic-group form: it appears only in a template's body");
                self.error(system, nodes, report, b"E002", node.first, &mut m)
            }
            Some(_) => self.operator(system, nodes, h, &head, report),
            None => {
                if !self.locals.has(h) && self.renamed(system, nodes, h, node.first, report)? {
                    return self.walk_from(system, nodes, head.next, report);
                }
                if !self.locals.has(h) {
                    let known = match self.declarations.find(system, h) {
                        Ok(k) => k,
                        Err(e) => return Err(Error::Window(e)),
                    };
                    match known {
                        Some(FUNCTION) => {
                            let mut feature = [0u8; 32];
                            let k = match self.declarations.requires(system, h, &mut feature) {
                                Ok(k) => k,
                                Err(e) => return Err(Error::Window(e)),
                            };
                            let f = &feature[..k];
                            if k > 0 && !self.target.has(f) && !self.guards.has(f) {
                                let mut m = Message::new();
                                m.put(b"`").put(h).put(b"` requires ").put(f).put(b", which the target lacks; call it inside (if (feature-present? ").put(f).put(b") ...)");
                                self.error(system, nodes, report, b"F002", node.first, &mut m)?;
                            }
                        }
                        Some(MACRO) | Some(IMPORTED) | Some(GLOBAL) => {}
                        Some(_) => {
                            let mut m = Message::new();
                            m.put(b"`").put(h).put(b"` is not a function or macro");
                            self.error(system, nodes, report, b"E003", node.first, &mut m)?;
                        }
                        None if self.provider_for_name(system, h)?.is_some() => {}
                        None if self.find_method(system, nodes, node.first, h, report)? => {}
                        None => {
                            let mut m = Message::new();
                            m.put(b"`")
                                .put(h)
                                .put(b"` is called before it is declared; add (declare ")
                                .put(h)
                                .put(b" ...) earlier");
                            self.error(system, nodes, report, b"E003", node.first, &mut m)?;
                        }
                    }
                }
                self.walk_from(system, nodes, head.next, report)
            }
        }
    }

    pub(crate) fn warning(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        code: &[u8],
        index: u32,
        message: &mut Message,
    ) -> Result<(), Error> {
        self.macros.chain(system, index, message)?;
        report.warning(system, nodes, code, index, message.get());
        Ok(())
    }

    pub fn write_module(
        &mut self,
        system: &mut System,
        filter: &mut Filter,
        stage: &[u8],
    ) -> Result<(), Error> {
        let nodes = &mut filter.nodes;
        let root = nodes.get(system, 0)?;
        let mut at = nodes.origin;
        while at < root.start.offset {
            let b = nodes.source_byte(system, at)?;
            raw(system, &mut filter.output, &[b])?;
            at += 1;
        }
        let out = &mut filter.output;
        let p = &mut filter.printer;
        raw(system, out, b"(ns ")?;
        let name = nodes.get(system, root.first)?.next;
        p.datum(system, nodes, name, out)?;
        raw(system, out, b" {")?;
        let attrs = {
            let t = nodes.get(system, name)?.next;
            nodes.get(system, t)?
        };
        let mut a = attrs.first;
        while a != NO_NODE {
            p.datum(system, nodes, a, out)?;
            let v = nodes.get(system, a)?.next;
            raw(system, out, b" ")?;
            p.datum(system, nodes, v, out)?;
            raw(system, out, b", ")?;
            a = nodes.get(system, v)?.next;
        }
        raw(system, out, b":stage :")?;
        raw(system, out, stage)?;
        raw(system, out, b"})")
    }

    pub(super) fn write_tree(&mut self, system: &mut System, filter: &mut Filter) -> Result<(), Error> {
        let nodes = &mut filter.nodes;
        let root = nodes.get(system, 0)?;
        let mut at = nodes.origin;
        while at < root.start.offset {
            let b = nodes.source_byte(system, at)?;
            raw(system, &mut filter.output, &[b])?;
            at += 1;
        }
        filter.printer.datum(system, nodes, 0, &mut filter.output)
    }
}

impl Check {
    pub(super) fn top_facts(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        head: &[u8],
    ) -> Result<(), Error> {
        let mut h = [0u8; NAME_BYTES];
        let hl = head.len().min(NAME_BYTES);
        h[..hl].copy_from_slice(&head[..hl]);
        let head = &h[..hl];
        let root = nodes.get(system, index)?;
        let first = nodes.get(system, root.first)?;
        let mut name = [0u8; NAME_BYTES];
        let mut nl = 0;
        if first.next != NO_NODE {
            let n = nodes.get(system, first.next)?;
            if n.kind == Kind::Symbol {
                nl = text(system, nodes, &n, &mut name)?;
            }
        }
        if let Some(f) = self.facts.as_mut() {
            f.set_function(b"");
        }
        let mut i = 0;
        while i < DEFINING.len() {
            if DEFINING[i] == head && nl > 0 {
                let kind: &[u8] = match head {
                    b"defn" => b"function",
                    b"defglobal" => b"def",
                    b"defconst" => b"const",
                    _ => head,
                };
                self.fact_def(system, nodes, first.next, &name[..nl], kind)?;
            }
            i += 1;
        }
        if head == b"defn"
            && let Some(f) = self.facts.as_mut()
        {
            f.set_function(&name[..nl]);
        }
        Ok(())
    }
}
