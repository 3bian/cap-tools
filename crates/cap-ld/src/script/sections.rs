// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use crate::options::Options;
use crate::script::unsupported::Unsupported;
use super::expr::{matches_align, matches_dot_zero};
use super::lexer::{is_number, parse_u64};
use super::statements::feature_name;
use super::{Expr, Kind, SECTIONS, Script, Token};

#[derive(Clone, Copy)]
struct OutputHeader {
    align: Option<u64>,
    start: Option<u64>,
    zero_addr: bool,
}

#[derive(Clone, Copy)]
struct OutputState {
    base_slice: (usize, usize),
    cur_out: (usize, usize),
    end_mark_count: usize,
    end_marks: [(usize, usize); 64],
    has_data_stmt: bool,
    inputs: bool,
    pending_sub_align: u64,
    sub_aligns: [u64; 64],
    sub_count: usize,
    sub_index: u32,
    sub_outs: [(usize, usize); 64],
    zero_addr: bool,
}

impl Script {
    fn extend_pattern_token(&mut self, first: Token) -> usize {
        let mut end = first.end;
        loop {
            let nxt = self.peek_token();
            if nxt.kind == Kind::End || self.is(&nxt, b")") || nxt.start != end {
                break;
            }
            self.next_token();
            end = nxt.end;
        }
        end
    }

    fn parse_data_stmt(
        &mut self,
        system: &mut System,
        options: &mut Options,
        keyword: &Token,
        state: &mut OutputState,
    ) -> Result<(), Unsupported> {
        let sz: u64 = if self.is(keyword, b"BYTE") {
            1
        } else if self.is(keyword, b"SHORT") {
            2
        } else if self.is(keyword, b"LONG") {
            4
        } else {
            8
        };
        self.skip_parens()?;
        let semi = self.peek_token();
        if self.is(&semi, b";") {
            self.next_token();
        }
        if !state.zero_addr {
            self.emit_min_size(system, options, state.cur_out, sz, keyword)?;
            state.has_data_stmt = true;
            state.inputs = true;
        }
        Ok(())
    }

    fn parse_discard(
        &mut self,
        system: &mut System,
        options: &mut Options,
    ) -> Result<(), Unsupported> {
        self.expect(b":")?;
        self.expect(b"{")?;
        while self.parse_discard_item(system, options)? {}
        Ok(())
    }

    fn parse_discard_item(
        &mut self,
        system: &mut System,
        options: &mut Options,
    ) -> Result<bool, Unsupported> {
        let u = self.next_token();
        if u.kind == Kind::End {
            return Err(self.unsupported(b"an unclosed /DISCARD/", &u));
        }
        if self.is(&u, b"}") {
            return Ok(false);
        }
        if self.is(&u, b";") {
            return Ok(true);
        }
        let kept = self.is(&u, b"KEEP");
        let files = if kept {
            self.expect(b"(")?;
            self.next_token()
        } else {
            u
        };
        if !self.is(&files, b"*") {
            return Err(self.unsupported(b"input sections chosen by file name", &files));
        }
        self.expect(b"(")?;
        loop {
            let p = self.next_token();
            if self.is(&p, b")") {
                break;
            }
            if p.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed input section list", &p));
            }
            let end = self.extend_pattern_token(p);
            self.emit_discard(system, options, &self.text[p.start..end], &p)?;
        }
        if kept {
            self.expect(b")")?;
        }
        Ok(true)
    }

    fn parse_input_pattern(
        &mut self,
        system: &mut System,
        options: &mut Options,
        out: (usize, usize),
        keep: bool,
        zero_addr: bool,
    ) -> Result<bool, Unsupported> {
        let s = self.next_token();
        if s.kind == Kind::End {
            return Err(self.unsupported(b"an unclosed input section list", &s));
        }
        if self.is(&s, b")") {
            return Ok(false);
        }
        if self.is(&s, b"SORT")
            || self.is(&s, b"SORT_BY_NAME")
            || self.is(&s, b"SORT_BY_INIT_PRIORITY")
            || self.is(&s, b"SORT_BY_ALIGNMENT")
        {
            self.parse_sort_spec(system, options, out, s, keep, zero_addr)?;
            return Ok(true);
        }
        if self.is(&s, b"EXCLUDE_FILE") {
            return Err(self.unsupported(feature_name(&self.text[s.start..s.end]), &s));
        }
        let end = self.extend_pattern_token(s);
        let section = &self.text[s.start..end];
        if !zero_addr && section != b"COMMON" {
            self.emit_group(system, options, out, section, &s)?;
            if keep {
                self.emit_keep(system, options, section, &s)?;
            }
        }
        Ok(true)
    }

    fn parse_input_spec(
        &mut self,
        system: &mut System,
        options: &mut Options,
        out: (usize, usize),
        files: Token,
        keep: bool,
        zero_addr: bool,
    ) -> Result<(), Unsupported> {
        if !self.is(&files, b"*") {
            return Err(self.unsupported(b"input sections chosen by file name", &files));
        }
        self.expect(b"(")?;
        while self.parse_input_pattern(system, options, out, keep, zero_addr)? {}
        Ok(())
    }

    fn parse_output_section(
        &mut self,
        system: &mut System,
        options: &mut Options,
        name: Token,
    ) -> Result<(), Unsupported> {
        let base_slice = (name.start, name.end);
        let first_out = self.save_text_name(base_slice.0, base_slice.1);
        let mut header = OutputHeader {
            align: self.pending_align,
            start: self.pending_start,
            zero_addr: false,
        };
        self.pending_start = None;
        self.pending_align = None;

        let mut t = self.next_token();
        while self.parse_section_header(&t, &mut header)? {
            t = self.next_token();
        }
        if !self.is(&t, b":") {
            return Err(self.unsupported(b"syntax this reader does not know", &t));
        }
        t = self.next_token();
        while self.parse_section_attr(system, options, first_out, &t, &mut header)? {
            t = self.next_token();
        }
        if !header.zero_addr {
            let mut m = 0;
            while m < self.mark_count {
                let (ms, me) = self.marks[m];
                self.emit_define_slice(
                    system,
                    options,
                    &self.text[ms..me],
                    &[b"__start_", &self.names[first_out.0..first_out.1]],
                    &name,
                )?;
                m += 1;
            }
            self.mark_count = 0;
        }
        if !self.is(&t, b"{") {
            return Err(self.unsupported(b"output section attributes", &t));
        }
        let mut state = OutputState {
            base_slice,
            cur_out: first_out,
            end_mark_count: 0,
            end_marks: [(0, 0); 64],
            has_data_stmt: false,
            inputs: false,
            pending_sub_align: 0,
            sub_aligns: [0; 64],
            sub_count: 1,
            sub_index: 0,
            sub_outs: [first_out; 64],
            zero_addr: header.zero_addr,
        };
        if let Some(a) = header.align {
            state.sub_aligns[0] = a;
        }
        while self.parse_section_command(system, options, &mut state)? {}
        if !state.zero_addr {
            let mut em = 0;
            while em < state.end_mark_count {
                let (ms, me) = state.end_marks[em];
                self.emit_define_slice(
                    system,
                    options,
                    &self.text[ms..me],
                    &[b"__stop_", &self.names[state.cur_out.0..state.cur_out.1]],
                    &name,
                )?;
                em += 1;
            }
        }
        let reg_id = self.parse_section_trailer(&mut header);
        if state.zero_addr {
            return Ok(());
        }
        if let Some(sv) = header.start {
            self.emit_section_start(system, options, first_out, sv, &name)?;
        }
        let mut si = 0;
        while si < state.sub_count {
            let so = state.sub_outs[si];
            let a = if state.sub_aligns[si] > 1 {
                state.sub_aligns[si]
            } else if si == 0 {
                header.align.unwrap_or(0)
            } else {
                0
            };
            if a > 1 {
                self.emit_align(system, options, so, a, &name)?;
            }
            si += 1;
        }
        si = 0;
        while si < state.sub_count {
            if self.order_count == SECTIONS {
                return Err(self.unsupported(b"more than 1024 output sections", &name));
            }
            self.order[self.order_count] = (state.sub_outs[si].0, state.sub_outs[si].1, reg_id);
            self.order_count += 1;
            self.last_out = Some(state.sub_outs[si]);
            si += 1;
        }
        Ok(())
    }

    fn parse_section_attr(
        &mut self,
        system: &mut System,
        options: &mut Options,
        cur_out: (usize, usize),
        t: &Token,
        header: &mut OutputHeader,
    ) -> Result<bool, Unsupported> {
        if self.is(t, b"AT") {
            self.expect(b"(")?;
            let a = self.parse_expr()?;
            self.expect(b")")?;
            match a {
                Expr::Num(n) => {
                    self.emit_load_address(system, options, cur_out, n, t)?;
                }
                Expr::AddrOffset { offset, .. } if offset != 0 => {
                    if !self.load_offset_emitted {
                        options.load_offset = 0u64.wrapping_sub(offset as u64);
                        self.load_offset_emitted = true;
                    }
                }
                _ => return Err(self.unsupported(b"AT of something not a number", t)),
            }
            return Ok(true);
        }
        if self.is(t, b"ALIGN") || self.is(t, b"SUBALIGN") {
            let is_sub = self.is(t, b"SUBALIGN");
            self.expect(b"(")?;
            let e = self.parse_expr()?;
            self.expect(b")")?;
            match e {
                Expr::Num(n) => {
                    if n > 1 && (!is_sub || header.align.is_none()) {
                        header.align = Some(n);
                    }
                }
                _ => {
                    return Err(self.unsupported(
                        if is_sub {
                            b"SUBALIGN of something not a number"
                        } else {
                            b"ALIGN of something not a number"
                        },
                        t,
                    ));
                }
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn parse_section_command(
        &mut self,
        system: &mut System,
        options: &mut Options,
        state: &mut OutputState,
    ) -> Result<bool, Unsupported> {
        let u = self.next_token();
        if u.kind == Kind::End {
            return Err(self.unsupported(b"an unclosed output section", &u));
        }
        if self.is(&u, b"}") {
            return Ok(false);
        }
        if self.is(&u, b";") || self.is(&u, b"CONSTRUCTORS") {
            return Ok(true);
        }
        if self.is(&u, b"FILL") || self.is(&u, b"ASSERT") {
            self.parse_assert_stmt()?;
            return Ok(true);
        }
        if self.is(&u, b"BYTE")
            || self.is(&u, b"SHORT")
            || self.is(&u, b"LONG")
            || self.is(&u, b"QUAD")
        {
            self.parse_data_stmt(system, options, &u, state)?;
            return Ok(true);
        }
        if self.is(&u, b"PROVIDE") || self.is(&u, b"PROVIDE_HIDDEN") || self.is(&u, b"HIDDEN") {
            self.parse_wrapped_assignment(system, options, true, Some(state.cur_out))?;
            return Ok(true);
        }
        let next = self.peek_token();
        if self.is(&u, b".") && self.is(&next, b"+") {
            self.next_token();
            let eq = self.peek_token();
            if self.is(&eq, b"=") {
                self.next_token();
                let expr = self.parse_expr()?;
                self.expect(b";")?;
                if let Expr::Num(size) = expr
                    && size > 0
                    && !state.zero_addr
                {
                    if state.inputs || state.end_mark_count > 0 || state.pending_sub_align > 1 {
                        self.split_sub_section(system, options, state, &u)?;
                    }
                    self.emit_min_size(system, options, state.cur_out, size, &u)?;
                    state.inputs = true;
                }
                return Ok(true);
            }
            loop {
                let x = self.next_token();
                if x.kind == Kind::End || self.is(&x, b";") {
                    break;
                }
            }
            return Ok(true);
        }
        if self.is(&next, b"=") {
            self.expect(b"=")?;
            let expr = self.parse_expr()?;
            self.expect(b";")?;
            if self.is(&u, b".") {
                match expr {
                    Expr::Align(n) => {
                        if !state.inputs {
                            if n > state.sub_aligns[state.sub_count - 1] {
                                state.sub_aligns[state.sub_count - 1] = n;
                            }
                        } else {
                            if state.has_data_stmt && n > 1 && !state.zero_addr {
                                self.emit_min_size(system, options, state.cur_out, n, &u)?;
                            }
                            if !state.zero_addr {
                                let mut em = 0;
                                while em < state.end_mark_count {
                                    let (ms, me) = state.end_marks[em];
                                    self.emit_define_slice(
                                        system,
                                        options,
                                        &self.text[ms..me],
                                        &[b"__stop_", &self.names[state.cur_out.0..state.cur_out.1]],
                                        &u,
                                    )?;
                                    em += 1;
                                }
                                state.end_mark_count = 0;
                            }
                            if n > 1 {
                                state.pending_sub_align = n;
                            }
                        }
                        return Ok(true);
                    }
                    Expr::Sym { offset, .. } if offset > 0 => {
                        if !state.zero_addr {
                            self.emit_min_size(
                                system,
                                options,
                                state.cur_out,
                                offset as u64,
                                &u,
                            )?;
                        }
                        return Ok(true);
                    }
                    _ => return Err(self.unsupported(b"setting . inside an output section", &u)),
                }
            }
            if matches_dot_zero(&expr) || matches_align(&expr) {
                if !state.zero_addr {
                    if !state.inputs {
                        self.emit_define_parts(
                            system,
                            options,
                            &u,
                            &[b"__start_", &self.names[state.cur_out.0..state.cur_out.1]],
                        )?;
                    } else if state.end_mark_count < state.end_marks.len() {
                        state.end_marks[state.end_mark_count] = (u.start, u.end);
                        state.end_mark_count += 1;
                    }
                }
                return Ok(true);
            }
            if !state.zero_addr {
                self.emit_define_expr(system, options, u, expr, true, Some(state.cur_out))?;
            }
            return Ok(true);
        }
        if (state.end_mark_count > 0 || state.pending_sub_align > 1) && !state.zero_addr {
            self.split_sub_section(system, options, state, &u)?;
        }
        state.inputs = true;
        if self.is(&u, b"KEEP") {
            self.expect(b"(")?;
            let p = self.next_token();
            self.parse_input_spec(system, options, state.cur_out, p, true, state.zero_addr)?;
            self.expect(b")")?;
            return Ok(true);
        }
        self.parse_input_spec(system, options, state.cur_out, u, false, state.zero_addr)?;
        Ok(true)
    }

    fn parse_section_header(
        &mut self,
        t: &Token,
        header: &mut OutputHeader,
    ) -> Result<bool, Unsupported> {
        if t.kind == Kind::Word && self.is(t, b"ALIGN") {
            self.expect(b"(")?;
            let e = self.parse_expr()?;
            self.expect(b")")?;
            match e {
                Expr::Num(n) => {
                    if n > 1 {
                        header.align = Some(n);
                    }
                }
                _ => return Err(self.unsupported(b"ALIGN of something not a number", t)),
            }
            return Ok(true);
        }
        if self.is(t, b"(") {
            let _attr = self.next_token();
            self.expect(b")")?;
            return Ok(true);
        }
        if t.kind == Kind::Word && is_number(&self.text[t.start..t.end]) {
            if self.is(t, b"0") {
                header.zero_addr = true;
            } else if let Some(n) = parse_u64(&self.text[t.start..t.end]) {
                header.start = Some(n);
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn parse_section_trailer(&mut self, header: &mut OutputHeader) -> i32 {
        let mut reg_id: i32 = -1;
        let mut after = self.peek_token();
        if self.is(&after, b">") {
            self.next_token();
            let reg = self.next_token();
            let mut rname = [0u8; 128];
            let rl = if reg.end - reg.start > 128 {
                128
            } else {
                reg.end - reg.start
            };
            rname[..rl].copy_from_slice(&self.text[reg.start..reg.start + rl]);
            if let Some(ri) = self.find_region(&rname[..rl]) {
                reg_id = ri as i32;
                if !self.regions[ri].used {
                    if header.start.is_none()
                        && let Some(n) = self.regions[ri].origin
                    {
                        header.start = Some(n);
                    }
                    self.regions[ri].used = true;
                } else {
                    header.start = None;
                }
            }
            after = self.peek_token();
        }
        if self.is(&after, b"AT") {
            self.next_token();
            let gt = self.peek_token();
            if self.is(&gt, b">") {
                self.next_token();
                let _lma_reg = self.next_token();
            }
            after = self.peek_token();
        }
        while self.is(&after, b":") {
            self.next_token();
            let _phdr = self.next_token();
            after = self.peek_token();
        }
        if self.is(&after, b"=") {
            self.next_token();
            let _fill = self.next_token();
        }
        reg_id
    }

    pub(super) fn parse_sections(
        &mut self,
        system: &mut System,
        options: &mut Options,
    ) -> Result<(), Unsupported> {
        self.expect(b"{")?;
        loop {
            let u = self.peek_token();
            if u.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed SECTIONS", &u));
            }
            if self.is(&u, b"}") {
                self.next_token();
                return Ok(());
            }
            self.parse_sections_command(system, options)?;
        }
    }

    fn parse_sections_command(
        &mut self,
        system: &mut System,
        options: &mut Options,
    ) -> Result<(), Unsupported> {
        let t = self.next_token();
        if self.is(&t, b";") {
            return Ok(());
        }
        if t.kind != Kind::Word {
            return Err(self.unsupported(b"syntax this reader does not know", &t));
        }
        if self.is(&t, b"ASSERT") {
            return self.parse_assert_stmt();
        }
        if self.is(&t, b"PROVIDE") || self.is(&t, b"PROVIDE_HIDDEN") || self.is(&t, b"HIDDEN") {
            return self.parse_wrapped_assignment(system, options, false, None);
        }
        let next = self.peek_token();
        if self.is(&next, b"=") {
            return self.parse_assignment(system, options, t, false, None);
        }
        if self.is(&t, b"/DISCARD/") {
            return self.parse_discard(system, options);
        }
        if self.is(&t, b"INCLUDE") || self.is(&t, b"OVERLAY") {
            return Err(self.unsupported(feature_name(&self.text[t.start..t.end]), &t));
        }
        self.parse_output_section(system, options, t)
    }

    fn parse_sort_spec(
        &mut self,
        system: &mut System,
        options: &mut Options,
        out: (usize, usize),
        keyword: Token,
        keep: bool,
        zero_addr: bool,
    ) -> Result<(), Unsupported> {
        let by_name = !self.is(&keyword, b"SORT_BY_ALIGNMENT");
        self.expect(b"(")?;
        loop {
            let p = self.next_token();
            if self.is(&p, b")") {
                break;
            }
            if p.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed SORT", &p));
            }
            let end = self.extend_pattern_token(p);
            let pattern = &self.text[p.start..end];
            if !zero_addr && pattern != b"COMMON" {
                self.emit_group(system, options, out, pattern, &p)?;
                if by_name {
                    self.emit_sort(system, options, pattern, &p)?;
                }
                if keep {
                    self.emit_keep(system, options, pattern, &p)?;
                }
            }
        }
        Ok(())
    }

    fn split_sub_section(
        &mut self,
        system: &mut System,
        options: &mut Options,
        state: &mut OutputState,
        at: &Token,
    ) -> Result<(), Unsupported> {
        state.sub_index += 1;
        let mut bcopy = [0u8; 256];
        let bl = if state.base_slice.1 - state.base_slice.0 > 256 {
            256
        } else {
            state.base_slice.1 - state.base_slice.0
        };
        bcopy[..bl].copy_from_slice(&self.text[state.base_slice.0..state.base_slice.0 + bl]);
        state.cur_out = self.save_sub_name(&bcopy[..bl], state.sub_index);
        if state.sub_count < state.sub_outs.len() {
            state.sub_outs[state.sub_count] = state.cur_out;
            state.sub_aligns[state.sub_count] = state.pending_sub_align;
            state.sub_count += 1;
        }
        state.pending_sub_align = 0;
        state.has_data_stmt = false;
        let mut em = 0;
        while em < state.end_mark_count {
            let (ms, me) = state.end_marks[em];
            self.emit_define_slice(
                system,
                options,
                &self.text[ms..me],
                &[b"__start_", &self.names[state.cur_out.0..state.cur_out.1]],
                at,
            )?;
            em += 1;
        }
        state.end_mark_count = 0;
        Ok(())
    }
}
