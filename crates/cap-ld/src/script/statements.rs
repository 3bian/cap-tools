// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use crate::options::Options;
use crate::script::unsupported::Unsupported;
use super::expr::matches_dot_zero;
use super::{Expr, Kind, REGIONS, Region, SEARCH_DIRS, Script, Token};

impl Script {
    fn extend_path_token(&mut self, first: Token) -> usize {
        let mut end = first.end;
        loop {
            let nxt = self.peek_token();
            if nxt.kind == Kind::End
                || nxt.start != end
                || self.is(&nxt, b")")
                || self.is(&nxt, b"(")
                || self.is(&nxt, b",")
                || self.is(&nxt, b";")
            {
                break;
            }
            self.next_token();
            end = nxt.end;
        }
        end
    }

    pub(super) fn parse_assert_stmt(&mut self) -> Result<(), Unsupported> {
        self.skip_parens()?;
        let semi = self.peek_token();
        if self.is(&semi, b";") {
            self.next_token();
        }
        Ok(())
    }

    pub(super) fn parse_assignment(
        &mut self,
        system: &mut System,
        options: &mut Options,
        name: Token,
        inside: bool,
        cur_out: Option<(usize, usize)>,
    ) -> Result<(), Unsupported> {
        self.expect(b"=")?;
        let expr = self.parse_expr()?;
        self.expect(b";")?;
        if self.is(&name, b".") {
            if inside {
                match expr {
                    Expr::Align(_) => return Ok(()),
                    Expr::Sym { offset, .. } if offset > 0 => {
                        if let Some(out) = cur_out {
                            self.emit_min_size(system, options, out, offset as u64, &name)?;
                        }
                        return Ok(());
                    }
                    _ => return Err(self.unsupported(b"setting . inside an output section", &name)),
                }
            }
            match expr {
                Expr::Align(n) => {
                    self.flush_marks_to_last(system, options, &name)?;
                    if n > 1 {
                        self.pending_align = Some(n);
                    }
                }
                Expr::Num(n) => {
                    self.flush_marks_to_last(system, options, &name)?;
                    self.pending_start = Some(n);
                }
                Expr::SizeofHeaders => {}
                _ => {
                    return Err(self.unsupported(b"setting . to something not a number", &name));
                }
            }
            return Ok(());
        }
        if !inside && !matches_dot_zero(&expr) {
            self.flush_marks_to_last(system, options, &name)?;
        }
        self.emit_define_expr(system, options, name, expr, inside, cur_out)
    }

    pub(super) fn parse_entry(&mut self, options: &mut Options) -> Result<(), Unsupported> {
        self.expect(b"(")?;
        let name = self.next_token();
        self.expect(b")")?;
        if !self.cli_entry_given {
            options.set_entry(&self.text[name.start..name.end]);
        }
        Ok(())
    }

    pub(super) fn parse_group_stmt(
        &mut self,
        system: &mut System,
        options: &mut Options,
    ) -> Result<(), Unsupported> {
        self.parse_input_list(system, options)
    }

    pub(super) fn parse_input_item(
        &mut self,
        system: &mut System,
        options: &mut Options,
    ) -> Result<bool, Unsupported> {
        let t = self.next_token();
        if t.kind == Kind::End {
            return Err(self.unsupported(b"an unclosed INPUT or GROUP", &t));
        }
        if self.is(&t, b")") {
            return Ok(false);
        }
        if self.is(&t, b",") {
            return Ok(true);
        }
        if self.is(&t, b"AS_NEEDED") {
            self.expect(b"(")?;
            while self.parse_input_item(system, options)? {}
            return Ok(true);
        }
        let end = self.extend_path_token(t);
        self.emit_input(system, options, &self.text[t.start..end], &t)?;
        Ok(true)
    }

    fn parse_input_list(
        &mut self,
        system: &mut System,
        options: &mut Options,
    ) -> Result<(), Unsupported> {
        self.expect(b"(")?;
        while self.parse_input_item(system, options)? {}
        let semi = self.peek_token();
        if self.is(&semi, b";") {
            self.next_token();
        }
        Ok(())
    }

    pub(super) fn parse_input_stmt(
        &mut self,
        system: &mut System,
        options: &mut Options,
    ) -> Result<(), Unsupported> {
        self.parse_input_list(system, options)
    }

    pub(super) fn parse_memory(&mut self) -> Result<(), Unsupported> {
        self.expect(b"{")?;
        loop {
            let t = self.peek_token();
            if t.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed MEMORY", &t));
            }
            if self.is(&t, b"}") {
                self.next_token();
                return Ok(());
            }
            if self.is(&t, b";") {
                self.next_token();
                continue;
            }
            self.parse_memory_region()?;
        }
    }

    pub(super) fn parse_memory_attr(&mut self, origin: &mut Option<u64>) -> Result<(), Unsupported> {
        let k = self.next_token();
        if k.kind == Kind::End {
            return Err(self.unsupported(b"an unclosed MEMORY", &k));
        }
        if self.is(&k, b"ORIGIN") || self.is(&k, b"org") || self.is(&k, b"o") {
            self.expect(b"=")?;
            if let Expr::Num(n) = self.parse_expr()? {
                *origin = Some(n);
            }
        } else if self.is(&k, b"LENGTH") || self.is(&k, b"len") || self.is(&k, b"l") {
            self.expect(b"=")?;
            let _ = self.parse_expr()?;
        } else {
            return Err(self.unsupported(b"syntax this reader does not know", &k));
        }
        Ok(())
    }

    pub(super) fn parse_memory_region(&mut self) -> Result<(), Unsupported> {
        let t = self.next_token();
        let rname = (t.start, t.end);
        let mut u = self.peek_token();
        if self.is(&u, b"(") {
            self.skip_parens()?;
            u = self.peek_token();
        }
        if !self.is(&u, b":") {
            return Err(self.unsupported(b"syntax this reader does not know", &u));
        }
        self.next_token();
        let mut origin: Option<u64> = None;
        loop {
            self.parse_memory_attr(&mut origin)?;
            let sep = self.peek_token();
            if self.is(&sep, b",") {
                self.next_token();
                continue;
            }
            break;
        }
        if origin.is_some() && self.region_count < REGIONS {
            self.regions[self.region_count] = Region {
                name: rname,
                origin,
                used: false,
            };
            self.region_count += 1;
        }
        Ok(())
    }

    pub(super) fn parse_output_arch(&mut self) -> Result<(), Unsupported> {
        self.skip_parens()
    }

    pub(super) fn parse_output_format(&mut self) -> Result<(), Unsupported> {
        self.skip_parens()
    }

    pub(super) fn parse_phdr_entry(&mut self, load_count: &mut u32) -> Result<bool, Unsupported> {
        let t = self.next_token();
        if t.kind == Kind::End {
            return Err(self.unsupported(b"an unclosed PHDRS", &t));
        }
        if self.is(&t, b"}") {
            return Ok(false);
        }
        if self.is(&t, b";") {
            return Ok(true);
        }
        let kind = self.next_token();
        if self.is(&kind, b"PT_LOAD") {
            *load_count += 1;
        }
        loop {
            let u = self.next_token();
            if u.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed PHDRS", &u));
            }
            if self.is(&u, b";") {
                return Ok(true);
            }
            if self.is(&u, b"}") {
                return Ok(false);
            }
        }
    }

    pub(super) fn parse_phdrs(&mut self, options: &mut Options) -> Result<(), Unsupported> {
        self.expect(b"{")?;
        let mut load_count = 0u32;
        while self.parse_phdr_entry(&mut load_count)? {}
        if load_count == 1 {
            options.single_load = true;
        }
        Ok(())
    }

    pub(super) fn parse_script(
        &mut self,
        system: &mut System,
        options: &mut Options,
    ) -> Result<(), Unsupported> {
        let last = loop {
            let t = self.peek_token();
            if t.kind == Kind::End {
                break t;
            }
            self.parse_statement(system, options)?;
        };
        self.flush_marks_to_last(system, options, &last)?;
        self.emit_order(system, options, &last)?;
        Ok(())
    }

    pub(super) fn parse_search_dir(&mut self) -> Result<(), Unsupported> {
        self.expect(b"(")?;
        let t = self.next_token();
        if t.kind == Kind::End {
            return Err(self.unsupported(b"an unclosed SEARCH_DIR", &t));
        }
        let end = self.extend_path_token(t);
        self.expect(b")")?;
        let semi = self.peek_token();
        if self.is(&semi, b";") {
            self.next_token();
        }
        if self.search_dir_count < SEARCH_DIRS && end > t.start {
            let saved = self.save_text_name(t.start, end);
            self.search_dirs[self.search_dir_count] = saved;
            self.search_dir_count += 1;
        }
        Ok(())
    }

    pub(super) fn parse_statement(
        &mut self,
        system: &mut System,
        options: &mut Options,
    ) -> Result<(), Unsupported> {
        let t = self.next_token();
        if t.kind == Kind::Punctuation && self.is(&t, b";") {
            return Ok(());
        }
        if t.kind != Kind::Word {
            return Err(self.unsupported(b"syntax this reader does not know", &t));
        }
        if self.is(&t, b"OUTPUT_ARCH") {
            return self.parse_output_arch();
        }
        if self.is(&t, b"OUTPUT_FORMAT") {
            return self.parse_output_format();
        }
        if self.is(&t, b"ASSERT") {
            return self.parse_assert_stmt();
        }
        if self.is(&t, b"SEARCH_DIR") {
            return self.parse_search_dir();
        }
        if self.is(&t, b"INPUT") {
            return self.parse_input_stmt(system, options);
        }
        if self.is(&t, b"GROUP") {
            return self.parse_group_stmt(system, options);
        }
        if self.is(&t, b"MEMORY") {
            return self.parse_memory();
        }
        if self.is(&t, b"PHDRS") {
            return self.parse_phdrs(options);
        }
        if self.is(&t, b"VERSION") {
            return self.parse_version();
        }
        if self.is(&t, b"ENTRY") {
            return self.parse_entry(options);
        }
        if self.is(&t, b"PROVIDE") || self.is(&t, b"PROVIDE_HIDDEN") || self.is(&t, b"HIDDEN") {
            return self.parse_wrapped_assignment(system, options, false, None);
        }
        if self.is(&t, b"SECTIONS") {
            return self.parse_sections(system, options);
        }
        let next = self.peek_token();
        if self.is(&next, b"=") {
            return self.parse_assignment(system, options, t, false, None);
        }
        Err(self.unsupported(feature_name(&self.text[t.start..t.end]), &t))
    }

    pub(super) fn parse_version(&mut self) -> Result<(), Unsupported> {
        self.expect(b"{")?;
        let mut depth = 1u32;
        while depth > 0 {
            let u = self.next_token();
            if u.kind == Kind::End {
                return Err(self.unsupported(b"an unclosed VERSION", &u));
            }
            if self.is(&u, b"local") {
                self.version_local = true;
            } else if self.is(&u, b"{") {
                depth += 1;
            } else if self.is(&u, b"}") {
                depth -= 1;
            }
        }
        Ok(())
    }

    pub(super) fn parse_wrapped_assignment(
        &mut self,
        system: &mut System,
        options: &mut Options,
        inside: bool,
        cur_out: Option<(usize, usize)>,
    ) -> Result<(), Unsupported> {
        self.expect(b"(")?;
        let name = self.next_token();
        self.expect(b"=")?;
        let expr = self.parse_expr()?;
        self.expect(b")")?;
        let semi = self.peek_token();
        if self.is(&semi, b";") {
            self.next_token();
        }
        if self.is(&name, b"__global_pointer$") && !inside {
            return Ok(());
        }
        if let Expr::Dot(0) = expr
            && inside
            && let Some((os, oe)) = cur_out
        {
            self.emit_define_parts(system, options, &name, &[b"__start_", &self.names[os..oe]])?;
            return Ok(());
        }
        self.emit_define_expr(system, options, name, expr, inside, cur_out)
    }
}

pub(super) fn feature_name(word: &[u8]) -> &'static [u8] {
    match word {
        b"ASSERT" => b"ASSERT",
        b"EXCLUDE_FILE" => b"EXCLUDE_FILE",
        b"GROUP" => b"GROUP",
        b"INCLUDE" => b"INCLUDE",
        b"INPUT" => b"INPUT",
        b"INSERT" => b"INSERT",
        b"MEMORY" => b"MEMORY",
        b"OVERLAY" => b"OVERLAY",
        b"PHDRS" => b"PHDRS",
        b"PROVIDE" => b"PROVIDE",
        b"PROVIDE_HIDDEN" => b"PROVIDE_HIDDEN",
        b"SEARCH_DIR" => b"SEARCH_DIR",
        b"SORT" | b"SORT_BY_ALIGNMENT" | b"SORT_BY_NAME" => b"SORT",
        b"STARTUP" => b"STARTUP",
        b"TARGET" => b"TARGET",
        _ => b"a script command this reader does not know",
    }
}
