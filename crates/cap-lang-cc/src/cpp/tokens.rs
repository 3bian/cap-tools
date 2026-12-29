// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::field::Field;

use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::lex::token::{TEXT, Token};
use crate::parse::parser::Parser;

use super::state::{BOUND, FRAMES, Frame, NONE, Range, TOKEN_WINDOW};

const HEADER: usize = 34;

pub(crate) struct Resume {
    t: Token,
    range: Range,
    frames: usize,
    floor: usize,
}

pub(crate) struct Spelling {
    text: [u8; TEXT],
    length: usize,
}

impl Parser {
    pub(crate) fn cpp_abandon(&mut self, system: &mut System, depth: usize) -> Result<(), Error> {
        if self.cpp.frame_count < depth {
            return Ok(());
        }
        if self.cpp.frame_count > depth {
            self.cpp.frame_count = depth;
        }
        self.advance(system)
    }

    pub(crate) fn cpp_back_to(&mut self, system: &mut System, r: &Resume) -> Result<(), Error> {
        self.cpp.frame_count = r.frames;
        self.cpp.floor = r.floor;
        self.cpp_push(&r.t, r.range.start, r.range.end, NONE)?;
        let recording = self.cpp.recording;
        self.cpp.recording = false;
        let read = self.advance(system);
        self.cpp.recording = recording;
        read
    }

    pub(crate) fn cpp_bound_token(&mut self, t: &mut Token, b: usize) {
        let mut spelled = [0u8; 32];
        let n = bound_spelling(b, &mut spelled);
        self.pp.text[..n].copy_from_slice(&spelled[..n]);
        t.length = n;
        t.name = self.cpp.binding_at(b).name;
        t.kind = Kind::TypedefName;
    }

    pub(crate) fn cpp_bounded(
        &mut self,
        system: &mut System,
        r: Range,
        instance: usize,
    ) -> Result<usize, Error> {
        let floor = self.cpp.floor;
        self.cpp.floor = self.cpp.frame_count + 2;
        if let Err(e) = self.cpp_replay(system, r.start, r.end, instance) {
            self.cpp.floor = floor;
            return Err(e);
        }
        Ok(floor)
    }

    pub(crate) fn cpp_bounded_end(
        &mut self,
        system: &mut System,
        floor: usize,
        read: bool,
        what: &[u8],
    ) -> Result<(), Error> {
        let mine = self.cpp.floor;
        self.cpp.floor = floor;
        if !read {
            return Ok(());
        }
        while self.cpp.frame_count > mine {
            let f = self.cpp.frames[self.cpp.frame_count - 1];
            if f.at < f.end {
                break;
            }
            self.cpp.frame_count -= 1;
        }
        if self.t.kind != Kind::End || self.cpp.frame_count != mine {
            return Err(Error::at(
                b"X006",
                &self.t,
                &[b"unexpected tokens after ", what],
            ));
        }
        self.advance(system)
    }

    pub(crate) fn cpp_keep_current(
        &mut self,
        system: &mut System,
    ) -> Result<(Range, usize), Error> {
        let t = self.t;
        let start = self.cpp.tokens()?.length();
        self.cpp_save(system, &t)?;
        let end = self.cpp.tokens()?.length();
        Ok((Range { start, end }, self.cpp.frame_count))
    }

    pub(crate) fn cpp_keep_spelling(&self) -> Spelling {
        let mut s = Spelling {
            text: [0u8; TEXT],
            length: self.t.length,
        };
        s.text[..s.length].copy_from_slice(&self.pp.text[..s.length]);
        s
    }

    pub(crate) fn cpp_load(&mut self, system: &mut System, at: u64) -> Result<(Token, u64), Error> {
        let mut h = [0u8; HEADER];
        self.cpp.tokens()?.copy(system, at, &mut h)?;
        let mut t = Token::new(code_kind(h[0]));
        t.space = h[1] & 1 != 0;
        t.first = h[1] & 2 != 0;
        t.noexpand = h[1] & 4 != 0;
        t.length = Field::get32(&h, 2) as usize;
        t.file = Field::get32(&h, 6);
        t.line = Field::get32(&h, 10);
        t.column = Field::get32(&h, 14);
        t.offset = Field::get32(&h, 18) as u64 | (Field::get32(&h, 22) as u64) << 32;
        t.expansion = Field::get32(&h, 26) as u64 | (Field::get32(&h, 30) as u64) << 32;
        if t.length > TEXT {
            return Err(Error::at(b"R010", &t, &[b"a saved token is too long"]));
        }
        let n = t.length;
        if n > 0 {
            let tokens = self.cpp.tokens()?;
            let mut done = 0;
            while done < n {
                let k = tokens.copy(
                    system,
                    at + (HEADER + done) as u64,
                    &mut self.pp.text[done..n],
                )?;
                if k == 0 {
                    break;
                }
                done += k;
            }
        }
        Ok((t, at + (HEADER + n) as u64))
    }

    pub(crate) fn cpp_load_kept(
        &mut self,
        system: &mut System,
        at: u64,
    ) -> Result<(Token, u64), Error> {
        let kept = self.cpp_keep_spelling();
        let r = self.cpp_load(system, at);
        self.cpp_restore_spelling(&kept);
        r
    }

    fn cpp_push(&mut self, at: &Token, start: u64, end: u64, instance: usize) -> Result<(), Error> {
        if self.cpp.frame_count == FRAMES {
            return Err(Error::at(
                b"R010",
                at,
                &[b"saved tokens replayed too deeply"],
            ));
        }
        self.cpp.frames[self.cpp.frame_count] = Frame {
            at: start,
            end,
            instance,
        };
        self.cpp.frame_count += 1;
        Ok(())
    }

    pub(crate) fn cpp_range(&mut self, start: u64) -> Range {
        let end = self.cpp_stop();
        Range { start, end }
    }

    pub(crate) fn cpp_record(&mut self, system: &mut System) -> Result<u64, Error> {
        self.cpp.record_depth += 1;
        if self.cpp.recording && self.cpp.saved == self.cpp.count {
            return Ok(self.cpp.last);
        }
        let start = self.cpp.tokens()?.length();
        let t = self.t;
        self.cpp_save(system, &t)?;
        self.cpp.saved = self.cpp.count;
        self.cpp.recording = true;
        Ok(start)
    }

    pub(crate) fn cpp_replay(
        &mut self,
        system: &mut System,
        start: u64,
        end: u64,
        instance: usize,
    ) -> Result<usize, Error> {
        let t = self.t;
        let here = self.cpp.tokens()?.length();
        let after = if t.kind == Kind::End {
            here
        } else {
            self.cpp_save(system, &t)?;
            self.cpp.tokens()?.length()
        };
        self.cpp_push(&t, here, after, NONE)?;
        let depth = self.cpp.frame_count;
        self.cpp_push(&t, start, end, instance)?;
        let recording = self.cpp.recording;
        self.cpp.recording = false;
        self.advance(system)?;
        self.cpp.recording = recording;
        Ok(depth)
    }

    fn cpp_replayed(&mut self, system: &mut System) -> Result<Option<Token>, Error> {
        loop {
            if self.cpp.frame_count == 0 {
                return Ok(None);
            }
            let top = self.cpp.frame_count - 1;
            let f = self.cpp.frames[top];
            if f.at >= f.end {
                if self.cpp.floor == top + 1 {
                    let mut t = self.t;
                    t.kind = Kind::End;
                    t.length = 0;
                    return Ok(Some(t));
                }
                self.cpp.frame_count -= 1;
                continue;
            }
            let (mut t, next) = self.cpp_load(system, f.at)?;
            if self.cpp.auto_count > 0 {
                self.cpp_auto_token(&mut t, f.at);
            }
            self.cpp.frames[top].at = next;
            if next >= f.end && self.cpp.floor != top + 1 {
                self.cpp.frame_count -= 1;
            }
            if t.kind == Kind::Identifier {
                t.keyword = Keyword::None;
                let (w, n) = self.pp.word(&t);
                t.name = self.pp.lookup(system, &w[..n])?;
                if self.cpp.bound(&w[..n]) != NONE {
                    t.kind = Kind::TypedefName;
                    return Ok(Some(t));
                }
                if f.instance != NONE && t.name != crate::lex::token::NO_NAME {
                    let i = self.cpp.instance_at(f.instance);
                    if i.template != NONE {
                        let tp = self.cpp.template_at(i.template);
                        let mut k = 0;
                        let mut found = NONE;
                        while k < tp.count {
                            if tp.parameters[k] == t.name {
                                found = k;
                            }
                            k += 1;
                        }
                        if found != NONE && i.bindings[found] != NONE {
                            if !self.cpp_value_token(&mut t, i.bindings[found])? {
                                self.cpp_bound_token(&mut t, i.bindings[found]);
                            }
                            return Ok(Some(t));
                        }
                    }
                }
            }
            return Ok(Some(t));
        }
    }

    pub(crate) fn cpp_restore_spelling(&mut self, s: &Spelling) {
        self.pp.text[..s.length].copy_from_slice(&s.text[..s.length]);
    }

    pub(crate) fn cpp_resume_at(
        &mut self,
        system: &mut System,
        kept: (Range, usize),
    ) -> Result<(), Error> {
        let (r, frames) = kept;
        self.cpp.frame_count = frames;
        let t = self.t;
        self.cpp_push(&t, r.start, r.end, NONE)?;
        let recording = self.cpp.recording;
        self.cpp.recording = false;
        let read = self.advance(system);
        self.cpp.recording = recording;
        read
    }

    pub(crate) fn cpp_resume_point(&mut self, system: &mut System) -> Result<Resume, Error> {
        let t = self.t;
        let start = self.cpp.tokens()?.length();
        self.cpp_save(system, &t)?;
        Ok(Resume {
            t,
            range: Range {
                start,
                end: self.cpp.tokens()?.length(),
            },
            frames: self.cpp.frame_count,
            floor: self.cpp.floor,
        })
    }

    pub(crate) fn cpp_save(&mut self, system: &mut System, t: &Token) -> Result<(), Error> {
        let n = if t.length < TEXT { t.length } else { TEXT };
        let mut text = [0u8; TEXT];
        text[..n].copy_from_slice(&self.pp.text[..n]);
        self.cpp_save_text(system, t, &text[..n])
    }

    pub(crate) fn cpp_save_punctuator(
        &mut self,
        system: &mut System,
        like: &Token,
        text: &[u8],
    ) -> Result<(), Error> {
        let mut t = *like;
        t.kind = Kind::Punctuator;
        self.cpp_save_spelled(system, &mut t, text)
    }

    pub(crate) fn cpp_save_spelled(
        &mut self,
        system: &mut System,
        t: &mut Token,
        text: &[u8],
    ) -> Result<(), Error> {
        t.length = text.len();
        t.space = true;
        self.cpp_save_text(system, t, text)
    }

    fn cpp_save_text(&mut self, system: &mut System, t: &Token, text: &[u8]) -> Result<(), Error> {
        let mut h = [0u8; HEADER];
        h[0] = kind_code(t.kind);
        h[1] = (t.space as u8) | (t.first as u8) << 1 | (t.noexpand as u8) << 2;
        Field::put32(&mut h, 2, t.length as u32);
        Field::put32(&mut h, 6, t.file);
        Field::put32(&mut h, 10, t.line);
        Field::put32(&mut h, 14, t.column);
        Field::put32(&mut h, 18, t.offset as u32);
        Field::put32(&mut h, 22, (t.offset >> 32) as u32);
        Field::put32(&mut h, 26, t.expansion as u32);
        Field::put32(&mut h, 30, (t.expansion >> 32) as u32);
        let n = text.len();
        let at = self.cpp.tokens()?.length();
        if at + (HEADER + n) as u64 > TOKEN_WINDOW {
            return Err(Error::at(
                b"R010",
                t,
                &[b"the saved tokens are more than the token window holds (TOKEN_WINDOW)"],
            ));
        }
        self.cpp.last = at;
        let tokens = self.cpp.tokens()?;
        tokens.add(system, &h)?;
        tokens.add(system, text)
    }

    pub(crate) fn cpp_save_word(
        &mut self,
        system: &mut System,
        like: &Token,
        prefix: &[u8],
        suffix: &[u8],
    ) -> Result<(), Error> {
        let mut text = [0u8; 64];
        let k = prefix.len();
        text[..k].copy_from_slice(prefix);
        text[k..k + suffix.len()].copy_from_slice(suffix);
        let mut t = *like;
        t.kind = Kind::Identifier;
        self.cpp_save_spelled(system, &mut t, &text[..k + suffix.len()])
    }

    pub(crate) fn cpp_stop(&mut self) -> u64 {
        if self.cpp.record_depth > 0 {
            self.cpp.record_depth -= 1;
        }
        self.cpp.recording = self.cpp.record_depth > 0;
        self.cpp.last
    }

    pub(crate) fn cpp_token(&mut self, system: &mut System) -> Result<Token, Error> {
        if !self.cpp.active() {
            return self.pp.next(system);
        }
        self.cpp.after_colon = self.is(b":");
        self.cpp.count += 1;
        let t = match self.cpp_replayed(system)? {
            Some(t) => t,
            None => self.pp.next(system)?,
        };
        if self.cpp.recording {
            self.cpp_save(system, &t)?;
            self.cpp.saved = self.cpp.count;
        }
        Ok(t)
    }

    pub(crate) fn cpp_value_token(&mut self, t: &mut Token, b: usize) -> Result<bool, Error> {
        let binding = self.cpp.binding_at(b);
        let lisp = binding.lisp();
        if !lisp.is_empty() && lisp[0].is_ascii_digit() {
            let mut all_digits = true;
            let mut di = 0usize;
            while di < lisp.len() {
                if !lisp[di].is_ascii_digit() {
                    all_digits = false;
                    break;
                }
                di += 1;
            }
            if all_digits && lisp.len() <= TEXT {
                self.pp.text[..lisp.len()].copy_from_slice(lisp);
                t.length = lisp.len();
                t.kind = Kind::Number;
                t.name = crate::lex::token::NO_NAME;
                return Ok(true);
            }
        }
        let head: &[u8] = b"(the ";
        if !lisp.starts_with(head) || lisp.len() < head.len() + 3 {
            return Ok(false);
        }
        let mut ty: &[u8] = b"";
        let mut value: &[u8] = lisp;
        while value.starts_with(head)
            && value.len() >= head.len() + 3
            && value[value.len() - 1] == b')'
        {
            let mut space = head.len();
            let mut depth = 0u32;
            while space < value.len() - 1 {
                let ch = value[space];
                if ch == b'(' {
                    depth += 1;
                } else if ch == b')' && depth > 0 {
                    depth -= 1;
                } else if ch == b' ' && depth == 0 {
                    break;
                }
                space += 1;
            }
            if ty.is_empty() {
                ty = &value[head.len()..space];
            }
            value = &value[space + 1..value.len() - 1];
        }
        if value.len() >= 2 && value[0] == b'"' && value[value.len() - 1] == b'"' {
            if value.len() > TEXT {
                return Err(self.cpp_long());
            }
            self.pp.text[..value.len()].copy_from_slice(value);
            t.length = value.len();
            t.kind = Kind::StringLiteral;
            t.name = crate::lex::token::NO_NAME;
            return Ok(true);
        }
        if !value.is_empty() && (value[0].is_ascii_alphabetic() || value[0] == b'_') {
            if value.len() > TEXT {
                return Err(self.cpp_long());
            }
            self.pp.text[..value.len()].copy_from_slice(value);
            t.length = value.len();
            t.kind = Kind::Identifier;
            t.name = crate::lex::token::NO_NAME;
            return Ok(true);
        }
        let mut canonical = super::support::Line::new();
        self.canonical_types(ty, &mut canonical, 0);
        let c = canonical.get();
        if c.ends_with(b"PermissionSet") || value.starts_with(b"(struct ") {
            return Ok(false);
        }
        let boolean = c == b"bool" || c == b"_Bool";
        let word: &[u8] = if !boolean {
            value
        } else if value == b"0" {
            b"false"
        } else {
            b"true"
        };
        let suffix: &[u8] = match c {
            _ if boolean => b"",
            b"unsigned" | b"unsigned-short" | b"unsigned-char" => b"u",
            b"long" => b"l",
            b"unsigned-long" => b"ul",
            b"long-long" => b"ll",
            b"unsigned-long-long" => b"ull",
            _ => b"",
        };
        let mut text = [0u8; 48];
        let k = word.len();
        if k + suffix.len() > text.len() {
            return Err(self.cpp_long());
        }
        text[..k].copy_from_slice(word);
        text[k..k + suffix.len()].copy_from_slice(suffix);
        let n = k + suffix.len();
        let kind = if boolean {
            Kind::Identifier
        } else {
            Kind::Number
        };
        self.pp.text[..n].copy_from_slice(&text[..n]);
        t.length = n;
        t.kind = kind;
        t.name = crate::lex::token::NO_NAME;
        Ok(true)
    }
}

pub fn bound_spelling(b: usize, into: &mut [u8; 32]) -> usize {
    let n = BOUND.len();
    into[..n].copy_from_slice(BOUND);
    let mut d = [0u8; 20];
    let k = cap_common::text::number::decimal(b as u64, &mut d);
    into[n..n + k].copy_from_slice(&d[..k]);
    n + k
}

fn code_kind(c: u8) -> Kind {
    match c {
        0 => Kind::Character,
        1 => Kind::End,
        2 => Kind::Identifier,
        3 => Kind::Line,
        4 => Kind::Number,
        5 => Kind::Other,
        6 => Kind::Placemarker,
        7 => Kind::Punctuator,
        _ => Kind::StringLiteral,
    }
}

fn kind_code(k: Kind) -> u8 {
    match k {
        Kind::Character => 0,
        Kind::End => 1,
        Kind::Identifier | Kind::Keyword | Kind::TypedefName => 2,
        Kind::Line => 3,
        Kind::Number => 4,
        Kind::Other => 5,
        Kind::Placemarker => 6,
        Kind::Punctuator => 7,
        Kind::StringLiteral => 8,
    }
}
