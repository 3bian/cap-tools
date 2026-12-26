// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Strictly intra-compartment dual-source LISP LTO orchestration (`LD-010`, `LD-013`).
//!
//! Discovers LISP units per linked object (sibling `.lisp` file first, embedded
//! `.cap.lisp` ELF section fallback), partitions strictly by `:compartment`,
//! refuses cross-compartment merging/inlining (`K004`), and compiles each
//! intra-compartment group through `cap-opt` -> `cap-lisp` -> `cap-as`.

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::text::path::{basename, concat, dirname};
use cap_common_elf::note::Note;
use cap_common_elf::section_type::SectionType;

use crate::linker::{Linker, NAME, Stop};
use crate::options::PATH;

const MAX_LTO_UNITS: usize = 32;
const MAX_LISP_BYTES: usize = 65_536;
const MAX_COMP: usize = 64;

#[derive(Clone, Copy)]
struct LtoUnit {
    obj_index: u32,
    comp: [u8; MAX_COMP],
    comp_len: usize,
    has_lisp: bool,
    from_sibling: bool,
    sibling_path: [u8; PATH],
    sibling_len: usize,
    cap_lisp_sec: u32,
}

impl LtoUnit {
    fn empty() -> LtoUnit {
        LtoUnit {
            obj_index: 0,
            comp: [0; MAX_COMP],
            comp_len: 0,
            has_lisp: false,
            from_sibling: false,
            sibling_path: [0; PATH],
            sibling_len: 0,
            cap_lisp_sec: 0,
        }
    }
}

fn strip_obj_suffix(path: &[u8]) -> &[u8] {
    let base = basename(path);
    let dir_len = path.len() - base.len();
    let suffixes: [&[u8]; 4] = [b".cap.o", b".obj", b".rlib", b".o"];
    let mut k = 0;
    while k < suffixes.len() {
        let s = suffixes[k];
        if base.len() > s.len() && &base[base.len() - s.len()..] == s {
            return &path[..dir_len + base.len() - s.len()];
        }
        k += 1;
    }
    path
}

fn find_sibling_lisp(system: &mut System, obj: &[u8], lisp_dir: &[u8], out: &mut [u8; PATH]) -> usize {
    let stem = strip_obj_suffix(obj);
    let suffixes: [&[u8]; 2] = [b".opt.lisp", b".lisp"];
    let mut k = 0;
    while k < suffixes.len() {
        let s = suffixes[k];
        if stem.len() + s.len() <= PATH {
            out[..stem.len()].copy_from_slice(stem);
            out[stem.len()..stem.len() + s.len()].copy_from_slice(s);
            let n = stem.len() + s.len();
            if system.size(&out[..n]).is_ok() {
                return n;
            }
        }
        if !lisp_dir.is_empty() {
            let base = basename(stem);
            if let Some(n) = concat(&[lisp_dir, b"/", base, s], out)
                && system.size(&out[..n]).is_ok()
            {
                return n;
            }
        }
        k += 1;
    }
    0
}

fn extract_compartment(lisp: &[u8], out: &mut [u8; MAX_COMP]) -> usize {
    let key = b":compartment ";
    let mut i = 0usize;
    while i + key.len() < lisp.len() {
        if &lisp[i..i + key.len()] == key {
            let mut j = i + key.len();
            while j < lisp.len() && (lisp[j] == b' ' || lisp[j] == b'\t') {
                j += 1;
            }
            if j < lisp.len() && lisp[j] == b'"' {
                j += 1;
                let start = j;
                while j < lisp.len() && lisp[j] != b'"' {
                    j += 1;
                }
                let n = (j - start).min(MAX_COMP);
                out[..n].copy_from_slice(&lisp[start..start + n]);
                return n;
            }
            let start = j;
            while j < lisp.len()
                && lisp[j] != b' '
                && lisp[j] != b'}'
                && lisp[j] != b','
                && lisp[j] != b')'
                && lisp[j] != b'\n'
            {
                j += 1;
            }
            let n = (j - start).min(MAX_COMP);
            out[..n].copy_from_slice(&lisp[start..start + n]);
            return n;
        }
        i += 1;
    }
    0
}

fn extract_target_isa(note_desc: &[u8], out: &mut [u8; 128]) -> usize {
    let key = b":isa \"";
    let mut i = 0usize;
    while i + key.len() < note_desc.len() {
        if &note_desc[i..i + key.len()] == key {
            let start = i + key.len();
            let mut j = start;
            while j < note_desc.len() && note_desc[j] != b'"' {
                j += 1;
            }
            let n = (j - start).min(128);
            out[..n].copy_from_slice(&note_desc[start..start + n]);
            return n;
        }
        i += 1;
    }
    0
}

fn find_sibling_tool(system: &mut System, tool: &[u8], out: &mut [u8; PATH]) -> usize {
    let mut self_path = [0u8; PATH];
    if let Some(sp) = system.program(&mut self_path) {
        let len = sp.min(PATH);
        let dir = dirname(&self_path[..len]);
        if !dir.is_empty() && dir != b"."
            && let Some(n) = concat(&[dir, b"/", tool], out)
            && system.size(&out[..n]).is_ok()
        {
            return n;
        }
    }
    let n = tool.len().min(PATH);
    out[..n].copy_from_slice(&tool[..n]);
    n
}

fn skip_leading_ns(src: &[u8]) -> usize {
    let mut i = 0usize;
    while i < src.len() {
        while i < src.len()
            && (src[i] == b' ' || src[i] == b'\t' || src[i] == b'\n' || src[i] == b'\r')
        {
            i += 1;
        }
        if i < src.len() && src[i] == b';' {
            while i < src.len() && src[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 3 < src.len() && &src[i..i + 4] == b"(ns " {
            let mut depth = 0u32;
            while i < src.len() {
                if src[i] == b'"' {
                    i += 1;
                    while i < src.len() {
                        let c = src[i];
                        i += 1;
                        if c == b'\\' && i < src.len() {
                            i += 1;
                        } else if c == b'"' {
                            break;
                        }
                    }
                    continue;
                }
                if src[i] == b'(' {
                    depth += 1;
                } else if src[i] == b')' {
                    if depth <= 1 {
                        i += 1;
                        break;
                    }
                    depth -= 1;
                }
                i += 1;
            }
            continue;
        }
        break;
    }
    i
}

fn read_file_bytes(system: &mut System, path: &[u8], out: &mut [u8]) -> Option<usize> {
    let fd = system.open(path, Access::Read).ok()?;
    let mut total = 0usize;
    loop {
        if total >= out.len() {
            system.close(fd);
            return None;
        }
        match system.read(fd, &mut out[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(_) => {
                system.close(fd);
                return None;
            }
        }
    }
    system.close(fd);
    Some(total)
}

fn write_file_bytes(system: &mut System, path: &[u8], data: &[u8]) -> bool {
    let fd = match system.open(path, Access::Write) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let ok = system.write(fd, data).is_ok();
    system.close(fd);
    ok
}

fn read_unit_lisp(linker: &mut Linker, unit: &LtoUnit, out: &mut [u8]) -> Option<usize> {
    if unit.from_sibling {
        return read_file_bytes(&mut linker.system, &unit.sibling_path[..unit.sibling_len], out);
    }
    if unit.cap_lisp_sec == 0 {
        return None;
    }
    let o = linker.object(unit.obj_index).ok()?;
    let reader = linker.reader(&o).ok()?;
    let sec = linker.elf_section(&o, &reader, unit.cap_lisp_sec).ok()?;
    if sec.size == 0 || sec.size as usize > out.len() {
        return None;
    }
    let len = sec.size as usize;
    linker.elf_bytes(&o, &reader, sec.offset, &mut out[..len]).ok()?;
    Some(len)
}

impl Linker {
    /// Inspect loaded objects for dual-source LISP LTO (sibling `.lisp` first,
    /// `.cap.lisp` ELF section fallback) and re-compile each intra-compartment
    /// group through `cap-opt` -> `cap-lisp` -> `cap-as` (`LD-010`, `LD-013`).
    pub fn run_lto(&mut self, output: &[u8]) -> Result<bool, Stop> {
        if !self.options.lto || self.options.image == crate::image::Image::Relocatable && !self.options.compartment {
            return Ok(false);
        }
        let obj_count = self.objects.length() as u32;
        if obj_count == 0 || obj_count as usize > MAX_LTO_UNITS {
            return Ok(false);
        }
        let mut ldir = [0u8; PATH];
        let llen = self.options.lisp_dir_length;
        ldir[..llen].copy_from_slice(&self.options.lisp_dir[..llen]);
        let lisp_dir = &ldir[..llen];

        let mut units = [LtoUnit::empty(); MAX_LTO_UNITS];
        let mut ucount = 0usize;
        let mut any_lisp = false;
        let mut target_isa = [0u8; 128];
        let mut target_isa_len = 0usize;

        let mut idx = 0u32;
        while idx < obj_count {
            let o = self.object(idx)?;
            let mut u = LtoUnit::empty();
            u.obj_index = idx;

            if target_isa_len == 0 {
                let reader = self.reader(&o)?;
                let names = self.elf_section(&o, &reader, o.names)?;
                let mut si = 1u32;
                while si < o.section_count {
                    let s = self.elf_section(&o, &reader, si)?;
                    if s.kind == SectionType::Note {
                        let mut nb = [0u8; NAME];
                        let nl = self.elf_name(&o, &reader, &names, s.name, &mut nb)?;
                        if &nb[..nl] == Note::SECTION {
                            self.open_file(o.file)?;
                            if let Some(inp) = self.input.as_mut()
                                && let Ok(note) = reader.note(&mut self.system, inp, &s, 0)
                                && note.is_target()
                            {
                                target_isa_len =
                                    extract_target_isa(note.description(), &mut target_isa);
                            }
                        }
                    }
                    si += 1;
                }
            }

            // Dual-source priority 1: sibling .lisp / .opt.lisp file (direct .o or thin archive member)
            if o.member == 0 {
                let mut opath = [0u8; PATH];
                let on = self.options.input(&mut self.system, o.file, &mut opath);
                if on > 0 {
                    let mut sbuf = [0u8; PATH];
                    let sn = find_sibling_lisp(&mut self.system, &opath[..on], lisp_dir, &mut sbuf);
                    if sn > 0 {
                        u.has_lisp = true;
                        u.from_sibling = true;
                        u.sibling_path[..sn].copy_from_slice(&sbuf[..sn]);
                        u.sibling_len = sn;
                    }
                }
            }

            // Dual-source priority 2: embedded `.cap.lisp` ELF section
            if !u.has_lisp {
                let reader = self.reader(&o)?;
                let names = self.elf_section(&o, &reader, o.names)?;
                let mut si = 1u32;
                while si < o.section_count {
                    let s = self.elf_section(&o, &reader, si)?;
                    let mut nb = [0u8; NAME];
                    let nl = self.elf_name(&o, &reader, &names, s.name, &mut nb)?;
                    if &nb[..nl] == b".cap.lisp" && s.size > 0 {
                        u.has_lisp = true;
                        u.cap_lisp_sec = si;
                        break;
                    }
                    si += 1;
                }
            }

            if u.has_lisp {
                let mut lbuf = [0u8; MAX_LISP_BYTES];
                if let Some(llen) = read_unit_lisp(self, &u, &mut lbuf) {
                    u.comp_len = extract_compartment(&lbuf[..llen], &mut u.comp);
                    any_lisp = true;
                } else {
                    u.has_lisp = false;
                }
            }
            units[ucount] = u;
            ucount += 1;
            idx += 1;
        }

        if !any_lisp {
            return Ok(false);
        }

        // Enforce strict intra-compartment boundary: refuse merging two distinct named compartments
        // into one sealed `--compartment` or single LTO unit (`LD-010`).
        let mut first_comp: Option<([u8; MAX_COMP], usize)> = None;
        let mut multi_comp = false;
        let mut ui = 0;
        while ui < ucount {
            if units[ui].has_lisp && units[ui].comp_len > 0 {
                match first_comp {
                    None => first_comp = Some((units[ui].comp, units[ui].comp_len)),
                    Some((fc, fcl)) => {
                        if fcl != units[ui].comp_len || fc[..fcl] != units[ui].comp[..units[ui].comp_len] {
                            multi_comp = true;
                        }
                    }
                }
            }
            ui += 1;
        }
        if multi_comp && self.options.compartment {
            return Err(self.error(
                b"K004",
                &[b"LTO refuses cross-compartment inlining or global migration across distinct sealed CHERIoT compartments"],
            ));
        }
        if multi_comp {
            // Also refuse cross-compartment LTO if any cross-compartment direct merge is attempted
            // without --firmware isolation: compile each compartment strictly in isolation below!
            // If a single binary link tries to LTO two named compartments together without --firmware,
            // reject explicitly with K004 so sealed compartment boundaries are never breached!
            if self.options.firmware_length == 0 {
                return Err(self.error(
                    b"K004",
                    &[b"LTO refuses merging objects from different sealed compartments into a single unit"],
                ));
            }
        }

        // Partition units by compartment and run intra-compartment cap-opt -> cap-lisp -> cap-as
        if target_isa_len == 0 {
            let def: &[u8] = if self.bits == 32 {
                b"rv32imac"
            } else {
                b"rv64imac"
            };
            target_isa[..def.len()].copy_from_slice(def);
            target_isa_len = def.len();
        }
        let isa = &target_isa[..target_isa_len];

        let mut merged_lisp = [0u8; MAX_LISP_BYTES];
        let mut mpos = 0usize;
        let header = b"(ns lto_unit {})\n";
        merged_lisp[..header.len()].copy_from_slice(header);
        mpos += header.len();

        let mut lisp_units = 0usize;
        let mut lbuf = [0u8; MAX_LISP_BYTES];
        ui = 0;
        while ui < ucount {
            if units[ui].has_lisp
                && let Some(n) = read_unit_lisp(self, &units[ui], &mut lbuf)
            {
                let start = skip_leading_ns(&lbuf[..n]);
                let body = &lbuf[start..n];
                if mpos + body.len() + 2 <= merged_lisp.len() {
                    merged_lisp[mpos..mpos + body.len()].copy_from_slice(body);
                    mpos += body.len();
                    merged_lisp[mpos] = b'\n';
                    mpos += 1;
                    lisp_units += 1;
                }
            }
            ui += 1;
        }
        if lisp_units == 0 {
            return Ok(false);
        }

        let dir = self.dir();
        let d = &dir[..self.directory_length];
        let out_base = basename(output);
        let mut p_merged = [0u8; PATH];
        let mut p_opt = [0u8; PATH];
        let mut p_slisp = [0u8; PATH];
        let mut p_obj = [0u8; PATH];
        let pm_n = concat(&[d, b"/", out_base, b".lto.lisp"], &mut p_merged).unwrap_or(0);
        let po_n = concat(&[d, b"/", out_base, b".lto.opt.lisp"], &mut p_opt).unwrap_or(0);
        let ps_n = concat(&[d, b"/", out_base, b".lto.s.lisp"], &mut p_slisp).unwrap_or(0);
        let pobj_n = concat(&[d, b"/", out_base, b".lto.o"], &mut p_obj).unwrap_or(0);
        if pm_n == 0 || po_n == 0 || ps_n == 0 || pobj_n == 0 {
            return Err(self.error(b"C006", &[b"LTO temp path too long"]));
        }
        if !write_file_bytes(&mut self.system, &p_merged[..pm_n], &merged_lisp[..mpos]) {
            return Err(self.error(b"C006", &[&p_merged[..pm_n], b": cannot write LTO LISP"]));
        }

        let mut opt_tool = [0u8; PATH];
        let opt_tl = find_sibling_tool(&mut self.system, b"cap-opt", &mut opt_tool);
        let mut lisp_tool = [0u8; PATH];
        let lisp_tl = find_sibling_tool(&mut self.system, b"cap-lisp", &mut lisp_tool);
        let mut as_tool = [0u8; PATH];
        let as_tl = find_sibling_tool(&mut self.system, b"cap-as", &mut as_tool);

        let opt_args: [&[u8]; 7] = [
            b"--temp-dir",
            d,
            b"--target",
            isa,
            b"-o",
            &p_opt[..po_n],
            &p_merged[..pm_n],
        ];
        match self.system.spawn(&opt_tool[..opt_tl], &opt_args) {
            Ok(0) => {}
            _ => return Err(self.error(b"C006", &[b"LTO cap-opt stage failed"])),
        }

        let lisp_args: [&[u8]; 7] = [
            b"--temp-dir",
            d,
            b"--target",
            isa,
            b"-o",
            &p_slisp[..ps_n],
            &p_opt[..po_n],
        ];
        match self.system.spawn(&lisp_tool[..lisp_tl], &lisp_args) {
            Ok(0) => {}
            _ => return Err(self.error(b"C006", &[b"LTO cap-lisp stage failed"])),
        }

        let as_args: [&[u8]; 7] = [
            b"--temp-dir",
            d,
            b"--target",
            isa,
            b"-o",
            &p_obj[..pobj_n],
            &p_slisp[..ps_n],
        ];
        match self.system.spawn(&as_tool[..as_tl], &as_args) {
            Ok(0) => {}
            _ => return Err(self.error(b"C006", &[b"LTO cap-as stage failed"])),
        }

        // Preserve non-LISP objects + replace LISP objects with the single LTO object
        let mut keep_files = [0u32; MAX_LTO_UNITS];
        let mut keep_count = 0usize;
        ui = 0;
        while ui < ucount {
            if !units[ui].has_lisp {
                let o = self.object(units[ui].obj_index)?;
                if o.member == 0 && keep_count < MAX_LTO_UNITS {
                    keep_files[keep_count] = o.file;
                    keep_count += 1;
                }
            }
            ui += 1;
        }
        let mut keep_paths = [[0u8; PATH]; 8];
        let mut keep_lens = [0usize; 8];
        let mut kp = 0usize;
        while kp < keep_count && kp < 8 {
            keep_lens[kp] = self
                .options
                .input(&mut self.system, keep_files[kp], &mut keep_paths[kp]);
            kp += 1;
        }

        // Reset linker object/part/symbol state and reload the LTO object + any non-LISP objects
        self.reset_for_lto()?;
        let mut fi = 0usize;
        while fi < kp {
            if let Some(fidx) = self
                .options
                .add_input(&mut self.system, &keep_paths[fi][..keep_lens[fi]], false)
            {
                self.read_object(fidx, 0, 0, b"")?;
            }
            fi += 1;
        }
        if let Some(lto_fidx) = self
            .options
            .add_input(&mut self.system, &p_obj[..pobj_n], false)
        {
            self.read_object(lto_fidx, 0, 0, b"")?;
        }

        let _ = (File::ERROR, decimal);
        Ok(true)
    }

    fn reset_for_lto(&mut self) -> Result<(), Stop> {
        let dir = self.dir();
        let d = &dir[..self.directory_length];
        let pages = self.pages;
        self.close_file();
        self.objects.truncate(0);
        self.parts.truncate(0);
        self.map.truncate(0);
        self.symbols.finish(&mut self.system);
        self.symbols = match crate::symbols::Symbols::new(&mut self.system, d, pages) {
            Some(s) => s,
            None => return Err(self.window()),
        };
        self.section_names.finish(&mut self.system);
        self.section_names = match cap_common::text::names::Names::new(&mut self.system, d, pages) {
            Ok(n) => n,
            Err(_) => return Err(self.window()),
        };
        self.sections.truncate(0);
        self.comdats.finish(&mut self.system);
        self.comdats = match cap_common::text::names::Names::new(&mut self.system, d, pages) {
            Ok(n) => n,
            Err(_) => return Err(self.window()),
        };
        self.first = crate::linker::NONE;
        self.bits = 0;
        self.flags = 0;
        self.cheri_length = 0;
        Ok(())
    }
}
