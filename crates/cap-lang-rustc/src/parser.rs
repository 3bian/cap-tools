// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::edition::Edition;
use crate::kind::Kind;
use crate::lexer::{Lexer, TOKEN_LIMIT};
use crate::printer::Printer;
use crate::problem::{Problem, Report};
use cap_common::lisp::forms;
use cap_common::lisp::position::Position;
use cap_common::system::system::System;
use cap_common::text::words;

pub const NAME: usize = 1024;
pub const NESTING: u32 = 256;
pub const CHAIN: u32 = 4096;
pub const CASES: usize = 4096;
const MUTABLES: usize = 4096;
pub const MUT: &[u8] = b"^:mut ";
pub const CFG: usize = 4096;
pub const LEFT_OUT: usize = 16;
pub const LISTING: usize = 65536;

pub struct Parser {
    pub system: System,
    pub lexer: Lexer,
    pub out: Printer,
    pub edition: Edition,
    pub first: bool,
    pub module: [u8; NAME],
    pub module_length: usize,
    pub file: [u8; NAME],
    pub file_length: usize,
    pub no_struct: bool,
    pub in_condition: bool,
    pub chained_let: bool,
    pub nesting: u32,
    pub open: u32,
    pub indent: u32,
    pub scope: [u8; NAME],
    pub scope_length: usize,
    pub self_type: [u8; NAME],
    pub self_type_length: usize,
    pub hoisted: [u8; 2048],
    pub hoisted_length: usize,
    pub saved: [u8; TOKEN_LIMIT],
    pub saved_length: usize,
    pub regions: [u8; 256],
    pub regions_length: usize,
    pub mutables: [u8; MUTABLES],
    pub mutables_length: usize,
    pub chain: u32,
    pub mutable: bool,
    pub unsafe_fn: bool,
    pub abi: [u8; 64],
    pub abi_length: usize,
    pub repr: [u8; 8],
    pub repr_length: usize,
    pub cases: [u64; CASES],
    pub values: [i128; CASES],
    pub explicit: [bool; CASES],
    pub case_count: usize,
    pub lifetimes_only: bool,
    pub generics: crate::generic::Generics,
    pub deferred: Report,
    pub raw_segment: bool,
    pub has_deferred: bool,
    pub first_loc: Option<(u64, u64)>,
    pub tail: bool,
    pub in_result: bool,
    pub in_trait: bool,
    pub in_trait_impl: bool,
    pub bare_block: bool,
    pub cfg: [u8; CFG],
    pub cfg_length: usize,
    pub cfg_off: bool,
    pub test_build: bool,
    pub test_main: [u8; NAME],
    pub test_main_length: usize,
    pub private_item: bool,
    pub left_out: [(Position, &'static [u8]); LEFT_OUT],
    pub left_out_count: usize,
    pub item_public: bool,
    pub drop_impl: bool,
    pub struct_fields: bool,
    pub test_attribute: bool,
    pub ignore_attribute: bool,
    pub own: [u8; 256],
    pub own_length: usize,
    pub own_field: bool,
    pub in_meta: bool,
    pub should_panic_attribute: bool,
    pub listing: [u8; LISTING],
    pub listing_length: usize,
}

fn digits(mut value: u128, out: &mut [u8; 40]) -> usize {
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

const HEX: &[u8; 16] = b"0123456789abcdef";

impl Parser {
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
            no_struct: false,
            in_condition: false,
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
            regions: [0; 256],
            regions_length: 0,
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
            drop_impl: false,
            struct_fields: false,
            test_attribute: false,
            ignore_attribute: false,
            own: [0; 256],
            own_length: 0,
            own_field: false,
            in_meta: false,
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
            abi: [0; 64],
            abi_length: 0,
            repr: [0; 8],
            repr_length: 0,
            cases: [0; CASES],
            values: [0; CASES],
            explicit: [false; CASES],
            case_count: 0,
            lifetimes_only: false,
            generics: crate::generic::Generics::new(),
            deferred: Report::new(),
            raw_segment: false,
            has_deferred: false,
            first_loc: None,
            tail: false,
            in_result: false,
            in_trait: false,
            in_trait_impl: false,
            bare_block: false,
        };
        p.module_length = words::copy(&mut p.module, module);
        p.file_length = words::copy(&mut p.file, file);
        p
    }

    pub fn take(&mut self) -> Result<(), Problem> {
        self.lexer.token(&mut self.system)
    }

    pub fn at(&self, p: &[u8]) -> bool {
        (self.lexer.token.kind == Kind::Punctuation || self.lexer.token.kind == Kind::Keyword)
            && self.lexer.text() == p
    }

    pub fn kind(&self) -> Kind {
        self.lexer.token.kind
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

    pub fn fail(&mut self, parts: &[&[u8]]) -> Problem {
        let t = self.lexer.token;
        self.lexer.report.problem(b"X006", t.start, t.length, parts)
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

    pub fn lifetime(&mut self) -> Result<(), Problem> {
        if self.kind() != Kind::Lifetime {
            return Err(self.expected(&[b"a lifetime"]));
        }
        let n = self.lexer.text_length;
        self.saved[..n].copy_from_slice(&self.lexer.text[..n]);
        self.saved_length = n;
        self.take()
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

    pub fn starts_path(&self) -> bool {
        self.raw_segment
            || self.kind() == Kind::Identifier
            || self.at(b"self")
            || self.at(b"super")
            || self.at(b"crate")
            || self.at(b"Self")
    }

    pub fn starts_literal(&self) -> bool {
        self.kind() == Kind::Number
            || self.kind() == Kind::Float
            || self.kind() == Kind::Text
            || self.kind() == Kind::Character
            || self.at(b"true")
            || self.at(b"false")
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

    pub fn starts_statement(&self) -> bool {
        self.at(b"let")
            || self.at(b"const")
            || self.at(b"use")
            || self.at(b";")
            || self.starts_expression()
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

    pub fn write(&mut self, text: &[u8]) -> Result<(), Problem> {
        self.out.token(text)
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

    pub fn write_number(&mut self, value: u128) -> Result<(), Problem> {
        let mut d = [0u8; 40];
        let n = digits(value, &mut d);
        self.out.token(&d[..n])
    }

    pub fn write_signed(&mut self, value: i128) -> Result<(), Problem> {
        if value < 0 {
            self.write(b"-")?;
            return self.write_number(value.unsigned_abs());
        }
        self.write_number(value as u128)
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
                    const HEX: &[u8; 16] = b"0123456789abcdef";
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

    pub fn entry(&mut self, mark: u64, text: &[u8]) -> Result<(), Problem> {
        if !self.out.since(mark).is_empty() {
            self.write(b", ")?;
        }
        self.write(text)
    }

    pub fn located_statements(&mut self) -> Result<u32, Problem> {
        self.link()?;
        let r = if self.at(b";") {
            self.statements()
        } else {
            match self.statement_loc() {
                Ok(()) => match self.statements() {
                    Ok(n) => Ok(1 + n),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            }
        };
        self.unlink();
        r
    }

    pub fn statement_loc(&mut self) -> Result<(), Problem> {
        self.out.line(self.indent)?;
        let start = self.out.mark() - 1 - 2 * self.indent as u64;
        let at = self.lexer.token.start;
        self.write(b"(loc \"")?;
        let n = self.file_length;
        let mut i = 0;
        while i < n {
            let b = self.file[i];
            if b == b'"' || b == b'\\' {
                self.write(b"\\")?;
            }
            self.write(&[b])?;
            i += 1;
        }
        self.write(b"\" ")?;
        self.write_number(at.line as u128)?;
        self.write(b" ")?;
        self.write_number(at.column as u128)?;
        self.write(b")")?;
        if self.first_loc.is_none() {
            self.first_loc = Some((start, self.out.mark() - start));
        }
        Ok(())
    }

    pub fn head(&mut self, mark: u64, at: Position, word: &[u8]) -> Result<(), Problem> {
        if self.private_item {
            self.private_item = false;
            let attrs = self.out.since(mark);
            let exported = words::find(attrs, b":no_mangle").is_some()
                || words::find(attrs, b":export_name").is_some()
                || words::find(attrs, b":macro_export").is_some();
            let mapless: [&[u8]; 3] = [b"def ^:const", b"extern", b"deftype"];
            if !exported && !words::one_of(word, &mapless) {
                self.entry(mark, b":private true")?;
            }
        }
        let attributes = !self.out.since(mark).is_empty();
        let start = self.out.mark();
        if word != b"declare" {
            self.write(b"(loc \"")?;
            let n = self.file_length;
            let mut i = 0;
            while i < n {
                let b = self.file[i];
                if b == b'"' || b == b'\\' {
                    self.write(b"\\")?;
                }
                self.write(&[b])?;
                i += 1;
            }
            self.write(b"\" ")?;
            self.write_number(at.line as u128)?;
            self.write(b" ")?;
            self.write_number(at.column as u128)?;
            self.write(b")\n")?;
        }
        self.write(b"(")?;
        self.write(word)?;
        self.write(b" ")?;
        let meta = attributes && word == b"def";
        if meta {
            self.write(b"^{")?;
            self.out.rotate(mark, start);
            self.write(b"} ")?;
        }
        let n = self.scope_length;
        let mut i = 0;
        while i < n {
            let b = [self.scope[i]];
            self.write(&b)?;
            i += 1;
        }
        if self.in_type_scope() {
            let saved = self.saved;
            self.write(&saved[..self.saved_length])?;
        } else {
            self.write_saved()?;
        }
        if attributes && !meta {
            self.write(b" {")?;
            self.out.rotate(mark, start);
            self.write(b"}")?;
        } else if !attributes {
            self.out.rotate(mark, start);
        }
        Ok(())
    }

    pub fn configured(&mut self, mark: u64, before: u64, start: u64) -> Result<(), Problem> {
        let mut text = [0u8; 4096];
        let since = self.out.since(start);
        if since.len() > text.len() {
            return Ok(());
        }
        let n = since.len();
        text[..n].copy_from_slice(since);
        let t = &text[..n];
        if t.len() > 5 && &t[..5] == b":cfg " {
            self.out.truncate(before);
            if !crate::cfg::holds(&t[5..], &self.cfg[..self.cfg_length]) {
                self.cfg_off = true;
            }
        } else if t.len() > 10 && &t[..10] == b":cfg_attr " {
            self.out.truncate(before);
            let list = &t[10..];
            let end = crate::cfg::first_end(list);
            let mut one = [0u8; 4096];
            one[0] = b'[';
            one[1..end].copy_from_slice(&list[1..end]);
            one[end] = b']';
            if crate::cfg::holds(&one[..end + 1], &self.cfg[..self.cfg_length]) {
                let mut rest = [0u8; 4096];
                let rn = self.owned_attributes(&list[end..list.len() - 1], &mut rest)?;
                self.attributes_of(mark, &rest[..rn])?;
            }
        } else if t == b":test true" {
            self.out.truncate(before);
            self.test_attribute = true;
            if !self.test_build {
                self.cfg_off = true;
            }
        } else if t == b":ignore true" || (t.len() > 8 && &t[..8] == b":ignore ") {
            self.out.truncate(before);
            self.ignore_attribute = true;
        } else if t == b":should_panic true" || (t.len() > 14 && &t[..14] == b":should_panic ") {
            self.out.truncate(before);
            self.should_panic_attribute = true;
        }
        Ok(())
    }

    fn owned_attributes(&mut self, list: &[u8], out: &mut [u8; 4096]) -> Result<usize, Problem> {
        let mut n = 0;
        let mut at = 0;
        while at < list.len() {
            while at < list.len() && list[at] == b' ' {
                at += 1;
            }
            if at >= list.len() {
                break;
            }
            let start = at;
            let mut depth = 0u32;
            while at < list.len() && !(depth == 0 && list[at] == b' ' && at > start) {
                if list[at] == b'[' {
                    depth += 1;
                } else if list[at] == b']' {
                    depth = depth.saturating_sub(1);
                }
                at += 1;
            }
            let item = &list[start..at];
            if item == b":cap.own" {
                self.own_field = true;
            } else if item.len() > 10 && &item[..10] == b"[:cap.own " {
                let mut i = 10;
                while i < item.len() {
                    if item[i] == b':' {
                        let mut j = i + 1;
                        while j < item.len() && item[j] != b' ' && item[j] != b']' {
                            j += 1;
                        }
                        let name = &item[i + 1..j];
                        if self.own_length + name.len() + 1 > self.own.len() {
                            return Err(self.fail(&[b"too many names in `cap::own`"]));
                        }
                        self.own[self.own_length..self.own_length + name.len()]
                            .copy_from_slice(name);
                        self.own[self.own_length + name.len()] = b'\n';
                        self.own_length += name.len() + 1;
                        i = j;
                    } else {
                        i += 1;
                    }
                }
            } else if !item.is_empty() && item != b" " {
                out[n..n + item.len()].copy_from_slice(item);
                out[n + item.len()] = b' ';
                n += item.len() + 1;
            }
            while at < list.len() && list[at] == b' ' {
                at += 1;
            }
        }
        Ok(n)
    }

    pub fn owns(&self, name: &[u8]) -> bool {
        let mut start = 0;
        let mut i = 0;
        while i < self.own_length {
            if self.own[i] == b'\n' {
                if &self.own[start..i] == name {
                    return true;
                }
                start = i + 1;
            }
            i += 1;
        }
        false
    }

    pub fn owned(&mut self, at: u64) -> Result<(), Problem> {
        let text = self.out.since(at);
        if text.len() < 5 || &text[..5] != b"(ptr " {
            return Err(self.fail(&[b"`cap::own` names a value that is not a raw pointer"]));
        }
        self.out.remove(at, 5);
        self.out.insert(at, b"(own ")
    }

    fn attributes_of(&mut self, mark: u64, list: &[u8]) -> Result<(), Problem> {
        let mut at = 0;
        while at < list.len() {
            while at < list.len() && list[at] == b' ' {
                at += 1;
            }
            if at >= list.len() {
                break;
            }
            let start = at;
            if list[at] == b'[' {
                let mut depth = 0u32;
                while at < list.len() {
                    if list[at] == b'[' {
                        depth += 1;
                    } else if list[at] == b']' {
                        depth -= 1;
                        if depth == 0 {
                            at += 1;
                            break;
                        }
                    }
                    at += 1;
                }
                self.entry(mark, &list[start + 1..at - 1])?;
            } else {
                while at < list.len() && list[at] != b' ' {
                    at += 1;
                }
                self.entry(mark, &list[start..at])?;
                self.write(b" true")?;
            }
        }
        Ok(())
    }

    pub fn left_out(&mut self, at: Position, what: &'static [u8]) {
        if self.first || self.left_out_count == LEFT_OUT {
            return;
        }
        self.left_out[self.left_out_count] = (at, what);
        self.left_out_count += 1;
    }

    pub fn configured_out(&mut self) -> bool {
        let off = self.cfg_off;
        self.cfg_off = false;
        off
    }

    pub fn skip_item(&mut self) -> Result<(), Problem> {
        let mut depth = 0u32;
        let mut assigned = false;
        loop {
            if self.kind() == Kind::End {
                return Ok(());
            }
            if self.at(b"(") || self.at(b"[") || self.at(b"{") {
                depth += 1;
            } else if self.at(b")") || self.at(b"]") || self.at(b"}") {
                let brace = self.at(b"}");
                depth = depth.saturating_sub(1);
                if depth == 0 && brace && !assigned {
                    self.take()?;
                    if self.at(b";") {
                        self.take()?;
                    }
                    return Ok(());
                }
            } else if depth == 0 && self.at(b"=") {
                assigned = true;
            } else if depth == 0 && self.at(b";") {
                return self.take();
            }
            self.take()?;
        }
    }

    pub fn list(&mut self, parts: &[&[u8]]) {
        if self.first {
            return;
        }
        let mut total = 1;
        let mut k = 0;
        while k < parts.len() {
            total += parts[k].len();
            k += 1;
        }
        if self.listing_length + total > LISTING {
            return;
        }
        k = 0;
        while k < parts.len() {
            let p = parts[k];
            let l = self.listing_length;
            self.listing[l..l + p.len()].copy_from_slice(p);
            self.listing_length += p.len();
            k += 1;
        }
        self.listing[self.listing_length] = b'\n';
        self.listing_length += 1;
    }

    pub fn path_attribute(&self, mark: u64) -> Option<(usize, usize)> {
        let a = self.out.since(mark);
        let mut i = 0;
        while i + 7 <= a.len() {
            if &a[i..i + 7] == b":path \"" {
                let start = i + 7;
                let mut end = start;
                while end < a.len() && a[end] != b'"' {
                    end += 1;
                }
                return Some((start, end));
            }
            i += 1;
        }
        None
    }

    pub fn declared_regions(&mut self, mark: u64) -> Result<(), Problem> {
        self.clear_own_generics();
        if !self.at(b"<") {
            return Ok(());
        }
        let saved = self.saved;
        let saved_length = self.saved_length;
        self.regions_length = 0;
        self.generics()?;
        self.saved = saved;
        self.saved_length = saved_length;
        if self.regions_length > 0 {
            let mut text = [0u8; 256 + 12];
            text[..10].copy_from_slice(b":regions [");
            let n = self.regions_length;
            text[10..10 + n].copy_from_slice(&self.regions[..n]);
            text[10 + n] = b']';
            self.entry(mark, &text[..11 + n])?;
        }
        Ok(())
    }

    pub fn written(&mut self, first: bool) -> Result<(), Problem> {
        let keep = self.first == first;
        if !self.out.empty() {
            self.write(b"\n")?;
        }
        self.out.flush(&mut self.system, keep)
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

    pub fn statement_done(&mut self) -> Result<(), Problem> {
        self.tail = false;
        if self.open == 0 {
            return self.out.flush(&mut self.system, true);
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

    pub fn starts_comparison_operator(&self) -> bool {
        self.at(b"==")
            || self.at(b"!=")
            || self.at(b"<")
            || self.at(b">")
            || self.at(b"<=")
            || self.at(b">=")
    }

    pub fn attributes_after(&mut self, mark: u64, middle: u64) -> Result<(), Problem> {
        if middle == mark {
            return Ok(());
        }
        let length = middle - mark;
        self.out.rotate(mark, middle);
        let end = self.out.mark();
        self.out.insert(end - length, b" {")?;
        self.write(b"}")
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

    pub fn unlink(&mut self) {
        self.chain -= 1;
    }

    pub fn leave(&mut self) {
        self.nesting -= 1;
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

    pub(crate) fn struct_body(&mut self) -> Result<(), Problem> {
        if self.at(b"{") {
            self.take()?;
            if self.at(b"#") || self.at(b"pub") || self.kind() == Kind::Identifier {
                self.fields()?;
            }
            self.expect(b"}")?;
        } else if self.at(b"(") {
            self.take()?;
            if self.at(b"#") || self.at(b"pub") || self.starts_type() {
                self.tuple_fields(0)?;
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

    pub(crate) fn result(&mut self) -> Result<(), Problem> {
        if self.at(b"->") {
            self.take()?;
            let ty = self.out.mark();
            let prev = self.in_result;
            self.in_result = true;
            let r = self.type_expression();
            self.in_result = prev;
            r?;
            if self.owns(b"result") {
                self.owned(ty)?;
            }
        } else {
            self.write(b"unit")?;
        }
        self.own_length = 0;
        Ok(())
    }

    pub(crate) fn primary_form(&mut self) -> Result<(), Problem> {
        if self.raw_segment {
            self.path_expression()
        } else if self.starts_literal() {
            self.literal()
        } else if self.starts_path() {
            self.path_expression()
        } else if self.at(b"(") {
            let mark = self.out.mark();
            self.take()?;
            let no_struct = self.no_struct;
            let in_condition = self.in_condition;
            self.no_struct = false;
            self.in_condition = false;
            let (count, trailing) = if self.starts_expression() {
                self.arguments()?
            } else {
                (0, false)
            };
            self.expect(b")")?;
            self.no_struct = no_struct;
            self.in_condition = in_condition;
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
            let no_struct = self.no_struct;
            let in_condition = self.in_condition;
            self.no_struct = false;
            self.in_condition = false;
            if self.starts_expression() {
                self.elements(mark)?;
            } else {
                self.write(b"(make (array _ 0))")?;
            }
            self.expect(b"]")?;
            self.no_struct = no_struct;
            self.in_condition = in_condition;
            Ok(())
        } else if self.at(b"|") || self.at(b"||") || self.at(b"move") {
            self.closure_expression(false)
        } else if self.at(b"yield") {
            self.yield_expression()
        } else if self.at(b"<") {
            self.qualified_path_expression()
        } else if self.starts_block_expression() {
            self.block_expression()
        } else if self.at(b"return") || self.at(b"break") {
            self.write(if self.at(b"return") {
                b"(return"
            } else {
                b"(break"
            })?;
            self.take()?;
            if self.starts_expression() {
                self.write(b" ")?;
                self.expression()?;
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
}

pub fn is_escaped_head(name: &[u8]) -> bool {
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
