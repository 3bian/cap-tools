// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::text::number;
use cap_common::text::path::join;
use cap_common::text::words::copy;
use crate::assembler::{Assembler, PATH};
use crate::fault::Fault;
use crate::syntax::statement::OPERANDS;
use super::{
    ARGS, BLANK, CONDITIONS, Collect, Condition, Cursor, FRAMES, Gnu, ITEMS, LINE, MACROS, Macro,
    NAME, PARAMS, Source, append, eq_fold, space, split, split_arguments, trim, unquote,
};

impl Gnu {
    pub(super) fn close_block(&mut self, asm: &mut Assembler) -> Result<(), Fault> {
        let kind = self.collect;
        self.collect = Collect::None;
        let end = match &self.bodies {
            Some(b) => b.length(),
            None => 0,
        };
        let mut header = [0u8; LINE];
        let hn = self.collect_header_length;
        header[..hn].copy_from_slice(&self.collect_header[..hn]);
        match kind {
            Collect::Macro => {
                if self.macro_count == MACROS {
                    return Err(self.fault(b"R010", &[b"too many macros"]));
                }
                let h = self.keep(asm, &header[..hn])?;
                self.macros[self.macro_count] = Macro {
                    body: self.collect_start,
                    body_length: end - self.collect_start,
                    header: h,
                    header_length: hn as u64,
                    live: true,
                };
                self.macro_count += 1;
                Ok(())
            }
            Collect::Rept => {
                let v = self.evaluate(asm, &header[..hn])?;
                let count = if v.constant() && v.addend > 0 {
                    v.addend as u64
                } else {
                    0
                };
                if count == 0 {
                    return Ok(());
                }
                let f = self.push_frame(asm, self.collect_start, end)?;
                self.frames[f].repeats = count - 1;
                Ok(())
            }
            Collect::Irp | Collect::Irpc => {
                let mut c = Cursor::new(&header[..hn]);
                let pname = c.name();
                let mut pn = [0u8; NAME];
                let pl = if pname.len() > NAME {
                    NAME
                } else {
                    pname.len()
                };
                pn[..pl].copy_from_slice(&pname[..pl]);
                c.eat(b',');
                let rest = c.rest();
                let mut values = [0u8; ARGS];
                let vn = if rest.len() > ARGS { ARGS } else { rest.len() };
                values[..vn].copy_from_slice(&rest[..vn]);
                let f = self.push_frame(asm, self.collect_start, end)?;
                let fr = &mut self.frames[f];
                fr.args_length = 0;
                let mut an = 0;
                append(&mut fr.args, &mut an, &pn[..pl]);
                let base = an;
                append(&mut fr.args, &mut an, &values[..vn]);
                fr.args_length = an;
                fr.count = 1;
                fr.names[0] = (0, pl as u16, 0, 0);
                fr.item_count = 0;
                if kind == Collect::Irpc {
                    let mut k = 0;
                    while k < vn && fr.item_count < ITEMS {
                        if !space(values[k]) {
                            fr.items[fr.item_count] = ((base + k) as u16, 1);
                            fr.item_count += 1;
                        }
                        k += 1;
                    }
                } else {
                    let mut parts = [(0usize, 0usize); OPERANDS];
                    let pc = split_arguments(&values[..vn], &mut parts);
                    let mut k = 0;
                    while k < pc && fr.item_count < ITEMS {
                        fr.items[fr.item_count] =
                            ((base + parts[k].0) as u16, (parts[k].1 - parts[k].0) as u16);
                        fr.item_count += 1;
                        k += 1;
                    }
                }
                if fr.item_count == 0 {
                    self.depth -= 1;
                    return Ok(());
                }
                let (s, l) = fr.items[0];
                fr.names[0].2 = s;
                fr.names[0].3 = l;
                fr.item = 0;
                Ok(())
            }
            Collect::None => Ok(()),
        }
    }

    pub(super) fn collect_line(&mut self, asm: &mut Assembler, text: &[u8]) -> Result<(), Fault> {
        let mut c = Cursor::new(text);
        let word = c.name();
        let opens = match self.collect {
            Collect::Macro => word == b".macro",
            _ => word == b".rept" || word == b".irp" || word == b".irpc",
        };
        let closes = match self.collect {
            Collect::Macro => word == b".endm" || word == b".endmacro",
            _ => word == b".endr",
        };
        if opens {
            self.collect_depth += 1;
        }
        if closes {
            if self.collect_depth == 0 {
                return self.close_block(asm);
            }
            self.collect_depth -= 1;
        }
        self.keep(asm, text)?;
        self.keep(asm, b"\n")?;
        Ok(())
    }

    pub(super) fn find_macro(
        &mut self,
        asm: &mut Assembler,
        name: &[u8],
    ) -> Result<Option<usize>, Fault> {
        let mut m = self.macro_count;
        while m > 0 {
            m -= 1;
            if !self.macros[m].live {
                continue;
            }
            let mut h = [0u8; NAME];
            let hl = self.macros[m].header_length;
            let take = if hl > NAME as u64 { NAME } else { hl as usize };
            self.stored(asm, self.macros[m].header, &mut h[..take])?;
            let mut c = Cursor::new(&h[..take]);
            let mn = c.name();
            if mn.len() == name.len() && eq_fold(mn, name) {
                return Ok(Some(m));
            }
        }
        Ok(None)
    }

    pub(super) fn include(&mut self, asm: &mut Assembler, rest: &[u8]) -> Result<(), Fault> {
        let mut c = Cursor::new(rest);
        c.skip();
        let name = c.quoted();
        if name.is_empty() {
            return Err(self.fault(b"E002", &[b"expected .include \"FILE\""]));
        }
        let mut path = [0u8; PATH];
        let mut file = None;
        if name[0] == b'/' {
            let pn = copy(&mut path, name);
            if let Ok(f) = asm.system.open(&path[..pn], Access::Read) {
                file = Some(f);
            }
        }
        let mut start = 0;
        let mut i = 0;
        while file.is_none() && i < self.folders_length {
            if self.folders[i] == b'\n' {
                let mut folder = [0u8; PATH];
                let fl = copy(&mut folder, &self.folders[start..i]);
                if let Some(pn) = join(&folder[..fl], name, &mut path)
                    && let Ok(f) = asm.system.open(&path[..pn], Access::Read)
                {
                    file = Some(f);
                }
                start = i + 1;
            }
            i += 1;
        }
        let file = match file {
            Some(f) => f,
            None => return Err(self.fault(b"C006", &[b"cannot find .include file ", name])),
        };
        let mut chunk = [0u8; 4096];
        let mut first = None;
        let mut total = 0u64;
        loop {
            let n = match asm.system.read(file, &mut chunk) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => {
                    asm.system.close(file);
                    return Err(self.fault(b"C006", &[b"cannot read .include file ", name]));
                }
            };
            let at = self.keep(asm, &chunk[..n])?;
            if first.is_none() {
                first = Some(at);
            }
            total += n as u64;
        }
        asm.system.close(file);
        let at = self.keep(asm, b"\n")?;
        let start = match first {
            Some(s) => s,
            None => at,
        };
        self.push_frame(asm, start, start + total + 1)?;
        Ok(())
    }

    pub(super) fn open_block(
        &mut self,
        asm: &mut Assembler,
        kind: Collect,
        header: &[u8],
    ) -> Result<(), Fault> {
        let n = if header.len() > LINE {
            LINE
        } else {
            header.len()
        };
        self.collect_header[..n].copy_from_slice(&header[..n]);
        self.collect_header_length = n;
        self.collect = kind;
        self.collect_depth = 0;
        self.collect_at = self.line_at;
        self.store(asm)?;
        self.collect_start = match &self.bodies {
            Some(b) => b.length(),
            None => 0,
        };
        Ok(())
    }

    pub(super) fn parse_conditional(
        &mut self,
        asm: &mut Assembler,
        word: &[u8],
        c: &mut Cursor,
    ) -> Result<bool, Fault> {
        let is_if = word.len() >= 3 && &word[..3] == b".if";
        if is_if {
            let outer = self.on();
            if self.condition_depth == CONDITIONS {
                return Err(self.fault(b"R010", &[b".if nested too deeply"]));
            }
            let truth = if outer {
                self.test(asm, word, c.rest())?
            } else {
                false
            };
            self.conditions[self.condition_depth] = Condition {
                on: outer && truth,
                outer,
                taken: truth,
            };
            self.condition_depth += 1;
            return Ok(true);
        }
        if word == b".elseif" || word == b".else" || word == b".endif" {
            if self.condition_depth == 0 {
                return Err(self.fault(b"E002", &[word, b" without .if"]));
            }
            let top = self.condition_depth - 1;
            if word == b".endif" {
                self.condition_depth -= 1;
                return Ok(true);
            }
            let k = self.conditions[top];
            if word == b".else" {
                self.conditions[top].on = k.outer && !k.taken;
                self.conditions[top].taken = true;
                return Ok(true);
            }
            let truth = if k.outer && !k.taken {
                self.test(asm, b".if", c.rest())?
            } else {
                false
            };
            self.conditions[top].on = truth;
            if truth {
                self.conditions[top].taken = true;
            }
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn parse_macro_invocation(
        &mut self,
        asm: &mut Assembler,
        m: usize,
        rest: &[u8],
    ) -> Result<(), Fault> {
        let mut header = [0u8; LINE];
        let hl = self.macros[m].header_length as usize;
        let hl = if hl > LINE { LINE } else { hl };
        self.stored(asm, self.macros[m].header, &mut header[..hl])?;
        let mut args = [0u8; LINE];
        let an = if rest.len() > LINE { LINE } else { rest.len() };
        args[..an].copy_from_slice(&rest[..an]);
        let (body, length) = (self.macros[m].body, self.macros[m].body_length);
        self.invocations += 1;
        let invocation = self.invocations;
        let f = self.push_frame(asm, body, body + length)?;
        let fr = &mut self.frames[f];
        fr.is_macro = true;
        fr.invocation = invocation;
        let mut c = Cursor::new(&header[..hl]);
        c.name();
        c.eat(b',');
        let mut params = [(0usize, 0usize); OPERANDS];
        let rest_h = c.rest();
        let pstart = hl - rest_h.len();
        let pc = split_arguments(rest_h, &mut params);
        let mut values = [(0usize, 0usize); OPERANDS];
        let vc = split_arguments(&args[..an], &mut values);
        let mut n = 0usize;
        let mut p = 0;
        while p < pc && p < PARAMS {
            let (a, b) = (pstart + params[p].0, pstart + params[p].1);
            let spec = &header[a..b];
            let mut e = 0;
            while e < spec.len() && spec[e] != b'=' && spec[e] != b':' && !space(spec[e]) {
                e += 1;
            }
            let pname = &spec[..e];
            let mut default: &[u8] = b"";
            let mut vararg = false;
            let mut k = e;
            while k < spec.len() {
                if spec[k] == b'=' {
                    let mut d = k + 1;
                    while d < spec.len() && space(spec[d]) {
                        d += 1;
                    }
                    let mut de = d;
                    while de < spec.len() && spec[de] != b':' {
                        de += 1;
                    }
                    default = &spec[d..de];
                    k = de;
                    continue;
                }
                if spec[k] == b':' && spec.len() >= k + 7 && &spec[k + 1..k + 7] == b"vararg" {
                    vararg = true;
                }
                k += 1;
            }
            let ns = n;
            if !append(&mut fr.args, &mut n, pname) {
                break;
            }
            let vs = n;
            let value: &[u8] = if p < vc {
                if vararg {
                    &args[values[p].0..an]
                } else {
                    &args[values[p].0..values[p].1]
                }
            } else {
                default
            };
            let value = unquote(value);
            if !append(&mut fr.args, &mut n, value) {
                break;
            }
            fr.names[p] = (ns as u16, pname.len() as u16, vs as u16, value.len() as u16);
            p += 1;
        }
        fr.count = p;
        fr.args_length = n;
        Ok(())
    }

    pub(super) fn piece(
        &mut self,
        asm: &mut Assembler,
        out: &mut [u8; LINE],
    ) -> Result<Option<usize>, Fault> {
        loop {
            if self.line_used >= self.line_length {
                if !self.read_line(asm)? {
                    return Ok(None);
                }
                if self.line_length == 0 {
                    continue;
                }
            }
            let mut n = 0;
            let mut quote = false;
            let mut i = self.line_used;
            while i < self.line_length {
                let c = self.line[i];
                if self.comment {
                    if c == b'*' && i + 1 < self.line_length && self.line[i + 1] == b'/' {
                        self.comment = false;
                        i += 2;
                        if n < LINE {
                            out[n] = b' ';
                            n += 1;
                        }
                        continue;
                    }
                    i += 1;
                    continue;
                }
                if quote {
                    if c == b'\\' && i + 1 < self.line_length {
                        out[n] = c;
                        out[n + 1] = self.line[i + 1];
                        n += 2;
                        i += 2;
                        continue;
                    }
                    if c == b'"' {
                        quote = false;
                    }
                } else if c == b'"' {
                    quote = true;
                } else if c == b'#'
                    || (c == b'/' && i + 1 < self.line_length && self.line[i + 1] == b'/')
                {
                    break;
                } else if c == b'/' && i + 1 < self.line_length && self.line[i + 1] == b'*' {
                    self.comment = true;
                    i += 2;
                    continue;
                } else if c == b';' {
                    i += 1;
                    self.line_used = i;
                    return Ok(Some(n));
                }
                if n < LINE {
                    out[n] = c;
                    n += 1;
                }
                i += 1;
            }
            self.line_used = self.line_length;
            return Ok(Some(n));
        }
    }

    pub(super) fn push_frame(
        &mut self,
        asm: &mut Assembler,
        start: u64,
        end: u64,
    ) -> Result<usize, Fault> {
        if self.line_used < self.line_length {
            let mut tail = [0u8; LINE];
            let tn = self.line_length - self.line_used;
            tail[..tn].copy_from_slice(&self.line[self.line_used..self.line_length]);
            self.line_used = self.line_length;
            let trimmed = trim(&tail[..tn]);
            if !trimmed.is_empty() {
                if self.depth > 0
                    && self.frames[self.depth - 1].kind == Source::RawBody
                    && self.frames[self.depth - 1].at >= self.frames[self.depth - 1].end
                {
                    self.depth -= 1;
                }
                if self.depth == FRAMES {
                    return Err(self.fault(b"R010", &[b"macros or repeats nested too deeply"]));
                }
                let s = self.keep(asm, trimmed)?;
                let _ = self.keep(asm, b"\n")?;
                let rf = self.depth;
                self.frames[rf] = BLANK;
                self.frames[rf].kind = Source::RawBody;
                self.frames[rf].start = s;
                self.frames[rf].end = s + trimmed.len() as u64 + 1;
                self.frames[rf].at = s;
                self.frames[rf].origin = self.line_at;
                self.depth += 1;
            }
        }
        if self.depth == FRAMES {
            return Err(self.fault(b"R010", &[b"macros or repeats nested too deeply"]));
        }
        let f = self.depth;
        self.frames[f] = BLANK;
        self.frames[f].kind = Source::Body;
        self.frames[f].start = start;
        self.frames[f].end = end;
        self.frames[f].at = start;
        self.frames[f].origin = self.line_at;
        self.depth += 1;
        self.line_used = self.line_length;
        Ok(f)
    }

    fn read_line(&mut self, asm: &mut Assembler) -> Result<bool, Fault> {
        loop {
            if self.depth == 0 || self.ended {
                return Ok(false);
            }
            let top = self.depth - 1;
            let mut raw = [0u8; LINE];
            let mut n = 0;
            let mut got = false;
            match self.frames[top].kind {
                Source::File => {
                    let at = self.file_at;
                    if let Some(input) = &mut self.input {
                        loop {
                            let b = match input.next(&mut asm.system) {
                                Ok(b) => b,
                                Err(e) => {
                                    return Err(Fault::bare(
                                        e.code().as_bytes(),
                                        &[b"the input could not be read"],
                                    ));
                                }
                            };
                            match b {
                                None => break,
                                Some(c) => {
                                    got = true;
                                    self.file_at.offset += 1;
                                    if c == b'\n' {
                                        self.file_at.line += 1;
                                        self.file_at.column = 1;
                                        break;
                                    }
                                    if n < LINE {
                                        raw[n] = c;
                                        n += 1;
                                    }
                                }
                            }
                        }
                    }
                    self.line_at = at;
                }
                Source::Text => {
                    let f = &mut self.frames[top];
                    if f.at < f.end {
                        got = true;
                        while f.at < f.end {
                            let c = self.text[f.at as usize];
                            f.at += 1;
                            if c == b'\n' {
                                break;
                            }
                            if n < LINE {
                                raw[n] = c;
                                n += 1;
                            }
                        }
                    }
                    self.line_at = f.origin;
                }
                Source::Body | Source::RawBody => {
                    let (at, end) = (self.frames[top].at, self.frames[top].end);
                    if at < end {
                        got = true;
                        let mut k = at;
                        let mut chunk = [0u8; 256];
                        let mut stop = false;
                        while k < end && !stop {
                            let want = if end - k > 256 {
                                256
                            } else {
                                (end - k) as usize
                            };
                            self.stored(asm, k, &mut chunk[..want])?;
                            let mut j = 0;
                            while j < want {
                                k += 1;
                                if chunk[j] == b'\n' {
                                    stop = true;
                                    break;
                                }
                                if n < LINE {
                                    raw[n] = chunk[j];
                                    n += 1;
                                }
                                j += 1;
                            }
                        }
                        self.frames[top].at = k;
                    }
                    self.line_at = self.frames[top].origin;
                }
            }
            if !got {
                let f = &mut self.frames[top];
                if f.kind == Source::Body && f.item_count > 0 && f.item + 1 < f.item_count {
                    f.item += 1;
                    f.at = f.start;
                    let (s, l) = f.items[f.item];
                    f.names[0].2 = s;
                    f.names[0].3 = l;
                    continue;
                }
                if f.kind == Source::Body && f.repeats > 0 {
                    f.repeats -= 1;
                    f.at = f.start;
                    continue;
                }
                self.depth -= 1;
                continue;
            }
            let substituted = self.frames[top].kind == Source::Body;
            if substituted {
                self.line_length = self.substitute(top, &raw[..n]);
            } else {
                self.line[..n].copy_from_slice(&raw[..n]);
                self.line_length = n;
            }
            self.line_used = 0;
            return Ok(true);
        }
    }

    fn substitute(&mut self, top: usize, raw: &[u8]) -> usize {
        let mut n = 0;
        let mut i = 0;
        while i < raw.len() {
            let c = raw[i];
            if c == b'\\' && i + 1 < raw.len() {
                let next = raw[i + 1];
                if next == b'(' && i + 2 < raw.len() && raw[i + 2] == b')' {
                    i += 3;
                    continue;
                }
                if next == b'@' {
                    let mut d = [0u8; 24];
                    let k = number::decimal(self.frames[top].invocation as u64, &mut d);
                    append(&mut self.line, &mut n, &d[..k]);
                    i += 2;
                    continue;
                }
                let mut j = i + 1;
                while j < raw.len()
                    && (raw[j].is_ascii_alphanumeric()
                        || raw[j] == b'_'
                        || raw[j] == b'$'
                        || raw[j] == b'.')
                {
                    j += 1;
                }
                let f = &self.frames[top];
                let mut best: Option<usize> = None;
                let mut best_length = 0;
                let mut p = 0;
                while p < f.count {
                    let (ns, nl, _, _) = f.names[p];
                    let name = &f.args[ns as usize..(ns + nl) as usize];
                    let l = nl as usize;
                    if l > 0 && i + 1 + l <= j && &raw[i + 1..i + 1 + l] == name && l > best_length
                    {
                        best = Some(p);
                        best_length = l;
                    }
                    p += 1;
                }
                if let Some(p) = best {
                    let (_, _, vs, vl) = self.frames[top].names[p];
                    let mut v = [0u8; ARGS];
                    let vl = vl as usize;
                    v[..vl].copy_from_slice(&self.frames[top].args[vs as usize..vs as usize + vl]);
                    append(&mut self.line, &mut n, &v[..vl]);
                    i += 1 + best_length;
                    continue;
                }
            }
            if n < LINE {
                self.line[n] = c;
                n += 1;
            }
            i += 1;
        }
        n
    }

    fn test(&mut self, asm: &mut Assembler, word: &[u8], rest: &[u8]) -> Result<bool, Fault> {
        match word {
            b".ifdef" | b".ifndef" => {
                let id = asm.intern(rest)?;
                let s = asm.symbol(id)?;
                let defined = (s.has(crate::object::symbols::DEFINED)
                    || s.has(crate::object::symbols::ABSOLUTE))
                    && s.pass == asm.pass;
                Ok(defined == (word == b".ifdef"))
            }
            b".ifb" | b".ifnb" => Ok(rest.is_empty() == (word == b".ifb")),
            b".ifc" | b".ifnc" | b".ifeqs" | b".ifnes" => {
                let mut parts = [(0usize, 0usize); OPERANDS];
                let n = split(rest, &mut parts);
                let a: &[u8] = if n > 0 {
                    unquote(&rest[parts[0].0..parts[0].1])
                } else {
                    b""
                };
                let b: &[u8] = if n > 1 {
                    unquote(&rest[parts[1].0..parts[1].1])
                } else {
                    b""
                };
                Ok((a == b) == (word == b".ifc" || word == b".ifeqs"))
            }
            _ => {
                let v = self.evaluate(asm, rest)?;
                let x = if v.constant() { v.addend } else { 0 };
                Ok(match word {
                    b".if" | b".ifne" => x != 0,
                    b".ifeq" => x == 0,
                    b".ifgt" => x > 0,
                    b".ifge" => x >= 0,
                    b".iflt" => x < 0,
                    b".ifle" => x <= 0,
                    _ => {
                        return Err(self.fault(b"A004", &[b"unknown directive ", word]));
                    }
                })
            }
        }
    }
}
