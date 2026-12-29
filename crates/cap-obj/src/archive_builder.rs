// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::byte_stream::ByteStream;
use cap_common::text::path::{basename, concat, dirname, join};
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common_elf::archive::{Archive, HEADER, MAGIC, THIN};
use cap_common_elf::error::Error;
use cap_common_elf::reader::Reader;

use crate::archive_member::{ArchiveMember, EMPTY, NONE};
use crate::elf_symbols::ElfSymbols;

pub const MEMBERS: usize = 16384;
pub const PATH: usize = 4096;
pub const TEXT: usize = 1 << 20;

pub struct ArchiveBuilder {
    count: usize,
    folder: [u8; PATH],
    folder_length: usize,
    full_paths: bool,
    index: bool,
    members: [ArchiveMember; MEMBERS],
    text: [u8; TEXT],
    thin: bool,
    used: usize,
}

impl ArchiveBuilder {
    pub fn add(
        &mut self,
        system: &mut System,
        given: &[u8],
        at: usize,
        replace: bool,
    ) -> Result<usize, Error> {
        let mut clean = [0u8; PATH];
        let c = ArchiveBuilder::normalise(given, &mut clean);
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

    pub fn add_path(&mut self, path: &[u8], size: u64, at: usize) -> Result<usize, Error> {
        let mut name = [0u8; PATH];
        let n = self.name_for(path, &mut name);
        if n == 0 {
            return Err(Error::Limit);
        }
        let p = self.keep(path).ok_or(Error::Limit)?;
        let q = self.keep(&name[..n]).ok_or(Error::Limit)?;
        let member = ArchiveMember {
            name: q,
            names: 0,
            old: NONE,
            path: p,
            size,
            symbols: 0,
        };
        if !self.insert(at, member) {
            return Err(Error::Limit);
        }
        Ok(at + 1)
    }

    pub fn copy_member_to(
        &self,
        system: &mut System,
        old: &mut Option<Input>,
        k: usize,
        target: File,
    ) {
        let m = self.members[k];
        let mut buffer = [0u8; 65536];
        if m.old != NONE {
            if let Some(input) = old {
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
                            let _ = system.write(target, &buffer[..got]);
                            done += got as u64;
                        }
                        _ => break,
                    }
                }
            }
        } else {
            let mut path = [0u8; PATH];
            let p = self.get(m.path);
            path[..p.len()].copy_from_slice(p);
            if let Ok(f) = system.open(&path[..p.len()], Access::Read) {
                loop {
                    match system.read(f, &mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let _ = system.write(target, &buffer[..n]);
                        }
                    }
                }
                system.close(f);
            }
        }
    }

    pub fn count(&self) -> usize {
        self.count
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

    pub fn full_paths(&self) -> bool {
        self.full_paths
    }

    pub fn get(&self, at: (u32, u32)) -> &[u8] {
        &self.text[at.0 as usize..at.1 as usize]
    }

    pub fn index(&self) -> bool {
        self.index
    }

    pub fn insert(&mut self, at: usize, member: ArchiveMember) -> bool {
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

    pub fn member(&self, k: usize) -> ArchiveMember {
        self.members[k]
    }

    pub fn member_name(&self, k: usize) -> &[u8] {
        self.get(self.members[k].name)
    }

    pub fn member_path(&self, k: usize) -> &[u8] {
        self.get(self.members[k].path)
    }

    pub fn member_shown(&self, k: usize) -> &[u8] {
        if self.thin {
            self.member_path(k)
        } else {
            self.member_name(k)
        }
    }

    pub fn name_for(&self, path: &[u8], out: &mut [u8; PATH]) -> usize {
        if self.thin {
            let mut clean = [0u8; PATH];
            let n = ArchiveBuilder::normalise(path, &mut clean);
            return ArchiveBuilder::relative(
                &self.folder[..self.folder_length],
                &clean[..n],
                out,
            );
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

    pub fn new() -> ArchiveBuilder {
        ArchiveBuilder {
            count: 0,
            folder: [0; PATH],
            folder_length: 0,
            full_paths: false,
            index: true,
            members: [EMPTY; MEMBERS],
            text: [0; TEXT],
            thin: false,
            used: 0,
        }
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

    pub fn remove(&mut self, at: usize) -> ArchiveMember {
        let m = self.members[at];
        let mut k = at;
        while k + 1 < self.count {
            self.members[k] = self.members[k + 1];
            k += 1;
        }
        self.count -= 1;
        m
    }

    pub fn set_folder(&mut self, archive_path: &[u8]) {
        let mut folder = [0u8; PATH];
        let fl = ArchiveBuilder::normalise(dirname(archive_path), &mut folder);
        self.folder[..fl].copy_from_slice(&folder[..fl]);
        self.folder_length = fl;
    }

    pub fn set_full_paths(&mut self, full_paths: bool) {
        self.full_paths = full_paths;
    }

    pub fn set_index(&mut self, index: bool) {
        self.index = index;
    }

    pub fn set_thin(&mut self, thin: bool) {
        self.thin = thin;
    }

    pub fn thin(&self) -> bool {
        self.thin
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

    pub fn write_to_path(&mut self, system: &mut System, archive: &[u8]) -> Result<(), Error> {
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
                if let Some(mut i) = old {
                    i.finish();
                }
                if let Some(f) = old_file {
                    system.close(f);
                }
                return Err(Error::Truncated);
            }
        };
        let result = self.write(system, &mut old, target);
        if let Some(mut i) = old {
            i.finish();
        }
        if let Some(f) = old_file {
            system.close(f);
        }
        if let Err(e) = result {
            system.close(target);
            return Err(e);
        }
        let copied = copy_file_contents(system, target, archive);
        system.close(target);
        if copied.is_err() {
            return Err(Error::Truncated);
        }
        Ok(())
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

    fn keep(&mut self, bytes: &[u8]) -> Option<(u32, u32)> {
        if self.used + bytes.len() > TEXT {
            return None;
        }
        let start = self.used;
        self.text[start..start + bytes.len()].copy_from_slice(bytes);
        self.used += bytes.len();
        Some((start as u32, self.used as u32))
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
        let fl = ArchiveBuilder::normalise(dirname(path), &mut folder);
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
                let c = ArchiveBuilder::normalise(&joined[..j], &mut clean);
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
            let member = ArchiveMember {
                name,
                names: 0,
                old: m.data,
                path: (0, 0),
                size: m.size,
                symbols: 0,
            };
            if !self.insert(self.count, member) {
                return Err(Error::Limit);
            }
        }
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

    fn stored(&self, k: usize) -> u64 {
        if self.thin {
            HEADER
        } else {
            Archive::member_size(self.members[k].size)
        }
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
}

fn copy_file_contents(system: &mut System, from: File, path: &[u8]) -> Result<(), i32> {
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

fn folder_join(folder: &[u8], name: &[u8], out: &mut [u8; PATH]) -> usize {
    if folder == b"." || name.starts_with(b"/") {
        return concat(&[name], out).unwrap_or(0);
    }
    join(folder, name, out).unwrap_or(0)
}

fn number(field: &[u8]) -> Option<u64> {
    let mut s = ByteStream::new(field);
    s.u64_decimal()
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

fn scan(
    system: &mut System,
    input: &mut Input,
    base: u64,
    output: &mut Option<&mut Output>,
) -> Result<(u64, u64), Error> {
    let elf = match ElfSymbols::open(system, input, base) {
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
        if !ElfSymbols::is_indexed(&s) {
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
