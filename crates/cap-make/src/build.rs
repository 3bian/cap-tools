// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cache::{Cache, Key};
use crate::generate;
use crate::plan::{Operation, Plan, Stage, Tool};
use crate::print::Out;
use crate::problem::Problems;
use crate::record::{Record, fingerprint};
use crate::resolve::Resolved;
use crate::value::{NONE, PATH, Stop, Store};
use cap_common::report::color::{CYAN, Color, GREEN, RESET, YELLOW};
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::text::path::{concat, dirname, join};
use cap_common::text::words::copy;

#[derive(Clone, Copy)]
struct RunningJob {
    file: File,
    index: usize,
    digest: [u8; 20],
    cache_key: Option<Key>,
}

const ARGUMENTS: usize = 1024;
const COMMAND_BYTES: usize = 65536;
pub const JOBS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EmitLispStage {
    Source,
    Opt,
    Lowered,
    AsmOpt,
    All,
}

impl EmitLispStage {
    pub fn parse(v: &[u8]) -> Option<EmitLispStage> {
        match v {
            b"source" => Some(EmitLispStage::Source),
            b"opt" => Some(EmitLispStage::Opt),
            b"lowered" => Some(EmitLispStage::Lowered),
            b"asm-opt" => Some(EmitLispStage::AsmOpt),
            b"all" => Some(EmitLispStage::All),
            _ => None,
        }
    }
}

pub struct Settings<'a> {
    pub build: &'a [u8],
    pub temp: &'a [u8],
    pub jobs: usize,
    pub verbose: bool,
    pub quiet: bool,
    pub dry_run: bool,
    pub emit_lisp: bool,
    pub emit_lisp_stage: EmitLispStage,
    pub emit_lisp_dir: &'a [u8],
    pub cache_dir: &'a [u8],
    pub no_cache: bool,
    pub color: Color,
}

struct Command {
    bytes: [u8; COMMAND_BYTES],
    starts: [u32; ARGUMENTS],
    ends: [u32; ARGUMENTS],
    used: usize,
    count: usize,
}

impl Command {
    const fn new() -> Command {
        Command {
            bytes: [0; COMMAND_BYTES],
            starts: [0; ARGUMENTS],
            ends: [0; ARGUMENTS],
            used: 0,
            count: 0,
        }
    }

    fn add(&mut self, word: &[u8]) -> Result<(), Stop> {
        if self.count == ARGUMENTS || self.used + word.len() > COMMAND_BYTES {
            return Err(Stop::Full);
        }
        let s = self.used;
        self.bytes[s..s + word.len()].copy_from_slice(word);
        self.starts[self.count] = s as u32;
        self.ends[self.count] = (s + word.len()) as u32;
        self.used += word.len();
        self.count += 1;
        Ok(())
    }

    fn slices<'c>(&'c self, out: &mut [&'c [u8]; ARGUMENTS]) -> usize {
        let mut i = 0;
        while i < self.count {
            out[i] = &self.bytes[self.starts[i] as usize..self.ends[i] as usize];
            i += 1;
        }
        self.count
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    resolved: &Resolved,
    plan: &Plan,
    settings: &Settings,
    record: &mut Record,
) -> Result<i32, Stop> {
    let mut path = [0u8; PATH];
    if !settings.dry_run && system.make_directory(settings.build).is_err() {
        problems.bare(system, b"B001", b"the build folder cannot be made");
        return Err(Stop::Usage);
    }
    let rn = join(settings.build, b"resolved.lisp", &mut path).unwrap_or(0);
    if !settings.dry_run && !write_resolved(system, store, resolved, &path[..rn]) {
        problems.bare(system, b"B001", b"resolved.lisp cannot be written");
        return Err(Stop::Usage);
    }

    let mut own = [0u8; PATH];
    let own_length = system.program(&mut own).unwrap_or(0);
    let tools = dirname(&own[..own_length]);
    let cache = if settings.no_cache || settings.dry_run {
        Cache::inactive()
    } else {
        Cache::open(system, settings.cache_dir)
    };

    let mut s = 0;
    while s < Stage::ALL.len() {
        let stage = Stage::ALL[s];
        let mut running: [Option<RunningJob>; JOBS] = [None; JOBS];
        let mut failed = false;
        let mut i = 0;
        while i < plan.count() {
            let op = plan.get(i);
            if op.stage != stage {
                i += 1;
                continue;
            }
            let mut command = Command::new();
            fill(&op, tools, &mut command)?;
            let mut slices: [&[u8]; ARGUMENTS] = [b""; ARGUMENTS];
            let n = command.slices(&mut slices);
            let digest = if op.tool == Tool::Internal {
                None
            } else {
                fingerprint(system, &op, &slices[1..n])
            };
            let fresh = if settings.no_cache {
                false
            } else {
                match (digest, record.get(op.id())) {
                    (Some(d), Some(r)) => d == r && outputs_exist(system, &op),
                    _ => false,
                }
            };
            if fresh && op.tool != Tool::Internal {
                if settings.verbose {
                    line(system, settings.color, b"Fresh", op.id(), b"");
                }
                i += 1;
                continue;
            }
            let op_cache_key = if cache.active && op.tool != Tool::Internal {
                build_op_cache_key(system, &cache, &op, &slices[1..n], settings.build)
            } else {
                None
            };
            if let Some(ref ck) = op_cache_key
                && try_fetch_op_outputs(system, &cache, ck, &op)
            {
                if settings.verbose {
                    line(system, settings.color, b"Cached", op.id(), b"");
                }
                if let Some(d) = digest {
                    record.set(op.id(), d);
                }
                i += 1;
                continue;
            }
            if !settings.quiet {
                let reason: &[u8] = if settings.verbose {
                    if settings.no_cache {
                        b" (--no-cache)"
                    } else if record.get(op.id()).is_none() {
                        b" (first build)"
                    } else {
                        b" (inputs or arguments changed)"
                    }
                } else {
                    b""
                };
                line(system, settings.color, verb(stage), op.id(), reason);
            }
            if settings.verbose {
                show(system, &slices[..n]);
            }
            if settings.dry_run {
                i += 1;
                continue;
            }
            if !make_parents(system, &op) {
                problems.parts(
                    system,
                    store,
                    NONE,
                    b"B011",
                    &[op.id(), b": its output folder cannot be made"],
                );
                failed = true;
                break;
            }
            if op.tool == Tool::Internal {
                if !generate::run(system, store, problems, resolved, &op, plan.target())? {
                    failed = true;
                    break;
                }
                i += 1;
                continue;
            }
            if settings.jobs <= 1 {
                let status = system.spawn(slices[0], &slices[1..n]).unwrap_or(-1);
                if status != 0 {
                    report_failure(system, store, problems, &op, status);
                    failed = true;
                    break;
                }
                if let Some(d) = digest {
                    record.set(op.id(), d);
                }
                if let Some(ref ck) = op_cache_key {
                    store_op_outputs(system, &cache, ck, &op);
                }
            } else {
                let slot = loop {
                    match free_slot(&running, settings.jobs) {
                        Some(k) => break k,
                        None => {
                            if !finish_one(
                                system,
                                store,
                                problems,
                                plan,
                                record,
                                &cache,
                                &mut running,
                            ) {
                                failed = true;
                            }
                        }
                    }
                };
                if failed {
                    break;
                }
                match system.spawn_piped(slices[0], &slices[1..n], &[]) {
                    Ok(file) => {
                        running[slot] = Some(RunningJob {
                            file,
                            index: i,
                            digest: digest.unwrap_or([0; 20]),
                            cache_key: op_cache_key,
                        });
                    }
                    Err(_) => {
                        report_failure(system, store, problems, &op, -1);
                        failed = true;
                        break;
                    }
                }
            }
            i += 1;
        }
        while any(&running) {
            if !finish_one(system, store, problems, plan, record, &cache, &mut running) {
                failed = true;
            }
        }
        if failed {
            return Ok(1);
        }
        if !settings.dry_run && !settings.emit_lisp_dir.is_empty() {
            mirror_stage_lisp(system, plan, stage, settings);
        }
        if settings.emit_lisp && stop_after_stage(stage, settings.emit_lisp_stage) {
            break;
        }
        s += 1;
    }
    if settings.dry_run {
        return Ok(0);
    }
    write_build_manifest(system, plan, settings);
    crate::sbom::emit_sbom(
        system,
        store,
        resolved,
        plan,
        settings.build,
        settings.emit_lisp,
    );
    if settings.emit_lisp {
        return Ok(0);
    }
    let count = unsafe_regions(system, plan);
    if !settings.quiet {
        let mut d = [0u8; 20];
        let dn = decimal(count, &mut d);
        line(system, settings.color, b"Unsafe", b"regions ", &d[..dn]);
    }
    let firmware = Resolved::body(store, resolved.firmware);
    let recorded = store.lookup(firmware, b":unsafe-regions");
    if recorded != NONE && store.get(recorded).value != count {
        let mut want = [0u8; 20];
        let wn = decimal(store.get(recorded).value, &mut want);
        let mut got = [0u8; 20];
        let gn = decimal(count, &mut got);
        problems.parts(
            system,
            store,
            recorded,
            b"B015",
            &[
                b"the build has ",
                &got[..gn],
                b" unsafe regions; the firmware records ",
                &want[..wn],
            ],
        );
        return Ok(1);
    }
    Ok(0)
}

fn stop_after_stage(stage: Stage, want: EmitLispStage) -> bool {
    match want {
        EmitLispStage::Source => stage == Stage::Convert,
        EmitLispStage::Opt => stage == Stage::SourceOptimize,
        EmitLispStage::Lowered => stage == Stage::Lower,
        EmitLispStage::AsmOpt | EmitLispStage::All => stage == Stage::Optimize,
    }
}

fn strip_build_prefix<'a>(path: &'a [u8], build: &[u8]) -> &'a [u8] {
    let mut blen = build.len();
    while blen > 1 && build[blen - 1] == b'/' {
        blen -= 1;
    }
    if path.len() > blen + 1 && path[..blen] == build[..blen] && path[blen] == b'/' {
        return &path[blen + 1..];
    }
    cap_common::text::path::basename(path)
}

fn copy_file(system: &mut System, src: &[u8], dst: &[u8]) -> bool {
    let parent = dirname(dst);
    if !parent.is_empty() && parent != b"." {
        let _ = system.make_directory(parent);
    }
    let from = match system.open(src, Access::Read) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let to = match system.open(dst, Access::Write) {
        Ok(f) => f,
        Err(_) => {
            system.close(from);
            return false;
        }
    };
    let mut buf = [0u8; 8192];
    let mut ok = true;
    loop {
        match system.read(from, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if system.write(to, &buf[..n]).is_err() {
                    ok = false;
                    break;
                }
            }
            Err(_) => {
                ok = false;
                break;
            }
        }
    }
    system.close(from);
    system.close(to);
    if !ok {
        let _ = system.remove(dst);
    }
    ok
}

fn mirror_stage_lisp(system: &mut System, plan: &Plan, stage: Stage, settings: &Settings) {
    let want = settings.emit_lisp_stage;
    let should_copy = match stage {
        Stage::Convert => want == EmitLispStage::Source || want == EmitLispStage::All,
        Stage::SourceOptimize => want == EmitLispStage::Opt || want == EmitLispStage::All,
        Stage::Lower => want == EmitLispStage::Lowered || want == EmitLispStage::All,
        Stage::Optimize => want == EmitLispStage::AsmOpt || want == EmitLispStage::All,
        _ => false,
    };
    if !should_copy {
        return;
    }
    let mut i = 0;
    while i < plan.count() {
        let op = plan.get(i);
        i += 1;
        if op.stage != stage {
            continue;
        }
        let mut k = 0;
        while k < op.outputs.count() {
            let p = op.outputs.get(k);
            k += 1;
            if !p.ends_with(b".lisp") {
                continue;
            }
            let rel = strip_build_prefix(p, settings.build);
            let mut dst = [0u8; PATH];
            if let Some(dn) = join(settings.emit_lisp_dir, rel, &mut dst) {
                let _ = copy_file(system, p, &dst[..dn]);
            }
        }
    }
}

fn file_sha1_hex(system: &mut System, path: &[u8], hex: &mut [u8; 40]) -> bool {
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut h = cap_common::text::sha1::Sha1::new();
    let mut buf = [0u8; 8192];
    loop {
        match system.read(file, &mut buf) {
            Ok(0) => break,
            Ok(n) => h.update(&buf[..n]),
            Err(_) => {
                system.close(file);
                return false;
            }
        }
    }
    system.close(file);
    let digest = h.finish();
    let digits = b"0123456789abcdef";
    let mut i = 0;
    while i < 20 {
        hex[i * 2] = digits[(digest[i] >> 4) as usize];
        hex[i * 2 + 1] = digits[(digest[i] & 0x0f) as usize];
        i += 1;
    }
    true
}

fn write_lisp_str(system: &mut System, f: File, s: &[u8]) {
    let _ = system.write(f, b"\"");
    let mut i = 0;
    while i < s.len() {
        let b = s[i];
        if b == b'"' {
            let _ = system.write(f, b"\\\"");
        } else if b == b'\\' {
            let _ = system.write(f, b"\\\\");
        } else if b == b'\n' {
            let _ = system.write(f, b"\\n");
        } else if b == b'\r' {
            let _ = system.write(f, b"\\r");
        } else if b == b'\t' {
            let _ = system.write(f, b"\\t");
        } else {
            let _ = system.write(f, &s[i..i + 1]);
        }
        i += 1;
    }
    let _ = system.write(f, b"\"");
}

fn write_build_manifest(system: &mut System, plan: &Plan, settings: &Settings) {
    let mut mpath = [0u8; PATH];
    let mn = if settings.emit_lisp {
        match join(settings.build, b"build.lisp", &mut mpath) {
            Some(n) => n,
            None => return,
        }
    } else if !plan.image().is_empty() {
        match concat(&[plan.image(), b".build.lisp"], &mut mpath) {
            Some(n) => n,
            None => return,
        }
    } else {
        match join(settings.build, b"build.lisp", &mut mpath) {
            Some(n) => n,
            None => return,
        }
    };
    let manifest_path = &mpath[..mn];
    let parent = dirname(manifest_path);
    if !parent.is_empty() && parent != b"." {
        let _ = system.make_directory(parent);
    }
    let f = match system.open(manifest_path, Access::Write) {
        Ok(file) => file,
        Err(_) => return,
    };
    let _ = system.write(f, b"(build-manifest\n  {:version 1\n");
    if !plan.image().is_empty() {
        let _ = system.write(f, b"   :output ");
        write_lisp_str(system, f, plan.image());
        let _ = system.write(f, b"\n");
    }
    if !plan.target().is_empty() {
        let _ = system.write(f, b"   :target ");
        write_lisp_str(system, f, plan.target());
        let _ = system.write(f, b"\n");
    }
    let _ = system.write(f, b"   :build-dir ");
    write_lisp_str(system, f, settings.build);
    let _ = system.write(f, b"\n");
    if !settings.emit_lisp_dir.is_empty() {
        let _ = system.write(f, b"   :lisp-dir ");
        write_lisp_str(system, f, settings.emit_lisp_dir);
        let _ = system.write(f, b"\n");
    }
    let mut sha = [0u8; 40];
    if !settings.emit_lisp && !plan.image().is_empty() && file_sha1_hex(system, plan.image(), &mut sha) {
        let _ = system.write(f, b"   :sha1 ");
        write_lisp_str(system, f, &sha);
        let _ = system.write(f, b"\n");
    }
    let _ = system.write(f, b"   :units\n   [");
    let mut wrote = 0usize;
    let mut i = 0;
    while i < plan.count() {
        let op = plan.get(i);
        i += 1;
        if op.stage != Stage::Lower {
            continue;
        }
        let mut k = 0;
        while k < op.outputs.count() {
            let p = op.outputs.get(k);
            k += 1;
            let stem: &[u8] = if p.ends_with(b".s.lisp") {
                &p[..p.len() - 7]
            } else {
                continue;
            };
            let mut src_buf = [0u8; PATH];
            let mut opt_buf = [0u8; PATH];
            let mut ao_buf = [0u8; PATH];
            let mut facts_buf = [0u8; PATH];
            let mut obj_buf = [0u8; PATH];
            let src_n = concat(&[stem, b".lisp"], &mut src_buf).unwrap_or(0);
            let opt_n = concat(&[stem, b".opt.lisp"], &mut opt_buf).unwrap_or(0);
            let ao_n = concat(&[stem, b".s.opt.lisp"], &mut ao_buf).unwrap_or(0);
            let facts_n = concat(&[stem, b".facts"], &mut facts_buf).unwrap_or(0);
            let obj_n = concat(&[stem, b".o"], &mut obj_buf).unwrap_or(0);
            let has_src = src_n > 0 && system.size(&src_buf[..src_n]).is_ok();
            let has_opt = opt_n > 0 && system.size(&opt_buf[..opt_n]).is_ok();
            let has_low = system.size(p).is_ok();
            let has_ao = ao_n > 0 && system.size(&ao_buf[..ao_n]).is_ok();
            let has_facts = facts_n > 0 && system.size(&facts_buf[..facts_n]).is_ok();
            let has_obj = obj_n > 0 && system.size(&obj_buf[..obj_n]).is_ok();
            if !has_src && !has_opt && !has_low && !has_ao && !has_obj {
                continue;
            }
            if wrote > 0 {
                let _ = system.write(f, b"\n    ");
            }
            wrote += 1;
            let _ = system.write(f, b"{");
            let mut first = true;
            if has_obj {
                let _ = system.write(f, b":object ");
                write_lisp_str(system, f, &obj_buf[..obj_n]);
                first = false;
                if file_sha1_hex(system, &obj_buf[..obj_n], &mut sha) {
                    let _ = system.write(f, b"\n     :sha1 ");
                    write_lisp_str(system, f, &sha);
                }
            }
            if has_src {
                let _ = system.write(f, if first { b":source-lisp " } else { b"\n     :source-lisp " });
                write_lisp_str(system, f, &src_buf[..src_n]);
                first = false;
            }
            if has_opt {
                let _ = system.write(f, if first { b":opt-lisp " } else { b"\n     :opt-lisp " });
                write_lisp_str(system, f, &opt_buf[..opt_n]);
                first = false;
            }
            if has_low {
                let _ = system.write(f, if first { b":lowered-lisp " } else { b"\n     :lowered-lisp " });
                write_lisp_str(system, f, p);
                first = false;
            }
            if has_ao {
                let _ = system.write(f, if first { b":asm-opt-lisp " } else { b"\n     :asm-opt-lisp " });
                write_lisp_str(system, f, &ao_buf[..ao_n]);
                first = false;
            }
            if has_facts {
                let _ = system.write(f, if first { b":facts " } else { b"\n     :facts " });
                write_lisp_str(system, f, &facts_buf[..facts_n]);
            }
            let _ = system.write(f, b"}");
        }
    }
    let _ = system.write(f, b"]})\n");
    system.close(f);
}

fn unsafe_regions(system: &mut System, plan: &Plan) -> u64 {
    const ROW: &[u8] = b"(facts unsafe_region ";
    let mut count = 0;
    let mut i = 0;
    while i < plan.count() {
        let op = plan.get(i);
        let mut k = 0;
        while k < op.outputs.count() {
            let path = op.outputs.get(k);
            k += 1;
            if !path.ends_with(b".facts") {
                continue;
            }
            let file = match system.open(path, Access::Read) {
                Ok(f) => f,
                Err(_) => continue,
            };
            let mut buffer = [0u8; 8192 + 32];
            let mut kept = 0;
            loop {
                let n = match system.read(file, &mut buffer[kept..kept + 8192]) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let end = kept + n;
                let mut at = 0;
                while at + ROW.len() <= end {
                    if &buffer[at..at + ROW.len()] == ROW {
                        count += 1;
                        at += ROW.len();
                    } else {
                        at += 1;
                    }
                }
                let keep = if end >= ROW.len() - 1 {
                    ROW.len() - 1
                } else {
                    end
                };
                buffer.copy_within(end - keep..end, 0);
                kept = keep;
            }
            system.close(file);
        }
        i += 1;
    }
    count
}

fn verb(stage: Stage) -> &'static [u8] {
    match stage {
        Stage::Generate | Stage::OffsetsExtract => b"Generating",
        Stage::OffsetsConvert | Stage::Convert => b"Converting",
        Stage::OffsetsLower | Stage::Lower => b"Lowering",
        Stage::SourceOptimize | Stage::Optimize => b"Optimising",
        Stage::OffsetsAssemble | Stage::Assemble | Stage::PostAssemble => b"Compiling",
        Stage::Compartment => b"Linking",
        Stage::Firmware => b"Linking",
    }
}

fn line(system: &mut System, color: Color, verb: &[u8], id: &[u8], reason: &[u8]) {
    let colored = color.enabled(system, File::ERROR);
    let style = if verb == b"Fresh" {
        CYAN
    } else if verb == b"Unsafe" {
        YELLOW
    } else {
        GREEN
    };
    let mut out = [0u8; 512];
    let mut n = 0;
    if colored {
        n += copy(&mut out[n..], style);
    }
    let mut pad = 0;
    while pad + verb.len() < 12 {
        out[n] = b' ';
        n += 1;
        pad += 1;
    }
    n += copy(&mut out[n..], verb);
    if colored {
        n += copy(&mut out[n..], RESET);
    }
    n += copy(&mut out[n..], b" ");
    n += copy(&mut out[n..], id);
    n += copy(&mut out[n..], reason);
    if n < out.len() {
        out[n] = b'\n';
        n += 1;
    }
    let _ = system.write(File::ERROR, &out[..n]);
}

fn show(system: &mut System, words: &[&[u8]]) {
    let mut i = 0;
    let _ = system.write(File::ERROR, b"             ");
    while i < words.len() {
        let _ = system.write(File::ERROR, words[i]);
        let _ = system.write(File::ERROR, if i + 1 == words.len() { b"\n" } else { b" " });
        i += 1;
    }
}

fn fill(op: &Operation, tools: &[u8], command: &mut Command) -> Result<(), Stop> {
    let mut program = [0u8; PATH];
    let pn = join(
        if tools.is_empty() { b"." } else { tools },
        op.program(),
        &mut program,
    )
    .unwrap_or(0);
    command.add(&program[..pn])?;
    let mut i = 0;
    while i < op.arguments.count() {
        command.add(op.arguments.get(i))?;
        i += 1;
    }
    Ok(())
}

fn outputs_exist(system: &mut System, op: &Operation) -> bool {
    let mut k = 0;
    while k < op.outputs.count() {
        if system.size(op.outputs.get(k)).is_err() {
            return false;
        }
        k += 1;
    }
    true
}

fn make_parents(system: &mut System, op: &Operation) -> bool {
    let mut k = 0;
    while k < op.outputs.count() {
        let folder = dirname(op.outputs.get(k));
        if !folder.is_empty() && system.make_directory(folder).is_err() {
            return false;
        }
        k += 1;
    }
    true
}

fn report_failure(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    op: &Operation,
    status: i32,
) {
    let mut d = [0u8; 20];
    let n = decimal(status.unsigned_abs() as u64, &mut d);
    let sign: &[u8] = if status < 0 { b"-" } else { b"" };
    let mut detail = [0u8; 256];
    let dn = concat(
        &[op.id(), b" exited with status ", sign, &d[..n]],
        &mut detail,
    )
    .unwrap_or(0);
    problems.at(system, store, op.origin, b"B011", &detail[..dn]);
}

fn op_cache_ext(k: usize) -> &'static [u8] {
    match k {
        0 => b".m0",
        1 => b".m1",
        2 => b".m2",
        _ => b".m3",
    }
}

fn normalize_cache_word<'a>(word: &'a [u8], build: &[u8]) -> &'a [u8] {
    let mut blen = build.len();
    while blen > 1 && build[blen - 1] == b'/' {
        blen -= 1;
    }
    if blen > 0 && word.len() > blen + 1 && word[..blen] == build[..blen] && word[blen] == b'/' {
        return &word[blen + 1..];
    }
    word
}

fn build_op_cache_key(
    system: &mut System,
    cache: &Cache,
    op: &Operation,
    args: &[&[u8]],
    build_dir: &[u8],
) -> Option<Key> {
    if op.outputs.count() == 0 || op.outputs.count() > 4 {
        return None;
    }
    let mut key = cache.key(b"make-op");
    key.add_bytes(b"prog", op.program());
    key.add_u64(args.len() as u64);
    let mut a = 0;
    while a < args.len() {
        key.add_bytes(b"arg", normalize_cache_word(args[a], build_dir));
        a += 1;
    }
    key.add_u64(op.inputs.count() as u64);
    let mut i = 0;
    while i < op.inputs.count() {
        let p = op.inputs.get(i);
        key.add_bytes(b"in-path", normalize_cache_word(p, build_dir));
        if !key.add_file(system, b"in", p) {
            return None;
        }
        i += 1;
    }
    key.add_u64(op.outputs.count() as u64);
    let mut o = 0;
    while o < op.outputs.count() {
        key.add_bytes(b"out-path", normalize_cache_word(op.outputs.get(o), build_dir));
        o += 1;
    }
    Some(key)
}

fn try_fetch_op_outputs(
    system: &mut System,
    cache: &Cache,
    key: &Key,
    op: &Operation,
) -> bool {
    let mut k = 0;
    while k < op.outputs.count() {
        if !cache.has(system, key, op_cache_ext(k)) {
            return false;
        }
        k += 1;
    }
    if !make_parents(system, op) {
        return false;
    }
    let mut j = 0;
    while j < op.outputs.count() {
        if !cache.fetch(system, key, op_cache_ext(j), op.outputs.get(j)) {
            return false;
        }
        j += 1;
    }
    true
}

fn store_op_outputs(system: &mut System, cache: &Cache, key: &Key, op: &Operation) {
    let mut k = 0;
    while k < op.outputs.count() {
        let _ = cache.store(system, key, op_cache_ext(k), op.outputs.get(k));
        k += 1;
    }
}

fn free_slot(running: &[Option<RunningJob>; JOBS], jobs: usize) -> Option<usize> {
    let limit = if jobs < JOBS { jobs } else { JOBS };
    let mut k = 0;
    while k < limit {
        if running[k].is_none() {
            return Some(k);
        }
        k += 1;
    }
    None
}

fn any(running: &[Option<RunningJob>; JOBS]) -> bool {
    let mut k = 0;
    while k < JOBS {
        if running[k].is_some() {
            return true;
        }
        k += 1;
    }
    false
}

fn finish_one(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    plan: &Plan,
    record: &mut Record,
    cache: &Cache,
    running: &mut [Option<RunningJob>; JOBS],
) -> bool {
    let mut files = [File::OUTPUT; JOBS];
    let mut slots = [0usize; JOBS];
    let mut n = 0;
    let mut k = 0;
    while k < JOBS {
        if let Some(job) = running[k] {
            files[n] = job.file;
            slots[n] = k;
            n += 1;
        }
        k += 1;
    }
    if n == 0 {
        return true;
    }
    let mut ready = [false; JOBS];
    if system.poll(&files[..n], &mut ready[..n], u64::MAX).is_err() {
        ready[0] = true;
    }
    let mut r = 0;
    while r < n && !ready[r] {
        r += 1;
    }
    if r == n {
        return true;
    }
    let job = match running[slots[r]] {
        Some(t) => t,
        None => return true,
    };
    let mut buffer = [0u8; 4096];
    match system.read(job.file, &mut buffer) {
        Ok(0) | Err(_) => {}
        Ok(m) => {
            let _ = system.write(File::OUTPUT, &buffer[..m]);
            return true;
        }
    }
    running[slots[r]] = None;
    let status = system.finish_child(job.file).unwrap_or(-1);
    let op = plan.get(job.index);
    if status != 0 {
        report_failure(system, store, problems, &op, status);
        return false;
    }
    record.set(op.id(), job.digest);
    if let Some(ref ck) = job.cache_key {
        store_op_outputs(system, cache, ck, &op);
    }
    true
}

const SEEN: usize = 64;
struct Seen {
    names: [u32; SEEN],
    count: usize,
}

fn shared_rows(
    system: &mut System,
    store: &Store,
    list: u32,
    threads: u64,
    seen: &mut Seen,
    out: &mut Out,
) {
    if list == NONE {
        return;
    }
    let mut s = store.first(list);
    while s != NONE {
        let mut k = 0;
        let mut again = false;
        while k < seen.count {
            let t = seen.names[k];
            k += 1;
            if store.same(t, s) {
                again = true;
            }
        }
        if again {
            s = store.next(s);
            continue;
        }
        if seen.count < SEEN {
            seen.names[seen.count] = s;
            seen.count += 1;
        }
        let size = store.lookup(s, b":size");
        let each = store.lookup(s, b":size-per-thread");
        let bytes = if size != NONE {
            store.get(size).value
        } else if each != NONE {
            store.get(each).value * threads
        } else {
            0
        };
        let mut number = [0u8; 20];
        let n = decimal(bytes, &mut number);
        out.put(system, b"(shared ");
        out.value(system, store, store.lookup(s, b":name"));
        out.put(system, b" {:size ");
        out.put(system, &number[..n]);
        out.put(system, b"})\n");
        s = store.next(s);
    }
}

pub fn write_resolved(
    system: &mut System,
    store: &Store,
    resolved: &Resolved,
    path: &[u8],
) -> bool {
    let file = match system.open(path, Access::Write) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut out = Out::new(file);
    print_resolved(system, store, resolved, &mut out);
    out.flush(system);
    let failed = out.failed;
    system.close(file);
    !failed
}

pub fn print_resolved(system: &mut System, store: &Store, resolved: &Resolved, out: &mut Out) {
    out.put(
        system,
        b";; The resolved project (cap-make configuration).\n",
    );
    out.put(system, b"(chosen {:board ");
    if resolved.board != NONE {
        out.value(system, store, store.child(resolved.board, 1));
    } else {
        out.put(system, b"none");
    }
    out.put(system, b", :firmware ");
    out.value(system, store, store.child(resolved.firmware, 1));
    out.put(
        system,
        if resolved.release {
            b", :mode :release})\n"
        } else {
            b", :mode :debug})\n"
        },
    );
    let mut f = store.first(resolved.forms);
    while f != NONE {
        out.form(system, store, f);
        f = store.next(f);
    }
    if let Ok(m) = crate::plan::members(store, resolved) {
        let mut i = 0;
        while i < m.count {
            let form = m.forms[i];
            i += 1;
            let sources = store.lookup(Resolved::body(store, form), b":sources");
            if sources == NONE || store.first(sources) == NONE {
                continue;
            }
            out.put(system, b"(member ");
            out.value(system, store, store.child(form, 1));
            out.put(
                system,
                if store.head(form) == b"library" {
                    b" {:kind :library})\n"
                } else {
                    b" {:kind :compartment})\n"
                },
            );
        }
        let firmware = Resolved::body(store, resolved.firmware);
        let list = store.lookup(firmware, b":threads");
        let threads = if list == NONE {
            0
        } else {
            store.count(list) as u64
        };
        let mut seen = Seen {
            names: [NONE; SEEN],
            count: 0,
        };
        shared_rows(
            system,
            store,
            store.lookup(firmware, b":shared-objects"),
            threads,
            &mut seen,
            out,
        );
        let mut i = 0;
        while i < m.count {
            shared_rows(
                system,
                store,
                store.lookup(Resolved::body(store, m.forms[i]), b":shared-objects"),
                threads,
                &mut seen,
                out,
            );
            i += 1;
        }
    }
}
