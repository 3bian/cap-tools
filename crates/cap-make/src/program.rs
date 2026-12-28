// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::build::{self, EmitLispStage, JOBS, Settings};
use crate::commands;
use crate::plan::{Places, Plan};
use crate::print::Out;
use crate::problem::Problems;
use crate::record::Record;
use crate::resolve::{Choice, OVERLAYS, resolve, workspace};
use crate::value::{PATH, Stop, Store};
use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::codes::Codes;
use cap_common::report::color::{Color, GREEN, RESET};
use cap_common::report::reporter::Reporter;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::parse_decimal;
use cap_common::text::path::{dirname, join};
use cap_common::text::words::{copy, one_of};

const STACK: usize = 64 << 20;

const COMMANDS: [&[u8]; 9] = [
    b"check",
    b"configuration",
    b"plan",
    b"explain",
    b"build",
    b"run",
    b"audit",
    b"size",
    b"clean",
];

static FLAGS: [Flag; 22] = [
    Flag::new(
        b"COMMAND",
        Takes::Position,
        b"",
        b"check, configuration, plan, explain ID, build, run, audit, size or clean; then the project file",
    ),
    Flag::new(
        b"--board",
        Takes::Value,
        b"NAME|FILE",
        b"the board, by name or .lisp file",
    ),
    Flag::new(
        b"--sdk",
        Takes::Value,
        b"DIR",
        b"override the SDK checkout path",
    ),
    Flag::new(
        b"--firmware",
        Takes::Value,
        b"NAME",
        b"the firmware, when the project has several",
    ),
    Flag::new(
        b"--mode",
        Takes::Value,
        b"debug|release",
        b"the build mode (default: the project's, else release)",
    ),
    Flag::new(
        b"--overlay",
        Takes::Value,
        b"FILE",
        b"apply FILE's forms over the project (repeatable, up to 16)",
    ),
    Flag::new(
        b"--build-dir",
        Takes::Value,
        b"DIR",
        b"where intermediate files go (default: build/FIRMWARE)",
    ),
    Flag::new(
        b"--output-dir",
        Takes::Value,
        b"DIR",
        b"where the firmware image goes (default: build dir)",
    ),
    Flag::new(
        b"--jobs",
        Takes::Value,
        b"N",
        b"run up to N tools at once (default 1, at most 16)",
    ),
    Flag::new(
        b"--compartment",
        Takes::Value,
        b"NAME",
        b"size: one compartment instead of the image",
    ),
    Flag::new(
        b"--output",
        Takes::Value,
        b"FILE",
        b"write configuration, plan, explain or size to FILE",
    ),
    Flag::new(
        b"--dry-run",
        Takes::Nothing,
        b"",
        b"show what build would run and change nothing",
    ),
    Flag::new(
        b"--verbose",
        Takes::Nothing,
        b"",
        b"show each command and why it runs",
    ),
    Flag::new(b"--quiet", Takes::Nothing, b"", b"print nothing on success"),
    Flag::new(
        b"--help-forms",
        Takes::Nothing,
        b"",
        b"print the project forms table",
    ),
    Flag::new(
        b"--emit-lisp",
        Takes::Nothing,
        b"",
        b"stop after emitting CAP LISP without assembling or linking",
    ),
    Flag::new(
        b"--emit-lisp-stage",
        Takes::Value,
        b"source|opt|lowered|asm-opt|all",
        b"LISP stage for --emit-lisp/--emit-lisp-dir (default: all)",
    ),
    Flag::new(
        b"--emit-lisp-dir",
        Takes::Value,
        b"DIR",
        b"mirror emitted .lisp/.s.lisp files into DIR matching build layout",
    ),
    Flag::new(
        b"--cache-dir",
        Takes::Value,
        b"DIR",
        b"opt-in content-addressed build cache directory (stateless when omitted)",
    ),
    Flag::new(
        b"--no-cache",
        Takes::Nothing,
        b"",
        b"bypass --cache-dir and incremental record, forcing a full rebuild",
    ),
    Flag::new(
        b"--strict",
        Takes::Nothing,
        b"",
        b"audit: pass --strict to Stage 5 cap-policy --manifest",
    ),
    Flag::new(
        b"--defer-cross-tu-warnings",
        Takes::Nothing,
        b"",
        b"defer Stage 1 external-callee warnings to Stage 5 (auto in audit)",
    ),
];

struct Options {
    command: [u8; 16],
    command_length: usize,
    project: [u8; PATH],
    project_length: usize,
    id: [u8; PATH],
    id_length: usize,
    board: [u8; PATH],
    board_length: usize,
    sdk: [u8; PATH],
    sdk_length: usize,
    firmware: [u8; PATH],
    firmware_length: usize,
    mode: [u8; 16],
    mode_length: usize,
    overlays: [[u8; PATH]; OVERLAYS],
    overlay_lengths: [usize; OVERLAYS],
    overlay_count: usize,
    build: [u8; PATH],
    build_length: usize,
    output_dir: [u8; PATH],
    output_dir_length: usize,
    compartment: [u8; PATH],
    compartment_length: usize,
    output: [u8; PATH],
    output_length: usize,
    jobs: usize,
    dry_run: bool,
    verbose: bool,
    quiet: bool,
    help_forms: bool,
    emit_lisp: bool,
    emit_lisp_stage: EmitLispStage,
    emit_lisp_dir: [u8; PATH],
    emit_lisp_dir_length: usize,
    cache_dir: [u8; PATH],
    cache_dir_length: usize,
    no_cache: bool,
    strict: bool,
    defer_cross_tu_warnings: bool,
    color: Color,
}

impl Options {
    const fn new() -> Options {
        Options {
            command: [0; 16],
            command_length: 0,
            project: [0; PATH],
            project_length: 0,
            id: [0; PATH],
            id_length: 0,
            board: [0; PATH],
            board_length: 0,
            sdk: [0; PATH],
            sdk_length: 0,
            firmware: [0; PATH],
            firmware_length: 0,
            mode: [0; 16],
            mode_length: 0,
            overlays: [[0; PATH]; OVERLAYS],
            overlay_lengths: [0; OVERLAYS],
            overlay_count: 0,
            build: [0; PATH],
            build_length: 0,
            output_dir: [0; PATH],
            output_dir_length: 0,
            compartment: [0; PATH],
            compartment_length: 0,
            output: [0; PATH],
            output_length: 0,
            jobs: 1,
            dry_run: false,
            verbose: false,
            quiet: false,
            help_forms: false,
            emit_lisp: false,
            emit_lisp_stage: EmitLispStage::All,
            emit_lisp_dir: [0; PATH],
            emit_lisp_dir_length: 0,
            cache_dir: [0; PATH],
            cache_dir_length: 0,
            no_cache: false,
            strict: false,
            defer_cross_tu_warnings: false,
            color: Color::Automatic,
        }
    }

    fn command(&self) -> &[u8] {
        &self.command[..self.command_length]
    }

    fn take(&mut self, arguments: &Arguments) -> Result<(), &'static [u8]> {
        let v = arguments.value();
        let fits = !v.is_empty() && v.len() <= PATH;
        if arguments.is(b"--dry-run") {
            self.dry_run = true;
        } else if arguments.is(b"--verbose") {
            self.verbose = true;
        } else if arguments.is(b"--quiet") {
            self.quiet = true;
        } else if arguments.is(b"--help-forms") {
            self.help_forms = true;
        } else if arguments.is(b"--emit-lisp") {
            self.emit_lisp = true;
        } else if arguments.is(b"--emit-lisp-stage") {
            match EmitLispStage::parse(v) {
                Some(stage) => self.emit_lisp_stage = stage,
                None => return Err(b"C002"),
            }
        } else if arguments.is(b"--emit-lisp-dir") {
            if !fits {
                return Err(b"C002");
            }
            self.emit_lisp_dir_length = copy(&mut self.emit_lisp_dir, v);
        } else if arguments.is(b"--cache-dir") {
            if !fits {
                return Err(b"C002");
            }
            self.cache_dir_length = copy(&mut self.cache_dir, v);
        } else if arguments.is(b"--no-cache") {
            self.no_cache = true;
        } else if arguments.is(b"--strict") {
            self.strict = true;
        } else if arguments.is(b"--defer-cross-tu-warnings") {
            self.defer_cross_tu_warnings = true;
        } else if arguments.is(b"--jobs") {
            match parse_decimal(v, JOBS as u64) {
                Some(n) if n >= 1 && n as usize <= JOBS => self.jobs = n as usize,
                _ => return Err(b"C002"),
            }
        } else if arguments.is(b"--mode") {
            if v != b"debug" && v != b"release" {
                return Err(b"C002");
            }
            self.mode[0] = b':';
            self.mode_length = 1 + copy(&mut self.mode[1..], v);
        } else if arguments.is(b"--overlay") {
            if !fits || self.overlay_count == OVERLAYS {
                return Err(b"C002");
            }
            self.overlay_lengths[self.overlay_count] =
                copy(&mut self.overlays[self.overlay_count], v);
            self.overlay_count += 1;
        } else if !fits {
            return Err(b"C002");
        } else if arguments.is(b"--board") {
            self.board_length = copy(&mut self.board, v);
        } else if arguments.is(b"--sdk") {
            self.sdk_length = copy(&mut self.sdk, v);
        } else if arguments.is(b"--firmware") {
            self.firmware_length = copy(&mut self.firmware, v);
        } else if arguments.is(b"--build-dir") {
            self.build_length = copy(&mut self.build, v);
        } else if arguments.is(b"--output-dir") {
            self.output_dir_length = copy(&mut self.output_dir, v);
        } else if arguments.is(b"--compartment") {
            self.compartment_length = copy(&mut self.compartment, v);
        } else if arguments.is(b"--output") {
            self.output_length = copy(&mut self.output, v);
        } else if self.command_length == 0 {
            if !one_of(v, &COMMANDS) {
                return Err(b"C002");
            }
            self.command_length = copy(&mut self.command, v);
        } else if self.command() == b"explain" && self.id_length == 0 {
            self.id_length = copy(&mut self.id, v);
        } else if self.project_length == 0 {
            self.project_length = copy(&mut self.project, v);
        } else {
            return Err(b"C002");
        }
        Ok(())
    }
}

pub fn run(system: &mut System) -> i32 {
    system.run_with_stack(STACK, main)
}

fn main(system: &mut System) -> i32 {
    if let Some(status) = crate::driver::try_run(system) {
        return status;
    }
    let mut arguments = Arguments::new(
        b"cap-make",
        b"Build CHERIoT firmware from Cap LISP project files (add-cap-make).\nThe project file is always named on the command line.",
        &FLAGS,
    );
    let mut common = Common::new();
    let mut options = Options::new();
    let mut usage: Option<&'static [u8]> = None;
    let mut detail = [0u8; 256];
    let mut detail_length = 0;
    loop {
        match arguments.next(system) {
            Ok(false) => break,
            Ok(true) => {}
            Err(code) => {
                usage = Some(code);
                detail_length = copy(&mut detail, arguments.value());
                break;
            }
        }
        match common.parse(&arguments) {
            Ok(true) => continue,
            Ok(false) => {}
            Err(code) => {
                usage = Some(code);
                break;
            }
        }
        if let Err(code) = options.take(&arguments) {
            usage = Some(code);
            detail_length = copy(&mut detail, arguments.value());
            break;
        }
    }
    options.verbose |= common.verbose;
    options.quiet |= common.quiet;
    options.color = common.color;
    let temp_owned = copy_of(common.temp_dir(b"."));
    let temp = &temp_owned.0[..temp_owned.1];
    let codes = match Codes::new(system, temp) {
        Ok(c) => c,
        Err(_) => return 2,
    };
    let reporter = Reporter::new(system, File::ERROR, common.format, common.color);
    let mut problems = Problems { reporter, codes };
    if usage.is_none() && options.verbose && options.quiet {
        usage = Some(b"C002");
        detail_length = copy(&mut detail, b"--verbose and --quiet together");
    }
    if let Some(code) = usage {
        problems.bare(system, code, &detail[..detail_length]);
        return 2;
    }
    if common.help {
        arguments.help(system, File::OUTPUT);
        return 0;
    }
    if common.version {
        arguments.version(system, File::OUTPUT);
        return 0;
    }
    if common.help_lisp {
        arguments.help_lisp(system, File::OUTPUT);
        return 0;
    }
    if options.help_forms {
        let _ = system.write(File::OUTPUT, crate::schema::TABLE);
        return 0;
    }
    if options.command_length == 0
        || options.project_length == 0
        || (options.command() == b"explain" && options.id_length == 0)
    {
        problems.bare(
            system,
            b"C002",
            b"give a command and the project file, such as `cap-make build hello.lisp`",
        );
        return 2;
    }
    let mut store = Store::new();
    match work(system, &mut store, &mut problems, &options, temp) {
        Ok(status) => {
            problems.reporter.summary(system);
            status
        }
        Err(Stop::Full) => {
            problems.bare(
                system,
                b"B013",
                b"the project is larger than cap-make's tables",
            );
            2
        }
        Err(Stop::Usage) => {
            problems.reporter.summary(system);
            2
        }
        Err(Stop::Content) => {
            problems.reporter.summary(system);
            1
        }
    }
}

fn copy_of(from: &[u8]) -> ([u8; PATH], usize) {
    let mut b = [0u8; PATH];
    let n = copy(&mut b, from);
    (b, n)
}

fn work(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    options: &Options,
    temp: &[u8],
) -> Result<i32, Stop> {
    let mut projects = [[0u8; PATH]; 64];
    let mut lengths = [0usize; 64];
    let project_path = &options.project[..options.project_length];
    let count = workspace(
        system,
        store,
        problems,
        temp,
        project_path,
        &mut projects,
        &mut lengths,
    )?;
    store.reset();
    if let Some(n) = count {
        let mut status = 0i32;
        let mut i = 0usize;
        while i < n {
            let p = &projects[i][..lengths[i]];
            if !options.quiet {
                let colored = options.color.enabled(system, File::ERROR);
                if colored {
                    let _ = system.write(File::ERROR, GREEN);
                }
                let _ = system.write(File::ERROR, b"   Workspace");
                if colored {
                    let _ = system.write(File::ERROR, RESET);
                }
                let _ = system.write(File::ERROR, b" ");
                let _ = system.write(File::ERROR, p);
                let _ = system.write(File::ERROR, b"\n");
            }
            store.reset();
            let s = work_one(system, store, problems, options, temp, p, true)?;
            if s != 0 {
                status = s;
                break;
            }
            i += 1;
        }
        return Ok(status);
    }
    work_one(system, store, problems, options, temp, project_path, false)
}

fn work_one(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    options: &Options,
    temp: &[u8],
    project_path: &[u8],
    in_workspace: bool,
) -> Result<i32, Stop> {
    let mut overlays: [&[u8]; OVERLAYS] = [b""; OVERLAYS];
    let mut i = 0;
    while i < options.overlay_count {
        overlays[i] = &options.overlays[i][..options.overlay_lengths[i]];
        i += 1;
    }
    let choice = Choice {
        project: project_path,
        overlays: &overlays[..options.overlay_count],
        board: &options.board[..options.board_length],
        sdk: &options.sdk[..options.sdk_length],
        firmware: &options.firmware[..options.firmware_length],
        mode: &options.mode[..options.mode_length],
        temp,
    };
    let resolved = resolve(system, store, problems, &choice)?;
    if !crate::sbom::verify_dependencies_and_caps(system, store, problems, &resolved) {
        return Err(Stop::Content);
    }
    let command = options.command();
    if command == b"check" {
        return Ok(0);
    }

    let output = Output::open(
        system,
        problems,
        store,
        &options.output[..options.output_length],
    )?;
    let mut out = Out::new(output.file);
    if command == b"configuration" {
        build::print_resolved(system, store, &resolved, &mut out);
        return output.finish(system, &mut out);
    }

    let mut build_dir = [0u8; PATH];
    let bn = if options.build_length > 0 {
        if in_workspace {
            let pname = crate::resolve::Resolved::name(store, resolved.project);
            join(
                &options.build[..options.build_length],
                pname,
                &mut build_dir,
            )
            .unwrap_or(0)
        } else {
            copy(&mut build_dir, &options.build[..options.build_length])
        }
    } else if in_workspace {
        let dir = dirname(project_path);
        let name = crate::resolve::Resolved::name(store, resolved.firmware);
        let mut sub = [0u8; PATH];
        let sn = join(b"build", name, &mut sub).unwrap_or(0);
        if dir.is_empty() {
            copy(&mut build_dir, &sub[..sn])
        } else {
            join(dir, &sub[..sn], &mut build_dir).unwrap_or(0)
        }
    } else {
        let name = crate::resolve::Resolved::name(store, resolved.firmware);
        join(b"build", name, &mut build_dir).unwrap_or(0)
    };
    let build_dir = &build_dir[..bn];
    let places = Places {
        build: build_dir,
        output: &options.output_dir[..options.output_dir_length],
        defer_cross_tu_warnings: options.defer_cross_tu_warnings || command == b"audit",
    };
    let mut plan = match Plan::new() {
        Some(p) => p,
        None => return Err(Stop::Full),
    };
    let result = work_with_plan(
        system, store, problems, options, temp, &resolved, &output, &mut out, build_dir, &places,
        &mut plan,
    );
    plan.finish();
    result
}

#[allow(clippy::too_many_arguments)]
fn work_with_plan(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    options: &Options,
    temp: &[u8],
    resolved: &crate::resolve::Resolved,
    output: &Output,
    out: &mut Out,
    build_dir: &[u8],
    places: &Places,
    plan: &mut Plan,
) -> Result<i32, Stop> {
    let command = options.command();
    if !plan.build(system, store, problems, resolved, places)? {
        return Err(Stop::Content);
    }
    if command == b"plan" {
        commands::plan(system, store, plan, out);
        return output.finish(system, out);
    }
    if command == b"explain" {
        let status = commands::explain(
            system,
            store,
            problems,
            plan,
            &options.id[..options.id_length],
            out,
        );
        let finished = output.finish(system, out)?;
        return Ok(if status != 0 { status } else { finished });
    }
    if command == b"clean" {
        return Ok(commands::clean(
            system,
            plan,
            build_dir,
            options.quiet,
            options.color,
        ));
    }
    if command == b"size" {
        let mut path = [0u8; PATH];
        let pn = if options.compartment_length > 0 {
            let mut name = [0u8; PATH];
            let nn = cap_common::text::path::concat(
                &[
                    &options.compartment[..options.compartment_length],
                    b".compartment.o",
                ],
                &mut name,
            )
            .unwrap_or(0);
            join(build_dir, &name[..nn], &mut path).unwrap_or(0)
        } else {
            copy(&mut path, plan.image())
        };
        let status = commands::size(system, store, problems, &path[..pn], out);
        let finished = output.finish(system, out)?;
        return Ok(if status != 0 { status } else { finished });
    }

    let mut record = Record::new();
    let mut record_path = [0u8; PATH];
    let rn = join(build_dir, b"record.lisp", &mut record_path).unwrap_or(0);
    record.read(system, store, problems, temp, &record_path[..rn])?;
    let settings = Settings {
        build: build_dir,
        temp,
        jobs: options.jobs,
        verbose: options.verbose,
        quiet: options.quiet,
        dry_run: options.dry_run,
        emit_lisp: options.emit_lisp,
        emit_lisp_stage: options.emit_lisp_stage,
        emit_lisp_dir: &options.emit_lisp_dir[..options.emit_lisp_dir_length],
        cache_dir: &options.cache_dir[..options.cache_dir_length],
        no_cache: options.no_cache,
        color: options.color,
    };
    let status = build::build(
        system,
        store,
        problems,
        resolved,
        plan,
        &settings,
        &mut record,
    )?;
    if !options.dry_run && !record.write(system, &record_path[..rn]) {
        problems.bare(system, b"B001", b"record.lisp cannot be written");
    }
    if status != 0 || command == b"build" || options.dry_run {
        return Ok(status);
    }
    if command == b"audit" {
        return Ok(commands::audit(
            system,
            store,
            problems,
            plan.image(),
            options.strict,
            options.color,
        ));
    }
    Ok(commands::run(
        system,
        store,
        problems,
        resolved,
        plan.image(),
    ))
}

struct Output {
    file: File,
    owned: bool,
}

impl Output {
    fn open(
        system: &mut System,
        problems: &mut Problems,
        store: &Store,
        path: &[u8],
    ) -> Result<Output, Stop> {
        if path.is_empty() {
            return Ok(Output {
                file: File::OUTPUT,
                owned: false,
            });
        }
        match system.open(path, Access::Write) {
            Ok(file) => Ok(Output { file, owned: true }),
            Err(_) => {
                problems.parts(
                    system,
                    store,
                    crate::value::NONE,
                    b"B001",
                    &[path, b" cannot be written"],
                );
                Err(Stop::Usage)
            }
        }
    }

    fn finish(&self, system: &mut System, out: &mut Out) -> Result<i32, Stop> {
        out.flush(system);
        if self.owned {
            system.close(self.file);
        }
        Ok(if out.failed { 1 } else { 0 })
    }
}
