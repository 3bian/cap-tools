// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common_elf::archive::{Archive, HEADER, MAGIC};
use cap_common_elf::binding::Binding;
use cap_common_elf::error::Error;
use cap_common_elf::reader::Reader;
use cap_common_elf::symbol::Symbol;

use crate::flags::{scan_color, write_error_parts, write_help_colored};
use crate::gcc::probes::BINUTILS;
use crate::nm::options::Elf;
use crate::words::Words;
use cap_common::text::number::decimal;
use cap_common::text::path::{basename, dirname};
use cap_common::text::path::{concat, join};

pub const THIN: &[u8] = b"!<thin>\n";
pub const MEMBERS: usize = 16384;
pub const TEXT: usize = 1 << 20;
pub const PATH: usize = 4096;
const NONE: u64 = u64::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Member {
    pub path: (u32, u32),
    pub name: (u32, u32),
    pub old: u64,
    pub size: u64,
    pub symbols: u64,
    pub names: u64,
}

const EMPTY: Member = Member {
    path: (0, 0),
    name: (0, 0),
    old: NONE,
    size: 0,
    symbols: 0,
    names: 0,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Replace,
    Quick,
    Delete,
    Move,
    List,
    Index,
    Print,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    End,
    Before,
    After,
}

pub struct Ar {
    pub members: [Member; MEMBERS],
    pub count: usize,
    pub text: [u8; TEXT],
    pub used: usize,
    pub thin: bool,
    pub full_paths: bool,
    pub index: bool,
    pub folder: [u8; PATH],
    pub folder_length: usize,
}

pub fn normalise(path: &[u8], out: &mut [u8; PATH]) -> usize {
    let mut starts = [0usize; 256];
    let mut depth = 0;
    let absolute = !path.is_empty() && path[0] == b'/';
    let mut n = if absolute { 1 } else { 0 };
    if absolute {
        out[0] = b'/';
    }
    let base = n;
    let mut i = 0;
    while i <= path.len() {
        let mut j = i;
        while j < path.len() && path[j] != b'/' {
            j += 1;
        }
        let part = &path[i..j];
        i = j + 1;
        if part.is_empty() || part == b"." {
            continue;
        }
        if part == b".." {
            let top_dots = depth > 0 && &out[starts[depth - 1]..n] == b"..";
            if depth > 0 && !top_dots {
                depth -= 1;
                n = starts[depth];
                if n > base {
                    n -= 1;
                }
                continue;
            }
            if absolute {
                continue;
            }
        }
        if depth == starts.len() {
            return 0;
        }
        if n > base {
            if n == PATH {
                return 0;
            }
            out[n] = b'/';
            n += 1;
        }
        if n + part.len() > PATH {
            return 0;
        }
        starts[depth] = n;
        depth += 1;
        out[n..n + part.len()].copy_from_slice(part);
        n += part.len();
    }
    if n == 0 {
        out[0] = b'.';
        n = 1;
    }
    n
}

fn parts(path: &[u8], out: &mut [(usize, usize); 256]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < path.len() && n < out.len() {
        let mut j = i;
        while j < path.len() && path[j] != b'/' {
            j += 1;
        }
        if j > i {
            out[n] = (i, j);
            n += 1;
        }
        i = j + 1;
    }
    n
}

pub fn relative(folder: &[u8], path: &[u8], out: &mut [u8; PATH]) -> usize {
    let fa = !folder.is_empty() && folder[0] == b'/';
    let pa = !path.is_empty() && path[0] == b'/';
    if folder == b"." || fa != pa {
        if path.len() > PATH {
            return 0;
        }
        out[..path.len()].copy_from_slice(path);
        return path.len();
    }
    let mut fs = [(0, 0); 256];
    let mut ps = [(0, 0); 256];
    let nf = parts(folder, &mut fs);
    let np = parts(path, &mut ps);
    let mut common = 0;
    while common < nf
        && common + 1 < np
        && folder[fs[common].0..fs[common].1] == path[ps[common].0..ps[common].1]
    {
        common += 1;
    }
    let mut n = 0;
    let mut k = common;
    while k < nf {
        if n + 3 > PATH {
            return 0;
        }
        out[n..n + 3].copy_from_slice(b"../");
        n += 3;
        k += 1;
    }
    let tail = &path[ps[common].0..];
    if n + tail.len() > PATH {
        return 0;
    }
    out[n..n + tail.len()].copy_from_slice(tail);
    n + tail.len()
}

fn size_of(system: &mut System, path: &[u8]) -> Option<u64> {
    let file = system.open(path, Access::Read).ok()?;
    let mut buffer = [0u8; 65536];
    let mut size = 0u64;
    loop {
        match system.read(file, &mut buffer) {
            Ok(0) => break,
            Ok(n) => size += n as u64,
            Err(_) => {
                system.close(file);
                return None;
            }
        }
    }
    system.close(file);
    Some(size)
}

fn indexed(s: &Symbol) -> bool {
    let global = s.binding == Binding::Global
        || s.binding == Binding::Weak
        || s.binding == Binding::Other(10);
    global && s.section != Symbol::UNDEFINED && s.kind != Symbol::SECTION && s.kind != Symbol::FILE
}

impl Ar {
    pub fn new() -> Ar {
        Ar {
            members: [EMPTY; MEMBERS],
            count: 0,
            text: [0; TEXT],
            used: 0,
            thin: false,
            full_paths: false,
            index: true,
            folder: [0; PATH],
            folder_length: 0,
        }
    }

    pub fn get(&self, at: (u32, u32)) -> &[u8] {
        &self.text[at.0 as usize..at.1 as usize]
    }

    fn keep(&mut self, bytes: &[u8]) -> Option<(u32, u32)> {
        if self.used + bytes.len() > TEXT {
            return None;
        }
        let start = self.used;
        self.text[start..start + bytes.len()].copy_from_slice(bytes);
        self.used += bytes.len();
        Some((start as u32, self.used as u32))
    }

    pub fn name_for(&self, path: &[u8], out: &mut [u8; PATH]) -> usize {
        if self.thin {
            let mut clean = [0u8; PATH];
            let n = normalise(path, &mut clean);
            return relative(&self.folder[..self.folder_length], &clean[..n], out);
        }
        let name = if self.full_paths {
            path
        } else {
            basename(path)
        };
        if name.len() > PATH {
            return 0;
        }
        out[..name.len()].copy_from_slice(name);
        name.len()
    }

    pub fn find(&self, path: &[u8]) -> Option<usize> {
        let mut name = [0u8; PATH];
        let n = self.name_for(path, &mut name);
        let mut k = 0;
        while k < self.count {
            let m = self.members[k];
            if self.get(m.name) == &name[..n] {
                return Some(k);
            }
            k += 1;
        }
        None
    }

    fn insert(&mut self, at: usize, member: Member) -> bool {
        if self.count == MEMBERS {
            return false;
        }
        let mut k = self.count;
        while k > at {
            self.members[k] = self.members[k - 1];
            k -= 1;
        }
        self.members[at] = member;
        self.count += 1;
        true
    }

    fn remove(&mut self, at: usize) -> Member {
        let m = self.members[at];
        let mut k = at;
        while k + 1 < self.count {
            self.members[k] = self.members[k + 1];
            k += 1;
        }
        self.count -= 1;
        m
    }

    pub fn load(&mut self, system: &mut System, path: &[u8]) -> Result<bool, Error> {
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Ok(false),
        };
        let mut input = Input::new(system, file, None, 16).map_err(Error::Window)?;
        let result = self.load_from(system, &mut input, path, true);
        input.finish();
        system.close(file);
        match result {
            Ok(()) => Ok(true),
            Err(e) => Err(e),
        }
    }

    fn load_from(
        &mut self,
        system: &mut System,
        input: &mut Input,
        path: &[u8],
        own: bool,
    ) -> Result<(), Error> {
        let mut magic = [0u8; 8];
        let n = Reader::copy(system, input, 0, &mut magic)?;
        let thin = n == 8 && magic == *THIN;
        if n == 8 && own {
            self.thin = thin;
        }
        if !thin && !(n == 8 && magic == *MAGIC) {
            return Err(Error::Archive);
        }
        let mut folder = [0u8; PATH];
        let fl = normalise(dirname(path), &mut folder);
        if thin {
            let names = self.names_table(system, input)?;
            let mut at = 8u64;
            while let Some(m) = self.header(system, input, at, names)? {
                at = m.2;
                if m.1 {
                    continue;
                }
                let mut joined = [0u8; PATH];
                let name = &m.0[..m.3];
                let j = folder_join(&folder[..fl], name, &mut joined);
                let mut clean = [0u8; PATH];
                let c = normalise(&joined[..j], &mut clean);
                self.add_path(&clean[..c], m.4, self.count)?;
            }
            return Ok(());
        }
        let archive = Archive::read(system, input)?;
        let mut at = archive.first;
        while let Some(m) = archive.member(system, input, at)? {
            at = m.next;
            if m.special() {
                continue;
            }
            let name = match self.keep(m.name()) {
                Some(r) => r,
                None => return Err(Error::Limit),
            };
            let member = Member {
                path: (0, 0),
                name,
                old: m.data,
                size: m.size,
                symbols: 0,
                names: 0,
            };
            if !self.insert(self.count, member) {
                return Err(Error::Limit);
            }
        }
        Ok(())
    }

    fn names_table(&mut self, system: &mut System, input: &mut Input) -> Result<(u64, u64), Error> {
        let mut at = 8u64;
        let mut bytes = [0u8; HEADER as usize];
        loop {
            let n = Reader::copy(system, input, at, &mut bytes)?;
            if n < HEADER as usize {
                return Ok((0, 0));
            }
            let size = number(&bytes[48..58]).ok_or(Error::Archive)?;
            if &bytes[0..2] == b"//" {
                return Ok((at + HEADER, size));
            }
            if bytes[0] != b'/' || bytes[1] != b' ' && &bytes[0..7] != b"/SYM64/" {
                return Ok((0, 0));
            }
            at += HEADER + size + (size & 1);
        }
    }

    #[allow(clippy::type_complexity)]
    fn header(
        &mut self,
        system: &mut System,
        input: &mut Input,
        at: u64,
        names: (u64, u64),
    ) -> Result<Option<([u8; PATH], bool, u64, usize, u64)>, Error> {
        let mut bytes = [0u8; HEADER as usize];
        let n = Reader::copy(system, input, at, &mut bytes)?;
        if n == 0 {
            return Ok(None);
        }
        if n < HEADER as usize || bytes[58] != b'`' || bytes[59] != b'\n' {
            return Err(Error::Archive);
        }
        let size = number(&bytes[48..58]).ok_or(Error::Archive)?;
        let mut name = [0u8; PATH];
        if bytes[0] == b'/' && bytes[1].is_ascii_digit() {
            let start = number(&bytes[1..16]).ok_or(Error::Archive)?;
            let mut length = 0;
            let mut b = [0u8; 1];
            loop {
                if start + length as u64 >= names.1 || length == PATH {
                    return Err(Error::Archive);
                }
                Reader::copy(system, input, names.0 + start + length as u64, &mut b)?;
                if b[0] == b'\n' {
                    break;
                }
                name[length] = b[0];
                length += 1;
            }
            if length > 0 && name[length - 1] == b'/' {
                length -= 1;
            }
            return Ok(Some((name, false, at + HEADER, length, size)));
        }
        Ok(Some((name, true, at + HEADER + size + (size & 1), 0, size)))
    }

    pub fn add_path(&mut self, path: &[u8], size: u64, at: usize) -> Result<usize, Error> {
        let mut name = [0u8; PATH];
        let n = self.name_for(path, &mut name);
        if n == 0 {
            return Err(Error::Limit);
        }
        let p = self.keep(path).ok_or(Error::Limit)?;
        let q = self.keep(&name[..n]).ok_or(Error::Limit)?;
        let member = Member {
            path: p,
            name: q,
            old: NONE,
            size,
            symbols: 0,
            names: 0,
        };
        if !self.insert(at, member) {
            return Err(Error::Limit);
        }
        Ok(at + 1)
    }

    pub fn add(
        &mut self,
        system: &mut System,
        given: &[u8],
        at: usize,
        replace: bool,
    ) -> Result<usize, Error> {
        let mut clean = [0u8; PATH];
        let c = normalise(given, &mut clean);
        let path: &[u8] = if self.thin { &clean[..c] } else { given };
        let size = match size_of(system, path) {
            Some(s) => s,
            None => return Err(Error::Truncated),
        };
        if self.thin {
            let file = match system.open(path, Access::Read) {
                Ok(f) => f,
                Err(_) => return Err(Error::Truncated),
            };
            let mut input = Input::new(system, file, None, 4).map_err(Error::Window)?;
            let mut magic = [0u8; 8];
            let n = Reader::copy(system, &mut input, 0, &mut magic)?;
            if n == 8 && magic == *THIN {
                let before = self.count;
                let mut copy = [0u8; PATH];
                copy[..path.len()].copy_from_slice(path);
                let r = self.load_from(system, &mut input, &copy[..path.len()], false);
                input.finish();
                system.close(file);
                r?;
                let added = self.count - before;
                let mut k = 0;
                while k < added {
                    let m = self.remove(before + k);
                    self.insert(at + k, m);
                    k += 1;
                }
                return Ok(at + added);
            }
            input.finish();
            system.close(file);
        }
        if replace && let Some(k) = self.find(path) {
            self.remove(k);
            self.add_path(path, size, k)?;
            return Ok(at);
        }
        self.add_path(path, size, at)
    }

    fn count_symbols(&mut self, system: &mut System, old: &mut Option<Input>) -> Result<(), Error> {
        let mut k = 0;
        while k < self.count {
            let (symbols, names) = self.symbols(system, old, k, None)?;
            self.members[k].symbols = symbols;
            self.members[k].names = names;
            k += 1;
        }
        Ok(())
    }

    fn symbols(
        &mut self,
        system: &mut System,
        old: &mut Option<Input>,
        k: usize,
        mut output: Option<&mut Output>,
    ) -> Result<(u64, u64), Error> {
        let m = self.members[k];
        if m.old != NONE {
            return match old {
                Some(input) => scan(system, input, m.old, &mut output),
                None => Ok((0, 0)),
            };
        }
        let mut path = [0u8; PATH];
        let p = self.get(m.path);
        path[..p.len()].copy_from_slice(p);
        let file = match system.open(&path[..p.len()], Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(Error::Truncated),
        };
        let mut input = Input::new(system, file, None, 16).map_err(Error::Window)?;
        let r = scan(system, &mut input, 0, &mut output);
        input.finish();
        system.close(file);
        r
    }

    pub fn write(
        &mut self,
        system: &mut System,
        old: &mut Option<Input>,
        target: File,
    ) -> Result<(), Error> {
        if self.index {
            self.count_symbols(system, old)?;
        }
        let mut output = Output::new(system, target, 16).map_err(Error::Window)?;
        let mut long_size = 0u64;
        let mut k = 0;
        while k < self.count {
            if self.long(k) {
                long_size += self.get(self.members[k].name).len() as u64 + 2;
            }
            k += 1;
        }
        let mut symbols = 0u64;
        let mut names = 0u64;
        k = 0;
        while k < self.count {
            symbols += self.members[k].symbols;
            names += self.members[k].names;
            k += 1;
        }
        let with_index = self.index && symbols > 0;
        let index_bytes = Archive::index_size(symbols, names);
        let mut at = 8u64;
        if with_index {
            at += HEADER + index_bytes + (index_bytes & 1);
        }
        if long_size > 0 {
            at += HEADER + long_size + (long_size & 1);
        }
        output
            .write(system, if self.thin { THIN } else { MAGIC })
            .map_err(Error::Window)?;
        if with_index {
            Archive::write_index(system, &mut output, symbols, names)?;
            let mut header = at;
            k = 0;
            while k < self.count {
                let m = self.members[k];
                let mut s = 0;
                while s < m.symbols {
                    Archive::write_offset(system, &mut output, header)?;
                    s += 1;
                }
                header += self.stored(k);
                k += 1;
            }
            k = 0;
            while k < self.count {
                if self.members[k].symbols > 0 {
                    self.symbols(system, old, k, Some(&mut output))?;
                }
                k += 1;
            }
            Archive::write_index_end(system, &mut output, index_bytes)?;
        }
        if long_size > 0 {
            Archive::write_names(system, &mut output, long_size)?;
            k = 0;
            while k < self.count {
                if self.long(k) {
                    let n = self.members[k].name;
                    let mut name = [0u8; PATH];
                    let b = self.get(n);
                    name[..b.len()].copy_from_slice(b);
                    Archive::write_long(system, &mut output, &name[..b.len()])?;
                }
                k += 1;
            }
            Archive::write_end(system, &mut output, long_size)?;
        }
        let mut long_at = 0u64;
        k = 0;
        while k < self.count {
            let m = self.members[k];
            let mut name = [0u8; PATH];
            let b = self.get(m.name);
            let length = b.len();
            name[..length].copy_from_slice(b);
            let long = if self.long(k) {
                let here = long_at;
                long_at += length as u64 + 2;
                Some(here)
            } else {
                None
            };
            Archive::write_member(system, &mut output, &name[..length], long, m.size)?;
            if !self.thin {
                self.contents(system, old, k, &mut output)?;
                Archive::write_end(system, &mut output, m.size)?;
            }
            k += 1;
        }
        output.finish(system).map_err(Error::Window)?;
        Ok(())
    }

    fn long(&self, k: usize) -> bool {
        let name = self.get(self.members[k].name);
        if self.thin || name.len() > 15 {
            return true;
        }
        let mut i = 0;
        while i < name.len() {
            if name[i] == b'/' || name[i] == b' ' {
                return true;
            }
            i += 1;
        }
        false
    }

    fn stored(&self, k: usize) -> u64 {
        if self.thin {
            HEADER
        } else {
            Archive::member_size(self.members[k].size)
        }
    }

    fn contents(
        &mut self,
        system: &mut System,
        old: &mut Option<Input>,
        k: usize,
        output: &mut Output,
    ) -> Result<(), Error> {
        let m = self.members[k];
        let mut buffer = [0u8; 65536];
        if m.old != NONE {
            let input = match old {
                Some(i) => i,
                None => return Err(Error::Archive),
            };
            let mut done = 0u64;
            while done < m.size {
                let left = m.size - done;
                let n = if left < buffer.len() as u64 {
                    left as usize
                } else {
                    buffer.len()
                };
                if Reader::copy(system, input, m.old + done, &mut buffer[..n])? < n {
                    return Err(Error::Truncated);
                }
                output.write(system, &buffer[..n]).map_err(Error::Window)?;
                done += n as u64;
            }
            return Ok(());
        }
        let mut path = [0u8; PATH];
        let p = self.get(m.path);
        path[..p.len()].copy_from_slice(p);
        let file = match system.open(&path[..p.len()], Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(Error::Truncated),
        };
        let mut done = 0u64;
        loop {
            let n = match system.read(file, &mut buffer) {
                Ok(n) => n,
                Err(_) => {
                    system.close(file);
                    return Err(Error::Truncated);
                }
            };
            if n == 0 {
                break;
            }
            output.write(system, &buffer[..n]).map_err(Error::Window)?;
            done += n as u64;
        }
        system.close(file);
        if done != m.size {
            return Err(Error::Size);
        }
        Ok(())
    }
}

fn scan(
    system: &mut System,
    input: &mut Input,
    base: u64,
    output: &mut Option<&mut Output>,
) -> Result<(u64, u64), Error> {
    let elf = match Elf::open(system, input, base) {
        Ok(Some(e)) => e,
        Ok(None) | Err(Error::Format) | Err(Error::Truncated) => return Ok((0, 0)),
        Err(e) => return Err(e),
    };
    let mut name = [0u8; PATH];
    let mut count = 0u64;
    let mut bytes = 0u64;
    let total = elf.count();
    let mut k = 1;
    while k < total {
        let s = elf.symbol(system, input, k)?;
        k += 1;
        if !indexed(&s) {
            continue;
        }
        let n = elf.name(system, input, s.name, &mut name)?;
        if n == 0 {
            continue;
        }
        count += 1;
        bytes += n as u64 + 1;
        if let Some(out) = output {
            Archive::write_name(system, out, &name[..n])?;
        }
    }
    Ok((count, bytes))
}

fn number(field: &[u8]) -> Option<u64> {
    let mut v = 0u64;
    let mut i = 0;
    while i < field.len() && field[i].is_ascii_digit() {
        v = v.checked_mul(10)?.checked_add((field[i] - b'0') as u64)?;
        i += 1;
    }
    if i == 0 { None } else { Some(v) }
}

fn folder_join(folder: &[u8], name: &[u8], out: &mut [u8; PATH]) -> usize {
    if folder == b"." || name.starts_with(b"/") {
        return concat(&[name], out).unwrap_or(0);
    }
    join(folder, name, out).unwrap_or(0)
}

fn say_as(system: &mut System, runner: &[u8], parts: &[&[u8]]) {
    let _ = system.write(File::ERROR, runner);
    let _ = system.write(File::ERROR, b": ");
    let mut k = 0;
    while k < parts.len() {
        let _ = system.write(File::ERROR, parts[k]);
        k += 1;
    }
    let _ = system.write(File::ERROR, b"\n");
}

fn say(system: &mut System, parts: &[&[u8]]) {
    say_as(system, b"cap-compat-ar", parts);
}

const AR_HELP: &[u8] = b"\
Usage: cap-compat-ar [-]{dmpqrst}[abcDfiPsSTuvU] [member] archive [file...]
       cap-compat-ar [--thin] [options] archive [file...]
Cap ar-compatible archive tool.
Operations:
  d            Remove named members from the archive
  m[abi]       Reorder named members within the archive
  p            Write archive member contents to stdout
  q            Append files to the end of the archive
  r[abiu]      Insert or replace archive members
  s            Write or refresh the archive symbol table
  t            List member names stored in the archive
Modifiers:
  [a|b|i]      Position files after or before [member]
  c            Create archive silently when missing
  D            Write zeroed timestamps and owner IDs (default)
  P            Match member paths verbatim
  s            Include a symbol index in the archive
  S            Omit the archive symbol index
  T, --thin    Write a thin archive referencing external files
  u            Replace only members older than the input files
  U            Accepted for compatibility (Cap writes deterministic metadata)
  v            Print verbose progress
Options:
  -h, --help     Show this usage summary
  -V, --version  Print version information
";

const RANLIB_HELP: &[u8] = b"\
Usage: cap-compat-ranlib [options] archive...
Cap ranlib-compatible archive symbol index generator.
Options:
  -D                 Write deterministic zeroed index metadata (default)
  -U                 Accepted for compatibility (Cap writes deterministic metadata)
  -t                 Refresh the archive symbol index
  -h, --help         Show this usage summary
  -v, -V, --version  Print version information
";

pub struct Request {
    pub operation: Operation,
    pub place: Place,
    pub create_quietly: bool,
    pub full_paths: bool,
    pub thin: bool,
    pub verbose: bool,
    pub index: Option<bool>,
}

pub fn request(letters: &[u8]) -> Result<Request, u8> {
    let mut r = Request {
        operation: Operation::Index,
        place: Place::End,
        create_quietly: false,
        full_paths: false,
        thin: false,
        verbose: false,
        index: None,
    };
    let mut operation = false;
    let mut i = if !letters.is_empty() && letters[0] == b'-' {
        1
    } else {
        0
    };
    while i < letters.len() {
        let c = letters[i];
        i += 1;
        let op = match c {
            b'r' => Some(Operation::Replace),
            b'q' => Some(Operation::Quick),
            b'd' => Some(Operation::Delete),
            b'm' => Some(Operation::Move),
            b't' => Some(Operation::List),
            b'p' => Some(Operation::Print),
            _ => None,
        };
        if let Some(o) = op {
            if operation {
                return Err(c);
            }
            operation = true;
            r.operation = o;
            continue;
        }
        match c {
            b'c' => r.create_quietly = true,
            b'D' | b'u' | b'U' => {}
            b'P' => r.full_paths = true,
            b'T' => r.thin = true,
            b'v' => r.verbose = true,
            b'S' => r.index = Some(false),
            b's' => r.index = Some(true),
            b'a' => r.place = Place::After,
            b'b' | b'i' => r.place = Place::Before,
            _ => return Err(c),
        }
    }
    if !operation && r.index != Some(true) {
        return Err(b'?');
    }
    Ok(r)
}

fn print_members(
    system: &mut System,
    ar: &Ar,
    archive: &[u8],
    line: &Words,
    from: usize,
    verbose: bool,
) -> i32 {
    let mut old: Option<Input> = None;
    let mut old_file: Option<File> = None;
    if !ar.thin
        && let Ok(f) = system.open(archive, Access::Read)
    {
        match Input::new(system, f, None, 16) {
            Ok(i) => {
                old = Some(i);
                old_file = Some(f);
            }
            Err(_) => system.close(f),
        }
    }
    let all = from >= line.count();
    let mut buffer = [0u8; 65536];
    let mut k = 0;
    while k < ar.count {
        let m = ar.members[k];
        k += 1;
        let shown = if ar.thin {
            ar.get(m.path)
        } else {
            ar.get(m.name)
        };
        if !all {
            let mut matched = false;
            let mut j = from;
            while j < line.count() {
                let mut want = [0u8; PATH];
                let wn = ar.name_for(line.get(j), &mut want);
                if ar.get(m.name) == &want[..wn] || shown == line.get(j) {
                    matched = true;
                    break;
                }
                j += 1;
            }
            if !matched {
                continue;
            }
        }
        if verbose {
            let _ = system.write(File::OUTPUT, b"\n<");
            let _ = system.write(File::OUTPUT, shown);
            let _ = system.write(File::OUTPUT, b">\n\n");
        }
        if m.old != NONE {
            if let Some(input) = &mut old {
                let mut done = 0u64;
                while done < m.size {
                    let left = m.size - done;
                    let n = if left < buffer.len() as u64 {
                        left as usize
                    } else {
                        buffer.len()
                    };
                    match Reader::copy(system, input, m.old + done, &mut buffer[..n]) {
                        Ok(got) if got > 0 => {
                            let _ = system.write(File::OUTPUT, &buffer[..got]);
                            done += got as u64;
                        }
                        _ => break,
                    }
                }
            }
        } else {
            let mut path = [0u8; PATH];
            let p = ar.get(m.path);
            path[..p.len()].copy_from_slice(p);
            if let Ok(f) = system.open(&path[..p.len()], Access::Read) {
                loop {
                    match system.read(f, &mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let _ = system.write(File::OUTPUT, &buffer[..n]);
                        }
                    }
                }
                system.close(f);
            }
        }
    }
    if let Some(mut i) = old {
        i.finish();
    }
    if let Some(f) = old_file {
        system.close(f);
    }
    0
}

pub fn run(system: &mut System, line: &Words) -> i32 {
    let mut force_thin = false;
    let mut color = Color::Automatic;
    let mut idx = 0;
    while idx < line.count() {
        let a = line.get(idx);
        if a == b"--color" {
            if idx + 1 < line.count()
                && let Some(c) = Color::parse(line.get(idx + 1))
            {
                color = c;
                idx += 2;
                continue;
            }
            write_error_parts(
                system,
                b"cap-compat-ar",
                color,
                b"C001",
                &[b"--color takes auto, always or never"],
            );
            return 1;
        }
        if a.starts_with(b"--color=") {
            if let Some(c) = Color::parse(&a[8..]) {
                color = c;
                idx += 1;
                continue;
            }
            write_error_parts(
                system,
                b"cap-compat-ar",
                color,
                b"C001",
                &[b"--color takes auto, always or never"],
            );
            return 1;
        }
        if a == b"--help" || a == b"-h" {
            let eff = if color != Color::Automatic {
                color
            } else {
                scan_color(line)
            };
            write_help_colored(system, eff, AR_HELP);
            return 0;
        }
        if a == b"--version" || a == b"-V" {
            let _ = system.write(File::OUTPUT, b"GNU ar (Cap cap-compat-ar) ");
            let _ = system.write(File::OUTPUT, BINUTILS);
            let _ = system.write(File::OUTPUT, b"\n");
            return 0;
        }
        if a == b"--thin" {
            force_thin = true;
            idx += 1;
            continue;
        }
        break;
    }
    if idx >= line.count() {
        write_error_parts(
            system,
            b"cap-compat-ar",
            color,
            b"",
            &[b"no operation given"],
        );
        return 1;
    }
    let mut r = match request(line.get(idx)) {
        Ok(r) => r,
        Err(c) => {
            let one = [c];
            write_error_parts(
                system,
                b"cap-compat-ar",
                color,
                b"C001",
                &[
                    b"unsupported operation or modifier '",
                    if c == b'?' { b"(none)" } else { &one },
                    b"' in '",
                    line.get(idx),
                    b"'",
                ],
            );
            return 1;
        }
    };
    if force_thin {
        r.thin = true;
    }
    let mut next = idx + 1;
    while next < line.count() && line.get(next) == b"--thin" {
        r.thin = true;
        next += 1;
    }
    let relative_to = if r.place != Place::End {
        if next >= line.count() {
            say(system, &[b"error: the position member is missing"]);
            return 1;
        }
        let pos = next;
        next += 1;
        Some(pos)
    } else {
        None
    };
    while next < line.count() && line.get(next) == b"--thin" {
        r.thin = true;
        next += 1;
    }
    if next >= line.count() {
        say(system, &[b"error: no archive given"]);
        return 1;
    }
    let archive = line.get(next);
    next += 1;
    let mut ar = Ar::new();
    let mut folder = [0u8; PATH];
    let fl = normalise(dirname(archive), &mut folder);
    ar.folder[..fl].copy_from_slice(&folder[..fl]);
    ar.folder_length = fl;
    ar.full_paths = r.full_paths;
    let exists = match ar.load(system, archive) {
        Ok(e) => e,
        Err(_) => {
            say(system, &[archive, b": file format not recognized"]);
            return 1;
        }
    };
    if !exists {
        if r.operation != Operation::Replace && r.operation != Operation::Quick {
            say(system, &[archive, b": No such file or directory"]);
            return 1;
        }
        ar.thin = r.thin;
        if !r.create_quietly {
            say(system, &[b"creating ", archive]);
        }
    } else if r.thin && !ar.thin && ar.count > 0 {
        say(
            system,
            &[archive, b": cannot convert an existing archive to thin"],
        );
        return 1;
    } else if r.thin {
        ar.thin = true;
    }
    ar.index = r.index != Some(false);
    if r.operation == Operation::List {
        let mut k = 0;
        while k < ar.count {
            let m = ar.members[k];
            let shown = if ar.thin {
                ar.get(m.path)
            } else {
                ar.get(m.name)
            };
            if r.verbose {
                let mut sz = [0u8; 24];
                let sn = decimal(m.size, &mut sz);
                let _ = system.write(File::OUTPUT, b"rw-r--r-- 0/0 ");
                let _ = system.write(File::OUTPUT, &sz[..sn]);
                let _ = system.write(File::OUTPUT, b" Jan  1 00:00 1970 ");
            }
            let _ = system.write(File::OUTPUT, shown);
            let _ = system.write(File::OUTPUT, b"\n");
            k += 1;
        }
        return 0;
    }
    if r.operation == Operation::Print {
        return print_members(system, &ar, archive, line, next, r.verbose);
    }
    let mut position = ar.count;
    if let Some(p) = relative_to {
        match ar.find(line.get(p)) {
            Some(k) => position = if r.place == Place::After { k + 1 } else { k },
            None => {
                say(system, &[line.get(p), b": no entry in archive"]);
                return 1;
            }
        }
    }
    match r.operation {
        Operation::Replace | Operation::Quick => {
            while next < line.count() {
                let given = line.get(next);
                next += 1;
                let replace = r.operation == Operation::Replace;
                let before = ar.count;
                match ar.add(system, given, position, replace) {
                    Ok(_) => {
                        position += ar.count - before;
                    }
                    Err(Error::Limit) => {
                        say(system, &[given, b": too many members or too long a name"]);
                        return 1;
                    }
                    Err(_) => {
                        say(system, &[given, b": No such file or directory"]);
                        return 1;
                    }
                }
            }
        }
        Operation::Delete | Operation::Move => {
            let mut moved = 0;
            while next < line.count() {
                let given = line.get(next);
                next += 1;
                let k = match ar.find(given) {
                    Some(k) => k,
                    None => {
                        say(system, &[given, b": no entry in archive"]);
                        return 1;
                    }
                };
                let m = ar.remove(k);
                if k < position {
                    position -= 1;
                }
                if r.operation == Operation::Move {
                    ar.insert(position + moved, m);
                    moved += 1;
                }
            }
        }
        _ => {}
    }
    write_with_runner(system, &mut ar, archive, b"cap-compat-ar")
}

pub fn run_ranlib(system: &mut System, line: &Words) -> i32 {
    let mut archives = Words::new();
    let mut end_of_options = false;
    let mut color = Color::Automatic;
    let mut i = 0;
    while i < line.count() {
        let a = line.get(i);
        i += 1;
        if !end_of_options && !a.is_empty() && a[0] == b'-' {
            if a == b"--" {
                end_of_options = true;
                continue;
            }
            if a == b"--color" {
                if i < line.count()
                    && let Some(c) = Color::parse(line.get(i))
                {
                    color = c;
                    i += 1;
                    continue;
                }
                write_error_parts(
                    system,
                    b"cap-compat-ranlib",
                    color,
                    b"C001",
                    &[b"--color takes auto, always or never"],
                );
                return 1;
            }
            if a.starts_with(b"--color=") {
                if let Some(c) = Color::parse(&a[8..]) {
                    color = c;
                    continue;
                }
                write_error_parts(
                    system,
                    b"cap-compat-ranlib",
                    color,
                    b"C001",
                    &[b"--color takes auto, always or never"],
                );
                return 1;
            }
            if a == b"-h" || a == b"--help" {
                let eff = if color != Color::Automatic {
                    color
                } else {
                    scan_color(line)
                };
                write_help_colored(system, eff, RANLIB_HELP);
                return 0;
            }
            if a == b"-V" || a == b"-v" || a == b"--version" {
                let _ = system.write(File::OUTPUT, b"GNU ranlib (Cap cap-compat-ranlib) ");
                let _ = system.write(File::OUTPUT, BINUTILS);
                let _ = system.write(File::OUTPUT, b"\n");
                return 0;
            }
            if a == b"-D" || a == b"-U" || a == b"-t" {
                continue;
            }
            write_error_parts(
                system,
                b"cap-compat-ranlib",
                color,
                b"C001",
                &[b"unrecognized command-line option '", a, b"'"],
            );
            return 1;
        }
        let _ = archives.add(a);
    }
    if archives.count() == 0 {
        write_error_parts(
            system,
            b"cap-compat-ranlib",
            color,
            b"",
            &[b"no archive given"],
        );
        return 1;
    }
    let mut k = 0;
    while k < archives.count() {
        let archive = archives.get(k);
        k += 1;
        let mut ar = Ar::new();
        let mut folder = [0u8; PATH];
        let fl = normalise(dirname(archive), &mut folder);
        ar.folder[..fl].copy_from_slice(&folder[..fl]);
        ar.folder_length = fl;
        let exists = match ar.load(system, archive) {
            Ok(e) => e,
            Err(_) => {
                say_as(
                    system,
                    b"cap-compat-ranlib",
                    &[archive, b": file format not recognized"],
                );
                return 1;
            }
        };
        if !exists {
            say_as(
                system,
                b"cap-compat-ranlib",
                &[archive, b": No such file or directory"],
            );
            return 1;
        }
        ar.index = true;
        let status = write_with_runner(system, &mut ar, archive, b"cap-compat-ranlib");
        if status != 0 {
            return status;
        }
    }
    0
}

fn write_with_runner(system: &mut System, ar: &mut Ar, archive: &[u8], runner: &[u8]) -> i32 {
    let mut old: Option<Input> = None;
    let mut old_file: Option<File> = None;
    if let Ok(f) = system.open(archive, Access::Read) {
        match Input::new(system, f, None, 16) {
            Ok(i) => {
                old = Some(i);
                old_file = Some(f);
            }
            Err(_) => system.close(f),
        }
    }
    let folder = dirname(archive);
    let target = match system.open(folder, Access::Temporary) {
        Ok(t) => t,
        Err(_) => {
            say_as(
                system,
                runner,
                &[folder, b": cannot make a temporary file there"],
            );
            return 1;
        }
    };
    let result = ar.write(system, &mut old, target);
    if let Some(mut i) = old {
        i.finish();
    }
    if let Some(f) = old_file {
        system.close(f);
    }
    if result.is_err() {
        system.close(target);
        say_as(
            system,
            runner,
            &[
                archive,
                b": cannot be written (a member is missing, changed or too large)",
            ],
        );
        return 1;
    }
    let copied = copy_back(system, target, archive);
    system.close(target);
    if copied.is_err() {
        say_as(system, runner, &[archive, b": cannot be written"]);
        return 1;
    }
    0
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
