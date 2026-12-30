// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod declarations;
mod expressions;
mod statements;
mod unit;

use cap_common::export::lower::{self, NOTE_LENGTH};
use cap_common::system::system::System;
use cap_common::text::name_buf::NameBuf;
use cap_common::text::number::decimal;
use cap_common::window::output::Output;

use crate::buffer::Buffer;
use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::lex::lexer::KEPT;
use crate::lex::token::{NO_NAME, Token, WORD};
pub(crate) use crate::parse::parser::expressions::spelling_of;
use crate::preprocess::preprocessor::Preprocessor;

use super::dialect::Dialect;
use super::parse_ctx::{InitCtx, ParseCtx};
use super::scope::Scope;

pub struct Parser {
    pub(crate) pp: Preprocessor,
    pub(crate) dialect: &'static Dialect,
    pub(crate) t: Token,
    pub(crate) out: Buffer,
    pub(crate) hoisted: Buffer,
    pub(crate) sink: Output,
    pub(crate) scope: Scope,
    pub(crate) long64: bool,
    pub(crate) hold: u32,
    pub(crate) cpp: crate::cpp::state::Cpp,
    pub(crate) no_exceptions: bool,
    pub(crate) no_rtti: bool,
    anonymous: u64,
    ctx: ParseCtx,
    depth: u32,
    empty_array_at: u64,
    fn_param_count: usize,
    fn_params: [u32; 64],
    function_name: NameBuf,
    kr_param_count: usize,
    kr_param_lens: [usize; 32],
    kr_param_names: [[u8; 64]; 32],
    loc_file: u32,
    loc_line: u32,
    note: [u8; NOTE_LENGTH],
    note_length: usize,
}

impl Parser {
    pub fn advance(&mut self, system: &mut System) -> Result<(), Error> {
        let mut t = self.cpp_token(system)?;
        self.take_note(system, &t)?;
        match t.kind {
            Kind::Identifier => {
                let n = if t.length <= WORD { t.length } else { 0 };
                let (k, c11) = Keyword::find(&self.pp.text[..n], self.dialect);
                if (k == Keyword::Int128T
                    || k == Keyword::Uint128T
                    || k == Keyword::IntcapT
                    || k == Keyword::UintcapT)
                    && t.name != NO_NAME
                    && self.scope.lookup(system, t.name)?
                {
                    t.kind = Kind::TypedefName;
                } else if k != Keyword::None {
                    t.kind = Kind::Keyword;
                    t.keyword = k;
                    t.c11 = c11;
                    if c11 && !self.dialect.c11 {
                        return Err(Error::at(
                            b"X005",
                            &t,
                            &[
                                b"`",
                                &self.pp.text[..n],
                                b"` is C11; -std=",
                                self.dialect.name,
                                b" does not have it",
                            ],
                        ));
                    }
                } else if (t.name != NO_NAME && self.scope.lookup(system, t.name)?)
                    || (self.dialect.cpp
                        && self.cpp.class != crate::cpp::state::NONE
                        && (self
                            .cpp
                            .member_typedef_visible(self.cpp.class, &self.pp.text[..n])
                            != crate::cpp::state::NONE
                            || self
                                .cpp
                                .nested_class_visible(self.cpp.class, &self.pp.text[..n])
                                != crate::cpp::state::NONE
                            || {
                                let mut found_tag = false;
                                let mut cur = self.cpp.class;
                                let mut depth = 0;
                                while cur != crate::cpp::state::NONE && depth < 16 {
                                    let mut ti = 0;
                                    while ti < self.cpp.tag_count {
                                        let (tn, _, tl) = self.cpp.tags[ti];
                                        if self.cpp.tag_classes[ti] == cur
                                            && tn[..tl] == self.pp.text[..n]
                                        {
                                            found_tag = true;
                                            break;
                                        }
                                        ti += 1;
                                    }
                                    if found_tag {
                                        break;
                                    }
                                    cur = self.cpp.class_at(cur).base;
                                    depth += 1;
                                }
                                found_tag
                            }))
                {
                    t.kind = Kind::TypedefName;
                }
            }
            Kind::Other => {
                return Err(Error::at(
                    b"X006",
                    &t,
                    &[b"stray `", &self.pp.text[..t.length], b"` in program"],
                ));
            }
            Kind::StringLiteral
                if t.length > 2
                    && self.pp.text[0] == b'u'
                    && self.pp.text[1] == b'8'
                    && !self.dialect.c11 =>
            {
                return Err(Error::at(
                    b"X005",
                    &t,
                    &[
                        b"u8 string literals are C11; -std=",
                        self.dialect.name,
                        b" does not have them",
                    ],
                ));
            }
            _ => {}
        }
        self.t = t;
        Ok(())
    }

    pub fn declare(
        &mut self,
        system: &mut System,
        name: &[u8],
        index: u32,
        typedef: bool,
    ) -> Result<(), Error> {
        if typedef {
            if self.cpp.member_typedef != crate::cpp::state::NONE {
                return Ok(());
            }
            let n = self.pp.intern(system, name)?;
            return self.scope.bind(system, n, true);
        }
        if index != NO_NAME {
            return self.scope.bind(system, index, false);
        }
        Ok(())
    }

    pub fn escape(&mut self, system: &mut System, c: u32) -> Result<(), Error> {
        let hex = b"0123456789abcdef";
        let mut d = [0u8; 8];
        let mut n = 0;
        let mut v = c;
        loop {
            d[n] = hex[(v & 15) as usize];
            n += 1;
            v >>= 4;
            if v == 0 {
                break;
            }
        }
        self.write(system, b"\\x")?;
        while n > 0 {
            n -= 1;
            self.write(system, &[d[n]])?;
        }
        self.write(system, b";")
    }

    pub fn expect(&mut self, system: &mut System, p: &[u8]) -> Result<(), Error> {
        if !self.is(p) {
            let mut what = [0u8; 8];
            what[0] = b'`';
            what[1..1 + p.len()].copy_from_slice(p);
            what[1 + p.len()] = b'`';
            let e = self.expected(&what[..p.len() + 2]);
            if self.dialect.cpp
                && self.is(b":")
                && self.advance(system).is_ok()
                && self.cpp_colons()
            {
                return Err(self.cpp_not_covered(b"qualified names (`A::x`)"));
            }
            return Err(e);
        }
        self.advance(system)
    }

    pub fn expect_keyword(
        &mut self,
        system: &mut System,
        k: Keyword,
        spelling: &[u8],
    ) -> Result<(), Error> {
        if !self.is_keyword(k) {
            return Err(self.expected(spelling));
        }
        self.advance(system)
    }

    pub fn expected(&self, what: &[u8]) -> Error {
        if self.dialect.cpp && self.cpp_colons() {
            return self.cpp_not_covered(b"qualified names (`A::x`)");
        }
        if self.t.kind == Kind::End {
            return Error::at(b"X006", &self.t, &[b"expected ", what, b" at end of input"]);
        }
        let n = if self.t.length > 64 {
            64
        } else {
            self.t.length
        };
        Error::at(
            b"X006",
            &self.t,
            &[b"expected ", what, b" before `", &self.pp.text[..n], b"`"],
        )
    }

    pub fn flush(&mut self, system: &mut System) -> Result<(), Error> {
        if self.hold > 0 {
            return Ok(());
        }
        if self.cpp.forwards > 0 {
            self.cpp_forwards(system)?;
        }
        let mut head = [0u8; 8];
        let mut line = 0;
        if self.hoisted.length() > 0 {
            let n = self.out.copy(system, 0, &mut head)?;
            if n >= 5 && head[..5] == *b"(loc " {
                line = Parser::line_end(system, &mut self.out)?;
            }
        }
        Parser::drain(system, &mut self.out, 0, line, &mut self.sink)?;
        let end = self.hoisted.length();
        Parser::drain(system, &mut self.hoisted, 0, end, &mut self.sink)?;
        self.hoisted.truncate(0);
        let end = self.out.length();
        Parser::drain(system, &mut self.out, line, end, &mut self.sink)?;
        self.out.truncate(0);
        Ok(())
    }

    pub fn hoist(&mut self, system: &mut System, from: u64) -> Result<(), Error> {
        let end = self.out.length();
        let mut chunk = [0u8; 512];
        let mut at = from;
        while at < end {
            let n = self.out.copy(system, at, &mut chunk)?;
            let m = if (n as u64) > end - at {
                (end - at) as usize
            } else {
                n
            };
            self.hoisted.add(system, &chunk[..m])?;
            at += m as u64;
        }
        self.hoisted.add(system, b"\n")?;
        self.out.truncate(from);
        Ok(())
    }

    pub fn is(&self, p: &[u8]) -> bool {
        self.t.kind == Kind::Punctuator && self.text() == p
    }

    pub fn is_keyword(&self, k: Keyword) -> bool {
        self.t.kind == Kind::Keyword && self.t.keyword == k
    }

    pub fn is_name(&self) -> bool {
        self.t.kind == Kind::Identifier
            || self.t.kind == Kind::TypedefName
            || self.is_keyword(Keyword::Int128T)
            || self.is_keyword(Keyword::Uint128T)
            || self.is_keyword(Keyword::IntcapT)
            || self.is_keyword(Keyword::UintcapT)
    }

    pub fn loc(&mut self, system: &mut System) -> Result<(), Error> {
        let t = self.t;
        if t.file == self.loc_file && t.line == self.loc_line {
            return Ok(());
        }
        self.loc_file = t.file;
        self.loc_line = t.line;
        let mut name = [0u8; 1024];
        let n = if t.file > 0 {
            self.pp.spelling(system, t.file - 1, &mut name)?
        } else {
            0
        };
        let n = if n > name.len() { name.len() } else { n };
        self.write(system, b"(loc ")?;
        self.string(system, &name[..n])?;
        self.write(system, b" ")?;
        self.write_number(system, t.line as u64)?;
        self.write(system, b" ")?;
        self.write_number(system, t.column as u64)?;
        self.write(system, b")\n")
    }

    pub fn mark(&self) -> u64 {
        self.out.length()
    }

    pub fn move_to(&mut self, system: &mut System, at: u64, from: u64) -> Result<(), Error> {
        let end = self.out.length();
        self.out.rotate(system, at, from, end)
    }

    pub fn new(
        pp: Preprocessor,
        out: Buffer,
        hoisted: Buffer,
        sink: Output,
        scope: Scope,
        long64: bool,
    ) -> Parser {
        let dialect = pp.dialect;
        let mut scope = scope;
        scope.track_top = dialect.cpp;
        Parser {
            pp,
            dialect,
            t: Token::new(Kind::End),
            out,
            hoisted,
            sink,
            scope,
            long64,
            hold: 0,
            cpp: crate::cpp::state::Cpp::new(),
            no_exceptions: false,
            no_rtti: false,
            anonymous: 0,
            ctx: ParseCtx::new(),
            depth: 0,
            empty_array_at: u64::MAX,
            fn_param_count: 0,
            fn_params: [NO_NAME; 64],
            function_name: NameBuf::new(),
            kr_param_count: 0,
            kr_param_lens: [0; 32],
            kr_param_names: [[0; 64]; 32],
            loc_file: 0,
            loc_line: 0,
            note: [0; NOTE_LENGTH],
            note_length: 0,
        }
    }

    pub fn origin_note(&mut self, system: &mut System) -> Result<(), Error> {
        if self.note_length == 0 {
            return Ok(());
        }
        let note = self.note;
        let n = self.note_length;
        self.note_length = 0;
        self.write(system, &note[..n])
    }

    pub fn splice_hoisted(
        &mut self,
        system: &mut System,
        at: u64,
        h_mark: u64,
    ) -> Result<(), Error> {
        let end = self.hoisted.length();
        if end <= h_mark {
            return Ok(());
        }
        let insert_from = self.out.length();
        let mut chunk = [0u8; 512];
        let mut pos = h_mark;
        while pos < end {
            let n = self.hoisted.copy(system, pos, &mut chunk)?;
            let m = if (n as u64) > end - pos {
                (end - pos) as usize
            } else {
                n
            };
            self.out.add(system, &chunk[..m])?;
            pos += m as u64;
        }
        self.hoisted.truncate(h_mark);
        self.move_to(system, at, insert_from)
    }

    pub fn string(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Error> {
        self.write(system, b"\"")?;
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'"' || b == b'\\' {
                self.write(system, &[b'\\', b])?;
            } else if b < 0x20 || b == 0x7f {
                self.escape(system, b as u32)?;
            } else {
                self.write(system, &[b])?;
            }
            i += 1;
        }
        self.write(system, b"\"")
    }

    pub fn text(&self) -> &[u8] {
        &self.pp.text[..self.t.length]
    }

    pub fn wrap(&mut self, system: &mut System, at: u64, bytes: &[u8]) -> Result<(), Error> {
        self.out.insert(system, at, bytes)
    }

    pub fn write(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Error> {
        self.out.add(system, bytes)
    }

    pub fn write_number(&mut self, system: &mut System, v: u64) -> Result<(), Error> {
        let mut d = [0u8; 20];
        let n = decimal(v, &mut d);
        self.out.add(system, &d[..n])
    }

    pub fn write_token(&mut self, system: &mut System) -> Result<(), Error> {
        let n = self.t.length;
        self.out.add(system, &self.pp.text[..n])
    }

    fn drain(
        system: &mut System,
        from: &mut Buffer,
        start: u64,
        end: u64,
        sink: &mut Output,
    ) -> Result<(), Error> {
        let mut chunk = [0u8; 4096];
        let mut at = start;
        while at < end {
            let want = if end - at < 4096 {
                (end - at) as usize
            } else {
                4096
            };
            let n = from.copy(system, at, &mut chunk[..want])?;
            if let Err(e) = sink.write(system, &chunk[..n]) {
                return Err(Error::window(e));
            }
            at += n as u64;
        }
        Ok(())
    }

    pub(crate) fn in_params(&self) -> bool {
        self.ctx.param_depth > 0
    }

    pub(crate) fn is_imaginary(&self) -> bool {
        self.t.kind == Kind::Identifier && self.text() == b"_Imaginary"
    }

    fn line_end(system: &mut System, from: &mut Buffer) -> Result<u64, Error> {
        let end = from.length();
        let mut chunk = [0u8; 256];
        let mut at = 0;
        while at < end {
            let n = from.copy(system, at, &mut chunk)?;
            let mut i = 0;
            while i < n {
                if chunk[i] == b'\n' {
                    return Ok(at + i as u64 + 1);
                }
                i += 1;
            }
            at += n as u64;
        }
        Ok(end)
    }

    fn restore_init_ctx(&mut self, saved: InitCtx) {
        self.cpp.initialized = saved.initialized;
        self.cpp.direct = saved.direct;
        self.cpp.copying = saved.copying;
    }

    fn save_init_ctx(&self) -> InitCtx {
        InitCtx {
            copying: self.cpp.copying,
            direct: self.cpp.direct,
            initialized: self.cpp.initialized,
        }
    }

    fn take_note(&mut self, system: &mut System, t: &Token) -> Result<(), Error> {
        self.note_length = 0;
        let mut kept = [0u8; KEPT];
        let n = self.pp.includes.take_comments(&mut kept);
        let mut i = 0;
        while i + 1 < n {
            if kept[i] != b'/' || kept[i + 1] != b'*' {
                i += 1;
                continue;
            }
            let start = i + 2;
            let mut end = start;
            while end + 1 < n && !(kept[end] == b'*' && kept[end + 1] == b'/') {
                end += 1;
            }
            if end + 1 >= n {
                return Ok(());
            }
            if let Some((from, head)) = lower::read_note(&kept[start..end]) {
                self.note_length = lower::origin_meta(from, head, &mut self.note);
                let unit = self.pp.origins.unit;
                let at = lower::At {
                    node: None,
                    file: self.pp.origins.file_id(t.file),
                    start: t.offset,
                    end: t.offset + t.length as u64,
                };
                self.pp.origins.swap_stage();
                let mut written = Ok(0);
                if let Some(w) = &mut self.pp.origins.writer {
                    written = lower::fact(system, w, unit, from, head, at);
                }
                self.pp.origins.swap_stage();
                if let Err(e) = written {
                    return Err(Error::facts(e));
                }
            }
            i = end + 2;
        }
        Ok(())
    }
}
