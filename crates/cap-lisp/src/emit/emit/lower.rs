// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::emitter::Emitter;
use cap_common::lisp::error::Error;
use cap_common::lisp::filter::Filter;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::text::names::Names;
use cap_common::window::output::Output;
use cap_common::window::store::Store;

use crate::analyze::analyze::Check;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::Info;
use crate::types::info::Shape;
use crate::types::info::Ty;
use crate::types::info::UNKNOWN;
use crate::types::key::Key;
use crate::types::types::NEVER;
use crate::types::types::Parsed;
use crate::types::types::UNIT;
use crate::types::types::text;

use super::CONST;
use super::CONST_EXPRS;
use super::INLINES;
use super::InlineReturn;
use super::LITERALS;
use super::LOOPS;
use super::RENAMED;
use super::SLOT_SIZE;
use super::TAGS;
use super::attrs_is_cpp_const;
use super::bounds_elision;
use super::data;
use super::drops;
use super::linker;
use super::matches_scalar;
use super::nodes_name;
use super::super::float::Choice;
use super::super::rules::Rules;
use super::super::scope::Scope;
use super::v_next;
use super::written;

pub struct Lower {
    pub check: Check,
    pub rules: Rules,
    pub(super) emitter: Emitter,
    pub(super) scope: Scope,
    pub(super) module_seen: bool,
    pub(crate) c_or_cpp: bool,
    pub(crate) is_cpp: bool,
    pub(super) name: [u8; NAME_BYTES],
    pub(super) name_length: usize,
    pub(super) vregs: u32,
    pub(super) cap_vregs: u32,
    pub(crate) vec_vregs: u32,
    pub(super) labels: u32,
    pub(crate) traps: u32,
    pub(super) result: Ty,
    pub(super) loops: [(u32, u32); LOOPS],
    pub(super) loop_marks: [(usize, usize); LOOPS],
    pub(super) loop_count: usize,
    pub(super) tags: [(u32, u32); TAGS],
    pub(super) tag_marks: [usize; TAGS],
    pub(super) tag_count: usize,
    pub(crate) xlen: u64,
    pub(crate) place_unbounded: bool,
    pub(crate) place_addressed: bool,
    pub(super) slots_full: bool,
    pub(super) result_slot: [u8; NAME_BYTES],
    pub(super) result_slot_length: usize,
    pub(super) result_choice: Choice,
    pub(super) inlines: Option<Nodes>,
    pub(super) inline_names: [(u32, u32, u8); INLINES],
    pub(super) inline_count: usize,
    pub(super) out_of_line: [u32; 4096],
    pub(super) out_of_line_full: bool,
    pub(super) inline_depth: u32,
    pub(super) current_always_inline: bool,
    pub(super) inline_stack: [u32; 32],
    pub(super) depth: u32,
    pub(super) too_deep: bool,
    pub(super) inline_return: Option<InlineReturn>,
    pub(super) sret_slot: Option<(u32, Ty)>,
    pub(super) sret_used: bool,
    pub(super) inline_failed: (u8, u32),
    pub(super) destructors_checked: ([Ty; drops::CHECKED], usize),
    pub(super) destructor_fault: (u8, Ty),
    pub(super) consts: Names,
    pub(super) const_values: Store,
    pub(super) const_exprs: [(u32, u32); CONST_EXPRS],
    pub(super) const_expr_count: usize,
    pub(super) slot_sizes: Store,
    pub(super) directory: [u8; 1024],
    pub(super) directory_length: usize,
    pub(super) renamed: [(u32, u32); RENAMED],
    pub(super) renamed_count: usize,
    pub(super) parts: [(u32, [u8; NAME_BYTES], usize, Ty); data::PARTS],
    pub(super) part_count: usize,
    pub(super) read_only_part: bool,
    pub(super) top_name: [u8; NAME_BYTES],
    pub(super) top_name_length: usize,
    pub(super) part_symbols: u32,
    pub(super) literals: [u32; LITERALS],
    pub(super) literal_count: usize,
    pub(super) module_name: [u8; NAME_BYTES],
    pub(super) module_name_length: usize,
    pub(super) unit_compartment: [u8; NAME_BYTES],
    pub(super) unit_compartment_length: usize,
    pub(super) const_bools: [([u8; 32], usize, i8); 32],
    pub(super) const_bool_count: usize,
    pub(crate) written: written::Written,
    pub(crate) bounds_elision: bounds_elision::BoundsElision,
    pub(super) rtti_types: [([u8; NAME_BYTES], usize); 256],
    pub(super) rtti_syms: [([u8; NAME_BYTES], usize); 256],
    pub(super) rtti_count: usize,
    pub(super) valid_tag_cache: [(u32, u32); 16],
    pub(super) valid_tag_count: usize,
    pub(super) valid_tag_escaped: [u64; 32],
}

impl Lower {
    pub(super) fn asm_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        printer: &mut cap_common::lisp::printer::Printer,
        head: &[u8],
    ) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        let first = nodes.get(system, root.first)?.next;
        let (attrs, mut at) =
            if first != NO_NODE && crate::shape::shape::is_map(&nodes.get(system, first)?) {
                (first, nodes.get(system, first)?.next)
            } else {
                (NO_NODE, first)
            };
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, head)?;
        self.attrs(system, nodes, out, attrs)?;
        while at != NO_NODE {
            out.write(system, b" ").map_err(Error::Window)?;
            printer.datum(system, nodes, at, out)?;
            at = nodes.get(system, at)?.next;
        }
        self.emitter.close(system, out)
    }

    pub(super) fn attrs(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        attrs: u32,
    ) -> Result<(), Error> {
        self.emitter.open_map(system, out)?;
        self.attrs_inner(system, nodes, out, attrs, false)?;
        self.emitter.close(system, out)
    }

    pub(super) fn attrs_inner(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        attrs: u32,
        no_stage: bool,
    ) -> Result<(), Error> {
        let mut at = if attrs == NO_NODE {
            NO_NODE
        } else {
            nodes.get(system, attrs)?.first
        };
        while at != NO_NODE {
            let k = nodes.get(system, at)?;
            if k.next == NO_NODE {
                break;
            }
            let skip = (no_stage && nodes.is(system, &k, b":stage")?)
                || nodes.is(system, &k, b":invariant")?
                || nodes.is(system, &k, b":model")?
                || nodes.is(system, &k, b":pre")?
                || nodes.is(system, &k, b":post")?
                || nodes.is(system, &k, b":provide")?;
            if !skip {
                self.datum(system, nodes, out, at)?;
                self.datum(system, nodes, out, k.next)?;
            }
            at = v_next(system, nodes, at)?;
        }
        Ok(())
    }

    pub(crate) fn class(&mut self, system: &mut System, ty: Ty) -> Result<&'static [u8], Error> {
        if ty == UNIT || ty == NEVER {
            return Ok(b"none");
        }
        let info = self.info(system, ty)?;
        if info.caps && Lower::one_capability(&info, self.check.types.cap) {
            return Ok(if self.check.realisation.soft() {
                b"pair"
            } else {
                b"cap"
            });
        }
        if !info.caps && Lower::scalar(&info) {
            if info.size <= self.xlen {
                return Ok(b"int");
            }
            if info.size == 2 * self.xlen {
                return Ok(b"pair");
            }
        }
        Ok(b"memory")
    }

    pub(super) fn constant(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: Option<&mut Output>,
        report: &mut Report,
    ) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        let name = nodes.get(system, root.first)?.next;
        let n = nodes.get(system, name)?;
        let ty = self.parse_type(system, nodes, n.next)?;
        let mut at = nodes.get(system, n.next)?.next;
        let mut v = nodes.get(system, at)?;
        if v.kind == Kind::List && v.children == 3 {
            let h = nodes.get(system, v.first)?;
            if nodes.is(system, &h, b"the")? {
                at = v.last;
                v = nodes.get(system, at)?;
            }
        }
        let folded = if v.kind == Kind::List {
            self.check.amount(system, nodes, at)?
        } else {
            None
        };
        let signed_folded = if folded.is_none() && v.kind == Kind::List {
            self.signed_const(system, nodes, at)?
        } else {
            None
        };
        let mut named = None;
        if v.kind == Kind::Symbol {
            let mut w = [0u8; NAME_BYTES];
            let wl = text(system, nodes, &v, &mut w)?;
            named = self.named_constant(system, &w[..wl])?;
        }
        if folded.is_none()
            && signed_folded.is_none()
            && named.is_none()
            && v.kind != Kind::Integer
            && v.kind != Kind::Boolean
            && v.kind != Kind::Character
            && v.kind != Kind::Decimal
        {
            let shape = if ty != UNKNOWN {
                self.info(system, ty)?.shape
            } else {
                Shape::Unit
            };
            if ty != UNKNOWN
                && (self.class(system, ty)? == b"memory"
                    || shape == Shape::Record
                    || shape == Shape::Array
                    || shape == Shape::Tuple
                    || shape == Shape::Option
                    || shape == Shape::Variant
                    || shape == Shape::Lease
                    || shape == Shape::Ptr
                    || shape == Shape::Slice)
            {
                let ty_index = n.next;
                let init = nodes.get(system, ty_index)?.next;
                self.record_const_expr(system, nodes, &n, init)?;
                let out = match out {
                    Some(o) => o,
                    None => return Ok(()),
                };
                return self.global_from(
                    system, nodes, out, report, name, NO_NODE, ty_index, init, true,
                );
            }
            return self.unsupported(
                system,
                nodes,
                report,
                at,
                b"a constant whose value is not a number",
            );
        }
        if ty == UNKNOWN {
            return Ok(());
        }
        let value = if let Some((_, x)) = named {
            x
        } else if let Some(f) = folded {
            let info = self.info(system, ty)?;
            if info.shape == Shape::Signed && f > i128::MAX as u128 {
                return self.unsupported(system, nodes, report, at, b"a constant this large");
            }
            f as i128
        } else if let Some(sf) = signed_folded {
            sf
        } else if v.kind == Kind::Decimal {
            match self.decimal(system, nodes, report, at, ty)? {
                Some(x) => x,
                None => return Ok(()),
            }
        } else {
            self.canonical(system, &v, ty)?
        };
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &n, &mut t)?;
        let directory = self.directory;
        let index = self
            .consts
            .add(system, &directory[..self.directory_length], &t[..l])
            .map_err(Error::Window)?
            .index() as u64;
        let mut b = [0u8; CONST];
        b[..4].copy_from_slice(&ty.to_le_bytes());
        b[4..20].copy_from_slice(&value.to_le_bytes());
        if index < self.const_values.length() {
            self.const_values
                .set(system, index, &b)
                .map_err(Error::Window)?;
        } else {
            self.const_values.add(system, &b).map_err(Error::Window)?;
        }
        Ok(())
    }

    pub(super) fn datum(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
    ) -> Result<(), Error> {
        let mut key = Key::new();
        self.check.types.datum(system, nodes, index, &mut key)?;
        self.emitter.wrap(system, out, key.get())
    }

    pub(super) fn find_rtti(&self, ty_name: &[u8]) -> Option<&[u8]> {
        let mut i = 0;
        while i < self.rtti_count {
            let tl = self.rtti_types[i].1;
            if &self.rtti_types[i].0[..tl] == ty_name {
                let sl = self.rtti_syms[i].1;
                return Some(&self.rtti_syms[i].0[..sl]);
            }
            i += 1;
        }
        None
    }

    pub fn finish(&mut self, system: &mut System) {
        self.rules.finish(system);
        self.consts.finish(system);
        self.const_values.finish(system);
        self.slot_sizes.finish(system);
        self.check.declarations.finish(system);
        self.check.macros.finish(system);
        self.check.types.finish(system);
        if let Some(n) = self.inlines.as_mut() {
            n.finish(system);
        }
    }

    pub fn form(
        &mut self,
        system: &mut System,
        filter: &mut Filter,
        report: &mut Report,
    ) -> Result<bool, Error> {
        self.too_deep = false;
        let root = filter.nodes.get(system, 0)?;
        let mut head = [0u8; NAME_BYTES];
        let mut hl = 0;
        if root.kind == Kind::List && root.first != NO_NODE {
            let h = filter.nodes.get(system, root.first)?;
            if h.kind == Kind::Symbol {
                hl = text(system, &mut filter.nodes, &h, &mut head)?;
            }
        }
        let h = &head[..hl];
        if !self.module_seen {
            self.module_seen = true;
            if h != b"ns" || !self.stage_is(system, &mut filter.nodes, b"checked")? {
                report.error(
                    system,
                    &mut filter.nodes,
                    b"E008",
                    0,
                    b"`cap-lisp lower` reads checked LISP, the output of `cap-lisp check`",
                );
                return Ok(false);
            }
            self.module(system, filter)?;
            return Ok(true);
        }
        match h {
            b"defn" => {
                let mut kept = crate::analyze::analyze::Kept::new();
                self.check
                    .top(system, &mut filter.nodes, 0, report, &mut kept)?;
                let always = self.inline_always(system, &mut filter.nodes)?;
                let auto = if always {
                    0
                } else {
                    self.classify_auto_inline(system, &mut filter.nodes)?
                };
                let can_skip = self.inline_count < INLINES
                    && !self.was_called_out_of_line(system, &mut filter.nodes)?
                    && always
                    && self.is_private_defn(system, &mut filter.nodes)?;
                if !can_skip {
                    self.function(system, &mut filter.nodes, &mut filter.output, report)?;
                }
                if always {
                    self.keep_inline(system, &mut filter.nodes, 1)?;
                } else if auto != 0 {
                    let flags = if auto == 2 || auto == 4 || auto == 8 {
                        auto
                    } else {
                        0
                    };
                    self.keep_inline(system, &mut filter.nodes, flags)?;
                }
            }
            b"declare" | b"extern" | b"import" | b"mmio-import" | b"asm-global" | b"asm-text"
            | b"loc" | b"declare-record" => {
                if h == b"declare" && self.inline_always(system, &mut filter.nodes)? {
                    self.note_inline(system, &mut filter.nodes, NO_NODE, 1)?;
                }
                if h == b"extern" || h == b"declare" {
                    let nodes = &mut filter.nodes;
                    let root = nodes.get(system, 0)?;
                    let name_at = nodes.get(system, root.first)?.next;
                    if name_at != NO_NODE {
                        let nn = nodes.get(system, name_at)?;
                        let mut nb = [0u8; NAME_BYTES];
                        let nl = text(system, nodes, &nn, &mut nb)?;
                        if h == b"extern"
                            || crate::analyze::inputs::has_unmangled_attr(system, nodes, nn.next)?
                        {
                            let _ = self.check.link_set(system, &nb[..nl], &nb[..nl])?;
                        } else {
                            let mut existing = [0u8; NAME_BYTES];
                            if self
                                .check
                                .link_find(system, &nb[..nl], &mut existing)?
                                .is_none()
                            {
                                let mut qb = [0u8; NAME_BYTES];
                                if let Some(ql) = crate::analyze::inputs::qualify_symbol(
                                    &self.module_name[..self.module_name_length],
                                    &nb[..nl],
                                    &mut qb,
                                ) {
                                    let _ = self.check.link_set(system, &nb[..nl], &qb[..ql])?;
                                }
                            }
                        }
                    }
                }
                if !(h == b"import" && self.import(system, &mut filter.nodes, report)?) {
                    let mut kept = crate::analyze::analyze::Kept::new();
                    self.check
                        .top(system, &mut filter.nodes, 0, report, &mut kept)?;
                }
                if h == b"asm-global" || h == b"asm-text" {
                    self.asm_form(
                        system,
                        &mut filter.nodes,
                        &mut filter.output,
                        &mut filter.printer,
                        h,
                    )?;
                } else {
                    filter
                        .printer
                        .datum(system, &mut filter.nodes, 0, &mut filter.output)?;
                    filter.output.write(system, b"\n").map_err(Error::Window)?;
                }
            }
            b"defalias" => {
                let mut kept = crate::analyze::analyze::Kept::new();
                self.check
                    .top(system, &mut filter.nodes, 0, report, &mut kept)?;
                let nodes = &mut filter.nodes;
                let out = &mut filter.output;
                let root = nodes.get(system, 0)?;
                let h_at = nodes.get(system, root.first)?.next;
                let hn = nodes.get(system, h_at)?;
                let attrs_at = hn.next;
                let gn_at = if attrs_at != NO_NODE
                    && crate::shape::shape::is_map(&nodes.get(system, attrs_at)?)
                {
                    nodes.get(system, attrs_at)?.next
                } else {
                    attrs_at
                };
                let gn = nodes.get(system, gn_at)?;
                let mut a = [0u8; NAME_BYTES];
                let al = text(system, nodes, &hn, &mut a)?;
                let mut g = [0u8; NAME_BYTES];
                let gl = text(system, nodes, &gn, &mut g)?;
                self.emitter.open(system, out)?;
                self.emitter.atom(system, out, b"defalias")?;
                self.emitter.atom(system, out, linker(&a[..al]))?;
                if attrs_at != gn_at && nodes.get(system, attrs_at)?.first != NO_NODE {
                    self.attrs(system, nodes, out, attrs_at)?;
                }
                self.emitter.atom(system, out, linker(&g[..gl]))?;
                self.emitter.close(system, out)?;
            }
            b"rtti-info" => {
                self.rtti_info(system, &mut filter.nodes, &mut filter.output)?;
            }
            b"def" => {
                let mut kept = crate::analyze::analyze::Kept::new();
                self.check
                    .top(system, &mut filter.nodes, 0, report, &mut kept)?;
                if crate::shape::shape::is_const_def(system, &mut filter.nodes, 0)? {
                    self.constant(system, &mut filter.nodes, Some(&mut filter.output), report)?;
                } else {
                    self.global(system, &mut filter.nodes, &mut filter.output, report)?;
                }
            }
            _ => {
                let mut kept = crate::analyze::analyze::Kept::new();
                self.check
                    .top(system, &mut filter.nodes, 0, report, &mut kept)?;
            }
        }
        Ok(true)
    }

    pub(super) fn global(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
    ) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        let name = nodes.get(system, root.first)?.next;
        let attrs = nodes.get(system, name)?.next;
        let ty_index = nodes.get(system, attrs)?.next;
        let init = nodes.get(system, ty_index)?.next;
        if init == NO_NODE {
            if attrs != NO_NODE {
                let mut w = [0u8; NAME_BYTES];
                if let Some(n) =
                    crate::shape::shape::attr_text(system, nodes, attrs, b":weak", &mut w)?
                    && &w[..n] == b"true"
                {
                    let mut gname = [0u8; NAME_BYTES];
                    let name_node = nodes.get(system, name)?;
                    let gn = text(system, nodes, &name_node, &mut gname)?;
                    self.emitter.open(system, out)?;
                    self.emitter.atom(system, out, b"asm-global")?;
                    self.emitter.open(system, out)?;
                    self.emitter.atom(system, out, b".weak")?;
                    self.emitter.atom(system, out, linker(&gname[..gn]))?;
                    self.emitter.close(system, out)?;
                    self.emitter.close(system, out)?;
                }
            }
            return Ok(());
        }
        self.global_from(
            system, nodes, out, report, name, attrs, ty_index, init, false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn global_from(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
        name: u32,
        attrs: u32,
        ty_index: u32,
        init: u32,
        constant: bool,
    ) -> Result<(), Error> {
        let ty = match self.check.types.parse(system, nodes, ty_index)? {
            Parsed::Type(t) => t,
            Parsed::Bad(_) => return Ok(()),
        };
        let info = self.info(system, ty)?;
        let mut gname = [0u8; NAME_BYTES];
        let name_node = nodes.get(system, name)?;
        let gn = text(system, nodes, &name_node, &mut gname)?;
        let mut link_g = [0u8; NAME_BYTES];
        let lgn = self.own_link_name(system, nodes, &gname[..gn], attrs, &mut link_g)?;
        self.part_count = 0;
        self.top_name[..lgn].copy_from_slice(&link_g[..lgn]);
        self.top_name_length = lgn;
        self.part_symbols = 0;
        self.expand_const_aggregates(system, nodes, init, 0, report)?;
        if !constant && self.written.never(&gname[..gn]) {
            self.record_const_expr(system, nodes, &name_node, init)?;
        }
        self.strings_to_slices(system, nodes, init, ty, 0)?;
        self.global_parts(system, nodes, out, report, init, &link_g[..lgn], false)?;
        let whole_init = init;
        let mut init = init;
        let mut v = nodes.get(system, init)?;
        if v.kind == Kind::List && v.children == 3 {
            let h = nodes.get(system, v.first)?;
            if nodes.is(system, &h, b"the")? {
                init = v.last;
                v = nodes.get(system, init)?;
            }
        }
        let mut uninit = false;
        if v.kind == Kind::List && v.first != NO_NODE {
            let h = nodes.get(system, v.first)?;
            uninit = nodes.is(system, &h, b"uninit")?;
        }
        let zero = uninit || (v.kind == Kind::Symbol && nodes.is(system, &v, b"unit")?);
        let is_str_lit = gname[..gn].len() > 4
            && gname[..gn].starts_with(b"str.")
            && {
                let mut si = 4usize;
                let mut all_d = true;
                while si < gn {
                    if !gname[si].is_ascii_digit() {
                        all_d = false;
                        break;
                    }
                    si += 1;
                }
                all_d
            };
        let cpp_const = is_str_lit
            || gname[..gn].starts_with(b"__cap_me_vals_")
            || (attrs != NO_NODE
                && !self.written.mutable_type(system, nodes, ty_index)?
                && attrs_is_cpp_const(system, nodes, attrs)?);
        let sealed = self.check.declarations.sealed(&gname[..gn]);
        let forbid_rodata_cap_relocs = self.check.realisation.hardware()
            && self.check.types.purecap
            && self
                .check
                .capabilities
                .rodata_cap_relocs_forbidden(self.check.realisation);
        let read_only = sealed.is_none()
            && !zero
            && if forbid_rodata_cap_relocs {
                (constant || cpp_const || self.written.never(&gname[..gn]))
                    && self.holds_no_address(system, nodes, whole_init, ty)?
            } else {
                constant
                    || cpp_const
                    || (self.written.never(&gname[..gn])
                        && self.holds_no_address(system, nodes, whole_init, ty)?)
            };
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"global")?;
        self.emitter.atom(system, out, linker(&link_g[..lgn]))?;
        self.emitter.open_map(system, out)?;
        self.attrs_inner(system, nodes, out, attrs, false)?;
        if let Some(s) = sealed {
            let mut key = Key::new();
            key.put(b"__export.sealing_type.")
                .put(&s.compartment[..s.compartment_length])
                .put(b".")
                .put(&s.key[..s.key_length]);
            self.emitter.atom(system, out, b":sealed-key")?;
            self.emitter.text(system, out, key.get())?;
        }
        if read_only {
            self.emitter.atom(system, out, b":read-only")?;
            self.emitter.atom(system, out, b"true")?;
        }
        self.emitter.close(system, out)?;
        let fam_extra = self.fam_extra_bytes(system, nodes, init, ty)?;
        let (size, align) = if sealed.is_some() {
            let a = if info.align < 8 { 8 } else { info.align };
            let (total, align) = self.padded(8 + info.size + fam_extra, a);
            (total - 8, align)
        } else {
            self.padded(info.size + fam_extra, info.align)
        };
        self.emitter.number(system, out, size as i128)?;
        self.emitter.number(system, out, align as i128)?;
        let mut path = [0u8; crate::analyze::inputs::PATH];
        if let Some(pl) = self.included(system, nodes, init, &mut path)? {
            return self.global_bytes(
                system,
                nodes,
                out,
                report,
                init,
                &path[..pl],
                info.size,
                size,
            );
        }
        if v.kind == Kind::Integer || v.kind == Kind::Boolean || v.kind == Kind::Character {
            let value = self.canonical(system, &v, ty)?;
            self.emitter.number(system, out, value)?;
        } else if v.kind == Kind::Decimal {
            let value = self.decimal(system, nodes, report, init, ty)?.unwrap_or(0);
            self.emitter.number(system, out, value)?;
        } else if uninit || (v.kind == Kind::Symbol && nodes.is(system, &v, b"unit")?) {
            self.emitter.atom(system, out, b"zero")?;
        } else {
            return self.global_data_named(
                system,
                nodes,
                out,
                report,
                &gname[..gn],
                init,
                ty,
                size,
            );
        }
        self.emitter.close(system, out)
    }

    pub(super) fn import(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
    ) -> Result<bool, Error> {
        let root = nodes.get(system, 0)?;
        let name = nodes.get(system, root.first)?.next;
        if name == NO_NODE {
            return Ok(false);
        }
        let mut it = match self.check.interface_open(system, nodes, name, report)? {
            Some(it) => it,
            None => return Ok(false),
        };
        let mut result = Ok(());
        loop {
            match self.check.interface_next(system, &mut it, report) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
            if it.head.get() == b"import" {
                match self.import(system, &mut it.opened.filter.nodes, report) {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            }
            let mut kept = crate::analyze::analyze::Kept::new();
            if let Err(e) =
                self.check
                    .top(system, &mut it.opened.filter.nodes, 0, report, &mut kept)
            {
                result = Err(e);
                break;
            }
            let is_const = it.head.get() == b"defconst"
                || (it.head.get() == b"def"
                    && match crate::shape::shape::is_const_def(
                        system,
                        &mut it.opened.filter.nodes,
                        0,
                    ) {
                        Ok(c) => c,
                        Err(e) => {
                            result = Err(e);
                            break;
                        }
                    });
            if is_const
                && let Err(e) = self.constant(system, &mut it.opened.filter.nodes, None, report)
            {
                result = Err(e);
                break;
            }
            let renamed = it.original != crate::analyze::inputs::NO_SPELLING;
            if renamed && self.renamed_count == RENAMED {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    name,
                    b"more than 256 names renamed by imports",
                )?;
            } else if renamed {
                let fr = nodes_name(system, &mut it.opened.filter.nodes)?;
                let alias = self.check.spell(system, &fr.0[..fr.1])?;
                self.renamed[self.renamed_count] = (alias, it.original);
                self.renamed_count += 1;
            }
        }
        self.check.interface_close(system, nodes, it, report)?;
        match result {
            Ok(()) => Ok(true),
            Err(e) => Err(e),
        }
    }

    pub(crate) fn info(&mut self, system: &mut System, ty: Ty) -> Result<Info, Error> {
        self.check.types.info(system, ty)
    }

    pub(super) fn link_name(
        &mut self,
        system: &mut System,
        name: &[u8],
        out: &mut [u8; NAME_BYTES],
    ) -> Result<usize, Error> {
        if let Some(id) = self.check.spelled_as(system, name)? {
            let mut i = 0;
            while i < self.renamed_count {
                let (a, o) = self.renamed[i];
                if a == id {
                    return self.check.spelling(system, o, out);
                }
                i += 1;
            }
        }
        if let Some(l) = self.check.link_find(system, name, out)? {
            return Ok(l);
        }
        if let Some(ql) = crate::analyze::inputs::qualify_symbol(
            &self.module_name[..self.module_name_length],
            name,
            out,
        ) {
            return Ok(ql);
        }
        let n = name.len().min(NAME_BYTES);
        out[..n].copy_from_slice(&name[..n]);
        Ok(n)
    }

    pub(super) fn module(&mut self, system: &mut System, filter: &mut Filter) -> Result<(), Error> {
        let nodes = &mut filter.nodes;
        let out = &mut filter.output;
        let root = nodes.get(system, 0)?;
        let name = nodes.get(system, root.first)?.next;
        let name_node = nodes.get(system, name)?;
        self.module_name_length = text(system, nodes, &name_node, &mut self.module_name)?;
        self.check.note_own_module(system, nodes, name)?;
        let attrs = nodes.get(system, name)?.next;
        let mut has_ns_comp = false;
        if attrs != NO_NODE {
            let mut lang = [0u8; NAME_BYTES];
            if let Some(n) =
                crate::shape::shape::attr_text(system, nodes, attrs, b":language", &mut lang)?
            {
                let v = &lang[..n];
                self.c_or_cpp = v == b"c" || v == b"c++" || v == b":c" || v == b":c++";
                self.is_cpp = v == b"c++" || v == b":c++";
            }
            let mut comp = [0u8; NAME_BYTES];
            if crate::shape::shape::attr_text(system, nodes, attrs, b":compartment", &mut comp)?
                .is_some()
            {
                has_ns_comp = true;
            }
        }
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"ns")?;
        self.datum(system, nodes, out, name)?;
        self.emitter.open_map(system, out)?;
        self.attrs_inner(system, nodes, out, attrs, true)?;
        if !has_ns_comp && self.unit_compartment_length > 0 {
            self.emitter.atom(system, out, b":compartment")?;
            let mut quoted = Key::new();
            quoted.put(b"\"");
            quoted.put(&self.unit_compartment[..self.unit_compartment_length]);
            quoted.put(b"\"");
            self.emitter.atom(system, out, quoted.get())?;
        }
        self.emitter.atom(system, out, b":stage")?;
        self.emitter.atom(system, out, b":lowered")?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)
    }

    pub(super) fn named_constant(
        &mut self,
        system: &mut System,
        word: &[u8],
    ) -> Result<Option<(Ty, i128)>, Error> {
        if let Some(name) = self.consts.find(system, word).map_err(Error::Window)? {
            let mut b = [0u8; CONST];
            self.const_values
                .get(system, name.index() as u64, &mut b)
                .map_err(Error::Window)?;
            let mut t = [0u8; 4];
            t.copy_from_slice(&b[..4]);
            let mut v = [0u8; 16];
            v.copy_from_slice(&b[4..20]);
            return Ok(Some((u32::from_le_bytes(t), i128::from_le_bytes(v))));
        }
        if let Some((ty, Some(v))) = self.check.types.enum_case(system, word)? {
            return Ok(Some((ty, v)));
        }
        if let Some(v) = self.check.types.constant_in(system, 0, word)?
            && let Ok(Some(d)) = self.check.declarations.value(system, word)
            && !d.function
        {
            return Ok(Some((d.ty, v as i128)));
        }
        Ok(self.check.types.limit(word))
    }

    pub fn new(system: &mut System, directory: &[u8], target: Target) -> Result<Lower, Error> {
        let mut rules = Rules::new(system, directory)?;
        if let Some(bad) = rules.read(system, directory, &target)? {
            let _ = bad;
            return Err(Error::BadToken);
        }
        let check = Check::new(system, directory, target)?;
        let xlen = check.types.xlen;
        let mut d = [0u8; 1024];
        let dl = if directory.len() > 1024 {
            1024
        } else {
            directory.len()
        };
        d[..dl].copy_from_slice(&directory[..dl]);
        Ok(Lower {
            consts: Names::new(system, directory, 2).map_err(Error::Window)?,
            const_values: Store::new(system, directory, CONST, 2).map_err(Error::Window)?,
            const_exprs: [(0, NO_NODE); CONST_EXPRS],
            const_expr_count: 0,
            slot_sizes: Store::new(system, directory, SLOT_SIZE, 2).map_err(Error::Window)?,
            directory: d,
            directory_length: dl,
            renamed: [(0, 0); RENAMED],
            renamed_count: 0,
            parts: [(NO_NODE, [0; NAME_BYTES], 0, UNKNOWN); data::PARTS],
            part_count: 0,
            read_only_part: false,
            top_name: [0; NAME_BYTES],
            top_name_length: 0,
            part_symbols: 0,
            literals: [NO_NODE; LITERALS],
            literal_count: 0,
            module_name: [0; NAME_BYTES],
            module_name_length: 0,
            unit_compartment: [0; NAME_BYTES],
            unit_compartment_length: 0,
            const_bools: [([0; 32], 0, -1); 32],
            const_bool_count: 0,
            written: written::Written::new(),
            bounds_elision: bounds_elision::BoundsElision::new(),
            rtti_types: [([0; NAME_BYTES], 0); 256],
            rtti_syms: [([0; NAME_BYTES], 0); 256],
            rtti_count: 0,
            valid_tag_cache: [(u32::MAX, 0); 16],
            valid_tag_count: 0,
            valid_tag_escaped: [0; 32],
            check,
            rules,
            emitter: Emitter::new(),
            scope: Scope::new(),
            module_seen: false,
            c_or_cpp: false,
            is_cpp: false,
            name: [0; NAME_BYTES],
            name_length: 0,
            vregs: 0,
            cap_vregs: 0,
            vec_vregs: 0,
            labels: 0,
            traps: 0,
            result: UNIT,
            loops: [(0, 0); LOOPS],
            loop_marks: [(0, 0); LOOPS],
            loop_count: 0,
            tags: [(0, 0); TAGS],
            tag_marks: [0; TAGS],
            tag_count: 0,
            xlen,
            place_unbounded: false,
            place_addressed: false,
            slots_full: false,
            result_slot: [0; NAME_BYTES],
            result_slot_length: 0,
            result_choice: Choice::Normal,
            inlines: Some(Nodes::new(system, directory, 2)?),
            inline_names: [(0, 0, 0); INLINES],
            inline_count: 0,
            out_of_line: [0; 4096],
            out_of_line_full: false,
            inline_depth: 0,
            current_always_inline: false,
            inline_stack: [NO_NODE; 32],
            depth: 0,
            too_deep: false,
            inline_return: None,
            sret_slot: None,
            sret_used: false,
            inline_failed: (0, 0),
            destructors_checked: ([0; drops::CHECKED], 0),
            destructor_fault: (0, 0),
        })
    }

    pub(crate) fn one_capability(info: &Info, cap: u64) -> bool {
        info.size == cap
            && match info.shape {
                Shape::Ptr
                | Shape::Cap
                | Shape::Own
                | Shape::Lease
                | Shape::Sealed
                | Shape::Fn
                | Shape::Signed
                | Shape::Unsigned => true,
                _ => false,
            }
    }

    pub(super) fn own_link_name(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        raw: &[u8],
        attrs: u32,
        out: &mut [u8; NAME_BYTES],
    ) -> Result<usize, Error> {
        let unmangled = crate::analyze::inputs::has_unmangled_attr(system, nodes, attrs)?;
        if !unmangled
            && let Some(ql) = crate::analyze::inputs::qualify_symbol(
                &self.module_name[..self.module_name_length],
                raw,
                out,
            )
        {
            let _ = self.check.link_set(system, raw, &out[..ql])?;
            return Ok(ql);
        }
        let n = raw.len().min(NAME_BYTES);
        out[..n].copy_from_slice(&raw[..n]);
        let _ = self.check.link_set(system, raw, &out[..n])?;
        Ok(n)
    }

    pub(super) fn private_entry(
        &mut self,
        system: &mut System,
        out: &mut Output,
    ) -> Result<(), Error> {
        self.emitter.atom(system, out, b":private")?;
        self.emitter.atom(system, out, b"true")
    }

    pub(super) fn rtti_info(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
    ) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        let sym_at = nodes.get(system, root.first)?.next;
        if sym_at == NO_NODE {
            return Ok(());
        }
        let sym_node = nodes.get(system, sym_at)?;
        let mut raw_sym = [0u8; NAME_BYTES];
        let rsl = text(system, nodes, &sym_node, &mut raw_sym)?;
        let lsym = linker(&raw_sym[..rsl]);
        let map_at = sym_node.next;
        if map_at == NO_NODE {
            return Ok(());
        }
        let mut seen = 0;
        while seen < self.rtti_count {
            let sl = self.rtti_syms[seen].1;
            if &self.rtti_syms[seen].0[..sl] == lsym {
                return Ok(());
            }
            seen += 1;
        }
        let mut ty_name = [0u8; NAME_BYTES];
        let tnl = match crate::shape::shape::get(system, nodes, map_at, b":type")? {
            Some(tn) => {
                let n = nodes.get(system, tn)?;
                text(system, nodes, &n, &mut ty_name)?
            }
            None => 0,
        };
        if self.rtti_count < 256 {
            let idx = self.rtti_count;
            if tnl > 0 {
                self.rtti_types[idx].0[..tnl].copy_from_slice(&ty_name[..tnl]);
                self.rtti_types[idx].1 = tnl;
            }
            let sl = lsym.len().min(NAME_BYTES);
            self.rtti_syms[idx].0[..sl].copy_from_slice(&lsym[..sl]);
            self.rtti_syms[idx].1 = sl;
            self.rtti_count += 1;
        }
        let mut dname = [0u8; NAME_BYTES];
        let dnl = match crate::shape::shape::get(system, nodes, map_at, b":name")? {
            Some(dn) => {
                let n = nodes.get(system, dn)?;
                nodes.text(system, &n, &mut dname)?.min(NAME_BYTES)
            }
            None => {
                dname[..tnl].copy_from_slice(&ty_name[..tnl]);
                tnl
            }
        };
        let mut zts = Key::new();
        if lsym.starts_with(b"_ZTI") {
            zts.put(b"_ZTS").put(&lsym[4..]);
        } else {
            zts.put(lsym).put(b".name");
        }
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"global")?;
        self.emitter.atom(system, out, zts.get())?;
        self.emitter.open_map(system, out)?;
        self.emitter.atom(system, out, b":weak")?;
        self.emitter.atom(system, out, b"true")?;
        self.emitter.atom(system, out, b":read-only")?;
        self.emitter.atom(system, out, b"true")?;
        self.emitter.close(system, out)?;
        self.emitter.number(system, out, (dnl + 1) as i128)?;
        self.emitter.number(system, out, 1)?;
        self.emitter.atom(system, out, b"bytes")?;
        self.emitter.close(system, out)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"bytes")?;
        self.emitter.open_vector(system, out)?;
        let mut bi = 0;
        while bi < dnl {
            self.emitter.number(system, out, dname[bi] as i128)?;
            bi += 1;
        }
        self.emitter.number(system, out, 0)?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)?;

        let mut base_sym = [0u8; NAME_BYTES];
        let mut base_len = 0usize;
        if let Some(bases_at) = crate::shape::shape::get(system, nodes, map_at, b":bases")? {
            let bn = nodes.get(system, bases_at)?;
            if bn.kind == Kind::List && bn.first != NO_NODE {
                let first_base = nodes.get(system, bn.first)?;
                let mut bname = [0u8; NAME_BYTES];
                let bl = text(system, nodes, &first_base, &mut bname)?;
                if let Some(bti) = self.find_rtti(&bname[..bl]) {
                    let take = bti.len().min(NAME_BYTES);
                    base_sym[..take].copy_from_slice(&bti[..take]);
                    base_len = take;
                }
            }
        }
        let is_cap = self.check.realisation.hardware() && self.check.types.purecap;
        let ptr_sz = if is_cap {
            self.check.types.cap
        } else {
            self.xlen
        };
        let ptr_word: &[u8] = if is_cap { b"capability" } else { b"address" };
        let slots = if base_len > 0 { 3u64 } else { 2u64 };
        let vtable_sym: &[u8] = if base_len > 0 {
            b"_ZTVN10__cxxabiv120__si_class_type_infoE"
        } else {
            b"_ZTVN10__cxxabiv117__class_type_infoE"
        };
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"global")?;
        self.emitter.atom(system, out, lsym)?;
        self.emitter.open_map(system, out)?;
        self.emitter.atom(system, out, b":weak")?;
        self.emitter.atom(system, out, b"true")?;
        let forbid_rodata_cap_relocs = is_cap
            && self
                .check
                .capabilities
                .rodata_cap_relocs_forbidden(self.check.realisation);
        if !forbid_rodata_cap_relocs {
            self.emitter.atom(system, out, b":read-only")?;
            self.emitter.atom(system, out, b"true")?;
        }
        self.emitter.close(system, out)?;
        self.emitter.number(system, out, (slots * ptr_sz) as i128)?;
        self.emitter.number(system, out, ptr_sz as i128)?;
        self.emitter.atom(system, out, b"bytes")?;
        self.emitter.close(system, out)?;

        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, ptr_word)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"+")?;
        self.emitter.atom(system, out, vtable_sym)?;
        self.emitter.number(system, out, (2 * ptr_sz) as i128)?;
        self.emitter.close(system, out)?;
        if is_cap {
            self.emitter.atom(system, out, b"read-only")?;
        }
        self.emitter.close(system, out)?;

        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, ptr_word)?;
        self.emitter.atom(system, out, zts.get())?;
        if is_cap {
            self.emitter.atom(system, out, b"read-only")?;
        }
        self.emitter.close(system, out)?;

        if base_len > 0 {
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, ptr_word)?;
            self.emitter.atom(system, out, &base_sym[..base_len])?;
            if is_cap {
                self.emitter.atom(system, out, b"read-only")?;
            }
            self.emitter.close(system, out)?;
        }
        Ok(())
    }

    pub(super) fn scalar(info: &Info) -> bool {
        matches_scalar(info.shape)
    }

    pub fn scan_writes(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        if root.kind == Kind::List && root.first != NO_NODE {
            let h = nodes.get(system, root.first)?;
            if h.kind == Kind::Symbol && nodes.is(system, &h, b"ns")? {
                let name_at = h.next;
                if name_at != NO_NODE {
                    let attrs = nodes.get(system, name_at)?.next;
                    if attrs != NO_NODE {
                        let mut lang = [0u8; NAME_BYTES];
                        if let Some(n) = crate::shape::shape::attr_text(
                            system,
                            nodes,
                            attrs,
                            b":language",
                            &mut lang,
                        )? {
                            let v = &lang[..n];
                            self.c_or_cpp =
                                v == b"c" || v == b"c++" || v == b":c" || v == b":c++";
                            self.is_cpp = v == b"c++" || v == b":c++";
                        }
                    }
                }
            } else if self.unit_compartment_length == 0
                && h.kind == Kind::Symbol
                && nodes.is(system, &h, b"defn")?
            {
                let name_at = h.next;
                if name_at != NO_NODE {
                    let attrs = nodes.get(system, name_at)?.next;
                    if attrs != NO_NODE {
                        let mut comp = [0u8; NAME_BYTES];
                        if let Some(n) = crate::shape::shape::attr_text(
                            system,
                            nodes,
                            attrs,
                            b":compartment",
                            &mut comp,
                        )? {
                            self.unit_compartment[..n].copy_from_slice(&comp[..n]);
                            self.unit_compartment_length = n;
                        }
                    }
                }
            }
        }
        self.written.form(system, nodes)?;
        self.scan_pre_inline(system, nodes)
    }

    pub(super) fn signed_const(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<i128>, Error> {
        let n = nodes.get(system, index)?;
        if n.kind == Kind::Integer {
            return Ok(Some(if n.negative {
                (n.value as i128).wrapping_neg()
            } else {
                n.value as i128
            }));
        }
        if n.kind == Kind::Symbol {
            let mut w = [0u8; NAME_BYTES];
            let wl = text(system, nodes, &n, &mut w)?;
            if let Some((_, v)) = self.named_constant(system, &w[..wl])? {
                return Ok(Some(v));
            }
            return Ok(None);
        }
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(None);
        }
        let head = nodes.get(system, n.first)?;
        let mut hbuf = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut hbuf)?;
        let h = &hbuf[..hl];
        if (h == b"the" || h == b"cast" || h.starts_with(b"cast.")) && n.children == 3 {
            return self.signed_const(system, nodes, n.last);
        }
        if (h == b"neg" || h.starts_with(b"neg.")) && n.children == 2 {
            return Ok(match self.signed_const(system, nodes, head.next)? {
                Some(x) => x.checked_neg(),
                None => None,
            });
        }
        if n.children == 3 {
            let a = head.next;
            let b = n.last;
            let x = match self.signed_const(system, nodes, a)? {
                Some(v) => v,
                None => return Ok(None),
            };
            let y = match self.signed_const(system, nodes, b)? {
                Some(v) => v,
                None => return Ok(None),
            };
            if h == b"add" || h.starts_with(b"add.") {
                return Ok(x.checked_add(y));
            }
            if h == b"sub" || h.starts_with(b"sub.") {
                return Ok(x.checked_sub(y));
            }
            if h == b"mul" || h.starts_with(b"mul.") {
                return Ok(x.checked_mul(y));
            }
            if h == b"div" || h.starts_with(b"div.") {
                return Ok(x.checked_div(y));
            }
            if h == b"rem" || h.starts_with(b"rem.") {
                return Ok(x.checked_rem(y));
            }
            if h == b"or" {
                return Ok(Some(x | y));
            }
            if h == b"and" {
                return Ok(Some(x & y));
            }
            if h == b"xor" {
                return Ok(Some(x ^ y));
            }
            if (h == b"shl" || h.starts_with(b"shl.")) && (0..128).contains(&y) {
                return Ok(Some(x.wrapping_shl(y as u32)));
            }
            if (h == b"shr" || h.starts_with(b"shr.") || h == b"sar" || h.starts_with(b"sar."))
                && (0..128).contains(&y)
            {
                return Ok(Some(x.wrapping_shr(y as u32)));
            }
        }
        Ok(None)
    }

    pub(super) fn stage_is(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        stage: &[u8],
    ) -> Result<bool, Error> {
        let root = nodes.get(system, 0)?;
        let name = nodes.get(system, root.first)?.next;
        if name == NO_NODE {
            return Ok(false);
        }
        let attrs = nodes.get(system, name)?.next;
        if attrs == NO_NODE {
            return Ok(false);
        }
        let mut t = [0u8; NAME_BYTES];
        match crate::shape::shape::attr_text(system, nodes, attrs, b":stage", &mut t)? {
            Some(n) => Ok(&t[..n] == stage),
            None => Ok(false),
        }
    }

    pub(crate) fn unsupported(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        index: u32,
        what: &[u8],
    ) -> Result<(), Error> {
        let mut m = crate::shape::message::Message::new();
        m.put(b"not lowered: ").put(what);
        report.error(system, nodes, b"F004", index, m.get());
        Ok(())
    }

    pub fn writes_unknown(&mut self) {
        self.written.give_up();
    }
}
