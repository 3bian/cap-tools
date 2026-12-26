// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::text::field::Field;
use cap_common::text::words::one_of;
use cap_common::window::hash_index::{DEFAULT_INDEX_PAGES, HashIndex, hash_bytes};
use cap_common::window::store::Store;
use cap_common_riscv::encoding::registers::{
    CALLEE_SAVED, FLOAT_CALLEE_SAVED, float_name, integer_name,
};
use cap_common_riscv::mnemonic::{is_branch, is_store};

const OWN: [&[u8]; 19] = [
    b"param",
    b"slot",
    b"result",
    b"label",
    b"loc",
    b"call",
    b"return",
    b"return-address",
    b"va-start-ptr",
    b"cmpxchg.w",
    b"cmpxchg.d",
    b"cmpxchg.m",
    b"cmpxchg.y",
    b"cmpxchg.c",
    b"vnot.v",
    b"function",
    b"asm-operands",
    b"scope-push",
    b"scope-pop",
];

const CALLER_REGS: [u8; 6] = [10, 11, 12, 13, 14, 5];

const SLOT_POOL: usize = 512;

const ABORT: [&[u8]; 6] = [
    b"jalr",
    b"jr",
    b"cjalr",
    b"cjr",
    b"label-address",
    b"tagbody",
];

const LABEL_JUMPS: [&[u8]; 3] = [b"jal", b"j", b"cjal"];

const MOST: u32 = 1 << 20;
const CAP_BIT: u32 = 1 << 31;
const REGALLOC_STEP_CAP: u64 = 2_000_000;
const REGALLOC_INTERVAL_CAP: u32 = 16384;

const INTERVAL: usize = 12;
const SEEN: u32 = 1;
const OWNED: u32 = 2;
const USED_FIRST: u32 = 4;
const FLOAT_SEEN: u32 = 8;
const NON_FLOAT: u32 = 16;
const FLOAT_DOUBLE: u32 = 32;
const FLOAT_SINGLE: u32 = 64;
const IS_FLOAT_ALLOC: u32 = 128;
const IS_CALLER_ALLOC: u32 = 256;
const IS_SLOT_REMAP: u32 = 512;
const MIN_ARG_SHIFT: u32 = 12;
const MIN_ARG_MASK: u32 = 7 << MIN_ARG_SHIFT;
const SINGLE_CALL_ARG: u32 = 2048;
const GIVEN: u32 = 15;

const GC_ITEMS: usize = 4096;
const GC_TABLE: usize = 8192;

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    h | 1
}

fn has_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let last = hay.len() - needle.len();
    let mut i = 0;
    while i <= last {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'$'
}

fn is_root_function(name: &[u8], line: &[u8], keep_c_always_inline: bool) -> bool {
    if has_bytes(line, b":entry true")
        || has_bytes(line, b":libcall")
        || has_bytes(line, b":export true")
        || has_bytes(line, b":section ")
        || has_bytes(line, b":constructor")
        || has_bytes(line, b":destructor")
        || has_bytes(line, b":interrupt")
        || has_bytes(line, b":naked true")
        || has_bytes(line, b":used true")
    {
        return true;
    }
    if has_bytes(line, b":private true")
        || (!keep_c_always_inline && has_bytes(line, b":inline :always"))
        || has_bytes(line, b":cpp/in-class true")
        || has_bytes(line, b":cpp/template true")
        || name.starts_with(b"_ZN12_GLOBAL__N_")
        || name.starts_with(b"_ZNK12_GLOBAL__N_")
        || has_bytes(name, b"__cap_lambda_")
    {
        return false;
    }
    true
}

fn is_root_global(name: &[u8], line: &[u8]) -> bool {
    if has_bytes(line, b":section ")
        || has_bytes(line, b":export true")
        || has_bytes(line, b":init-array")
        || has_bytes(line, b":used true")
        || name.starts_with(b"__default_")
        || name.starts_with(b"__export")
    {
        return true;
    }
    if has_bytes(line, b":private true")
        || name.starts_with(b"_ZN12_GLOBAL__N_")
        || name.starts_with(b"_ZNK12_GLOBAL__N_")
        || name.starts_with(b"str.")
    {
        return false;
    }
    true
}

fn is_clobber_head(head: &[u8]) -> bool {
    head == b"call"
        || head == b"return"
        || head == b"param"
        || head == b"asm-text"
        || head == b"asm-operands"
        || head.starts_with(b"cmpxchg")
        || head.starts_with(b"amo")
        || head.starts_with(b"lr.")
        || head.starts_with(b"sc.")
}

fn format_slot(cap: bool, n: u32, buf: &mut [u8; 16]) -> usize {
    let mut i = 0;
    buf[i] = b'%';
    i += 1;
    if cap {
        buf[i] = b'c';
        i += 1;
    }
    let mut digits = [0u8; 10];
    let mut d = 0;
    let mut v = n;
    if v == 0 {
        digits[0] = b'0';
        d = 1;
    } else {
        while v > 0 {
            digits[d] = b'0' + (v % 10) as u8;
            v /= 10;
            d += 1;
        }
    }
    while d > 0 {
        d -= 1;
        buf[i] = digits[d];
        i += 1;
    }
    i
}

fn integer_register(word: &[u8]) -> Option<u32> {
    if word.len() < 2 || word.len() > 8 || word[0] != b'%' {
        return None;
    }
    let mut n = 0u32;
    let mut i = 1;
    while i < word.len() {
        if !word[i].is_ascii_digit() {
            return None;
        }
        n = n * 10 + (word[i] - b'0') as u32;
        i += 1;
    }
    Some(n)
}

fn capability_register(word: &[u8]) -> Option<u32> {
    if word.len() < 3 || word.len() > 9 || word[0] != b'%' || word[1] != b'c' {
        return None;
    }
    let mut n = 0u32;
    let mut i = 2;
    while i < word.len() {
        if !word[i].is_ascii_digit() {
            return None;
        }
        n = n * 10 + (word[i] - b'0') as u32;
        i += 1;
    }
    Some(n)
}

fn is_float_move_head(head: &[u8]) -> Option<bool> {
    match head {
        b"fmv.x.d" | b"fmv.d.x" => Some(true),
        b"fmv.x.w" | b"fmv.w.x" => Some(false),
        _ => None,
    }
}

fn is_float_only(flags: u32) -> bool {
    flags & SEEN != 0
        && flags & OWNED == 0
        && flags & FLOAT_SEEN != 0
        && flags & NON_FLOAT == 0
        && ((flags & FLOAT_DOUBLE != 0) != (flags & FLOAT_SINGLE != 0))
}

fn delimiter(b: u8) -> bool {
    b == b' '
        || b == b'\t'
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b','
}

const LINE: usize = 16384;

const TOKENS: usize = 512;

struct Tokens {
    start: [u16; TOKENS],
    end: [u16; TOKENS],
    count: usize,
}

fn tokens(line: &[u8], t: &mut Tokens) {
    t.count = 0;
    let mut i = 0;
    while i < line.len() {
        let b = line[i];
        if b == b';' {
            return;
        }
        if b == b'"' {
            i += 1;
            while i < line.len() && line[i] != b'"' {
                if line[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        if delimiter(b) {
            i += 1;
            continue;
        }
        let s = i;
        while i < line.len() && !delimiter(line[i]) && line[i] != b'"' {
            i += 1;
        }
        if t.count < TOKENS {
            t.start[t.count] = s as u16;
            t.end[t.count] = i as u16;
            t.count += 1;
        }
    }
}

pub struct Allocate {
    text: Bytes,
    lines: Store,
    intervals: Store,
    cap_intervals: Store,
    labels: Store,
    label_index: HashIndex,
    jumps: Store,
    loops: Store,
    clobbers: [u32; 4096],
    clobber_count: usize,
    gc_hashes: [u64; GC_ITEMS],
    gc_head: [u32; GC_ITEMS],
    gc_live: [u8; GC_ITEMS],
    gc_table: [u16; GC_TABLE],
    gc_count: usize,
    gc_edges: Store,
    gc_enabled: bool,
    starts: Store,
    order: Store,
    registers: usize,
    xlen: u64,
    entry_align: u64,
    line: [u8; LINE],
    out: [u8; 65536],
    out_length: usize,
}

impl Allocate {
    pub fn new(
        system: &mut System,
        directory: &[u8],
        registers: usize,
        xlen: u64,
        entry_align: u64,
    ) -> Result<Allocate, Error> {
        let w = Error::Window;
        Ok(Allocate {
            text: Bytes::new(system, directory, 4).map_err(w)?,
            lines: Store::new(system, directory, 8, 2).map_err(w)?,
            intervals: Store::new(system, directory, INTERVAL, 4).map_err(w)?,
            cap_intervals: Store::new(system, directory, INTERVAL, 4).map_err(w)?,
            labels: Store::new(system, directory, 16, 2).map_err(w)?,
            label_index: HashIndex::new(system, directory, DEFAULT_INDEX_PAGES).map_err(w)?,
            jumps: Store::new(system, directory, 16, 2).map_err(w)?,
            loops: Store::new(system, directory, 8, 2).map_err(w)?,
            clobbers: [0; 4096],
            clobber_count: 0,
            gc_hashes: [0; GC_ITEMS],
            gc_head: [u32::MAX; GC_ITEMS],
            gc_live: [0; GC_ITEMS],
            gc_table: [0; GC_TABLE],
            gc_count: 0,
            gc_edges: Store::new(system, directory, 12, 2).map_err(w)?,
            gc_enabled: false,
            starts: Store::new(system, directory, 4, 2).map_err(w)?,
            order: Store::new(system, directory, 4, 2).map_err(w)?,
            registers: if registers > 11 { 11 } else { registers },
            xlen,
            entry_align,
            line: [0; LINE],
            out: [0; 65536],
            out_length: 0,
        })
    }

    pub fn finish(&mut self, system: &mut System) {
        self.text.finish(system);
        self.lines.finish(system);
        self.intervals.finish(system);
        self.cap_intervals.finish(system);
        self.labels.finish(system);
        self.label_index.finish(system);
        self.jumps.finish(system);
        self.loops.finish(system);
        self.gc_edges.finish(system);
        self.starts.finish(system);
        self.order.finish(system);
    }

    fn emit(&mut self, system: &mut System, output: File, bytes: &[u8]) -> Result<(), Error> {
        if self.out_length + bytes.len() > self.out.len() {
            self.flush(system, output)?;
        }
        if bytes.len() > self.out.len() {
            return match system.write(output, bytes) {
                Ok(()) => Ok(()),
                Err(e) => Err(Error::Window(cap_common::window::error::Error::System(e))),
            };
        }
        self.out[self.out_length..self.out_length + bytes.len()].copy_from_slice(bytes);
        self.out_length += bytes.len();
        Ok(())
    }

    fn flush(&mut self, system: &mut System, output: File) -> Result<(), Error> {
        if self.out_length > 0 {
            let n = self.out_length;
            self.out_length = 0;
            if let Err(e) = system.write(output, &self.out[..n]) {
                return Err(Error::Window(cap_common::window::error::Error::System(e)));
            }
        }
        Ok(())
    }

    fn gc_find(&self, h: u64) -> Option<usize> {
        let mask = GC_TABLE - 1;
        let mut idx = (h as usize) & mask;
        let mut step = 0;
        while step < GC_TABLE {
            let e = self.gc_table[idx];
            if e == 0 {
                return None;
            }
            let id = (e - 1) as usize;
            if self.gc_hashes[id] == h {
                return Some(id);
            }
            idx = (idx + 1) & mask;
            step += 1;
        }
        None
    }

    fn gc_add_item(&mut self, h: u64, is_root: bool) -> Option<usize> {
        if let Some(id) = self.gc_find(h) {
            if is_root {
                self.gc_live[id] = 1;
            }
            return Some(id);
        }
        if self.gc_count >= GC_ITEMS {
            self.gc_enabled = false;
            return None;
        }
        let id = self.gc_count;
        self.gc_count += 1;
        self.gc_hashes[id] = h;
        self.gc_head[id] = u32::MAX;
        self.gc_live[id] = if is_root { 1 } else { 0 };
        let mask = GC_TABLE - 1;
        let mut idx = (h as usize) & mask;
        let mut step = 0;
        while step < GC_TABLE {
            if self.gc_table[idx] == 0 {
                self.gc_table[idx] = (id + 1) as u16;
                return Some(id);
            }
            idx = (idx + 1) & mask;
            step += 1;
        }
        self.gc_enabled = false;
        None
    }

    fn gc_add_edge(&mut self, system: &mut System, from: usize, to_hash: u64) -> Result<(), Error> {
        let mut rec = [0u8; 12];
        rec[..8].copy_from_slice(&to_hash.to_le_bytes());
        Field::put32(&mut rec, 8, self.gc_head[from]);
        let idx = self.gc_edges.length() as u32;
        self.gc_edges.add(system, &rec).map_err(Error::Window)?;
        self.gc_head[from] = idx;
        Ok(())
    }

    fn gc_scan_file(&mut self, system: &mut System, input: File) -> Result<(), Error> {
        self.gc_count = 0;
        self.gc_edges.truncate(0);
        let mut ti = 0;
        while ti < GC_TABLE {
            self.gc_table[ti] = 0;
            ti += 1;
        }
        self.gc_enabled = true;
        let mut chunk = [0u8; 4096];
        let mut length = 0usize;
        let mut cur_fn: Option<usize> = None;
        let mut cur_global: Option<usize> = None;
        let mut is_c_module = false;
        let mut root_refs = [0u64; 2048];
        let mut root_ref_count = 0usize;
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        loop {
            let n = match system.read(input, &mut chunk) {
                Ok(n) => n,
                Err(e) => return Err(Error::Window(cap_common::window::error::Error::System(e))),
            };
            let mut i = 0;
            while i < n {
                let b = chunk[i];
                i += 1;
                if b != b'\n' {
                    if length < LINE {
                        self.line[length] = b;
                        length += 1;
                    }
                    continue;
                }
                let line = self.line;
                let text = &line[..length];
                length = 0;
                if !self.gc_enabled || text.is_empty() {
                    continue;
                }
                tokens(text, &mut t);
                if t.count == 0 {
                    continue;
                }
                let head = &text[t.start[0] as usize..t.end[0] as usize];
                if head == b"ns" {
                    is_c_module =
                        has_bytes(text, b":language :c") || has_bytes(text, b":language :c++");
                } else if head == b"function" && t.count >= 2 {
                    let name = &text[t.start[1] as usize..t.end[1] as usize];
                    cur_global = None;
                    cur_fn =
                        self.gc_add_item(fnv1a(name), is_root_function(name, text, is_c_module));
                } else if head == b"end-function" {
                    cur_fn = None;
                } else if head == b"global" && t.count >= 2 {
                    let name = &text[t.start[1] as usize..t.end[1] as usize];
                    cur_fn = None;
                    cur_global = self.gc_add_item(fnv1a(name), is_root_global(name, text));
                } else if (head == b"address" || head == b"capability") && t.count >= 2 {
                    if let Some(g) = cur_global {
                        let tok1 = &text[t.start[1] as usize..t.end[1] as usize];
                        let sym = if tok1 == b"+" && t.count >= 3 {
                            &text[t.start[2] as usize..t.end[2] as usize]
                        } else {
                            tok1
                        };
                        self.gc_add_edge(system, g, fnv1a(sym))?;
                    }
                } else if head == b"part" && t.count >= 3 {
                    let sub = &text[t.start[1] as usize..t.end[1] as usize];
                    let arr = &text[t.start[2] as usize..t.end[2] as usize];
                    if let Some(sid) = self.gc_add_item(fnv1a(sub), false) {
                        self.gc_add_edge(system, sid, fnv1a(arr))?;
                    }
                } else if head == b"bytes" {
                } else if head == b"defalias" && t.count >= 3 {
                    cur_global = None;
                    let last = t.count - 1;
                    let tgt = &text[t.start[last] as usize..t.end[last] as usize];
                    if root_ref_count < root_refs.len() {
                        root_refs[root_ref_count] = fnv1a(tgt);
                        root_ref_count += 1;
                    }
                } else if head == b"asm-text" || head == b"asm-global" {
                    if cur_fn.is_none() {
                        cur_global = None;
                    }
                    let mut p = 0;
                    while p < text.len() {
                        if is_ident_byte(text[p]) {
                            let s = p;
                            while p < text.len() && is_ident_byte(text[p]) {
                                p += 1;
                            }
                            if p - s >= 2 {
                                let h = fnv1a(&text[s..p]);
                                if let Some(f) = cur_fn {
                                    self.gc_add_edge(system, f, h)?;
                                } else if root_ref_count < root_refs.len() {
                                    root_refs[root_ref_count] = h;
                                    root_ref_count += 1;
                                }
                            }
                        } else {
                            p += 1;
                        }
                    }
                } else if let Some(f) = cur_fn {
                    if head == b"call" && t.count >= 2 {
                        let sym = &text[t.start[1] as usize..t.end[1] as usize];
                        if !sym.starts_with(b"%") {
                            self.gc_add_edge(system, f, fnv1a(sym))?;
                        }
                    } else if head == b"addr" && t.count >= 4 {
                        let kind = &text[t.start[2] as usize..t.end[2] as usize];
                        if kind == b"global" || kind == b"function" || kind == b"entry" {
                            let sym = &text[t.start[3] as usize..t.end[3] as usize];
                            self.gc_add_edge(system, f, fnv1a(sym))?;
                        }
                    }
                } else {
                    cur_global = None;
                }
            }
            if n == 0 {
                break;
            }
        }
        if system.seek(input, 0).is_err() {
            self.gc_enabled = false;
            return Ok(());
        }
        if !self.gc_enabled || self.gc_count == 0 {
            self.gc_enabled = false;
            return Ok(());
        }
        let mut r = 0;
        while r < root_ref_count {
            if let Some(id) = self.gc_find(root_refs[r]) {
                self.gc_live[id] = 1;
            }
            r += 1;
        }
        let mut queue = [0u16; GC_ITEMS];
        let mut qh = 0usize;
        let mut qt = 0usize;
        let mut id = 0;
        while id < self.gc_count {
            if self.gc_live[id] != 0 {
                queue[qt] = id as u16;
                qt += 1;
            }
            id += 1;
        }
        if qt == 0 {
            self.gc_enabled = false;
            return Ok(());
        }
        while qh < qt {
            let u = queue[qh] as usize;
            qh += 1;
            let mut e = self.gc_head[u];
            while e != u32::MAX {
                let mut rec = [0u8; 12];
                self.gc_edges
                    .get(system, e as u64, &mut rec)
                    .map_err(Error::Window)?;
                let target_h = u64::from_le_bytes([
                    rec[0], rec[1], rec[2], rec[3], rec[4], rec[5], rec[6], rec[7],
                ]);
                let next_e = Field::get32(&rec, 8);
                if let Some(v) = self.gc_find(target_h)
                    && self.gc_live[v] == 0
                {
                    self.gc_live[v] = 1;
                    queue[qt] = v as u16;
                    qt += 1;
                }
                e = next_e;
            }
        }
        Ok(())
    }

    fn gc_is_live(&self, name: &[u8]) -> bool {
        if !self.gc_enabled {
            return true;
        }
        match self.gc_find(fnv1a(name)) {
            Some(id) => self.gc_live[id] != 0,
            None => true,
        }
    }

    pub fn run(&mut self, system: &mut System, input: File, output: File) -> Result<(), Error> {
        self.gc_scan_file(system, input)?;
        let mut chunk = [0u8; 4096];
        let mut length = 0usize;
        let mut long = false;
        let mut inside = false;
        let mut skipping_fn = false;
        let mut skipping_global = false;
        loop {
            let n = match system.read(input, &mut chunk) {
                Ok(n) => n,
                Err(e) => return Err(Error::Window(cap_common::window::error::Error::System(e))),
            };
            let mut i = 0;
            while i < n {
                let b = chunk[i];
                i += 1;
                if b != b'\n' {
                    if length < LINE {
                        self.line[length] = b;
                        length += 1;
                    } else {
                        long = true;
                    }
                    continue;
                }
                if skipping_fn {
                    if self.line[..length].starts_with(b"(end-function") {
                        skipping_fn = false;
                    }
                    length = 0;
                    long = false;
                    continue;
                }
                if !inside && self.gc_enabled {
                    let text = &self.line[..length];
                    if text.starts_with(b"(function ") {
                        skipping_global = false;
                        let mut t = Tokens {
                            start: [0; TOKENS],
                            end: [0; TOKENS],
                            count: 0,
                        };
                        tokens(text, &mut t);
                        if t.count >= 2
                            && !self.gc_is_live(&text[t.start[1] as usize..t.end[1] as usize])
                        {
                            skipping_fn = true;
                            length = 0;
                            long = false;
                            continue;
                        }
                    } else if text.starts_with(b"(global ") {
                        let mut t = Tokens {
                            start: [0; TOKENS],
                            end: [0; TOKENS],
                            count: 0,
                        };
                        tokens(text, &mut t);
                        if t.count >= 2
                            && !self.gc_is_live(&text[t.start[1] as usize..t.end[1] as usize])
                        {
                            skipping_global = true;
                            length = 0;
                            long = false;
                            continue;
                        }
                        skipping_global = false;
                    } else if skipping_global
                        && (text.starts_with(b"(bytes ")
                            || text.starts_with(b"(address ")
                            || text.starts_with(b"(capability ")
                            || text.starts_with(b"(part "))
                    {
                        length = 0;
                        long = false;
                        continue;
                    } else {
                        skipping_global = false;
                    }
                }
                inside = self.one_line(system, output, length, long, inside, true)?;
                length = 0;
                long = false;
            }
            if n == 0 {
                break;
            }
        }
        if length > 0 && !skipping_fn && !skipping_global {
            inside = self.one_line(system, output, length, long, inside, false)?;
        }
        if inside {
            self.write_function(system, output, false)?;
        }
        self.flush(system, output)
    }

    fn one_line(
        &mut self,
        system: &mut System,
        output: File,
        length: usize,
        long: bool,
        inside: bool,
        newline: bool,
    ) -> Result<bool, Error> {
        let w = Error::Window;
        let line = self.line;
        let text = &line[..length];
        if !inside && !text.starts_with(b"(function ") {
            self.emit(system, output, text)?;
            if newline {
                self.emit(system, output, b"\n")?;
            }
            return Ok(false);
        }
        if !inside {
            self.text.clear();
            self.lines.truncate(0);
        }
        let mut record = [0u8; 8];
        let at = self.text.length();
        record[..4].copy_from_slice(&(at as u32).to_le_bytes());
        let mark: u32 = if long { 1 << 31 } else { 0 };
        Field::put32(&mut record, 4, length as u32 | mark);
        self.lines.add(system, &record).map_err(w)?;
        self.text.add(system, text).map_err(w)?;
        if text.starts_with(b"(end-function") {
            self.write_function(system, output, true)?;
            return Ok(false);
        }
        Ok(true)
    }

    fn load(&mut self, system: &mut System, i: u64) -> Result<Option<usize>, Error> {
        let mut record = [0u8; 8];
        self.lines
            .get(system, i, &mut record)
            .map_err(Error::Window)?;
        let at = Field::get32(&record, 0) as u64;
        let n = Field::get32(&record, 4);
        if n & (1 << 31) != 0 {
            return Ok(None);
        }
        let n = n as usize;
        let mut line = [0u8; LINE];
        self.text
            .copy(system, at, &mut line[..n])
            .map_err(Error::Window)?;
        self.line[..n].copy_from_slice(&line[..n]);
        Ok(Some(n))
    }

    fn interval(&mut self, system: &mut System, n: u32) -> Result<[u8; INTERVAL], Error> {
        let mut r = [0u8; INTERVAL];
        if (n as u64) < self.intervals.length() {
            self.intervals
                .get(system, n as u64, &mut r)
                .map_err(Error::Window)?;
        }
        Ok(r)
    }

    fn set_interval(
        &mut self,
        system: &mut System,
        n: u32,
        r: &[u8; INTERVAL],
    ) -> Result<(), Error> {
        let zero = [0u8; INTERVAL];
        while self.intervals.length() <= n as u64 {
            self.intervals.add(system, &zero).map_err(Error::Window)?;
        }
        self.intervals
            .set(system, n as u64, r)
            .map_err(Error::Window)
    }

    fn cap_interval(&mut self, system: &mut System, n: u32) -> Result<[u8; INTERVAL], Error> {
        let mut r = [0u8; INTERVAL];
        if (n as u64) < self.cap_intervals.length() {
            self.cap_intervals
                .get(system, n as u64, &mut r)
                .map_err(Error::Window)?;
        }
        Ok(r)
    }

    fn set_cap_interval(
        &mut self,
        system: &mut System,
        n: u32,
        r: &[u8; INTERVAL],
    ) -> Result<(), Error> {
        let zero = [0u8; INTERVAL];
        while self.cap_intervals.length() <= n as u64 {
            self.cap_intervals
                .add(system, &zero)
                .map_err(Error::Window)?;
        }
        self.cap_intervals
            .set(system, n as u64, r)
            .map_err(Error::Window)
    }

    fn get_any_interval(
        &mut self,
        system: &mut System,
        cap: bool,
        n: u32,
    ) -> Result<[u8; INTERVAL], Error> {
        if cap {
            self.cap_interval(system, n)
        } else {
            self.interval(system, n)
        }
    }

    fn set_any_interval(
        &mut self,
        system: &mut System,
        cap: bool,
        n: u32,
        r: &[u8; INTERVAL],
    ) -> Result<(), Error> {
        if cap {
            self.set_cap_interval(system, n, r)
        } else {
            self.set_interval(system, n, r)
        }
    }

    fn promote_slots(&mut self, system: &mut System) -> Result<(u32, u32, [u64; 6]), Error> {
        const MAX_SLOTS: usize = 256;
        const SNAME: usize = 64;
        let no_promo = (u32::MAX, u32::MAX, [0u64; 6]);
        let cap_size = (self.xlen * 2) as u8;
        let count = self.lines.length();
        let mut names = [[0u8; SNAME]; MAX_SLOTS];
        let mut lens = [0u8; MAX_SLOTS];
        let mut sizes = [0u8; MAX_SLOTS];
        let mut kinds = [0u8; MAX_SLOTS];
        let mut param_reg = [255u8; MAX_SLOTS];
        let mut param_cls = [0u8; MAX_SLOTS];
        let mut stores = [0u16; MAX_SLOTS];
        let mut loads = [0u16; MAX_SLOTS];
        let mut refs = [0u16; MAX_SLOTS];
        let mut decl_line = [0u32; MAX_SLOTS];
        let mut first_store = [u32::MAX; MAX_SLOTS];
        let mut first_load = [u32::MAX; MAX_SLOTS];
        let mut vregs = [0u32; MAX_SLOTS];
        let mut scount = 0usize;
        let mut overflow = false;
        let mut allow_params = true;
        let mut param_stopped = false;
        let mut next_arg_reg = 0u8;
        let mut insert_at = 0u64;
        let mut max_int = 0u32;
        let mut max_cap = 0u32;
        let w = Error::Window;
        self.labels.truncate(0);
        self.jumps.truncate(0);
        self.loops.truncate(0);
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        let mut i = 0u64;
        while i < count {
            let n = match self.load(system, i)? {
                Some(n) => n,
                None => return Ok(no_promo),
            };
            let line = self.line;
            let line = &line[..n];
            tokens(line, &mut t);
            if t.count == 0 || t.count == TOKENS {
                if t.count == TOKENS {
                    return Ok(no_promo);
                }
                i += 1;
                continue;
            }
            let head = &line[t.start[0] as usize..t.end[0] as usize];
            if one_of(head, &ABORT) || head == b"asm-text" || head == b"asm-operands" {
                return Ok(no_promo);
            }
            if head == b"function"
                && (has_bytes(line, b":naked true") || has_bytes(line, b":variadic true"))
            {
                allow_params = false;
            }
            if head == b"va-start-ptr" {
                allow_params = false;
            }
            if head == b"label" && t.count >= 2 {
                let mut lr = [0u8; 8];
                let mut record = [0u8; 16];
                self.lines.get(system, i, &mut lr).map_err(w)?;
                Field::put32(&mut record, 0, i as u32);
                let off = Field::get32(&lr, 0) as u64 + t.start[1] as u64;
                record[4..12].copy_from_slice(&off.to_le_bytes());
                Field::put32(&mut record, 12, (t.end[1] - t.start[1]) as u32);
                self.labels.add(system, &record).map_err(w)?;
            }
            if (is_branch(head) || one_of(head, &LABEL_JUMPS)) && t.count >= 2 {
                let last = t.count - 1;
                let mut lr = [0u8; 8];
                let mut record = [0u8; 16];
                self.lines.get(system, i, &mut lr).map_err(w)?;
                Field::put32(&mut record, 0, i as u32);
                let off = Field::get32(&lr, 0) as u64 + t.start[last] as u64;
                record[4..12].copy_from_slice(&off.to_le_bytes());
                Field::put32(&mut record, 12, (t.end[last] - t.start[last]) as u32);
                self.jumps.add(system, &record).map_err(w)?;
            }
            if head == b"function" || head == b"param" || head == b"result" {
                insert_at = i + 1;
            }
            if (head == b"slot" || head == b"param") && t.count >= 4 {
                let sw = &line[t.start[1] as usize..t.end[1] as usize];
                let szw = &line[t.start[2] as usize..t.end[2] as usize];
                let mut preg = 255u8;
                let mut pcls = 0u8;
                let sz: u8 = if head == b"param" {
                    let cw = if t.count >= 5 {
                        &line[t.start[4] as usize..t.end[4] as usize]
                    } else {
                        b""
                    };
                    if !param_stopped && cw == b"int" {
                        let r = next_arg_reg;
                        next_arg_reg = next_arg_reg.saturating_add(1);
                        if r < 6 {
                            let s = if szw == b"1" {
                                1
                            } else if szw == b"4" && self.xlen == 4 {
                                4
                            } else if szw == b"8" && self.xlen == 8 {
                                8
                            } else {
                                0
                            };
                            if s != 0 {
                                preg = r;
                                pcls = 1;
                            }
                            s
                        } else {
                            param_stopped = true;
                            0
                        }
                    } else if !param_stopped && cw == b"cap" {
                        let r = next_arg_reg;
                        next_arg_reg = next_arg_reg.saturating_add(1);
                        if r < 6 {
                            let s = if (szw == b"8" && cap_size == 8)
                                || (szw == b"16" && cap_size == 16)
                            {
                                cap_size
                            } else {
                                0
                            };
                            if s != 0 {
                                preg = r;
                                pcls = 2;
                            }
                            s
                        } else {
                            param_stopped = true;
                            0
                        }
                    } else if cw == b"nothing" || cw == b"none" || cw == b"float" {
                        0
                    } else if !param_stopped && cw == b"flat" {
                        let mut fk = 5;
                        while fk < t.count {
                            let fw = &line[t.start[fk] as usize..t.end[fk] as usize];
                            if fw == b"int" || fw == b"cap" {
                                next_arg_reg = next_arg_reg.saturating_add(1);
                            }
                            fk += 1;
                        }
                        if next_arg_reg >= 6 {
                            param_stopped = true;
                        }
                        0
                    } else {
                        param_stopped = true;
                        0
                    }
                } else if szw == b"1" {
                    1
                } else if szw == b"4" {
                    4
                } else if szw == b"8" {
                    8
                } else if szw == b"16" {
                    16
                } else {
                    0
                };
                if sw.len() <= SNAME {
                    let mut dup = false;
                    let mut si = 0;
                    while si < scount {
                        if lens[si] as usize == sw.len() && &names[si][..sw.len()] == sw {
                            kinds[si] = 255;
                            refs[si] = refs[si].saturating_add(1);
                            dup = true;
                            break;
                        }
                        si += 1;
                    }
                    if !dup {
                        if scount < MAX_SLOTS {
                            names[scount][..sw.len()].copy_from_slice(sw);
                            lens[scount] = sw.len() as u8;
                            sizes[scount] = sz;
                            param_reg[scount] = preg;
                            param_cls[scount] = pcls;
                            decl_line[scount] = i as u32;
                            if sz == 0 {
                                kinds[scount] = 255;
                            }
                            scount += 1;
                        } else {
                            overflow = true;
                        }
                    }
                }
            }
            let mut k = 1;
            while k < t.count {
                let w = &line[t.start[k] as usize..t.end[k] as usize];
                if let Some(v) = integer_register(w) {
                    if v > max_int {
                        max_int = v;
                    }
                } else if let Some(v) = capability_register(w)
                    && v > max_cap
                {
                    max_cap = v;
                }
                k += 1;
            }
            i += 1;
        }
        let orig_max_int = max_int;
        let orig_max_cap = max_cap;
        if scount == 0 || overflow {
            return Ok(no_promo);
        }
        self.find_loops(system)?;
        i = 0;
        while i < count {
            let n = match self.load(system, i)? {
                Some(n) => n,
                None => return Ok(no_promo),
            };
            let line = self.line;
            let line = &line[..n];
            tokens(line, &mut t);
            if t.count == 0 {
                i += 1;
                continue;
            }
            let head = &line[t.start[0] as usize..t.end[0] as usize];
            if head == b"label" || head == b"slot" || head == b"param" || head == b"loc" {
                i += 1;
                continue;
            }
            let mut k = 1;
            while k < t.count {
                let w = &line[t.start[k] as usize..t.end[k] as usize];
                if w == b"slot" && k + 1 < t.count {
                    let sname = &line[t.start[k + 1] as usize..t.end[k + 1] as usize];
                    let mut si = 0;
                    while si < scount {
                        if lens[si] as usize == sname.len() && &names[si][..sname.len()] == sname {
                            refs[si] = refs[si].saturating_add(1);
                            if kinds[si] != 255 {
                                let ok_shape = t.count == 5
                                    && k == 2
                                    && &line[t.start[4] as usize..t.end[4] as usize] == b"0";
                                let rw = if ok_shape {
                                    &line[t.start[1] as usize..t.end[1] as usize]
                                } else {
                                    b""
                                };
                                let ok_int_load = ok_shape && integer_register(rw).is_some();
                                let ok_int_store =
                                    ok_shape && (integer_register(rw).is_some() || rw == b"zero");
                                let ok_cap = ok_shape && capability_register(rw).is_some();
                                if ((head == b"lw" && ok_int_load)
                                    || (head == b"sw" && ok_int_store))
                                    && sizes[si] == 4
                                    && self.xlen == 4
                                    && (param_reg[si] == 255 || param_cls[si] == 1)
                                    && (kinds[si] == 0 || kinds[si] == 1)
                                {
                                    kinds[si] = 1;
                                    if head == b"sw" {
                                        if stores[si] == 0 {
                                            first_store[si] = i as u32;
                                        }
                                        stores[si] = stores[si].saturating_add(1);
                                    } else {
                                        if loads[si] == 0 {
                                            first_load[si] = i as u32;
                                        }
                                        loads[si] = loads[si].saturating_add(1);
                                    }
                                } else if ((head == b"ld" && ok_int_load)
                                    || (head == b"sd" && ok_int_store))
                                    && sizes[si] == 8
                                    && self.xlen == 8
                                    && (param_reg[si] == 255 || param_cls[si] == 1)
                                    && (kinds[si] == 0 || kinds[si] == 3)
                                {
                                    kinds[si] = 3;
                                    if head == b"sd" {
                                        if stores[si] == 0 {
                                            first_store[si] = i as u32;
                                        }
                                        stores[si] = stores[si].saturating_add(1);
                                    } else {
                                        if loads[si] == 0 {
                                            first_load[si] = i as u32;
                                        }
                                        loads[si] = loads[si].saturating_add(1);
                                    }
                                } else if ((head == b"lbu" && ok_int_load)
                                    || (head == b"sb" && ok_int_store))
                                    && sizes[si] == 1
                                    && (param_reg[si] == 255 || param_cls[si] == 1)
                                    && (kinds[si] == 0 || kinds[si] == 4)
                                {
                                    kinds[si] = 4;
                                    if head == b"sb" {
                                        if stores[si] == 0 {
                                            first_store[si] = i as u32;
                                        }
                                        stores[si] = stores[si].saturating_add(1);
                                    } else {
                                        if loads[si] == 0 {
                                            first_load[si] = i as u32;
                                        }
                                        loads[si] = loads[si].saturating_add(1);
                                    }
                                } else if ok_cap
                                    && (head == b"lc" || head == b"sc")
                                    && sizes[si] == cap_size
                                    && (param_reg[si] == 255 || param_cls[si] == 2)
                                    && (kinds[si] == 0 || kinds[si] == 2)
                                {
                                    kinds[si] = 2;
                                    if head == b"sc" {
                                        if stores[si] == 0 {
                                            first_store[si] = i as u32;
                                        }
                                        stores[si] = stores[si].saturating_add(1);
                                    } else {
                                        if loads[si] == 0 {
                                            first_load[si] = i as u32;
                                        }
                                        loads[si] = loads[si].saturating_add(1);
                                    }
                                } else {
                                    kinds[si] = 255;
                                }
                            }
                            break;
                        }
                        si += 1;
                    }
                }
                k += 1;
            }
            i += 1;
        }
        let mut promoted = 0usize;
        let mut param_copies: [usize; 6] = [usize::MAX; 6];
        let mut param_copy_count = 0usize;
        let mut unused_slots = 0usize;
        let mut si = 0;
        while si < scount {
            if param_reg[si] != 255 {
                if !allow_params || kinds[si] == 255 {
                    kinds[si] = 255;
                } else if loads[si] == 0 && stores[si] == 0 {
                    kinds[si] = 254;
                    unused_slots += 1;
                } else if kinds[si] == 1 || kinds[si] == 2 || kinds[si] == 3 || kinds[si] == 4 {
                    let ok = if kinds[si] == 2 {
                        max_cap += 1;
                        if max_cap < MOST {
                            vregs[si] = max_cap;
                            true
                        } else {
                            false
                        }
                    } else {
                        max_int += 1;
                        if max_int < MOST {
                            vregs[si] = max_int;
                            true
                        } else {
                            false
                        }
                    };
                    if ok {
                        param_copies[param_reg[si] as usize] = si;
                        param_copy_count += 1;
                        promoted += 1;
                    } else {
                        kinds[si] = 255;
                    }
                } else {
                    kinds[si] = 255;
                }
            } else if refs[si] == 0 {
                kinds[si] = 254;
                unused_slots += 1;
            } else if (kinds[si] == 1 || kinds[si] == 2 || kinds[si] == 3 || kinds[si] == 4)
                && stores[si] == 1
                && first_store[si] < first_load[si]
            {
                let mut crosses_loop_head = false;
                let mut li = 0u64;
                while li < self.loops.length() {
                    let mut lr = [0u8; 8];
                    self.loops.get(system, li, &mut lr).map_err(w)?;
                    let top = Field::get32(&lr, 0);
                    if decl_line[si] < top && top <= first_store[si] {
                        crosses_loop_head = true;
                        break;
                    }
                    li += 1;
                }
                if !crosses_loop_head {
                    if kinds[si] == 2 {
                        max_cap += 1;
                        if max_cap < MOST {
                            vregs[si] = max_cap;
                            promoted += 1;
                        } else {
                            kinds[si] = 255;
                        }
                    } else {
                        max_int += 1;
                        if max_int < MOST {
                            vregs[si] = max_int;
                            promoted += 1;
                        } else {
                            kinds[si] = 255;
                        }
                    }
                }
            }
            si += 1;
        }
        let ssa_max_int = max_int;
        let ssa_max_cap = max_cap;
        si = 0;
        while si < scount {
            if param_reg[si] == 255 && vregs[si] == 0 && kinds[si] != 254 {
                if (kinds[si] == 1 || kinds[si] == 2 || kinds[si] == 3 || kinds[si] == 4)
                    && stores[si] > 0
                {
                    if kinds[si] == 2 {
                        max_cap += 1;
                        if max_cap < MOST {
                            vregs[si] = max_cap;
                            promoted += 1;
                        } else {
                            kinds[si] = 255;
                        }
                    } else {
                        max_int += 1;
                        if max_int < MOST {
                            vregs[si] = max_int;
                            promoted += 1;
                        } else {
                            kinds[si] = 255;
                        }
                    }
                } else {
                    kinds[si] = 255;
                }
            }
            si += 1;
        }
        let _ = (orig_max_int, orig_max_cap);
        if promoted == 0 && unused_slots == 0 {
            return Ok(no_promo);
        }
        i = 0;
        while i < count {
            let n = match self.load(system, i)? {
                Some(n) => n,
                None => return Ok((ssa_max_int, ssa_max_cap, [0u64; 6])),
            };
            let line = self.line;
            let line = &line[..n];
            tokens(line, &mut t);
            if t.count == 0 {
                i += 1;
                continue;
            }
            let head = &line[t.start[0] as usize..t.end[0] as usize];
            if head == b"slot" && t.count >= 4 {
                let sw = &line[t.start[1] as usize..t.end[1] as usize];
                let mut si = 0;
                while si < scount {
                    if param_reg[si] == 255
                        && (vregs[si] != 0 || kinds[si] == 254)
                        && lens[si] as usize == sw.len()
                        && &names[si][..sw.len()] == sw
                    {
                        let mut rec = [0u8; 8];
                        self.lines.get(system, i, &mut rec).map_err(w)?;
                        Field::put32(&mut rec, 4, 0);
                        self.lines.set(system, i, &rec).map_err(w)?;
                        break;
                    }
                    si += 1;
                }
            } else if head == b"param" && t.count >= 5 {
                let sw = &line[t.start[1] as usize..t.end[1] as usize];
                let mut si = 0;
                while si < scount {
                    if param_reg[si] != 255
                        && (vregs[si] != 0 || kinds[si] == 254)
                        && lens[si] as usize == sw.len()
                        && &names[si][..sw.len()] == sw
                    {
                        let cw = &line[t.start[4] as usize..t.end[4] as usize];
                        let mut out = [0u8; 128];
                        let mut ol = 0usize;
                        let pfx = b"(param ";
                        out[ol..ol + pfx.len()].copy_from_slice(pfx);
                        ol += pfx.len();
                        out[ol..ol + sw.len()].copy_from_slice(sw);
                        ol += sw.len();
                        let mid = b" 0 0 ";
                        out[ol..ol + mid.len()].copy_from_slice(mid);
                        ol += mid.len();
                        out[ol..ol + cw.len()].copy_from_slice(cw);
                        ol += cw.len();
                        out[ol] = b')';
                        ol += 1;
                        let new_at = self.text.length();
                        self.text.add(system, &out[..ol]).map_err(w)?;
                        let mut rec = [0u8; 8];
                        Field::put32(&mut rec, 0, new_at as u32);
                        Field::put32(&mut rec, 4, ol as u32);
                        self.lines.set(system, i, &rec).map_err(w)?;
                        break;
                    }
                    si += 1;
                }
            } else if t.count == 5 && &line[t.start[2] as usize..t.end[2] as usize] == b"slot" {
                let sname = &line[t.start[3] as usize..t.end[3] as usize];
                let mut si = 0;
                while si < scount {
                    if vregs[si] != 0
                        && lens[si] as usize == sname.len()
                        && &names[si][..sname.len()] == sname
                    {
                        let rw = &line[t.start[1] as usize..t.end[1] as usize];
                        let mut vbuf = [0u8; 16];
                        let vlen = format_slot(kinds[si] == 2, vregs[si], &mut vbuf);
                        let mut out = [0u8; 128];
                        let mut ol = 0usize;
                        let is_store_op =
                            head == b"sw" || head == b"sd" || head == b"sc" || head == b"sb";
                        let is_byte_store = head == b"sb";
                        let op: &[u8] = if kinds[si] == 2 {
                            b"(cmove "
                        } else if is_byte_store {
                            b"(andi "
                        } else {
                            b"(addi "
                        };
                        out[ol..ol + op.len()].copy_from_slice(op);
                        ol += op.len();
                        if is_store_op {
                            out[ol..ol + vlen].copy_from_slice(&vbuf[..vlen]);
                            ol += vlen;
                            out[ol] = b' ';
                            ol += 1;
                            out[ol..ol + rw.len()].copy_from_slice(rw);
                            ol += rw.len();
                        } else {
                            out[ol..ol + rw.len()].copy_from_slice(rw);
                            ol += rw.len();
                            out[ol] = b' ';
                            ol += 1;
                            out[ol..ol + vlen].copy_from_slice(&vbuf[..vlen]);
                            ol += vlen;
                        }
                        if is_byte_store {
                            out[ol..ol + 5].copy_from_slice(b" 255)");
                            ol += 5;
                        } else if kinds[si] != 2 {
                            out[ol..ol + 3].copy_from_slice(b" 0)");
                            ol += 3;
                        } else {
                            out[ol] = b')';
                            ol += 1;
                        }
                        let new_at = self.text.length();
                        self.text.add(system, &out[..ol]).map_err(w)?;
                        let mut rec = [0u8; 8];
                        Field::put32(&mut rec, 0, new_at as u32);
                        Field::put32(&mut rec, 4, ol as u32);
                        self.lines.set(system, i, &rec).map_err(w)?;
                        break;
                    }
                    si += 1;
                }
            }
            i += 1;
        }
        let mut init_caller_busy = [0u64; 6];
        if param_copy_count > 0 {
            let zero = [0u8; 8];
            let mut k = 0usize;
            while k < param_copy_count {
                self.lines.add(system, &zero).map_err(w)?;
                k += 1;
            }
            let shift = param_copy_count as u64;
            let mut j = count;
            while j > insert_at {
                j -= 1;
                let mut rec = [0u8; 8];
                self.lines.get(system, j, &mut rec).map_err(w)?;
                self.lines.set(system, j + shift, &rec).map_err(w)?;
            }
            let mut pos = insert_at;
            let mut r = 6usize;
            while r > 0 {
                r -= 1;
                let si = param_copies[r];
                if si == usize::MAX {
                    continue;
                }
                if r < 5 {
                    init_caller_busy[r] = pos;
                }
                let mut vbuf = [0u8; 16];
                let vlen = format_slot(kinds[si] == 2, vregs[si], &mut vbuf);
                let aname = integer_name(10 + r as u8);
                let mut out = [0u8; 64];
                let mut ol = 0usize;
                let op: &[u8] = if kinds[si] == 2 {
                    b"(cmove "
                } else if kinds[si] == 4 {
                    b"(andi "
                } else {
                    b"(addi "
                };
                out[ol..ol + op.len()].copy_from_slice(op);
                ol += op.len();
                out[ol..ol + vlen].copy_from_slice(&vbuf[..vlen]);
                ol += vlen;
                out[ol] = b' ';
                ol += 1;
                out[ol..ol + aname.len()].copy_from_slice(aname);
                ol += aname.len();
                if kinds[si] == 4 {
                    out[ol..ol + 5].copy_from_slice(b" 255)");
                    ol += 5;
                } else if kinds[si] != 2 {
                    out[ol..ol + 3].copy_from_slice(b" 0)");
                    ol += 3;
                } else {
                    out[ol] = b')';
                    ol += 1;
                }
                let new_at = self.text.length();
                self.text.add(system, &out[..ol]).map_err(w)?;
                let mut rec = [0u8; 8];
                Field::put32(&mut rec, 0, new_at as u32);
                Field::put32(&mut rec, 4, ol as u32);
                self.lines.set(system, pos, &rec).map_err(w)?;
                pos += 1;
            }
        }
        Ok((ssa_max_int, ssa_max_cap, init_caller_busy))
    }

    fn write_function(
        &mut self,
        system: &mut System,
        output: File,
        allocate: bool,
    ) -> Result<(), Error> {
        let (orig_max_int, orig_max_cap, init_caller_busy) = if allocate && self.registers > 0 {
            self.promote_slots(system)?
        } else {
            (u32::MAX, u32::MAX, [0u64; 6])
        };
        let given = allocate
            && self.registers > 0
            && self.analyse(system, orig_max_int, orig_max_cap, init_caller_busy)?;
        let count = self.lines.length();
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        let mut i = 0;
        while i < count {
            let mut record = [0u8; 8];
            self.lines
                .get(system, i, &mut record)
                .map_err(Error::Window)?;
            let at = Field::get32(&record, 0) as u64;
            let n = (Field::get32(&record, 4) & !(1 << 31)) as usize;
            if n == 0 {
                i += 1;
                continue;
            }
            let mut line = [0u8; LINE];
            let n = self
                .text
                .copy(system, at, &mut line[..n.min(LINE)])
                .map_err(Error::Window)?;
            if !given {
                self.emit(system, output, &line[..n])?;
                self.emit(system, output, b"\n")?;
                i += 1;
                continue;
            }
            tokens(&line[..n], &mut t);
            if t.count == 3 {
                let head = &line[t.start[0] as usize..t.end[0] as usize];
                let t1 = &line[t.start[1] as usize..t.end[1] as usize];
                let t2 = &line[t.start[2] as usize..t.end[2] as usize];
                if head == b"fmv.x.d" || head == b"fmv.x.w" {
                    if let Some(v) = integer_register(t1) {
                        let r = self.interval(system, v)?;
                        let flags = Field::get32(&r, 8);
                        if flags & IS_FLOAT_ALLOC != 0 && flags >> GIVEN != 0 {
                            let fname =
                                float_name(FLOAT_CALLEE_SAVED[((flags >> GIVEN) - 1) as usize]);
                            let op: &[u8] = if head == b"fmv.x.d" {
                                b"(fsgnj.d "
                            } else {
                                b"(fsgnj.s "
                            };
                            self.emit(system, output, op)?;
                            self.emit(system, output, fname)?;
                            self.emit(system, output, b" ")?;
                            self.emit(system, output, t2)?;
                            self.emit(system, output, b" ")?;
                            self.emit(system, output, t2)?;
                            self.emit(system, output, b")\n")?;
                            i += 1;
                            continue;
                        }
                    }
                } else if (head == b"fmv.d.x" || head == b"fmv.w.x")
                    && let Some(v) = integer_register(t2)
                {
                    let r = self.interval(system, v)?;
                    let flags = Field::get32(&r, 8);
                    if flags & IS_FLOAT_ALLOC != 0 && flags >> GIVEN != 0 {
                        let fname = float_name(FLOAT_CALLEE_SAVED[((flags >> GIVEN) - 1) as usize]);
                        let op: &[u8] = if head == b"fmv.d.x" {
                            b"(fsgnj.d "
                        } else {
                            b"(fsgnj.s "
                        };
                        self.emit(system, output, op)?;
                        self.emit(system, output, t1)?;
                        self.emit(system, output, b" ")?;
                        self.emit(system, output, fname)?;
                        self.emit(system, output, b" ")?;
                        self.emit(system, output, fname)?;
                        self.emit(system, output, b")\n")?;
                        i += 1;
                        continue;
                    }
                }
            }
            let mut from = 0usize;
            let mut k = 0;
            while k < t.count {
                let s = t.start[k] as usize;
                let e = t.end[k] as usize;
                if let Some(v) = integer_register(&line[s..e]) {
                    let r = self.interval(system, v)?;
                    let flags = Field::get32(&r, 8);
                    let given = flags >> GIVEN;
                    if flags & IS_FLOAT_ALLOC == 0 && given != 0 {
                        self.emit(system, output, &line[from..s])?;
                        if flags & IS_SLOT_REMAP != 0 {
                            let mut buf = [0u8; 16];
                            let n = format_slot(false, given, &mut buf);
                            self.emit(system, output, &buf[..n])?;
                        } else if flags & IS_CALLER_ALLOC != 0 {
                            let name = integer_name(CALLER_REGS[(given - 1) as usize]);
                            self.emit(system, output, name)?;
                        } else {
                            let idx = (given - 1) as usize;
                            let reg = if idx < self.registers {
                                CALLEE_SAVED[idx]
                            } else {
                                8
                            };
                            let name = integer_name(reg);
                            self.emit(system, output, name)?;
                        }
                        from = e;
                    }
                } else if let Some(v) = capability_register(&line[s..e]) {
                    let r = self.cap_interval(system, v)?;
                    let flags = Field::get32(&r, 8);
                    let given = flags >> GIVEN;
                    if given != 0 {
                        self.emit(system, output, &line[from..s])?;
                        if flags & IS_SLOT_REMAP != 0 {
                            let mut buf = [0u8; 16];
                            let n = format_slot(true, given, &mut buf);
                            self.emit(system, output, &buf[..n])?;
                        } else if flags & IS_CALLER_ALLOC != 0 {
                            let name = integer_name(CALLER_REGS[(given - 1) as usize]);
                            self.emit(system, output, name)?;
                        } else {
                            let idx = (given - 1) as usize;
                            let reg = if idx < self.registers {
                                CALLEE_SAVED[idx]
                            } else {
                                8
                            };
                            let name = integer_name(reg);
                            self.emit(system, output, name)?;
                        }
                        from = e;
                    }
                }
                k += 1;
            }
            self.emit(system, output, &line[from..n])?;
            self.emit(system, output, b"\n")?;
            i += 1;
        }
        Ok(())
    }

    fn analyse(
        &mut self,
        system: &mut System,
        orig_max_int: u32,
        orig_max_cap: u32,
        init_caller_busy: [u64; 6],
    ) -> Result<bool, Error> {
        let w = Error::Window;
        self.intervals.truncate(0);
        self.cap_intervals.truncate(0);
        self.labels.truncate(0);
        self.jumps.truncate(0);
        self.loops.truncate(0);
        self.clobber_count = 0;
        let count = self.lines.length();
        let mut t = Tokens {
            start: [0; TOKENS],
            end: [0; TOKENS],
            count: 0,
        };
        let mut most_int = 0u32;
        let mut most_cap = 0u32;
        let mut has_float_result = false;
        let mut has_asm = false;
        let mut has_dynamic_sp = false;
        let mut max_slot_align = 1u64;
        let mut i = 0u64;
        while i < count {
            let n = match self.load(system, i)? {
                Some(n) => n,
                None => return Ok(false),
            };
            let line = self.line;
            let line = &line[..n];
            tokens(line, &mut t);
            if t.count == 0 || t.count == TOKENS {
                if t.count == TOKENS {
                    return Ok(false);
                }
                i += 1;
                continue;
            }
            let head = &line[t.start[0] as usize..t.end[0] as usize];
            if one_of(head, &ABORT) {
                return Ok(false);
            }
            if head == b"asm-text" || head == b"asm-operands" {
                has_asm = true;
            }
            if t.count >= 2
                && &line[t.start[1] as usize..t.end[1] as usize] == b"sp"
                && (head == b"add"
                    || head == b"addi"
                    || head == b"sub"
                    || head == b"cincaddr"
                    || head == b"cincaddrimm"
                    || head == b"cmove"
                    || head == b"yadd"
                    || head == b"yaddi"
                    || head == b"ymv")
            {
                has_dynamic_sp = true;
            }
            if (head == b"slot" || head == b"param") && t.count >= 4 {
                let aw = &line[t.start[3] as usize..t.end[3] as usize];
                let mut a = 0u64;
                let mut ai = 0;
                let mut ok = !aw.is_empty();
                while ai < aw.len() {
                    if aw[ai].is_ascii_digit() {
                        a = a.saturating_mul(10).saturating_add((aw[ai] - b'0') as u64);
                    } else {
                        ok = false;
                        break;
                    }
                    ai += 1;
                }
                if ok && a > max_slot_align {
                    max_slot_align = a;
                }
            }
            if head == b"result" && t.count >= 2 {
                let rk = &line[t.start[1] as usize..t.end[1] as usize];
                if rk == b"float" || (rk == b"flat" && has_bytes(line, b"float")) {
                    has_float_result = true;
                }
            }
            if is_clobber_head(head) {
                if self.clobber_count >= self.clobbers.len() {
                    return Ok(false);
                }
                self.clobbers[self.clobber_count] = i as u32;
                self.clobber_count += 1;
            }
            let owned = one_of(head, &OWN) || head.starts_with(b".");
            let ret_unowned = head == b"return" && !has_float_result && t.count == 2;
            let mut call_arg_k = usize::MAX;
            let mut call_multi_args = false;
            let mut call_bracket_end = 0usize;
            let mut call_res_k = usize::MAX;
            if head == b"call" && t.count >= 2 {
                let mut bracket_end = line.len();
                let mut bi = t.end[1] as usize;
                while bi < line.len() {
                    if line[bi] == b']' {
                        bracket_end = bi;
                        break;
                    }
                    bi += 1;
                }
                call_bracket_end = bracket_end;
                let callee_word = &line[t.start[1] as usize..t.end[1] as usize];
                let direct_call = integer_register(callee_word).is_none()
                    && capability_register(callee_word).is_none();
                if direct_call && bracket_end < line.len() {
                    let mut bad_arg = false;
                    let mut arg_regs = 0usize;
                    let mut arg_idx = usize::MAX;
                    let mut ak = 2;
                    while ak < t.count && (t.start[ak] as usize) < bracket_end {
                        let aw = &line[t.start[ak] as usize..t.end[ak] as usize];
                        if aw == b"float" || aw == b"pair" || aw == b"va" {
                            bad_arg = true;
                        } else if integer_register(aw).is_some()
                            || capability_register(aw).is_some()
                        {
                            arg_regs += 1;
                            arg_idx = ak;
                        }
                        ak += 1;
                    }
                    if !bad_arg && arg_regs == 1 && arg_idx > 2 {
                        let prev =
                            &line[t.start[arg_idx - 1] as usize..t.end[arg_idx - 1] as usize];
                        if prev == b"int" || prev == b"cap" {
                            call_arg_k = arg_idx;
                        }
                    } else if !bad_arg && arg_regs > 1 {
                        call_multi_args = true;
                    }
                }
                if bracket_end < line.len() {
                    let mut bad_res = false;
                    let mut res_regs = 0usize;
                    let mut res_idx = usize::MAX;
                    let mut rk = 2;
                    while rk < t.count {
                        if (t.start[rk] as usize) > bracket_end {
                            let rw = &line[t.start[rk] as usize..t.end[rk] as usize];
                            if rw == b"float" || rw == b"pair" {
                                bad_res = true;
                            } else if integer_register(rw).is_some()
                                || capability_register(rw).is_some()
                            {
                                res_regs += 1;
                                res_idx = rk;
                            }
                        }
                        rk += 1;
                    }
                    if !bad_res && res_regs == 1 && res_idx > 2 {
                        let prev =
                            &line[t.start[res_idx - 1] as usize..t.end[res_idx - 1] as usize];
                        if prev == b"int" || prev == b"cap" {
                            call_res_k = res_idx;
                        }
                    }
                }
            }
            let mut record = [0u8; 16];
            if head == b"label" && t.count >= 2 {
                let mut lr = [0u8; 8];
                self.lines.get(system, i, &mut lr).map_err(w)?;
                Field::put32(&mut record, 0, i as u32);
                let off = Field::get32(&lr, 0) as u64 + t.start[1] as u64;
                record[4..12].copy_from_slice(&off.to_le_bytes());
                Field::put32(&mut record, 12, (t.end[1] - t.start[1]) as u32);
                self.labels.add(system, &record).map_err(w)?;
            }
            if (is_branch(head) || one_of(head, &LABEL_JUMPS)) && t.count >= 2 {
                let last = t.count - 1;
                let mut lr = [0u8; 8];
                self.lines.get(system, i, &mut lr).map_err(w)?;
                Field::put32(&mut record, 0, i as u32);
                let off = Field::get32(&lr, 0) as u64 + t.start[last] as u64;
                record[4..12].copy_from_slice(&off.to_le_bytes());
                Field::put32(&mut record, 12, (t.end[last] - t.start[last]) as u32);
                self.jumps.add(system, &record).map_err(w)?;
            }
            let defines = !owned && !is_store(head) && head != b"jal" && !head.starts_with(b"b");
            let fmv_kind = if t.count == 3 {
                is_float_move_head(head)
            } else {
                None
            };
            let mut k = 1;
            let mut multi_arg_pos = 0u32;
            while k < t.count {
                let word = &line[t.start[k] as usize..t.end[k] as usize];
                let is_multi_arg =
                    call_multi_args && k > 2 && (t.start[k] as usize) < call_bracket_end && {
                        let prev = &line[t.start[k - 1] as usize..t.end[k - 1] as usize];
                        prev == b"int" || prev == b"cap"
                    };
                let arg_min_g = if is_multi_arg {
                    let pos = if multi_arg_pos >= 5 { 5 } else { multi_arg_pos };
                    multi_arg_pos += 1;
                    pos
                } else {
                    0
                };
                let tok_owned = owned
                    && !(ret_unowned && k == 1)
                    && !(head == b"call" && (k == call_arg_k || k == call_res_k || is_multi_arg));
                let asm_out_def = head == b"asm-operands" && k >= 3 && {
                    let prev2 = &line[t.start[k - 2] as usize..t.end[k - 2] as usize];
                    let prev3 = &line[t.start[k - 3] as usize..t.end[k - 3] as usize];
                    prev3 == b"out" || prev2 == b"out"
                };
                let tok_defines = (defines && k == 1)
                    || (head == b"call" && (t.start[k] as usize) > call_bracket_end)
                    || asm_out_def;
                if let Some(v) = integer_register(word)
                    && v > 0
                    && v < MOST
                {
                    let mut r = self.interval(system, v)?;
                    let mut flags = Field::get32(&r, 8);
                    if flags & SEEN == 0 {
                        flags |= SEEN;
                        Field::put32(&mut r, 0, i as u32);
                        if !tok_defines || v > orig_max_int {
                            flags |= USED_FIRST;
                        }
                    }
                    Field::put32(&mut r, 4, i as u32);
                    if tok_owned {
                        flags |= OWNED;
                    }
                    if is_multi_arg {
                        let cur_min = (flags & MIN_ARG_MASK) >> MIN_ARG_SHIFT;
                        if arg_min_g > cur_min {
                            flags = (flags & !MIN_ARG_MASK) | (arg_min_g << MIN_ARG_SHIFT);
                        }
                    }
                    if head == b"call" && k == call_arg_k {
                        flags |= SINGLE_CALL_ARG;
                    } else {
                        flags &= !SINGLE_CALL_ARG;
                    }
                    match fmv_kind {
                        Some(is_double) => {
                            flags |= FLOAT_SEEN;
                            flags |= if is_double {
                                FLOAT_DOUBLE
                            } else {
                                FLOAT_SINGLE
                            };
                        }
                        None => {
                            flags |= NON_FLOAT;
                        }
                    }
                    Field::put32(&mut r, 8, flags);
                    self.set_interval(system, v, &r)?;
                    if v > most_int {
                        most_int = v;
                    }
                } else if let Some(v) = capability_register(word)
                    && v > 0
                    && v < MOST
                {
                    let mut r = self.cap_interval(system, v)?;
                    let mut flags = Field::get32(&r, 8);
                    if flags & SEEN == 0 {
                        flags |= SEEN;
                        Field::put32(&mut r, 0, i as u32);
                        if !tok_defines || v > orig_max_cap {
                            flags |= USED_FIRST;
                        }
                    }
                    Field::put32(&mut r, 4, i as u32);
                    if tok_owned {
                        flags |= OWNED;
                    }
                    if is_multi_arg {
                        let cur_min = (flags & MIN_ARG_MASK) >> MIN_ARG_SHIFT;
                        if arg_min_g > cur_min {
                            flags = (flags & !MIN_ARG_MASK) | (arg_min_g << MIN_ARG_SHIFT);
                        }
                    }
                    if head == b"call" && k == call_arg_k {
                        flags |= SINGLE_CALL_ARG;
                    } else {
                        flags &= !SINGLE_CALL_ARG;
                    }
                    Field::put32(&mut r, 8, flags);
                    self.set_cap_interval(system, v, &r)?;
                    if v > most_cap {
                        most_cap = v;
                    }
                }
                k += 1;
            }
            i += 1;
        }
        if most_int.saturating_add(most_cap) > REGALLOC_INTERVAL_CAP {
            return Ok(false);
        }
        self.find_loops(system)?;
        let mut steps = 0u64;
        if !self.stretch(system, most_int, false, &mut steps)?
            || !self.stretch(system, most_cap, true, &mut steps)?
        {
            return Ok(false);
        }
        let max_s0_align = if self.entry_align < 8 {
            self.entry_align
        } else {
            8
        };
        self.scan(
            system,
            most_int,
            most_cap,
            count,
            has_asm,
            !has_dynamic_sp && max_slot_align <= max_s0_align,
            init_caller_busy,
            &mut steps,
        )?;
        Ok(true)
    }

    fn find_loops(&mut self, system: &mut System) -> Result<(), Error> {
        let w = Error::Window;
        self.label_index.clear(system).map_err(w)?;
        let mut l = 0u64;
        while l < self.labels.length() {
            let mut lr = [0u8; 16];
            self.labels.get(system, l, &mut lr).map_err(w)?;
            let at = Field::get32(&lr, 0);
            let loff =
                u64::from_le_bytes([lr[4], lr[5], lr[6], lr[7], lr[8], lr[9], lr[10], lr[11]]);
            let llen = Field::get32(&lr, 12) as usize;
            if llen <= 256 {
                let mut b = [0u8; 256];
                self.text.copy(system, loff, &mut b[..llen]).map_err(w)?;
                let h = hash_bytes(&b[..llen]);
                self.label_index
                    .insert(system, h, l, at as u64)
                    .map_err(w)?;
            }
            l += 1;
        }
        let mut j = 0u64;
        while j < self.jumps.length() {
            let mut jr = [0u8; 16];
            self.jumps.get(system, j, &mut jr).map_err(w)?;
            let branch = Field::get32(&jr, 0);
            let joff =
                u64::from_le_bytes([jr[4], jr[5], jr[6], jr[7], jr[8], jr[9], jr[10], jr[11]]);
            let jlen = Field::get32(&jr, 12) as usize;
            if jlen <= 256 {
                let mut a = [0u8; 256];
                self.text.copy(system, joff, &mut a[..jlen]).map_err(w)?;
                let h = hash_bytes(&a[..jlen]);
                let mut probe = self.label_index.probe(h);
                while let Some((lbl_idx, at_val)) = self
                    .label_index
                    .probe_next(system, h, &mut probe)
                    .map_err(w)?
                {
                    let at = at_val as u32;
                    if at <= branch {
                        let mut lr = [0u8; 16];
                        self.labels.get(system, lbl_idx, &mut lr).map_err(w)?;
                        let loff = u64::from_le_bytes([
                            lr[4], lr[5], lr[6], lr[7], lr[8], lr[9], lr[10], lr[11],
                        ]);
                        let llen = Field::get32(&lr, 12) as usize;
                        if llen == jlen {
                            let mut b = [0u8; 256];
                            self.text.copy(system, loff, &mut b[..llen]).map_err(w)?;
                            if a[..jlen] == b[..llen] {
                                let mut loop_record = [0u8; 8];
                                Field::put32(&mut loop_record, 0, at);
                                Field::put32(&mut loop_record, 4, branch);
                                self.loops.add(system, &loop_record).map_err(w)?;
                            }
                        }
                    }
                }
            }
            j += 1;
        }
        Ok(())
    }

    fn stretch(
        &mut self,
        system: &mut System,
        most: u32,
        cap: bool,
        steps: &mut u64,
    ) -> Result<bool, Error> {
        let w = Error::Window;
        let mut changed = true;
        let mut rounds = 0;
        while changed && rounds < 64 {
            changed = false;
            rounds += 1;
            let mut v = 1;
            while v <= most {
                let mut r = self.get_any_interval(system, cap, v)?;
                let flags = Field::get32(&r, 8);
                if flags & SEEN == 0 {
                    v += 1;
                    continue;
                }
                let mut first = Field::get32(&r, 0);
                let mut last = Field::get32(&r, 4);
                let mut l = 0;
                while l < self.loops.length() {
                    *steps += 1;
                    if *steps >= REGALLOC_STEP_CAP {
                        return Ok(false);
                    }
                    let mut lr = [0u8; 8];
                    self.loops.get(system, l, &mut lr).map_err(w)?;
                    let top = Field::get32(&lr, 0);
                    let bottom = Field::get32(&lr, 4);
                    let meets = first <= bottom && last >= top;
                    let inside = first >= top && last <= bottom;
                    if meets && (!inside || flags & USED_FIRST != 0) {
                        if top < first {
                            first = top;
                            changed = true;
                        }
                        if bottom > last {
                            last = bottom;
                            changed = true;
                        }
                    }
                    l += 1;
                }
                Field::put32(&mut r, 0, first);
                Field::put32(&mut r, 4, last);
                self.set_any_interval(system, cap, v, &r)?;
                v += 1;
            }
        }
        Ok(!changed)
    }

    #[allow(clippy::too_many_arguments)]
    fn scan(
        &mut self,
        system: &mut System,
        most_int: u32,
        most_cap: u32,
        lines: u64,
        has_asm: bool,
        allow_s0: bool,
        init_caller_busy: [u64; 6],
        steps: &mut u64,
    ) -> Result<(), Error> {
        let w = Error::Window;
        self.starts.truncate(0);
        self.order.truncate(0);
        let zero = [0u8; 4];
        let mut i = 0;
        while i <= lines {
            self.starts.add(system, &zero).map_err(w)?;
            i += 1;
        }
        let mut wanted = 0u32;
        let mut v = 1;
        while v <= most_int {
            let r = self.interval(system, v)?;
            let flags = Field::get32(&r, 8);
            if flags & SEEN != 0 {
                let first = Field::get32(&r, 0) as u64;
                let mut c = [0u8; 4];
                self.starts.get(system, first, &mut c).map_err(w)?;
                let k = Field::get32(&c, 0) + 1;
                Field::put32(&mut c, 0, k);
                self.starts.set(system, first, &c).map_err(w)?;
                wanted += 1;
            }
            v += 1;
        }
        v = 1;
        while v <= most_cap {
            let r = self.cap_interval(system, v)?;
            let flags = Field::get32(&r, 8);
            if flags & SEEN != 0 {
                let first = Field::get32(&r, 0) as u64;
                let mut c = [0u8; 4];
                self.starts.get(system, first, &mut c).map_err(w)?;
                let k = Field::get32(&c, 0) + 1;
                Field::put32(&mut c, 0, k);
                self.starts.set(system, first, &c).map_err(w)?;
                wanted += 1;
            }
            v += 1;
        }
        let mut sum = 0u32;
        i = 0;
        while i <= lines {
            let mut c = [0u8; 4];
            self.starts.get(system, i, &mut c).map_err(w)?;
            let k = Field::get32(&c, 0);
            Field::put32(&mut c, 0, sum);
            self.starts.set(system, i, &c).map_err(w)?;
            sum += k;
            i += 1;
        }
        let mut k = 0;
        while k < wanted {
            self.order.add(system, &zero).map_err(w)?;
            k += 1;
        }
        v = 1;
        while v <= most_int {
            let r = self.interval(system, v)?;
            let flags = Field::get32(&r, 8);
            if flags & SEEN != 0 {
                let first = Field::get32(&r, 0) as u64;
                let mut c = [0u8; 4];
                self.starts.get(system, first, &mut c).map_err(w)?;
                let slot = Field::get32(&c, 0);
                let mut o = [0u8; 4];
                Field::put32(&mut o, 0, v);
                self.order.set(system, slot as u64, &o).map_err(w)?;
                Field::put32(&mut c, 0, slot + 1);
                self.starts.set(system, first, &c).map_err(w)?;
            }
            v += 1;
        }
        v = 1;
        while v <= most_cap {
            let r = self.cap_interval(system, v)?;
            let flags = Field::get32(&r, 8);
            if flags & SEEN != 0 {
                let first = Field::get32(&r, 0) as u64;
                let mut c = [0u8; 4];
                self.starts.get(system, first, &mut c).map_err(w)?;
                let slot = Field::get32(&c, 0);
                let mut o = [0u8; 4];
                Field::put32(&mut o, 0, v | CAP_BIT);
                self.order.set(system, slot as u64, &o).map_err(w)?;
                Field::put32(&mut c, 0, slot + 1);
                self.starts.set(system, first, &c).map_err(w)?;
            }
            v += 1;
        }
        let mut caller_busy = init_caller_busy;
        let mut int_busy = [0u64; 12];
        let max_callee = if allow_s0 {
            self.registers + 1
        } else {
            self.registers
        };
        let mut flt_busy = [0u64; 12];
        let mut int_slot_busy = [0u64; SLOT_POOL];
        let mut cap_slot_busy = [0u64; SLOT_POOL];
        let mut next_int_slot = SLOT_POOL as u32;
        let mut next_cap_slot = SLOT_POOL as u32;
        let clobber_len = self.clobber_count;
        let mut clobber_cursor = 0usize;
        k = 0;
        while k < wanted {
            let mut o = [0u8; 4];
            self.order.get(system, k as u64, &mut o).map_err(w)?;
            let raw = Field::get32(&o, 0);
            let is_cap = raw & CAP_BIT != 0;
            let v = raw & !CAP_BIT;
            let mut r = self.get_any_interval(system, is_cap, v)?;
            let first = Field::get32(&r, 0) as u64;
            let last = Field::get32(&r, 4) as u64;
            let flags = Field::get32(&r, 8);
            while clobber_cursor < clobber_len && (self.clobbers[clobber_cursor] as u64) <= first {
                clobber_cursor += 1;
            }
            let crosses_clobber =
                clobber_cursor < clobber_len && (self.clobbers[clobber_cursor] as u64) < last;
            let mut assigned = false;
            *steps += 1;
            if *steps < REGALLOC_STEP_CAP && flags & OWNED == 0 {
                if !has_asm && !is_cap && is_float_only(flags) {
                    let mut g = 0;
                    while g < 12 {
                        if flt_busy[g] <= first {
                            break;
                        }
                        g += 1;
                    }
                    if g < 12 {
                        flt_busy[g] = last + 1;
                        let new_flags = flags | IS_FLOAT_ALLOC | ((g as u32 + 1) << GIVEN);
                        Field::put32(&mut r, 8, new_flags);
                        self.set_interval(system, v, &r)?;
                        assigned = true;
                    }
                }
                if !assigned && !crosses_clobber {
                    let start_g = ((flags & MIN_ARG_MASK) >> MIN_ARG_SHIFT) as usize;
                    let mut g = start_g;
                    while g < 6 {
                        if caller_busy[g] <= first {
                            break;
                        }
                        g += 1;
                    }
                    if g < 6 {
                        caller_busy[g] = if g == 0 && (flags & SINGLE_CALL_ARG != 0) && first < last
                        {
                            last
                        } else {
                            last + 1
                        };
                        let new_flags = flags | IS_CALLER_ALLOC | ((g as u32 + 1) << GIVEN);
                        Field::put32(&mut r, 8, new_flags);
                        self.set_any_interval(system, is_cap, v, &r)?;
                        assigned = true;
                    }
                }
                if !assigned && !has_asm {
                    let mut g = 0;
                    while g < max_callee {
                        if int_busy[g] <= first {
                            break;
                        }
                        g += 1;
                    }
                    if g < max_callee {
                        int_busy[g] = last + 1;
                        let new_flags = flags | ((g as u32 + 1) << GIVEN);
                        Field::put32(&mut r, 8, new_flags);
                        self.set_any_interval(system, is_cap, v, &r)?;
                        assigned = true;
                    }
                }
            }
            if !assigned {
                let pool = if is_cap {
                    &mut cap_slot_busy
                } else {
                    &mut int_slot_busy
                };
                let mut s = 0;
                while s < SLOT_POOL {
                    let free = if pool[s] == 0 {
                        true
                    } else if flags & USED_FIRST != 0 {
                        pool[s] < first
                    } else {
                        pool[s] <= first
                    };
                    if free {
                        break;
                    }
                    s += 1;
                }
                let slot_num = if s < SLOT_POOL {
                    pool[s] = if first < last { last } else { last + 1 };
                    s as u32 + 1
                } else if is_cap {
                    next_cap_slot += 1;
                    next_cap_slot
                } else {
                    next_int_slot += 1;
                    next_int_slot
                };
                let new_flags = flags | IS_SLOT_REMAP | (slot_num << GIVEN);
                Field::put32(&mut r, 8, new_flags);
                self.set_any_interval(system, is_cap, v, &r)?;
            }
            k += 1;
        }
        Ok(())
    }
}
