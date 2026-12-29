// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::text::path::concat;
use crate::options::{
    ALIGN, DEFINE, DISCARD, GROUP, KEEP, LOAD, MIN_SIZE, NAME, ORDER, Options, PATH,
    SECTION_START, SORT,
};
use crate::script::unsupported::Unsupported;
use super::{Expr, MARKS, Script, Token};

impl Script {
    pub(super) fn emit_align(
        &self,
        system: &mut System,
        options: &mut Options,
        sec: (usize, usize),
        align: u64,
        at: &Token,
    ) -> Result<(), Unsupported> {
        let val = if align == 0 { 1 } else { align };
        if val & (val - 1) != 0 {
            return Err(self.unsupported(b"ALIGN not a power of two", at));
        }
        if options
            .entry(system, ALIGN, &self.names[sec.0..sec.1], val, b"", true)
            .is_err()
        {
            return Err(self.unsupported(b"a table window failed", at));
        }
        Ok(())
    }

    pub(super) fn emit_define_expr(
        &mut self,
        system: &mut System,
        options: &mut Options,
        name: Token,
        expr: Expr,
        inside: bool,
        cur_out: Option<(usize, usize)>,
    ) -> Result<(), Unsupported> {
        let mut nb = [0u8; 32];
        match expr {
            Expr::Num(n) => {
                self.emit_define_num(system, options, &name, n)?;
            }
            Expr::Dot(0) => {
                if inside {
                    if let Some((os, oe)) = cur_out {
                        self.emit_define_parts(
                            system,
                            options,
                            &name,
                            &[b"__stop_", &self.names[os..oe]],
                        )?;
                    }
                } else {
                    if self.mark_count == MARKS {
                        return Err(
                            self.unsupported(b"more than 64 waiting `sym = .` lines", &name)
                        );
                    }
                    self.marks[self.mark_count] = (name.start, name.end);
                    self.mark_count += 1;
                }
            }
            Expr::Dot(off) => {
                if inside {
                    if let Some((os, oe)) = cur_out {
                        let mag = off.unsigned_abs();
                        let nl = format_num(mag, &mut nb);
                        let sign: &[u8] = if off >= 0 { b"+" } else { b"-" };
                        self.emit_define_parts(
                            system,
                            options,
                            &name,
                            &[b"__start_", &self.names[os..oe], sign, &nb[..nl]],
                        )?;
                    }
                } else if let Some((ls, le)) = self.last_out {
                    let mag = off.unsigned_abs();
                    let nl = format_num(mag, &mut nb);
                    let sign: &[u8] = if off >= 0 { b"+" } else { b"-" };
                    self.emit_define_parts(
                        system,
                        options,
                        &name,
                        &[b"__stop_", &self.names[ls..le], sign, &nb[..nl]],
                    )?;
                } else {
                    let base = self.pending_start.unwrap_or(0);
                    let val = base.wrapping_add(off as u64);
                    self.emit_define_num(system, options, &name, val)?;
                }
            }
            Expr::Sym {
                name: (s, e),
                offset,
            } => {
                if offset == 0 {
                    self.emit_define_parts(system, options, &name, &[&self.text[s..e]])?;
                } else {
                    let mag = offset.unsigned_abs();
                    let nl = format_num(mag, &mut nb);
                    let sign: &[u8] = if offset >= 0 { b"+" } else { b"-" };
                    self.emit_define_parts(
                        system,
                        options,
                        &name,
                        &[&self.text[s..e], sign, &nb[..nl]],
                    )?;
                }
            }
            Expr::Diff {
                lhs: (ls, le),
                lhs_dot,
                rhs: (rs, re),
            } => {
                if lhs_dot {
                    let out = if inside { cur_out } else { self.last_out };
                    if let Some((os, oe)) = out {
                        self.emit_define_parts(
                            system,
                            options,
                            &name,
                            &[b"__stop_", &self.names[os..oe], b"-", &self.text[rs..re]],
                        )?;
                    }
                } else {
                    self.emit_define_parts(
                        system,
                        options,
                        &name,
                        &[&self.text[ls..le], b"-", &self.text[rs..re]],
                    )?;
                }
            }
            Expr::AddrOffset {
                offset: 0,
                sec: (ss, se),
            } => {
                self.emit_define_parts(system, options, &name, &[b"__start_", &self.text[ss..se]])?;
            }
            Expr::Sizeof { sec: (ss, se) } => {
                self.emit_define_parts(
                    system,
                    options,
                    &name,
                    &[b"__stop_", &self.text[ss..se], b"-__start_", &self.text[ss..se]],
                )?;
            }
            Expr::Align(_) => {
                if inside && let Some((os, oe)) = cur_out {
                    self.emit_define_parts(
                        system,
                        options,
                        &name,
                        &[b"__stop_", &self.names[os..oe]],
                    )?;
                }
            }
            Expr::AddrOffset { .. } | Expr::SizeofHeaders | Expr::Complex => {}
        }
        Ok(())
    }

    pub(super) fn emit_define_num(
        &self,
        system: &mut System,
        options: &mut Options,
        name: &Token,
        value: u64,
    ) -> Result<(), Unsupported> {
        let sym = &self.text[name.start..name.end];
        if options.entry(system, DEFINE, sym, value, b"", true).is_err() {
            return Err(self.unsupported(b"a table window failed", name));
        }
        Ok(())
    }

    pub(super) fn emit_define_parts(
        &self,
        system: &mut System,
        options: &mut Options,
        name: &Token,
        parts: &[&[u8]],
    ) -> Result<(), Unsupported> {
        let sym = &self.text[name.start..name.end];
        let mut val = [0u8; NAME];
        let n = join_parts(parts, &mut val);
        if options
            .entry(system, DEFINE, sym, 0, &val[..n], false)
            .is_err()
        {
            return Err(self.unsupported(b"a table window failed", name));
        }
        Ok(())
    }

    pub(super) fn emit_define_slice(
        &self,
        system: &mut System,
        options: &mut Options,
        sym: &[u8],
        parts: &[&[u8]],
        at: &Token,
    ) -> Result<(), Unsupported> {
        let mut val = [0u8; NAME];
        let n = join_parts(parts, &mut val);
        if options
            .entry(system, DEFINE, sym, 0, &val[..n], false)
            .is_err()
        {
            return Err(self.unsupported(b"a table window failed", at));
        }
        Ok(())
    }

    pub(super) fn emit_discard(
        &self,
        system: &mut System,
        options: &mut Options,
        pattern: &[u8],
        at: &Token,
    ) -> Result<(), Unsupported> {
        if pattern.is_empty() || pattern.len() > NAME {
            return Ok(());
        }
        if options.entry(system, DISCARD, pattern, 0, b"", true).is_err() {
            return Err(self.unsupported(b"a table window failed", at));
        }
        Ok(())
    }

    pub(super) fn emit_group(
        &self,
        system: &mut System,
        options: &mut Options,
        out: (usize, usize),
        pattern: &[u8],
        at: &Token,
    ) -> Result<(), Unsupported> {
        let out_name = &self.names[out.0..out.1];
        if default_group(out_name, pattern) {
            return Ok(());
        }
        if pattern.is_empty() || out_name.is_empty() || pattern.len() > NAME || out_name.len() > NAME
        {
            return Ok(());
        }
        if options
            .entry(system, GROUP, pattern, 0, out_name, false)
            .is_err()
        {
            return Err(self.unsupported(b"a table window failed", at));
        }
        Ok(())
    }

    pub(super) fn emit_input(
        &self,
        system: &mut System,
        options: &mut Options,
        raw: &[u8],
        at: &Token,
    ) -> Result<(), Unsupported> {
        let mut resolved = [0u8; PATH];
        let len = self.resolve_input_path(system, raw, &mut resolved);
        let path = if len > 0 { &resolved[..len] } else { raw };
        if options.add_input(system, path, false).is_none() {
            return Err(self.unsupported(b"a table window failed", at));
        }
        Ok(())
    }

    pub(super) fn emit_keep(
        &self,
        system: &mut System,
        options: &mut Options,
        pattern: &[u8],
        at: &Token,
    ) -> Result<(), Unsupported> {
        if pattern.is_empty() {
            return Ok(());
        }
        if options.entry(system, KEEP, pattern, 0, b"", true).is_err() {
            return Err(self.unsupported(b"a table window failed", at));
        }
        Ok(())
    }

    pub(super) fn emit_load_address(
        &self,
        system: &mut System,
        options: &mut Options,
        sec: (usize, usize),
        addr: u64,
        at: &Token,
    ) -> Result<(), Unsupported> {
        if options
            .entry(system, LOAD, &self.names[sec.0..sec.1], addr, b"", true)
            .is_err()
        {
            return Err(self.unsupported(b"a table window failed", at));
        }
        Ok(())
    }

    pub(super) fn emit_min_size(
        &self,
        system: &mut System,
        options: &mut Options,
        sec: (usize, usize),
        size: u64,
        at: &Token,
    ) -> Result<(), Unsupported> {
        if options
            .entry(system, MIN_SIZE, &self.names[sec.0..sec.1], size, b"", true)
            .is_err()
        {
            return Err(self.unsupported(b"a table window failed", at));
        }
        Ok(())
    }

    pub(super) fn emit_order(
        &self,
        system: &mut System,
        options: &mut Options,
        at: &Token,
    ) -> Result<(), Unsupported> {
        if self.order_count == 0 {
            return Ok(());
        }
        let max_pass = self.region_count as i32;
        let mut p_idx = 0i32;
        while p_idx <= max_pass {
            let pass = if p_idx < max_pass { p_idx } else { -1 };
            let mut last_in_pass = usize::MAX;
            if pass == 0 {
                let mut j = 0;
                while j < self.order_count {
                    if self.order[j].2 == 0 {
                        last_in_pass = j;
                    }
                    j += 1;
                }
            }
            let mut k = 0;
            while k < self.order_count {
                let (s, e, r) = self.order[k];
                if r == pass {
                    if pass == 0 && k == last_in_pass {
                        let synth: [&[u8]; 2] = [b".got", b"__cap_relocs"];
                        let mut si = 0;
                        while si < synth.len() {
                            if options.entry(system, ORDER, synth[si], 0, b"", true).is_err() {
                                return Err(self.unsupported(b"a table window failed", at));
                            }
                            si += 1;
                        }
                    }
                    if options
                        .entry(system, ORDER, &self.names[s..e], 0, b"", true)
                        .is_err()
                    {
                        return Err(self.unsupported(b"a table window failed", at));
                    }
                }
                k += 1;
            }
            p_idx += 1;
        }
        Ok(())
    }

    pub(super) fn emit_section_start(
        &self,
        system: &mut System,
        options: &mut Options,
        sec: (usize, usize),
        addr: u64,
        at: &Token,
    ) -> Result<(), Unsupported> {
        if options
            .entry(
                system,
                SECTION_START,
                &self.names[sec.0..sec.1],
                addr,
                b"",
                true,
            )
            .is_err()
        {
            return Err(self.unsupported(b"a table window failed", at));
        }
        Ok(())
    }

    pub(super) fn emit_sort(
        &self,
        system: &mut System,
        options: &mut Options,
        pattern: &[u8],
        at: &Token,
    ) -> Result<(), Unsupported> {
        if pattern.is_empty() || pattern.len() > NAME {
            return Ok(());
        }
        if options.entry(system, SORT, pattern, 0, b"", true).is_err() {
            return Err(self.unsupported(b"a table window failed", at));
        }
        Ok(())
    }

    pub(super) fn flush_marks_to_last(
        &mut self,
        system: &mut System,
        options: &mut Options,
        at: &Token,
    ) -> Result<(), Unsupported> {
        if self.mark_count > 0
            && let Some((ls, le)) = self.last_out
        {
            let mut m = 0;
            while m < self.mark_count {
                let (ms, me) = self.marks[m];
                self.emit_define_slice(
                    system,
                    options,
                    &self.text[ms..me],
                    &[b"__stop_", &self.names[ls..le]],
                    at,
                )?;
                m += 1;
            }
            self.mark_count = 0;
        }
        Ok(())
    }

    fn resolve_input_path(&self, system: &mut System, raw: &[u8], out: &mut [u8; PATH]) -> usize {
        if raw.len() >= 2 && raw[0] == b'-' && raw[1] == b'l' {
            let lib = &raw[2..];
            let mut k = 0;
            while k < self.search_dir_count {
                let (ds, de) = self.search_dirs[k];
                let dir = &self.names[ds..de];
                if let Some(n) = try_library_in(system, dir, lib, out) {
                    return n;
                }
                k += 1;
            }
            if self.script_dir_length > 0
                && let Some(n) =
                    try_library_in(system, &self.script_dir[..self.script_dir_length], lib, out)
            {
                return n;
            }
            return 0;
        }
        if file_exists(system, raw) {
            let n = if raw.len() > PATH { PATH } else { raw.len() };
            out[..n].copy_from_slice(&raw[..n]);
            return n;
        }
        if self.script_dir_length > 0 {
            let dir = &self.script_dir[..self.script_dir_length];
            if let Some(n) = concat(&[dir, b"/", raw], out)
                && file_exists(system, &out[..n])
            {
                return n;
            }
        }
        let mut k = 0;
        while k < self.search_dir_count {
            let (ds, de) = self.search_dirs[k];
            let dir = &self.names[ds..de];
            if let Some(n) = concat(&[dir, b"/", raw], out)
                && file_exists(system, &out[..n])
            {
                return n;
            }
            k += 1;
        }
        0
    }
}

fn default_group(out: &[u8], pattern: &[u8]) -> bool {
    if pattern == out {
        return true;
    }
    if pattern.len() == out.len() + 2
        && &pattern[..out.len()] == out
        && pattern[out.len()] == b'.'
        && pattern[out.len() + 1] == b'*'
    {
        return true;
    }
    false
}

fn file_exists(system: &mut System, path: &[u8]) -> bool {
    if let Ok(f) = system.open(path, Access::Read) {
        system.close(f);
        return true;
    }
    false
}

fn format_num(v: u64, out: &mut [u8; 32]) -> usize {
    if v >= 0x10000 {
        out[0] = b'0';
        out[1] = b'x';
        let mut tmp = [0u8; 16];
        let mut n = 0;
        let mut x = v;
        while x > 0 {
            let d = (x & 0xf) as u8;
            tmp[n] = if d < 10 { b'0' + d } else { b'a' + (d - 10) };
            x >>= 4;
            n += 1;
        }
        let mut i = 0;
        while i < n {
            out[2 + i] = tmp[n - 1 - i];
            i += 1;
        }
        2 + n
    } else {
        decimal(v, out)
    }
}

fn join_parts(parts: &[&[u8]], out: &mut [u8]) -> usize {
    let mut n = 0usize;
    let mut k = 0usize;
    while k < parts.len() {
        let p = parts[k];
        let mut i = 0usize;
        while i < p.len() && n < out.len() {
            out[n] = p[i];
            n += 1;
            i += 1;
        }
        k += 1;
    }
    n
}

fn try_library_in(
    system: &mut System,
    dir: &[u8],
    lib: &[u8],
    out: &mut [u8; PATH],
) -> Option<usize> {
    if !lib.is_empty() && lib[0] == b':' {
        if let Some(n) = concat(&[dir, b"/", &lib[1..]], out)
            && file_exists(system, &out[..n])
        {
            return Some(n);
        }
        return None;
    }
    if let Some(n) = concat(&[dir, b"/lib", lib, b".a"], out)
        && file_exists(system, &out[..n])
    {
        return Some(n);
    }
    if let Some(n) = concat(&[dir, b"/lib", lib, b".so"], out)
        && file_exists(system, &out[..n])
    {
        return Some(n);
    }
    None
}
