// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod unsupported;

mod emit;
mod expr;
mod lexer;
mod sections;
mod statements;

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::text::path::dirname;
use crate::image::Image;
use crate::options::{Options, PATH};
use crate::script::unsupported::Unsupported;

const MARKS: usize = 64;
const NAMES: usize = 32768;
const REGIONS: usize = 16;
const SEARCH_DIRS: usize = 32;
pub const SECTIONS: usize = 1024;
pub const SIZE: usize = 1 << 20;

#[derive(Clone, Copy)]
enum Expr {
    AddrOffset {
        offset: i64,
        sec: (usize, usize),
    },
    Align(u64),
    Complex,
    Diff {
        lhs: (usize, usize),
        lhs_dot: bool,
        rhs: (usize, usize),
    },
    Dot(i64),
    Num(u64),
    Sizeof {
        sec: (usize, usize),
    },
    SizeofHeaders,
    Sym {
        name: (usize, usize),
        offset: i64,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    End,
    Punctuation,
    Word,
}

#[derive(Clone, Copy)]
struct Region {
    name: (usize, usize),
    origin: Option<u64>,
    used: bool,
}

pub struct Script {
    at: usize,
    cli_entry_given: bool,
    last_out: Option<(usize, usize)>,
    length: usize,
    line: u32,
    load_offset_emitted: bool,
    mark_count: usize,
    marks: [(usize, usize); MARKS],
    names: [u8; NAMES],
    names_used: usize,
    order: [(usize, usize, i32); SECTIONS],
    order_count: usize,
    peeked: Option<Token>,
    pending_align: Option<u64>,
    pending_start: Option<u64>,
    region_count: usize,
    regions: [Region; REGIONS],
    script_dir: [u8; PATH],
    script_dir_length: usize,
    search_dir_count: usize,
    search_dirs: [(usize, usize); SEARCH_DIRS],
    text: [u8; SIZE],
    version_local: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Token {
    end: usize,
    kind: Kind,
    line: u32,
    start: usize,
}

impl Region {
    const EMPTY: Region = Region {
        name: (0, 0),
        origin: None,
        used: false,
    };
}

impl Script {
    pub fn apply(&mut self, system: &mut System, options: &mut Options) -> Result<(), Unsupported> {
        self.cli_entry_given = options.entry_given;
        self.parse_script(system, options)?;
        if self.version_local && options.image == Image::Shared && !options.symbolic {
            options.symbolic = true;
        }
        Ok(())
    }

    pub fn buffer(&mut self) -> &mut [u8; SIZE] {
        &mut self.text
    }

    pub(super) fn find_region(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.region_count {
            let (s, e) = self.regions[i].name;
            if &self.text[s..e] == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn load(&mut self, system: &mut System, path: &[u8]) -> Result<(), &'static [u8]> {
        let opened = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(b"cannot read the linker script"),
        };
        let mut length = 0usize;
        loop {
            match system.read(opened, &mut self.text[length..]) {
                Ok(0) => break,
                Ok(n) => length += n,
                Err(_) => break,
            }
            if length == SIZE {
                system.close(opened);
                return Err(b"the linker script is over 1 MiB");
            }
        }
        system.close(opened);
        self.length = length;
        self.set_script_dir(dirname(path));
        Ok(())
    }

    pub fn new() -> Script {
        Script {
            at: 0,
            cli_entry_given: false,
            last_out: None,
            length: 0,
            line: 1,
            load_offset_emitted: false,
            mark_count: 0,
            marks: [(0, 0); MARKS],
            names: [0; NAMES],
            names_used: 0,
            order: [(0, 0, -1); SECTIONS],
            order_count: 0,
            peeked: None,
            pending_align: None,
            pending_start: None,
            region_count: 0,
            regions: [Region::EMPTY; REGIONS],
            script_dir: [0; PATH],
            script_dir_length: 0,
            search_dir_count: 0,
            search_dirs: [(0, 0); SEARCH_DIRS],
            text: [0; SIZE],
            version_local: false,
        }
    }

    pub(super) fn save_name(&mut self, s: &[u8]) -> (usize, usize) {
        let start = self.names_used;
        let len = if start + s.len() <= NAMES {
            s.len()
        } else {
            NAMES - start
        };
        self.names[start..start + len].copy_from_slice(&s[..len]);
        self.names_used += len;
        (start, start + len)
    }

    pub(super) fn save_sub_name(&mut self, base: &[u8], idx: u32) -> (usize, usize) {
        let mut buf = [0u8; 256];
        let bl = if base.len() > 240 { 240 } else { base.len() };
        buf[..bl].copy_from_slice(&base[..bl]);
        buf[bl] = b'.';
        let dl = decimal(idx as u64, &mut buf[bl + 1..]);
        self.save_name(&buf[..bl + 1 + dl])
    }

    pub(super) fn save_text_name(&mut self, s: usize, e: usize) -> (usize, usize) {
        let start = self.names_used;
        let want = e - s;
        let len = if start + want <= NAMES {
            want
        } else {
            NAMES - start
        };
        self.names[start..start + len].copy_from_slice(&self.text[s..s + len]);
        self.names_used += len;
        (start, start + len)
    }

    pub fn set_length(&mut self, length: usize) {
        self.length = if length > SIZE { SIZE } else { length };
    }

    pub fn set_script_dir(&mut self, dir: &[u8]) {
        let n = if dir.len() > PATH { PATH } else { dir.len() };
        self.script_dir[..n].copy_from_slice(&dir[..n]);
        self.script_dir_length = n;
    }

    pub fn slice(&self, start: usize, end: usize) -> &[u8] {
        if start <= end && end <= self.length {
            &self.text[start..end]
        } else {
            b""
        }
    }

    pub fn version_local(&self) -> bool {
        self.version_local
    }
}
