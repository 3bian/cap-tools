// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::parse::parser::Parser;

use super::dialect::not_covered;
use super::state::Opened;
use super::templates::Skip;

impl Parser {
    pub fn linkage_specification(&mut self, system: &mut System, m: u64) -> Result<(), Error> {
        let is_c = self.text() == b"\"C\"";
        let is_cpp = self.text() == b"\"C++\"";
        if !is_c && !is_cpp {
            return Err(self.cpp_not_covered(b"language linkages other than \"C\" and \"C++\""));
        }
        self.advance(system)?;
        self.cpp.c_linkage = is_c;
        if self.is(b"{") {
            let at = self.t;
            let kind = if is_c {
                Opened::Linkage
            } else {
                Opened::LinkageCpp
            };
            self.cpp_push_open(&at, kind, self.cpp.namespace)?;
            self.cpp.linkage_block = self.cpp_linkage_open();
            self.cpp.c_linkage = self.cpp.linkage_block;
            self.out.truncate(m);
            self.advance(system)?;
        }
        Ok(())
    }

    pub(crate) fn cpp_after(&mut self, system: &mut System) -> Result<(), Error> {
        if self.cpp.open_count > 0 && self.t.kind == Kind::End {
            let k = self.cpp.opened[self.cpp.open_count - 1].kind;
            if k == Opened::Linkage {
                return Err(self.expected(b"`}` ending `extern \"C\" {`"));
            }
            if k == Opened::LinkageCpp {
                return Err(self.expected(b"`}` ending `extern \"C++\" {`"));
            }
            if k == Opened::Export {
                return Err(self.expected(b"`}` ending `export {`"));
            }
            return Err(self.expected(b"`}` ending a namespace"));
        }
        self.cpp.c_linkage = self.cpp.linkage_block;
        self.cpp.exporting = false;
        self.cpp.thread_local = false;
        self.cpp.fn_noexcept = false;
        self.cpp.in_coroutine = false;
        if self.scope.depth == 0 {
            self.cpp.block_count = 0;
            self.cpp.specialising = false;
        }
        self.cpp_between(system)
    }

    fn cpp_export_declaration(&mut self, system: &mut System) -> Result<bool, Error> {
        let at = self.t;
        self.advance(system)?;
        if self.cpp_is(b"module") {
            self.cpp_module_declaration(system, true)?;
            return Ok(true);
        }
        if self.cpp_is(b"import") {
            self.cpp_import_declaration(system, true)?;
            return Ok(true);
        }
        if self.is(b"{") {
            self.cpp_push_open(&at, Opened::Export, self.cpp.namespace)?;
            self.cpp.export_block = true;
            self.advance(system)?;
            return Ok(true);
        }
        self.cpp.exporting = true;
        self.cpp_external(system)
    }

    pub(crate) fn cpp_external(&mut self, system: &mut System) -> Result<bool, Error> {
        self.cpp.qualified = super::state::Qualified::new();
        if self.is_keyword(Keyword::Extern) {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            let is_block = if self.t.kind == Kind::StringLiteral {
                self.advance(system)?;
                self.is(b"{")
            } else {
                false
            };
            let range = self.cpp_range(start);
            self.cpp_replay(system, range.start, range.end, super::state::NONE)?;
            if is_block {
                self.advance(system)?;
                let m = self.mark();
                self.linkage_specification(system, m)?;
                return Ok(true);
            }
        }
        self.cpp.evaluation.specifier = 0;
        self.cpp.trailing = super::state::Range::new();
        if self.is(b"}") && self.cpp.open_count > 0 {
            self.cpp_close(system)?;
            return Ok(true);
        }
        if self.is_keyword(Keyword::Extern) {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            let cxx = self.t.kind == Kind::StringLiteral && self.text() == b"\"C++\"";
            if cxx {
                self.advance(system)?;
            }
            let range = self.cpp_range(start);
            if cxx && self.is(b"{") {
                let at = self.t;
                self.cpp_push_open(&at, Opened::LinkageCpp, self.cpp.namespace)?;
                self.cpp.linkage_block = self.cpp_linkage_open();
                self.cpp.c_linkage = self.cpp.linkage_block;
                self.advance(system)?;
                return Ok(true);
            } else if cxx {
                self.cpp.c_linkage = false;
            } else {
                self.cpp_replay(system, range.start, range.end, super::state::NONE)?;
            }
        }
        let plain = self.cpp.plain;
        self.cpp.plain = false;
        if self.is_keyword(Keyword::Typedef) {
            if plain || !self.cpp_in_header(&self.t) {
                return Ok(false);
            }
            self.cpp_declaration_or_skip(system, Skip::Typedef)?;
            return Ok(true);
        }
        if !plain && self.cpp_plain_ahead() && self.cpp_member_ptr_decl(system)? {
            return Ok(true);
        }
        if !plain && self.is_name() && self.cpp_plain_ahead() {
            let empty_tp = super::state::Template::new(self.t, self.cpp.namespace);
            if self.cpp_deduction_guide(system, &empty_tp)? {
                return Ok(true);
            }
        }
        if !plain
            && !self.cpp.dependent
            && !self.cpp.generic
            && self.cpp_plain_ahead()
            && self.cpp_in_header(&self.t)
        {
            self.cpp_declaration_or_skip(system, Skip::Plain)?;
            return Ok(true);
        }
        if self.is_keyword(Keyword::Inline) {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            let range = self.cpp_range(start);
            if self.cpp_is(b"namespace") {
                self.namespace_definition(system, true)?;
                return Ok(true);
            }
            let depth = self.cpp_replay(system, range.start, range.end, self.cpp.instance)?;
            let _ = depth;
            if self.cpp_abbreviated_ahead(system)? {
                self.cpp_abbreviated(system)?;
                return Ok(true);
            }
            return Ok(false);
        }
        if self.is_keyword(Keyword::Struct) {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            self.cpp_class_attributes(system)?;
            if self.is_name() {
                self.advance(system)?;
            }
            if self.cpp_is(b"final") {
                self.advance(system)?;
            }
            let is_class_def = self.is(b"{") || self.is(b":") || self.is(b";");
            let range = self.cpp_range(start);
            self.cpp_replay(system, range.start, range.end, super::state::NONE)?;
            if is_class_def {
                self.cpp_declaration_or_skip(system, Skip::Class)?;
                return Ok(true);
            }
            return Ok(false);
        }
        if (self.t.kind == Kind::Identifier
            || self.t.kind == Kind::TypedefName
            || self.t.kind == Kind::Keyword)
            && !self.cpp_is(b"template")
            && !self.cpp_is(b"namespace")
            && !self.cpp_is(b"using")
            && self.cpp_abbreviated_ahead(system)?
        {
            self.cpp_abbreviated(system)?;
            return Ok(true);
        }
        if self.t.kind != Kind::Identifier {
            return Ok(false);
        }
        let (w, n) = self.cpp_word();
        let word = &w[..n];
        if word == b"class" {
            self.cpp_declaration_or_skip(system, Skip::Class)?;
            return Ok(true);
        }
        if word == b"template" {
            self.cpp_template_or_skip(system)?;
            return Ok(true);
        }
        if word == b"namespace" {
            self.namespace_definition(system, false)?;
            return Ok(true);
        }
        if word == b"using" {
            self.cpp_declaration_or_skip(system, Skip::Alias)?;
            return Ok(true);
        }
        if word == b"static_assert" {
            self.static_assertion(system, false)?;
            return Ok(true);
        }
        if word == b"export" {
            return self.cpp_export_declaration(system);
        }
        if word == b"module" {
            self.cpp_module_declaration(system, false)?;
            return Ok(true);
        }
        if word == b"import" {
            self.cpp_import_declaration(system, false)?;
            return Ok(true);
        }
        if self.constexpr_specifier(system)? {
            while self.constexpr_specifier(system)? {}
            return Ok(false);
        }
        if let Some(what) = not_covered(word) {
            return Err(self.cpp_not_covered(what));
        }
        Ok(false)
    }

    fn cpp_import_declaration(&mut self, system: &mut System, reexport: bool) -> Result<(), Error> {
        self.advance(system)?;
        let mut line = super::support::Line::new();
        line.put(if reexport { b"(reexport " } else { b"(import " });
        if self.is(b"<") {
            self.advance(system)?;
            line.put(b"\"<");
            while !self.is(b">") && self.t.kind != Kind::End {
                line.put(self.text());
                self.advance(system)?;
            }
            self.expect(system, b">")?;
            line.put(b">\"");
        } else if self.t.kind == Kind::StringLiteral {
            line.put(self.text());
            self.advance(system)?;
        } else {
            let mut name = super::support::Line::new();
            let mut partition = super::support::Line::new();
            self.cpp_read_module_name(system, &mut name, &mut partition)?;
            if name.length > 0 {
                line.put(name.get());
            } else if self.cpp.module_name_length > 0 {
                line.put(&self.cpp.module_name[..self.cpp.module_name_length]);
            }
            if partition.length > 0 {
                line.put(b":");
                line.put(partition.get());
            }
        }
        self.cpp_class_attributes(system)?;
        self.expect(system, b";")?;
        line.put(b" [])\n");
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.cpp_write_line(system, &line)
    }

    fn cpp_module_declaration(&mut self, system: &mut System, exported: bool) -> Result<(), Error> {
        self.advance(system)?;
        if !exported && self.is(b";") {
            return self.advance(system);
        }
        if !exported && self.is(b":") {
            self.advance(system)?;
            if self.cpp_is(b"private") {
                self.advance(system)?;
                self.expect(system, b";")?;
                self.cpp.private_module = true;
                let mut line = super::support::Line::new();
                line.put(b"(namespace ");
                if self.cpp.module_name_length > 0 {
                    line.put(&self.cpp.module_name[..self.cpp.module_name_length]);
                } else {
                    line.put(b"_");
                }
                line.put(b" {:private-fragment true})\n");
                return self.cpp_write_line(system, &line);
            }
            return Err(self.expected(b"`private` after `module :`"));
        }
        let mut name = super::support::Line::new();
        let mut partition = super::support::Line::new();
        self.cpp_read_module_name(system, &mut name, &mut partition)?;
        self.cpp_class_attributes(system)?;
        self.expect(system, b";")?;
        super::state::keep(
            &mut self.cpp.module_name,
            &mut self.cpp.module_name_length,
            name.get(),
        );
        super::state::keep(
            &mut self.cpp.module_partition,
            &mut self.cpp.module_partition_length,
            partition.get(),
        );
        let mut line = super::support::Line::new();
        line.put(b"(namespace ");
        line.put(name.get());
        if exported {
            line.put(b" {:export-module true");
        } else {
            line.put(b" {:module true");
        }
        if partition.length > 0 {
            line.put(b", :partition \"");
            line.put(partition.get());
            line.put(b"\"");
        }
        line.put(b"})\n");
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.cpp_write_line(system, &line)
    }

    fn cpp_plain_ahead(&self) -> bool {
        if self.is(b";") || self.is(b"}") || self.is_keyword(Keyword::Struct) {
            return false;
        }
        if self.is_keyword(Keyword::Extension)
            || self.is_keyword(Keyword::Extern)
            || self.is_keyword(Keyword::Asm)
            || self.is_keyword(Keyword::StaticAssert)
        {
            return false;
        }
        if self.t.kind == Kind::Identifier {
            let (w, n) = self.cpp_word();
            let word = &w[..n];
            if word == b"class"
                || word == b"template"
                || word == b"namespace"
                || word == b"using"
                || word == b"static_assert"
                || word == b"export"
                || word == b"concept"
                || word == b"module"
                || word == b"import"
                || word == b"thread_local"
            {
                return false;
            }
        }
        (self.t.kind == Kind::Identifier
            || self.t.kind == Kind::TypedefName
            || self.t.kind == Kind::Keyword)
            || self.is(b"::")
            || self.starts_attribute()
    }

    fn cpp_read_module_name(
        &mut self,
        system: &mut System,
        name: &mut super::support::Line,
        partition: &mut super::support::Line,
    ) -> Result<(), Error> {
        if self.is(b":") {
            self.advance(system)?;
            if !self.is_name() {
                return Err(self.expected(b"a module partition name"));
            }
            let (w, k) = self.cpp_word();
            partition.put(&w[..k]);
            self.advance(system)?;
            while self.is(b".") {
                self.advance(system)?;
                if !self.is_name() {
                    return Err(self.expected(b"a module partition segment"));
                }
                partition.put(b".");
                let (w, k) = self.cpp_word();
                partition.put(&w[..k]);
                self.advance(system)?;
            }
            return Ok(());
        }
        if !self.is_name() {
            return Err(self.expected(b"a module name"));
        }
        let (w, k) = self.cpp_word();
        name.put(&w[..k]);
        self.advance(system)?;
        while self.is(b".") {
            self.advance(system)?;
            if !self.is_name() {
                return Err(self.expected(b"a module name segment"));
            }
            name.put(b".");
            let (w, k) = self.cpp_word();
            name.put(&w[..k]);
            self.advance(system)?;
        }
        if self.is(b":") {
            self.advance(system)?;
            if !self.is_name() {
                return Err(self.expected(b"a module partition name"));
            }
            let (w, k) = self.cpp_word();
            partition.put(&w[..k]);
            self.advance(system)?;
            while self.is(b".") {
                self.advance(system)?;
                if !self.is_name() {
                    return Err(self.expected(b"a module partition segment"));
                }
                partition.put(b".");
                let (w, k) = self.cpp_word();
                partition.put(&w[..k]);
                self.advance(system)?;
            }
        }
        Ok(())
    }
}
