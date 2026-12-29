// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::export::adapt::{self, Strategy};
use cap_common::export::blocks;
use cap_common::export::names;
use cap_common::export::walker::ExportWalker;
use cap_common::language::Language;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::text::text_buf::TextBuf;
use cap_common::text::words::one_of;

use crate::problem::Problem;
use crate::scope::item::Item;
use crate::typing::{NAME, Typing, first_dot, last_dot, line_of};
use crate::tys::{UNKNOWN, put};

use super::Placing;

const DROP_FOR: &[u8] = b"Drop for ";

const KEYS: [&[u8]; 23] = [
    b":private",
    b":destructor",
    b":rust/pub",
    b":regions",
    b":const",
    b":unsafe",
    b":derive",
    b":repr",
    b":allow",
    b":mut",
    b":abi",
    b":edition",
    b":async",
    b":gen",
    b":super",
    b":trait",
    b":for",
    b":negative",
    b":macro-export",
    b":rust/macro-export",
    b":packed",
    b":align",
    b":bounds",
];

impl Typing {
    fn allows(&mut self, map: u32, inner: bool) -> Result<(), Problem> {
        if map == NO_NODE || !self.is_map(map)? {
            return Ok(());
        }
        let mut key = self.node(map)?.first;
        while key != NO_NODE {
            let value = self.next(key)?;
            if self.is(key, b":allow")? {
                self.write(if inner { b"#![allow(" } else { b"#[allow(" })?;
                let mut at = self.node(value)?.first;
                let mut first = true;
                while at != NO_NODE {
                    if !first {
                        self.write(b", ")?;
                    }
                    first = false;
                    let mut t = [0u8; NAME];
                    let l = self.word(at, &mut t)?;
                    let s = if l > 0 && t[0] == b':' { 1 } else { 0 };
                    self.path_text(&t[s..l])?;
                    at = self.next(at)?;
                }
                self.write(b")]")?;
                if inner {
                    self.write(b"\n")?;
                } else {
                    self.item_line()?;
                }
            }
            key = self.next(value)?;
        }
        Ok(())
    }

    fn block(&mut self, placing: &mut Placing, owner: &[u8]) -> Result<(), Problem> {
        let cl = placing.owner_length;
        if placing.owner[..cl] == *owner && (placing.open > 0 || owner.is_empty()) {
            return Ok(());
        }
        if owner.is_empty() {
            return self.close_blocks(placing);
        }
        let mut current = [0u8; NAME];
        current[..cl].copy_from_slice(&placing.owner[..cl]);
        let (cs, ce) = self.module_part(&current[..cl])?;
        let (ns, ne) = self.module_part(owner)?;
        let (close, end) = blocks::switch(&current[cs..ce], placing.open, &owner[ns..ne]);
        let common = placing.open - close;
        if close > 0 {
            self.write(b"\n")?;
            let mut k = 0;
            while k < close {
                self.write(b"}")?;
                k += 1;
            }
            if common == 0 {
                self.write(b"\n")?;
            }
        }
        let mut open = common;
        let module = &owner[ns..ne];
        let (before, after) = blocks::opener(Language::Rust, blocks::Block::Segment);
        let mut line = false;
        let mut at = end;
        while let Some((start, j)) = blocks::segment(module, at) {
            self.write(if line { b" " } else { b"\n" })?;
            line = true;
            self.write(before)?;
            self.write(&module[start..j])?;
            self.write(after)?;
            open += 1;
            at = j + 1;
        }
        let ty = if ne == owner.len() {
            b""
        } else if ne > ns {
            &owner[ne + 1..]
        } else {
            &owner[ne..]
        };
        if !ty.is_empty() {
            self.write(if line { b" " } else { b"\n" })?;
            let full = &owner[ns..];
            let key = self.key(b"r/", full);
            let r = self.scope.item(&mut self.system, &key.0[..key.1])?;
            self.write(b"impl")?;
            let regions = if r.item == Item::Record && r.ty != UNKNOWN {
                self.text(r.ty)
            } else {
                crate::typing::text::Text::new()
            };
            let declared = self.generic_impl;
            let names = self.generic_impl_names;
            self.angled(regions.get(), declared.get())?;
            self.write(b" ")?;
            self.write(&owner[..ns])?;
            self.write(ty)?;
            self.angled(regions.get(), names.get())?;
            self.write_where(true)?;
            self.write(b" {")?;
            open += 1;
        }
        placing.owner[..owner.len()].copy_from_slice(owner);
        placing.owner_length = owner.len();
        placing.open = open;
        self.here[..module.len()].copy_from_slice(module);
        self.here_length = module.len();
        self.in_mod = ne > ns;
        self.depth = 1;
        Ok(())
    }

    fn block_uses(
        &mut self,
        first: u32,
        seen: &mut [u8; 512],
        seen_length: &mut usize,
    ) -> Result<(), Problem> {
        let mut at = first;
        while at != NO_NODE {
            let n = self.node(at)?;
            if n.kind == Kind::Symbol {
                let mut w = [0u8; NAME];
                let wl = self.word(at, &mut w)?;
                let key = self.key(b"U/", &w[..wl]);
                let short = match last_dot(&w[..wl]) {
                    Some(d) => &w[d + 1..wl],
                    None => &w[..wl],
                };
                let skey = self.key(b"S/", short);
                if wl > 0
                    && self.scope.item(&mut self.system, &key.0[..key.1])?.item == Item::Value
                    && self.scope.item(&mut self.system, &skey.0[..skey.1])?.item == Item::Value
                    && !line_of(&seen[..*seen_length], &w[..wl])
                    && *seen_length + wl < seen.len()
                {
                    seen[*seen_length..*seen_length + wl].copy_from_slice(&w[..wl]);
                    seen[*seen_length + wl] = b'\n';
                    *seen_length += wl + 1;
                    self.item_line()?;
                    self.write(b"use ")?;
                    self.path_text(&w[..wl])?;
                    self.write(b";")?;
                }
            } else if n.first != NO_NODE {
                self.block_uses(n.first, seen, seen_length)?;
            }
            at = self.next(at)?;
        }
        Ok(())
    }

    pub(super) fn close_blocks(&mut self, placing: &mut Placing) -> Result<(), Problem> {
        if placing.open > 0 {
            self.write(b"\n")?;
            let mut i = 0;
            while i < placing.open {
                self.write(b"}")?;
                i += 1;
            }
            self.write(b"\n")?;
        }
        placing.open = 0;
        placing.owner_length = 0;
        self.depth = 0;
        self.in_mod = false;
        self.here_length = 0;
        Ok(())
    }

    fn dotted(&mut self, name: &[u8]) -> Result<(), Problem> {
        let mut start = 0;
        loop {
            let end = names::segment_end(name, start);
            if start > 0 {
                self.write(names::separator(Language::Rust))?;
            }
            self.write(&name[start..end])?;
            if end == name.len() {
                return Ok(());
            }
            start = end + 1;
        }
    }

    fn export_deftype(&mut self, name: &[u8]) -> Result<(), Problem> {
        let mut at = self.child(0, 2)?;
        self.write(b"\n")?;
        self.item_line()?;
        let mut mapped = false;
        if self.is_map(at)? {
            self.visibility(at)?;
            at = self.next(at)?;
            mapped = true;
        }
        let mut h = [0u8; NAME];
        let hl = self.head(at, &mut h)?;
        if &h[..hl] == b"opaque" {
            return self.export_opaque(at, name);
        }
        if !mapped {
            self.write(b"pub ")?;
        }
        self.write(b"type ")?;
        self.write(name)?;
        self.write(b" = ")?;
        self.rust_type(at)?;
        self.write(b";")
    }

    fn export_defun(
        &mut self,
        name: &[u8],
        known: &[u8],
        trait_method: bool,
    ) -> Result<(), Problem> {
        let mut at = self.child(0, 2)?;
        let mut map = NO_NODE;
        if self.is_map(at)? {
            map = at;
            at = self.next(at)?;
        }
        let params = at;
        let result = self.next(params)?;
        let body = self.next(result)?;
        self.write(b"\n")?;
        self.item_line()?;
        self.allows(map, false)?;
        self.owners(params, result)?;
        if !(name == b"main" && self.depth == 0) && !trait_method {
            self.visibility(map)?;
        }
        if self.flag(map, b":const")? {
            self.write(b"const ")?;
        }
        if self.flag(map, b":async")? {
            self.write(b"async ")?;
        }
        if self.flag(map, b":gen")? {
            self.write(b"gen ")?;
        }
        if self.flag(map, b":unsafe")? {
            self.write(b"unsafe ")?;
        }
        self.write(b"fn ")?;
        self.write(name)?;
        let mut text = [0u8; NAME];
        let mut w = TextBuf::new(&mut text);
        self.collect_regions(params, &mut w, known)?;
        self.collect_regions(result, &mut w, known)?;
        let l = w.len();
        self.write_generics(&text[..l])?;
        self.parameters(params, b"")?;
        let mut from_self_slice = false;
        if !known.is_empty() && !known.contains(&b',') && !known.contains(&b' ') {
            let mut sh = [0u8; NAME];
            let sl = self.head(result, &mut sh)?;
            if &sh[..sl] == b"slice" || &sh[..sl] == b"slice-mut" {
                let mut at = self.node(result)?.first;
                let mut has_region = false;
                while at != NO_NODE {
                    if self.is(at, b":region")? {
                        has_region = true;
                    } else if self.is(at, b":from")? {
                        let target = self.next(at)?;
                        if target != NO_NODE && self.is(target, b"self")? {
                            from_self_slice = true;
                        }
                    }
                    at = self.next(at)?;
                }
                if has_region {
                    from_self_slice = false;
                }
            }
        }
        if self.is_slice_value(result)? || from_self_slice {
            let mut r = [0u8; NAME];
            let rl = if from_self_slice {
                0
            } else {
                self.shared_region(params, &mut r)?
            };
            self.write(b" -> &")?;
            if from_self_slice {
                self.write(known)?;
                self.write(b" ")?;
            } else if rl > 0 {
                self.write(b"'")?;
                self.write(&r[..rl])?;
                self.write(b" ")?;
            }
            let mut sh = [0u8; NAME];
            let sl = self.head(result, &mut sh)?;
            if &sh[..sl] == b"slice-mut" {
                self.write(b"mut ")?;
            }
            let element = self.child(result, 1)?;
            self.write(b"[")?;
            self.rust_type(element)?;
            self.write(b"]")?;
        } else {
            self.result_type(result)?;
        }
        self.write_where(false)?;
        self.write(b" {")?;
        self.depth += 1;
        let mut seen = [0u8; 512];
        let mut seen_length = 0;
        self.block_uses(body, &mut seen, &mut seen_length)?;
        self.statements(body, true)?;
        self.depth -= 1;
        self.item_line()?;
        self.write(b"}")
    }

    fn export_enum(&mut self, name: &[u8]) -> Result<(), Problem> {
        let map = self.child(0, 2)?;
        let cases = self.last_vector(0)?;
        self.write(b"\n")?;
        self.item_line()?;
        self.item_attributes(map)?;
        self.write(b"enum ")?;
        self.write(name)?;
        self.write(b" {")?;
        let mut at = self.node(cases)?.first;
        while at != NO_NODE {
            let value = self.next(at)?;
            self.depth += 1;
            self.item_line()?;
            self.depth -= 1;
            self.copy(at)?;
            if value != NO_NODE && self.node(value)?.kind == Kind::Integer {
                self.write(b" = ")?;
                self.copy(value)?;
                at = self.next(value)?;
            } else {
                at = value;
            }
            self.write(b",")?;
        }
        self.item_line()?;
        self.write(b"}")
    }

    fn export_extern(&mut self, name: &[u8]) -> Result<(), Problem> {
        let mut at = self.child(0, 2)?;
        let mut map = NO_NODE;
        if self.is_map(at)? {
            map = at;
            at = self.next(at)?;
        }
        let result = self.next(at)?;
        let abi = self.map_value(map, b":abi")?;
        self.write(b"\n")?;
        self.item_line()?;
        self.write(b"unsafe extern \"")?;
        if abi != NO_NODE {
            let mut t = [0u8; NAME];
            let l = self.word(abi, &mut t)?;
            let s = if l > 0 && t[0] == b':' { 1 } else { 0 };
            let mut up = [0u8; NAME];
            let mut i = s;
            while i < l {
                up[i - s] = if t[i] == b'c' && l - s == 1 {
                    b'C'
                } else {
                    t[i]
                };
                i += 1;
            }
            self.write(&up[..l - s])?;
        } else {
            self.write(b"C")?;
        }
        self.write(b"\" {")?;
        self.depth += 1;
        self.item_line()?;
        self.allows(map, false)?;
        self.owners(at, result)?;
        if self.map_value(map, b":rust/pub")? != NO_NODE {
            self.visibility(map)?;
        }
        self.write(b"fn ")?;
        self.write(name)?;
        self.parameters(at, b"")?;
        self.result_type(result)?;
        self.write(b";")?;
        self.depth -= 1;
        self.item_line()?;
        self.write(b"}")
    }

    fn export_impl(&mut self) -> Result<(), Problem> {
        let mut at = self.child(0, 1)?;
        let mut map = NO_NODE;
        if at != NO_NODE && self.is_map(at)? {
            map = at;
            at = self.next(at)?;
        }
        let params = at;
        let first_item = if params != NO_NODE {
            self.next(params)?
        } else {
            NO_NODE
        };
        self.write(b"\n")?;
        self.item_line()?;
        self.allows(map, false)?;
        if self.flag(map, b":unsafe")? {
            self.write(b"unsafe ")?;
        }
        self.write(b"impl")?;
        self.write_param_list(params)?;
        self.write(b" ")?;
        let tr = self.map_value(map, b":trait")?;
        if tr != NO_NODE {
            if self.flag(map, b":negative")? {
                self.write(b"!")?;
            }
            self.rust_type(tr)?;
            self.write(b" for ")?;
        }
        let target = self.map_value(map, b":for")?;
        if target != NO_NODE {
            self.rust_type(target)?;
        }
        self.write(b" {")?;
        self.depth += 1;
        let mut item = first_item;
        while item != NO_NODE {
            self.export_member_item(item, true)?;
            item = self.next(item)?;
        }
        self.depth -= 1;
        self.item_line()?;
        self.write(b"}")
    }

    fn export_import(&mut self) -> Result<(), Problem> {
        let path = self.child(0, 1)?;
        let mut t = [0u8; NAME];
        let l = self.word(path, &mut t)?;
        let list = self.next(path)?;
        if list != NO_NODE
            && self.node(list)?.kind == Kind::List
            && self.node(list)?.first == NO_NODE
            && self.next(list)? == NO_NODE
        {
            let ml = self.module_length;
            let child = if l > 5 && &t[..5] == b"self." {
                5
            } else if ml > 0 && l > ml + 1 && t[..ml] == self.module[..ml] && t[ml] == b'.' {
                ml + 1
            } else {
                0
            };
            if child > 0 && !t[child..l].contains(&b'.') {
                self.write(b"\npub mod ")?;
                self.write(&t[child..l])?;
                return self.write(b";");
            }
        }
        let (names, aliased) = self.self_aliases(list, &t[..l])?;
        if names > 0 && names == aliased {
            return Ok(());
        }
        self.write(b"\nuse ")?;
        let c = self.crate_length;
        if c > 0 && l >= c && t[..c] == self.module[..c] && (l == c || t[c] == b'.') {
            let mut x = [0u8; NAME];
            x[..5].copy_from_slice(b"crate");
            x[5..5 + l - c].copy_from_slice(&t[c..l]);
            self.path_text(&x[..5 + l - c])?;
        } else {
            self.path(path)?;
        }
        let mut at = self.next(path)?;
        let renamed = self.is(at, b":as")?;
        if renamed {
            let n = self.next(at)?;
            self.write(b" as ")?;
            self.copy(n)?;
            at = self.next(n)?;
        }
        if at != NO_NODE && self.node(at)?.first == NO_NODE && !renamed {
            self.write(b"::{}")?;
        } else if at != NO_NODE && self.glob(at)? {
            self.write(b"::*")?;
        } else if at != NO_NODE && self.node(at)?.first != NO_NODE {
            self.write(b"::{")?;
            let mut each = self.node(at)?.first;
            let mut first = true;
            while each != NO_NODE {
                let after = self.next(each)?;
                if !self.is(each, b":as")? && self.is(after, b":as")? {
                    let alias = self.next(after)?;
                    if self.is_self_alias(each, alias, &t[..l])? {
                        each = self.next(alias)?;
                        continue;
                    }
                }
                if self.is(each, b":as")? {
                    self.write(b" as ")?;
                    each = self.next(each)?;
                    self.copy(each)?;
                } else {
                    if !first {
                        self.write(b", ")?;
                    }
                    self.copy(each)?;
                }
                first = false;
                each = self.next(each)?;
            }
            self.write(b"}")?;
        }
        self.write(b";")
    }

    pub(super) fn export_item(&mut self, placing: &mut Placing) -> Result<(), Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(0, &mut h)?;
        let name_node = self.child(0, 1)?;
        let mut name = [0u8; NAME];
        let nl = self.word(name_node, &mut name)?;
        let head = &h[..hl];
        let name = &name[..nl];
        if head == b"template" {
            return self.export_template(placing);
        }
        if head == b"impl" {
            self.block(placing, b"")?;
            return self.export_impl();
        }
        if head == b"static-assert" {
            self.block(placing, b"")?;
            return self.export_static_assert();
        }
        if head == b"reexport" {
            self.block(placing, b"")?;
            return self.export_reexport();
        }
        if head == b"macro-item" {
            self.block(placing, b"")?;
            return self.export_macro_item();
        }
        if (head == b"defn" || head == b"declare" || head == b"record")
            && crate::instance::is_instance(name)
        {
            return Ok(());
        }
        self.temp = 0;
        self.scope.leave(0);
        let key = self.key(b"E/", name);
        let destructor = head == b"defn"
            && self.scope.item(&mut self.system, &key.0[..key.1])?.item == Item::Function;
        if head != b"ns" && head != b"import" {
            let owner = match last_dot(name) {
                Some(d)
                    if head != b"record"
                        && head != b"variant"
                        && head != b"enum"
                        && head != b"union"
                        && head != b"trait"
                        && head != b"defmacro-rules" =>
                {
                    &name[..d]
                }
                Some(d) if self.is_module_path(&name[..d])? => &name[..d],
                _ => b"",
            };
            if destructor && !owner.is_empty() {
                let mut d = [0u8; NAME];
                let mut w = TextBuf::new(&mut d);
                put(&mut w, DROP_FOR);
                put(&mut w, owner);
                let dl = w.len();
                self.block(placing, &d[..dl])?;
            } else {
                self.block(placing, owner)?;
            }
        } else if head == b"import" {
            self.block(placing, b"")?;
        }
        let short = match last_dot(name) {
            Some(d) => &name[d + 1..],
            None => name,
        };
        let mut s = [0u8; NAME];
        s[..short.len()].copy_from_slice(short);
        let short = &s[..short.len()];
        let map = self.child(0, 2)?;
        self.known_keys(map)?;
        if head == b"ns" && name.len() <= self.module.len() {
            self.module[..name.len()].copy_from_slice(name);
            self.module_length = name.len();
            let mut c = 0;
            while c < name.len() && name[c] != b'.' {
                c += 1;
            }
            self.crate_length = c;
        }
        match head {
            b"ns" => self.export_module(),
            b"import" => self.export_import(),
            b"record" => self.export_record(short),
            b"union" => self.export_union(short),
            b"trait" => self.export_trait(short),
            b"defmacro-rules" => self.export_macro_rules(short),
            b"variant" => self.export_variant(short),
            b"enum" => self.export_enum(short),
            b"deftype" => self.export_deftype(short),
            b"defconst" | b"defglobal" => self.export_value(head == b"defglobal", short),
            b"extern" => self.export_extern(short),
            b"defn" => {
                let mut owner = [0u8; NAME];
                let ol = placing.owner_length;
                owner[..ol].copy_from_slice(&placing.owner[..ol]);
                let known = self.impl_regions(&owner[..if placing.open > 0 { ol } else { 0 }])?;
                self.export_defun(short, known.get(), destructor)
            }
            b"tagbody"
                if adapt::strategy_for(head, Language::Rust) == Strategy::StateMachineLoop =>
            {
                let _walker = ExportWalker::new(Language::Rust, true);
                self.tagbody_rust(0)
            }
            _ => {
                self.outside(&[b"`", head, b"` is not expressible in base Rust"]);
                Ok(())
            }
        }
    }

    fn export_macro_item(&mut self) -> Result<(), Problem> {
        let name = self.child(0, 1)?;
        let args = self.next(name)?;
        self.write(b"\n")?;
        self.item_line()?;
        self.path(name)?;
        self.write(b"!")?;
        let mut is_brace = false;
        if args != NO_NODE {
            let mut h = [0u8; NAME];
            let hl = self.head(args, &mut h)?;
            if &h[..hl] == b"meta" {
                let map = self.child(args, 1)?;
                let delim = self.map_value(map, b":delim")?;
                if delim != NO_NODE {
                    let dn = self.node(delim)?;
                    if dn.kind == Kind::Text && dn.text_length == 1 {
                        let b = self.text_byte(delim, 0)?;
                        is_brace = b == b'{';
                    }
                }
            }
            self.macro_tree_rust(args, true)?;
        } else {
            self.write(b"()")?;
        }
        if !is_brace {
            self.write(b";")?;
        }
        Ok(())
    }

    fn export_macro_rules(&mut self, name: &[u8]) -> Result<(), Problem> {
        let mut at = self.child(0, 2)?;
        let mut map = NO_NODE;
        if at != NO_NODE && self.is_map(at)? {
            map = at;
            at = self.next(at)?;
        }
        let arms = at;
        self.write(b"\n")?;
        self.item_line()?;
        if map != NO_NODE
            && (self.flag(map, b":macro-export")? || self.flag(map, b":rust/macro-export")?)
        {
            self.write(b"#[macro_export]")?;
            self.item_line()?;
        }
        self.write(b"macro_rules! ")?;
        self.write(name)?;
        self.write(b" {")?;
        self.depth += 1;
        if arms != NO_NODE {
            let mut arm = self.node(arms)?.first;
            while arm != NO_NODE {
                let pat = self.node(arm)?.first;
                let tmpl = if pat != NO_NODE {
                    self.next(pat)?
                } else {
                    NO_NODE
                };
                self.item_line()?;
                self.write(b"(")?;
                if pat != NO_NODE {
                    self.macro_tree_rust(pat, false)?;
                }
                self.write(b") => {")?;
                if tmpl != NO_NODE {
                    self.macro_tree_rust(tmpl, false)?;
                }
                self.write(b"};")?;
                arm = self.next(arm)?;
            }
        }
        self.depth -= 1;
        self.item_line()?;
        self.write(b"}")
    }

    fn export_member_item(&mut self, item: u32, in_impl: bool) -> Result<(), Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(item, &mut h)?;
        let head = &h[..hl];
        if head == b"loc" {
            return Ok(());
        }
        self.item_line()?;
        match head {
            b"declare-type" => {
                let name = self.child(item, 1)?;
                let map = self.next(name)?;
                self.write(b"type ")?;
                self.copy(name)?;
                let bounds = self.map_value(map, b":bounds")?;
                if bounds != NO_NODE {
                    self.bounds_rust(bounds, b": ")?;
                }
                self.write(b";")
            }
            b"deftype" => {
                let name = self.child(item, 1)?;
                let ty = self.next(name)?;
                self.write(b"type ")?;
                self.copy(name)?;
                self.write(b" = ")?;
                self.rust_type(ty)?;
                self.write(b";")
            }
            b"defconst" => {
                let name = self.child(item, 1)?;
                let mut ty = self.next(name)?;
                if ty != NO_NODE && self.is_map(ty)? {
                    ty = self.next(ty)?;
                }
                let val = self.next(ty)?;
                self.write(b"const ")?;
                self.copy(name)?;
                self.write(b": ")?;
                self.rust_type(ty)?;
                self.write(b" = ")?;
                self.expression_rust(val)?;
                self.write(b";")
            }
            b"declare" => {
                let name = self.child(item, 1)?;
                let mut at = self.next(name)?;
                let mut map = NO_NODE;
                if at != NO_NODE && self.is_map(at)? {
                    map = at;
                    at = self.next(at)?;
                }
                let params = at;
                let result = self.next(params)?;
                if self.flag(map, b":const")? && self.node(params)?.first == NO_NODE {
                    self.write(b"const ")?;
                    self.copy(name)?;
                    self.write(b": ")?;
                    self.rust_type(result)?;
                    return self.write(b";");
                }
                if self.flag(map, b":const")? {
                    self.write(b"const ")?;
                }
                if self.flag(map, b":async")? {
                    self.write(b"async ")?;
                }
                if self.flag(map, b":gen")? {
                    self.write(b"gen ")?;
                }
                if self.flag(map, b":unsafe")? {
                    self.write(b"unsafe ")?;
                }
                self.write(b"fn ")?;
                self.copy(name)?;
                self.parameters(params, b"")?;
                self.result_type(result)?;
                self.write(b";")
            }
            b"defn" => {
                let name = self.child(item, 1)?;
                let mut at = self.next(name)?;
                let mut map = NO_NODE;
                if at != NO_NODE && self.is_map(at)? {
                    map = at;
                    at = self.next(at)?;
                }
                let params = at;
                let result = self.next(params)?;
                let body = self.next(result)?;
                if in_impl && self.map_value(map, b":rust/pub")? != NO_NODE {
                    self.visibility(map)?;
                }
                if self.flag(map, b":const")? {
                    self.write(b"const ")?;
                }
                if self.flag(map, b":async")? {
                    self.write(b"async ")?;
                }
                if self.flag(map, b":gen")? {
                    self.write(b"gen ")?;
                }
                if self.flag(map, b":unsafe")? {
                    self.write(b"unsafe ")?;
                }
                self.write(b"fn ")?;
                self.copy(name)?;
                self.parameters(params, b"")?;
                self.result_type(result)?;
                self.write(b" {")?;
                self.depth += 1;
                self.statements(body, true)?;
                self.depth -= 1;
                self.item_line()?;
                self.write(b"}")
            }
            _ => Ok(()),
        }
    }

    fn export_module(&mut self) -> Result<(), Problem> {
        let map = self.child(0, 2)?;
        self.allows(map, true)
    }

    fn export_opaque(&mut self, at: u32, name: &[u8]) -> Result<(), Problem> {
        let first = self.child(at, 1)?;
        let map = if first == NO_NODE {
            NO_NODE
        } else {
            self.next(first)?
        };
        let size = self.map_value(map, b":size")?;
        let align = self.map_value(map, b":align")?;
        if size == NO_NODE || align == NO_NODE {
            return self.write(b"// opaque: defined in Rust elsewhere");
        }
        self.write(b"const _: () = assert!(size_of::<")?;
        self.write(name)?;
        self.write(b">() == ")?;
        self.copy(size)?;
        self.write(b" && align_of::<")?;
        self.write(name)?;
        self.write(b">() == ")?;
        self.copy(align)?;
        self.write(b");")
    }

    fn export_record(&mut self, name: &[u8]) -> Result<(), Problem> {
        let map = self.child(0, 2)?;
        let fields = self.last_vector(0)?;
        self.write(b"\n")?;
        self.item_line()?;
        self.item_attributes(map)?;
        self.write(b"struct ")?;
        self.write(name)?;
        let regions = self.regions_of(fields)?;
        let x = if regions != UNKNOWN {
            self.text(regions)
        } else {
            crate::typing::text::Text::new()
        };
        self.write_generics(x.get())?;
        let kind = self.field_kind(fields)?;
        if kind != 1 {
            self.write_where(false)?;
        }
        self.field_list(fields, kind, true)?;
        if kind != 2 {
            self.write(b";")?;
        }
        Ok(())
    }

    fn export_reexport(&mut self) -> Result<(), Problem> {
        let path = self.child(0, 1)?;
        let list = self.next(path)?;
        self.write(b"\npub use ")?;
        self.path(path)?;
        if list != NO_NODE && self.node(list)?.first != NO_NODE {
            if self.glob(list)? {
                self.write(b"::*")?;
            } else {
                self.write(b"::{")?;
                let mut each = self.node(list)?.first;
                let mut first = true;
                while each != NO_NODE {
                    if self.is(each, b":as")? {
                        self.write(b" as ")?;
                        each = self.next(each)?;
                        self.copy(each)?;
                    } else {
                        if !first {
                            self.write(b", ")?;
                        }
                        self.copy(each)?;
                    }
                    first = false;
                    each = self.next(each)?;
                }
                self.write(b"}")?;
            }
        }
        self.write(b";")
    }

    fn export_static_assert(&mut self) -> Result<(), Problem> {
        let cond = self.child(0, 1)?;
        let msg = self.next(cond)?;
        self.write(b"\nconst _: () = assert!(")?;
        self.expression_rust(cond)?;
        if msg != NO_NODE {
            self.write(b", ")?;
            self.copy(msg)?;
        }
        self.write(b");")
    }

    fn export_trait(&mut self, name: &[u8]) -> Result<(), Problem> {
        let mut at = self.child(0, 2)?;
        let mut map = NO_NODE;
        if at != NO_NODE && self.is_map(at)? {
            map = at;
            at = self.next(at)?;
        }
        let params = at;
        let first_item = if params != NO_NODE {
            self.next(params)?
        } else {
            NO_NODE
        };
        self.write(b"\n")?;
        self.item_line()?;
        self.item_attributes(map)?;
        if self.flag(map, b":unsafe")? {
            self.write(b"unsafe ")?;
        }
        self.write(b"trait ")?;
        self.write(name)?;
        self.write_param_list(params)?;
        let sup = self.map_value(map, b":super")?;
        if sup != NO_NODE {
            self.bounds_rust(sup, b": ")?;
        }
        self.write(b" {")?;
        self.depth += 1;
        let mut item = first_item;
        while item != NO_NODE {
            self.export_member_item(item, false)?;
            item = self.next(item)?;
        }
        self.depth -= 1;
        self.item_line()?;
        self.write(b"}")
    }

    fn export_union(&mut self, name: &[u8]) -> Result<(), Problem> {
        let map = self.child(0, 2)?;
        let fields = self.last_vector(0)?;
        self.write(b"\n")?;
        self.item_line()?;
        self.item_attributes(map)?;
        self.write(b"union ")?;
        self.write(name)?;
        let regions = self.regions_of(fields)?;
        let x = if regions != UNKNOWN {
            self.text(regions)
        } else {
            crate::typing::text::Text::new()
        };
        self.write_generics(x.get())?;
        self.write_where(false)?;
        let kind = self.field_kind(fields)?;
        if kind == 0 {
            self.write(b" {}")
        } else {
            self.field_list(fields, 2, true)
        }
    }

    fn export_value(&mut self, global: bool, name: &[u8]) -> Result<(), Problem> {
        let mut at = self.child(0, 2)?;
        let mut map = NO_NODE;
        if self.is_map(at)? {
            map = at;
            at = self.next(at)?;
        }
        let value = self.next(at)?;
        self.write(b"\n")?;
        self.item_line()?;
        if global {
            self.visibility(map)?;
        } else {
            self.write(b"pub ")?;
        }
        self.write(if global { b"static " } else { b"const " })?;
        if self.flag(map, b":mut")? {
            self.write(b"mut ")?;
        }
        self.write(name)?;
        self.write(b": ")?;
        let mut vh = [0u8; NAME];
        let vl = self.head(value, &mut vh)?;
        if global && &vh[..vl] == b"include-bytes" {
            self.write(b"&[u8]")?;
        } else {
            self.rust_type(at)?;
        }
        self.write(b" = ")?;
        self.value_of_type(at, value)?;
        self.write(b";")
    }

    fn export_variant(&mut self, name: &[u8]) -> Result<(), Problem> {
        let map = self.child(0, 2)?;
        let cases = self.last_vector(0)?;
        self.write(b"\n")?;
        self.item_line()?;
        self.item_attributes(map)?;
        self.write(b"enum ")?;
        self.write(name)?;
        let regions = self.map_value(map, b":regions")?;
        if regions != NO_NODE && self.node(regions)?.kind == Kind::List {
            let mut r = self.node(regions)?.first;
            let mut first = true;
            while r != NO_NODE {
                self.write(if first { b"<'" } else { b", '" })?;
                first = false;
                let mut t = [0u8; NAME];
                let l = self.word(r, &mut t)?;
                self.write(&t[..l])?;
                r = self.next(r)?;
            }
            if !first {
                self.write(b">")?;
            }
        }
        self.write(b" {")?;
        let mut at = self.node(cases)?.first;
        while at != NO_NODE {
            let fields = self.next(at)?;
            self.depth += 1;
            self.item_line()?;
            self.copy(at)?;
            let kind = self.field_kind(fields)?;
            self.depth += 1;
            self.field_list(fields, kind, false)?;
            self.depth -= 2;
            self.write(b",")?;
            at = self.next(fields)?;
        }
        self.item_line()?;
        self.write(b"}")
    }

    fn field_list(&mut self, fields: u32, kind: u32, item: bool) -> Result<(), Problem> {
        if kind == 0 {
            return Ok(());
        }
        self.write(if kind == 1 { b"(" } else { b" {" })?;
        let mut at = self.node(fields)?.first;
        let mut first = true;
        while at != NO_NODE {
            let t = self.next(at)?;
            let mut after = self.next(t)?;
            let mut public = true;
            let mut field_map = NO_NODE;
            if after != NO_NODE && self.is_map(after)? {
                public = !self.flag(after, b":private")?;
                field_map = after;
                after = self.next(after)?;
            }
            if kind == 1 {
                if !first {
                    self.write(b", ")?;
                }
            } else {
                self.depth += 1;
                self.item_line()?;
                self.depth -= 1;
            }
            first = false;
            if field_map != NO_NODE {
                self.depth += 1;
                self.allows(field_map, false)?;
                self.depth -= 1;
            }
            if kind == 2 && self.is_own(t)? {
                self.write(b"#[cfg_attr(cap, cap::own)] ")?;
            }
            if public && item {
                self.visibility(field_map)?;
            }
            if kind == 2 {
                let mut fnm = [0u8; NAME];
                let fl = self.word(at, &mut fnm)?;
                self.write(&fnm[..fl])?;
                self.write(b": ")?;
                self.owned_type(t)?;
            } else {
                self.rust_type(t)?;
            }
            if kind == 2 {
                self.write(b",")?;
            }
            at = after;
        }
        if kind == 1 {
            self.write(b")")
        } else {
            self.item_line()?;
            self.write(b"}")
        }
    }

    fn flag(&mut self, map: u32, key: &[u8]) -> Result<bool, Problem> {
        let v = self.map_value(map, key)?;
        if v == NO_NODE {
            return Ok(false);
        }
        let n = self.node(v)?;
        if n.kind == Kind::Boolean {
            return Ok(n.value != 0);
        }
        let mut t = [0u8; NAME];
        let l = self.word(v, &mut t)?;
        Ok(&t[..l] == b"true")
    }

    fn glob(&mut self, list: u32) -> Result<bool, Problem> {
        let first = self.node(list)?.first;
        Ok(first != NO_NODE && self.is(first, b"*")? && self.next(first)? == NO_NODE)
    }

    fn impl_regions(&mut self, owner: &[u8]) -> Result<crate::typing::text::Text, Problem> {
        if owner.is_empty() {
            return Ok(crate::typing::text::Text::new());
        }
        let key = self.key(b"r/", owner);
        let r = self.scope.item(&mut self.system, &key.0[..key.1])?;
        if r.item == Item::Record && r.ty != UNKNOWN {
            return Ok(self.text(r.ty));
        }
        Ok(crate::typing::text::Text::new())
    }

    fn is_module_path(&mut self, owner: &[u8]) -> Result<bool, Problem> {
        if owner.is_empty() {
            return Ok(false);
        }
        let key = self.key(b"t/", owner);
        let t = self.scope.item(&mut self.system, &key.0[..key.1])?;
        let last = match last_dot(owner) {
            Some(d) => d + 1,
            None => 0,
        };
        Ok(t.item == Item::None && !owner[last].is_ascii_uppercase())
    }

    fn is_rooted(&mut self, name: &[u8]) -> Result<bool, Problem> {
        if let Some(d) = first_dot(name) {
            let key = self.key(b"M/", &name[..d]);
            return Ok(self.scope.item(&mut self.system, &key.0[..key.1])?.item != Item::None);
        }
        if self
            .scope
            .lookup(&mut self.system, &mut self.tys, name)?
            .is_some()
        {
            return Ok(false);
        }
        let key = self.key(b"f/", name);
        if self.scope.item(&mut self.system, &key.0[..key.1])?.item == Item::Function {
            return Ok(true);
        }
        let key = self.key(b"t/", name);
        Ok(self.scope.item(&mut self.system, &key.0[..key.1])?.item != Item::None)
    }

    fn is_self_alias(&mut self, name: u32, alias: u32, path: &[u8]) -> Result<bool, Problem> {
        let mut n = [0u8; NAME];
        let nl = self.word(name, &mut n)?;
        let mut a = [0u8; NAME];
        let al = self.word(alias, &mut a)?;
        Ok(al == path.len() + 1 + nl
            && a[..path.len()] == *path
            && a[path.len()] == b'.'
            && a[path.len() + 1..al] == n[..nl])
    }

    fn item_attributes(&mut self, map: u32) -> Result<(), Problem> {
        self.allows(map, false)?;
        let d = self.map_value(map, b":derive")?;
        if d != NO_NODE {
            self.write(b"#[derive(")?;
            let mut at = self.node(d)?.first;
            let mut first = true;
            while at != NO_NODE {
                if !first {
                    self.write(b", ")?;
                }
                first = false;
                self.keyword_name(at)?;
                at = self.next(at)?;
            }
            self.write(b")]")?;
            self.item_line()?;
        }
        let r = self.map_value(map, b":repr")?;
        if r != NO_NODE {
            self.write(b"#[repr(")?;
            let mut t = [0u8; NAME];
            let l = self.word(r, &mut t)?;
            if &t[..l] == b":c" {
                self.write(b"C")?;
            } else {
                self.keyword_name(r)?;
            }
            self.write(b")]")?;
            self.item_line()?;
        }
        self.visibility(map)?;
        Ok(())
    }

    pub(super) fn item_line(&mut self) -> Result<(), Problem> {
        self.write(b"\n")?;
        let mut i = 0;
        while i < self.depth {
            self.write(b"    ")?;
            i += 1;
        }
        Ok(())
    }

    pub(super) fn item_path(&mut self, name: &[u8]) -> Result<(), Problem> {
        let c = self.crate_length;
        let skip = names::under(&self.module[..c], name);
        if skip > 0 {
            self.write(b"crate::")?;
            return self.dotted(&name[skip..]);
        }
        self.path_text(name)
    }

    pub(super) fn keyword_name(&mut self, index: u32) -> Result<(), Problem> {
        let mut t = [0u8; NAME];
        let l = self.word(index, &mut t)?;
        let s = if l > 0 && t[0] == b':' { 1 } else { 0 };
        self.write(&t[s..l])
    }

    fn known_keys(&mut self, map: u32) -> Result<(), Problem> {
        if map == NO_NODE || !self.is_map(map)? {
            return Ok(());
        }
        let mut key = self.node(map)?.first;
        while key != NO_NODE {
            let mut t = [0u8; NAME];
            let l = self.word(key, &mut t)?;
            if !one_of(&t[..l], &KEYS) {
                self.outside(&[
                    b"the attribute `",
                    &t[..l],
                    b"` has no base Rust spelling (a `cap::` attribute the import cannot read)",
                ]);
            }
            key = self.next(key)?;
            key = self.next(key)?;
        }
        Ok(())
    }

    fn macro_tree_rust(&mut self, node: u32, delimited: bool) -> Result<(), Problem> {
        let mut node = node;
        let mut open_ch: &[u8] = b"(";
        let mut close_ch: &[u8] = b")";
        let mut sep = [0u8; 16];
        let mut sep_len = 0usize;
        if self.node(node)?.kind == Kind::List {
            let mut mh = [0u8; NAME];
            let mhl = self.head(node, &mut mh)?;
            if &mh[..mhl] == b"meta" {
                let map = self.child(node, 1)?;
                let inner = self.next(map)?;
                if map != NO_NODE && inner != NO_NODE {
                    let delim = self.map_value(map, b":delim")?;
                    if delim != NO_NODE && self.node(delim)?.kind == Kind::Text {
                        let dn = self.node(delim)?;
                        if dn.text_length == 1 {
                            let b = self.text_byte(delim, 0)?;
                            if b == b'{' {
                                open_ch = b"{";
                                close_ch = b"}";
                            } else if b == b'[' {
                                open_ch = b"[";
                                close_ch = b"]";
                            }
                        }
                    }
                    let snode = self.map_value(map, b":sep")?;
                    if snode != NO_NODE && self.node(snode)?.kind == Kind::Text {
                        let sn = self.node(snode)?;
                        let mut i = 0u64;
                        while i < sn.text_length && sep_len < sep.len() {
                            sep[sep_len] = self.text_byte(snode, i)?;
                            sep_len += 1;
                            i += 1;
                        }
                    }
                    node = inner;
                }
            }
        }
        let n = self.node(node)?;
        if n.kind != Kind::List {
            if n.kind == Kind::Text {
                let mut buf = [0u8; NAME];
                let mut len = 0usize;
                let mut i = 0u64;
                while i < n.text_length && len < buf.len() {
                    let b = match self.nodes.value(&mut self.system, &n, i) {
                        Ok(b) => b,
                        Err(e) => return Err(crate::typing::nodes_error(e)),
                    };
                    buf[len] = b;
                    len += 1;
                    i += 1;
                }
                if len > 0
                    && (buf[0] == b'\''
                        || (!buf[0].is_ascii_alphanumeric() && buf[0] != b' ' && len <= 4))
                {
                    return self.write(&buf[..len]);
                }
            }
            if n.kind == Kind::Integer || n.kind == Kind::Decimal {
                return self.number_rust(node);
            }
            return self.copy(node);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(node, &mut h)?;
        if hl == 2 && h[0] == b'$' && (h[1] == b'*' || h[1] == b'+' || h[1] == b'?') {
            self.write(b"$(")?;
            let mut at = self.child(node, 1)?;
            let mut first = true;
            while at != NO_NODE {
                if !first {
                    self.write(b" ")?;
                }
                first = false;
                self.macro_tree_rust(at, true)?;
                at = self.next(at)?;
            }
            self.write(b")")?;
            if sep_len > 0 {
                self.write(&sep[..sep_len])?;
            }
            return self.write(&[h[1]]);
        }
        if hl > 1 && h[0] == b'$' {
            let frag = self.child(node, 1)?;
            if frag != NO_NODE && self.next(frag)? == NO_NODE {
                self.write(&h[..hl])?;
                self.write(b":")?;
                return self.keyword_name(frag);
            }
        }
        if delimited {
            self.write(open_ch)?;
        }
        let mut at = n.first;
        let mut first = true;
        while at != NO_NODE {
            if !first {
                self.write(b" ")?;
            }
            first = false;
            self.macro_tree_rust(at, true)?;
            at = self.next(at)?;
        }
        if delimited {
            self.write(close_ch)?;
        }
        Ok(())
    }

    pub(super) fn map_value(&mut self, map: u32, key: &[u8]) -> Result<u32, Problem> {
        if map == NO_NODE || !self.is_map(map)? {
            return Ok(NO_NODE);
        }
        let mut at = self.node(map)?.first;
        while at != NO_NODE {
            let v = self.next(at)?;
            if self.is(at, key)? {
                return Ok(v);
            }
            at = self.next(v)?;
        }
        Ok(NO_NODE)
    }

    pub(super) fn mark_aliases(&mut self, path: u32) -> Result<(), Problem> {
        let mut t = [0u8; NAME];
        let l = self.word(path, &mut t)?;
        let list = self.next(path)?;
        if list == NO_NODE || self.node(list)?.kind != Kind::List {
            return Ok(());
        }
        let mut each = self.node(list)?.first;
        while each != NO_NODE {
            let after = self.next(each)?;
            if self.is(after, b":as")? {
                let alias = self.next(after)?;
                if self.is_self_alias(each, alias, &t[..l])? {
                    let mut a = [0u8; NAME];
                    let al = self.word(alias, &mut a)?;
                    let key = self.key(b"U/", &a[..al]);
                    self.scope
                        .define(&mut self.system, &key.0[..key.1], Item::Value, 0, 0)?;
                }
                each = self.next(alias)?;
            } else {
                let mut s = [0u8; NAME];
                let sl = self.word(each, &mut s)?;
                if sl > 0 && &s[..sl] != b"*" {
                    let key = self.key(b"S/", &s[..sl]);
                    self.scope
                        .define(&mut self.system, &key.0[..key.1], Item::Value, 0, 0)?;
                }
                each = after;
            }
        }
        Ok(())
    }

    fn module_part(&mut self, owner: &[u8]) -> Result<(usize, usize), Problem> {
        let start = if owner.starts_with(DROP_FOR) {
            DROP_FOR.len()
        } else {
            0
        };
        let mut end = start;
        let mut i = start;
        while i <= owner.len() {
            if i == owner.len() || owner[i] == b'.' {
                if !self.is_module_path(&owner[start..i])? {
                    break;
                }
                end = i;
            }
            i += 1;
        }
        Ok((start, end))
    }

    fn owners(&mut self, vector: u32, result: u32) -> Result<(), Problem> {
        let mut any = false;
        let mut at = self.node(vector)?.first;
        while at != NO_NODE {
            let t = self.next(at)?;
            if self.is_own(t)? {
                self.write(if any {
                    b", "
                } else {
                    b"#[cfg_attr(cap, cap::own("
                })?;
                any = true;
                self.copy(at)?;
            }
            at = self.next(t)?;
        }
        if result != NO_NODE && self.is_own(result)? {
            self.write(if any {
                b", "
            } else {
                b"#[cfg_attr(cap, cap::own("
            })?;
            any = true;
            self.write(b"result")?;
        }
        if any {
            self.write(b"))]")?;
            self.item_line()?;
        }
        Ok(())
    }

    fn parameters(&mut self, vector: u32, regions: &[u8]) -> Result<(), Problem> {
        let _ = regions;
        self.write(b"(")?;
        let mut at = self.node(vector)?.first;
        let mut first = true;
        while at != NO_NODE {
            let t = self.next(at)?;
            if !first {
                self.write(b", ")?;
            }
            first = false;
            if self.is(at, b"self")? {
                let mut h = [0u8; NAME];
                let hl = self.head(t, &mut h)?;
                if &h[..hl] == b"lease" {
                    let mode = self.child(t, 1)?;
                    let write = self.is(mode, b"write")?;
                    self.write(b"&")?;
                    self.region_tick(t)?;
                    if write {
                        self.write(b"mut ")?;
                    }
                }
                self.write(b"self")?;
            } else {
                let mut pnm = [0u8; NAME];
                let pl = self.word(at, &mut pnm)?;
                self.write(&pnm[..pl])?;
                self.write(b": ")?;
                self.owned_type(t)?;
            }
            let mut n = [0u8; NAME];
            let nl = self.word(at, &mut n)?;
            let ty = self.type_of_type(t)?;
            self.scope
                .bind(&mut self.system, &mut self.tys, &n[..nl], ty)?;
            at = self.next(t)?;
        }
        self.write(b")")
    }

    pub(super) fn path(&mut self, index: u32) -> Result<(), Problem> {
        let mut t = [0u8; NAME];
        let l = self.word(index, &mut t)?;
        self.path_text(&t[..l])
    }

    pub(super) fn path_text(&mut self, name: &[u8]) -> Result<(), Problem> {
        let skip = self.under_here(name);
        if skip > 0 {
            return self.dotted(&name[skip..]);
        }
        if self.in_mod && self.is_rooted(name)? {
            self.write(b"crate::")?;
            let c = self.crate_length;
            let ml = self.module_length;
            if c > 0 && ml > c + 1 {
                let mut m = [0u8; 256];
                m[..ml - c - 1].copy_from_slice(&self.module[c + 1..ml]);
                self.dotted(&m[..ml - c - 1])?;
                self.write(b"::")?;
            }
        }
        self.dotted(name)
    }

    pub(super) fn result_type(&mut self, result: u32) -> Result<(), Problem> {
        if result == NO_NODE || self.is(result, b"unit")? {
            return Ok(());
        }
        self.write(b" -> ")?;
        self.owned_type(result)
    }

    fn self_aliases(&mut self, list: u32, path: &[u8]) -> Result<(u32, u32), Problem> {
        if list == NO_NODE || self.node(list)?.kind != Kind::List {
            return Ok((0, 0));
        }
        let mut names = 0;
        let mut aliased = 0;
        let mut each = self.node(list)?.first;
        while each != NO_NODE {
            let after = self.next(each)?;
            names += 1;
            if self.is(after, b":as")? {
                let alias = self.next(after)?;
                if self.is_self_alias(each, alias, path)? {
                    aliased += 1;
                }
                each = self.next(alias)?;
            } else {
                let mut s = [0u8; NAME];
                let sl = self.word(each, &mut s)?;
                if sl > 0 && &s[..sl] != b"*" {
                    let key = self.key(b"S/", &s[..sl]);
                    self.scope
                        .define(&mut self.system, &key.0[..key.1], Item::Value, 0, 0)?;
                }
                each = after;
            }
        }
        Ok((names, aliased))
    }

    fn shared_region(&mut self, params: u32, out: &mut [u8; NAME]) -> Result<usize, Problem> {
        let mut at = self.node(params)?.first;
        let mut leases = 0;
        let mut found = 0;
        while at != NO_NODE {
            let t = self.next(at)?;
            if self.is(at, b"self")? {
                return Ok(0);
            }
            let mut h = [0u8; NAME];
            let hl = self.head(t, &mut h)?;
            if &h[..hl] == b"lease" {
                leases += 1;
                let mut k = self.node(t)?.first;
                while k != NO_NODE {
                    if self.is(k, b":region")? && found == 0 {
                        let r = self.next(k)?;
                        found = self.word(r, out)?;
                    }
                    k = self.next(k)?;
                }
            }
            at = self.next(t)?;
        }
        Ok(if leases > 1 { found } else { 0 })
    }

    pub(super) fn truth(&mut self, index: u32, truth: bool) -> Result<bool, Problem> {
        if index == NO_NODE {
            return Ok(false);
        }
        let n = self.node(index)?;
        Ok(n.kind == Kind::Boolean && (n.value != 0) == truth)
    }

    fn under_here(&self, name: &[u8]) -> usize {
        names::under(&self.here[..self.here_length], name)
    }

    fn visibility(&mut self, map: u32) -> Result<(), Problem> {
        if self.flag(map, b":private")? {
            return Ok(());
        }
        let v = self.map_value(map, b":rust/pub")?;
        if v == NO_NODE {
            return self.write(b"pub ");
        }
        let mut t = [0u8; NAME];
        let l = self.word(v, &mut t)?;
        match &t[..l] {
            b":crate" => self.write(b"pub(crate) "),
            b":super" => self.write(b"pub(super) "),
            b":self" => self.write(b"pub(self) "),
            _ => self.write(b"pub "),
        }
    }
}
