// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::field::Field;

use crate::error::Error;
use crate::lex::kind::Kind;
use crate::lex::token::{NO_NAME, Token, WORD};
use crate::preprocess::condition::Condition;
use crate::preprocess::definition::{Definition, TOKEN_HEADER};
use crate::preprocess::includes::{NOT_FOUND, PATH};

use super::{ARGUMENTS, CONDITIONS, Preprocessor, is};

impl Preprocessor {
    fn control_line(
        &mut self,
        system: &mut System,
        hash: &Token,
        at: &Token,
        word: &[u8],
    ) -> Result<Option<Token>, Error> {
        match word {
            b"define" => self.define(system)?,
            b"undef" => self.undef(system)?,
            b"include" => self.include(system, at, false)?,
            b"include_next" => self.include(system, at, true)?,
            b"line" => self.line(system, None)?,
            b"error" | b"warning" => self.diagnostic(system, at, word)?,
            b"pragma" => self.pragma(system, at)?,
            b"ident" | b"sccs" => self.ident(system)?,
            _ if self.assembly => {
                if let Some(l) = self.includes.top() {
                    l.directive = false;
                }
                let n = if at.length <= WORD { at.length } else { WORD };
                self.queued_text[..n].copy_from_slice(&self.text[..n]);
                self.queued = Some(*at);
                self.text[0] = b'#';
                return Ok(Some(*hash));
            }
            _ => {
                let _ = hash;
                return Err(Error::at(
                    b"X007",
                    at,
                    &[b"invalid preprocessing directive #", word],
                ));
            }
        }
        Ok(None)
    }

    fn define(&mut self, system: &mut System) -> Result<(), Error> {
        let name = self.raw(system)?;
        if name.kind != Kind::Identifier {
            return Err(Error::at(
                b"X007",
                &name,
                &[b"macro names must be identifiers"],
            ));
        }
        if &self.text[..name.length] == b"defined" {
            return Err(Error::at(
                b"X007",
                &name,
                &[b"\"defined\" cannot be used as a macro name"],
            ));
        }
        let (spelled, length) = self.word(&name);
        let index = self.intern(system, &spelled[..length])?;
        let start = self.macros.begin(system)?;
        let mut d = Definition::new();
        d.file = name.file;
        d.line = name.line;
        d.column = name.column;
        d.offset = name.offset;
        let mut parameters = [NO_NAME; ARGUMENTS];
        let mut t = self.raw(system)?;
        if is(&self.text, &t, b"(") && !t.space {
            d.function_like = true;
            match self.parameter_list(system, &mut d, &mut parameters) {
                Ok(()) => {}
                Err(e) => {
                    self.macros.abandon(start);
                    return Err(e);
                }
            }
            t = self.raw(system)?;
        }
        match self.replacement_list(system, t, &d, &parameters) {
            Ok(()) => self.macros.define(system, index, start, d),
            Err(e) => {
                self.macros.abandon(start);
                Err(e)
            }
        }
    }

    fn diagnostic(&mut self, system: &mut System, at: &Token, word: &[u8]) -> Result<(), Error> {
        let mut message = [0u8; 200];
        let mut n = 0;
        let mut k = 0;
        loop {
            let t = self.raw(system)?;
            if t.kind == Kind::Line || t.kind == Kind::End {
                break;
            }
            if k > 0 && t.space && n < message.len() {
                message[n] = b' ';
                n += 1;
            }
            let mut i = 0;
            while i < t.length && n < message.len() {
                message[n] = self.text[i];
                n += 1;
                i += 1;
            }
            k += 1;
        }
        if word == b"error" {
            return Err(Error::at(b"X007", at, &[b"#error ", &message[..n]]));
        }
        Ok(())
    }

    pub(super) fn directive(&mut self, system: &mut System, hash: Token) -> Result<Option<Token>, Error> {
        if let Some(l) = self.includes.top() {
            l.directive = true;
        }
        let t = self.raw(system)?;
        if t.kind == Kind::Line {
            return Ok(None);
        }
        if t.kind == Kind::Number {
            self.line(system, Some(t))?;
            return Ok(None);
        }
        if t.kind != Kind::Identifier {
            if self.assembly {
                self.skip_line(system)?;
                return Ok(None);
            }
            return Err(Error::at(
                b"X007",
                &t,
                &[b"invalid preprocessing directive"],
            ));
        }
        let mut word = [0u8; 16];
        let n = if t.length <= 16 { t.length } else { 0 };
        word[..n].copy_from_slice(&self.text[..n]);
        let tok_mark = self.expander.tokens.length();
        let depth_mark = self.expander.depth;
        let res = match &word[..n] {
            b"if" | b"ifdef" | b"ifndef" => {
                self.if_group(system, &t, &word[..n])?;
                Ok(None)
            }
            b"elif" => {
                self.elif_group(system, &t)?;
                Ok(None)
            }
            b"else" => {
                self.else_group(system, &t)?;
                Ok(None)
            }
            b"endif" => {
                self.endif_line(system, &t)?;
                Ok(None)
            }
            _ => self.control_line(system, &hash, &t, &word[..n]),
        };
        if let Ok(None) = res
            && self.expander.depth == depth_mark
            && self.expander.tokens.length() > tok_mark
        {
            self.expander.tokens.truncate(tok_mark);
        }
        res
    }

    fn elif_group(&mut self, system: &mut System, at: &Token) -> Result<(), Error> {
        if self.conditions == 0
            || self.conditions <= self.includes.conditions[self.includes.depth - 1]
        {
            return Err(Error::at(b"X007", at, &[b"#elif without #if"]));
        }
        if self.otherwise[self.conditions - 1] {
            return Err(Error::at(b"X007", at, &[b"#elif after #else"]));
        }
        self.rest_of_line(system)?;
        self.skip_group(system)
    }

    fn else_group(&mut self, system: &mut System, at: &Token) -> Result<(), Error> {
        if self.conditions == 0
            || self.conditions <= self.includes.conditions[self.includes.depth - 1]
        {
            return Err(Error::at(b"X007", at, &[b"#else without #if"]));
        }
        if self.otherwise[self.conditions - 1] {
            return Err(Error::at(b"X007", at, &[b"#else after #else"]));
        }
        self.otherwise[self.conditions - 1] = true;
        self.new_line(system)?;
        self.skip_group(system)
    }

    fn endif_line(&mut self, system: &mut System, at: &Token) -> Result<(), Error> {
        if self.conditions == 0
            || self.conditions <= self.includes.conditions[self.includes.depth - 1]
        {
            return Err(Error::at(b"X007", at, &[b"#endif without #if"]));
        }
        self.conditions -= 1;
        self.new_line(system)
    }

    pub(super) fn expanded_line(
        &mut self,
        system: &mut System,
        out: &mut [u8; PATH],
    ) -> Result<(usize, Token), Error> {
        let mut n = 0;
        let mut first = Token::new(Kind::Line);
        let mut k = 0;
        loop {
            let t = self.next(system)?;
            if t.kind == Kind::Line || t.kind == Kind::End {
                return Ok((n, first));
            }
            if k == 0 {
                first = t;
            }
            if n + t.length + 1 > PATH {
                return Err(Error::at(b"R010", &t, &[b"directive line is too long"]));
            }
            if k > 0 && t.space {
                out[n] = b' ';
                n += 1;
            }
            out[n..n + t.length].copy_from_slice(&self.text[..t.length]);
            n += t.length;
            k += 1;
        }
    }

    fn ident(&mut self, system: &mut System) -> Result<(), Error> {
        self.rest_of_line(system)
    }

    fn if_group(&mut self, system: &mut System, at: &Token, word: &[u8]) -> Result<(), Error> {
        let value = if word == b"if" {
            Condition::run(self, system, at)?
        } else {
            let name = self.raw(system)?;
            if name.kind != Kind::Identifier {
                return Err(Error::at(
                    b"X007",
                    &name,
                    &[b"no macro name given in #ifdef directive"],
                ));
            }
            let mut spelled = [0u8; WORD];
            spelled[..name.length].copy_from_slice(&self.text[..name.length]);
            let d = self.defined(system, &spelled[..name.length])?;
            self.new_line(system)?;
            if word == b"ifdef" { d } else { !d }
        };
        self.push_condition(value, at)?;
        if !value {
            self.skip_group(system)?;
        }
        Ok(())
    }

    fn include(&mut self, system: &mut System, at: &Token, next: bool) -> Result<(), Error> {
        let mut line = [0u8; PATH];
        let raw_first = self.raw(system)?;
        let (n, first) = if raw_first.kind == Kind::StringLiteral
            && raw_first.length >= 2
            && raw_first.length <= PATH
            && self.text[0] == b'"'
            && self.text[raw_first.length - 1] == b'"'
        {
            let len = raw_first.length;
            line[..len].copy_from_slice(&self.text[..len]);
            self.new_line(system)?;
            (len, raw_first)
        } else if raw_first.kind == Kind::Punctuator
            && raw_first.length == 1
            && self.text[0] == b'<'
        {
            line[0] = b'<';
            let mut pos = 1usize;
            let mut k = 0usize;
            loop {
                let t = self.raw(system)?;
                if t.kind == Kind::Line || t.kind == Kind::End {
                    break;
                }
                if pos + t.length + 1 > PATH {
                    return Err(Error::at(b"R010", &t, &[b"directive line is too long"]));
                }
                if k > 0 && t.space {
                    line[pos] = b' ';
                    pos += 1;
                }
                line[pos..pos + t.length].copy_from_slice(&self.text[..t.length]);
                pos += t.length;
                k += 1;
                if t.kind == Kind::Punctuator && t.length == 1 && self.text[0] == b'>' {
                    self.new_line(system)?;
                    break;
                }
            }
            (pos, raw_first)
        } else if raw_first.kind == Kind::Line || raw_first.kind == Kind::End {
            (0, raw_first)
        } else {
            let len = if raw_first.length <= WORD {
                raw_first.length
            } else {
                WORD
            };
            self.queued_text[..len].copy_from_slice(&self.text[..len]);
            self.queued = Some(raw_first);
            self.expanded_line(system, &mut line)?
        };
        let (name_start, name_end, quoted) = if n >= 2
            && line[0] == b'"'
            && line[n - 1] == b'"'
            && first.kind == Kind::StringLiteral
        {
            (1, n - 1, true)
        } else if n >= 2 && line[0] == b'<' && line[n - 1] == b'>' {
            (1, n - 1, false)
        } else {
            return Err(Error::at(
                b"X007",
                at,
                &[b"#include expects \"FILENAME\" or <FILENAME>"],
            ));
        };
        let mut header = [0u8; PATH];
        let h = name_end - name_start;
        header[..h].copy_from_slice(&line[name_start..name_end]);
        let level = self.includes.depth - 1;
        let from = if next && self.includes.found[level] != NOT_FOUND {
            self.includes.found[level] + 1
        } else {
            0
        };
        let mut path = [0u8; PATH];
        let found = self.includes.find(
            system,
            &mut self.names,
            &header[..h],
            quoted && !next,
            from,
            &mut path,
        )?;
        let (length, folder) = match found {
            Some(f) => f,
            None => {
                return Err(Error::at(
                    b"X007",
                    at,
                    &[&header[..h], b": no such file in the include path"],
                ));
            }
        };
        let file = self.intern(system, &path[..length])? + 1;
        if self.includes.is_once(system, file - 1)? {
            return Ok(());
        }
        let ok = self.includes.enter(
            system,
            &path[..length],
            file,
            folder,
            self.conditions,
            self.pages,
        )?;
        if !ok {
            return Err(Error::at(b"X007", at, &[&header[..h], b": cannot be read"]));
        }
        self.origins.include(system, &mut self.names, file, at)?;
        Ok(())
    }

    fn line(&mut self, system: &mut System, given: Option<Token>) -> Result<(), Error> {
        let number = match given {
            Some(t) => t,
            None => self.next(system)?,
        };
        let value = if number.kind == Kind::Number {
            crate::lex::literal::Literal::integer(&self.text[..number.length])
        } else {
            None
        };
        let v = match value {
            Some(i) if i.radix == 10 && !i.unsigned && i.longs == 0 && i.value <= 2147483647 => {
                i.value
            }
            _ => {
                return Err(Error::at(
                    b"X007",
                    &number,
                    &[b"#line directive requires a simple digit sequence"],
                ));
            }
        };
        let name = self.next(system)?;
        let mut file = 0u32;
        if name.kind == Kind::StringLiteral {
            let n = name.length;
            let mut spelled = [0u8; PATH];
            if n >= 2 && n - 2 < PATH {
                spelled[..n - 2].copy_from_slice(&self.text[1..n - 1]);
                file = self.intern(system, &spelled[..n - 2])? + 1;
            }
            self.rest_of_line(system)?;
        } else if name.kind != Kind::Line && name.kind != Kind::End {
            return Err(Error::at(b"X007", &name, &[b"invalid filename in #line"]));
        }
        if let Some(l) = self.includes.top() {
            l.source.line_shift = v as i64 - l.source.line as i64;
            if file > 0 {
                l.source.file = file;
            }
        }
        if file > 0 {
            self.origins.file(system, &mut self.names, file)?;
        }
        Ok(())
    }

    fn new_line(&mut self, system: &mut System) -> Result<(), Error> {
        self.rest_of_line(system)
    }

    fn parameter_list(
        &mut self,
        system: &mut System,
        d: &mut Definition,
        parameters: &mut [u32; ARGUMENTS],
    ) -> Result<(), Error> {
        let mut t = self.raw(system)?;
        if is(&self.text, &t, b")") {
            return Ok(());
        }
        loop {
            if d.parameters + 1 >= ARGUMENTS {
                return Err(Error::at(b"R010", &t, &[b"too many macro parameters"]));
            }
            if t.kind == Kind::Identifier {
                let (spelled, length) = self.word(&t);
                let name = self.intern(system, &spelled[..length])?;
                parameters[d.parameters] = name;
                d.parameters += 1;
                t = self.raw(system)?;
                if is(&self.text, &t, b"...") {
                    d.variadic = true;
                    t = self.raw(system)?;
                }
            } else if is(&self.text, &t, b"...") {
                parameters[d.parameters] = self.intern(system, b"__VA_ARGS__")?;
                d.parameters += 1;
                d.variadic = true;
                t = self.raw(system)?;
            } else {
                return Err(Error::at(b"X007", &t, &[b"expected parameter name"]));
            }
            if is(&self.text, &t, b")") {
                return Ok(());
            }
            if d.variadic || !is(&self.text, &t, b",") {
                return Err(Error::at(
                    b"X007",
                    &t,
                    &[b"expected ',' or ')' in macro parameter list"],
                ));
            }
            t = self.raw(system)?;
        }
    }

    fn push_condition(&mut self, taken: bool, at: &Token) -> Result<(), Error> {
        if self.conditions == CONDITIONS {
            return Err(Error::at(b"R010", at, &[b"conditionals nested too deeply"]));
        }
        self.taken[self.conditions] = taken;
        self.otherwise[self.conditions] = false;
        self.opened[self.conditions] = *at;
        self.conditions += 1;
        Ok(())
    }

    fn replacement_list(
        &mut self,
        system: &mut System,
        first: Token,
        d: &Definition,
        parameters: &[u32; ARGUMENTS],
    ) -> Result<(), Error> {
        let mut t = first;
        let mut k = 0;
        let mut after_hash = false;
        let mut last_paste = false;
        while t.kind != Kind::Line && t.kind != Kind::End {
            let mut param = 0u8;
            if t.kind == Kind::Identifier && d.function_like {
                let (spelled, length) = self.word(&t);
                let n = self.lookup(system, &spelled[..length])?;
                let mut i = 0;
                while i < d.parameters {
                    if parameters[i] == n {
                        param = (i + 1) as u8;
                    }
                    i += 1;
                }
            }
            if after_hash && param == 0 {
                return Err(Error::at(
                    b"X007",
                    &t,
                    &[b"'#' is not followed by a macro parameter"],
                ));
            }
            let paste = is(&self.text, &t, b"##");
            if paste && k == 0 {
                return Err(Error::at(
                    b"X007",
                    &t,
                    &[b"'##' cannot appear at either end of a macro expansion"],
                ));
            }
            let mut h = [0u8; TOKEN_HEADER];
            h[0] = match t.kind {
                Kind::Character => 0,
                Kind::Identifier => 2,
                Kind::Number => 5,
                Kind::Punctuator => 8,
                Kind::StringLiteral => 9,
                _ => 6,
            };
            h[1] = (t.space && k > 0) as u8;
            h[2] = param;
            Field::put32(&mut h, 3, t.length as u32);
            self.macros.bodies.add(system, &h)?;
            self.macros.bodies.add(system, &self.text[..t.length])?;
            after_hash = d.function_like && is(&self.text, &t, b"#");
            last_paste = paste;
            k += 1;
            t = self.raw(system)?;
        }
        if last_paste {
            return Err(Error::at(
                b"X007",
                &t,
                &[b"'##' cannot appear at either end of a macro expansion"],
            ));
        }
        if after_hash {
            return Err(Error::at(
                b"X007",
                &t,
                &[b"'#' is not followed by a macro parameter"],
            ));
        }
        Ok(())
    }

    pub(super) fn rest_of_line(&mut self, system: &mut System) -> Result<(), Error> {
        loop {
            let t = self.raw(system)?;
            if t.kind == Kind::Line || t.kind == Kind::End {
                return Ok(());
            }
        }
    }

    fn skip_group(&mut self, system: &mut System) -> Result<(), Error> {
        let mut depth = 0;
        if let Some(l) = self.includes.top() {
            l.skipping = true;
        }
        let result = self.skip_lines(system, &mut depth);
        if let Some(l) = self.includes.top() {
            l.skipping = false;
        }
        result
    }

    fn skip_line(&mut self, system: &mut System) -> Result<(), Error> {
        loop {
            let t = self.raw(system)?;
            if t.kind == Kind::Line || t.kind == Kind::End {
                return Ok(());
            }
        }
    }

    fn skip_lines(&mut self, system: &mut System, depth: &mut usize) -> Result<(), Error> {
        loop {
            let t = self.raw(system)?;
            if t.kind == Kind::End {
                let open = self.opened[self.conditions - 1];
                return Err(Error::at(
                    b"X007",
                    &open,
                    &[b"unterminated conditional directive"],
                ));
            }
            if !(t.first && is(&self.text, &t, b"#")) {
                continue;
            }
            if let Some(l) = self.includes.top() {
                l.directive = true;
            }
            let d = self.raw(system)?;
            if d.kind == Kind::Line {
                continue;
            }
            let mut word = [0u8; 16];
            let n = if d.kind == Kind::Identifier && d.length <= 16 {
                d.length
            } else {
                0
            };
            word[..n].copy_from_slice(&self.text[..n]);
            match &word[..n] {
                b"if" | b"ifdef" | b"ifndef" => *depth += 1,
                b"endif" if *depth > 0 => *depth -= 1,
                b"endif" => {
                    self.conditions -= 1;
                    return self.new_line(system);
                }
                b"else" if *depth == 0 => {
                    let c = self.conditions - 1;
                    if self.otherwise[c] {
                        return Err(Error::at(b"X007", &d, &[b"#else after #else"]));
                    }
                    self.otherwise[c] = true;
                    if !self.taken[c] {
                        self.taken[c] = true;
                        return self.new_line(system);
                    }
                }
                b"elif" if *depth == 0 => {
                    let c = self.conditions - 1;
                    if self.otherwise[c] {
                        return Err(Error::at(b"X007", &d, &[b"#elif after #else"]));
                    }
                    if !self.taken[c] {
                        if let Some(l) = self.includes.top() {
                            l.skipping = false;
                        }
                        let value = Condition::run(self, system, &d)?;
                        if value {
                            self.taken[c] = true;
                            return Ok(());
                        }
                        if let Some(l) = self.includes.top() {
                            l.skipping = true;
                        }
                        continue;
                    }
                }
                _ => {}
            }
            self.rest_of_line(system)?;
        }
    }

    fn undef(&mut self, system: &mut System) -> Result<(), Error> {
        let name = self.raw(system)?;
        if name.kind != Kind::Identifier {
            return Err(Error::at(
                b"X007",
                &name,
                &[b"macro names must be identifiers"],
            ));
        }
        let (spelled, length) = self.word(&name);
        let n = self.lookup(system, &spelled[..length])?;
        if n != NO_NAME {
            self.macros.undefine(system, n)?;
        }
        self.new_line(system)
    }
}
