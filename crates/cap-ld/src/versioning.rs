// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::path::basename;
use cap_common::window::arena::{Arena, BytePool};
use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::version::Version;
use crate::image::Image;
use crate::linker::{Linker, NAME, Stop};
use crate::output::Sink;
use crate::placement::ALIAS;
use crate::section::{GNU_VERDEF, GNU_VERNEED, GNU_VERSYM, Section};
use crate::symbols::{DYNAMIC, LINKER, UNDEFINED};
use crate::version_script::VersionScript;

const SHARED_REC: usize = 20;
const VERDEF_REC: usize = 32;
const VERNEED_REC: usize = 32;

pub struct Versioning {
    pub active: bool,
    pub base_dynstr: u32,
    pub base_hash: u32,
    pub next_def_ndx: u16,
    pub next_need_ndx: u16,
    pub pool: Option<BytePool>,
    pub script: VersionScript,
    pub shared_syms: Option<Arena>,
    pub soname_dynstr: u32,
    pub verdef_count: u32,
    pub verdef_size: u64,
    pub verdefs: Option<Arena>,
    pub verneed_file_count: u32,
    pub verneed_size: u64,
    pub verneeds: Option<Arena>,
}

impl Linker {
    pub fn apply_versioning(&mut self) -> Result<(), Stop> {
        if self.options.version_script_length > 0 {
            let mut path = [0u8; crate::options::PATH];
            let plen = self.options.version_script_length;
            path[..plen].copy_from_slice(&self.options.version_script[..plen]);
            let mut script = VersionScript::new();
            if let Err(msg) = script.load(&mut self.system, &path[..plen]) {
                script.finish();
                return Err(self.error(b"C006", &[&path[..plen], b": ", msg]));
            }
            self.versioning.script.finish();
            self.versioning.script = script;
        }

        // Register all named version nodes from the version script so even empty inheritance nodes
        // appear in .gnu.version_d.
        let ncount = self.versioning.script.node_count();
        let mut ni = 0;
        while ni < ncount {
            let mut nbuf = [0u8; 256];
            let mut pbuf = [0u8; 256];
            let (nl, pl, _) = self.versioning.script.node_info(ni, &mut nbuf, &mut pbuf);
            if nl > 0 {
                let _ = self.versioning.register_verdef(&nbuf[..nl], &pbuf[..pl]);
                self.versioning.active = true;
            }
            ni += 1;
        }

        // Pass 1: resolve unversioned undefined references to default `foo@@VER` definitions,
        // and register version defs for `.symver` definitions.
        let count = self.symbols.length();
        let mut id = 0u32;
        while id < count {
            let mut g = self.global(id)?;
            let mut nbuf = [0u8; NAME];
            let nlen = self.symbols.name(&mut self.system, id, &mut nbuf);
            if let Some((base, is_default, ver)) = split_symver(&nbuf[..nlen]) {
                if g.defined() && g.def != LINKER {
                    let ndx = self.versioning.register_verdef(ver, b"");
                    g.versym = if is_default {
                        ndx
                    } else {
                        ndx | Version::NDX_HIDDEN
                    };
                    self.versioning.active = true;
                    self.set_global(id, &g)?;
                    if is_default
                        && let Some(base_id) = self.symbols.find(&mut self.system, base)
                        && base_id != id
                    {
                        let mut bg = self.global(base_id)?;
                        if bg.def == UNDEFINED {
                            bg.def = LINKER;
                            bg.at = ALIAS;
                            bg.section = id;
                            bg.value = 0;
                            bg.binding = g.binding;
                            bg.visibility = 2;
                            self.set_global(base_id, &bg)?;
                        }
                    }
                } else if !g.defined() && !ver.is_empty() {
                    self.versioning.active = true;
                }
            } else if g.defined() && g.def != LINKER && self.versioning.script.is_loaded() {
                if let Some((is_local, ndx)) = self.versioning.script.match_symbol(&nbuf[..nlen]) {
                    if is_local {
                        g.visibility = 2;
                        g.versym = Version::NDX_LOCAL;
                    } else {
                        g.versym = ndx;
                    }
                    self.set_global(id, &g)?;
                } else if self.versioning.active {
                    g.versym = Version::NDX_GLOBAL;
                    self.set_global(id, &g)?;
                }
            }
            id += 1;
        }

        if self.versioning.has_shared_versions() {
            self.versioning.active = true;
        }
        Ok(())
    }

    pub fn build_version_tables(&mut self) -> Result<(), Stop> {
        if !self.has_dynamic() {
            return Ok(());
        }
        if self.options.soname_length > 0 {
            let mut sbuf = [0u8; crate::options::NAME];
            let slen = self.options.soname_length;
            sbuf[..slen].copy_from_slice(&self.options.soname[..slen]);
            let at = match self.layout.dynstr_table.add(&mut self.system, &sbuf[..slen]) {
                Ok(at) => at,
                Err(e) => return Err(self.failed(e, b".dynstr")),
            };
            self.versioning.soname_dynstr = at;
        }
        if !self.versioning.active {
            return Ok(());
        }

        // First assign verneed indices starting strictly after all verdef indices.
        self.versioning.next_need_ndx = self.versioning.next_def_ndx;

        let count = self.symbols.length();
        let mut id = 0u32;
        while id < count {
            let mut g = self.global(id)?;
            if g.flags & DYNAMIC != 0 {
                if !g.defined() {
                    let mut nbuf = [0u8; NAME];
                    let nlen = self.symbols.name(&mut self.system, id, &mut nbuf);
                    if let Some((_, _, ver)) = split_symver(&nbuf[..nlen]) {
                        let mut fbuf = [0u8; 128];
                        let flen = if self.layout.needed_count > 0 {
                            let l = self.layout.needed_lengths[0] as usize;
                            fbuf[..l].copy_from_slice(&self.layout.needed_names[0][..l]);
                            l
                        } else {
                            let d = b"libc.so.6";
                            fbuf[..d.len()].copy_from_slice(d);
                            d.len()
                        };
                        let ndx = self.versioning.register_verneed(&fbuf[..flen], ver);
                        g.versym = ndx;
                        self.set_global(id, &g)?;
                    } else {
                        let mut fbuf = [0u8; 128];
                        let mut vbuf = [0u8; 128];
                        if let Some((fl, vl)) =
                            self.versioning.find_shared_sym(id, &mut fbuf, &mut vbuf)
                        {
                            let ndx = self.versioning.register_verneed(&fbuf[..fl], &vbuf[..vl]);
                            g.versym = ndx;
                            self.set_global(id, &g)?;
                        } else {
                            g.versym = Version::NDX_LOCAL;
                            self.set_global(id, &g)?;
                        }
                    }
                } else if g.versym == 0 {
                    g.versym = Version::NDX_GLOBAL;
                    self.set_global(id, &g)?;
                }
            }
            id += 1;
        }

        // Compute verdef section size and intern all verdef strings into .dynstr.
        let vd_named = self.versioning.verdef_named_count();
        if vd_named > 0 && self.options.image == Image::Shared {
            let mut base_name = [0u8; crate::options::NAME];
            let base_len = if self.options.soname_length > 0 {
                let l = self.options.soname_length;
                base_name[..l].copy_from_slice(&self.options.soname[..l]);
                l
            } else {
                let out_slice = &self.options.output[..self.options.output_length];
                let b = basename(out_slice);
                let l = if b.len() > base_name.len() {
                    base_name.len()
                } else {
                    b.len()
                };
                base_name[..l].copy_from_slice(&b[..l]);
                l
            };
            self.versioning.base_dynstr = match self
                .layout
                .dynstr_table
                .add(&mut self.system, &base_name[..base_len])
            {
                Ok(at) => at,
                Err(e) => return Err(self.failed(e, b".dynstr")),
            };
            self.versioning.base_hash = Version::hash(&base_name[..base_len]);

            let mut total_bytes = (Version::VERDEF_SIZE + Version::VERDAUX_SIZE) as u64;
            let mut i = 0;
            while i < vd_named {
                let mut rec = [0u8; VERDEF_REC];
                if let Some(a) = self.versioning.verdefs
                    && a.get(i, &mut rec)
                {
                    let noff = Field::get32(&rec, 0) as usize;
                    let nlen = Field::get32(&rec, 4) as usize;
                    let poff = Field::get32(&rec, 8) as usize;
                    let plen = Field::get32(&rec, 12) as usize;
                    let mut nbuf = [0u8; 256];
                    let mut pbuf = [0u8; 256];
                    let nl = match self.versioning.pool {
                        Some(p) => p.read(noff, nlen, &mut nbuf),
                        None => 0,
                    };
                    let pl = match self.versioning.pool {
                        Some(p) => p.read(poff, plen, &mut pbuf),
                        None => 0,
                    };
                    let d_name = match self
                        .layout
                        .dynstr_table
                        .add(&mut self.system, &nbuf[..nl])
                    {
                        Ok(at) => at,
                        Err(e) => return Err(self.failed(e, b".dynstr")),
                    };
                    let d_parent = if pl > 0 {
                        match self
                            .layout
                            .dynstr_table
                            .add(&mut self.system, &pbuf[..pl])
                        {
                            Ok(at) => at,
                            Err(e) => return Err(self.failed(e, b".dynstr")),
                        }
                    } else {
                        0
                    };
                    Field::put32(&mut rec, 20, d_name);
                    Field::put32(&mut rec, 24, d_parent);
                    Field::put32(&mut rec, 28, Version::hash(&nbuf[..nl]));
                    let _ = a.set(i, &rec);
                    let cnt = if pl > 0 { 2 } else { 1 };
                    total_bytes += (Version::VERDEF_SIZE + cnt * Version::VERDAUX_SIZE) as u64;
                }
                i += 1;
            }
            self.versioning.verdef_count = (1 + vd_named) as u32;
            self.versioning.verdef_size = total_bytes;
        } else {
            self.versioning.verdef_count = 0;
            self.versioning.verdef_size = 0;
        }

        // Compute verneed section size and intern all verneed file/version strings into .dynstr.
        let vn_entries = self.versioning.verneed_entry_count();
        if vn_entries > 0 {
            let mut file_count = 0u32;
            let mut i = 0;
            while i < vn_entries {
                let mut rec = [0u8; VERNEED_REC];
                if let Some(a) = self.versioning.verneeds
                    && a.get(i, &mut rec)
                {
                    let foff = Field::get32(&rec, 0) as usize;
                    let flen = Field::get32(&rec, 4) as usize;
                    let voff = Field::get32(&rec, 8) as usize;
                    let vlen = Field::get32(&rec, 12) as usize;
                    let mut fbuf = [0u8; 256];
                    let mut vbuf = [0u8; 256];
                    let fl = match self.versioning.pool {
                        Some(p) => p.read(foff, flen, &mut fbuf),
                        None => 0,
                    };
                    let vl = match self.versioning.pool {
                        Some(p) => p.read(voff, vlen, &mut vbuf),
                        None => 0,
                    };
                    let d_file = match self
                        .layout
                        .dynstr_table
                        .add(&mut self.system, &fbuf[..fl])
                    {
                        Ok(at) => at,
                        Err(e) => return Err(self.failed(e, b".dynstr")),
                    };
                    let d_ver = match self
                        .layout
                        .dynstr_table
                        .add(&mut self.system, &vbuf[..vl])
                    {
                        Ok(at) => at,
                        Err(e) => return Err(self.failed(e, b".dynstr")),
                    };
                    Field::put32(&mut rec, 20, d_file);
                    Field::put32(&mut rec, 24, d_ver);
                    Field::put32(&mut rec, 28, Version::hash(&vbuf[..vl]));
                    let _ = a.set(i, &rec);
                    if !self.versioning.seen_verneed_file_before(i, d_file) {
                        file_count += 1;
                    }
                }
                i += 1;
            }
            self.versioning.verneed_file_count = file_count;
            self.versioning.verneed_size = file_count as u64 * Version::VERNEED_SIZE as u64
                + vn_entries as u64 * Version::VERNAUX_SIZE as u64;
        } else {
            self.versioning.verneed_file_count = 0;
            self.versioning.verneed_size = 0;
        }

        // Create and size the GNU versioning output sections only if non-empty.
        let word = (self.bits / 8) as u64;
        let has_any = self.versioning.verdef_count > 0 || self.versioning.verneed_file_count > 0;
        if has_any {
            let mut vs = Section::new(
                SectionType::GnuVersym.number(),
                Flags::ALLOC,
                2,
                GNU_VERSYM,
            );
            vs.entry_size = Version::VERSYM_SIZE as u64;
            vs.size = self.layout.dynsym_count as u64 * Version::VERSYM_SIZE as u64;
            self.layout.versym = self.output_section(b".gnu.version", &vs)?;
        }
        if self.versioning.verdef_count > 0 {
            let mut vd = Section::new(
                SectionType::GnuVerdef.number(),
                Flags::ALLOC,
                word,
                GNU_VERDEF,
            );
            vd.size = self.versioning.verdef_size;
            self.layout.verdef = self.output_section(b".gnu.version_d", &vd)?;
        }
        if self.versioning.verneed_file_count > 0 {
            let mut vn = Section::new(
                SectionType::GnuVerneed.number(),
                Flags::ALLOC,
                word,
                GNU_VERNEED,
            );
            vn.size = self.versioning.verneed_size;
            self.layout.verneed = self.output_section(b".gnu.version_r", &vn)?;
        }
        Ok(())
    }

    pub fn emit_verdef(&mut self, sink: &mut Sink) -> Result<(), Stop> {
        let named = self.versioning.verdef_named_count();
        if self.versioning.verdef_count == 0 || named == 0 {
            return Ok(());
        }
        let mut vd_buf = [0u8; Version::VERDEF_SIZE];
        let mut vda_buf = [0u8; Version::VERDAUX_SIZE];
        let base_next = (Version::VERDEF_SIZE + Version::VERDAUX_SIZE) as u32;
        Version::write_verdef(
            Version::FLG_BASE,
            Version::NDX_GLOBAL,
            1,
            self.versioning.base_hash,
            Version::VERDEF_SIZE as u32,
            base_next,
            &mut vd_buf,
        );
        self.emit_bytes(sink, &vd_buf)?;
        Version::write_verdaux(self.versioning.base_dynstr, 0, &mut vda_buf);
        self.emit_bytes(sink, &vda_buf)?;

        let mut i = 0;
        while i < named {
            let mut rec = [0u8; VERDEF_REC];
            if let Some(a) = self.versioning.verdefs
                && a.get(i, &mut rec)
            {
                let plen = Field::get32(&rec, 12);
                let ndx = Field::get(&rec, 16, 2) as u16;
                let flags = Field::get(&rec, 18, 2) as u16;
                let d_name = Field::get32(&rec, 20);
                let d_parent = Field::get32(&rec, 24);
                let hash = Field::get32(&rec, 28);
                let has_parent = plen > 0 && d_parent != 0;
                let cnt: u16 = if has_parent { 2 } else { 1 };
                let entry_size = (Version::VERDEF_SIZE + cnt as usize * Version::VERDAUX_SIZE) as u32;
                let next = if i + 1 < named { entry_size } else { 0 };
                Version::write_verdef(
                    flags,
                    ndx,
                    cnt,
                    hash,
                    Version::VERDEF_SIZE as u32,
                    next,
                    &mut vd_buf,
                );
                self.emit_bytes(sink, &vd_buf)?;
                let aux_next = if has_parent {
                    Version::VERDAUX_SIZE as u32
                } else {
                    0
                };
                Version::write_verdaux(d_name, aux_next, &mut vda_buf);
                self.emit_bytes(sink, &vda_buf)?;
                if has_parent {
                    Version::write_verdaux(d_parent, 0, &mut vda_buf);
                    self.emit_bytes(sink, &vda_buf)?;
                }
            }
            i += 1;
        }
        Ok(())
    }

    pub fn emit_verneed(&mut self, sink: &mut Sink) -> Result<(), Stop> {
        let total = self.versioning.verneed_entry_count();
        if self.versioning.verneed_file_count == 0 || total == 0 {
            return Ok(());
        }
        let mut vn_buf = [0u8; Version::VERNEED_SIZE];
        let mut vna_buf = [0u8; Version::VERNAUX_SIZE];
        let mut emitted_files = 0u32;
        let mut i = 0;
        while i < total {
            let mut rec = [0u8; VERNEED_REC];
            if let Some(a) = self.versioning.verneeds
                && a.get(i, &mut rec)
            {
                let d_file = Field::get32(&rec, 20);
                if self.versioning.seen_verneed_file_before(i, d_file) {
                    i += 1;
                    continue;
                }
                let mut cnt = 0u16;
                let mut j = i;
                while j < total {
                    let mut rj = [0u8; VERNEED_REC];
                    if a.get(j, &mut rj) && Field::get32(&rj, 20) == d_file {
                        cnt += 1;
                    }
                    j += 1;
                }
                emitted_files += 1;
                let entry_size =
                    (Version::VERNEED_SIZE + cnt as usize * Version::VERNAUX_SIZE) as u32;
                let next = if emitted_files < self.versioning.verneed_file_count {
                    entry_size
                } else {
                    0
                };
                Version::write_verneed(
                    cnt,
                    d_file,
                    Version::VERNEED_SIZE as u32,
                    next,
                    &mut vn_buf,
                );
                self.emit_bytes(sink, &vn_buf)?;
                let mut seen = 0u16;
                j = i;
                while j < total {
                    let mut rj = [0u8; VERNEED_REC];
                    if a.get(j, &mut rj) && Field::get32(&rj, 20) == d_file {
                        seen += 1;
                        let other = Field::get(&rj, 16, 2) as u16;
                        let flags = Field::get(&rj, 18, 2) as u16;
                        let d_ver = Field::get32(&rj, 24);
                        let hash = Field::get32(&rj, 28);
                        let aux_next = if seen < cnt {
                            Version::VERNAUX_SIZE as u32
                        } else {
                            0
                        };
                        Version::write_vernaux(hash, flags, other, d_ver, aux_next, &mut vna_buf);
                        self.emit_bytes(sink, &vna_buf)?;
                    }
                    j += 1;
                }
            }
            i += 1;
        }
        Ok(())
    }

    pub fn emit_versym(&mut self, sink: &mut Sink) -> Result<(), Stop> {
        let mut buf = [0u8; Version::VERSYM_SIZE];
        Version::write_versym(Version::NDX_LOCAL, &mut buf);
        self.emit_bytes(sink, &buf)?;
        let count = self.symbols.length();
        let mut id = 0u32;
        while id < count {
            let g = self.global(id)?;
            id += 1;
            if g.flags & DYNAMIC == 0 {
                continue;
            }
            Version::write_versym(g.versym, &mut buf);
            self.emit_bytes(sink, &buf)?;
        }
        Ok(())
    }
}

impl Versioning {
    fn ensure(&mut self) -> bool {
        if self.verdefs.is_none() {
            self.verdefs = Arena::new(VERDEF_REC, 16);
        }
        if self.verneeds.is_none() {
            self.verneeds = Arena::new(VERNEED_REC, 16);
        }
        if self.shared_syms.is_none() {
            self.shared_syms = Arena::new(SHARED_REC, 32);
        }
        if self.pool.is_none() {
            self.pool = BytePool::new(4096);
        }
        self.verdefs.is_some()
            && self.verneeds.is_some()
            && self.shared_syms.is_some()
            && self.pool.is_some()
    }

    pub fn find_shared_sym(
        &self,
        sym_id: u32,
        file_out: &mut [u8],
        ver_out: &mut [u8],
    ) -> Option<(usize, usize)> {
        let a = self.shared_syms?;
        let p = self.pool?;
        let mut rec = [0u8; SHARED_REC];
        let mut i = 0;
        while i < a.length() {
            if a.get(i, &mut rec) && Field::get32(&rec, 0) == sym_id {
                let foff = Field::get32(&rec, 4) as usize;
                let flen = Field::get32(&rec, 8) as usize;
                let voff = Field::get32(&rec, 12) as usize;
                let vlen = Field::get32(&rec, 16) as usize;
                let fl = p.read(foff, flen, file_out);
                let vl = p.read(voff, vlen, ver_out);
                return Some((fl, vl));
            }
            i += 1;
        }
        None
    }

    pub fn finish(&mut self) {
        self.script.finish();
        if let Some(mut a) = self.verdefs {
            a.free();
            self.verdefs = None;
        }
        if let Some(mut a) = self.verneeds {
            a.free();
            self.verneeds = None;
        }
        if let Some(mut a) = self.shared_syms {
            a.free();
            self.shared_syms = None;
        }
        if let Some(mut p) = self.pool {
            p.free();
            self.pool = None;
        }
    }

    pub fn has_shared_versions(&self) -> bool {
        match self.shared_syms {
            Some(a) => a.length() > 0,
            None => false,
        }
    }

    fn intern(&mut self, bytes: &[u8]) -> usize {
        if bytes.is_empty() {
            return 0;
        }
        match &mut self.pool {
            Some(p) => p.append(bytes).unwrap_or(0),
            None => 0,
        }
    }

    pub fn new() -> Versioning {
        Versioning {
            active: false,
            base_dynstr: 0,
            base_hash: 0,
            next_def_ndx: 2,
            next_need_ndx: 2,
            pool: None,
            script: VersionScript::new(),
            shared_syms: None,
            soname_dynstr: 0,
            verdef_count: 0,
            verdef_size: 0,
            verdefs: None,
            verneed_file_count: 0,
            verneed_size: 0,
            verneeds: None,
        }
    }

    pub fn record_shared_sym(&mut self, sym_id: u32, file: &[u8], ver: &[u8]) {
        if file.is_empty() || ver.is_empty() || !self.ensure() {
            return;
        }
        let foff = self.intern(file);
        let voff = self.intern(ver);
        let mut rec = [0u8; SHARED_REC];
        Field::put32(&mut rec, 0, sym_id);
        Field::put32(&mut rec, 4, foff as u32);
        Field::put32(&mut rec, 8, file.len() as u32);
        Field::put32(&mut rec, 12, voff as u32);
        Field::put32(&mut rec, 16, ver.len() as u32);
        if let Some(a) = &mut self.shared_syms {
            let _ = a.push(&rec);
        }
    }

    pub fn register_verdef(&mut self, name: &[u8], parent: &[u8]) -> u16 {
        if name.is_empty() || !self.ensure() {
            return Version::NDX_GLOBAL;
        }
        if let Some(a) = self.verdefs
            && let Some(p) = self.pool
        {
            let mut rec = [0u8; VERDEF_REC];
            let mut buf = [0u8; 256];
            let mut i = 0;
            while i < a.length() {
                if a.get(i, &mut rec) {
                    let noff = Field::get32(&rec, 0) as usize;
                    let nlen = Field::get32(&rec, 4) as usize;
                    if nlen == name.len() && p.read(noff, nlen, &mut buf) == nlen && &buf[..nlen] == name
                    {
                        return Field::get(&rec, 16, 2) as u16;
                    }
                }
                i += 1;
            }
        }
        let ndx = self.next_def_ndx;
        self.next_def_ndx = self.next_def_ndx.saturating_add(1);
        let noff = self.intern(name);
        let poff = self.intern(parent);
        let mut rec = [0u8; VERDEF_REC];
        Field::put32(&mut rec, 0, noff as u32);
        Field::put32(&mut rec, 4, name.len() as u32);
        Field::put32(&mut rec, 8, poff as u32);
        Field::put32(&mut rec, 12, parent.len() as u32);
        Field::set(&mut rec, 16, 2, ndx as u64);
        Field::set(&mut rec, 18, 2, 0);
        if let Some(a) = &mut self.verdefs {
            let _ = a.push(&rec);
        }
        ndx
    }

    pub fn register_verneed(&mut self, file: &[u8], ver: &[u8]) -> u16 {
        if file.is_empty() || ver.is_empty() || !self.ensure() {
            return Version::NDX_LOCAL;
        }
        if let Some(a) = self.verneeds
            && let Some(p) = self.pool
        {
            let mut rec = [0u8; VERNEED_REC];
            let mut fbuf = [0u8; 256];
            let mut vbuf = [0u8; 256];
            let mut i = 0;
            while i < a.length() {
                if a.get(i, &mut rec) {
                    let foff = Field::get32(&rec, 0) as usize;
                    let flen = Field::get32(&rec, 4) as usize;
                    let voff = Field::get32(&rec, 8) as usize;
                    let vlen = Field::get32(&rec, 12) as usize;
                    if flen == file.len()
                        && vlen == ver.len()
                        && p.read(foff, flen, &mut fbuf) == flen
                        && p.read(voff, vlen, &mut vbuf) == vlen
                        && &fbuf[..flen] == file
                        && &vbuf[..vlen] == ver
                    {
                        return Field::get(&rec, 16, 2) as u16;
                    }
                }
                i += 1;
            }
        }
        let ndx = self.next_need_ndx;
        self.next_need_ndx = self.next_need_ndx.saturating_add(1);
        let foff = self.intern(file);
        let voff = self.intern(ver);
        let mut rec = [0u8; VERNEED_REC];
        Field::put32(&mut rec, 0, foff as u32);
        Field::put32(&mut rec, 4, file.len() as u32);
        Field::put32(&mut rec, 8, voff as u32);
        Field::put32(&mut rec, 12, ver.len() as u32);
        Field::set(&mut rec, 16, 2, ndx as u64);
        Field::set(&mut rec, 18, 2, 0);
        if let Some(a) = &mut self.verneeds {
            let _ = a.push(&rec);
        }
        ndx
    }

    pub fn seen_verneed_file_before(&self, idx: usize, dynstr_file: u32) -> bool {
        let a = match self.verneeds {
            Some(a) => a,
            None => return false,
        };
        let mut rec = [0u8; VERNEED_REC];
        let mut i = 0;
        while i < idx {
            if a.get(i, &mut rec) && Field::get32(&rec, 20) == dynstr_file {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn verdef_named_count(&self) -> usize {
        match self.verdefs {
            Some(a) => a.length(),
            None => 0,
        }
    }

    pub fn verneed_entry_count(&self) -> usize {
        match self.verneeds {
            Some(a) => a.length(),
            None => 0,
        }
    }
}

pub fn base_name(name: &[u8]) -> &[u8] {
    match split_symver(name) {
        Some((base, _, _)) => base,
        None => name,
    }
}

pub fn split_symver(name: &[u8]) -> Option<(&[u8], bool, &[u8])> {
    let mut i = 0;
    while i < name.len() {
        if name[i] == b'@' {
            let base = &name[..i];
            if i + 1 < name.len() && name[i + 1] == b'@' {
                return Some((base, true, &name[i + 2..]));
            }
            return Some((base, false, &name[i + 1..]));
        }
        i += 1;
    }
    None
}
