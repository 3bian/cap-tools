// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::export::adapt::{self, Strategy};
use cap_common::export::lower;
use cap_common::export::names;
use cap_common::export::nodes;
use cap_common::export::output::string_byte;
use cap_common::export::place;
use cap_common::export::spelling::{keyword, spelled, spelling};
use cap_common::export::walker::{self, ExportWalker};
use cap_common::language::Language;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::shape;
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;
use crate::scope::item::Item;
use crate::typing::{NAME, Typing, last_dot, nodes_error};
use crate::tys::put;

use super::{Pattern, is_temporary};

impl Typing {
    fn arguments_rust(&mut self, first: u32) -> Result<(), Problem> {
        self.write(b"(")?;
        let mut at = first;
        let mut k = 0;
        while at != NO_NODE {
            if k > 0 {
                self.write(b", ")?;
            }
            self.expression_rust(at)?;
            at = self.next(at)?;
            k += 1;
        }
        self.write(b")")
    }

    fn async_or_gen_block_rust(&mut self, index: u32, kw: &[u8]) -> Result<(), Problem> {
        let mut at = self.child(index, 1)?;
        let mut is_move = false;
        if at != NO_NODE && self.is_map(at)? {
            if self.map_value(at, b":move")? != NO_NODE {
                is_move = true;
            }
            at = self.next(at)?;
        }
        self.write(kw)?;
        if is_move {
            self.write(b"move ")?;
        }
        self.write(b"{")?;
        self.depth += 1;
        self.statements(at, kw == b"async ")?;
        self.depth -= 1;
        self.item_line()?;
        self.write(b"}")
    }

    fn binary(&mut self, a: u32, op: &[u8], b: u32) -> Result<(), Problem> {
        self.write(b"(")?;
        self.expression_rust(a)?;
        self.write(op)?;
        self.expression_rust(b)?;
        self.write(b")")
    }

    fn byte_string(&mut self, index: u32) -> Result<(), Problem> {
        let n = self.node(index)?;
        self.write(b"b\"")?;
        let mut i = 0;
        while i < n.text_length {
            let b = match self.nodes.value(&mut self.system, &n, i) {
                Ok(b) => b,
                Err(e) => return Err(nodes_error(e)),
            };
            self.rust_escaped(b)?;
            i += 1;
        }
        self.write(b"\"")
    }

    fn call_rust(&mut self, index: u32, head: &[u8]) -> Result<(), Problem> {
        let f = self.child(index, 0)?;
        let first = self.next(f)?;
        if let Some((Language::Rust, path)) = names::foreign(head) {
            let m = match last_dot(path) {
                Some(d) => &path[d + 1..],
                None => path,
            };
            let mut mm = [0u8; NAME];
            mm[..m.len()].copy_from_slice(m);
            let rest = self.next(first)?;
            let mut first = first;
            let mut bh = [0u8; NAME];
            let bl = self.head(first, &mut bh)?;
            if &bh[..bl] == b"borrow" || &bh[..bl] == b"borrow-mut" {
                first = self.child(first, 1)?;
            }
            if m == b"copy_within" {
                return self.copy_within_rust(first, rest);
            }
            return self.method_rust(first, &mm[..m.len()], rest);
        }
        if head.len() > 1 && head[0] == b'.' {
            let mut mm = [0u8; NAME];
            mm[..head.len() - 1].copy_from_slice(&head[1..]);
            let rest = self.next(first)?;
            return self.method_rust(first, &mm[..head.len() - 1], rest);
        }
        if first != NO_NODE && (head.starts_with(b"dyn.") || head.starts_with(b"instance.")) {
            let off = if head.starts_with(b"dyn.") { 4 } else { 9 };
            let m = &head[off..];
            if !m.is_empty() && m.len() <= NAME {
                let mut mm = [0u8; NAME];
                mm[..m.len()].copy_from_slice(m);
                let rest = self.next(first)?;
                return self.method_rust(first, &mm[..m.len()], rest);
            }
        }
        if first != NO_NODE
            && let Some(d) = last_dot(head)
            && d + 1 < head.len()
            && head[d + 1].is_ascii_lowercase()
        {
            let owner = &head[..d];
            let m = &head[d + 1..];
            let tk = self.key(b"t/", owner);
            let t = self.scope.item(&mut self.system, &tk.0[..tk.1])?;
            let fk = self.key(b"f/", head);
            let fitem = self.scope.item(&mut self.system, &fk.0[..fk.1])?;
            if t.item != Item::None && fitem.item != Item::Function && m.len() <= NAME {
                let mut mm = [0u8; NAME];
                mm[..m.len()].copy_from_slice(m);
                let rest = self.next(first)?;
                return self.method_rust(first, &mm[..m.len()], rest);
            }
        }
        if !head.is_empty() && self.split_call(head, first)? {
            return Ok(());
        }
        let mut spelled = [0u8; NAME];
        let mut w = TextBuf::new(&mut spelled);
        if crate::instance::demangle(head, true, &mut w) {
            let l = w.len();
            let mut i = 0;
            while i < l {
                if i + 3 <= l && &spelled[i..i + 3] == b"::<" {
                    i += 3;
                    let mut depth = 1usize;
                    while i < l && depth > 0 {
                        if spelled[i] == b'<' {
                            depth += 1;
                        } else if spelled[i] == b'>' {
                            depth -= 1;
                        }
                        i += 1;
                    }
                } else {
                    self.write(&spelled[i..i + 1])?;
                    i += 1;
                }
            }
            return self.arguments_rust(first);
        }
        let mut fh = [0u8; NAME];
        let fl = if head.is_empty() {
            self.head(f, &mut fh)?
        } else {
            0
        };
        if &fh[..fl] == b"instance" {
            let g = self.child(f, 1)?;
            self.expression_rust(g)?;
            self.write(b"::<")?;
            let mut a = self.next(g)?;
            let mut k = 0;
            while a != NO_NODE {
                if k > 0 {
                    self.write(b", ")?;
                }
                self.rust_type(a)?;
                a = self.next(a)?;
                k += 1;
            }
            self.write(b">")?;
        } else if head.is_empty() {
            self.write(b"(")?;
            self.expression_rust(f)?;
            self.write(b")")?;
        } else {
            self.item_path(head)?;
        }
        self.arguments_rust(first)
    }

    fn character(&mut self, index: u32) -> Result<(), Problem> {
        let mut t = [0u8; NAME];
        let l = self.word(index, &mut t)?;
        let s = if l >= 2 && t[0] == b'#' && t[1] == b'\\' {
            &t[2..l]
        } else if l >= 1 && t[0] == b'\\' {
            &t[1..l]
        } else {
            &t[..l]
        };
        self.write(b"'")?;
        match s {
            b"space" => self.write(b" ")?,
            b"newline" => self.write(b"\\n")?,
            b"tab" => self.write(b"\\t")?,
            b"return" => self.write(b"\\r")?,
            b"formfeed" => self.write(b"\\u{c}")?,
            b"backspace" => self.write(b"\\u{8}")?,
            b"null" => self.write(b"\\0")?,
            b"'" => self.write(b"\\'")?,
            b"\\" => self.write(b"\\\\")?,
            _ if s.len() > 1 && (s[0] == b'x' || s[0] == b'u') => {
                self.write(b"\\u{")?;
                self.write(&s[1..])?;
                self.write(b"}")?;
            }
            _ => self.write(s)?,
        }
        self.write(b"'")
    }

    fn copy_within_rust(&mut self, receiver: u32, low: u32) -> Result<(), Problem> {
        let high = self.next(low)?;
        let dest = self.next(high)?;
        let mut h = [0u8; NAME];
        let hl = self.head(receiver, &mut h)?;
        if &h[..hl] == b"subslice" && self.node(receiver)?.children == 3 {
            let a = self.child(receiver, 1)?;
            self.write(b"(")?;
            self.expression_rust(a)?;
            self.write(b")")?;
        } else {
            self.write(b"(")?;
            self.expression_rust(receiver)?;
            self.write(b")")?;
        }
        self.write(b".copy_within(")?;
        self.expression_rust(low)?;
        let mut eh = [0u8; NAME];
        let el = self.head(high, &mut eh)?;
        let one = self.child(high, 2)?;
        let mut t = [0u8; NAME];
        let tl = self.word(one, &mut t)?;
        if &eh[..el] == b"add.trap" && &t[..tl] == b"1" {
            self.write(b"..=")?;
            let b = self.child(high, 1)?;
            self.expression_rust(b)?;
        } else {
            self.write(b"..")?;
            self.expression_rust(high)?;
        }
        self.write(b", ")?;
        self.expression_rust(dest)?;
        self.write(b")")
    }

    fn element_lease(&mut self, arg: u32) -> Result<Option<(u32, u32)>, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(arg, &mut h)?;
        if &h[..hl] != b"borrow-mut" {
            return Ok(None);
        }
        let place = self.child(arg, 1)?;
        let hl = self.head(place, &mut h)?;
        if &h[..hl] != b"index" {
            return Ok(None);
        }
        let x = self.child(place, 1)?;
        if self.node(x)?.kind != Kind::Symbol {
            return Ok(None);
        }
        Ok(Some((x, self.next(x)?)))
    }

    fn emit_rust_transition(&mut self, state_idx: u32) -> Result<(), Problem> {
        let mut ibuf = [0u8; 64];
        let ilen = Self::rust_indent_bytes(self.depth, &mut ibuf);
        self.write(b"\n")?;
        if !self.out.silent {
            self.out.flush(&mut self.system, true)?;
            if adapt::emit_rust_go_transition(
                &mut self.system,
                &mut self.out.output,
                &ibuf[..ilen],
                state_idx,
            )
            .is_err()
            {
                return Err(Problem::Unwritten);
            }
        }
        Ok(())
    }

    pub(super) fn ends_unreachable(&mut self, index: u32) -> Result<bool, Problem> {
        let mut at = index;
        loop {
            let mut h = [0u8; NAME];
            let hl = self.head(at, &mut h)?;
            if &h[..hl] == b"unreachable" {
                return Ok(true);
            }
            if &h[..hl] != b"if" {
                return Ok(false);
            }
            at = self.child(at, 3)?;
            if at == NO_NODE {
                return Ok(false);
            }
        }
    }

    pub fn expression_rust(&mut self, index: u32) -> Result<(), Problem> {
        let n = self.node(index)?;
        match n.kind {
            Kind::Boolean => self.write(if n.value != 0 { b"true" } else { b"false" }),
            Kind::Integer | Kind::Decimal => self.number_rust(index),
            Kind::Character => self.character(index),
            Kind::Text => self.copy(index),
            Kind::Bytes => self.byte_string(index),
            Kind::Symbol => {
                let mut t = [0u8; NAME];
                let l = self.word(index, &mut t)?;
                if &t[..l] == b"unit" {
                    return self.write(b"()");
                }
                self.item_path(&t[..l])
            }
            Kind::List => self.list_rust(index),
        }
    }

    fn for_iter_rust(&mut self, index: u32) -> Result<(), Problem> {
        let pat = self.child(index, 1)?;
        let iter_expr = self.next(pat)?;
        let body = self.next(iter_expr)?;
        self.write(b"for ")?;
        self.pat_expr_rust(pat)?;
        self.write(b" in ")?;
        self.expression_rust(iter_expr)?;
        self.write(b" {")?;
        self.depth += 1;
        self.statements(body, false)?;
        self.depth -= 1;
        self.item_line()?;
        self.write(b"}")
    }

    fn go_rust(&mut self, index: u32) -> Result<(), Problem> {
        let label = self.child(index, 1)?;
        let mut lname = [0u8; NAME];
        let ll = self.word(label, &mut lname)?;
        let key = self.key(b"L/", &lname[..ll]);
        let idx = match self
            .scope
            .lookup(&mut self.system, &mut self.tys, &key.0[..key.1])?
        {
            Some(v) => v,
            None => 0,
        };
        self.write(b"{")?;
        self.depth += 1;
        self.emit_rust_transition(idx)?;
        self.depth -= 1;
        let mut ibuf = [0u8; 64];
        let ilen = Self::rust_indent_bytes(self.depth, &mut ibuf);
        self.write(&ibuf[..ilen])?;
        self.write(b"}")
    }

    pub(super) fn headed(&mut self, index: u32, word: &[u8]) -> Result<bool, Problem> {
        let mut h = [0u8; NAME];
        let l = self.head(index, &mut h)?;
        Ok(&h[..l] == word)
    }

    fn if_rust(&mut self, index: u32) -> Result<(), Problem> {
        let c = self.child(index, 1)?;
        let then = self.next(c)?;
        let otherwise = self.next(then)?;
        if self.is_and_or(index)? {
            if self.truth(otherwise, false)? {
                return self.binary(c, b" && ", then);
            }
            return self.binary(c, b" || ", otherwise);
        }
        let mut p = Pattern::new();
        if self.tests(c, &mut p)?
            && (p.has_pattern_test() || self.peels(then, &p)? || self.ends_unreachable(index)?)
        {
            return self.chain_rust(index, NO_NODE);
        }
        self.keyword_rust(b"if", b" ")?;
        self.expression_rust(c)?;
        self.write(b" ")?;
        self.block_one(then)?;
        if otherwise != NO_NODE {
            self.other_keyword_rust(b"if", b"else", b" ", b" ")?;
            self.else_rust(otherwise)?;
        }
        Ok(())
    }

    fn index_parts(&mut self, mut i: u32) -> Result<Option<(u32, u64)>, Problem> {
        let mut h = [0u8; NAME];
        let mut hl = self.head(i, &mut h)?;
        while &h[..hl] == b"the" {
            let t = self.child(i, 1)?;
            i = self.next(t)?;
            hl = self.head(i, &mut h)?;
        }
        let n = self.node(i)?;
        if n.kind == Kind::Symbol {
            return Ok(Some((i, 0)));
        }
        if n.kind == Kind::Integer {
            if let Some(k) = self.literal(i)? {
                return Ok(Some((NO_NODE, k)));
            }
            return Ok(None);
        }
        if &h[..hl] != b"add.trap" {
            return Ok(None);
        }
        let a = self.child(i, 1)?;
        let b = self.next(a)?;
        let (name, k) = if self.node(a)?.kind == Kind::Symbol {
            (a, b)
        } else {
            (b, a)
        };
        if self.node(name)?.kind != Kind::Symbol || self.node(k)?.kind != Kind::Integer {
            return Ok(None);
        }
        if let Some(v) = self.literal(k)? {
            return Ok(Some((name, v)));
        }
        Ok(None)
    }

    fn is_zero(&mut self, index: u32) -> Result<bool, Problem> {
        let mut t = [0u8; NAME];
        let l = self.word(index, &mut t)?;
        Ok(&t[..l] == b"0")
    }

    pub(super) fn keyword_rust(
        &mut self,
        head: &'static [u8],
        after: &[u8],
    ) -> Result<(), Problem> {
        self.write(spelled(head, Language::Rust))?;
        self.write(after)
    }

    fn lambda_rust(&mut self, index: u32) -> Result<(), Problem> {
        let mut cur = self.child(index, 1)?;
        let mut is_move = false;
        let mut is_async = false;
        if cur != NO_NODE && self.is_map(cur)? {
            if self.map_value(cur, b":move")? != NO_NODE {
                is_move = true;
            }
            if self.map_value(cur, b":async")? != NO_NODE {
                is_async = true;
            }
            cur = self.next(cur)?;
        }
        let mut params = cur;
        let second = if cur != NO_NODE {
            self.next(cur)?
        } else {
            NO_NODE
        };
        if second != NO_NODE
            && self.node(cur)?.kind == Kind::List
            && self.node(cur)?.bracket == Bracket::Square
            && self.node(second)?.kind == Kind::List
            && self.node(second)?.bracket == Bracket::Square
        {
            let mut cap = self.node(cur)?.first;
            while cap != NO_NODE {
                if self.is(cap, b":move")?
                    || (self.is_map(cap)? && self.map_value(cap, b":move")? != NO_NODE)
                {
                    is_move = true;
                }
                cap = self.next(cap)?;
            }
            params = second;
        }
        let ret = if params != NO_NODE {
            self.next(params)?
        } else {
            NO_NODE
        };
        let body = if ret != NO_NODE {
            self.next(ret)?
        } else {
            NO_NODE
        };
        if is_async {
            self.write(b"async ")?;
        }
        if is_move {
            self.write(b"move ")?;
        }
        self.write(b"|")?;
        if params != NO_NODE {
            let mut p = self.node(params)?.first;
            let mut first = true;
            while p != NO_NODE {
                let pt = self.next(p)?;
                if !first {
                    self.write(b", ")?;
                }
                first = false;
                self.pat_expr_rust(p)?;
                if pt != NO_NODE && !self.is(pt, b"_")? {
                    self.write(b": ")?;
                    self.rust_type(pt)?;
                }
                p = if pt != NO_NODE {
                    let mut after = self.next(pt)?;
                    if after != NO_NODE && self.is_map(after)? {
                        after = self.next(after)?;
                    }
                    after
                } else {
                    NO_NODE
                };
            }
        }
        self.write(b"|")?;
        let has_ret = ret != NO_NODE && !self.is(ret, b"_")?;
        if has_ret {
            self.write(b" -> ")?;
            self.rust_type(ret)?;
        }
        self.write(b" ")?;
        if body != NO_NODE {
            if has_ret && !self.headed(body, b"begin")? {
                self.write(b"{ ")?;
                self.expression_rust(body)?;
                self.write(b" }")
            } else {
                self.expression_rust(body)
            }
        } else {
            self.write(b"{}")
        }
    }

    pub(super) fn let_pat_rust(&mut self, index: u32) -> Result<(), Problem> {
        let pat = self.child(index, 1)?;
        let val = self.next(pat)?;
        let else_blk = self.next(val)?;
        self.write(b"let ")?;
        self.pat_expr_rust(pat)?;
        if self.headed(val, b"the")? {
            let ty = self.child(val, 1)?;
            let inner = self.next(ty)?;
            if !self.is(ty, b"_")? {
                self.write(b": ")?;
                self.rust_type(ty)?;
            }
            self.write(b" = ")?;
            self.expression_rust(inner)?;
        } else {
            self.write(b" = ")?;
            self.expression_rust(val)?;
        }
        if else_blk != NO_NODE {
            self.write(b" else ")?;
            self.block_one(else_blk)?;
        }
        Ok(())
    }

    fn list_rust(&mut self, index: u32) -> Result<(), Problem> {
        let n = self.node(index)?;
        if n.bracket != Bracket::Round {
            self.outside(&[b"a vector or map is not an expression of base Rust"]);
            return Ok(());
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        let head = &h[..hl];
        let a = self.child(index, 1)?;
        let b = self.next(a)?;
        if head != b"eq"
            && let Some(op) = spelling(head, Language::Rust)
            && op.starts_with(b" ")
        {
            return self.binary(a, op, b);
        }
        match head {
            b"shl.mask" => self.wrapping_shift_rust(a, b"wrapping_shl", b),
            b"shr.mask" | b"sar.mask" => self.wrapping_shift_rust(a, b"wrapping_shr", b),
            b"eq" => {
                let mut th = [0u8; NAME];
                let tl = self.head(a, &mut th)?;
                if &th[..tl] == b"tag" && (self.is(b, b":ok")? || self.is(b, b":err")?) {
                    let s = self.child(a, 1)?;
                    let ok = self.is(b, b":ok")?;
                    return self.method_rust(s, if ok { b"is_ok" } else { b"is_err" }, NO_NODE);
                }
                if &th[..tl] == b"tag" {
                    self.outside(&[b"a variant's case tested outside a `match` is not expressible in base Rust"]);
                    return Ok(());
                }
                let mut ch = [0u8; NAME];
                let cl = self.head(a, &mut ch)?;
                if &ch[..cl] == b"count" && self.is_zero(b)? {
                    let s = self.child(a, 1)?;
                    return self.method_rust(s, b"is_empty", NO_NODE);
                }
                self.binary(a, spelling(head, Language::Rust).unwrap_or(b" == "), b)
            }
            b"add.wrap" | b"sub.wrap" | b"mul.wrap" | b"add.sat" | b"sub.sat" | b"mul.sat" => {
                let mut m = [0u8; 24];
                let mut w = TextBuf::new(&mut m);
                put(&mut w, if head.ends_with(b"wrap") {
                    b"wrapping_"
                } else {
                    b"saturating_"
                });
                put(&mut w, &head[..3]);
                let ml = w.len();
                self.method_rust(a, &m[..ml], b)
            }
            b"not" => {
                let mut sh = [0u8; NAME];
                let sl = self.head(a, &mut sh)?;
                if &sh[..sl] == b"some?" {
                    let s = self.child(a, 1)?;
                    return self.method_rust(s, b"is_none", NO_NODE);
                }
                self.write(b"(")?;
                self.keyword_rust(b"not", b"")?;
                self.expression_rust(a)?;
                self.write(b")")
            }
            b"const-param-ref" => self.copy(a),
            b"let?" => {
                self.write(b"let ")?;
                self.pat_expr_rust(a)?;
                self.write(b" = ")?;
                self.expression_rust(b)
            }
            b"some?" => self.method_rust(a, b"is_some", NO_NODE),
            b"count" => self.method_rust(a, b"len", NO_NODE),
            b"sizeof" | b"alignof" => {
                self.write(if head == b"sizeof" {
                    b"core::mem::size_of::<"
                } else {
                    b"core::mem::align_of::<"
                })?;
                self.rust_type(a)?;
                self.write(b">()")
            }
            b"offsetof" => {
                self.write(b"core::mem::offset_of!(")?;
                self.rust_type(a)?;
                self.write(b", ")?;
                self.copy(b)?;
                self.write(b")")
            }
            b"asm" => self.asm_rust(index),
            b"forget" => {
                self.write(b"core::mem::forget(")?;
                self.expression_rust(a)?;
                self.write(b")")
            }
            b"cast.bits" => {
                if self.is(a, b"f32")? || self.is(a, b"f64")? {
                    self.rust_type(a)?;
                    self.write(b"::from_bits(")?;
                    self.expression_rust(b)?;
                    return self.write(b")");
                }
                if self.is(a, b"u32")? || self.is(a, b"u64")? {
                    return self.method_rust(b, b"to_bits", NO_NODE);
                }
                self.outside(&[
                    b"a bit cast other than a float's to or from its bits is not expressible in base Rust",
                ]);
                Ok(())
            }
            b"cast" => {
                self.write(b"(")?;
                self.expression_rust(b)?;
                self.other_keyword_rust(b"cast", b"as", b"", b"")?;
                self.rust_type(a)?;
                self.write(b")")
            }
            b"the" => self.value_of_type(a, b),
            b"borrow" => {
                let mut sh = [0u8; NAME];
                let sl = self.head(a, &mut sh)?;
                if self.node(a)?.kind == Kind::Bytes || &sh[..sl] == b"byte-array" {
                    return self.expression_rust(a);
                }
                if &sh[..sl] == b"subslice" {
                    let lit = self.child(a, 1)?;
                    let from = self.next(lit)?;
                    let included = {
                        let mut ih = [0u8; NAME];
                        let il = self.head(lit, &mut ih)?;
                        &ih[..il] == b"include-bytes"
                    };
                    if (self.node(lit)?.kind == Kind::Bytes || included)
                        && from != NO_NODE
                        && self.next(from)? == NO_NODE
                        && {
                            let mut z = [0u8; NAME];
                            let zl = self.word(from, &mut z)?;
                            &z[..zl] == b"0"
                        }
                    {
                        return self.expression_rust(lit);
                    }
                    self.write(b"(")?;
                    self.keyword_rust(b"borrow", b"")?;
                    self.slice_place(a)?;
                    return self.write(b")");
                }
                if self.node(a)?.kind == Kind::Symbol {
                    let mut t = [0u8; NAME];
                    let l = self.word(a, &mut t)?;
                    let key = self.key(b"f/", &t[..l]);
                    let e = self.scope.item(&mut self.system, &key.0[..key.1])?;
                    if e.item == Item::Function && e.extra == 1 {
                        return self.write(&t[..l]);
                    }
                }
                self.write(b"(")?;
                self.keyword_rust(b"borrow", b"")?;
                self.expression_rust(a)?;
                self.write(b")")
            }
            b"borrow-mut" => {
                self.write(b"(")?;
                self.keyword_rust(b"borrow-mut", b"")?;
                let mut sh = [0u8; NAME];
                let sl = self.head(a, &mut sh)?;
                if &sh[..sl] == b"subslice" {
                    self.slice_place(a)?;
                } else {
                    self.expression_rust(a)?;
                }
                self.write(b")")
            }
            b"addr-of" => {
                self.write(b"(")?;
                self.keyword_rust(b"addr-of", b"")?;
                self.expression_rust(a)?;
                self.write(b")")
            }
            b"deref" => {
                if self.atomic_rust(index)? {
                    return Ok(());
                }
                let p = if self.headed(a, b"deref")? {
                    let view = self.child(a, 1)?;
                    self.volatile_pointer(view)?
                } else {
                    NO_NODE
                };
                if p != NO_NODE {
                    self.write(b"core::ptr::read_volatile(")?;
                    self.expression_rust(p)?;
                    return self.write(b")");
                }
                self.write(b"(")?;
                self.keyword_rust(b"deref", b"")?;
                self.expression_rust(a)?;
                self.write(b")")
            }
            b"reset!"
            | b"reset-vals!"
            | b"compare-and-set-vals!"
            | b"swap-vals!"
            | b"atomic-load"
            | b"atomic-store"
            | b"atomic-rmw"
            | b"atomic-fence"
            | b"compiler-fence"
            | b"atomic-is-lock-free?" => {
                self.atomic_rust(index)?;
                Ok(())
            }
            b"vreset!" => {
                let p = self.volatile_pointer(a)?;
                self.write(b"core::ptr::write_volatile(")?;
                self.expression_rust(if p != NO_NODE { p } else { a })?;
                self.write(b", ")?;
                self.expression_rust(b)?;
                self.write(b")")
            }
            b"field" => {
                if self.fetch_rust(a, b)? {
                    return Ok(());
                }
                self.expression_rust(a)?;
                self.write(b".")?;
                let mut t = [0u8; NAME];
                let l = self.word(b, &mut t)?;
                let s = if l > 1 && t[0] == b'_' && t[1].is_ascii_digit() {
                    1
                } else {
                    0
                };
                self.write(&t[s..l])
            }
            b"index" => {
                self.expression_rust(a)?;
                self.write(b"[")?;
                self.expression_rust(b)?;
                self.write(b"]")
            }
            b"subslice" => {
                let mut sh = [0u8; NAME];
                let sl = self.head(a, &mut sh)?;
                if &sh[..sl] == b"include-bytes" && b != NO_NODE && self.next(b)? == NO_NODE && {
                    let mut z = [0u8; NAME];
                    let zl = self.word(b, &mut z)?;
                    &z[..zl] == b"0"
                } {
                    return self.expression_rust(a);
                }
                self.write(b"(")?;
                self.keyword_rust(
                    if &sh[..sl] == b"borrow-mut" {
                        b"borrow-mut"
                    } else {
                        b"borrow"
                    },
                    b"",
                )?;
                self.slice_place(index)?;
                self.write(b")")
            }
            b"?" => {
                self.write(b"(")?;
                self.expression_rust(a)?;
                self.write(b"?)")
            }
            b"bytes" => {
                if self.node(a)?.kind == Kind::Text {
                    self.write(b"b")?;
                    self.copy(a)
                } else {
                    self.write(b"(")?;
                    self.expression_rust(a)?;
                    self.write(b").as_bytes()")
                }
            }
            b"include-bytes" => {
                self.write(b"include_bytes!(")?;
                self.copy(a)?;
                self.write(b")")
            }
            b"make" => self.make_rust(index),
            b"repeat" => {
                self.write(b"[")?;
                self.expression_rust(b)?;
                self.write(b"; ")?;
                self.expression_rust(a)?;
                self.write(b"]")
            }
            b"set!" => {
                self.expression_rust(a)?;
                self.write(b" = ")?;
                self.expression_rust(b)
            }
            b"return" | b"break" => {
                self.write(spelling(head, Language::Rust).unwrap_or(head))?;
                if a != NO_NODE {
                    self.write(b" ")?;
                    self.expression_rust(a)?;
                }
                Ok(())
            }
            b"continue" => self.keyword_rust(b"continue", b""),
            b"if" => self.if_rust(index),
            b"if-some" => self.if_some_rust(index, NO_NODE),
            b"switch" => self.switch_rust(index, NO_NODE),
            b"while" => {
                self.keyword_rust(b"while", b" ")?;
                self.expression_rust(a)?;
                self.write(b" ")?;
                self.write(b"{")?;
                self.depth += 1;
                self.statements(b, false)?;
                self.depth -= 1;
                self.item_line()?;
                self.write(b"}")
            }
            b"loop" => self.loop_rust(index),
            b"begin" => self.block_rust(a),
            b"unsafe" => {
                self.write(b"unsafe ")?;
                let body = if a != NO_NODE && self.is_map(a)? {
                    b
                } else {
                    a
                };
                self.block_rust(body)
            }
            b"meta" => {
                if self.turbofish_call(index)?
                    || self.atomic_rust(index)?
                    || self.origin_rust(index)?
                {
                    return Ok(());
                }
                let form = self.next(a)?;
                self.expression_rust(form)
            }
            b"let" => {
                if let Some(()) = self.std_let(index)? {
                    return Ok(());
                }
                self.block_one(index)
            }
            b"lambda" => self.lambda_rust(index),
            b"for-iter" => self.for_iter_rust(index),
            b"async-block" => self.async_or_gen_block_rust(index, b"async "),
            b"gen-block" => self.async_or_gen_block_rust(index, b"gen "),
            b"await" => {
                self.write(b"(")?;
                self.expression_rust(a)?;
                self.write(b").await")
            }
            b"yield" => {
                if a == NO_NODE {
                    self.write(b"yield")
                } else {
                    self.write(b"(yield ")?;
                    self.expression_rust(a)?;
                    self.write(b")")
                }
            }
            b"let-pat" => self.let_pat_rust(index),
            b"panic" => self.panic_rust(index),
            b"catch-unwind" => {
                self.write(b"std::panic::catch_unwind(")?;
                self.expression_rust(a)?;
                self.write(b")")
            }
            b"pin-new" => {
                self.write(b"core::pin::Pin::new(")?;
                self.expression_rust(a)?;
                self.write(b")")
            }
            b"pin-project" => {
                self.write(b"(&(")?;
                self.expression_rust(a)?;
                self.write(b").")?;
                self.copy(b)?;
                self.write(b")")
            }
            b"trait-call" => {
                self.rust_type(a)?;
                self.write(b"::")?;
                self.copy(b)?;
                let args = self.next(b)?;
                self.arguments_rust(args)
            }
            b"move" | b"copy" => self.expression_rust(a),
            b"drop" => {
                self.write(b"core::mem::drop(")?;
                self.expression_rust(a)?;
                self.write(b")")
            }
            b"zero-init" => {
                self.write(b"unsafe { core::mem::zeroed::<")?;
                self.rust_type(a)?;
                self.write(b">() }")
            }
            b"neg.wrap" | b"neg.trap" | b"fneg" => {
                let _prec = walker::precedence(head);
                self.write(b"(-(")?;
                self.expression_rust(a)?;
                self.write(b"))")
            }
            b"select" => {
                let c = self.next(b)?;
                self.write(b"if ")?;
                self.expression_rust(a)?;
                self.write(b" { ")?;
                self.expression_rust(b)?;
                self.write(b" } else { ")?;
                self.expression_rust(c)?;
                self.write(b" }")
            }
            b"unreachable" => {
                self.outside(&[b"`unreachable` outside a `match` is not expressible in base Rust"]);
                Ok(())
            }
            b"trap" => {
                self.outside(&[b"`trap` is not expressible in base Rust"]);
                Ok(())
            }
            b"tagbody"
                if adapt::strategy_for(head, Language::Rust) == Strategy::StateMachineLoop =>
            {
                self.tagbody_rust(index)
            }
            b"go" if adapt::strategy_for(head, Language::Rust) == Strategy::StateMachineLoop => {
                self.go_rust(index)
            }
            b"go-indirect" | b"label-address" => {
                self.outside(&[b"indirect computed goto is not expressible in safe Rust"]);
                Ok(())
            }
            b"import" => self.export_import_statement(index),
            _ => self.call_rust(index, head),
        }
    }

    fn literal(&mut self, index: u32) -> Result<Option<u64>, Problem> {
        let mut t = [0u8; NAME];
        let l = self.word(index, &mut t)?;
        let mut v: u64 = 0;
        let mut i = 0;
        while i < l && t[i].is_ascii_digit() {
            if v > (u64::MAX - 9) / 10 {
                return Ok(None);
            }
            v = v * 10 + (t[i] - b'0') as u64;
            i += 1;
        }
        Ok(if i == 0 { None } else { Some(v) })
    }

    fn loop_rust(&mut self, index: u32) -> Result<(), Problem> {
        let first = self.child(index, 1)?;
        if first != NO_NODE && self.next(first)? == NO_NODE {
            let mut h = [0u8; NAME];
            let hl = self.head(first, &mut h)?;
            if &h[..hl] == b"if" {
                let c = self.child(first, 1)?;
                let then = self.next(c)?;
                let otherwise = self.next(then)?;
                let mut bh = [0u8; NAME];
                let bl = self.head(otherwise, &mut bh)?;
                let mut p = Pattern::new();
                if &bh[..bl] == b"break"
                    && self.child(otherwise, 1)? == NO_NODE
                    && self.next(otherwise)? == NO_NODE
                    && self.tests(c, &mut p)?
                    && p.guard == NO_NODE
                    && (p.has_pattern_test() || self.peels(then, &p)?)
                {
                    let (body, stop) = self.peel(then, &mut p)?;
                    let scope = self.scope.enter();
                    let (start, under) = self.start_of(&mut p);
                    self.keyword_rust(b"while", b" ")?;
                    self.keyword_rust(b"let", b" ")?;
                    self.write_pattern(&p, &start, NO_NODE, under)?;
                    self.write(b" = ")?;
                    let root = p.root;
                    self.path_text(root.as_slice())?;
                    self.bind_names(&p)?;
                    self.write(b" ")?;
                    let mut gh = [0u8; NAME];
                    let gl = self.head(body, &mut gh)?;
                    if &gh[..gl] == b"begin" && stop != NO_NODE {
                        let inner = self.child(body, 1)?;
                        self.write(b"{")?;
                        self.depth += 1;
                        self.statements(inner, false)?;
                        self.depth -= 1;
                        self.item_line()?;
                        self.write(b"}")?;
                    } else {
                        self.write(b"{")?;
                        self.depth += 1;
                        self.statements_to(body, stop, false)?;
                        self.depth -= 1;
                        self.item_line()?;
                        self.write(b"}")?;
                    }
                    self.scope.leave(scope);
                    return Ok(());
                }
            }
        }
        self.keyword_rust(b"loop", b" {")?;
        self.depth += 1;
        self.statements(first, false)?;
        self.depth -= 1;
        self.item_line()?;
        self.write(b"}")
    }

    fn make_rust(&mut self, index: u32) -> Result<(), Problem> {
        let t = self.child(index, 1)?;
        let v = self.next(t)?;
        let tn = self.node(t)?;
        if tn.kind == Kind::List {
            let mut h = [0u8; NAME];
            let hl = self.head(t, &mut h)?;
            match &h[..hl] {
                b"option" => {
                    if v == NO_NODE {
                        return self.write(b"None");
                    }
                    self.write(b"Some(")?;
                    self.expression_rust(v)?;
                    return self.write(b")");
                }
                b"result" => {
                    let case = self.child(v, 0)?;
                    let x = self.child(v, 1)?;
                    let ok = self.is(case, b":ok")?;
                    self.write(if ok { b"Ok(" } else { b"Err(" })?;
                    self.expression_rust(x)?;
                    return self.write(b")");
                }
                b"tuple" => {
                    self.write(b"(")?;
                    let mut at = v;
                    let mut k = 0;
                    while at != NO_NODE {
                        if k > 0 {
                            self.write(b", ")?;
                        }
                        self.expression_rust(at)?;
                        at = self.next(at)?;
                        k += 1;
                    }
                    if k == 1 {
                        self.write(b",")?;
                    }
                    return self.write(b")");
                }
                b"array" => {
                    if v == NO_NODE {
                        let e = self.child(t, 1)?;
                        let n = self.next(e)?;
                        let nn = self.node(n)?;
                        if nn.kind == Kind::Integer
                            && self
                                .nodes
                                .is(&mut self.system, &nn, b"0")
                                .map_err(nodes_error)?
                        {
                            return self.write(b"[]");
                        }
                        self.write(b"[0")?;
                        self.copy(e)?;
                        self.write(b"; ")?;
                        self.expression_rust(n)?;
                        return self.write(b"]");
                    }
                    self.write(b"[")?;
                    let mut at = v;
                    let mut k = 0;
                    while at != NO_NODE {
                        if k > 0 {
                            self.write(b", ")?;
                        }
                        self.expression_rust(at)?;
                        at = self.next(at)?;
                        k += 1;
                    }
                    return self.write(b"]");
                }
                _ => {}
            }
        }
        let vn = self.node(v)?;
        if vn.kind == Kind::List && vn.bracket == Bracket::Square {
            let case = self.child(v, 0)?;
            let map = self.child(v, 1)?;
            self.path(t)?;
            self.write(b"::")?;
            self.keyword_name(case)?;
            if map != NO_NODE {
                self.record_values(map, b"")?;
            }
            return Ok(());
        }
        let mut name = [0u8; NAME];
        let nl = if tn.kind != Kind::Symbol {
            0
        } else {
            self.word(t, &mut name)?
        };
        if !self.instance_type(&name[..nl], true)? {
            self.path(t)?;
        }
        if v != NO_NODE {
            self.record_values(v, &name[..nl])?;
        }
        Ok(())
    }

    fn method_rust(&mut self, receiver: u32, m: &[u8], first: u32) -> Result<(), Problem> {
        self.receiver_rust(receiver)?;
        self.write(b".")?;
        self.write(m)?;
        self.arguments_rust(first)
    }

    fn note_rust(&mut self, index: u32, from: Language, head: &[u8]) -> Result<(), Problem> {
        let mut note = [0u8; lower::NOTE_LENGTH];
        let n = lower::note(Language::Rust, from, head, &mut note);
        self.write(&note[..n])?;
        self.lowered_fact(index, None, from, head)?;
        self.write(b" ")
    }

    pub(super) fn number_rust(&mut self, index: u32) -> Result<(), Problem> {
        let mut t = [0u8; NAME];
        let l = self.word(index, &mut t)?;
        let raw = &t[..l];
        let num = cap_common::lisp::atom::Atom::number_part(raw);
        let num = if num.len() > 1 && num[num.len() - 1] == b'N' {
            &num[..num.len() - 1]
        } else {
            num
        };
        self.write(num)?;
        if let Some(tag) = cap_common::lisp::atom::Atom::suffix(raw) {
            self.write(tag)?;
        }
        Ok(())
    }

    fn origin_rust(&mut self, index: u32) -> Result<bool, Problem> {
        let (from, form) = match nodes::origin(&mut self.system, &mut self.nodes, index) {
            Ok(Some(o)) => o,
            Ok(None) => return Ok(false),
            Err(e) => return Err(nodes_error(e)),
        };
        let mut h = [0u8; NAME];
        let hl = self.word(form, &mut h)?;
        self.note_rust(index, from, &h[..hl])?;
        let inner = match shape::form_inner(&mut self.system, &mut self.nodes, index) {
            Ok(i) => i,
            Err(e) => return Err(nodes_error(e)),
        };
        self.write(b"(")?;
        self.expression_rust(inner)?;
        self.write(b")")?;
        Ok(true)
    }

    pub(super) fn other_keyword_rust(
        &mut self,
        head: &'static [u8],
        role: &'static [u8],
        before: &[u8],
        after: &[u8],
    ) -> Result<(), Problem> {
        self.write(before)?;
        self.write(keyword(head, role, Language::Rust))?;
        self.write(after)
    }

    fn panic_rust(&mut self, index: u32) -> Result<(), Problem> {
        let mut arg = self.child(index, 1)?;
        if arg != NO_NODE && self.is_map(arg)? {
            arg = self.next(arg)?;
        }
        self.write(b"panic!(")?;
        let mut k = 0;
        while arg != NO_NODE {
            if k > 0 {
                self.write(b", ")?;
            }
            if self.node(arg)?.kind == Kind::Text {
                self.copy(arg)?;
            } else {
                self.expression_rust(arg)?;
            }
            arg = self.next(arg)?;
            k += 1;
        }
        self.write(b")")
    }

    fn pat_expr_rust(&mut self, pat: u32) -> Result<(), Problem> {
        let n = self.node(pat)?;
        if n.kind != Kind::List {
            return self.copy(pat);
        }
        if n.bracket == Bracket::Square {
            let tag = n.first;
            if tag != NO_NODE {
                let mut t = [0u8; NAME];
                let tl = self.word(tag, &mut t)?;
                let rest = self.next(tag)?;
                match &t[..tl] {
                    b":ok" => {
                        self.write(b"Ok(")?;
                        if rest != NO_NODE {
                            self.pat_expr_rust(rest)?;
                        }
                        return self.write(b")");
                    }
                    b":err" => {
                        self.write(b"Err(")?;
                        if rest != NO_NODE {
                            self.pat_expr_rust(rest)?;
                        }
                        return self.write(b")");
                    }
                    b":some" => {
                        self.write(b"Some(")?;
                        if rest != NO_NODE {
                            self.pat_expr_rust(rest)?;
                        }
                        return self.write(b")");
                    }
                    b":none" => return self.write(b"None"),
                    _ if tl > 1 && t[0] == b':' => {
                        self.write(&t[1..tl])?;
                        if rest != NO_NODE {
                            self.write(b"(")?;
                            let mut at = rest;
                            let mut first = true;
                            while at != NO_NODE {
                                if !first {
                                    self.write(b", ")?;
                                }
                                first = false;
                                self.pat_expr_rust(at)?;
                                at = self.next(at)?;
                            }
                            self.write(b")")?;
                        }
                        return Ok(());
                    }
                    _ => {}
                }
            }
        }
        let mut h = [0u8; NAME];
        let hl = self.head(pat, &mut h)?;
        let a = self.child(pat, 1)?;
        match &h[..hl] {
            b"mut" => {
                self.write(b"mut ")?;
                self.pat_expr_rust(a)
            }
            b"borrow" => {
                self.write(b"&")?;
                self.pat_expr_rust(a)
            }
            b"borrow-mut" => {
                self.write(b"&mut ")?;
                self.pat_expr_rust(a)
            }
            b"tuple" => {
                self.write(b"(")?;
                let mut at = a;
                let mut k = 0;
                while at != NO_NODE {
                    if k > 0 {
                        self.write(b", ")?;
                    }
                    self.pat_expr_rust(at)?;
                    at = self.next(at)?;
                    k += 1;
                }
                if k == 1 {
                    self.write(b",")?;
                }
                self.write(b")")
            }
            _ => {
                self.path_text(&h[..hl])?;
                if a != NO_NODE {
                    self.write(b"(")?;
                    let mut at = a;
                    let mut first = true;
                    while at != NO_NODE {
                        if !first {
                            self.write(b", ")?;
                        }
                        first = false;
                        self.pat_expr_rust(at)?;
                        at = self.next(at)?;
                    }
                    self.write(b")")?;
                }
                Ok(())
            }
        }
    }

    fn peels(&mut self, then: u32, p: &Pattern) -> Result<bool, Problem> {
        let mut q = Pattern::new();
        q.rooted(p.root());
        let (rest, _) = self.peel(then, &mut q)?;
        Ok(rest != then)
    }

    fn receiver_rust(&mut self, receiver: u32) -> Result<(), Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(receiver, &mut h)?;
        let r = if &h[..hl] == b"subslice" && self.node(receiver)?.children == 3 && {
            let z = self.child(receiver, 2)?;
            self.is_zero(z)?
        } {
            self.child(receiver, 1)?
        } else {
            receiver
        };
        let mut rh = [0u8; NAME];
        let rl = self.head(r, &mut rh)?;
        if &rh[..rl] == b"subslice" {
            self.slice_place(r)?;
        } else {
            self.write(b"(")?;
            self.expression_rust(r)?;
            self.write(b")")?;
        }
        Ok(())
    }

    fn record_values(&mut self, map: u32, record: &[u8]) -> Result<(), Problem> {
        let first = self.node(map)?.first;
        if first == NO_NODE {
            return Ok(());
        }
        let mut t = [0u8; NAME];
        let l = self.word(first, &mut t)?;
        let numbered = l > 1 && t[1].is_ascii_digit();
        self.write(if numbered { b"(" } else { b" { " })?;
        let mut at = first;
        let mut k = 0;
        while at != NO_NODE {
            let v = self.next(at)?;
            if k > 0 {
                self.write(b", ")?;
            }
            if !numbered {
                self.keyword_name(at)?;
                self.write(b": ")?;
            }
            let mut f = [0u8; NAME];
            let fl = self.word(at, &mut f)?;
            self.record_value(record, &f[..fl], v)?;
            at = self.next(v)?;
            k += 1;
        }
        self.write(if numbered { b")" } else { b" }" })
    }

    pub(super) fn rust_escaped(&mut self, b: u8) -> Result<(), Problem> {
        let mut e = [0u8; 4];
        let n = string_byte(Language::Rust, b, &mut e);
        self.write(&e[..n])
    }

    fn rust_indent_bytes(depth: u32, buf: &mut [u8; 64]) -> usize {
        let mut n = (depth as usize) * 4;
        if n > buf.len() {
            n = buf.len();
        }
        let mut i = 0;
        while i < n {
            buf[i] = b' ';
            i += 1;
        }
        n
    }

    fn slice_place(&mut self, index: u32) -> Result<(), Problem> {
        let a = self.child(index, 1)?;
        let b = self.next(a)?;
        let c = self.next(b)?;
        let mut sh = [0u8; NAME];
        let sl = self.head(a, &mut sh)?;
        if &sh[..sl] == b"borrow-mut" {
            let x = self.child(a, 1)?;
            self.expression_rust(x)?;
        } else {
            self.expression_rust(a)?;
        }
        self.write(b"[")?;
        if !(c != NO_NODE && self.is_zero(b)?) {
            self.expression_rust(b)?;
        }
        self.write(b"..")?;
        if c != NO_NODE {
            self.expression_rust(c)?;
        }
        self.write(b"]")
    }

    fn split_call(&mut self, head: &[u8], first: u32) -> Result<bool, Problem> {
        let mut found = [(NO_NODE, NO_NODE, NO_NODE); 2];
        let mut count = 0;
        let mut at = first;
        while at != NO_NODE {
            if let Some((x, i)) = self.element_lease(at)? {
                let mut k = 0;
                while k < count {
                    let mut a = [0u8; NAME];
                    let al = self.word(found[k].1, &mut a)?;
                    let mut b = [0u8; NAME];
                    let bl = self.word(x, &mut b)?;
                    if a[..al] == b[..bl] {
                        if count == 2 || k != 0 {
                            self.outside(&[b"three leases of one array's elements in one call"]);
                            return Ok(true);
                        }
                        found[1] = (at, x, i);
                        count = 2;
                        break;
                    }
                    k += 1;
                }
                if count == 0 {
                    found[0] = (at, x, i);
                    count = 1;
                }
            }
            at = self.next(at)?;
        }
        if count < 2 {
            return Ok(false);
        }
        let p0 = self.index_parts(found[0].2)?;
        let p1 = self.index_parts(found[1].2)?;
        let ((n0, k0), (n1, k1)) = match (p0, p1) {
            (Some(a), Some(b)) => (a, b),
            _ => {
                self.outside(&[
                    b"two leases of one array's elements that split_at_mut cannot separate",
                ]);
                return Ok(true);
            }
        };
        let same_name = if n0 == NO_NODE || n1 == NO_NODE {
            n0 == n1
        } else {
            let mut a = [0u8; NAME];
            let al = self.word(n0, &mut a)?;
            let mut b = [0u8; NAME];
            let bl = self.word(n1, &mut b)?;
            a[..al] == b[..bl]
        };
        if !same_name || k0 == k1 {
            self.outside(&[
                b"two leases of one array's elements that split_at_mut cannot separate",
            ]);
            return Ok(true);
        }
        let (low, high) = if k0 < k1 { (0, 1) } else { (1, 0) };
        self.write(b"{ let (lo, hi) = ")?;
        self.expression_rust(found[0].1)?;
        self.write(b".split_at_mut")?;
        let mark = self.out.mark();
        self.expression_rust(found[high].2)?;
        if self.out.byte(mark) != b'(' {
            self.out.insert(mark, b"(")?;
            self.write(b")")?;
        }
        self.write(b"; ")?;
        self.path_text(head)?;
        self.write(b"(")?;
        let mut at = first;
        let mut k = 0;
        while at != NO_NODE {
            if k > 0 {
                self.write(b", ")?;
            }
            if at == found[low].0 {
                self.keyword_rust(b"borrow-mut", b"lo[")?;
                self.expression_rust(found[low].2)?;
                self.write(b"]")?;
            } else if at == found[high].0 {
                self.keyword_rust(b"borrow-mut", b"hi[0]")?;
            } else {
                self.expression_rust(at)?;
            }
            at = self.next(at)?;
            k += 1;
        }
        self.write(b") }")?;
        Ok(true)
    }

    fn std_let(&mut self, index: u32) -> Result<Option<()>, Problem> {
        let vector = self.child(index, 1)?;
        let body = self.next(vector)?;
        let first = self.node(vector)?.first;
        let value = self.next(first)?;
        let mut t = [0u8; NAME];
        let l = self.word(first, &mut t)?;
        let name = &t[..l];
        let inner = self.the_value(value)?;
        if is_temporary(name, b'c') {
            self.compare_exchange_rust(inner)?;
            return Ok(Some(()));
        }
        if is_temporary(name, b't') {
            self.method_rust(inner, b"take", NO_NODE)?;
            return Ok(Some(()));
        }
        if is_temporary(name, b'r') {
            let if_ = body;
            let c = self.child(if_, 1)?;
            let then = self.next(c)?;
            let otherwise = self.next(then)?;
            let mut th = [0u8; NAME];
            let thl = self.head(then, &mut th)?;
            if &th[..thl] == b"field" {
                self.method_rust(inner, b"unwrap_or", otherwise)?;
                return Ok(Some(()));
            }
            let mut h = [0u8; NAME];
            let hl = self.head(otherwise, &mut h)?;
            let ol = self.node(otherwise)?.children;
            if &h[..hl] == b"make" && ol == 2 {
                let k = self.child(c, 2)?;
                let m: &[u8] = if self.is(k, b":err")? { b"err" } else { b"ok" };
                self.method_rust(inner, m, NO_NODE)?;
                return Ok(Some(()));
            }
            let tagged = self.child(otherwise, 2)?;
            let f = self.child(tagged, 1)?;
            let mut fh = [0u8; NAME];
            let fl = self.head(f, &mut fh)?;
            self.write(b"(")?;
            self.expression_rust(inner)?;
            self.write(b").map_err(")?;
            if &fh[..fl] == b"make" {
                let ty = self.child(f, 1)?;
                let case_vector = self.next(ty)?;
                let case = self.child(case_vector, 0)?;
                self.path(ty)?;
                self.write(b"::")?;
                self.keyword_name(case)?;
            } else {
                self.path_text(&fh[..fl])?;
            }
            self.write(b")")?;
            return Ok(Some(()));
        }
        if is_temporary(name, b's') {
            let j_name = self.next(value)?;
            let j_value = self.next(j_name)?;
            let t_name = self.next(j_value)?;
            let t_value = self.next(t_name)?;
            let t_inner = self.the_value(t_value)?;
            let s = self.child(t_inner, 1)?;
            let mut h = [0u8; NAME];
            let hl = self.head(s, &mut h)?;
            let _ = hl;
            let i = self.the_value(value)?;
            let j = self.the_value(j_value)?;
            self.write(b"(")?;
            self.expression_rust(s)?;
            self.write(b").swap(")?;
            self.expression_rust(i)?;
            self.write(b", ")?;
            self.expression_rust(j)?;
            self.write(b")")?;
            return Ok(Some(()));
        }
        if is_temporary(name, b'x') {
            let arg = self.child(inner, 1)?;
            let c = self.child(body, 1)?;
            let low = self.child(c, 2)?;
            let upper = self.child(body, 2)?;
            let mut uh = [0u8; NAME];
            let ul = self.head(upper, &mut uh)?;
            let high = self.child(upper, 2)?;
            self.write(b"(")?;
            self.expression_rust(low)?;
            self.write(if &uh[..ul] == b"le" { b"..=" } else { b".." })?;
            self.expression_rust(high)?;
            self.write(b").contains(")?;
            self.expression_rust(arg)?;
            self.write(b")")?;
            return Ok(Some(()));
        }
        Ok(None)
    }

    pub(super) fn tagbody_rust(&mut self, index: u32) -> Result<(), Problem> {
        let first = self.child(index, 1)?;
        let mut has_leading = false;
        let mut saw_label = false;
        let mut at = first;
        while at != NO_NODE {
            let n = self.node(at)?;
            if n.kind == Kind::Symbol {
                saw_label = true;
            } else if !self.headed(at, b"loc")? && !saw_label {
                has_leading = true;
            }
            at = self.next(at)?;
        }
        let saved_scope = self.scope.enter();
        let mut next_state: u32 = if has_leading { 1 } else { 0 };
        at = first;
        while at != NO_NODE {
            let n = self.node(at)?;
            if n.kind == Kind::Symbol {
                let mut lname = [0u8; NAME];
                let ll = self.word(at, &mut lname)?;
                let key = self.key(b"L/", &lname[..ll]);
                self.scope
                    .bind(&mut self.system, &mut self.tys, &key.0[..key.1], next_state)?;
                next_state += 1;
            }
            at = self.next(at)?;
        }
        let total_states = if has_leading && !saw_label {
            1
        } else {
            next_state
        };

        self.write(b"{")?;
        self.depth += 1;
        let walker = ExportWalker::new(Language::Rust, true);
        let mut ibuf = [0u8; 64];
        let ilen = Self::rust_indent_bytes(self.depth, &mut ibuf);
        self.write(b"\n")?;
        if !self.out.silent {
            self.out.flush(&mut self.system, true)?;
            if self
                .out
                .output
                .write(&mut self.system, &ibuf[..ilen])
                .is_err()
            {
                self.scope.leave(saved_scope);
                self.depth -= 1;
                return Err(Problem::Unwritten);
            }
            if walker
                .write_origin_note(&mut self.system, &mut self.out.output, b"tagbody")
                .is_err()
            {
                self.scope.leave(saved_scope);
                self.depth -= 1;
                return Err(Problem::Unwritten);
            }
            if self.out.output.write(&mut self.system, b"\n").is_err() {
                self.scope.leave(saved_scope);
                self.depth -= 1;
                return Err(Problem::Unwritten);
            }
            if adapt::emit_rust_tagbody_open(&mut self.system, &mut self.out.output, &ibuf[..ilen])
                .is_err()
            {
                self.scope.leave(saved_scope);
                self.depth -= 1;
                return Err(Problem::Unwritten);
            }
        }
        let mut cur_state: u32 = 0;
        let mut arm_open = false;
        let mut last_jumped = false;
        if has_leading {
            self.depth += 2;
            self.item_line()?;
            self.number(0)?;
            self.write(b" => {")?;
            self.depth += 1;
            arm_open = true;
        }
        at = first;
        while at != NO_NODE {
            let n = self.node(at)?;
            if n.kind == Kind::Symbol {
                if arm_open {
                    if !last_jumped {
                        self.emit_rust_transition(cur_state + 1)?;
                    }
                    self.depth -= 1;
                    self.item_line()?;
                    self.write(b"}")?;
                    self.depth -= 2;
                    cur_state += 1;
                }
                self.depth += 2;
                self.item_line()?;
                self.number(cur_state as u64)?;
                self.write(b" => {")?;
                self.depth += 1;
                arm_open = true;
                last_jumped = false;
            } else if !self.headed(at, b"loc")? {
                if !arm_open {
                    self.depth += 2;
                    self.item_line()?;
                    self.number(cur_state as u64)?;
                    self.write(b" => {")?;
                    self.depth += 1;
                    arm_open = true;
                }
                let is_jump = self.headed(at, b"go")?
                    || self.headed(at, b"return")?
                    || self.headed(at, b"break")?;
                self.item_line()?;
                self.expression_rust(at)?;
                self.write(b";")?;
                last_jumped = is_jump;
            }
            at = self.next(at)?;
        }
        if arm_open {
            if !last_jumped {
                if cur_state + 1 < total_states {
                    self.emit_rust_transition(cur_state + 1)?;
                } else {
                    self.item_line()?;
                    self.write(b"break;")?;
                }
            }
            self.depth -= 1;
            self.item_line()?;
            self.write(b"}")?;
            self.depth -= 2;
        }
        self.write(b"\n")?;
        if !self.out.silent {
            self.out.flush(&mut self.system, true)?;
            if adapt::emit_rust_tagbody_close(&mut self.system, &mut self.out.output, &ibuf[..ilen])
                .is_err()
            {
                self.scope.leave(saved_scope);
                self.depth -= 1;
                return Err(Problem::Unwritten);
            }
        }
        self.scope.leave(saved_scope);
        self.depth -= 1;
        let ilen_outer = Self::rust_indent_bytes(self.depth, &mut ibuf);
        self.write(&ibuf[..ilen_outer])?;
        self.write(b"}")
    }

    pub(super) fn turbofish_call(&mut self, index: u32) -> Result<bool, Problem> {
        if self.form_key(index, b":rust/turbofish")? == NO_NODE {
            return Ok(false);
        }
        let map = self.child(index, 1)?;
        let value = self.next(map)?;
        let call = self.the_value(value)?;
        let f = self.child(call, 0)?;
        let mut head = [0u8; NAME];
        let hl = self.word(f, &mut head)?;
        let mut spelled = [0u8; NAME];
        let mut w = TextBuf::new(&mut spelled);
        if !crate::instance::demangle(&head[..hl], true, &mut w) {
            return Ok(false);
        }
        let l = w.len();
        self.write(&spelled[..l])?;
        let first = self.next(f)?;
        self.arguments_rust(first)?;
        Ok(true)
    }

    fn volatile_pointer(&mut self, index: u32) -> Result<u32, Problem> {
        if !self.headed(index, b"cast")? {
            return Ok(NO_NODE);
        }
        let t = self.child(index, 1)?;
        if !self.headed(t, b"ptr")? {
            return Ok(NO_NODE);
        }
        let inner = self.child(t, 1)?;
        if !self.headed(inner, b"volatile")? {
            return Ok(NO_NODE);
        }
        self.next(t)
    }

    fn wrapping_shift_rust(&mut self, x: u32, method: &[u8], y: u32) -> Result<(), Problem> {
        self.receiver_rust(x)?;
        self.write(b".")?;
        self.write(method)?;
        self.write(b"(")?;
        let mut t = [0u8; place::TYPE];
        let l = match place::type_of(&mut self.system, &mut self.nodes, &self.places, y, &mut t) {
            Ok(l) => l,
            Err(e) => return Err(nodes_error(e)),
        };
        let literal = self.node(y)?.kind == Kind::Integer;
        self.expression_rust(y)?;
        if !literal && &t[..l] != b"u32" {
            self.other_keyword_rust(b"cast", b"as", b"", b"u32")?;
        }
        self.write(b")")
    }
}
