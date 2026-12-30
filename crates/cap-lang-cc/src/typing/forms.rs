// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind as Atom;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_infer::text::{Name, ShortName, Text};

use crate::typing::declarations::{Entry, Meaning};
use crate::typing::fault::Fault;
use crate::typing::source::{
    bytes, child, first, get, head, is_head, is_map, is_vector, lookup, next, symbol,
};
use crate::typing::state::{
    CALLEES, CALLEE_ATTRS, CALLEE_NAME, DEFERRED_EXTERNS, NO_BODY, REACH_DTORS,
};
use crate::typing::types::{Kind, NO_LENGTH, U8, VOID};

use super::Typing;
use super::emit::{
    asm_line_form, asm_section_header, cap_name, const_name, foreign_name, has_bytes, is_deduced,
    is_restrict, is_symbol_text, matches_advisory_type_attr, only_constexpr, quoted_attr_value,
    trim_ascii,
};
use super::reach::reach_hash;

impl Typing {
    pub fn attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        on: &[u8],
        out: &mut Text,
    ) -> Result<(), Fault> {
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let key = match symbol(system, nodes, k)? {
                Some(s) => s,
                None => Name::new(),
            };
            let v = next(system, nodes, k)?;
            let word = if key.length > 0 {
                &key.get()[1..]
            } else {
                key.get()
            };
            match word {
                b"always_inline" | b"clang/always_inline" | b"gnu/always_inline" => {
                    if !self.has_key(out, b"inline") {
                        out.put(b", :inline :always");
                    }
                }
                b"noinline" | b"clang/noinline" | b"gnu/noinline" => {
                    if !self.has_key(out, b"inline") {
                        out.put(b", :inline :never");
                    }
                }
                b"static" | b"private" => {
                    if !self.has_key(out, b"private") {
                        out.put(b", :private true");
                    }
                }
                b"used" | b"weak" | b"naked" | b"noreturn" | b"_Noreturn" => {
                    if !self.has_key(out, word) {
                        out.put(b", :");
                        out.put(word);
                        out.put(b" true");
                    }
                }
                b"section" | b"alias" => {
                    let mut b = [0u8; 256];
                    match bytes(system, nodes, v, &mut b) {
                        Ok(Some(n)) => {
                            if !self.has_key(out, word) {
                                out.put(b", :");
                                out.put(word);
                                out.put(b" ");
                                out.string(&b[..n]);
                            }
                        }
                        _ => {
                            return Err(self.uncovered(&[b"`", word, b"` without a string"]));
                        }
                    }
                }
                b"aligned" | b"gnu/aligned" | b"clang/aligned" => {
                    let a = self.alignment(system, nodes, v)?;
                    if !self.has_key(out, b"align") {
                        out.put(b", :align ");
                        out.number(a as i64);
                    }
                }
                b"inline" if self.cpp && (on == b"function" || on == b"variable") => {
                    out.put(b", :cpp/inline true");
                }
                b"cpp/in-class" if self.cpp && on == b"function" => {
                    out.put(b", :cpp/in-class true");
                }
                b"cpp/template" if self.cpp && on == b"function" => {
                    out.put(b", :cpp/template true");
                }
                b"cpp/deducing-this" if self.cpp && on == b"function" => {
                    out.put(b", :cpp/deducing-this true");
                }
                b"noexcept" if self.cpp && on == b"function" => {
                    out.put(b", :noexcept true");
                }
                b"explicit" if self.cpp && on == b"function" => {
                    out.put(b", :explicit true");
                }
                b"inline"
                | b"extern"
                | b"register"
                | b"auto"
                | b"unused"
                | b"maybe_unused"
                | b"cold"
                | b"hot"
                | b"nonnull"
                | b"pure"
                | b"const"
                | b"warn_unused_result"
                | b"nodiscard"
                | b"deprecated"
                | b"format"
                | b"nothrow"
                | b"leaf"
                | b"malloc"
                | b"returns_nonnull"
                | b"unprototyped"
                | b"gnu_inline"
                | b"visibility"
                | b"noinline_hint"
                | b"no_stack_protector"
                | b"__no_stack_protector__"
                | b"clang/no_builtin"
                | b"no_builtin"
                | b"noexcept"
                | b"thunk"
                | b"this-offset"
                | b"thread-local"
                | b"coroutine"
                | b"export"
                | b"exported"
                | b"explicit"
                | b"mutable"
                | b"no-unique-address"
                | b"fallthrough"
                | b"likely"
                | b"unlikely"
                | b"nodebug"
                | b"__nodebug__"
                | b"exclude_from_explicit_instantiation"
                | b"__exclude_from_explicit_instantiation__"
                | b"abi_tag"
                | b"__abi_tag__"
                | b"enable_if"
                | b"__enable_if__"
                | b"type_visibility"
                | b"__type_visibility__"
                | b"internal_linkage"
                | b"__internal_linkage__"
                | b"diagnose_if"
                | b"__diagnose_if__"
                | b"trivial_abi"
                | b"__trivial_abi__"
                | b"preferred_name"
                | b"__preferred_name__"
                | b"standalone_debug"
                | b"__standalone_debug__"
                | b"overloadable"
                | b"__overloadable__"
                | b"clang/trivial_abi"
                | b"clang/no_destroy"
                | b"no_destroy"
                | b"noclone"
                | b"noipa"
                | b"flatten"
                | b"nonstring"
                | b"uninitialized"
                | b"retain"
                | b"assume_aligned"
                | b"alloc_size"
                | b"alloc_align"
                | b"error"
                | b"warning"
                | b"diagnose_as_builtin"
                | b"externally_visible"
                | b"copy"
                | b"latent_entropy"
                | b"no_caller_saved_registers"
                | b"preserve_most"
                | b"btf_type_tag"
                | b"hotpatch"
                | b"designated_init"
                | b"no_randomize_layout"
                | b"randomize_layout"
                | b"pass_object_size"
                | b"pass_dynamic_object_size"
                | b"may_alias"
                | b"cheri_no_provenance"
                | b"cheri_subobject_bounds_use_remaining_size"
                | b"assume"
                | b"format_arg"
                | b"sentinel"
                | b"artificial"
                | b"optimize"
                | b"tls_model"
                | b"__tls_model__"
                | b"__access__"
                | b"constructor"
                | b"destructor" => {}
                b"lifetimebound" | b"__lifetimebound__" | b"clang/lifetimebound" => {
                    if !self.has_key(out, b"lifetimebound") {
                        out.put(b", :lifetimebound true");
                    }
                }
                b"noescape" | b"__noescape__" | b"clang/noescape" => {
                    if !self.has_key(out, b"noescape") {
                        out.put(b", :noescape true");
                    }
                }
                b"gsl/owner" | b"owner" | b"__owner__" => {
                    if !self.has_key(out, b"owner") {
                        out.put(b", :owner true");
                    }
                }
                b"counted_by"
                | b"__counted_by__"
                | b"clang/counted_by"
                | b"sized_by"
                | b"__sized_by__"
                | b"clang/sized_by"
                | b"ended_by"
                | b"__ended_by__"
                | b"clang/ended_by"
                | b"counted_by_or_null"
                | b"__counted_by_or_null__"
                | b"clang/counted_by_or_null"
                | b"sized_by_or_null"
                | b"__sized_by_or_null__"
                | b"clang/sized_by_or_null"
                | b"lifetime_capture_by"
                | b"__lifetime_capture_by__"
                | b"clang/lifetime_capture_by"
                | b"consumable"
                | b"__consumable__"
                | b"clang/consumable"
                | b"param_typestate"
                | b"__param_typestate__"
                | b"clang/param_typestate"
                | b"return_typestate"
                | b"__return_typestate__"
                | b"clang/return_typestate"
                | b"callable_when"
                | b"__callable_when__"
                | b"clang/callable_when" => {
                    let meta_key: &[u8] = if word.ends_with(b"counted_by_or_null")
                        || word.ends_with(b"counted_by_or_null__")
                    {
                        b"counted-by-or-null"
                    } else if word.ends_with(b"sized_by_or_null")
                        || word.ends_with(b"sized_by_or_null__")
                    {
                        b"sized-by-or-null"
                    } else if word.ends_with(b"counted_by") || word.ends_with(b"counted_by__") {
                        b"counted-by"
                    } else if word.ends_with(b"sized_by") || word.ends_with(b"sized_by__") {
                        b"sized-by"
                    } else if word.ends_with(b"ended_by") || word.ends_with(b"ended_by__") {
                        b"ended-by"
                    } else if word.ends_with(b"lifetime_capture_by")
                        || word.ends_with(b"lifetime_capture_by__")
                    {
                        b"lifetime-capture-by"
                    } else if word.ends_with(b"param_typestate")
                        || word.ends_with(b"param_typestate__")
                    {
                        b"param-typestate"
                    } else if word.ends_with(b"return_typestate")
                        || word.ends_with(b"return_typestate__")
                    {
                        b"return-typestate"
                    } else if word.ends_with(b"callable_when") || word.ends_with(b"callable_when__")
                    {
                        b"callable-when"
                    } else {
                        b"consumable"
                    };
                    if !self.has_key(out, meta_key) {
                        let mut b = [0u8; 256];
                        if let Ok(Some(s)) = symbol(system, nodes, v) {
                            out.put(b", :");
                            out.put(meta_key);
                            out.put(b" ");
                            out.put(s.get());
                        } else if let Ok(Some(n)) = bytes(system, nodes, v, &mut b)
                            && n > 0
                        {
                            out.put(b", :");
                            out.put(meta_key);
                            out.put(b" ");
                            out.string(&b[..n]);
                        } else if let Ok(Some(c)) = self.constant_value(system, nodes, v) {
                            out.put(b", :");
                            out.put(meta_key);
                            out.put(b" ");
                            out.number(c as i64);
                        }
                    }
                }
                b"no_instrument_function" | b"no_profile_instrument_function" => {
                    if on == b"function" && !self.has_key(out, b"no-instrument") {
                        out.put(b", :no-instrument true");
                    }
                }
                b"no_sanitize"
                | b"__no_sanitize__"
                | b"no_sanitize_address"
                | b"no_sanitize_thread"
                | b"no_sanitize_undefined"
                | b"disable_sanitizer_instrumentation" => {
                    if on == b"function" && !self.has_key(out, b"no-sanitize") {
                        out.put(b", :no-sanitize true");
                    }
                }
                b"no_sanitize_coverage" => {
                    if on == b"function" && !self.has_key(out, b"no-sanitize-cov") {
                        out.put(b", :no-sanitize-cov true");
                    }
                }
                b"patchable_function_entry" => {
                    if on == b"function"
                        && let Some(0) = self.constant_value(system, nodes, v).unwrap_or(None)
                        && !self.has_key(out, b"no-patchable")
                    {
                        out.put(b", :no-patchable true");
                    }
                }
                b"nocaprelocs" => {
                    if on == b"function" && !self.has_key(out, b"no-cap-relocs") {
                        out.put(b", :no-cap-relocs true");
                    }
                }
                b"cheri_no_subobject_bounds" if !self.types.target.cheriot => {}
                b"access" | b"returns_twice" => {}
                b"cleanup" | b"__cleanup__" => {
                    if let Ok(Some(s)) = symbol(system, nodes, v)
                        && !self.has_key(out, b"cleanup")
                    {
                        out.put(b", :cleanup ");
                        out.put(s.get());
                    } else {
                        return Err(self.uncovered(&[b"the `cleanup` attribute"]));
                    }
                }
                b"asm" => {
                    let mut b = [0u8; 256];
                    match bytes(system, nodes, v, &mut b) {
                        Ok(Some(n))
                            if self.declaring_length > 0
                                && b[..n] == self.declaring[..self.declaring_length] => {}
                        Ok(Some(n))
                            if (on == b"function" || on == b"variable")
                                && n > 0
                                && is_symbol_text(&b[..n]) =>
                        {
                            self.asm_label = Text::new();
                            self.asm_label.put(&b[..n]);
                        }
                        _ => {
                            return Err(self.uncovered(&[b"attribute `asm` naming another symbol"]));
                        }
                    }
                }
                _ if word.starts_with(b"cpp/") => {
                    let mut b = [0u8; 256];
                    match bytes(system, nodes, v, &mut b) {
                        Ok(Some(n))
                            if word == b"cpp/constexpr"
                                && on == b"function"
                                && &b[..n] == b"constexpr" =>
                        {
                            out.put(b", :const true");
                        }
                        Ok(Some(n)) if word == b"cpp/constexpr" && &b[..n] == b"consteval" => {
                            out.put(b", :const true, :cpp/constexpr \"consteval\"");
                        }
                        Ok(Some(n)) => {
                            out.put(b", :");
                            out.put(word);
                            out.put(b" ");
                            out.string(&b[..n]);
                        }
                        _ => return Err(self.uncovered(&[b"`:", word, b"` without a string"])),
                    }
                }
                b"cap/total" if on == b"function" => {
                    if !self.has_key(out, b"total") {
                        out.put(b", :total true");
                    }
                }
                b"cap/decreases" | b"cap/invariant" | b"cap/effects" if on == b"function" => {
                    let (key_name, key_out): (&[u8], &[u8]) = if word == b"cap/decreases" {
                        (b"decreases", b", :decreases ")
                    } else if word == b"cap/invariant" {
                        (b"invariant", b", :invariant ")
                    } else {
                        (b"effects", b", :effects ")
                    };
                    let mut b = [0u8; 512];
                    match bytes(system, nodes, v, &mut b) {
                        Ok(Some(n)) if n > 0 => {
                            if !self.has_key(out, key_name) {
                                out.put(key_out);
                                out.put(&b[..n]);
                            }
                        }
                        _ => return Err(self.uncovered(&[b"`", word, b"` without a string"])),
                    }
                }
                b"cap/requires" | b"cap/pre" | b"cap/ensures" | b"cap/post"
                    if on == b"function" =>
                {
                    let is_pre = word == b"cap/requires" || word == b"cap/pre";
                    let mut seen_before = false;
                    let mut prev = first(system, nodes, map)?;
                    while prev != NO_NODE && prev != k {
                        let pv = next(system, nodes, prev)?;
                        let pkey = match symbol(system, nodes, prev)? {
                            Some(s) => s,
                            None => Name::new(),
                        };
                        let pword = if pkey.length > 0 {
                            &pkey.get()[1..]
                        } else {
                            pkey.get()
                        };
                        let same = if is_pre {
                            pword == b"cap/requires" || pword == b"cap/pre"
                        } else {
                            pword == b"cap/ensures" || pword == b"cap/post"
                        };
                        if same {
                            seen_before = true;
                            break;
                        }
                        prev = if pv == NO_NODE {
                            NO_NODE
                        } else {
                            next(system, nodes, pv)?
                        };
                    }
                    if !seen_before {
                        out.put(if is_pre { b", :pre [" } else { b", :post [" });
                        let mut first_item = true;
                        let mut cur = k;
                        while cur != NO_NODE {
                            let cv = next(system, nodes, cur)?;
                            let ckey = match symbol(system, nodes, cur)? {
                                Some(s) => s,
                                None => Name::new(),
                            };
                            let cword = if ckey.length > 0 {
                                &ckey.get()[1..]
                            } else {
                                ckey.get()
                            };
                            let same = if is_pre {
                                cword == b"cap/requires" || cword == b"cap/pre"
                            } else {
                                cword == b"cap/ensures" || cword == b"cap/post"
                            };
                            if same && cv != NO_NODE {
                                let mut b = [0u8; 512];
                                match bytes(system, nodes, cv, &mut b) {
                                    Ok(Some(n)) if n > 0 => {
                                        if !first_item {
                                            out.put(b" ");
                                        }
                                        first_item = false;
                                        out.put(&b[..n]);
                                    }
                                    _ => {
                                        return Err(self.uncovered(&[
                                            b"`cap::",
                                            cword,
                                            b"` without a string",
                                        ]));
                                    }
                                }
                            }
                            cur = if cv == NO_NODE {
                                NO_NODE
                            } else {
                                next(system, nodes, cv)?
                            };
                        }
                        out.put(b"]");
                    }
                }
                _ => match crate::typing::cheriot::find(word) {
                    Some(row) => {
                        if row.on == b"pointer-type" {
                            if on == b"function" {
                                self.cheriot_attribute(system, nodes, word, &row, v, out)?
                            }
                        } else if row.on != on {
                            return Err(self.misplaced(&[
                                b"attribute `",
                                word,
                                b"` belongs on a ",
                                row.on,
                                b", not a ",
                                on,
                            ]));
                        } else {
                            self.cheriot_attribute(system, nodes, word, &row, v, out)?
                        }
                    }
                    None => return Err(self.uncovered(&[b"attribute `", word, b"`"])),
                },
            }
            k = next(system, nodes, v)?;
        }
        Ok(())
    }

    pub fn call_attributes_of(&self, name: &[u8]) -> Option<&[u8]> {
        let mut k = 0;
        while k < self.callee_count {
            if &self.callee_names[k][..self.callee_name_lengths[k]] == name {
                return Some(&self.callee_attrs[k][..self.callee_attr_lengths[k]]);
            }
            k += 1;
        }
        None
    }

    pub fn callback_attribute(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
    ) -> Result<bool, Fault> {
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            if let Some(s) = symbol(system, nodes, k)?
                && s.length > 1
                && let Some(row) = crate::typing::cheriot::find(&s.get()[1..])
                && row.on == b"pointer-type"
            {
                return Ok(true);
            }
            let v = next(system, nodes, k)?;
            k = if v == NO_NODE {
                NO_NODE
            } else {
                next(system, nodes, v)?
            };
        }
        Ok(false)
    }

    pub fn foreign_def(
        &mut self,
        system: &mut System,
        c: Name,
        attrs: &Text,
        ty: u32,
    ) -> Result<(), Fault> {
        let mut meta = Text::new();
        meta.put(b", :extern true");
        meta.put(attrs.get());
        self.w(system, b"(def ")?;
        self.write_meta(system, &meta)?;
        self.w(system, c.get())?;
        self.w(system, b" ")?;
        self.spell(system, ty)?;
        self.w(system, b")\n")
    }

    pub fn form(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        self.reach_body = NO_BODY;
        let is_defn = is_head(system, nodes, 0, b"defn")?;
        let is_def = !is_defn && is_head(system, nodes, 0, b"def")?;
        let is_rec = !is_defn
            && !is_def
            && (is_head(system, nodes, 0, b"record")? || is_head(system, nodes, 0, b"union")?);
        if is_defn {
            let name = self.name_at(system, nodes, 0, 1)?;
            let i = self.reach_index(name.get());
            if self.quiet && i != NO_BODY {
                let part = child(system, nodes, 0, 2)?;
                let has_map = is_map(system, nodes, part)?;
                let is_static_inline = has_map
                    && lookup(system, nodes, part, b":static")? != NO_NODE
                    && lookup(system, nodes, part, b":inline")? != NO_NODE;
                let is_extern_inline = !self.cpp
                    && has_map
                    && lookup(system, nodes, part, b":extern")? != NO_NODE
                    && lookup(system, nodes, part, b":inline")? != NO_NODE;
                if !is_extern_inline {
                    self.reach_real_defn[i as usize] = true;
                }
                let pinned =
                    has_map && self.has_pinned_attr(system, nodes, part, is_static_inline)?;
                if is_extern_inline {
                    if !self.reach_root[i as usize] {
                        self.reach_static[i as usize] = true;
                    }
                } else if !self.in_header() || pinned {
                    self.reach_root[i as usize] = true;
                    self.reach_static[i as usize] = false;
                } else if !self.cpp {
                    if has_map && lookup(system, nodes, part, b":static")? != NO_NODE {
                        if !self.reach_root[i as usize] {
                            self.reach_static[i as usize] = true;
                        }
                    } else {
                        self.reach_root[i as usize] = true;
                        self.reach_static[i as usize] = false;
                    }
                } else {
                    let header_inline = (has_map
                        && (lookup(system, nodes, part, b":static")? != NO_NODE
                            || lookup(system, nodes, part, b":private")? != NO_NODE
                            || lookup(system, nodes, part, b":inline")? != NO_NODE
                            || lookup(system, nodes, part, b":cpp/inline")? != NO_NODE
                            || lookup(system, nodes, part, b":cpp/in-class")? != NO_NODE
                            || lookup(system, nodes, part, b":cpp/template")? != NO_NODE
                            || lookup(system, nodes, part, b":cpp/made")? != NO_NODE
                            || lookup(system, nodes, part, b":cpp/constexpr")? != NO_NODE))
                        || name.get().starts_with(b"cxx/_ZNSt")
                        || name.get().starts_with(b"cxx/_ZNKSt")
                        || name.get().starts_with(b"cxx/_ZSt")
                        || name.get().starts_with(b"cxx/_ZN10magic_enum")
                        || name.get().ends_with(b"C1Ev")
                        || name.get().ends_with(b"D1Ev")
                        || name.get().ends_with(b"D0Ev");
                    if header_inline {
                        if !self.reach_root[i as usize] {
                            self.reach_static[i as usize] = true;
                        }
                    } else {
                        self.reach_root[i as usize] = true;
                        self.reach_static[i as usize] = false;
                    }
                }
            }
            self.reach_body = i;
        } else if is_def && self.quiet {
            let at = child(system, nodes, 0, 1)?;
            let (at, _) = const_name(system, nodes, at)?;
            if let Some(name) = symbol(system, nodes, at)? {
                let mut part = child(system, nodes, 0, 2)?;
                let has_map = is_map(system, nodes, part)?;
                let map = if has_map {
                    let m = part;
                    part = next(system, nodes, part)?;
                    m
                } else {
                    NO_NODE
                };
                let init = next(system, nodes, part)?;
                let pinned = has_map && self.has_pinned_attr(system, nodes, map, false)?;
                let is_ext = has_map && lookup(system, nodes, map, b":extern")? != NO_NODE;
                let is_stat = has_map && lookup(system, nodes, map, b":static")? != NO_NODE;
                let dyn_cpp_init = self.cpp
                    && init != NO_NODE
                    && !(has_map && lookup(system, nodes, map, b":cpp/constexpr")? != NO_NODE)
                    && !self.pure_initializer(system, nodes, init)?;
                if self.in_header()
                    && !pinned
                    && ((is_ext && init == NO_NODE) || (is_stat && !dyn_cpp_init))
                {
                    self.reach_body = self.mark_reach_prunable(name.get());
                } else {
                    self.mark_reach_root(name.get());
                    self.reach_body = NO_BODY;
                }
            }
        } else if is_rec && self.quiet && self.cpp {
            let rname = self.name_at(system, nodes, 0, 1)?;
            let part = child(system, nodes, 0, 2)?;
            if is_map(system, nodes, part)? {
                let dtor = lookup(system, nodes, part, b":destructor")?;
                if dtor != NO_NODE
                    && let Some(ds) = symbol(system, nodes, dtor)?
                    && self.reach_dtor_count < REACH_DTORS
                {
                    let di = self.reach_dtor_count;
                    self.reach_dtor_rec[di] = reach_hash(rname.get());
                    self.reach_dtor_fn[di] = reach_hash(ds.get());
                    self.reach_dtor_count += 1;
                }
            }
        } else if self.quiet {
            let part = child(system, nodes, 0, 2)?;
            if is_map(system, nodes, part)? {
                let v = lookup(system, nodes, part, b":alias")?;
                let mut target = [0u8; 4096];
                if v != NO_NODE
                    && let Some(n) = crate::typing::source::bytes(system, nodes, v, &mut target)?
                {
                    self.reach_use(&target[..n]);
                }
            }
        }
        if self.quiet && (self.reach_body != NO_BODY || is_def) {
            self.reach_epoch = self.reach_epoch.wrapping_add(1);
            if self.reach_epoch == 0 {
                let mut si = 0;
                while si < self.reach_count {
                    self.reach_seen[si] = 0;
                    si += 1;
                }
                let mut ti = 0;
                while ti < crate::typing::types::TYPES {
                    self.reach_type_seen[ti] = 0;
                    ti += 1;
                }
                self.reach_epoch = 1;
            }
        }
        let r = self.form_body(system, nodes);
        if r.is_ok() && self.quiet && (self.reach_body != NO_BODY || is_def) {
            let mut c = child(system, nodes, 0, 2)?;
            while c != NO_NODE {
                self.reach_walk(system, nodes, c, 0)?;
                c = next(system, nodes, c)?;
            }
        }
        self.reach_body = NO_BODY;
        r
    }

    pub fn inherit_call_attributes(&self, name: &Name, attrs: &mut Text) {
        let mut found = self.call_attributes_of(name.get());
        if found.is_none()
            && name.get().starts_with(b"cxx/_Z")
            && !has_bytes(attrs.get(), b":cpp/template ")
        {
            let t = attrs.get();
            let key = b":cpp/name \"";
            let mut i = 0;
            while i + key.len() < t.len() {
                if &t[i..i + key.len()] == key {
                    let start = i + key.len();
                    let mut end = start;
                    let mut dotted = false;
                    while end < t.len() && t[end] != b'"' {
                        if t[end] == b'.' {
                            dotted = true;
                        }
                        end += 1;
                    }
                    if !dotted && end > start {
                        found = self.call_attributes_of(&t[start..end]);
                    }
                    break;
                }
                i += 1;
            }
        }
        if let Some(call) = found {
            let mut copy = [0u8; CALLEE_ATTRS];
            let clen = call.len();
            copy[..clen].copy_from_slice(call);
            let mut i = 0;
            while i < clen {
                let mut end = i + 3;
                while end + 2 < clen
                    && !(copy[end] == b',' && copy[end + 1] == b' ' && copy[end + 2] == b':')
                {
                    end += 1;
                }
                if end + 2 >= clen {
                    end = clen;
                }
                let piece = &copy[i..end];
                if piece.len() > 3 && &piece[..3] == b", :" {
                    let mut kend = 3;
                    while kend < piece.len() && piece[kend] != b' ' {
                        kend += 1;
                    }
                    let kname = &piece[3..kend];
                    if !self.has_key(attrs, kname) {
                        attrs.put(piece);
                    }
                }
                i = end;
            }
        }
    }

    pub fn parameter(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
    ) -> Result<u32, Fault> {
        let ty = self.ctype(system, nodes, t)?;
        let e = self.types.get(ty);
        if e.kind == Kind::Array || e.kind == Kind::Vla || e.kind == Kind::Fam {
            return self.types.pointer(e.inner);
        }
        if e.kind == Kind::Function {
            return self.types.pointer(ty);
        }
        Ok(ty)
    }

    pub fn result_call_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        result: u32,
    ) -> Result<u32, Fault> {
        let mut r = result;
        while r != NO_NODE
            && (is_head(system, nodes, r, b"sealed-cap")?
                || is_head(system, nodes, r, b"const")?
                || is_head(system, nodes, r, b"volatile")?
                || is_head(system, nodes, r, b"restrict")?)
        {
            r = child(system, nodes, r, 1)?;
        }
        if r == NO_NODE || !is_head(system, nodes, r, b"attributes")? {
            return Ok(NO_NODE);
        }
        let map = child(system, nodes, r, 1)?;
        if !is_map(system, nodes, map)? || !self.function_attributes_only(system, nodes, map)? {
            return Ok(NO_NODE);
        }
        Ok(map)
    }

    pub fn signature(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
        result: u32,
        unprototyped: bool,
    ) -> Result<u32, Fault> {
        let r = if is_deduced(system, nodes, result)? {
            VOID
        } else {
            self.ctype(system, nodes, result)?
        };
        let mut list = [0u32; 64];
        let mut n = 0;
        let mut variadic = unprototyped;
        let mut c = first(system, nodes, params)?;
        while c != NO_NODE {
            if let Some(s) = symbol(system, nodes, c)?
                && s.is(b"...")
            {
                variadic = true;
                break;
            }
            let t = next(system, nodes, c)?;
            if n == 64 {
                return Err(Fault::new(b"R010", b"more than 64 parameters"));
            }
            let mut pty = self.parameter(system, nodes, t)?;
            c = next(system, nodes, t)?;
            if is_map(system, nodes, c)? {
                if self.callback_attribute(system, nodes, c)? {
                    pty = self.types.callback(pty)?;
                }
                c = next(system, nodes, c)?;
            }
            list[n] = pty;
            n += 1;
        }
        self.types.function(r, &list[..n], variadic)
    }

    pub fn sized(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        ty: u32,
        init: u32,
    ) -> Result<u32, Fault> {
        let t = self.types.get(ty);
        if t.kind != Kind::Array || t.length != NO_LENGTH || init == NO_NODE {
            return Ok(ty);
        }
        let n = get(system, nodes, init)?;
        let length = if n.kind == Atom::Text || n.kind == Atom::Bytes {
            n.text_length + 1
        } else if crate::typing::source::is_head(system, nodes, init, b"wide")?
            || crate::typing::source::is_head(system, nodes, init, b"utf16")?
            || crate::typing::source::is_head(system, nodes, init, b"utf32")?
        {
            let s = child(system, nodes, init, 1)?;
            self.wide_string_len(system, nodes, s)? + 1
        } else if is_vector(system, nodes, init)? {
            let mut c = first(system, nodes, init)?;
            if c != NO_NODE && next(system, nodes, c)? == NO_NODE {
                let cn = get(system, nodes, c)?;
                let e = self.types.get(t.inner);
                if (cn.kind == Atom::Text || cn.kind == Atom::Bytes)
                    && e.kind == Kind::Int
                    && e.size == 1
                {
                    return self.types.array(t.inner, cn.text_length + 1);
                }
            }
            let mut at: u64 = 0;
            let mut high: u64 = 0;
            while c != NO_NODE {
                if crate::typing::source::is_head(system, nodes, c, b"designate")? {
                    let d = child(system, nodes, c, 1)?;
                    let d0 = first(system, nodes, d)?;
                    if crate::typing::source::is_head(system, nodes, d0, b"at")? {
                        let k = child(system, nodes, d0, 1)?;
                        let hi = next(system, nodes, k)?;
                        let bound = if hi != NO_NODE { hi } else { k };
                        match self.constant_value(system, nodes, bound)? {
                            Some(k) if k >= 0 => at = k as u64,
                            _ => {
                                return Err(self.uncovered(&[b"a designator that is not constant"]));
                            }
                        }
                    }
                }
                at += 1;
                if at > high {
                    high = at;
                }
                c = next(system, nodes, c)?;
            }
            high
        } else {
            return Ok(ty);
        };
        self.types.array(t.inner, length)
    }

    pub fn write_map(&mut self, system: &mut System, attrs: &Text) -> Result<(), Fault> {
        if attrs.length == 0 {
            return Ok(());
        }
        if attrs.full {
            return Err(Fault::new(b"R010", b"an attribute map too long to write"));
        }
        self.w(system, b" {")?;
        let mut copy = [0u8; 1024];
        let n = attrs.length - 2;
        copy[..n].copy_from_slice(&attrs.bytes[2..attrs.length]);
        self.w(system, &copy[..n])?;
        self.w(system, b"}")
    }

    pub fn write_meta(&mut self, system: &mut System, attrs: &Text) -> Result<(), Fault> {
        if attrs.length == 0 {
            return Ok(());
        }
        if attrs.full {
            return Err(Fault::new(b"R010", b"an attribute map too long to write"));
        }
        self.w(system, b"^{")?;
        let mut copy = [0u8; 1024];
        let n = attrs.length - 2;
        copy[..n].copy_from_slice(&attrs.bytes[2..attrs.length]);
        self.w(system, &copy[..n])?;
        self.w(system, b"} ")
    }

    fn alias(&self, attrs: &Text) -> Option<Name> {
        let t = attrs.get();
        let key = b":alias \"";
        let mut i = 0;
        while i + key.len() < t.len() {
            if &t[i..i + key.len()] == key {
                let start = i + key.len();
                let mut end = start;
                while end < t.len() && t[end] != b'"' {
                    end += 1;
                }
                return Name::from(&t[start..end]);
            }
            i += 1;
        }
        None
    }

    pub(crate) fn call_attributes(&self, attrs: &Text) -> Option<([u8; CALLEE_ATTRS], usize)> {
        let t = attrs.get();
        let mut out = [0u8; CALLEE_ATTRS];
        let mut n = 0;
        let mut quiet = Text::new();
        let mut i = 0;
        while i < t.len() {
            let mut end = i + 3;
            while end + 2 < t.len() && !(t[end] == b',' && t[end + 1] == b' ' && t[end + 2] == b':')
            {
                end += 1;
            }
            if end + 2 >= t.len() {
                end = t.len();
            }
            let piece = &t[i..end];
            let rest = if piece.len() > 3 {
                &piece[3..]
            } else {
                &[][..]
            };
            if rest.starts_with(b"compartment ")
                || rest.starts_with(b"entry ")
                || rest.starts_with(b"libcall ")
                || rest.starts_with(b"callback ")
                || rest.starts_with(b"interrupts ")
                || rest.starts_with(b"min-stack ")
                || rest.starts_with(b"section ")
                || rest.starts_with(b"weak ")
                || rest.starts_with(b"noreturn ")
                || rest.starts_with(b"cpp/mangled ")
            {
                if n + piece.len() > CALLEE_ATTRS {
                    return None;
                }
                out[n..n + piece.len()].copy_from_slice(piece);
                n += piece.len();
            } else {
                quiet.put(piece);
            }
            i = end;
        }
        if self.forceful(&quiet) {
            return None;
        }
        Some((out, n))
    }

    pub(crate) fn callee_import_symbol(&self, k: usize, out: &mut Text) -> bool {
        if k >= self.callee_count {
            return false;
        }
        let attrs = &self.callee_attrs[k][..self.callee_attr_lengths[k]];
        let comp = match quoted_attr_value(attrs, b":compartment \"") {
            Some(c) => c,
            None => return false,
        };
        let sym = match quoted_attr_value(attrs, b":cpp/mangled \"") {
            Some(m) => m,
            None => {
                let cname = &self.callee_names[k][..self.callee_name_lengths[k]];
                if cname.starts_with(b"c/") {
                    &cname[2..]
                } else if cname.starts_with(b"cxx/") {
                    &cname[4..]
                } else {
                    cname
                }
            }
        };
        out.put(b"__import_");
        out.put(comp);
        out.put(b"_");
        out.put(sym);
        true
    }

    fn cheriot_attribute(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        word: &[u8],
        row: &crate::typing::cheriot::Row,
        v: u32,
        out: &mut Text,
    ) -> Result<(), Fault> {
        let count = crate::typing::cheriot::argument_count(row);
        let mut pieces = [Text::new(), Text::new()];
        if count > 2 {
            return Err(self.uncovered(&[b"attribute `", word, b"` with more than two arguments"]));
        }
        let mut i = 0;
        while i < count {
            let node = if count == 1 {
                v
            } else {
                child(system, nodes, v, i as u32)?
            };
            if node == NO_NODE {
                return Err(self.uncovered(&[b"attribute `", word, b"` needs its arguments"]));
            }
            let kind = crate::typing::cheriot::argument_kind(row, i);
            match kind {
                b"text" | b"permissions" => {
                    let mut b = [0u8; 256];
                    match bytes(system, nodes, node, &mut b) {
                        Ok(Some(n)) => pieces[i].string(&b[..n]),
                        _ => {
                            return Err(self.uncovered(&[
                                b"attribute `",
                                word,
                                b"` needs a string",
                            ]));
                        }
                    }
                }
                b"integer" => match self.constant_value(system, nodes, node)? {
                    Some(n) if n >= 0 => pieces[i].number(n as i64),
                    _ => {
                        return Err(self.uncovered(&[b"attribute `", word, b"` needs a constant"]));
                    }
                },
                b"word" => match symbol(system, nodes, node)? {
                    Some(s) => {
                        pieces[i].put(b":");
                        pieces[i].put(s.get());
                    }
                    None => return Err(self.uncovered(&[b"attribute `", word, b"` needs a name"])),
                },
                _ => {
                    return Err(self.uncovered(&[
                        b"attribute `",
                        word,
                        b"`: the table's argument kind is unknown",
                    ]));
                }
            }
            i += 1;
        }
        out.put(b", ");
        let lisp = row.lisp;
        let mut at = 0;
        while at < lisp.len() {
            if lisp[at] == b'%'
                && at + 1 < lisp.len()
                && (lisp[at + 1] == b'1' || lisp[at + 1] == b'2')
            {
                let p = (lisp[at + 1] - b'1') as usize;
                out.put(pieces[p].get());
                at += 2;
            } else {
                out.put(&lisp[at..at + 1]);
                at += 1;
            }
        }
        Ok(())
    }

    fn constant_initializer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
        ty: u32,
    ) -> Result<(), Fault> {
        let plain = self.types.unqualified(ty)?;
        self.initializer(system, nodes, init, plain, true)
    }

    fn declare(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        self.declare_at(system, nodes, 0)
    }

    pub(crate) fn declare_at(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        root: u32,
    ) -> Result<(), Fault> {
        let name = self.name_at(system, nodes, root, 1)?;
        let mut part = child(system, nodes, root, 2)?;
        let mut attrs = Text::new();
        let mut unprototyped = false;
        if is_map(system, nodes, part)? {
            unprototyped = lookup(system, nodes, part, b":unprototyped")? != NO_NODE;
            self.set_declaring(name.get());
            let r = self.attributes(system, nodes, part, b"function", &mut attrs);
            self.declaring_length = 0;
            r?;
            let params = next(system, nodes, part)?;
            self.declared_accesses(system, nodes, &name, part, params)?;
            part = next(system, nodes, part)?;
        }
        let result = next(system, nodes, part)?;
        let m = self.result_call_attributes(system, nodes, result)?;
        if m != NO_NODE {
            self.set_declaring(name.get());
            let r = self.attributes(system, nodes, m, b"function", &mut attrs);
            self.declaring_length = 0;
            r?;
        }
        let mut ty = self.signature(system, nodes, part, result, unprototyped)?;
        if !self.quiet
            && is_deduced(system, nodes, result)?
            && let Some(prev) = self.decls.find(system, &name)?
            && prev.meaning == Meaning::Function
        {
            let prev_ret = self.types.get(prev.ty).inner;
            if prev_ret != VOID {
                let sig = self.types.get(ty);
                let mut plist = [0u32; 64];
                let mut pi = 0u32;
                while pi < sig.count {
                    plist[pi as usize] = self.types.param(ty, pi);
                    pi += 1;
                }
                ty = self
                    .types
                    .function(prev_ret, &plist[..sig.count as usize], sig.variadic)?;
            }
        }
        self.cpp_note_consts(system, nodes, &name, part, result)?;
        self.function_declaration(system, nodes, name, ty, attrs)
    }

    pub(crate) fn entry_callee_index(&self, sym: &[u8]) -> u16 {
        let mut k = 0usize;
        while k < self.callee_count {
            let cname = &self.callee_names[k][..self.callee_name_lengths[k]];
            let matched = cname == sym
                || (cname.starts_with(b"c/") && &cname[2..] == sym)
                || (cname.starts_with(b"cxx/") && &cname[4..] == sym);
            if matched {
                let attrs = &self.callee_attrs[k][..self.callee_attr_lengths[k]];
                if has_bytes(attrs, b":entry true")
                    && !has_bytes(attrs, b":libcall ")
                    && !has_bytes(attrs, b":callback ")
                {
                    return k as u16;
                }
            }
            k += 1;
        }
        u16::MAX
    }

    fn forceful(&self, attrs: &Text) -> bool {
        self.forceful_except(attrs, b"private")
    }

    fn forceful_except(&self, attrs: &Text, except: &[u8]) -> bool {
        let t = attrs.get();
        let mut i = 0;
        while i + 3 < t.len() {
            if t[i] == b',' && t[i + 1] == b' ' && t[i + 2] == b':' {
                let rest = &t[i + 3..];
                let quiet = (rest.len() >= 7 && &rest[..7] == b"private")
                    || (rest.len() >= 8 && &rest[..8] == b"noreturn")
                    || (rest.len() >= 4 && &rest[..4] == b"used")
                    || (rest.len() >= 5 && &rest[..5] == b"alias")
                    || (rest.len() >= 6 && &rest[..6] == b"inline")
                    || (rest.len() >= 4 && &rest[..4] == b"cpp/")
                    || rest.starts_with(b"no-instrument")
                    || rest.starts_with(b"no-sanitize")
                    || rest.starts_with(b"no-patchable")
                    || rest.starts_with(b"no-cap-relocs")
                    || (self.cpp
                        && (rest.starts_with(b"const true")
                            || rest.starts_with(b"noexcept true")
                            || rest.starts_with(b"explicit true")))
                    || (rest.len() >= except.len() && &rest[..except.len()] == except);
                if !quiet {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    fn form_body(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        self.depth = 0;
        let h = match head(system, nodes, 0)? {
            Some(h) => h,
            None => return Err(self.uncovered(&[b"a top-level form that is not a list"])),
        };
        let r = if h.is(b"ns") {
            self.cpp = crate::typing::cpp::is_cpp(system, nodes)?;
            self.raw(system, nodes, 0)?;
            self.w(system, b"\n")?;
            self.opaque_records(system)?;
            self.aliases(system)
        } else if h.is(b"loc") {
            self.loc(system, nodes, 0)?;
            if !self.quiet && self.flags.prune_headers && self.in_header() {
                self.save_pending_loc();
                Ok(())
            } else {
                self.loc_pending = false;
                self.raw(system, nodes, 0)?;
                self.w(system, b"\n")
            }
        } else if self.cpp && crate::typing::cpp::is_cpp_marker(&h) {
            self.raw(system, nodes, 0)?;
            self.w(system, b"\n")
        } else if h.is(b"declare-record") && self.cpp {
            if self.quiet {
                return Ok(());
            }
            let mut already = false;
            let mut pruned = false;
            let c1 = child(system, nodes, 0, 1)?;
            if let Some(want) = symbol(system, nodes, c1)?
                && let Some(t) = self.find_record_by_name(system, want.get())?
            {
                already = true;
                if self.should_prune_type(t) {
                    pruned = true;
                }
            }
            if already || pruned {
                return Ok(());
            }
            self.raw(system, nodes, 0)?;
            self.w(system, b"\n")
        } else if !self.cpp
            && self.in_header()
            && (h.is(b"deftype")
                || h.is(b"record")
                || h.is(b"union")
                || h.is(b"declare")
                || h.is(b"def"))
        {
            let before = (self.out.length(), self.pending_length, self.nested_length);
            let lengths = self.decls.lengths();
            let (deferred, strings, callees) = (self.deferred, self.strings, self.callee_count);
            let r = if h.is(b"deftype") {
                self.deftype(system, nodes, 0)
            } else if h.is(b"def") {
                self.global(system, nodes)
            } else if h.is(b"declare") {
                self.declare(system, nodes)
            } else {
                self.record(system, nodes, 0, h.is(b"union"))
            };
            match r {
                Err(e)
                    if e.code == b"X005"
                        && before
                            == (self.out.length(), self.pending_length, self.nested_length) =>
                {
                    self.decls.truncate(system, lengths);
                    self.deferred = deferred;
                    self.strings = strings;
                    self.callee_count = callees;
                    let name = self.name_at(system, nodes, 0, 1)?;
                    if (h.is(b"declare") || h.is(b"def")) && !self.note_left_out(name.get()) {
                        return Err(e);
                    }
                    self.w(system, b";; left out, not covered: (")?;
                    self.w(system, h.get())?;
                    self.w(system, b" ")?;
                    self.w(system, name.get())?;
                    self.w(system, b" ..)\n")?;
                    self.note(&[b"`", name.get(), b"` is left out: "]);
                    Ok(())
                }
                r => r,
            }
        } else if !self.quiet && h.is(b"defn") && self.in_header() {
            self.header_function(system, nodes)
        } else if h.is(b"deftype") {
            self.deftype(system, nodes, 0)
        } else if h.is(b"record") || h.is(b"union") {
            self.record(system, nodes, 0, h.is(b"union"))
        } else if h.is(b"enum") {
            self.enumeration(system, nodes, 0)
        } else if h.is(b"def") {
            self.global(system, nodes)
        } else if h.is(b"declare") {
            self.declare(system, nodes)
        } else if h.is(b"defn") {
            self.defun(system, nodes)
        } else if h.is(b"static-assert") {
            self.static_assert(system, nodes, 0)
        } else if h.is(b"asm") {
            self.top_asm(system, nodes)
        } else if h.is(b"defun-not-a-function") {
            Err(self.uncovered(&[b"a function body after a declarator that is not a function"]))
        } else {
            Err(self.uncovered(&[b"top-level `", h.get(), b"`"]))
        };
        r?;
        self.flush(system)
    }

    pub(super) fn function_attributes_only(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
    ) -> Result<bool, Fault> {
        let mut k = first(system, nodes, map)?;
        let mut any = false;
        while k != NO_NODE {
            let ok = match symbol(system, nodes, k)? {
                Some(s) if s.length > 1 => {
                    let w = &s.get()[1..];
                    match crate::typing::cheriot::find(w) {
                        Some(r) => r.on == b"function",
                        None => matches_advisory_type_attr(w),
                    }
                }
                _ => false,
            };
            if !ok {
                return Ok(false);
            }
            any = true;
            let v = next(system, nodes, k)?;
            k = if v == NO_NODE {
                NO_NODE
            } else {
                next(system, nodes, v)?
            };
        }
        Ok(any)
    }

    fn function_declaration(
        &mut self,
        system: &mut System,
        _nodes: &mut Nodes,
        name: Name,
        ty: u32,
        attrs: Text,
    ) -> Result<(), Fault> {
        if let Some(target) = self.alias(&attrs) {
            if self.quiet {
                self.decls.mark(system, &name, false)?;
            }
            let weak = self.has_key(&attrs, b"weak");
            if self.forceful_except(&attrs, b"weak") {
                return Err(self.uncovered(&[
                    b"an attribute beside `alias` on `",
                    name.get(),
                    b"` other than `weak`",
                ]));
            }
            let label = self.asm_label;
            self.asm_label = Text::new();
            let cap = cap_name(&name);
            let t = cap_name(&target);
            if !self.quiet {
                let export_name = if label.length > 0 {
                    match Name::from(label.get()) {
                        Some(n) => n,
                        None => cap,
                    }
                } else {
                    cap
                };
                if label.length > 0 || !self.decls.marked(system, &target, false)? {
                    let already_self =
                        self.decls.marked(system, &export_name, false)? && export_name != name;
                    if !already_self && export_name != t {
                        self.w(system, b"(asm-global (")?;
                        self.w(system, if weak { b".weak " } else { b".globl " })?;
                        self.w(system, export_name.get())?;
                        self.w(system, b") (.set ")?;
                        self.w(system, export_name.get())?;
                        self.w(system, b" ")?;
                        self.w(system, t.get())?;
                        self.w(system, b"))\n")?;
                    } else if already_self && weak {
                        self.w(system, b"(asm-global (.weak ")?;
                        self.w(system, export_name.get())?;
                        self.w(system, b"))\n")?;
                    }
                } else if self.decls.marked(system, &target, true)? {
                    self.w(system, b"(defalias ")?;
                    self.w(system, cap.get())?;
                    if weak {
                        self.w(system, b" {:weak true}")?;
                    }
                    self.w(system, b" ")?;
                    self.w(system, t.get())?;
                    self.w(system, b")\n")?;
                } else if self.deferred_alias_count < self.deferred_aliases.len() {
                    self.deferred_aliases[self.deferred_alias_count] = (cap, t, weak);
                    self.deferred_alias_count += 1;
                }
            }
            return self.decls.add(
                system,
                &Entry {
                    name,
                    cap,
                    meaning: Meaning::Function,
                    ty,
                    value: 0,
                },
            );
        }
        let mut attrs = attrs;
        if self.asm_label.length > 0 && !self.has_key(&attrs, b"cpp/mangled") {
            let mut label_attr = Text::new();
            label_attr.put(b", :cpp/mangled ");
            label_attr.string(self.asm_label.get());
            attrs.put(label_attr.get());
        }
        if let Some((call, n)) = self.call_attributes(&attrs)
            && n > 0
        {
            self.note_callee(&name, &call[..n])?;
            attrs = Text::new();
        }
        if !self.quiet
            && self.forceful_except(&attrs, b"section")
            && !self.decls.marked(system, &name, false)?
        {
            return Err(self.uncovered(&[
                b"a forceful attribute on a declaration of `",
                name.get(),
                b"` (put it on the definition)",
            ]));
        }
        let mut cap = cap_name(&name);
        if self.asm_label.length > 0 {
            let label = self.asm_label;
            self.asm_label = Text::new();
            let label_already_defined = match Name::from(label.get()) {
                Some(ln) => ln != name && self.decls.marked(system, &ln, false)?,
                None => false,
            };
            if self.decls.marked(system, &name, false)? {
                let ri = self.reach_index(name.get());
                let is_real_defn = ri == NO_BODY || self.reach_real_defn[ri as usize];
                if !self.quiet && !label_already_defined && is_real_defn {
                    self.w(system, b"(asm-global (.globl ")?;
                    self.w(system, label.get())?;
                    self.w(system, b") (.set ")?;
                    self.w(system, label.get())?;
                    self.w(system, b" ")?;
                    self.w(system, cap.get())?;
                    self.w(system, b"))\n")?;
                }
            } else if let Some(l) = Name::from(label.get()) {
                cap = foreign_name(&l);
            }
        }
        if !self.quiet && self.decls.marked(system, &name, true)? {
            return Ok(());
        }
        self.decls.add(
            system,
            &Entry {
                name,
                cap,
                meaning: Meaning::Function,
                ty,
                value: 0,
            },
        )
    }

    fn global(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let at = child(system, nodes, 0, 1)?;
        let (at, constant) = const_name(system, nodes, at)?;
        let name = match symbol(system, nodes, at)? {
            Some(s) => s,
            None => return Err(self.uncovered(&[b"a form without a name"])),
        };
        let mut part = child(system, nodes, 0, 2)?;
        let mut attrs = Text::new();
        let mut external = false;
        let mut thread = false;
        let mut map = NO_NODE;
        if is_map(system, nodes, part)? {
            external = lookup(system, nodes, part, b":extern")? != NO_NODE;
            thread = lookup(system, nodes, part, b":_Thread_local")? != NO_NODE
                || lookup(system, nodes, part, b":thread_local")? != NO_NODE;
            map = part;
            part = next(system, nodes, part)?;
        }
        if thread {
            return Err(self.uncovered(&[b"`_Thread_local`"]));
        }
        let init = next(system, nodes, part)?;
        let mut ty =
            if init != NO_NODE && crate::typing::statements::is_auto_shape(system, nodes, part)? {
                let t = self.type_of(system, nodes, init)?;
                self.decay(t)?
            } else {
                let t = self.ctype(system, nodes, part)?;
                self.sized(system, nodes, t, init)?
            };
        if map != NO_NODE {
            let on: &[u8] = if self.types.get(ty).kind == Kind::Function {
                b"function"
            } else {
                if lookup(system, nodes, map, b":cheri_ccallback")? != NO_NODE
                    || lookup(system, nodes, map, b":cheriot_ccallback")? != NO_NODE
                {
                    ty = self.types.callback(ty)?;
                }
                b"variable"
            };
            self.set_declaring(name.get());
            self.attributes(system, nodes, map, on, &mut attrs)?;
            self.declaring_length = 0;
        }
        if self.types.get(ty).kind == Kind::Function {
            let m = self.result_call_attributes(system, nodes, init)?;
            if m != NO_NODE {
                self.set_declaring(name.get());
                let r = self.attributes(system, nodes, m, b"function", &mut attrs);
                self.declaring_length = 0;
                r?;
            }
        }
        let result = self.cpp_fn_result(system, nodes, part)?;
        let (key, mask): (&[u8], u32) = if result != NO_NODE {
            (
                b":cpp/result-const",
                self.cpp_const_levels(system, nodes, result)?,
            )
        } else {
            (b":cpp/const", self.cpp_const_levels(system, nodes, part)?)
        };
        if mask != 0 && !constant {
            attrs.put(b", ");
            crate::typing::cpp::put_const_levels(&mut attrs, key, mask);
        } else if !self.cpp
            && !constant
            && init != NO_NODE
            && self.types.get(ty).kind != Kind::Function
            && self.type_const_levels(system, nodes, part)? & 1 != 0
        {
            attrs.put(b", :cpp/const [0]");
        }
        if self.types.get(ty).kind != Kind::Function {
            self.cpp_fn_consts(system, nodes, part, false, &mut attrs)?;
        }
        let levels = if result == NO_NODE {
            (mask as i64) << 8
        } else {
            0
        };
        if self.types.get(ty).kind == Kind::Function {
            return self.function_declaration(system, nodes, name, ty, attrs);
        }
        if self.quiet {
            self.reach_use_type(ty);
        }
        if is_restrict(system, nodes, part)? {
            attrs.put(b", :restrict true");
        }
        let asm_label = self.asm_label;
        self.asm_label = Text::new();
        if map != NO_NODE
            && lookup(system, nodes, map, b":register")? != NO_NODE
            && asm_label.length > 0
        {
            if let (Some(sn), Some(sr)) = (
                ShortName::from(name.get()),
                ShortName::from(asm_label.get()),
            ) {
                self.add_global_reg(sn, sr);
            }
            if self.decls.find(system, &name)?.is_none() {
                self.decls.add(
                    system,
                    &Entry {
                        name,
                        cap: cap_name(&name),
                        meaning: Meaning::Global,
                        ty,
                        value: 1 | levels,
                    },
                )?;
            }
            return Ok(());
        }
        let is_weak_now = self.has_key(&attrs, b"weak");
        let prev_weak = match self.decls.find(system, &name)? {
            Some(e) => e.meaning == Meaning::Global && (e.value & (1i64 << 60)) != 0,
            None => false,
        };
        let weak_bit: i64 = if is_weak_now || prev_weak {
            1i64 << 60
        } else {
            0
        };
        if prev_weak && !is_weak_now {
            attrs.put(b", :weak true");
        }
        if let Some(target) = self.alias(&attrs) {
            let cap = cap_name(&name);
            let export_name = if asm_label.length > 0 {
                match Name::from(asm_label.get()) {
                    Some(n) => n,
                    None => cap,
                }
            } else {
                cap
            };
            let t = cap_name(&target);
            if !self.quiet {
                let already_self = export_name != name
                    && match self.decls.find(system, &export_name)? {
                        Some(e) => e.cap == export_name,
                        None => false,
                    };
                if !already_self && export_name != t {
                    self.w(system, b"(asm-global ")?;
                    if is_weak_now {
                        self.w(system, b"(.weak ")?;
                    } else {
                        self.w(system, b"(.globl ")?;
                    }
                    self.w(system, export_name.get())?;
                    self.w(system, b") (.set ")?;
                    self.w(system, export_name.get())?;
                    self.w(system, b" ")?;
                    self.w(system, t.get())?;
                    self.w(system, b"))\n")?;
                    let mut fmeta = Text::new();
                    if is_weak_now {
                        fmeta.put(b", :weak true");
                    }
                    self.foreign_def(system, cap, &fmeta, ty)?;
                } else if already_self && is_weak_now {
                    self.w(system, b"(asm-global (.weak ")?;
                    self.w(system, export_name.get())?;
                    self.w(system, b"))\n")?;
                }
            }
            return self.decls.add(
                system,
                &Entry {
                    name,
                    cap,
                    meaning: Meaning::Global,
                    ty,
                    value: 1 | levels | weak_bit,
                },
            );
        }
        if external && init == NO_NODE {
            let mut cap = Text::new();
            cap.put(b"c/");
            if asm_label.length > 0 {
                cap.put(asm_label.get());
            } else {
                cap.put(name.get());
            }
            let c = match Name::from(cap.get()) {
                Some(c) => c,
                None => name,
            };
            let ty = if self.types.get(ty).kind == Kind::Void {
                U8
            } else {
                ty
            };
            if self.quiet {
                let te = self.types.get(ty);
                if te.kind == Kind::Record || te.kind == Kind::Union {
                    self.types.mark_forward(ty);
                }
                if let Some(prev) = self.decls.find(system, &name)? {
                    let needs_weak = weak_bit != 0 && (prev.value & (1i64 << 60)) == 0;
                    let needs_cap = asm_label.length > 0 && prev.cap != c;
                    if needs_weak || needs_cap {
                        let mut updated = prev;
                        if needs_weak {
                            updated.value |= weak_bit;
                        }
                        if needs_cap {
                            updated.cap = c;
                        }
                        self.decls.add(system, &updated)?;
                    }
                    return Ok(());
                }
                return self.decls.add(
                    system,
                    &Entry {
                        name,
                        cap: c,
                        meaning: Meaning::Global,
                        ty,
                        value: 1 | levels | weak_bit,
                    },
                );
            }
            let mut renamed_to_new_cap = false;
            if asm_label.length > 0
                && let Some(prev) = self.decls.find(system, &name)?
                && prev.cap != c
            {
                let mut updated = prev;
                updated.cap = c;
                self.decls.add(system, &updated)?;
                renamed_to_new_cap = true;
            }
            if self.decls.marked(system, &name, true)? && !renamed_to_new_cap {
                return Ok(());
            }
            if self.flags.prune_headers && self.in_header() && self.unreached(name.get()) {
                return Ok(());
            }
            let (emit_cap, mut emit_ty) = match self.decls.find(system, &name)? {
                Some(e) => {
                    let t = if self.types.get(ty).complete {
                        ty
                    } else {
                        e.ty
                    };
                    (e.cap, t)
                }
                None => {
                    self.decls.add(
                        system,
                        &Entry {
                            name,
                            cap: c,
                            meaning: Meaning::Global,
                            ty,
                            value: 1 | levels | weak_bit,
                        },
                    )?;
                    (c, ty)
                }
            };
            let ee = self.types.get(emit_ty);
            if ee.kind == Kind::Record || ee.kind == Kind::Union {
                self.types.mark_forward(emit_ty);
            } else if !ee.complete {
                if ee.kind == Kind::Array && self.types.get(ee.inner).complete {
                    emit_ty = self.types.array(ee.inner, 0)?;
                } else {
                    return Err(self.uncovered(&[
                        b"extern global `",
                        name.get(),
                        b"` of incomplete type",
                    ]));
                }
            }
            self.decls.mark(system, &name, true)?;
            if !self.quiet
                && self.types.get(emit_ty).kind == Kind::Array
                && !self.types.type_emitted(emit_ty)
            {
                if self.deferred_extern_count < DEFERRED_EXTERNS {
                    let i = self.deferred_extern_count;
                    self.deferred_externs[i] = (emit_cap, attrs, emit_ty);
                    self.deferred_extern_done[i] = false;
                    self.deferred_extern_count += 1;
                }
                return Ok(());
            }
            return self.foreign_def(system, emit_cap, &attrs, emit_ty);
        }
        if self.quiet && init != NO_NODE {
            self.decls.mark(system, &name, false)?;
        }
        if !self.quiet && init != NO_NODE {
            self.decls.mark(system, &name, true)?;
        }
        let is_constexpr =
            map != NO_NODE && lookup(system, nodes, map, b":cpp/constexpr")? != NO_NODE;
        let const_val = if self.cpp
            && init != NO_NODE
            && (mask & 1 != 0 || constant || is_constexpr)
            && self.types.is_integer(ty)
        {
            self.constant_value(system, nodes, init)?
        } else {
            None
        };
        let prev_complete_ty = if !self.quiet
            && !self.types.get(ty).complete
            && init == NO_NODE
            && self.types.get(ty).kind == Kind::Array
            && let Some(prev) = self.decls.find(system, &name)?
            && self.types.get(prev.ty).complete
        {
            Some(prev.ty)
        } else {
            None
        };
        let mut effective_asm_label = asm_label;
        if effective_asm_label.length == 0
            && let Some(prev) = self.decls.find(system, &name)?
            && prev.meaning == Meaning::Global
        {
            let pc = prev.cap.get();
            if pc.len() > 2 && pc[0] == b'c' && pc[1] == b'/' && &pc[2..] != name.get() {
                effective_asm_label.put(&pc[2..]);
            }
        }
        let decl_ty = prev_complete_ty.unwrap_or(ty);
        self.decls.add(
            system,
            &Entry {
                name,
                cap: name,
                meaning: if const_val.is_some() {
                    Meaning::ConstGlobal
                } else {
                    Meaning::Global
                },
                ty: decl_ty,
                value: match const_val {
                    Some(v) => v as i64,
                    None => levels | weak_bit,
                },
            },
        )?;
        if !self.quiet
            && self.flags.prune_headers
            && self.in_header()
            && map != NO_NODE
            && lookup(system, nodes, map, b":static")? != NO_NODE
            && self.unreached(name.get())
        {
            return Ok(());
        }
        if !self.types.get(ty).complete {
            let ee = self.types.get(ty);
            if init == NO_NODE && ee.kind == Kind::Array && self.types.get(ee.inner).complete {
                let emit_ty = prev_complete_ty.unwrap_or(self.types.array(ee.inner, 0)?);
                if !self.quiet {
                    let fwd_attrs = Text::new();
                    self.foreign_def(system, name, &fwd_attrs, emit_ty)?;
                }
                return Ok(());
            }
            return Err(self.uncovered(&[b"global `", name.get(), b"` of incomplete type"]));
        }
        if !self.quiet && init == NO_NODE && self.decls.marked(system, &name, false)? {
            if !self.decls.marked(system, &name, true)? {
                self.decls.mark(system, &name, true)?;
                let fwd_attrs = Text::new();
                self.foreign_def(system, name, &fwd_attrs, ty)?;
            }
            return Ok(());
        }
        if !self.quiet {
            self.decls.mark(system, &name, true)?;
        }
        if init != NO_NODE && self.types.is_integer(ty) && only_constexpr(attrs.get()) {
            let n = get(system, nodes, init)?;
            if n.kind == Atom::Integer || n.kind == Atom::Boolean {
                let cap_nm = cap_name(&name);
                self.w(system, b"(def ^:const ")?;
                self.w(system, cap_nm.get())?;
                self.w(system, b" ")?;
                self.spell(system, ty)?;
                self.w(system, b" ")?;
                self.constant_initializer(system, nodes, init, ty)?;
                return self.w(system, b")\n");
            }
        }
        if self.ahead != 0 {
            let saved_ce = self.in_constexpr_global;
            self.in_constexpr_global = is_constexpr;
            let r = self.global_text(system, nodes, &name, constant, &attrs, ty, init);
            self.in_constexpr_global = saved_ce;
            return r;
        }
        let strings = self.strings;
        let saved_ce = self.in_constexpr_global;
        self.in_constexpr_global = is_constexpr;
        self.ahead = 1;
        let r = self.global_text(system, nodes, &name, constant, &attrs, ty, init);
        self.ahead = 0;
        self.in_constexpr_global = saved_ce;
        r?;
        self.flush(system)?;
        self.strings = strings;
        self.in_constexpr_global = is_constexpr;
        self.ahead = 2;
        let r = self.global_text(system, nodes, &name, constant, &attrs, ty, init);
        self.ahead = 0;
        self.in_constexpr_global = saved_ce;
        r?;
        if !self.quiet && effective_asm_label.length > 0 {
            self.w(system, b"(asm-global (.globl ")?;
            self.w(system, effective_asm_label.get())?;
            self.w(system, b") (.set ")?;
            self.w(system, effective_asm_label.get())?;
            self.w(system, b" ")?;
            self.w(system, name.get())?;
            self.w(system, b"))\n")?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn global_text(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        constant: bool,
        attrs: &Text,
        ty: u32,
        init: u32,
    ) -> Result<(), Fault> {
        if self.cpp
            && init != NO_NODE
            && !self.in_constexpr_global
            && !self.pure_initializer(system, nodes, init)?
        {
            self.w(system, b"(def ")?;
            self.write_meta(system, attrs)?;
            self.w(system, name.get())?;
            self.w(system, b" ")?;
            self.spell(system, ty)?;
            self.w(system, b" ")?;
            self.zero(system, ty)?;
            self.w(system, b")\n")?;
            let mut sname = [0u8; 256];
            let nb = name.get();
            let mut sn = 0usize;
            while sn < nb.len() && sn < sname.len() {
                let ch = nb[sn];
                sname[sn] = if ch.is_ascii_alphanumeric() || ch == b'_' {
                    ch
                } else {
                    b'_'
                };
                sn += 1;
            }
            let saved_local = self.local_count;
            let saved_counter = self.counter;
            let saved_hoisted = self.hoisted_count;
            let saved_hoisted_next = self.hoisted_next;
            self.local_count = 0;
            self.counter = 0;
            self.hoisted_count = 0;
            self.hoisted_next = 0;
            self.w(system, b"(defn __cxx_dyn_init_")?;
            self.w(system, &sname[..sn])?;
            self.w(system, b" {:private true} [] unit\n(set! ")?;
            self.w(system, name.get())?;
            self.w(system, b" ")?;
            let r = self.initializer(system, nodes, init, ty, false);
            self.local_count = saved_local;
            self.counter = saved_counter;
            self.hoisted_count = saved_hoisted;
            self.hoisted_next = saved_hoisted_next;
            r?;
            self.w(
                system,
                b"))\n(def ^{:private true, :used true, :section \".init_array\"} __cap_dyn_init_array_",
            )?;
            self.w(system, &sname[..sn])?;
            self.w(system, b" (fn [] unit) __cxx_dyn_init_")?;
            self.w(system, &sname[..sn])?;
            return self.w(system, b")\n");
        }
        self.w(system, b"(def ")?;
        if constant {
            self.w(system, b"^:const ")?;
        } else {
            self.write_meta(system, attrs)?;
        }
        self.w(system, name.get())?;
        self.w(system, b" ")?;
        self.spell(system, ty)?;
        self.w(system, b" ")?;
        if init == NO_NODE {
            self.zero(system, ty)?;
        } else {
            self.constant_initializer(system, nodes, init, ty)?;
        }
        self.w(system, b")\n")
    }

    pub(crate) fn has_key(&self, attrs: &Text, key: &[u8]) -> bool {
        let t = attrs.get();
        let mut i = 0;
        while i + 3 + key.len() <= t.len() {
            if &t[i..i + 3] == b", :" && &t[i + 3..i + 3 + key.len()] == key {
                return true;
            }
            i += 1;
        }
        false
    }

    pub(crate) fn note_callee(&mut self, name: &Name, call: &[u8]) -> Result<(), Fault> {
        let w = name.get();
        if w.len() > CALLEE_NAME {
            return Err(Fault::new(
                b"R010",
                b"a CHERIoT callee's name longer than 128 bytes",
            ));
        }
        let mut k = 0;
        while k < self.callee_count {
            if &self.callee_names[k][..self.callee_name_lengths[k]] == w {
                break;
            }
            k += 1;
        }
        if k == CALLEES {
            return Err(Fault::new(
                b"R010",
                b"more than 1024 CHERIoT callees declared in one unit",
            ));
        }
        if k == self.callee_count {
            self.callee_names[k][..w.len()].copy_from_slice(w);
            self.callee_name_lengths[k] = w.len();
            self.callee_count += 1;
        }
        self.callee_attrs[k][..call.len()].copy_from_slice(call);
        self.callee_attr_lengths[k] = call.len();
        Ok(())
    }

    fn pure_initializer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        init: u32,
    ) -> Result<bool, Fault> {
        if init == NO_NODE {
            return Ok(true);
        }
        if is_vector(system, nodes, init)? {
            let mut c = first(system, nodes, init)?;
            while c != NO_NODE {
                let v = if is_head(system, nodes, c, b"designate")? {
                    child(system, nodes, c, 2)?
                } else {
                    c
                };
                if !self.pure_initializer(system, nodes, v)? {
                    return Ok(false);
                }
                c = next(system, nodes, c)?;
            }
            return Ok(true);
        }
        self.pure(system, nodes, init)
    }

    pub(super) fn quiet_typedef_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
    ) -> Result<bool, Fault> {
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let quiet = match symbol(system, nodes, k)? {
                Some(s) if s.length > 1 => match &s.get()[1..] {
                    b"deprecated"
                    | b"unused"
                    | b"maybe_unused"
                    | b"may_alias"
                    | b"nodebug"
                    | b"gnu/nodebug"
                    | b"clang/nodebug"
                    | b"aligned"
                    | b"gnu/aligned"
                    | b"clang/aligned"
                    | b"transparent_union"
                    | b"warn_unused_result"
                    | b"nonnull"
                    | b"noreturn"
                    | b"designated_init"
                    | b"nonstring"
                    | b"btf_decl_tag"
                    | b"btf_type_tag"
                    | b"cheri_no_subobject_bounds"
                    | b"cheri_no_provenance"
                    | b"cheri_subobject_bounds_use_remaining_size"
                    | b"mode"
                    | b"__mode__" => true,
                    _ => false,
                },
                _ => false,
            };
            if !quiet {
                return Ok(false);
            }
            let v = next(system, nodes, k)?;
            k = if v == NO_NODE {
                NO_NODE
            } else {
                next(system, nodes, v)?
            };
        }
        Ok(true)
    }

    fn top_asm(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Fault> {
        let mut at = child(system, nodes, 0, 1)?;
        if at != NO_NODE && is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        let mut text = [0u8; 4096];
        let n = match bytes(system, nodes, at, &mut text)? {
            Some(n) if n <= text.len() => n,
            _ => return Err(self.uncovered(&[b"top-level `asm` without one string"])),
        };
        let text = &text[..n];
        let mut sec_name = [0u8; 128];
        let mut sec_name_len = 0usize;
        let mut sec_attrs = [0u8; 256];
        let mut sec_attrs_len = 0usize;
        let mut has_section = false;
        let mut forms = [0u8; 8192];
        let mut f = 0;
        let mut simple = true;
        let mut start = 0;
        while start <= text.len() && simple {
            let mut end = start;
            while end < text.len() && text[end] != b'\n' && text[end] != b';' {
                end += 1;
            }
            let line = trim_ascii(&text[start..end]);
            if !line.is_empty() {
                if !has_section
                    && f == 0
                    && let Some((nl, al)) = asm_section_header(line, &mut sec_name, &mut sec_attrs)
                {
                    has_section = true;
                    sec_name_len = nl;
                    sec_attrs_len = al;
                    start = end + 1;
                    continue;
                }
                match asm_line_form(line, &mut forms[f..]) {
                    Some(k) => f += k,
                    None => simple = false,
                }
            }
            start = end + 1;
        }
        if simple && has_section {
            self.w(system, b"(asm-section ")?;
            self.w(system, &sec_name[..sec_name_len])?;
            self.w(system, b" {")?;
            self.w(system, &sec_attrs[..sec_attrs_len])?;
            self.w(system, b"}")?;
            self.w(system, &forms[..f])?;
            return self.w(system, b")\n");
        }
        if simple && f > 0 {
            self.w(system, b"(asm-global")?;
            self.w(system, &forms[..f])?;
            return self.w(system, b")\n");
        }
        self.w(system, b"(asm-text {} \"")?;
        let mut ti = 0;
        while ti < text.len() {
            match text[ti] {
                b'"' => self.w(system, b"\\\"")?,
                b'\\' => self.w(system, b"\\\\")?,
                b'\n' => self.w(system, b"\\n")?,
                b'\t' => self.w(system, b"\\t")?,
                c => self.w(system, &[c])?,
            }
            ti += 1;
        }
        self.w(system, b"\")\n")
    }
}
