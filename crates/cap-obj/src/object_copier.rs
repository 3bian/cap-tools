// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::byte_stream::ByteStream;
use cap_common::window::input::Input;
use cap_common_elf::binding::Binding;
use cap_common_elf::error::Error;
use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::reader::Reader;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::segment::Segment;
use cap_common_elf::symbol::Symbol;

use crate::copy_spec::CopySpec;

pub const SECTIONS: usize = 4096;

pub struct ObjectCopier;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Piece {
    load: u64,
    offset: u64,
    size: u64,
}

impl ObjectCopier {
    pub fn copy_file(
        system: &mut System,
        input_path: &[u8],
        output_path: &[u8],
        spec: &CopySpec,
    ) -> Result<(), Error> {
        let file = match system.open(input_path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(Error::Truncated),
        };
        let mut input = match Input::new(system, file, None, 16) {
            Ok(i) => i,
            Err(e) => {
                system.close(file);
                return Err(Error::Window(e));
            }
        };
        let in_place = output_path == input_path;
        let target = if in_place {
            system.open(b".", Access::Temporary)
        } else {
            system.open(output_path, Access::Write)
        };
        let target = match target {
            Ok(t) => t,
            Err(_) => {
                input.finish();
                system.close(file);
                return Err(Error::Truncated);
            }
        };
        let result = if spec.binary {
            ObjectCopier::copy_to_binary(system, &mut input, spec, target)
        } else {
            ObjectCopier::copy_to_elf(system, &mut input, spec, target)
        };
        input.finish();
        system.close(file);
        if let Err(e) = result {
            system.close(target);
            return Err(e);
        }
        if in_place && copy_back(system, target, output_path).is_err() {
            system.close(target);
            return Err(Error::Truncated);
        }
        system.close(target);
        Ok(())
    }

    pub fn copy_to_binary(
        system: &mut System,
        input: &mut Input,
        spec: &CopySpec,
        target: File,
    ) -> Result<(), Error> {
        let mut list = [Piece {
            load: 0,
            offset: 0,
            size: 0,
        }; SECTIONS];
        let count = pieces(system, input, spec, &mut list)?;
        write_image(
            system,
            input,
            &list[..count],
            target,
            spec.gap_fill,
            spec.pad_to,
        )
    }

    pub fn copy_to_elf(
        system: &mut System,
        input: &mut Input,
        spec: &CopySpec,
        target: File,
    ) -> Result<(), Error> {
        let reader = Reader::new(system, input, 0)?;
        let header = reader.header();
        let bits = header.bits;
        let total = header.section_count as usize;
        if total > SECTIONS {
            return Err(Error::Limit);
        }
        let names_sec = if header.section_count > 0 {
            Some(reader.section(system, input, header.names)?)
        } else {
            None
        };

        let mut symtab_strtab = u32::MAX;
        let mut k = 1u32;
        while k < header.section_count {
            let s = reader.section(system, input, k)?;
            if s.kind == SectionType::Symtab {
                symtab_strtab = s.link;
                break;
            }
            k += 1;
        }

        let mut old_to_new = [0u32; SECTIONS];
        let mut keep_flag = [false; SECTIONS];
        let mut alloc_flag = [false; SECTIONS];
        keep_flag[0] = true;
        k = 1;
        while k < header.section_count {
            let s = reader.section(system, input, k)?;
            alloc_flag[k as usize] = s.flags.has(Flags::ALLOC);
            let mut name_buf = [0u8; 256];
            let name_len = match &names_sec {
                Some(ns) => reader
                    .name(system, input, ns, s.name, &mut name_buf)
                    .unwrap_or(0),
                None => 0,
            };
            let name = &name_buf[..name_len];
            let drop_it = k != header.names
                && ((spec.strip_all
                    && (s.kind == SectionType::Symtab
                        || s.kind == SectionType::SymtabShndx
                        || k == symtab_strtab
                        || ObjectCopier::is_debug_section(name)))
                    || (spec.strip_debug && ObjectCopier::is_debug_section(name))
                    || spec.is_removed(name)
                    || (spec.has_only()
                        && !spec.is_only(name)
                        && s.kind != SectionType::Symtab
                        && k != symtab_strtab));
            if !drop_it {
                keep_flag[k as usize] = true;
            }
            k += 1;
        }
        k = 1;
        while k < header.section_count {
            if keep_flag[k as usize] {
                let s = reader.section(system, input, k)?;
                if (s.kind == SectionType::Rela || s.kind == SectionType::Rel)
                    && s.info > 0
                    && (s.info as usize) < total
                    && !keep_flag[s.info as usize]
                {
                    keep_flag[k as usize] = false;
                }
            }
            k += 1;
        }
        let mut kept = 1u32;
        k = 1;
        while k < header.section_count {
            if keep_flag[k as usize] {
                old_to_new[k as usize] = kept;
                kept += 1;
            }
            k += 1;
        }

        let mut prefix_end = Header::size(bits) as u64;
        if header.segment_count > 0 {
            let ph_end = header.segments + header.segment_count as u64 * Segment::size(bits) as u64;
            if ph_end > prefix_end {
                prefix_end = ph_end;
            }
            let mut g = 0u32;
            while g < header.segment_count {
                let seg = reader.segment(system, input, g)?;
                if seg.kind == Segment::LOAD && seg.offset + seg.file_size > prefix_end {
                    prefix_end = seg.offset + seg.file_size;
                }
                g += 1;
            }
        }
        copy_range(system, input, 0, prefix_end, target)?;
        let mut pos = prefix_end;

        let mut out_secs = [Section::new(0, SectionType::Null, Flags::new(0), 0, 0); SECTIONS];
        let mut new_to_old = [0u32; SECTIONS];
        let mut out_idx = 1usize;
        let mut deferred_strtab_out: usize = 0;
        let mut deferred_shstrtab_out: usize = 0;
        let mut new_strtab_file: Option<File> = None;
        let mut new_strtab_size = 0u64;

        k = 1;
        while k < header.section_count {
            if !keep_flag[k as usize] {
                k += 1;
                continue;
            }
            let mut s = reader.section(system, input, k)?;
            let inside_prefix = header.segment_count > 0
                && s.kind != SectionType::Nobits
                && s.flags.has(Flags::ALLOC)
                && s.offset + s.size <= prefix_end;
            let orig_sec = s;
            if k == symtab_strtab && spec.prefix_symbols().is_some() {
                deferred_strtab_out = out_idx;
            } else if k == header.names && spec.prefix_alloc_sections().is_some() {
                deferred_shstrtab_out = out_idx;
            } else if !inside_prefix && s.kind != SectionType::Nobits {
                let aligned = align_up(pos, s.align.max(1));
                if aligned > pos {
                    write_zeros(system, target, aligned - pos)?;
                    pos = aligned;
                }
                s.offset = pos;
                if s.kind == SectionType::Symtab && s.link < header.section_count {
                    if let Some(pref) = spec.prefix_symbols() {
                        let str_sec = reader.section(system, input, s.link)?;
                        let tmp = match system.open(b".", Access::Temporary) {
                            Ok(f) => f,
                            Err(_) => return Err(Error::Truncated),
                        };
                        match prefix_symtab(
                            system,
                            input,
                            &reader,
                            (&orig_sec, &str_sec),
                            pref,
                            (target, tmp),
                        ) {
                            Ok(sz) => {
                                new_strtab_file = Some(tmp);
                                new_strtab_size = sz;
                            }
                            Err(e) => {
                                system.close(tmp);
                                return Err(e);
                            }
                        }
                    } else if spec.has_keep_global() {
                        let str_sec = reader.section(system, input, s.link)?;
                        let new_info = rewrite_symtab(
                            system,
                            input,
                            &reader,
                            (&orig_sec, &str_sec),
                            spec,
                            target,
                        )?;
                        s.info = new_info;
                    } else if s.size > 0 {
                        copy_range(system, input, orig_sec.offset, s.size, target)?;
                    }
                } else if s.size > 0 {
                    copy_range(system, input, orig_sec.offset, s.size, target)?;
                }
                pos += s.size;
            }
            if s.link > 0 && (s.link as usize) < total {
                s.link = old_to_new[s.link as usize];
            }
            if (s.kind == SectionType::Rela || s.kind == SectionType::Rel)
                && s.info > 0
                && (s.info as usize) < total
            {
                s.info = old_to_new[s.info as usize];
            }
            out_secs[out_idx] = s;
            new_to_old[out_idx] = k;
            out_idx += 1;
            k += 1;
        }

        if deferred_strtab_out != 0 {
            if let Some(tmp) = new_strtab_file {
                out_secs[deferred_strtab_out].offset = pos;
                out_secs[deferred_strtab_out].size = new_strtab_size;
                let res = copy_file_to(system, tmp, target);
                system.close(tmp);
                res?;
                pos += new_strtab_size;
            } else {
                let orig_k = new_to_old[deferred_strtab_out];
                let orig_s = reader.section(system, input, orig_k)?;
                out_secs[deferred_strtab_out].offset = pos;
                if orig_s.size > 0 {
                    copy_range(system, input, orig_s.offset, orig_s.size, target)?;
                }
                pos += orig_s.size;
            }
        } else if let Some(tmp) = new_strtab_file {
            system.close(tmp);
        }

        if deferred_shstrtab_out != 0
            && let Some(pref) = spec.prefix_alloc_sections()
            && let Some(ns) = &names_sec
        {
            let shstr_off = pos;
            if system.write(target, &[0u8]).is_err() {
                return Err(Error::Truncated);
            }
            let mut shstr_len = 1u64;
            let mut si = 1usize;
            while si < out_idx {
                let orig_k = new_to_old[si];
                let orig_s = reader.section(system, input, orig_k)?;
                let mut nbuf = [0u8; 256];
                let nn = reader
                    .name(system, input, ns, orig_s.name, &mut nbuf)
                    .unwrap_or(0);
                let orig_name = &nbuf[..nn];
                out_secs[si].name = shstr_len as u32;
                let is_alloc = alloc_flag[orig_k as usize];
                let is_rela_alloc = (orig_s.kind == SectionType::Rela
                    || orig_s.kind == SectionType::Rel)
                    && (orig_s.info as usize) < total
                    && alloc_flag[orig_s.info as usize];
                if is_alloc {
                    if system.write(target, pref).is_err()
                        || system.write(target, orig_name).is_err()
                    {
                        return Err(Error::Truncated);
                    }
                    shstr_len += (pref.len() + nn) as u64;
                } else if is_rela_alloc && orig_name.starts_with(b".rela") {
                    if system.write(target, b".rela").is_err()
                        || system.write(target, pref).is_err()
                        || system.write(target, &orig_name[5..]).is_err()
                    {
                        return Err(Error::Truncated);
                    }
                    shstr_len += (pref.len() + nn) as u64;
                } else if is_rela_alloc && orig_name.starts_with(b".rel") {
                    if system.write(target, b".rel").is_err()
                        || system.write(target, pref).is_err()
                        || system.write(target, &orig_name[4..]).is_err()
                    {
                        return Err(Error::Truncated);
                    }
                    shstr_len += (pref.len() + nn) as u64;
                } else {
                    if nn > 0 && system.write(target, orig_name).is_err() {
                        return Err(Error::Truncated);
                    }
                    shstr_len += nn as u64;
                }
                if system.write(target, &[0u8]).is_err() {
                    return Err(Error::Truncated);
                }
                shstr_len += 1;
                si += 1;
            }
            out_secs[deferred_shstrtab_out].offset = shstr_off;
            out_secs[deferred_shstrtab_out].size = shstr_len;
            pos += shstr_len;
        }

        let sh_align = if bits == 64 { 8 } else { 4 };
        let shoff = align_up(pos, sh_align);
        if shoff > pos {
            write_zeros(system, target, shoff - pos)?;
        }

        let mut new_header = header;
        new_header.sections = shoff;
        new_header.section_count = kept;
        new_header.names = if (header.names as usize) < total {
            old_to_new[header.names as usize]
        } else {
            0
        };

        let mut sh_buf = [0u8; 64];
        let mut si = 0usize;
        while si < out_idx {
            let n = out_secs[si].write(bits, &mut sh_buf)?;
            if system.write(target, &sh_buf[..n]).is_err() {
                return Err(Error::Truncated);
            }
            si += 1;
        }

        if system.seek(target, 0).is_err() {
            return Err(Error::Truncated);
        }
        let mut eh_buf = [0u8; 64];
        let ehn = new_header.write(&mut eh_buf)?;
        if system.write(target, &eh_buf[..ehn]).is_err() {
            return Err(Error::Truncated);
        }
        Ok(())
    }

    pub fn is_debug_section(name: &[u8]) -> bool {
        name.starts_with(b".debug")
            || name.starts_with(b".zdebug")
            || name.starts_with(b".rela.debug")
            || name.starts_with(b".rel.debug")
            || name.starts_with(b".rela.zdebug")
            || name.starts_with(b".rel.zdebug")
    }

    pub fn parse_u64(s: &[u8]) -> Option<u64> {
        let mut cur = ByteStream::new(s);
        if cur.is_empty() {
            return None;
        }
        if cur.eat(b"0x") || cur.eat(b"0X") {
            let v = cur.u64_hex()?;
            return if cur.is_empty() { Some(v) } else { None };
        }
        if cur.peek() == Some(b'0') && cur.remaining_len() > 1 {
            let _ = cur.next();
            let mut v = 0u64;
            while let Some(c) = cur.next() {
                if !(b'0'..=b'7').contains(&c) {
                    return None;
                }
                v = v.checked_mul(8)?.checked_add((c - b'0') as u64)?;
            }
            return Some(v);
        }
        let v = cur.u64_decimal()?;
        if cur.is_empty() { Some(v) } else { None }
    }
}

fn align_up(v: u64, a: u64) -> u64 {
    if a <= 1 {
        return v;
    }
    let r = v % a;
    if r == 0 { v } else { v + (a - r) }
}

fn copy_back(system: &mut System, from: File, path: &[u8]) -> Result<(), i32> {
    system.seek(from, 0)?;
    let to = system.open(path, Access::Write)?;
    let mut buffer = [0u8; 65536];
    loop {
        let n = system.read(from, &mut buffer)?;
        if n == 0 {
            break;
        }
        system.write(to, &buffer[..n])?;
    }
    system.close(to);
    Ok(())
}

fn copy_file_to(system: &mut System, from: File, to: File) -> Result<(), Error> {
    if system.seek(from, 0).is_err() {
        return Err(Error::Truncated);
    }
    let mut buffer = [0u8; 65536];
    loop {
        match system.read(from, &mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                if system.write(to, &buffer[..n]).is_err() {
                    return Err(Error::Truncated);
                }
            }
            Err(_) => return Err(Error::Truncated),
        }
    }
    Ok(())
}

fn copy_range(
    system: &mut System,
    input: &mut Input,
    from: u64,
    len: u64,
    target: File,
) -> Result<(), Error> {
    let mut buffer = [0u8; 65536];
    let mut at = from;
    let end = from + len;
    while at < end {
        let left = end - at;
        let n = if left < buffer.len() as u64 {
            left as usize
        } else {
            buffer.len()
        };
        let got = Reader::copy(system, input, at, &mut buffer[..n])?;
        if got < n {
            return Err(Error::Truncated);
        }
        if system.write(target, &buffer[..n]).is_err() {
            return Err(Error::Truncated);
        }
        at += n as u64;
    }
    Ok(())
}

fn pieces(
    system: &mut System,
    input: &mut Input,
    spec: &CopySpec,
    out: &mut [Piece; SECTIONS],
) -> Result<usize, Error> {
    let reader = Reader::new(system, input, 0)?;
    let header = reader.header();
    let names = reader.section(system, input, header.names)?;
    let mut count = 0;
    let mut k = 1;
    while k < header.section_count {
        let s = reader.section(system, input, k)?;
        k += 1;
        if !s.flags.has(Flags::ALLOC) || s.kind == SectionType::Nobits || s.size == 0 {
            continue;
        }
        let mut name = [0u8; 256];
        let n = reader.name(system, input, &names, s.name, &mut name)?;
        let name = &name[..n];
        if spec.is_removed(name) || spec.has_only() && !spec.is_only(name) {
            continue;
        }
        let mut load = s.address;
        let mut g = 0;
        while g < header.segment_count {
            let seg: Segment = reader.segment(system, input, g)?;
            g += 1;
            if seg.kind == Segment::LOAD
                && s.offset >= seg.offset
                && s.offset + s.size <= seg.offset + seg.file_size
            {
                load = seg.physical + (s.offset - seg.offset);
                break;
            }
        }
        if count == SECTIONS {
            return Err(Error::Limit);
        }
        let mut at = count;
        while at > 0 && out[at - 1].load > load {
            out[at] = out[at - 1];
            at -= 1;
        }
        out[at] = Piece {
            load,
            offset: s.offset,
            size: s.size,
        };
        count += 1;
    }
    Ok(count)
}

fn prefix_symtab(
    system: &mut System,
    input: &mut Input,
    reader: &Reader,
    secs: (&Section, &Section),
    prefix: &[u8],
    files: (File, File),
) -> Result<u64, Error> {
    let (sym_sec, str_sec) = secs;
    let (target, str_out) = files;
    let bits = reader.header().bits;
    let size = Symbol::size(bits);
    let count = sym_sec.size / size as u64;
    let mut syms = [Symbol::new(0, Binding::Local, 0, 0, 0); 64];
    let mut name = [0u8; 256];
    let mut bytes = [0u8; 24];
    if system.write(str_out, &[0u8]).is_err() {
        return Err(Error::Truncated);
    }
    let mut str_pos = 1u64;
    let mut i = 0u64;
    while i < count {
        let got = reader.symbols(system, input, sym_sec, i, &mut syms)?;
        if got == 0 {
            break;
        }
        let mut j = 0;
        while j < got {
            let mut s = syms[j];
            if s.name != 0 {
                let n = reader
                    .name(system, input, str_sec, s.name, &mut name)
                    .unwrap_or(0);
                s.name = str_pos as u32;
                let add_prefix = n > 0 && s.kind != Symbol::SECTION && s.kind != Symbol::FILE;
                if add_prefix {
                    if system.write(str_out, prefix).is_err() {
                        return Err(Error::Truncated);
                    }
                    str_pos += prefix.len() as u64;
                }
                if n > 0 {
                    if system.write(str_out, &name[..n]).is_err() {
                        return Err(Error::Truncated);
                    }
                    str_pos += n as u64;
                }
                if system.write(str_out, &[0u8]).is_err() {
                    return Err(Error::Truncated);
                }
                str_pos += 1;
            }
            let wn = s.write(bits, &mut bytes)?;
            if system.write(target, &bytes[..wn]).is_err() {
                return Err(Error::Truncated);
            }
            j += 1;
        }
        i += got as u64;
    }
    Ok(str_pos)
}

fn rewrite_symtab(
    system: &mut System,
    input: &mut Input,
    reader: &Reader,
    secs: (&Section, &Section),
    spec: &CopySpec,
    target: File,
) -> Result<u32, Error> {
    let (sym_sec, str_sec) = secs;
    let bits = reader.header().bits;
    let size = Symbol::size(bits);
    let count = sym_sec.size / size as u64;
    let mut syms = [Symbol::new(0, Binding::Local, 0, 0, 0); 64];
    let mut name = [0u8; 256];
    let mut bytes = [0u8; 24];
    let mut local_count = 0u32;

    let mut i = 0u64;
    while i < count {
        let got = reader.symbols(system, input, sym_sec, i, &mut syms)?;
        if got == 0 {
            break;
        }
        let mut j = 0;
        while j < got {
            let mut s = syms[j];
            let keep_global = if s.binding == Binding::Local {
                false
            } else if s.section == Symbol::UNDEFINED {
                true
            } else {
                match reader.name(system, input, str_sec, s.name, &mut name) {
                    Ok(n) => spec.is_keep_global(&name[..n]),
                    Err(_) => false,
                }
            };
            if !keep_global {
                s.binding = Binding::Local;
                let n = s.write(bits, &mut bytes)?;
                if system.write(target, &bytes[..n]).is_err() {
                    return Err(Error::Truncated);
                }
                local_count += 1;
            }
            j += 1;
        }
        i += got as u64;
    }

    i = 0;
    while i < count {
        let got = reader.symbols(system, input, sym_sec, i, &mut syms)?;
        if got == 0 {
            break;
        }
        let mut j = 0;
        while j < got {
            let s = syms[j];
            let keep_global = if s.binding == Binding::Local {
                false
            } else if s.section == Symbol::UNDEFINED {
                true
            } else {
                match reader.name(system, input, str_sec, s.name, &mut name) {
                    Ok(n) => spec.is_keep_global(&name[..n]),
                    Err(_) => false,
                }
            };
            if keep_global {
                let n = s.write(bits, &mut bytes)?;
                if system.write(target, &bytes[..n]).is_err() {
                    return Err(Error::Truncated);
                }
            }
            j += 1;
        }
        i += got as u64;
    }

    Ok(local_count)
}

fn write_image(
    system: &mut System,
    input: &mut Input,
    pieces: &[Piece],
    target: File,
    gap_fill: u8,
    pad_to: Option<u64>,
) -> Result<(), Error> {
    let mut buffer = [0u8; 65536];
    if pieces.is_empty() {
        return Ok(());
    }
    let mut at = pieces[0].load;
    let mut k = 0;
    while k < pieces.len() {
        let p = pieces[k];
        k += 1;
        while at < p.load {
            let gap = p.load - at;
            let n = if gap < buffer.len() as u64 {
                gap as usize
            } else {
                buffer.len()
            };
            let mut z = 0;
            while z < n {
                buffer[z] = gap_fill;
                z += 1;
            }
            if system.write(target, &buffer[..n]).is_err() {
                return Err(Error::Truncated);
            }
            at += n as u64;
        }
        let skip = at - p.load;
        let mut from = p.offset + skip;
        let end = p.offset + p.size;
        while from < end {
            let left = end - from;
            let n = if left < buffer.len() as u64 {
                left as usize
            } else {
                buffer.len()
            };
            let got = Reader::copy(system, input, from, &mut buffer[..n])?;
            if got < n {
                return Err(Error::Truncated);
            }
            if system.write(target, &buffer[..n]).is_err() {
                return Err(Error::Truncated);
            }
            from += n as u64;
            at += n as u64;
        }
    }
    if let Some(end_addr) = pad_to {
        while at < end_addr {
            let gap = end_addr - at;
            let n = if gap < buffer.len() as u64 {
                gap as usize
            } else {
                buffer.len()
            };
            let mut z = 0;
            while z < n {
                buffer[z] = gap_fill;
                z += 1;
            }
            if system.write(target, &buffer[..n]).is_err() {
                return Err(Error::Truncated);
            }
            at += n as u64;
        }
    }
    Ok(())
}

fn write_zeros(system: &mut System, target: File, mut count: u64) -> Result<(), Error> {
    let zeros = [0u8; 4096];
    while count > 0 {
        let n = if count < zeros.len() as u64 {
            count as usize
        } else {
            zeros.len()
        };
        if system.write(target, &zeros[..n]).is_err() {
            return Err(Error::Truncated);
        }
        count -= n as u64;
    }
    Ok(())
}
