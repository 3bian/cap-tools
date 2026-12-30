// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod subset;

mod attributes;
mod expressions;
mod generics;
mod items;
mod patterns;
mod rust2024_exprs;
mod rust2024_items;
mod statements;
mod types;

use cap_common::lisp::forms;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::system::System;
use cap_common::text::name_buf::NameBuf;
use cap_common::text::number::decimal;
use cap_common::text::word_buf::WordBuf;
use cap_common::text::words;

use crate::edition::Edition;
use crate::generics::Generics;
use crate::kind::Kind;
use crate::lexer::{Lexer, TOKEN_LIMIT};
use crate::parse_ctx::ParseCtx;
use crate::printer::Printer;
use crate::problem::Problem;
use crate::report::Report;

pub const CASES: usize = 4096;
pub const CFG: usize = 4096;
pub const CHAIN: u32 = 4096;
pub const LEFT_OUT: usize = 16;
pub const LISTING: usize = 65536;
pub const MUT: &[u8] = b"^:mut ";
pub const NAME: usize = 1024;
pub const NESTING: u32 = 256;

const HEX: &[u8; 16] = b"0123456789abcdef";
const MUTABLES: usize = 4096;

pub struct Parser {
    system: System,
    lexer: Lexer,
    out: Printer,
    edition: Edition,
    first: bool,
    module: [u8; NAME],
    module_length: usize,
    file: [u8; NAME],
    file_length: usize,
    chained_let: bool,
    nesting: u32,
    open: u32,
    indent: u32,
    scope: [u8; NAME],
    scope_length: usize,
    self_type: [u8; NAME],
    self_type_length: usize,
    hoisted: [u8; 2048],
    hoisted_length: usize,
    saved: [u8; TOKEN_LIMIT],
    saved_length: usize,
    regions: NameBuf,
    mutables: [u8; MUTABLES],
    mutables_length: usize,
    chain: u32,
    mutable: bool,
    unsafe_fn: bool,
    abi: WordBuf,
    repr: [u8; 8],
    repr_length: usize,
    cases: [u64; CASES],
    values: [i128; CASES],
    explicit: [bool; CASES],
    case_count: usize,
    lifetimes_only: bool,
    generics: Generics,
    deferred: Report,
    raw_segment: bool,
    has_deferred: bool,
    first_loc: Option<(u64, u64)>,
    tail: bool,
    bare_block: bool,
    cfg: [u8; CFG],
    cfg_length: usize,
    cfg_off: bool,
    test_build: bool,
    test_main: [u8; NAME],
    test_main_length: usize,
    private_item: bool,
    left_out: [(Position, &'static [u8]); LEFT_OUT],
    left_out_count: usize,
    item_public: bool,
    test_attribute: bool,
    ignore_attribute: bool,
    own: NameBuf,
    own_field: bool,
    should_panic_attribute: bool,
    listing: [u8; LISTING],
    listing_length: usize,
}

impl Parser {
    pub fn after_type_segment(&self) -> bool {
        let end = self.out.mark();
        if end == 0 || self.out.byte(end - 1) != b'.' {
            return false;
        }
        let mut start = end - 1;
        while start > 0 && start + 64 > end {
            let b = self.out.byte(start - 1);
            if !(b.is_ascii_alphanumeric() || b == b'_') {
                break;
            }
            start -= 1;
        }
        self.out.byte(start).is_ascii_uppercase()
    }

    pub fn at(&self, p: &[u8]) -> bool {
        (self.lexer.token.kind == Kind::Punctuation || self.lexer.token.kind == Kind::Keyword)
            && self.lexer.text() == p
    }

    pub fn configure(&mut self, cfg: &[u8], test_build: bool, test_main: &[u8]) {
        let cl = cfg.len().min(CFG);
        self.cfg[..cl].copy_from_slice(&cfg[..cl]);
        self.cfg_length = cl;
        self.test_build = test_build;
        let tl = test_main.len().min(NAME);
        self.test_main[..tl].copy_from_slice(&test_main[..tl]);
        self.test_main_length = tl;
    }

    pub fn enter(&mut self) -> Result<(), Problem> {
        self.nesting += 1;
        if self.nesting > NESTING {
            let t = self.lexer.token;
            return Err(self.lexer.report.problem(
                b"R010",
                t.start,
                t.length,
                &[b"nesting too deep"],
            ));
        }
        Ok(())
    }

    pub fn entry(&mut self, mark: u64, text: &[u8]) -> Result<(), Problem> {
        if !self.out.since(mark).is_empty() {
            self.write(b", ")?;
        }
        self.write(text)
    }

    pub fn expect(&mut self, p: &[u8]) -> Result<(), Problem> {
        if self.at(p) {
            return self.take();
        }
        Err(self.expected(&[b"`", p, b"`"]))
    }

    pub fn expected(&mut self, what: &[&[u8]]) -> Problem {
        if let Some(p) = self.outside_keyword() {
            return p;
        }
        let t = self.lexer.token;
        let problem = self
            .lexer
            .report
            .problem(b"X006", t.start, t.length, &[b"expected "]);
        let mut i = 0;
        while i < what.len() {
            self.lexer.report.add(what[i]);
            i += 1;
        }
        self.lexer.report.add(b", found ");
        match t.kind {
            Kind::End => self.lexer.report.add(b"end of input"),
            Kind::Text => self.lexer.report.add(b"a string"),
            Kind::Character => self.lexer.report.add(b"a character"),
            Kind::Number => self.lexer.report.add(b"a number"),
            Kind::Lifetime => {
                self.lexer.report.add(b"`'");
                self.found(0);
                self.lexer.report.add(b"`");
            }
            _ => {
                self.lexer.report.add(b"`");
                self.found(40);
                self.lexer.report.add(b"`");
            }
        }
        problem
    }

    pub fn fail(&mut self, parts: &[&[u8]]) -> Problem {
        let t = self.lexer.token;
        self.lexer.report.problem(b"X006", t.start, t.length, parts)
    }

    pub fn finish_input(&mut self) {
        self.lexer.input.finish();
    }

    pub fn finish_output(&mut self) -> bool {
        self.out.output.finish(&mut self.system).is_ok()
    }

    pub fn flush_stray(&mut self) {
        self.lexer.stray();
    }

    fn found(&mut self, limit: usize) {
        let mut n = self.lexer.text_length;
        if limit > 0 && n > limit {
            n = limit;
        }
        let mut i = 0;
        while i < n {
            let c = self.lexer.text[i];
            self.lexer.report.add(&[c]);
            i += 1;
        }
    }

    pub fn in_std_path(&self) -> bool {
        let end = self.out.mark();
        let mut start = end;
        while start > 0 && start + 64 > end {
            let b = self.out.byte(start - 1);
            if !(b.is_ascii_alphanumeric() || b == b'_' || b == b'.') {
                break;
            }
            start -= 1;
        }
        let mut word = [0u8; 6];
        let mut i = 0;
        while i < 6 && start + (i as u64) < end {
            word[i] = self.out.byte(start + i as u64);
            i += 1;
        }
        word.starts_with(b"std.") || word.starts_with(b"core.") || word.starts_with(b"alloc.")
    }

    pub fn in_type_scope(&self) -> bool {
        let n = self.scope_length;
        if n < 2 {
            return false;
        }
        let mut i = n - 1;
        while i > 0 && self.scope[i - 1] != b'.' {
            i -= 1;
        }
        self.scope[i].is_ascii_uppercase()
    }

    pub fn into_system(self) -> System {
        self.system
    }

    pub fn kind(&self) -> Kind {
        self.lexer.token.kind
    }

    pub fn leave(&mut self) {
        self.nesting -= 1;
    }

    pub fn lifetime(&mut self) -> Result<(), Problem> {
        if self.kind() != Kind::Lifetime {
            return Err(self.expected(&[b"a lifetime"]));
        }
        let n = self.lexer.text_length;
        self.saved[..n].copy_from_slice(&self.lexer.text[..n]);
        self.saved_length = n;
        self.take()
    }

    pub fn link(&mut self) -> Result<(), Problem> {
        self.chain += 1;
        if self.chain > CHAIN {
            let t = self.lexer.token;
            return Err(self.lexer.report.problem(
                b"R010",
                t.start,
                t.length,
                &[b"too many list items or statements"],
            ));
        }
        Ok(())
    }

    pub fn listing_bytes(&self) -> &[u8] {
        &self.listing[..self.listing_length]
    }

    pub fn mutable_saved(&mut self) -> Result<(), Problem> {
        let n = self.saved_length;
        let esc = is_escaped_head(&self.saved[..n]);
        let extra = if esc { 1 } else { 0 };
        let start = self.mutables_length;
        let need = 2 + MUT.len() + 2 * (n + extra) + 1;
        if start + need > MUTABLES {
            return Err(self.fail(&[b"too many `mut` parameters"]));
        }
        let mut at = start;
        if start > 0 {
            self.mutables[at] = b',';
            self.mutables[at + 1] = b' ';
            at += 2;
        }
        self.mutables[at..at + MUT.len()].copy_from_slice(MUT);
        at += MUT.len();
        self.mutables[at..at + n].copy_from_slice(&self.saved[..n]);
        at += n;
        if esc {
            self.mutables[at] = b'_';
            at += 1;
        }
        self.mutables[at] = b' ';
        at += 1;
        self.mutables[at..at + n].copy_from_slice(&self.saved[..n]);
        at += n;
        if esc {
            self.mutables[at] = b'_';
            at += 1;
        }
        self.mutables_length = at;
        Ok(())
    }

    pub fn name(&mut self) -> Result<(), Problem> {
        if self.kind() != Kind::Identifier {
            return Err(self.expected(&[b"a name"]));
        }
        let n = self.lexer.text_length;
        self.saved[..n].copy_from_slice(&self.lexer.text[..n]);
        self.saved_length = n;
        self.take()
    }

    pub fn new(system: System, lexer: Lexer, out: Printer, module: &[u8], file: &[u8]) -> Parser {
        let edition = lexer.edition;
        let mut p = Parser {
            system,
            lexer,
            out,
            edition,
            first: true,
            module: [0; NAME],
            module_length: 0,
            file: [0; NAME],
            file_length: 0,
            chained_let: false,
            nesting: 0,
            open: 0,
            indent: 0,
            scope: [0; NAME],
            scope_length: 0,
            self_type: [0; NAME],
            self_type_length: 0,
            saved: [0; TOKEN_LIMIT],
            saved_length: 0,
            regions: NameBuf::new(),
            cfg: [0; CFG],
            cfg_length: 0,
            cfg_off: false,
            test_build: false,
            test_main: [0; NAME],
            test_main_length: 0,
            private_item: false,
            left_out: [(Position::new(), &b""[..]); LEFT_OUT],
            left_out_count: 0,
            item_public: false,
            test_attribute: false,
            ignore_attribute: false,
            own: NameBuf::new(),
            own_field: false,
            should_panic_attribute: false,
            listing: [0; LISTING],
            listing_length: 0,
            hoisted: [0; 2048],
            hoisted_length: 0,
            mutables: [0; MUTABLES],
            mutables_length: 0,
            chain: 0,
            mutable: false,
            unsafe_fn: false,
            abi: WordBuf::new(),
            repr: [0; 8],
            repr_length: 0,
            cases: [0; CASES],
            values: [0; CASES],
            explicit: [false; CASES],
            case_count: 0,
            lifetimes_only: false,
            generics: Generics::new(),
            deferred: Report::new(),
            raw_segment: false,
            has_deferred: false,
            first_loc: None,
            tail: false,
            bare_block: false,
        };
        p.module_length = words::copy(&mut p.module, module);
        p.file_length = words::copy(&mut p.file, file);
        p
    }

    pub fn number_sign_offset(&self, mark: u64) -> Option<u64> {
        let text = self.out.since(mark);
        let mut start = 0usize;
        if text.first() == Some(&b'#') {
            let mut sp = 1usize;
            while sp < text.len() && text[sp] != b' ' {
                sp += 1;
            }
            if sp + 1 >= text.len() || !cap_common::lisp::atom::Atom::is_type_tag(&text[1..sp]) {
                return None;
            }
            start = sp + 1;
        }
        if start >= text.len() || !text[start].is_ascii_digit() {
            return None;
        }
        let mut i = start;
        while i < text.len() {
            let b = text[i];
            let exp_sign = (b == b'+' || b == b'-')
                && i > start
                && (text[i - 1] == b'e' || text[i - 1] == b'E');
            if !b.is_ascii_alphanumeric() && b != b'.' && !exp_sign {
                return None;
            }
            i += 1;
        }
        Some(start as u64)
    }

    pub fn number_since(&self, mark: u64) -> bool {
        self.number_sign_offset(mark).is_some()
    }

    pub fn past_offset(&self, window: u64) -> bool {
        self.lexer.position.offset > window
    }

    pub(crate) fn primary_form(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.raw_segment {
            self.path_expression(ctx)
        } else if self.starts_literal() {
            self.literal()
        } else if self.starts_path() {
            self.path_expression(ctx)
        } else if self.at(b"(") {
            let mark = self.out.mark();
            self.take()?;
            let inner = ctx.bracketed();
            let (count, trailing) = if self.starts_expression() {
                self.arguments(inner)?
            } else {
                (0, false)
            };
            self.expect(b")")?;
            if count == 0 {
                return self.write(b"unit");
            }
            if count == 1 && !trailing {
                return Ok(());
            }
            let end = self.out.mark();
            self.write(b"(make (tuple")?;
            let mut i = 0;
            while i < count {
                self.write(b" _")?;
                i += 1;
            }
            self.write(b") ")?;
            self.out.rotate(mark, end);
            self.write(b")")
        } else if self.at(b"[") {
            let mark = self.out.mark();
            self.take()?;
            let inner = ctx.bracketed();
            if self.starts_expression() {
                self.elements(mark, inner)?;
            } else {
                self.write(b"(make (array _ 0))")?;
            }
            self.expect(b"]")?;
            Ok(())
        } else if self.at(b"|") || self.at(b"||") || self.at(b"move") {
            self.closure_expression(false, ctx)
        } else if self.at(b"yield") {
            self.yield_expression(ctx)
        } else if self.at(b"<") {
            self.qualified_path_expression(ctx)
        } else if self.starts_block_expression() {
            self.block_expression(ctx)
        } else if self.at(b"return") || self.at(b"break") {
            self.write(if self.at(b"return") {
                b"(return"
            } else {
                b"(break"
            })?;
            self.take()?;
            if self.starts_expression() {
                self.write(b" ")?;
                self.expression(ctx)?;
            }
            self.write(b")")
        } else if self.at(b"continue") {
            self.take()?;
            self.write(b"(continue)")
        } else if let Some(p) = self.outside_expression() {
            Err(p)
        } else {
            Err(self.expected(&[b"an expression"]))
        }
    }

    pub fn push_scope(&mut self) -> Result<(), Problem> {
        if self.scope_length + self.saved_length + 1 > NAME {
            return Err(self.fail(&[b"names nested too deep"]));
        }
        let n = self.saved_length;
        let s = self.scope_length;
        self.scope[s..s + n].copy_from_slice(&self.saved[..n]);
        self.scope[s + n] = b'.';
        self.scope_length += n + 1;
        Ok(())
    }

    pub fn replay_pass(&mut self) -> Result<(), Problem> {
        self.lexer.replay();
        self.first = false;
        self.take()?;
        self.file(ParseCtx::new())
    }

    pub fn report_error(
        &mut self,
        reporter: &mut Reporter,
        codes: &Codes,
        name: &[u8],
        p: &Problem,
    ) {
        self.lexer.report.output(*p);
        let p = &self.lexer.report;
        let span = Span::new(0, p.at, p.length);
        let mut d = match Diagnostic::new(codes, Severity::Error, p.code, name, span) {
            Some(d) => d,
            None => return,
        };
        d.detail(p.text());
        let at = p.at;
        let mut line = [0u8; 256];
        let start = at.offset + 1 - at.column as u64;
        let n = match self
            .lexer
            .input
            .history(&mut self.system, start, start + 256, &mut line)
        {
            Ok(n) => n,
            Err(_) => 0,
        };
        let mut end = 0;
        while end < n && line[end] != b'\n' {
            end += 1;
        }
        reporter.report(&mut self.system, &d, &line[..end]);
    }

    pub fn report_strays(&mut self, reporter: &mut Reporter, codes: &Codes, name: &[u8]) {
        let count = self.lexer.stray_count;
        let mut i = 0;
        while i < count && i < crate::lexer::STRAYS {
            let span = Span::new(0, self.lexer.strays[i], 0);
            if let Some(mut d) = Diagnostic::new(codes, Severity::Warning, b"W018", name, span) {
                d.detail(b"dropped; a note belongs just before a parenthesised expression");
                reporter.report(&mut self.system, &d, b"");
            }
            i += 1;
        }
        i = 0;
        while i < self.left_out_count {
            let (at, what) = self.left_out[i];
            let span = Span::new(0, at, 0);
            if let Some(mut d) = Diagnostic::new(codes, Severity::Warning, b"W017", name, span) {
                let mut text = [0u8; 128];
                let head = b"left out: ";
                let n = (head.len() + what.len()).min(text.len());
                text[..head.len()].copy_from_slice(head);
                text[head.len()..n].copy_from_slice(&what[..n - head.len()]);
                d.detail(&text[..n]);
                reporter.report(&mut self.system, &d, b"");
            }
            i += 1;
        }
    }

    pub(crate) fn result(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.at(b"->") {
            self.take()?;
            let ty = self.out.mark();
            self.type_expression(ctx.with_in_result(true))?;
            if self.owns(b"result") {
                self.owned(ty)?;
            }
        } else {
            self.write(b"unit")?;
        }
        self.own.clear();
        Ok(())
    }

    pub fn run_first_pass(&mut self) -> Result<(), Problem> {
        self.first = true;
        self.take()?;
        self.file(ParseCtx::new())?;
        if self.has_deferred {
            self.lexer.report.copy(&self.deferred);
            return Err(Problem::Reported);
        }
        Ok(())
    }

    pub fn starts_assignment_operator(&self) -> bool {
        self.at(b"=")
            || self.at(b"+=")
            || self.at(b"-=")
            || self.at(b"*=")
            || self.at(b"/=")
            || self.at(b"%=")
            || self.at(b"&=")
            || self.at(b"|=")
            || self.at(b"^=")
            || self.at(b"<<=")
            || self.at(b">>=")
    }

    pub fn starts_block_expression(&self) -> bool {
        self.at(b"{")
            || self.at(b"if")
            || self.at(b"while")
            || self.at(b"for")
            || self.at(b"loop")
            || self.at(b"match")
            || self.at(b"unsafe")
            || self.at(b"async")
            || self.at(b"gen")
    }

    pub fn starts_comparison_operator(&self) -> bool {
        self.at(b"==")
            || self.at(b"!=")
            || self.at(b"<")
            || self.at(b">")
            || self.at(b"<=")
            || self.at(b">=")
    }

    pub fn starts_expression(&self) -> bool {
        self.starts_literal()
            || self.starts_path()
            || self.starts_block_expression()
            || self.at(b"(")
            || self.at(b"[")
            || self.at(b"|")
            || self.at(b"||")
            || self.at(b"move")
            || self.at(b"<")
            || self.at(b"return")
            || self.at(b"break")
            || self.at(b"continue")
            || self.at(b"yield")
            || self.at(b"-")
            || self.at(b"!")
            || self.at(b"*")
            || self.at(b"&")
            || self.at(b"&&")
            || self.at(b"..")
            || self.at(b"..=")
    }

    pub fn starts_item(&self) -> bool {
        self.at(b"#")
            || self.at(b"pub")
            || self.at(b"use")
            || self.at(b"mod")
            || self.at(b"const")
            || self.at(b"static")
            || self.at(b"type")
            || self.at(b"struct")
            || self.at(b"enum")
            || self.at(b"trait")
            || self.at(b"impl")
            || self.at(b"unsafe")
            || self.at(b"async")
            || self.at(b"gen")
            || self.at(b"extern")
            || self.at(b"fn")
            || self.kind() == Kind::Identifier
    }

    pub fn starts_literal(&self) -> bool {
        self.kind() == Kind::Number
            || self.kind() == Kind::Float
            || self.kind() == Kind::Text
            || self.kind() == Kind::Character
            || self.at(b"true")
            || self.at(b"false")
    }

    pub fn starts_path(&self) -> bool {
        self.raw_segment
            || self.kind() == Kind::Identifier
            || self.at(b"self")
            || self.at(b"super")
            || self.at(b"crate")
            || self.at(b"Self")
    }

    pub fn starts_pattern(&self) -> bool {
        self.at(b"_")
            || self.at(b"..")
            || self.starts_literal()
            || self.at(b"-")
            || self.at(b"(")
            || self.at(b"[")
            || self.at(b"&")
            || self.at(b"&&")
            || self.at(b"mut")
            || self.at(b"ref")
            || self.starts_path()
    }

    pub fn starts_statement(&self) -> bool {
        self.at(b"#")
            || self.at(b"let")
            || self.at(b"const")
            || self.at(b"use")
            || self.at(b";")
            || self.starts_expression()
    }

    pub fn starts_type(&self) -> bool {
        self.starts_path()
            || self.at(b"&")
            || self.at(b"&&")
            || self.at(b"*")
            || self.at(b"[")
            || self.at(b"(")
            || self.at(b"fn")
            || self.at(b"unsafe")
            || self.at(b"extern")
            || self.at(b"dyn")
            || self.at(b"impl")
            || self.at(b"for")
            || self.at(b"<")
            || self.at(b"_")
            || self.at(b"!")
    }

    pub fn statement_done(&mut self) -> Result<(), Problem> {
        self.tail = false;
        if self.open == 0 {
            return self.out.flush(&mut self.system, true);
        }
        Ok(())
    }

    pub(crate) fn struct_body(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.at(b"{") {
            self.take()?;
            if self.at(b"#") || self.at(b"pub") || self.kind() == Kind::Identifier {
                self.fields(ctx)?;
            }
            self.expect(b"}")?;
        } else if self.at(b"(") {
            self.take()?;
            if self.at(b"#") || self.at(b"pub") || self.starts_type() {
                self.tuple_fields(0, ctx)?;
            }
            self.expect(b")")?;
            self.expect(b";")?;
        } else if self.at(b";") {
            self.take()?;
        } else {
            return Err(self.expected(&[b"`{`, `(` or `;`"]));
        }
        Ok(())
    }

    pub fn system_mut(&mut self) -> &mut System {
        &mut self.system
    }

    pub fn take(&mut self) -> Result<(), Problem> {
        self.lexer.token(&mut self.system)
    }

    pub fn unlink(&mut self) {
        self.chain -= 1;
    }

    pub fn write(&mut self, text: &[u8]) -> Result<(), Problem> {
        self.out.token(text)
    }

    fn write_hex(&mut self, mut c: u32) -> Result<(), Problem> {
        let mut tmp = [0u8; 8];
        let mut n = 0;
        loop {
            tmp[n] = HEX[(c & 15) as usize];
            n += 1;
            c >>= 4;
            if c == 0 {
                break;
            }
        }
        while n > 0 {
            n -= 1;
            self.write(&[tmp[n]])?;
        }
        Ok(())
    }

    pub fn write_listing(&mut self, sink: cap_common::system::file::File) -> bool {
        let n = self.listing_length;
        self.system.write(sink, &self.listing[..n]).is_ok()
    }

    pub fn write_literal(&mut self) -> Result<(), Problem> {
        self.write_literal_signed(false)
    }

    pub fn write_literal_signed(&mut self, negative: bool) -> Result<(), Problem> {
        let t = self.lexer.token;
        match t.kind {
            Kind::Number => {
                let n = self.lexer.text_length;
                if n > 0 {
                    let mut tag = [0u8; 16];
                    let tl = if n < tag.len() { n } else { tag.len() };
                    tag[..tl].copy_from_slice(&self.lexer.text[..tl]);
                    self.write(b"#")?;
                    self.write(&tag[..tl])?;
                    self.write(b" ")?;
                }
                if negative {
                    self.write(b"-")?;
                }
                self.write_number(t.value)?;
                if !negative && t.value > i64::MAX as u128 {
                    self.write(b"N")?;
                }
            }
            Kind::Float => {
                let n = self.lexer.text_length;
                let mut raw = [0u8; 256];
                let rl = if n < raw.len() { n } else { raw.len() };
                raw[..rl].copy_from_slice(&self.lexer.text[..rl]);
                if let Some(tag) = cap_common::lisp::atom::Atom::suffix(&raw[..rl]) {
                    let tl = tag.len();
                    let nl = rl - tl;
                    self.write(b"#")?;
                    self.write(&raw[nl..rl])?;
                    self.write(b" ")?;
                    if negative {
                        self.write(b"-")?;
                    }
                    self.out.token(&raw[..nl])?;
                } else {
                    if negative {
                        self.write(b"-")?;
                    }
                    self.out.token(&raw[..rl])?;
                }
            }
            Kind::Character if t.byte => {
                self.write(b"#u8 ")?;
                self.write_number(t.value)?;
            }
            Kind::Character => {
                let c = t.value as u32;
                if c == 32 {
                    self.write(b"\\space")?;
                } else if c == 10 {
                    self.write(b"\\newline")?;
                } else if c == 9 {
                    self.write(b"\\tab")?;
                } else if c == 13 {
                    self.write(b"\\return")?;
                } else if c == 12 {
                    self.write(b"\\formfeed")?;
                } else if c == 8 {
                    self.write(b"\\backspace")?;
                } else if c > 0x20 && c < 0x7F {
                    self.write(b"\\")?;
                    self.write(&[c as u8])?;
                } else {
                    let u = [
                        b'\\',
                        b'u',
                        HEX[((c >> 12) & 0xf) as usize],
                        HEX[((c >> 8) & 0xf) as usize],
                        HEX[((c >> 4) & 0xf) as usize],
                        HEX[(c & 0xf) as usize],
                    ];
                    self.write(&u)?;
                }
            }
            Kind::Text if t.byte => {
                self.write(b"(byte-array [")?;
                let n = self.lexer.text_length;
                let mut i = 0;
                while i < n {
                    if i > 0 {
                        self.write(b" ")?;
                    }
                    let b = self.lexer.text[i];
                    self.write_number(b as u128)?;
                    i += 1;
                }
                self.write(b"])")?;
            }
            Kind::Text => {
                self.write(b"\"")?;
                let n = self.lexer.text_length;
                let mut i = 0;
                while i < n {
                    let b = self.lexer.text[i];
                    if b == b'"' || b == b'\\' {
                        self.write(&[b'\\', b])?;
                    } else if b == b'\n' {
                        self.write(b"\\n")?;
                    } else if b == b'\t' {
                        self.write(b"\\t")?;
                    } else if b == b'\r' {
                        self.write(b"\\r")?;
                    } else if b < 0x20 || b == 0x7F {
                        self.write(b"\\x")?;
                        self.write_hex(b as u32)?;
                        self.write(b";")?;
                    } else {
                        self.write(&[b])?;
                    }
                    i += 1;
                }
                self.write(b"\"")?;
            }
            _ => {
                if self.at(b"true") {
                    self.write(b"true")?;
                } else if self.at(b"false") {
                    self.write(b"false")?;
                } else {
                    return Err(self.expected(&[b"a literal"]));
                }
            }
        }
        self.take()
    }

    pub fn write_number(&mut self, value: u128) -> Result<(), Problem> {
        if value <= u64::MAX as u128 {
            let mut d = [0u8; 20];
            let n = decimal(value as u64, &mut d);
            return self.out.token(&d[..n]);
        }
        let mut d = [0u8; 40];
        let n = digits_u128(value, &mut d);
        self.out.token(&d[..n])
    }

    pub fn write_saved(&mut self) -> Result<(), Problem> {
        let n = self.saved_length;
        let mut i = 0;
        while i < n {
            let b = [self.saved[i]];
            self.out.token(&b)?;
            i += 1;
        }
        if is_escaped_head(&self.saved[..n]) {
            self.out.token(b"_")?;
        }
        Ok(())
    }

    pub fn write_self_type(&mut self) -> Result<(), Problem> {
        if self.self_type_length == 0 {
            return self.write(b"Self");
        }
        let generic = self.generics.outer_count > 0;
        if generic {
            self.out.token(b"(instance ")?;
        }
        let n = self.self_type_length;
        let mut i = 0;
        while i < n {
            let b = [self.self_type[i]];
            self.out.token(&b)?;
            i += 1;
        }
        if generic {
            self.write_impl_parameter_names()?;
            self.out.token(b")")?;
        }
        Ok(())
    }

    pub fn write_signed(&mut self, value: i128) -> Result<(), Problem> {
        if value < 0 {
            self.write(b"-")?;
            return self.write_number(value.unsigned_abs());
        }
        self.write_number(value as u128)
    }

    pub fn write_token(&mut self) -> Result<(), Problem> {
        let n = self.lexer.text_length;
        let mut i = 0;
        while i < n {
            let b = [self.lexer.text[i]];
            self.out.token(&b)?;
            i += 1;
        }
        self.take()
    }

    pub fn written(&mut self, first: bool) -> Result<(), Problem> {
        let keep = self.first == first;
        if !self.out.empty() {
            self.write(b"\n")?;
        }
        self.out.flush(&mut self.system, keep)
    }
}

pub fn is_escaped_head(name: &[u8]) -> bool {
    if cap_common::text::words::one_of(
        name,
        &[b"fail", b"ghost", b"handle", b"new", b"old", b"spawn"],
    ) {
        return true;
    }
    if !forms::is_head(name) {
        return false;
    }
    if forms::group(name) == Some(&b"generic"[..]) {
        return false;
    }
    !cap_common::text::words::one_of(
        name,
        &[
            b"abs",
            b"min",
            b"max",
            b"select",
            b"drop",
            b"panic",
            b"defer",
            b"throw",
            b"rethrow",
            b"forward",
            b"undef",
            b"setjmp",
            b"longjmp",
            b"clz",
            b"ctz",
            b"popcnt",
            b"bswap",
            b"bitrev",
            b"rotl",
            b"rotr",
            b"spaceship",
            b"fadd",
            b"fsub",
            b"fmul",
            b"fdiv",
            b"frem",
            b"fma",
            b"fsqrt",
            b"fneg",
            b"fabs",
            b"fmin",
            b"fmax",
            b"fclassify",
            b"typeid",
            b"alloca",
            b"vcall",
        ],
    )
}

fn digits_u128(mut value: u128, out: &mut [u8; 40]) -> usize {
    let mut tmp = [0u8; 40];
    let mut n = 0;
    loop {
        tmp[n] = b'0' + (value % 10) as u8;
        n += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    let mut i = 0;
    while i < n {
        out[i] = tmp[n - 1 - i];
        i += 1;
    }
    n
}

pub(crate) fn ffi_primitive(path: &[u8]) -> Option<&'static [u8]> {
    let name = if let Some(n) = path.strip_prefix(b"core.ffi.") {
        n
    } else if let Some(n) = path.strip_prefix(b"std.ffi.") {
        n
    } else if let Some(n) = path.strip_prefix(b"core.os.raw.") {
        n
    } else {
        path.strip_prefix(b"std.os.raw.")?
    };
    Some(match name {
        b"c_char" | b"c_uchar" => b"u8",
        b"c_schar" => b"i8",
        b"c_short" => b"i16",
        b"c_ushort" => b"u16",
        b"c_int" | b"c_long" => b"i32",
        b"c_uint" | b"c_ulong" => b"u32",
        b"c_longlong" => b"i64",
        b"c_ulonglong" => b"u64",
        b"c_float" => b"f32",
        b"c_double" => b"f64",
        _ => return None,
    })
}
