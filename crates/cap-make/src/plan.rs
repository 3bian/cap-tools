// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::problem::Problems;
use crate::resolve::{Resolved, relative};
use crate::value::{NONE, Origin, PATH, Shape, Stop, Store};
use cap_common::language::Language;
use cap_common::system::system::System;
use cap_common::text::number::{decimal, hex};
use cap_common::text::path::{basename, concat, dirname, join};
use cap_common::text::words::{append, copy};
use cap_common::window::arena::{Arena, BytePool};

const ID: usize = 128;
const OP_REC: usize = 56;
const WORD_REC: usize = 8;

pub const TARGET: &[u8] = b"rv32emc_xcheriot";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    Firmware,
    Compartment,
    Elf,
    Pie,
    Shared,
    Dynamic,
    Raw,
    Archive,
}

impl OutputKind {
    pub fn parse(keyword: &[u8]) -> Option<OutputKind> {
        match keyword {
            b":firmware" => Some(OutputKind::Firmware),
            b":compartment" => Some(OutputKind::Compartment),
            b":elf" => Some(OutputKind::Elf),
            b":pie" => Some(OutputKind::Pie),
            b":shared" => Some(OutputKind::Shared),
            b":dynamic" => Some(OutputKind::Dynamic),
            b":raw" => Some(OutputKind::Raw),
            b":archive" => Some(OutputKind::Archive),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static [u8] {
        match self {
            OutputKind::Firmware | OutputKind::Elf | OutputKind::Pie | OutputKind::Dynamic => {
                b".elf"
            }
            OutputKind::Compartment => b".o",
            OutputKind::Shared => b".so",
            OutputKind::Raw => b".bin",
            OutputKind::Archive => b".a",
        }
    }

    pub fn label(self) -> &'static [u8] {
        match self {
            OutputKind::Firmware => b"firmware",
            OutputKind::Compartment => b"compartment",
            OutputKind::Elf => b"elf",
            OutputKind::Pie => b"pie",
            OutputKind::Shared => b"shared",
            OutputKind::Dynamic => b"dynamic",
            OutputKind::Raw => b"raw",
            OutputKind::Archive => b"archive",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Generate,
    OffsetsConvert,
    OffsetsLower,
    OffsetsAssemble,
    OffsetsExtract,
    Convert,
    SourceOptimize,
    Lower,
    Optimize,
    Assemble,
    Compartment,
    PostAssemble,
    Firmware,
}

impl Stage {
    pub const ALL: [Stage; 13] = [
        Stage::Generate,
        Stage::OffsetsConvert,
        Stage::OffsetsLower,
        Stage::OffsetsAssemble,
        Stage::OffsetsExtract,
        Stage::Convert,
        Stage::SourceOptimize,
        Stage::Lower,
        Stage::Optimize,
        Stage::Assemble,
        Stage::Compartment,
        Stage::PostAssemble,
        Stage::Firmware,
    ];

    fn to_u8(self) -> u8 {
        match self {
            Stage::Generate => 0,
            Stage::OffsetsConvert => 1,
            Stage::OffsetsLower => 2,
            Stage::OffsetsAssemble => 3,
            Stage::OffsetsExtract => 4,
            Stage::Convert => 5,
            Stage::SourceOptimize => 6,
            Stage::Lower => 7,
            Stage::Optimize => 8,
            Stage::Assemble => 9,
            Stage::Compartment => 10,
            Stage::PostAssemble => 11,
            Stage::Firmware => 12,
        }
    }

    fn from_u8(v: u8) -> Stage {
        match v {
            0 => Stage::Generate,
            1 => Stage::OffsetsConvert,
            2 => Stage::OffsetsLower,
            3 => Stage::OffsetsAssemble,
            4 => Stage::OffsetsExtract,
            5 => Stage::Convert,
            6 => Stage::SourceOptimize,
            7 => Stage::Lower,
            8 => Stage::Optimize,
            9 => Stage::Assemble,
            10 => Stage::Compartment,
            11 => Stage::PostAssemble,
            _ => Stage::Firmware,
        }
    }
}

const BYTES: usize = 65536;
const WORDS: usize = 1024;

#[derive(Clone, Copy)]
pub struct Words {
    bytes: [u8; BYTES],
    ends: [u32; WORDS],
    count: usize,
}

impl Words {
    pub const BLANK: Words = Words {
        bytes: [0; BYTES],
        ends: [0; WORDS],
        count: 0,
    };

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn get(&self, i: usize) -> &[u8] {
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.bytes[start..self.ends[i] as usize]
    }

    pub fn add(&mut self, word: &[u8]) -> bool {
        let start = if self.count == 0 {
            0
        } else {
            self.ends[self.count - 1] as usize
        };
        if self.count == WORDS || start + word.len() > BYTES {
            return false;
        }
        self.bytes[start..start + word.len()].copy_from_slice(word);
        self.ends[self.count] = (start + word.len()) as u32;
        self.count += 1;
        true
    }

    pub fn add_joined(&mut self, prefix: &[u8], word: &[u8]) -> bool {
        let mut b = [0u8; PATH + 8];
        match concat(&[prefix, word], &mut b) {
            Some(n) => self.add(&b[..n]),
            None => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Internal,
    Cap,
}

#[derive(Clone, Copy)]
pub struct Operation {
    id: [u8; ID],
    id_length: usize,
    pub stage: Stage,
    pub tool: Tool,
    program: [u8; PATH],
    program_length: usize,
    pub arguments: Words,
    pub inputs: Words,
    pub outputs: Words,
    pub origin: Origin,
}

impl Operation {
    const BLANK: Operation = Operation {
        id: [0; ID],
        id_length: 0,
        stage: Stage::Generate,
        tool: Tool::Internal,
        program: [0; PATH],
        program_length: 0,
        arguments: Words::BLANK,
        inputs: Words::BLANK,
        outputs: Words::BLANK,
        origin: Origin::NOWHERE,
    };

    pub fn id(&self) -> &[u8] {
        &self.id[..self.id_length]
    }

    pub fn program(&self) -> &[u8] {
        &self.program[..self.program_length]
    }
}

pub struct Places<'a> {
    pub build: &'a [u8],
    pub output: &'a [u8],
    pub defer_cross_tu_warnings: bool,
}

pub struct Plan {
    ops: Arena,
    word_refs: Arena,
    pool: BytePool,
    current: Operation,
    has_current: bool,
    image: [u8; PATH],
    image_length: usize,
    target: [u8; 128],
    target_length: usize,
    output_kind: OutputKind,
    dynamic_linker: [u8; PATH],
    dynamic_linker_length: usize,
    board: u32,
    source: u32,
    sdk: u32,
    project: u32,
    firmware: u32,
    gen_inc: [u8; PATH],
    gen_inc_len: usize,
    gen_z_inc: [u8; PATH],
    gen_z_inc_len: usize,
    autoconf: [u8; PATH],
    autoconf_len: usize,
    function_sections: bool,
    data_sections: bool,
    medany: bool,
    library: bool,
    release: bool,
    thread_count: u64,
    thread_max_priority: u64,
}

fn put_u32(b: &mut [u8], at: usize, v: u32) {
    let bytes = v.to_le_bytes();
    b[at] = bytes[0];
    b[at + 1] = bytes[1];
    b[at + 2] = bytes[2];
    b[at + 3] = bytes[3];
}

fn get_u32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn put_u16(b: &mut [u8], at: usize, v: u16) {
    let bytes = v.to_le_bytes();
    b[at] = bytes[0];
    b[at + 1] = bytes[1];
}

fn get_u16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

impl Plan {
    pub fn new() -> Option<Plan> {
        let mut ops = Arena::new(OP_REC, 64)?;
        let mut word_refs = match Arena::new(WORD_REC, 512) {
            Some(w) => w,
            None => {
                ops.free();
                return None;
            }
        };
        let pool = match BytePool::new(65536) {
            Some(p) => p,
            None => {
                word_refs.free();
                ops.free();
                return None;
            }
        };
        let mut target = [0u8; 128];
        let target_length = copy(&mut target, TARGET);
        Some(Plan {
            ops,
            word_refs,
            pool,
            current: Operation::BLANK,
            has_current: false,
            image: [0; PATH],
            image_length: 0,
            target,
            target_length,
            output_kind: OutputKind::Firmware,
            dynamic_linker: [0; PATH],
            dynamic_linker_length: 0,
            board: NONE,
            source: NONE,
            sdk: NONE,
            project: NONE,
            firmware: NONE,
            gen_inc: [0; PATH],
            gen_inc_len: 0,
            gen_z_inc: [0; PATH],
            gen_z_inc_len: 0,
            autoconf: [0; PATH],
            autoconf_len: 0,
            function_sections: false,
            data_sections: false,
            medany: false,
            library: false,
            release: true,
            thread_count: 0,
            thread_max_priority: 0,
        })
    }

    pub fn finish(&mut self) {
        self.ops.free();
        self.word_refs.free();
        self.pool.free();
        self.has_current = false;
    }

    pub fn count(&self) -> usize {
        self.ops.length() + if self.has_current { 1 } else { 0 }
    }

    fn store_words(&mut self, words: &Words) -> Result<(u32, u32), Stop> {
        let start = self.word_refs.length() as u32;
        let mut i = 0;
        while i < words.count() {
            let w = words.get(i);
            let off = match self.pool.append(w) {
                Some(o) => o as u32,
                None => return Err(Stop::Full),
            };
            let mut rec = [0u8; WORD_REC];
            put_u32(&mut rec, 0, off);
            put_u32(&mut rec, 4, w.len() as u32);
            if self.word_refs.push(&rec).is_none() {
                return Err(Stop::Full);
            }
            i += 1;
        }
        Ok((start, words.count() as u32))
    }

    fn load_words(&self, start: u32, count: u32) -> Words {
        let mut out = Words::BLANK;
        let mut buf = [0u8; 8192];
        let mut i = 0u32;
        while i < count {
            let mut rec = [0u8; WORD_REC];
            if !self.word_refs.get((start + i) as usize, &mut rec) {
                break;
            }
            let off = get_u32(&rec, 0) as usize;
            let len = get_u32(&rec, 4) as usize;
            let take = if len > buf.len() { buf.len() } else { len };
            let got = self.pool.read(off, take, &mut buf[..take]);
            let _ = out.add(&buf[..got]);
            i += 1;
        }
        out
    }

    fn flush_current(&mut self) -> Result<(), Stop> {
        if !self.has_current {
            return Ok(());
        }
        let op = self.current;
        self.has_current = false;
        let id_off = match self.pool.append(op.id()) {
            Some(o) => o as u32,
            None => return Err(Stop::Full),
        };
        let prog_off = match self.pool.append(op.program()) {
            Some(o) => o as u32,
            None => return Err(Stop::Full),
        };
        let (args_start, args_count) = self.store_words(&op.arguments)?;
        let (in_start, in_count) = self.store_words(&op.inputs)?;
        let (out_start, out_count) = self.store_words(&op.outputs)?;
        let mut rec = [0u8; OP_REC];
        put_u32(&mut rec, 0, id_off);
        put_u32(&mut rec, 4, op.id_length as u32);
        put_u32(&mut rec, 8, prog_off);
        put_u32(&mut rec, 12, op.program_length as u32);
        put_u32(&mut rec, 16, args_start);
        put_u32(&mut rec, 20, args_count);
        put_u32(&mut rec, 24, in_start);
        put_u32(&mut rec, 28, in_count);
        put_u32(&mut rec, 32, out_start);
        put_u32(&mut rec, 36, out_count);
        rec[40] = op.stage.to_u8();
        rec[41] = if op.tool == Tool::Internal { 0 } else { 1 };
        put_u16(&mut rec, 42, op.origin.file);
        put_u32(&mut rec, 44, op.origin.line);
        put_u32(&mut rec, 48, op.origin.column);
        put_u16(&mut rec, 52, op.origin.layer);
        if self.ops.push(&rec).is_none() {
            return Err(Stop::Full);
        }
        Ok(())
    }

    pub fn get(&self, i: usize) -> Operation {
        if self.has_current && i == self.ops.length() {
            return self.current;
        }
        let mut op = Operation::BLANK;
        let mut rec = [0u8; OP_REC];
        if !self.ops.get(i, &mut rec) {
            return op;
        }
        let id_off = get_u32(&rec, 0) as usize;
        let id_len = get_u32(&rec, 4) as usize;
        op.id_length = self.pool.read(id_off, id_len, &mut op.id);
        let prog_off = get_u32(&rec, 8) as usize;
        let prog_len = get_u32(&rec, 12) as usize;
        op.program_length = self.pool.read(prog_off, prog_len, &mut op.program);
        op.arguments = self.load_words(get_u32(&rec, 16), get_u32(&rec, 20));
        op.inputs = self.load_words(get_u32(&rec, 24), get_u32(&rec, 28));
        op.outputs = self.load_words(get_u32(&rec, 32), get_u32(&rec, 36));
        op.stage = Stage::from_u8(rec[40]);
        op.tool = if rec[41] == 0 {
            Tool::Internal
        } else {
            Tool::Cap
        };
        op.origin = Origin {
            file: get_u16(&rec, 42),
            line: get_u32(&rec, 44),
            column: get_u32(&rec, 48),
            layer: get_u16(&rec, 52),
        };
        op
    }

    pub fn image(&self) -> &[u8] {
        &self.image[..self.image_length]
    }

    pub fn target(&self) -> &[u8] {
        &self.target[..self.target_length]
    }

    pub fn find(&self, id: &[u8]) -> Option<usize> {
        let total = self.count();
        let mut i = 0;
        while i < total {
            let op = self.get(i);
            if op.id() == id {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn producer(&self, path: &[u8]) -> Option<usize> {
        let total = self.count();
        let mut i = 0;
        while i < total {
            let op = self.get(i);
            let mut k = 0;
            while k < op.outputs.count() {
                if op.outputs.get(k) == path {
                    return Some(i);
                }
                k += 1;
            }
            i += 1;
        }
        None
    }

    fn start(
        &mut self,
        stage: Stage,
        tool: Tool,
        program: &[u8],
        parts: &[&[u8]],
        origin: Origin,
    ) -> Result<usize, Stop> {
        self.flush_current()?;
        self.current = Operation::BLANK;
        let mut n = 0;
        let mut i = 0;
        while i < parts.len() {
            if i > 0 && n < ID {
                self.current.id[n] = b'.';
                n += 1;
            }
            n += copy(&mut self.current.id[n..], parts[i]);
            i += 1;
        }
        self.current.id_length = n;
        self.current.stage = stage;
        self.current.tool = tool;
        self.current.program_length = copy(&mut self.current.program, program);
        self.current.origin = origin;
        self.has_current = true;
        Ok(self.ops.length())
    }

    fn last(&mut self) -> &mut Operation {
        &mut self.current
    }

    pub fn build(
        &mut self,
        system: &mut System,
        store: &mut Store,
        problems: &mut Problems,
        resolved: &Resolved,
        places: &Places,
    ) -> Result<bool, Stop> {
        let name_node = store.child(resolved.firmware, 1);
        let mut name_buf = [0u8; 128];
        let name_len = copy(&mut name_buf, store.text(name_node));
        let name = &name_buf[..name_len];
        let fw_body = Resolved::body(store, resolved.firmware);
        let proj_body = Resolved::body(store, resolved.project);
        self.project = proj_body;
        self.firmware = fw_body;
        self.release = resolved.release;
        self.board = if resolved.board == NONE {
            NONE
        } else {
            Resolved::body(store, resolved.board)
        };
        self.sdk = NONE;
        let mut f = store.first(resolved.forms);
        while f != NONE {
            if store.head(f) == b"sdk" {
                self.sdk = Resolved::body(store, f);
            }
            f = store.next(f);
        }
        let target_node = {
            let f = store.lookup(fw_body, b":target");
            if f != NONE {
                f
            } else {
                let p = store.lookup(proj_body, b":target");
                if p != NONE {
                    p
                } else if self.sdk != NONE {
                    store.lookup(self.sdk, b":target")
                } else {
                    NONE
                }
            }
        };
        if target_node != NONE {
            self.target_length = copy(&mut self.target, store.text(target_node));
        } else {
            self.target_length = copy(&mut self.target, TARGET);
        }
        let output_node = {
            let f = store.lookup(fw_body, b":output");
            if f != NONE {
                f
            } else {
                let p = store.lookup(proj_body, b":output");
                if p != NONE {
                    p
                } else if self.sdk != NONE {
                    store.lookup(self.sdk, b":output")
                } else {
                    NONE
                }
            }
        };
        self.output_kind = if output_node != NONE {
            match OutputKind::parse(store.text(output_node)) {
                Some(k) => k,
                None => OutputKind::Firmware,
            }
        } else {
            OutputKind::Firmware
        };
        let dl_node = {
            let f = store.lookup(fw_body, b":dynamic-linker");
            if f != NONE {
                f
            } else {
                let p = store.lookup(proj_body, b":dynamic-linker");
                if p != NONE {
                    p
                } else if self.sdk != NONE {
                    store.lookup(self.sdk, b":dynamic-linker")
                } else {
                    NONE
                }
            }
        };
        if dl_node != NONE {
            self.dynamic_linker_length = copy(&mut self.dynamic_linker, store.text(dl_node));
        } else if self.output_kind == OutputKind::Dynamic {
            let default_dl: &[u8] = if self.target_length >= 4 && &self.target[..4] == b"rv32" {
                b"/lib/ld-linux-riscv32-ilp32d.so.1"
            } else {
                b"/lib/ld-linux-riscv64-lp64d.so.1"
            };
            self.dynamic_linker_length = copy(&mut self.dynamic_linker, default_dl);
        } else {
            self.dynamic_linker_length = 0;
        }
        self.thread_count = 0;
        self.thread_max_priority = 0;
        let threads = store.lookup(fw_body, b":threads");
        if threads != NONE {
            let mut t = store.first(threads);
            while t != NONE {
                self.thread_count += 1;
                let prio = store.lookup(t, b":priority");
                if prio != NONE {
                    let pv = store.get(prio).value;
                    if pv > self.thread_max_priority {
                        self.thread_max_priority = pv;
                    }
                }
                t = store.next(t);
            }
        }
        let mut good = true;
        self.gen_inc_len = 0;
        self.gen_z_inc_len = 0;
        self.autoconf_len = 0;

        let origin = store.origin(resolved.firmware);
        let mut target_buf = [0u8; 128];
        let target_len = copy(&mut target_buf, &self.target[..self.target_length]);
        let y_draft = target_needs_y_draft(&target_buf[..target_len]);
        if self.output_kind == OutputKind::Firmware {
            let mut k = 0;
            while k < 2 {
                let (unit, header): (&[u8], &[u8]) = if k == 0 {
                    (b"board.lisp", b"include/board-interrupts.h")
                } else {
                    (b"tests.lisp", b"include/tests.h")
                };
                let mut u = [0u8; PATH];
                let un = self.generated(places.build, unit, &mut u);
                let mut h = [0u8; PATH];
                let hn = self.generated(places.build, header, &mut h);
                let what: &[u8] = if k == 0 { b"board" } else { b"tests" };
                self.start(
                    Stage::Generate,
                    Tool::Internal,
                    b"cap-make",
                    &[b"generate", what],
                    origin,
                )?;
                add_output(self.last(), &u[..un])?;
                self.start(
                    Stage::Convert,
                    Tool::Cap,
                    b"cap-lang-cc",
                    &[b"export", what],
                    origin,
                )?;
                let o = self.last();
                add_arguments(
                    o,
                    &[
                        b"export",
                        b"--target",
                        &target_buf[..target_len],
                        b"-o",
                        &h[..hn],
                        &u[..un],
                    ],
                )?;
                add_input(o, &u[..un])?;
                add_output(o, &h[..hn])?;
                k += 1;
            }
        }

        let has_kconfig = crate::zephyr::lookup_layered(store, resolved, b":kconfig") != NONE
            || (self.board != NONE && store.lookup(self.board, b":kconfig") != NONE);
        let has_version = crate::zephyr::lookup_layered(store, resolved, b":version") != NONE;
        let has_dts = self.board != NONE && store.lookup(self.board, b":dts") != NONE;
        let strerror_node = crate::zephyr::lookup_layered(store, resolved, b":strerror-from");
        let syscalls_node = crate::zephyr::lookup_layered(store, resolved, b":syscall-headers");
        let headers_node = crate::zephyr::lookup_layered(store, resolved, b":generated-headers");
        let links_node = crate::zephyr::lookup_layered(store, resolved, b":include-links");
        let kobj_node = crate::zephyr::lookup_layered(store, resolved, b":kobj-interfaces");
        self.function_sections = has_flag_layered(
            store,
            self.sdk,
            self.project,
            self.firmware,
            b"-ffunction-sections",
        );
        self.data_sections = has_flag_layered(
            store,
            self.sdk,
            self.project,
            self.firmware,
            b"-fdata-sections",
        );
        self.medany = has_flag_layered(store, self.sdk, self.project, self.firmware, b"medany");
        if has_kconfig
            || has_version
            || has_dts
            || strerror_node != NONE
            || syscalls_node != NONE
            || headers_node != NONE
            || links_node != NONE
            || kobj_node != NONE
        {
            self.gen_inc_len =
                join(places.build, b"include/generated", &mut self.gen_inc).unwrap_or(0);
            if has_kconfig
                || has_version
                || has_dts
                || strerror_node != NONE
                || syscalls_node != NONE
            {
                self.gen_z_inc_len = join(
                    places.build,
                    b"include/generated/zephyr",
                    &mut self.gen_z_inc,
                )
                .unwrap_or(0);
            }
        }
        if has_kconfig {
            self.autoconf_len = join(
                places.build,
                b"include/generated/zephyr/autoconf.h",
                &mut self.autoconf,
            )
            .unwrap_or(0);
            let mut ac = [0u8; PATH];
            let acn = copy(&mut ac, &self.autoconf[..self.autoconf_len]);
            self.start(
                Stage::Generate,
                Tool::Internal,
                b"cap-make",
                &[b"generate", b"kconfig"],
                origin,
            )?;
            add_output(self.last(), &ac[..acn])?;
        }
        if has_version {
            let mut vh = [0u8; PATH];
            let vhn = self.generated(places.build, b"include/generated/zephyr/version.h", &mut vh);
            self.start(
                Stage::Generate,
                Tool::Internal,
                b"cap-make",
                &[b"generate", b"version"],
                origin,
            )?;
            add_output(self.last(), &vh[..vhn])?;
        }
        if has_dts {
            let mut dh = [0u8; PATH];
            let dhn = self.generated(
                places.build,
                b"include/generated/zephyr/devicetree_generated.h",
                &mut dh,
            );
            self.start(
                Stage::Generate,
                Tool::Internal,
                b"cap-make",
                &[b"generate", b"dts"],
                origin,
            )?;
            add_output(self.last(), &dh[..dhn])?;
        }
        if strerror_node != NONE {
            let mut src = [0u8; PATH];
            let sn = relative(store, strerror_node, store.text(strerror_node), &mut src);
            let mut dst = [0u8; PATH];
            let dn = self.generated(
                places.build,
                b"include/generated/libc/minimal/strerror_table.h",
                &mut dst,
            );
            self.start(
                Stage::Generate,
                Tool::Internal,
                b"cap-make",
                &[b"generate", b"strerror"],
                origin,
            )?;
            add_input(self.last(), &src[..sn])?;
            add_output(self.last(), &dst[..dn])?;
        }
        if syscalls_node != NONE {
            let mut dst = [0u8; PATH];
            let dn = self.generated(
                places.build,
                b"include/generated/zephyr/syscall_list.h",
                &mut dst,
            );
            self.start(
                Stage::Generate,
                Tool::Internal,
                b"cap-make",
                &[b"generate", b"syscalls"],
                origin,
            )?;
            add_output(self.last(), &dst[..dn])?;
        }
        if headers_node != NONE {
            let mut dst = [0u8; PATH];
            let dn = self.generated(places.build, b"include/generated/.headers.stamp", &mut dst);
            self.start(
                Stage::Generate,
                Tool::Internal,
                b"cap-make",
                &[b"generate", b"headers"],
                origin,
            )?;
            add_output(self.last(), &dst[..dn])?;
        }
        if links_node != NONE {
            let mut dst = [0u8; PATH];
            let dn = self.generated(places.build, b"include/generated/.links.stamp", &mut dst);
            self.start(
                Stage::Generate,
                Tool::Internal,
                b"cap-make",
                &[b"generate", b"links"],
                origin,
            )?;
            add_output(self.last(), &dst[..dn])?;
        }
        if kobj_node != NONE {
            let mut dst = [0u8; PATH];
            let dn = self.generated(places.build, b"include/generated/.kobj.stamp", &mut dst);
            self.start(
                Stage::Generate,
                Tool::Internal,
                b"cap-make",
                &[b"generate", b"kobj"],
                origin,
            )?;
            let mut e = store.first(kobj_node);
            while e != NONE {
                let mut src = [0u8; PATH];
                let sn = relative(store, e, store.text(e), &mut src);
                add_input(self.last(), &src[..sn])?;
                e = store.next(e);
            }
            add_output(self.last(), &dst[..dn])?;
        }

        let mut links = Words::BLANK;
        let offsets_node = crate::zephyr::lookup_layered(store, resolved, b":offsets-from");
        if offsets_node != NONE {
            let mut src = [0u8; PATH];
            let sn = relative(store, offsets_node, store.text(offsets_node), &mut src);
            let mut lisp = [0u8; PATH];
            let ln = self.intermediate(places.build, b"offsets", b"offsets.c", b".lisp", &mut lisp);
            let mut asm = [0u8; PATH];
            let an =
                self.intermediate(places.build, b"offsets", b"offsets.c", b".s.lisp", &mut asm);
            let mut obj = [0u8; PATH];
            let on = self.intermediate(places.build, b"offsets", b"offsets.c", b".o", &mut obj);
            let mut facts = [0u8; PATH];
            let fn_len = self.intermediate(
                places.build,
                b"offsets",
                b"offsets.c",
                b".facts",
                &mut facts,
            );
            let mut off_h = [0u8; PATH];
            let ohn = self.generated(
                places.build,
                b"include/generated/zephyr/offsets.h",
                &mut off_h,
            );

            let mut gen_inc_copy = [0u8; PATH];
            let gil = copy(&mut gen_inc_copy, &self.gen_inc[..self.gen_inc_len]);
            let mut gen_z_copy = [0u8; PATH];
            let gzl = copy(&mut gen_z_copy, &self.gen_z_inc[..self.gen_z_inc_len]);
            let mut ac_copy = [0u8; PATH];
            let acl = copy(&mut ac_copy, &self.autoconf[..self.autoconf_len]);

            let from = From {
                body: NONE,
                board: self.board,
                source: NONE,
                sdk: self.sdk,
                project: self.project,
                firmware: self.firmware,
                library: false,
                thread_count: self.thread_count,
                thread_max_priority: self.thread_max_priority,
                gen_inc: &gen_inc_copy[..gil],
                gen_z_inc: &gen_z_copy[..gzl],
                autoconf: &ac_copy[..acl],
            };

            let sdk_body = self.sdk;
            let proj_body_for_off = self.project;
            self.start(
                Stage::OffsetsConvert,
                Tool::Cap,
                b"cap-lang-cc",
                &[b"import", b"offsets", b"offsets.c"],
                origin,
            )?;
            let o = self.last();
            add_arguments(o, &[b"import", b"--target", &target_buf[..target_len]])?;
            if y_draft {
                add_arguments(o, &[b"--allow-draft", b"y=0.9.10"])?;
            }
            add_arguments(o, &[b"--environment", b"freestanding"])?;
            add_flags(store, &from, o, b"")?;
            add_ignores_layered(store, o, sdk_body, proj_body_for_off, NONE)?;
            add_arguments(
                o,
                &[b"--facts", &facts[..fn_len], b"-o", &lisp[..ln], &src[..sn]],
            )?;
            add_input(o, &src[..sn])?;
            if acl > 0 {
                add_input(o, &ac_copy[..acl])?;
            }
            add_output(o, &facts[..fn_len])?;
            add_output(o, &lisp[..ln])?;

            self.start(
                Stage::OffsetsLower,
                Tool::Cap,
                b"cap-lisp",
                &[b"lower", b"offsets", b"offsets.c"],
                origin,
            )?;
            let o = self.last();
            add_arguments(o, &[b"--target", &target_buf[..target_len]])?;
            if y_draft {
                add_arguments(o, &[b"--allow-draft", b"y=0.9.10"])?;
            }
            add_arguments(o, &[b"-o", &asm[..an], &lisp[..ln]])?;
            add_input(o, &lisp[..ln])?;
            add_output(o, &asm[..an])?;

            self.start(
                Stage::OffsetsAssemble,
                Tool::Cap,
                b"cap-as",
                &[b"assemble", b"offsets", b"offsets.c"],
                origin,
            )?;
            let o = self.last();
            add_arguments(o, &[b"--target", &target_buf[..target_len]])?;
            if y_draft {
                add_arguments(o, &[b"--allow-draft", b"y=0.9.10"])?;
            }
            add_arguments(o, &[b"-o", &obj[..on], &asm[..an]])?;
            add_input(o, &asm[..an])?;
            add_output(o, &obj[..on])?;

            self.start(
                Stage::OffsetsExtract,
                Tool::Internal,
                b"cap-make",
                &[b"generate", b"offsets"],
                origin,
            )?;
            add_input(self.last(), &obj[..on])?;
            add_output(self.last(), &off_h[..ohn])?;

            if !links.add(&obj[..on]) {
                return Err(Stop::Full);
            }
        }

        let members = members(store, resolved)?;
        let mut m = 0;
        while m < members.count {
            let form = members.forms[m];
            m += 1;
            if !self.component(
                system,
                store,
                problems,
                form,
                store.head(form),
                places,
                &mut links,
            )? {
                good = false;
            }
        }
        if !good {
            return Ok(false);
        }

        let isr_node = crate::zephyr::lookup_layered(store, resolved, b":isr-tables");
        if isr_node != NONE
            && store.shape(isr_node) == Shape::Boolean
            && store.get(isr_node).value == 1
        {
            let mut isr_asm = [0u8; PATH];
            let ian = self.generated(places.build, b"isr_tables.s.lisp", &mut isr_asm);
            let mut isr_obj = [0u8; PATH];
            let ion = self.generated(places.build, b"isr_tables.o", &mut isr_obj);
            self.start(
                Stage::Compartment,
                Tool::Internal,
                b"cap-make",
                &[b"generate", b"isr_tables"],
                origin,
            )?;
            let o = self.last();
            let mut i = 0;
            while i < links.count() {
                let mut p = [0u8; PATH];
                let pn = copy(&mut p, links.get(i));
                add_input(o, &p[..pn])?;
                i += 1;
            }
            add_output(o, &isr_asm[..ian])?;

            self.start(
                Stage::PostAssemble,
                Tool::Cap,
                b"cap-as",
                &[b"assemble", b"isr_tables"],
                origin,
            )?;
            let o = self.last();
            add_arguments(o, &[b"--target", &target_buf[..target_len]])?;
            if y_draft {
                add_arguments(o, &[b"--allow-draft", b"y=0.9.10"])?;
            }
            add_arguments(o, &[b"-o", &isr_obj[..ion], &isr_asm[..ian]])?;
            add_input(o, &isr_asm[..ian])?;
            add_output(o, &isr_obj[..ion])?;
            if !links.add(&isr_obj[..ion]) {
                return Err(Stop::Full);
            }
        }

        let mut image = [0u8; PATH];
        let mut file = [0u8; PATH];
        let fnn = concat(&[name, self.output_kind.extension()], &mut file).unwrap_or(0);
        let folder = if places.output.is_empty() {
            places.build
        } else {
            places.output
        };
        let inn = join(folder, &file[..fnn], &mut image).unwrap_or(0);
        self.image_length = copy(&mut self.image, &image[..inn]);
        match self.output_kind {
            OutputKind::Firmware => {
                let mut facts = [0u8; PATH];
                let fan = self.generated(places.build, b"resolved.lisp", &mut facts);
                self.start(
                    Stage::Firmware,
                    Tool::Cap,
                    b"cap-ld",
                    &[b"link", b"firmware", name],
                    origin,
                )?;
                let o = self.last();
                add_arguments(o, &[b"--firmware", &facts[..fan], b"-o", &image[..inn]])?;
                add_input(o, &facts[..fan])?;
                let mut i = 0;
                while i < links.count() {
                    let mut p = [0u8; PATH];
                    let pn = copy(&mut p, links.get(i));
                    add_arguments(o, &[&p[..pn]])?;
                    add_input(o, &p[..pn])?;
                    i += 1;
                }
                add_output(o, &image[..inn])?;
            }
            OutputKind::Archive => {
                self.start(
                    Stage::Firmware,
                    Tool::Cap,
                    b"cap-compat-ar",
                    &[b"archive", name],
                    origin,
                )?;
                let o = self.last();
                add_arguments(o, &[b"rcs", &image[..inn]])?;
                let mut i = 0;
                while i < links.count() {
                    let mut p = [0u8; PATH];
                    let pn = copy(&mut p, links.get(i));
                    add_arguments(o, &[&p[..pn]])?;
                    add_input(o, &p[..pn])?;
                    i += 1;
                }
                add_output(o, &image[..inn])?;
            }
            _ => {
                let link_map = crate::zephyr::merged_map(store, resolved, b":link", false)?;
                let label = self.output_kind.label();
                let mut dl_buf = [0u8; PATH];
                let dl_len = copy(
                    &mut dl_buf,
                    &self.dynamic_linker[..self.dynamic_linker_length],
                );
                self.start(
                    Stage::Firmware,
                    Tool::Cap,
                    b"cap-ld",
                    &[b"link", label, name],
                    origin,
                )?;
                let kind = self.output_kind;
                let o = self.last();
                match kind {
                    OutputKind::Compartment => add_arguments(o, &[b"--compartment"])?,
                    OutputKind::Pie => add_arguments(o, &[b"--pie"])?,
                    OutputKind::Shared => add_arguments(o, &[b"-shared"])?,
                    OutputKind::Dynamic => {
                        add_arguments(o, &[b"--dynamic-linker", &dl_buf[..dl_len]])?;
                    }
                    OutputKind::Raw => add_arguments(o, &[b"--raw"])?,
                    _ => {}
                }
                if link_map != NONE {
                    add_link_layout(store, link_map, o)?;
                }
                add_arguments(o, &[b"-o", &image[..inn]])?;
                let mut i = 0;
                while i < links.count() {
                    let mut p = [0u8; PATH];
                    let pn = copy(&mut p, links.get(i));
                    add_arguments(o, &[&p[..pn]])?;
                    add_input(o, &p[..pn])?;
                    i += 1;
                }
                add_output(o, &image[..inn])?;
            }
        }
        self.flush_current()?;
        Ok(true)
    }

    fn generated(&self, build: &[u8], name: &[u8], out: &mut [u8; PATH]) -> usize {
        join(build, name, out).unwrap_or(0)
    }

    #[allow(clippy::too_many_arguments)]
    fn cap_unit(
        &mut self,
        source: &[u8],
        owner: &[u8],
        stem: &[u8],
        build: &[u8],
        siblings: &Words,
        origin: Origin,
        object: &mut [u8; PATH],
    ) -> Result<usize, Stop> {
        let mut target_buf = [0u8; 128];
        let target_len = copy(&mut target_buf, &self.target[..self.target_length]);
        let y_draft = target_needs_y_draft(&target_buf[..target_len]);
        let compress = target_supports_compressed(&target_buf[..target_len]);
        let release = self.release;
        let is_cheriot_comp = !self.library
            && (self.output_kind == OutputKind::Firmware
                || self.output_kind == OutputKind::Compartment);
        let mut opt_lisp = [0u8; PATH];
        let mut oln = 0usize;
        if release {
            oln = self.intermediate(build, owner, stem, b".opt.lisp", &mut opt_lisp);
            self.start(
                Stage::SourceOptimize,
                Tool::Cap,
                b"cap-opt",
                &[b"source-opt", owner, stem],
                origin,
            )?;
            let o = self.last();
            add_arguments(o, &[b"--target", &target_buf[..target_len]])?;
            if y_draft {
                add_arguments(o, &[b"--allow-draft", b"y=0.9.10"])?;
            }
            if is_cheriot_comp {
                add_arguments(o, &[b"--compartment", owner])?;
            }
            let mut si = 0usize;
            let mut added = 0usize;
            while si < siblings.count() && added < 16 {
                let sib = siblings.get(si);
                si += 1;
                if sib != source {
                    let mut sb = [0u8; PATH];
                    let sbn = copy(&mut sb, sib);
                    add_arguments(o, &[b"--inline-from", &sb[..sbn]])?;
                    add_input(o, &sb[..sbn])?;
                    added += 1;
                }
            }
            add_arguments(o, &[b"-o", &opt_lisp[..oln], source])?;
            add_input(o, source)?;
            add_output(o, &opt_lisp[..oln])?;
        }
        let lower_input: &[u8] = if release { &opt_lisp[..oln] } else { source };
        let mut assembly = [0u8; PATH];
        let asn = self.intermediate(build, owner, stem, b".s.lisp", &mut assembly);
        let mut opt_assembly = [0u8; PATH];
        let oan = if release {
            self.intermediate(build, owner, stem, b".s.opt.lisp", &mut opt_assembly)
        } else {
            0
        };
        let obn = self.intermediate(build, owner, stem, b".o", object);
        self.start(
            Stage::Lower,
            Tool::Cap,
            b"cap-lisp",
            &[b"lower", owner, stem],
            origin,
        )?;
        let medany = self.medany;
        let function_sections = self.function_sections;
        let data_sections = self.data_sections;
        let o = self.last();
        add_arguments(o, &[b"--target", &target_buf[..target_len]])?;
        if y_draft {
            add_arguments(o, &[b"--allow-draft", b"y=0.9.10"])?;
        }
        if medany {
            add_arguments(o, &[b"--code-model", b"medany"])?;
        }
        if function_sections {
            add_arguments(o, &[b"--function-sections"])?;
        }
        if data_sections {
            add_arguments(o, &[b"--data-sections"])?;
        }
        add_arguments(o, &[b"-o", &assembly[..asn], lower_input])?;
        add_input(o, lower_input)?;
        add_output(o, &assembly[..asn])?;
        if release {
            self.start(
                Stage::Optimize,
                Tool::Cap,
                b"cap-opt",
                &[b"opt", owner, stem],
                origin,
            )?;
            let o = self.last();
            add_arguments(o, &[b"--target", &target_buf[..target_len]])?;
            if y_draft {
                add_arguments(o, &[b"--allow-draft", b"y=0.9.10"])?;
            }
            if compress {
                add_arguments(o, &[b"--compress"])?;
            }
            add_arguments(o, &[b"-o", &opt_assembly[..oan], &assembly[..asn]])?;
            add_input(o, &assembly[..asn])?;
            add_output(o, &opt_assembly[..oan])?;
        }
        let assemble_input: &[u8] = if release {
            &opt_assembly[..oan]
        } else {
            &assembly[..asn]
        };
        self.start(
            Stage::Assemble,
            Tool::Cap,
            b"cap-as",
            &[b"assemble", owner, stem],
            origin,
        )?;
        let o = self.last();
        add_arguments(o, &[b"--target", &target_buf[..target_len]])?;
        if y_draft {
            add_arguments(o, &[b"--allow-draft", b"y=0.9.10"])?;
        }
        add_arguments(o, &[b"-o", &object[..obn], assemble_input])?;
        add_input(o, assemble_input)?;
        add_output(o, &object[..obn])?;
        Ok(obn)
    }

    #[allow(clippy::too_many_arguments)]
    fn component(
        &mut self,
        system: &mut System,
        store: &Store,
        problems: &mut Problems,
        form: u32,
        head: &[u8],
        places: &Places,
        links: &mut Words,
    ) -> Result<bool, Stop> {
        let body = Resolved::body(store, form);
        let name = Resolved::name(store, form);
        let sources = store.lookup(body, b":sources");
        self.library = head == b"library";
        if sources == NONE || store.first(sources) == NONE {
            return Ok(true);
        }
        let mut objects = Words::BLANK;
        let mut siblings = Words::BLANK;
        if self.release {
            let mut sp = store.first(sources);
            while sp != NONE {
                let sat = if store.shape(sp) == Shape::Map {
                    store.lookup(sp, b":path")
                } else {
                    sp
                };
                let mut spath = [0u8; PATH];
                let spn = relative(store, sat, store.text(sat), &mut spath);
                let sp_slice = &spath[..spn];
                let mut sstem = [0u8; PATH];
                let ssn = unique_stem(store, sources, sp, basename(sp_slice), &mut sstem);
                match Language::parse(sp_slice) {
                    Some(Language::Lisp) => {
                        let _ = siblings.add(sp_slice);
                    }
                    Some(Language::C) | Some(Language::Cpp) | Some(Language::Rust) => {
                        let mut slisp = [0u8; PATH];
                        let sln = self.intermediate(
                            places.build,
                            name,
                            &sstem[..ssn],
                            b".lisp",
                            &mut slisp,
                        );
                        if sln > 0 {
                            let _ = siblings.add(&slisp[..sln]);
                        }
                    }
                    _ => {}
                }
                sp = store.next(sp);
            }
        }
        let mut good = true;
        let mut include = [0u8; PATH];
        let inc = if self.output_kind == OutputKind::Firmware {
            join(places.build, b"include", &mut include).unwrap_or(0)
        } else {
            0
        };
        let mut s = store.first(sources);
        while s != NONE {
            self.source = if store.shape(s) == Shape::Map {
                s
            } else {
                NONE
            };
            let at = if self.source == NONE {
                s
            } else {
                store.lookup(s, b":path")
            };
            let mut path = [0u8; PATH];
            let pn = relative(store, at, store.text(at), &mut path);
            let path = &path[..pn];
            let mut stem = [0u8; PATH];
            let sn = unique_stem(store, sources, s, basename(path), &mut stem);
            let file = &stem[..sn];
            let language = Language::parse(path);
            let origin = store.origin(s);
            let mut object = [0u8; PATH];
            let mut on = 0;
            match language {
                Some(Language::Lisp) => {
                    on = self.cap_unit(
                        path,
                        name,
                        file,
                        places.build,
                        &siblings,
                        origin,
                        &mut object,
                    )?;
                }
                Some(Language::Assembly)
                | Some(Language::Gnu)
                | Some(Language::GnuPreprocessed) => {
                    on = self.assembled(
                        store,
                        body,
                        path,
                        name,
                        file,
                        language == Some(Language::GnuPreprocessed),
                        places,
                        &include[..inc],
                        origin,
                        &mut object,
                    )?;
                }
                Some(Language::Object) => {
                    on = copy(&mut object, path);
                }
                Some(Language::Cpp) | Some(Language::C) | Some(Language::Rust) => {
                    if let Some(l) = language {
                        on = self.converted(
                            store,
                            body,
                            path,
                            name,
                            file,
                            l,
                            places,
                            &include[..inc],
                            &siblings,
                            origin,
                            &mut object,
                        )?;
                    }
                }
                None => {
                    problems.parts(
                        system,
                        store,
                        s,
                        b"B005",
                        &[file, b": cap-make does not know this kind of source"],
                    );
                    good = false;
                }
            }
            if on > 0 && !objects.add(&object[..on]) {
                return Err(Stop::Full);
            }
            s = store.next(s);
        }
        if !good {
            return Ok(false);
        }
        if self.output_kind != OutputKind::Firmware {
            let mut i = 0;
            while i < objects.count() {
                if !links.add(objects.get(i)) {
                    return Err(Stop::Full);
                }
                i += 1;
            }
            return Ok(true);
        }
        let mut output = [0u8; PATH];
        let outn = concat(&[name, b".", head, b".o"], &mut output).unwrap_or(0);
        let mut out_path = [0u8; PATH];
        let opn = join(places.build, &output[..outn], &mut out_path).unwrap_or(0);
        let kind: &[u8] = if head == b"compartment" {
            b"compartment"
        } else {
            b"library"
        };
        self.start(
            Stage::Compartment,
            Tool::Cap,
            b"cap-ld",
            &[b"link", kind, name],
            store.origin(form),
        )?;
        let o = self.last();
        add_arguments(o, &[b"--compartment", b"--gc", b"-o", &out_path[..opn]])?;
        let mut i = 0;
        while i < objects.count() {
            let mut p = [0u8; PATH];
            let pn = copy(&mut p, objects.get(i));
            add_arguments(o, &[&p[..pn]])?;
            add_input(o, &p[..pn])?;
            i += 1;
        }
        add_output(o, &out_path[..opn])?;
        if !links.add(&out_path[..opn]) {
            return Err(Stop::Full);
        }
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    fn converted(
        &mut self,
        store: &Store,
        body: u32,
        path: &[u8],
        owner: &[u8],
        file: &[u8],
        language: Language,
        places: &Places,
        include: &[u8],
        siblings: &Words,
        origin: Origin,
        object: &mut [u8; PATH],
    ) -> Result<usize, Stop> {
        let converter = match language.converter() {
            Some(c) => c,
            None => return Ok(0),
        };
        let mut target_buf = [0u8; 128];
        let target_len = copy(&mut target_buf, &self.target[..self.target_length]);
        let y_draft = target_needs_y_draft(&target_buf[..target_len]);
        let is_cheriot_comp =
            self.output_kind == OutputKind::Firmware || self.output_kind == OutputKind::Compartment;
        let is_freestanding = is_cheriot_comp || self.board != NONE;
        let mut lisp = [0u8; PATH];
        let lp = self.intermediate(places.build, owner, file, b".lisp", &mut lisp);
        self.start(
            Stage::Convert,
            Tool::Cap,
            converter.program,
            &[b"import", owner, file],
            origin,
        )?;
        let mut gen_inc_copy = [0u8; PATH];
        let gil = copy(&mut gen_inc_copy, &self.gen_inc[..self.gen_inc_len]);
        let mut gen_z_copy = [0u8; PATH];
        let gzl = copy(&mut gen_z_copy, &self.gen_z_inc[..self.gen_z_inc_len]);
        let mut ac_copy = [0u8; PATH];
        let acl = copy(&mut ac_copy, &self.autoconf[..self.autoconf_len]);
        let from = From {
            body,
            board: self.board,
            source: self.source,
            sdk: self.sdk,
            project: self.project,
            firmware: self.firmware,
            library: self.library && is_cheriot_comp,
            thread_count: self.thread_count,
            thread_max_priority: self.thread_max_priority,
            gen_inc: &gen_inc_copy[..gil],
            gen_z_inc: &gen_z_copy[..gzl],
            autoconf: &ac_copy[..acl],
        };
        let library = self.library;
        let sdk_body = self.sdk;
        let proj_body = self.project;
        let mut facts = [0u8; PATH];
        let fp = self.intermediate(places.build, owner, file, b".facts", &mut facts);
        let o = self.last();
        add_arguments(o, &[b"import"])?;
        if !converter.dialect.is_empty() {
            add_arguments(o, &[b"--language", converter.dialect])?;
        }
        if converter.target {
            add_arguments(o, &[b"--target", &target_buf[..target_len]])?;
            if y_draft {
                add_arguments(o, &[b"--allow-draft", b"y=0.9.10"])?;
            }
            if is_freestanding {
                add_arguments(o, &[b"--environment", b"freestanding"])?;
            }
            add_flags(store, &from, o, include)?;
        } else if converter.language == cap_common::language::Language::Rust {
            add_arguments(o, &[b"--target", &target_buf[..target_len]])?;
        }
        if converter.target && !library && is_cheriot_comp {
            add_arguments(o, &[b"--compartment", owner])?;
        }
        if converter.infer {
            add_ignores_layered(store, o, sdk_body, proj_body, body)?;
            if places.defer_cross_tu_warnings {
                add_arguments(o, &[b"--defer-cross-tu-warnings"])?;
            }
            add_arguments(o, &[b"--facts", &facts[..fp]])?;
            add_output(o, &facts[..fp])?;
        }
        add_arguments(o, &[b"-o", &lisp[..lp], path])?;
        add_input(o, path)?;
        if acl > 0 {
            add_input(o, &ac_copy[..acl])?;
        }
        add_output(o, &lisp[..lp])?;
        self.cap_unit(&lisp[..lp], owner, file, places.build, siblings, origin, object)
    }

    #[allow(clippy::too_many_arguments)]
    fn assembled(
        &mut self,
        store: &Store,
        body: u32,
        path: &[u8],
        owner: &[u8],
        file: &[u8],
        preprocess: bool,
        places: &Places,
        include: &[u8],
        origin: Origin,
        object: &mut [u8; PATH],
    ) -> Result<usize, Stop> {
        let mut target_buf = [0u8; 128];
        let target_len = copy(&mut target_buf, &self.target[..self.target_length]);
        let y_draft = target_needs_y_draft(&target_buf[..target_len]);
        let mut gen_inc_copy = [0u8; PATH];
        let gil = copy(&mut gen_inc_copy, &self.gen_inc[..self.gen_inc_len]);
        let mut gen_z_copy = [0u8; PATH];
        let gzl = copy(&mut gen_z_copy, &self.gen_z_inc[..self.gen_z_inc_len]);
        let mut ac_copy = [0u8; PATH];
        let acl = copy(&mut ac_copy, &self.autoconf[..self.autoconf_len]);
        let mut source = [0u8; PATH];
        let mut sn = copy(&mut source, path);
        if preprocess {
            let mut pre = [0u8; PATH];
            let pn = self.intermediate(places.build, owner, file, b".s", &mut pre);
            self.start(
                Stage::Convert,
                Tool::Cap,
                b"cap-lang-cc",
                &[b"preprocess", owner, file],
                origin,
            )?;
            let from = From {
                body,
                board: self.board,
                source: self.source,
                sdk: self.sdk,
                project: self.project,
                firmware: self.firmware,
                library: self.library && self.output_kind == OutputKind::Firmware,
                thread_count: self.thread_count,
                thread_max_priority: self.thread_max_priority,
                gen_inc: &gen_inc_copy[..gil],
                gen_z_inc: &gen_z_copy[..gzl],
                autoconf: &ac_copy[..acl],
            };
            let o = self.last();
            add_arguments(
                o,
                &[b"parse", b"--target", &target_buf[..target_len], b"-E"],
            )?;
            if y_draft {
                add_arguments(o, &[b"--allow-draft", b"y=0.9.10"])?;
            }
            add_flags(store, &from, o, include)?;
            add_arguments(o, &[b"-o", &pre[..pn], path])?;
            add_input(o, path)?;
            if acl > 0 {
                add_input(o, &ac_copy[..acl])?;
            }
            add_output(o, &pre[..pn])?;
            sn = copy(&mut source, &pre[..pn]);
        }
        let gnu = match Language::parse(path) {
            Some(l) => l.is_gnu(),
            None => false,
        };
        if gnu {
            let mut lisp = [0u8; PATH];
            let ln = self.intermediate(places.build, owner, file, b".s.lisp", &mut lisp);
            self.start(
                Stage::Lower,
                Tool::Cap,
                b"cap-lang-asm",
                &[b"lower", owner, file],
                origin,
            )?;
            let from = From {
                body,
                board: self.board,
                source: self.source,
                sdk: self.sdk,
                project: self.project,
                firmware: self.firmware,
                library: self.library && self.output_kind == OutputKind::Firmware,
                thread_count: self.thread_count,
                thread_max_priority: self.thread_max_priority,
                gen_inc: &gen_inc_copy[..gil],
                gen_z_inc: &gen_z_copy[..gzl],
                autoconf: &ac_copy[..acl],
            };
            let o = self.last();
            add_arguments(o, &[b"import", b"-I", dirname(path)])?;
            add_list(store, o, from.body, b":include", b"-I", true)?;
            add_list(store, o, from.board, b":driver-include", b"-I", true)?;
            add_list(store, o, from.sdk, b":include", b"-I", true)?;
            add_arguments(o, &[b"--target", &target_buf[..target_len]])?;
            if y_draft {
                add_arguments(o, &[b"--allow-draft", b"y=0.9.10"])?;
            }
            add_arguments(o, &[b"-o", &lisp[..ln], &source[..sn]])?;
            add_input(o, &source[..sn])?;
            add_output(o, &lisp[..ln])?;
            sn = copy(&mut source, &lisp[..ln]);
        }
        let on = self.intermediate(places.build, owner, file, b".o", object);
        self.start(
            Stage::Assemble,
            Tool::Cap,
            b"cap-as",
            &[b"assemble", owner, file],
            origin,
        )?;
        let o = self.last();
        add_arguments(o, &[b"--target", &target_buf[..target_len]])?;
        if y_draft {
            add_arguments(o, &[b"--allow-draft", b"y=0.9.10"])?;
        }
        add_arguments(o, &[b"-o", &object[..on], &source[..sn]])?;
        add_input(o, &source[..sn])?;
        add_output(o, &object[..on])?;
        Ok(on)
    }

    fn intermediate(
        &self,
        build: &[u8],
        owner: &[u8],
        file: &[u8],
        suffix: &[u8],
        out: &mut [u8; PATH],
    ) -> usize {
        let mut folder = [0u8; PATH];
        let fl = join(build, owner, &mut folder).unwrap_or(0);
        let mut name = [0u8; PATH];
        let nl = concat(&[file, suffix], &mut name).unwrap_or(0);
        join(&folder[..fl], &name[..nl], out).unwrap_or(0)
    }
}

fn add_arguments(o: &mut Operation, words: &[&[u8]]) -> Result<(), Stop> {
    let mut i = 0;
    while i < words.len() {
        if !o.arguments.add(words[i]) {
            return Err(Stop::Full);
        }
        i += 1;
    }
    Ok(())
}

fn add_input(o: &mut Operation, path: &[u8]) -> Result<(), Stop> {
    if o.inputs.add(path) {
        Ok(())
    } else {
        Err(Stop::Full)
    }
}

fn add_output(o: &mut Operation, path: &[u8]) -> Result<(), Stop> {
    if o.outputs.add(path) {
        Ok(())
    } else {
        Err(Stop::Full)
    }
}

fn unique_stem(store: &Store, sources: u32, at: u32, file: &[u8], out: &mut [u8; PATH]) -> usize {
    let mut same = 1u64;
    let mut s = store.first(sources);
    while s != NONE && s != at {
        let p = if store.shape(s) == Shape::Map {
            store.lookup(s, b":path")
        } else {
            s
        };
        if p != NONE && basename(store.text(p)) == file {
            same += 1;
        }
        s = store.next(s);
    }
    if same == 1 {
        return copy(out, file);
    }
    let mut n = [0u8; 20];
    let nn = decimal(same, &mut n);
    concat(&[file, b".", &n[..nn]], out).unwrap_or(0)
}

struct From<'a> {
    body: u32,
    board: u32,
    source: u32,
    sdk: u32,
    project: u32,
    firmware: u32,
    library: bool,
    thread_count: u64,
    thread_max_priority: u64,
    gen_inc: &'a [u8],
    gen_z_inc: &'a [u8],
    autoconf: &'a [u8],
}

fn target_supports_compressed(target: &[u8]) -> bool {
    if target.len() < 5 {
        return false;
    }
    // Find first '_' separating base ISA (e.g. rv64imac, rv32emc) from multi-letter extensions.
    let mut first_sep = target.len();
    let mut i = 0;
    while i < target.len() {
        if target[i] == b'_' {
            first_sep = i;
            break;
        }
        i += 1;
    }
    let start = if target.len() >= 4
        && (target[0] == b'r' || target[0] == b'R')
        && (target[1] == b'v' || target[1] == b'V')
    {
        4
    } else {
        0
    };
    let mut j = start;
    while j < first_sep {
        if target[j] == b'c' || target[j] == b'C' {
            return true;
        }
        j += 1;
    }
    let mut pos = first_sep;
    while pos < target.len() {
        if target[pos] == b'_' {
            pos += 1;
            continue;
        }
        let s = pos;
        while pos < target.len() && target[pos] != b'_' {
            pos += 1;
        }
        let ext = &target[s..pos];
        if ext.len() == 3
            && (ext[0] == b'z' || ext[0] == b'Z')
            && (ext[1] == b'c' || ext[1] == b'C')
            && (ext[2] == b'a' || ext[2] == b'A' || ext[2] == b'y' || ext[2] == b'Y')
        {
            return true;
        }
        if ext.len() == 1 && (ext[0] == b'c' || ext[0] == b'C') {
            return true;
        }
    }
    false
}

fn target_needs_y_draft(target: &[u8]) -> bool {
    let mut i = 0;
    while i < target.len() && target[i] != b'_' && target[i] != b'-' {
        if target[i] == b'y' {
            return true;
        }
        i += 1;
    }
    false
}

fn has_flag_layered(store: &Store, sdk: u32, project: u32, firmware: u32, want: &[u8]) -> bool {
    let layers: [u32; 3] = [sdk, project, firmware];
    let mut i = 0;
    while i < layers.len() {
        if layers[i] != NONE {
            let list = store.lookup(layers[i], b":flags");
            let mut e = if list == NONE {
                NONE
            } else {
                store.first(list)
            };
            while e != NONE {
                if store.shape(e) == Shape::Text && store.text(e) == want {
                    return true;
                }
                e = store.next(e);
            }
        }
        i += 1;
    }
    false
}

fn add_flags(store: &Store, from: &From, o: &mut Operation, generated: &[u8]) -> Result<(), Stop> {
    if !generated.is_empty() && !o.arguments.add_joined(b"-I", generated) {
        return Err(Stop::Full);
    }
    if !from.gen_z_inc.is_empty() && !o.arguments.add_joined(b"-I", from.gen_z_inc) {
        return Err(Stop::Full);
    }
    if !from.gen_inc.is_empty() && !o.arguments.add_joined(b"-I", from.gen_inc) {
        return Err(Stop::Full);
    }
    add_list(store, o, from.body, b":include", b"-I", true)?;
    add_list(store, o, from.board, b":driver-include", b"-I", true)?;
    add_list(store, o, from.project, b":include-dirs", b"-I", true)?;
    add_list(store, o, from.sdk, b":include", b"-I", true)?;
    if !from.autoconf.is_empty() {
        add_arguments(o, &[b"-include", from.autoconf])?;
    }
    add_list(store, o, from.sdk, b":imacros", b"-include", true)?;
    add_list(store, o, from.sdk, b":force-include", b"-include", true)?;
    add_list(store, o, from.project, b":imacros", b"-include", true)?;
    add_list(store, o, from.project, b":force-include", b"-include", true)?;
    add_list(store, o, from.body, b":force-include", b"-include", true)?;
    add_list(store, o, from.source, b":force-include", b"-include", true)?;
    add_list(store, o, from.body, b":defines", b"-D", false)?;
    add_list(store, o, from.board, b":defines", b"-D", false)?;
    add_list(store, o, from.sdk, b":defines", b"-D", false)?;
    add_list(store, o, from.project, b":defines", b"-D", false)?;
    add_list(store, o, from.firmware, b":defines", b"-D", false)?;
    if from.library {
        add_arguments(o, &[b"-DCHERIOT_NO_AMBIENT_MALLOC"])?;
    }
    if from.board != NONE && from.gen_inc.is_empty() {
        board_macros(store, o, from.board)?;
    }
    if from.thread_count > 0 {
        let mut d = [0u8; 64];
        let n = copy(&mut d, b"-DCONFIG_THREADS_NUM=");
        let n = n + decimal(from.thread_count, &mut d[n..]);
        if !o.arguments.add(&d[..n]) {
            return Err(Stop::Full);
        }
        let n = copy(&mut d, b"-DCONFIG_THREAD_MAX_PRIORITY=");
        let n = n + decimal(from.thread_max_priority, &mut d[n..]);
        if !o.arguments.add(&d[..n]) {
            return Err(Stop::Full);
        }
    }
    let revocable = store.lookup(from.body, b":revocable-memory");
    let start = if from.board == NONE {
        NONE
    } else {
        store.lookup(from.board, b":revocable-start")
    };
    if revocable != NONE && store.get(revocable).value == 1 && start != NONE {
        let mut d = [0u8; 64];
        let n = hex(
            store.get(start).value,
            b"-DREVOKABLE_MEMORY_START=0x",
            &mut d,
        );
        if !o.arguments.add(&d[..n]) {
            return Err(Stop::Full);
        }
    }
    add_list(store, o, from.sdk, b":flags", b"", false)?;
    add_list(store, o, from.project, b":flags", b"", false)?;
    add_list(store, o, from.firmware, b":flags", b"", false)?;
    add_list(store, o, from.body, b":flags", b"", false)?;
    add_list(store, o, from.source, b":flags", b"", false)?;
    Ok(())
}

fn board_macros(store: &Store, o: &mut Operation, board: u32) -> Result<(), Stop> {
    let mut d = [0u8; 1024];
    let revoker = store.lookup(board, b":revoker");
    if revoker != NONE && !store.is(revoker, b":none") {
        if !o.arguments.add(b"-DTEMPORAL_SAFETY") {
            return Err(Stop::Full);
        }
        if store.is(revoker, b":software") && !o.arguments.add(b"-DSOFTWARE_REVOKER") {
            return Err(Stop::Full);
        }
    }
    let memory = store.lookup(board, b":memory");
    if memory != NONE {
        let mut r = store.first(memory);
        while r != NONE {
            let val = store.next(r);
            if val != NONE {
                let origin = store.lookup(val, b":origin");
                if origin != NONE {
                    let n = copy(&mut d, b"-DREVOKABLE_MEMORY_START=");
                    let n = n + decimal(store.get(origin).value, &mut d[n..]);
                    if !o.arguments.add(&d[..n]) {
                        return Err(Stop::Full);
                    }
                    break;
                }
                r = store.next(val);
            } else {
                break;
            }
        }
    }
    let mut k = 0;
    while k < 2 {
        let (key, name): (&[u8], &[u8]) = if k == 0 {
            (b":clock", b"-DCPU_TIMER_HZ=")
        } else {
            (b":tick-rate", b"-DTICK_RATE_HZ=")
        };
        k += 1;
        let v = store.lookup(board, key);
        if v != NONE {
            let n = copy(&mut d, name);
            let n = n + decimal(store.get(v).value, &mut d[n..]);
            if !o.arguments.add(&d[..n]) {
                return Err(Stop::Full);
            }
        }
    }
    let simulation = store.lookup(board, b":simulation");
    if simulation != NONE && store.get(simulation).value == 1 && !o.arguments.add(b"-DSIMULATION") {
        return Err(Stop::Full);
    }
    let devices = store.lookup(board, b":devices");
    let mut e = if devices == NONE {
        NONE
    } else {
        store.first(devices)
    };
    while e != NONE {
        let key = store.text(e);
        let bare = if !key.is_empty() && key[0] == b':' {
            &key[1..]
        } else {
            key
        };
        if !o.arguments.add_joined(b"-DDEVICE_EXISTS_", bare) {
            return Err(Stop::Full);
        }
        e = store.next(store.next(e));
    }
    let interrupts = store.lookup(board, b":interrupts");
    let mut e = if interrupts == NONE {
        NONE
    } else {
        store.first(interrupts)
    };
    if e != NONE {
        let mut n = copy(&mut d, b"-DCHERIOT_INTERRUPT_CONFIGURATION=");
        while e != NONE {
            let edge = store.lookup(e, b":edge-triggered");
            let edge_text: &[u8] = if edge != NONE && store.get(edge).value == 1 {
                b"true"
            } else {
                b"false"
            };
            n = append(&mut d, n, b"{");
            n += decimal(store.get(store.lookup(e, b":number")).value, &mut d[n..]);
            n = append(&mut d, n, b",");
            n += decimal(store.get(store.lookup(e, b":priority")).value, &mut d[n..]);
            n = append(&mut d, n, b",");
            n = append(&mut d, n, edge_text);
            n = append(&mut d, n, b"},");
            e = store.next(e);
        }
        if !o.arguments.add(&d[..n]) {
            return Err(Stop::Full);
        }
    }
    Ok(())
}

fn add_ignores_layered(
    store: &Store,
    o: &mut Operation,
    sdk: u32,
    project: u32,
    body: u32,
) -> Result<(), Stop> {
    let mut spatial = false;
    let mut temporal = false;
    let sources: [u32; 3] = [sdk, project, body];
    let mut s = 0;
    while s < sources.len() {
        let list = if sources[s] == NONE {
            NONE
        } else {
            store.lookup(sources[s], b":ignore")
        };
        let mut e = if list == NONE {
            NONE
        } else {
            store.first(list)
        };
        while e != NONE {
            if store.is(e, b":spatial") {
                spatial = true;
            } else if store.is(e, b":temporal") {
                temporal = true;
            }
            e = store.next(e);
        }
        s += 1;
    }
    if spatial {
        add_arguments(o, &[b"--ignore-spatial"])?;
    }
    if temporal {
        add_arguments(o, &[b"--ignore-temporal"])?;
    }
    Ok(())
}

fn add_link_layout(store: &Store, link: u32, o: &mut Operation) -> Result<(), Stop> {
    let gc = store.lookup(link, b":gc");
    if gc != NONE && store.shape(gc) == Shape::Boolean && store.get(gc).value == 1 {
        add_arguments(o, &[b"--gc"])?;
    }
    let nr = store.lookup(link, b":no-relax");
    if nr != NONE && store.shape(nr) == Shape::Boolean && store.get(nr).value == 1 {
        add_arguments(o, &[b"--no-relax"])?;
    }
    let entry = store.lookup(link, b":entry");
    if entry != NONE {
        add_arguments(o, &[b"--entry", store.text(entry)])?;
    }
    let ss = store.lookup(link, b":section-start");
    if ss != NONE {
        let mut k = store.first(ss);
        while k != NONE {
            let v = store.next(k);
            if v == NONE {
                break;
            }
            let sname = strip_colon_slice(store.text(k));
            let mut hb = [0u8; 32];
            let hn = hex(store.get(v).value, b"0x", &mut hb);
            let mut arg = [0u8; 256];
            let an = concat(&[sname, b"=", &hb[..hn]], &mut arg).unwrap_or(0);
            add_arguments(o, &[b"--section-start", &arg[..an]])?;
            k = store.next(v);
        }
    }
    let la = store.lookup(link, b":load-address");
    if la != NONE {
        let mut k = store.first(la);
        while k != NONE {
            let v = store.next(k);
            if v == NONE {
                break;
            }
            let sname = strip_colon_slice(store.text(k));
            let mut hb = [0u8; 32];
            let hn = hex(store.get(v).value, b"0x", &mut hb);
            let mut arg = [0u8; 256];
            let an = concat(&[sname, b"=", &hb[..hn]], &mut arg).unwrap_or(0);
            add_arguments(o, &[b"--load-address", &arg[..an]])?;
            k = store.next(v);
        }
    }
    let al = store.lookup(link, b":align");
    if al != NONE {
        let mut k = store.first(al);
        while k != NONE {
            let v = store.next(k);
            if v == NONE {
                break;
            }
            let sname = strip_colon_slice(store.text(k));
            let mut db = [0u8; 24];
            let dn = decimal(store.get(v).value, &mut db);
            let mut arg = [0u8; 256];
            let an = concat(&[sname, b"=", &db[..dn]], &mut arg).unwrap_or(0);
            add_arguments(o, &[b"--align", &arg[..an]])?;
            k = store.next(v);
        }
    }
    let gr = store.lookup(link, b":groups");
    if gr != NONE {
        let mut e = store.first(gr);
        while e != NONE {
            let out_n = store.lookup(e, b":out");
            let pat_n = store.lookup(e, b":pattern");
            if out_n != NONE && pat_n != NONE {
                let mut arg = [0u8; 256];
                let an =
                    concat(&[store.text(out_n), b"=", store.text(pat_n)], &mut arg).unwrap_or(0);
                add_arguments(o, &[b"--group", &arg[..an]])?;
                let sort_n = store.lookup(e, b":sort");
                if sort_n != NONE && store.get(sort_n).value == 1 {
                    add_arguments(o, &[b"--sort-by-name", store.text(pat_n)])?;
                }
                let keep_n = store.lookup(e, b":keep");
                if keep_n != NONE && store.get(keep_n).value == 1 {
                    add_arguments(o, &[b"--keep", store.text(pat_n)])?;
                }
            }
            e = store.next(e);
        }
    }
    let mut k = store.lookup(link, b":keep");
    if k != NONE {
        let mut e = store.first(k);
        while e != NONE {
            add_arguments(o, &[b"--keep", store.text(e)])?;
            e = store.next(e);
        }
    }
    k = store.lookup(link, b":sort-by-name");
    if k != NONE {
        let mut e = store.first(k);
        while e != NONE {
            add_arguments(o, &[b"--sort-by-name", store.text(e)])?;
            e = store.next(e);
        }
    }
    k = store.lookup(link, b":discard");
    if k != NONE {
        let mut e = store.first(k);
        while e != NONE {
            add_arguments(o, &[b"--discard", store.text(e)])?;
            e = store.next(e);
        }
    }
    let defs = store.lookup(link, b":defines");
    if defs != NONE {
        let mut k = store.first(defs);
        while k != NONE {
            let v = store.next(k);
            if v == NONE {
                break;
            }
            let sym = strip_colon_slice(store.text(k));
            let mut arg = [0u8; 256];
            let an = if store.shape(v) == Shape::Integer {
                let mut hb = [0u8; 32];
                let hn = hex(store.get(v).value, b"0x", &mut hb);
                concat(&[sym, b"=", &hb[..hn]], &mut arg).unwrap_or(0)
            } else {
                concat(&[sym, b"=", store.text(v)], &mut arg).unwrap_or(0)
            };
            add_arguments(o, &[b"--define", &arg[..an]])?;
            k = store.next(v);
        }
    }
    let ord = store.lookup(link, b":order");
    if ord != NONE {
        let mut joined = [0u8; 8192];
        let mut jn = 0usize;
        let mut e = store.first(ord);
        while e != NONE {
            let w = store.text(e);
            if jn > 0 && jn < joined.len() {
                joined[jn] = b',';
                jn += 1;
            }
            if jn + w.len() <= joined.len() {
                joined[jn..jn + w.len()].copy_from_slice(w);
                jn += w.len();
            }
            e = store.next(e);
        }
        if jn > 0 {
            add_arguments(o, &[b"--order", &joined[..jn]])?;
        }
    }
    Ok(())
}

fn strip_colon_slice(s: &[u8]) -> &[u8] {
    if !s.is_empty() && s[0] == b':' {
        &s[1..]
    } else {
        s
    }
}

fn add_list(
    store: &Store,
    o: &mut Operation,
    from: u32,
    key: &[u8],
    flag: &[u8],
    path: bool,
) -> Result<(), Stop> {
    let list = if from == NONE {
        NONE
    } else {
        store.lookup(from, key)
    };
    let mut e = if list == NONE {
        NONE
    } else {
        store.first(list)
    };
    while e != NONE {
        if store.shape(e) == Shape::Text {
            let mut p = [0u8; PATH];
            let n = if path {
                relative(store, e, store.text(e), &mut p)
            } else {
                copy(&mut p, store.text(e))
            };
            let added = if flag.is_empty() {
                o.arguments.add(&p[..n])
            } else if flag == b"-include" {
                o.arguments.add(flag) && o.arguments.add(&p[..n])
            } else {
                o.arguments.add_joined(flag, &p[..n])
            };
            if !added {
                return Err(Stop::Full);
            }
        }
        e = store.next(e);
    }
    Ok(())
}

const MEMBERS: usize = 128;

pub struct Members {
    pub forms: [u32; MEMBERS],
    pub count: usize,
}

impl Members {
    fn add(&mut self, form: u32) -> Result<(), Stop> {
        if form == NONE {
            return Ok(());
        }
        let mut i = 0;
        while i < self.count {
            if self.forms[i] == form {
                return Ok(());
            }
            i += 1;
        }
        if self.count == MEMBERS {
            return Err(Stop::Full);
        }
        self.forms[self.count] = form;
        self.count += 1;
        Ok(())
    }

    fn add_named(&mut self, store: &Store, forms: u32, list: u32, head: &[u8]) -> Result<(), Stop> {
        let mut e = if list == NONE {
            NONE
        } else {
            store.first(list)
        };
        while e != NONE {
            self.add(Resolved::find(store, forms, head, store.text(e)))?;
            e = store.next(e);
        }
        Ok(())
    }
}

pub fn members(store: &Store, resolved: &Resolved) -> Result<Members, Stop> {
    let firmware = Resolved::body(store, resolved.firmware);
    let mut m = Members {
        forms: [NONE; MEMBERS],
        count: 0,
    };
    m.add_named(
        store,
        resolved.forms,
        store.lookup(firmware, b":compartments"),
        b"compartment",
    )?;
    m.add_named(
        store,
        resolved.forms,
        store.lookup(firmware, b":libraries"),
        b"library",
    )?;
    let software = if resolved.board != NONE {
        let revoker = store.lookup(Resolved::body(store, resolved.board), b":revoker");
        revoker != NONE && store.is(revoker, b":software")
    } else {
        false
    };
    let mut f = store.first(resolved.forms);
    while f != NONE {
        let head = store.head(f);
        if head == b"compartment" || head == b"library" {
            let role = store.lookup(Resolved::body(store, f), b":role");
            if role != NONE && (software || !store.is(role, b":software-revoker")) {
                m.add(f)?;
            }
        }
        f = store.next(f);
    }
    let mut i = 0;
    while i < m.count {
        let needs = store.lookup(Resolved::body(store, m.forms[i]), b":needs");
        m.add_named(store, resolved.forms, needs, b"library")?;
        i += 1;
    }
    Ok(m)
}
