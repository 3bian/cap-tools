// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;
use cap_common::text::words;

use crate::kind::Kind;
use crate::parse_ctx::ParseCtx;
use crate::problem::Problem;

use super::{LEFT_OUT, LISTING, Parser};

impl Parser {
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

    pub fn configured_out(&mut self) -> bool {
        let off = self.cfg_off;
        self.cfg_off = false;
        off
    }

    pub fn declared_regions(&mut self, mark: u64, ctx: ParseCtx) -> Result<(), Problem> {
        self.clear_own_generics();
        if !self.at(b"<") {
            return Ok(());
        }
        let saved = self.saved;
        let saved_length = self.saved_length;
        self.regions.clear();
        self.generics(ctx)?;
        self.saved = saved;
        self.saved_length = saved_length;
        if !self.regions.is_empty() {
            let mut text = [0u8; 256 + 12];
            text[..10].copy_from_slice(b":regions [");
            let r = self.regions.as_slice();
            let n = r.len();
            text[10..10 + n].copy_from_slice(r);
            text[10 + n] = b']';
            self.entry(mark, &text[..11 + n])?;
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

    pub fn left_out(&mut self, at: Position, what: &'static [u8]) {
        if self.first || self.left_out_count == LEFT_OUT {
            return;
        }
        self.left_out[self.left_out_count] = (at, what);
        self.left_out_count += 1;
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

    pub fn located_statements(&mut self, ctx: ParseCtx) -> Result<u32, Problem> {
        self.link()?;
        let r = if self.at(b";") {
            self.statements(ctx)
        } else {
            match self.statement_loc() {
                Ok(()) => match self.statements(ctx) {
                    Ok(n) => Ok(1 + n),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            }
        };
        self.unlink();
        r
    }

    pub fn owned(&mut self, at: u64) -> Result<(), Problem> {
        let text = self.out.since(at);
        if text.len() < 5 || &text[..5] != b"(ptr " {
            return Err(self.fail(&[b"`cap::own` names a value that is not a raw pointer"]));
        }
        self.out.remove(at, 5);
        self.out.insert(at, b"(own ")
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
                        if !self.own.append(name) || !self.own.push(b'\n') {
                            return Err(self.fail(&[b"too many names in `cap::own`"]));
                        }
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
        let bytes = self.own.as_slice();
        let mut start = 0;
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\n' {
                if &bytes[start..i] == name {
                    return true;
                }
                start = i + 1;
            }
            i += 1;
        }
        false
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
}
