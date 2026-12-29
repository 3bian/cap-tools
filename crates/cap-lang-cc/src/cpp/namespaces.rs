// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::kind::Kind;
use crate::lex::token::Token;
use crate::parse::parser::Parser;

use super::state::{GLOBAL, NAME, NONE, Namespace, OPEN, Open, Opened, USINGS, Use, Using, keep};
use super::support::Line;

impl Parser {
    pub fn alias_declaration(
        &mut self,
        system: &mut System,
        name: &[u8],
        at: &Token,
    ) -> Result<(), Error> {
        self.expect(system, b"=")?;
        if self.scope.depth > 0 {
            let m = self.mark();
            self.type_name(system)?;
            let end = self.mark();
            self.cpp_typedef(system, name, at, m, end)?;
            let mut ty = Line::new();
            self.cpp_copy(system, m, end, &mut ty)?;
            self.out.truncate(m);
            let mut def = Line::new();
            def.put(b"(deftype ");
            def.put(name);
            def.put(b" ");
            def.put(ty.get());
            def.put(b")\n");
            if !def.overflow && !self.cpp.dependent && !self.cpp.generic {
                self.hoisted.add(system, def.get())?;
            }
            return self.declare(system, name, crate::lex::token::NO_NAME, true);
        }
        self.write(system, b"(deftype ")?;
        self.cpp_item_name(system, name, false)?;
        self.write(system, b" ")?;
        let c = self.mark();
        self.type_name(system)?;
        let end = self.mark();
        self.cpp_typedef(system, name, at, c, end)?;
        self.write(system, b")\n")?;
        self.declare(system, name, crate::lex::token::NO_NAME, true)
    }

    pub fn namespace_alias(
        &mut self,
        system: &mut System,
        name: &[u8],
        at: &Token,
    ) -> Result<(), Error> {
        self.expect(system, b"=")?;
        let target = self.qualified_namespace(system)?;
        self.expect(system, b";")?;
        self.cpp_using(at, Use::Alias, target, name)?;
        self.using_form(system, b"(namespace-alias ", name, target, b"")?;
        self.declare(system, name, crate::lex::token::NO_NAME, true)
    }

    pub fn namespace_definition(
        &mut self,
        system: &mut System,
        inline_: bool,
    ) -> Result<(), Error> {
        let token = self.t;
        self.advance(system)?;
        if self.scope.depth > 0 {
            return Err(Error::at(
                b"X006",
                &token,
                &[b"a namespace defined inside a block"],
            ));
        }
        let outer = self.cpp.namespace;
        if self.is(b"{") {
            self.advance(system)?;
            let n = self.cpp_namespace(system, &token, outer, b"_GLOBAL__N_1", inline_, true)?;
            return self.cpp_open(&token, n, outer);
        }
        if !self.is_name() {
            return Err(self.expected(b"a namespace name or `{`"));
        }
        let (w, k) = self.cpp_word();
        let first = self.t;
        self.advance(system)?;
        if self.is(b"=") {
            if inline_ {
                return Err(self.expected(b"`{` after an inline namespace's name"));
            }
            return self.namespace_alias(system, &w[..k], &first);
        }
        let mut n = self.cpp_namespace(system, &first, outer, &w[..k], inline_, false)?;
        while self.is(b":") {
            self.advance(system)?;
            self.expect(system, b":")?;
            let nested_inline = self.is_keyword(crate::lex::keyword::Keyword::Inline);
            if nested_inline {
                self.advance(system)?;
            }
            if !self.is_name() {
                return Err(self.expected(b"a namespace name"));
            }
            let (w, k) = self.cpp_word();
            let at = self.t;
            self.advance(system)?;
            n = self.cpp_namespace(system, &at, n, &w[..k], nested_inline, false)?;
        }
        self.expect(system, b"{")?;
        self.cpp_open(&token, n, outer)
    }

    pub fn nested_name_specifier(
        &mut self,
        system: &mut System,
        from: usize,
    ) -> Result<usize, Error> {
        let mut ns = from;
        loop {
            if !self.is_name() {
                return Err(self.expected(b"a name after `::`"));
            }
            let (w, k) = self.cpp_word();
            let n = self.cpp.namespace_in(ns, &w[..k]);
            if n == NONE {
                return Ok(ns);
            }
            self.advance(system)?;
            self.expect(system, b":")?;
            self.expect(system, b":")?;
            ns = n;
        }
    }

    pub fn qualified_namespace(&mut self, system: &mut System) -> Result<usize, Error> {
        let mut ns = NONE;
        if self.is(b":") {
            self.advance(system)?;
            self.expect(system, b":")?;
            ns = GLOBAL;
        }
        loop {
            if !self.is_name() {
                return Err(self.expected(b"a namespace name"));
            }
            let (w, k) = self.cpp_word();
            let n = if ns == NONE {
                self.cpp.namespace_named(&w[..k], self.scope.depth)
            } else {
                self.cpp.namespace_in(ns, &w[..k])
            };
            if n == NONE {
                return Err(Error::at(
                    b"X006",
                    &self.t,
                    &[b"`", &w[..k], b"` is not a namespace"],
                ));
            }
            ns = n;
            self.advance(system)?;
            if !self.is(b":") {
                return Ok(ns);
            }
            self.advance(system)?;
            self.expect(system, b":")?;
        }
    }

    pub fn using_declaration(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        if self.cpp_is(b"namespace") {
            self.using_directive(system)?;
            return self.expect(system, b";");
        }
        if self.is_keyword(crate::lex::keyword::Keyword::Enum) {
            let at = self.t;
            self.advance(system)?;
            let m = self.mark();
            self.type_name(system)?;
            let end = self.mark();
            let mut ename = Line::new();
            self.cpp_copy(system, m, end, &mut ename)?;
            self.out.truncate(m);
            self.expect(system, b";")?;
            let mut ecanon = Line::new();
            self.canonical_types(ename.get(), &mut ecanon, 0);
            let tag_row = self.cpp_enum_tag_from_lisp(ecanon.get());
            if tag_row != NONE && !self.cpp.dependent && !self.cpp.generic {
                let mut ety = Line::new();
                self.cpp_tag_lisp(tag_row, &mut ety);
                let ty_span = self.cpp_put(system, ety.get())?;
                let key = 0x4000_0000 | tag_row;
                let mut ei = 0usize;
                while ei < self.cpp.class_enumerator_count {
                    let en = self.cpp.class_enum_at(ei);
                    if en.class == key
                        && en.known
                        && self.cpp.variable_count < super::state::VARIABLES
                    {
                        let id = self.pp.intern(system, &en.name[..en.length])?;
                        self.cpp.variables[self.cpp.variable_count] = super::state::Variable {
                            name: id,
                            depth: self.scope.depth,
                            class: NONE,
                            reach: super::state::Reach::Plain,
                            destroy: false,
                            ty: ty_span,
                            namespace: self.cpp.namespace,
                            static_symbol: (0, 0),
                            const_val: Some(en.value),
                            local_fn: NONE,
                        };
                        self.cpp.variable_count += 1;
                    }
                    ei += 1;
                }
            }
            let _ = at;
            let mut line = Line::new();
            line.put(b"(using-enum ");
            line.put(ename.get());
            line.put(b")");
            if self.scope.depth == 0 {
                line.put(b"\n");
            }
            return self.cpp_write_line(system, &line);
        }
        let from = if self.is(b":") {
            self.advance(system)?;
            self.expect(system, b":")?;
            GLOBAL
        } else {
            if self.is_keyword(crate::lex::keyword::Keyword::Bool) {
                self.advance(system)?;
                self.expect(system, b"=")?;
                let mut ty = Line::new();
                let at = self.mark();
                self.type_name(system)?;
                let end = self.mark();
                self.cpp_copy(system, at, end, &mut ty)?;
                self.out.truncate(at);
                if ty.get() != b"_Bool" && ty.get() != b"bool" {
                    return Err(self.expected(b"`bool` after `using _Bool =`"));
                }
                return self.expect(system, b";");
            }
            if !self.is_name() {
                return Err(self.expected(b"a name after `using`"));
            }
            let (w, k) = self.cpp_word();
            let at = self.t;
            let ns = self.cpp.namespace_named(&w[..k], self.scope.depth);
            self.advance(system)?;
            if self.is(b"=") {
                self.alias_declaration(system, &w[..k], &at)?;
                return self.expect(system, b";");
            }
            if ns == NONE {
                let c = self.cpp_class_or_typedef(&w[..k]);
                self.expect(system, b":")?;
                self.expect(system, b":")?;
                let mut mname = Line::new();
                if self.cpp_is(b"operator") {
                    self.advance(system)?;
                    self.operator_name(system, &mut mname)?;
                } else if self.is_name() {
                    let (mw, mk) = self.cpp_word();
                    mname.put(&mw[..mk]);
                    self.advance(system)?;
                } else {
                    return Err(self.expected(b"a member name after `::`"));
                }
                self.expect(system, b";")?;
                let mut line = Line::new();
                line.put(b"(using ");
                if c != NONE {
                    line.put(self.cpp.class_at(c).lisp());
                } else {
                    line.put(&w[..k]);
                }
                line.put(b".");
                line.put(mname.get());
                line.put(b")");
                if self.scope.depth == 0 {
                    line.put(b"\n");
                }
                return self.cpp_write_line(system, &line);
            }
            self.expect(system, b":")?;
            self.expect(system, b":")?;
            ns
        };
        let ns = self.nested_name_specifier(system, from)?;
        if !self.is_name() {
            return Err(self.expected(b"a name after `::`"));
        }
        let (w, k) = self.cpp_word();
        let at = self.t;
        self.advance(system)?;
        while self.is_keyword(crate::lex::keyword::Keyword::Attribute) {
            self.advance(system)?;
            self.skip_balanced(system)?;
        }
        self.expect(system, b";")?;
        self.cpp_using(&at, Use::Declaration, ns, &w[..k])?;
        self.using_form(system, b"(using ", b"", ns, &w[..k])
    }

    pub fn using_directive(&mut self, system: &mut System) -> Result<(), Error> {
        let at = self.t;
        self.advance(system)?;
        let ns = self.qualified_namespace(system)?;
        self.cpp_using(&at, Use::Directive, ns, b"")?;
        self.using_form(system, b"(using-namespace ", b"", ns, b"")
    }

    fn using_form(
        &mut self,
        system: &mut System,
        head: &[u8],
        alias: &[u8],
        ns: usize,
        name: &[u8],
    ) -> Result<(), Error> {
        let mut line = Line::new();
        line.put(head);
        if !alias.is_empty() {
            line.put(alias);
            line.put(b" ");
        }
        if name.is_empty() {
            if ns == GLOBAL {
                return Err(self.cpp_not_covered(b"`using namespace ::;`"));
            }
            self.cpp_dotted(ns, &mut line);
        } else {
            self.cpp_put_item(ns, name, &mut line);
        }
        let here = self.cpp.namespace;
        if self.scope.depth == 0 && here != GLOBAL {
            line.put(b" {:in ");
            self.cpp_dotted(here, &mut line);
            line.put(b"}");
        }
        line.put(b")");
        if self.scope.depth == 0 {
            line.put(b"\n");
        }
        self.cpp_write_line(system, &line)
    }
}

impl Parser {
    pub(crate) fn cpp_anonymous(&self, ns: usize) -> bool {
        let mut n = ns;
        while n != GLOBAL {
            let s = self.cpp.namespace_at(n);
            if s.anonymous {
                return true;
            }
            n = s.parent;
        }
        false
    }

    pub(crate) fn cpp_close(&mut self, system: &mut System) -> Result<(), Error> {
        let top = self.cpp.open_count - 1;
        let open = self.cpp.opened[top];
        self.cpp.open_count = top;
        self.advance(system)?;
        if open.kind == Opened::Linkage || open.kind == Opened::LinkageCpp {
            self.cpp.linkage_block = self.cpp_linkage_open();
            self.cpp.c_linkage = self.cpp.linkage_block;
            return Ok(());
        }
        if open.kind == Opened::Export {
            let mut ex = false;
            let mut i = 0;
            while i < self.cpp.open_count {
                if self.cpp.opened[i].kind == Opened::Export {
                    ex = true;
                }
                i += 1;
            }
            self.cpp.export_block = ex;
            return Ok(());
        }
        let outer = self.cpp_outer(top);
        self.cpp.namespace = outer;
        Ok(())
    }

    pub(crate) fn cpp_dotted(&self, ns: usize, line: &mut Line) {
        if ns == GLOBAL {
            return;
        }
        let s = self.cpp.namespace_at(ns);
        let parent = s.parent;
        if parent != GLOBAL {
            self.cpp_dotted(parent, line);
            line.put(b".");
        }
        if s.anonymous {
            line.put(b"_GLOBAL__N_1");
        } else {
            line.put(s.name());
        }
    }

    pub(crate) fn cpp_functional_cast_ahead(&mut self, system: &mut System) -> Result<bool, Error> {
        let (w, n) = self.cpp_word();
        if self.cpp.namespace_named(&w[..n], self.scope.depth) != NONE {
            return Ok(false);
        }
        let start = self.cpp_record(system)?;
        self.advance(system)?;
        let mut cast = self.is(b"{");
        if self.is(b"(") {
            self.advance(system)?;
            cast = !self.is(b"*")
                && !self.is(b"&")
                && !self.is(b"&&")
                && !self.is(b")")
                && !self.starts_type();
        } else if self.is(b":") {
            self.advance(system)?;
            if self.is(b":") {
                self.advance(system)?;
                if self.is_name() {
                    let (mw, mn) = self.cpp_word();
                    let mname = &mw[..mn];
                    let c = match self.cpp.type_named(&w[..n], self.scope.depth) {
                        super::state::Found::Class(ci) => ci,
                        super::state::Found::Typedef(ti) => {
                            let mut tbuf = [0u8; super::state::TYPE];
                            let tn = self.cpp.typedef_type(ti, &mut tbuf);
                            self.class_through(&tbuf[..tn])
                        }
                        _ => self.class_through(&w[..n]),
                    };
                    if c != NONE {
                        let mut cur = c;
                        let mut last_name = [0u8; 64];
                        let mut last_len = mn.min(64);
                        last_name[..last_len].copy_from_slice(&mname[..last_len]);
                        self.advance(system)?;
                        while self.is(b":") {
                            let nc = self.cpp.nested_class_visible(cur, &last_name[..last_len]);
                            self.advance(system)?;
                            if !self.is(b":") {
                                break;
                            }
                            self.advance(system)?;
                            if nc == NONE {
                                cast = true;
                                break;
                            }
                            cur = nc;
                            if self.is_name() {
                                let (nw, nn) = self.cpp_word();
                                last_len = nn.min(64);
                                last_name[..last_len].copy_from_slice(&nw[..last_len]);
                                self.advance(system)?;
                            }
                        }
                        if !cast {
                            let lm = &last_name[..last_len];
                            if self.is(b"{")
                                || (self.cpp.nested_class_visible(cur, lm) == NONE
                                    && self.cpp.member_typedef_of(cur, lm) == NONE
                                    && self.cpp.member_alias_template(cur, lm) == NONE
                                    && self.cpp.member_class_template(cur, lm) == NONE)
                            {
                                cast = true;
                            }
                        }
                    } else if let super::state::Found::Tag(ti) =
                        self.cpp.type_named(&w[..n], self.scope.depth)
                        && self.cpp.tags[ti].1 == b"enum."
                    {
                        cast = true;
                    }
                }
            }
        } else if self.is(b"<") {
            let _ = self.skip_angles(system);
            if self.is(b"{") {
                cast = true;
            } else if self.is(b"(") {
                self.advance(system)?;
                cast = !self.is(b"*")
                    && !self.is(b"&")
                    && !self.is(b"&&")
                    && !self.is(b")")
                    && !self.starts_type();
            } else if self.is(b":") {
                self.advance(system)?;
                if self.is(b":") {
                    self.advance(system)?;
                    if self.is_name() {
                        self.advance(system)?;
                        if self.is(b"(") || self.is(b"{") || self.is(b".") || self.is(b"->") {
                            cast = true;
                        }
                    }
                }
            }
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        Ok(cast)
    }

    pub(crate) fn cpp_item_entries(
        &mut self,
        system: &mut System,
        name: &[u8],
        function: bool,
        typedef: bool,
        from: u64,
    ) -> Result<(), Error> {
        if self.scope.depth > 0 && !typedef {
            let mut lline = Line::new();
            if !self.cpp.local_mark.is_empty() {
                lline.put(self.cpp.local_mark);
                self.cpp.local_mark = b"";
            }
            if self.cpp.thread_local {
                lline.put(b", :thread-local true");
                self.cpp.thread_local = false;
            }
            if lline.length > 0 {
                return self.write(system, lline.get());
            }
            return Ok(());
        }
        if self.scope.depth > 0 || self.cpp.class != NONE || typedef {
            return Ok(());
        }
        let ns = self.cpp.namespace;
        let mut line = Line::new();
        if self.cpp.thread_local {
            line.put(b", :thread-local true");
            self.cpp.thread_local = false;
        }
        if self.cpp.exporting || self.cpp.export_block {
            line.put(b", :export true");
            self.cpp.exporting = false;
        }
        if function && self.cpp.fn_noexcept {
            line.put(b", :noexcept true");
        }
        if function && self.cpp.in_coroutine {
            line.put(b", :coroutine true");
        }
        if ((function && name != b"main") || (!function && ns != GLOBAL)) && !self.cpp.c_linkage {
            line.put(b", :cpp/name \"");
            self.cpp_put_item(ns, name, &mut line);
            line.put(b"\"");
            if function && self.cpp.instance != NONE {
                line.put(b", :cpp/template \"");
                self.cpp_put_item(ns, name, &mut line);
                line.put(b"\"");
            }
        }
        self.cpp_specifier_entry(&mut line);
        if self.cpp_anonymous(ns) {
            let mut entries = Line::new();
            let end = self.mark();
            self.cpp_copy(system, from, end, &mut entries)?;
            if super::declarations::find(entries.get(), b":static ").is_none()
                && super::declarations::find(entries.get(), b":private ").is_none()
            {
                line.put(b", :private true");
            }
        }
        self.cpp_write_line(system, &line)
    }

    pub(crate) fn cpp_item_name(
        &mut self,
        system: &mut System,
        name: &[u8],
        variable: bool,
    ) -> Result<(), Error> {
        let mut line = Line::new();
        if self.cpp.static_definition {
            self.cpp.static_definition = false;
            let mut i = 0;
            while i < name.len() {
                if name[i] == b'|' {
                    line.put(b"_bar_");
                } else {
                    line.put(&name[i..i + 1]);
                }
                i += 1;
            }
        } else if self.scope.depth == 0 && self.cpp.class == NONE && variable {
            if self.cpp.c_linkage {
                let mut i = 0;
                while i < name.len() {
                    if name[i] == b'|' {
                        line.put(b"_bar_");
                    } else {
                        line.put(&name[i..i + 1]);
                    }
                    i += 1;
                }
            } else {
                self.cpp_put_variable(self.cpp.namespace, name, &mut line);
            }
        } else if self.scope.depth == 0 && self.cpp.class == NONE {
            self.cpp_put_item(self.cpp.namespace, name, &mut line);
        } else {
            let mut i = 0;
            while i < name.len() {
                if name[i] == b'|' {
                    line.put(b"_bar_");
                } else {
                    line.put(&name[i..i + 1]);
                }
                i += 1;
            }
        }
        self.cpp_write_line(system, &line)
    }

    pub(crate) fn cpp_linkage_open(&self) -> bool {
        let mut i = self.cpp.open_count;
        while i > 0 {
            i -= 1;
            if self.cpp.opened[i].kind == Opened::Linkage {
                return true;
            }
            if self.cpp.opened[i].kind == Opened::LinkageCpp {
                return false;
            }
        }
        false
    }

    fn cpp_namespace(
        &mut self,
        system: &mut System,
        at: &Token,
        parent: usize,
        name: &[u8],
        inline_: bool,
        anonymous: bool,
    ) -> Result<usize, Error> {
        let mut n = NONE;
        let mut i = 0;
        while i < self.cpp.namespace_count {
            let s = self.cpp.namespace_at(i);
            if s.parent == parent && s.anonymous == anonymous && s.name() == name {
                n = i;
            }
            i += 1;
        }
        if n == NONE {
            let mut s = Namespace {
                name: [0; NAME],
                length: 0,
                parent,
                inline_,
                anonymous,
            };
            if !keep(&mut s.name, &mut s.length, name) {
                return Err(Error::at(b"R010", at, &[b"a namespace name is too long"]));
            }
            n = match self.cpp.push_namespace(&s) {
                Some(idx) => idx,
                None => {
                    return Err(Error::at(
                        b"R010",
                        at,
                        &[b"too many namespaces (NAMESPACES)"],
                    ));
                }
            };
            if !anonymous {
                self.declare(system, name, crate::lex::token::NO_NAME, true)?;
            }
            if inline_ {
                let mut line = Line::new();
                line.put(b"(namespace ");
                self.cpp_dotted(n, &mut line);
                line.put(b" {:inline true})\n");
                if line.overflow {
                    return Err(self.cpp_long());
                }
                self.hoisted.add(system, line.get())?;
            }
        } else if inline_ && !self.cpp.namespace_at(n).inline_ {
            return Err(Error::at(
                b"X006",
                at,
                &[
                    b"namespace `",
                    name,
                    b"` is inline here but was not when first defined",
                ],
            ));
        }
        self.cpp.namespace = n;
        Ok(n)
    }

    pub(crate) fn cpp_namespace_here(&self) -> usize {
        if self.t.kind != Kind::Identifier && self.t.kind != Kind::TypedefName {
            return NONE;
        }
        let (w, k) = self.cpp_word();
        self.cpp.namespace_named(&w[..k], self.scope.depth)
    }

    fn cpp_open(&mut self, at: &Token, n: usize, outer: usize) -> Result<(), Error> {
        let _ = outer;
        self.cpp_push_open(at, Opened::Namespace, n)
    }

    fn cpp_outer(&self, top: usize) -> usize {
        let mut i = top;
        while i > 0 {
            i -= 1;
            if self.cpp.opened[i].kind == Opened::Namespace {
                return self.cpp.opened[i].namespace;
            }
        }
        GLOBAL
    }

    pub(crate) fn cpp_push_open(
        &mut self,
        at: &Token,
        kind: Opened,
        n: usize,
    ) -> Result<(), Error> {
        if self.cpp.open_count == OPEN {
            return Err(Error::at(
                b"R010",
                at,
                &[b"namespaces and `extern \"C\" {` nested too deeply (OPEN)"],
            ));
        }
        self.cpp.opened[self.cpp.open_count] = Open { kind, namespace: n };
        self.cpp.open_count += 1;
        Ok(())
    }

    pub(crate) fn cpp_put_item(&self, ns: usize, name: &[u8], line: &mut Line) {
        if ns != GLOBAL {
            self.cpp_dotted(ns, line);
            line.put(b".");
        }
        let mut i = 0;
        while i < name.len() {
            if name[i] == b'|' {
                line.put(b"_bar_");
            } else {
                line.put(&name[i..i + 1]);
            }
            i += 1;
        }
    }

    pub(crate) fn cpp_put_variable(&self, ns: usize, name: &[u8], line: &mut Line) {
        if ns == GLOBAL {
            let mut i = 0;
            while i < name.len() {
                if name[i] == b'|' {
                    line.put(b"_bar_");
                } else {
                    line.put(&name[i..i + 1]);
                }
                i += 1;
            }
            return;
        }
        let mut g = super::mangle::Mangler::new();
        let typedefs = self.cpp.typedefs();
        g.data(ns, name, &typedefs);
        if g.unknown || g.out.overflow {
            line.overflow = true;
            return;
        }
        line.put(g.out.get());
    }

    pub(crate) fn cpp_qualified_type_ahead(&mut self, system: &mut System) -> Result<bool, Error> {
        self.cpp_qualified_type_ahead_for(system, true)
    }

    pub(crate) fn cpp_qualified_type_ahead_for(
        &mut self,
        system: &mut System,
        in_cast: bool,
    ) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        let mut ns = self.cpp_namespace_here();
        let mut last_ns = NONE;
        while ns != NONE {
            last_ns = ns;
            self.advance(system)?;
            if !self.is(b":") {
                break;
            }
            self.advance(system)?;
            if !self.is(b":") {
                break;
            }
            self.advance(system)?;
            ns = self.cpp_namespace_here();
        }
        let mut typed = self.t.kind == Kind::TypedefName
            || self.cpp_is(b"template")
            || (last_ns != NONE
                && self.is_name()
                && (self.cpp.class_template_in(last_ns, self.text()) != NONE
                    || self.cpp.type_template_in(last_ns, self.text(), true) != NONE
                    || self.cpp.type_in(
                        last_ns,
                        self.text(),
                        self.scope.depth,
                        super::state::USING_STEPS,
                    ) != super::state::Found::Nothing));
        if typed {
            self.advance(system)?;
            if self.is(b"<") {
                let mut depth = 1u32;
                self.advance(system)?;
                while depth > 0 && self.t.kind != Kind::End {
                    if self.is(b"<") {
                        depth += 1;
                    } else if self.is(b">") {
                        depth -= 1;
                    } else if self.is(b">>") {
                        depth = depth.saturating_sub(2);
                    }
                    self.advance(system)?;
                }
            }
            if self.is(b"(") || self.is(b"{") {
                typed = false;
            } else {
                while self.is(b":") {
                    self.advance(system)?;
                    if !self.is(b":") {
                        break;
                    }
                    self.advance(system)?;
                    if self.cpp_is(b"template") {
                        self.advance(system)?;
                    }
                    if self.t.kind == Kind::Identifier || self.t.kind == Kind::TypedefName {
                        self.advance(system)?;
                    }
                    if self.is(b"<") {
                        let mut depth = 1u32;
                        self.advance(system)?;
                        while depth > 0 && self.t.kind != Kind::End {
                            if self.is(b"<") {
                                depth += 1;
                            } else if self.is(b">") {
                                depth -= 1;
                            } else if self.is(b">>") {
                                depth = depth.saturating_sub(2);
                            }
                            self.advance(system)?;
                        }
                    }
                }
                if self.is(b"(") || self.is(b"{") {
                    typed = false;
                } else if in_cast && self.is(b")") {
                    self.advance(system)?;
                    if self.is(b"(") {
                        self.advance(system)?;
                        if in_cast && self.is(b")") {
                            typed = false;
                        }
                    } else if self.is(b";")
                        || self.is(b",")
                        || self.is(b")")
                        || self.is(b"]")
                        || self.is(b"}")
                        || self.is(b"<")
                        || self.is(b">")
                        || self.is(b"<=")
                        || self.is(b">=")
                        || self.is(b"==")
                        || self.is(b"!=")
                        || self.is(b"&&")
                        || self.is(b"||")
                        || self.is(b"=")
                        || self.is(b"?")
                        || self.is(b":")
                        || self.is(b"/")
                        || self.is(b"%")
                        || self.is(b"^")
                        || self.is(b"|")
                        || self.is(b"<<")
                        || self.is(b">>")
                        || self.is(b".")
                        || self.is(b"->")
                    {
                        typed = false;
                    }
                }
            }
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        Ok(typed)
    }

    pub(crate) fn cpp_spell_namespace(&self, ns: usize, line: &mut Line) {
        if ns == GLOBAL {
            return;
        }
        let s = self.cpp.namespace_at(ns);
        let parent = s.parent;
        if parent != GLOBAL {
            self.cpp_spell_namespace(parent, line);
            line.put(b"::");
        }
        if s.anonymous {
            line.put(b"(anonymous namespace)");
        } else {
            line.put(s.name());
        }
    }

    fn cpp_using(
        &mut self,
        at: &Token,
        kind: Use,
        target: usize,
        name: &[u8],
    ) -> Result<(), Error> {
        if self.cpp.using_count == USINGS {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many `using` declarations (USINGS)"],
            ));
        }
        let mut u = Using {
            kind,
            scope: self.cpp.namespace,
            depth: self.scope.depth,
            target,
            name: [0; NAME],
            length: 0,
        };
        if !keep(&mut u.name, &mut u.length, name) {
            return Err(Error::at(b"R010", at, &[b"a name in `using` is too long"]));
        }
        if self.cpp.push_using(&u).is_none() {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many `using` declarations (USINGS)"],
            ));
        }
        Ok(())
    }

    pub(crate) fn cpp_write_line(&mut self, system: &mut System, line: &Line) -> Result<(), Error> {
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, line.get())
    }
}
