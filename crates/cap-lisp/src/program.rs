// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(
    clippy::result_large_err,
    clippy::large_enum_variant,
    clippy::too_many_arguments
)]

use cap_common::facts::writer::Writer;
use cap_common::lisp::filter::Filter;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::{Common, UNIT_FLAG, parse_unit};
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::codes::Codes;
use cap_common::report::format::Format;
use cap_common::report::reporter::Reporter;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::target::{TARGET_FLAGS, Target};
use cap_common::text::byte_stream::ByteStream;
use cap_common::window::output::Output;
use cap_common::window::page::Page;

use crate::analyze::analyze::Check;
use crate::analyze::inputs::Inputs;
use crate::emit::asm::asm::Emitting;
use crate::emit::emit::Lower;
use crate::facts::Facts;
use crate::report::Report;
use crate::types::key::Key;

static FLAGS: [Flag; 22] = [
    Flag::new(
        b"PASS",
        Takes::Position,
        b"",
        b"check, lower or emit; all three when omitted",
    ),
    Flag::new(
        b"INPUT",
        Takes::Position,
        b"",
        b"the file to read; standard input when omitted",
    ),
    Flag::new(
        b"--data-sections",
        Takes::Nothing,
        b"",
        b"emit each global in its own section, .data.NAME or .bss.NAME",
    ),
    Flag::new(
        b"--defer-cross-tu-warnings",
        Takes::Nothing,
        b"",
        b"defer unproven per-file warnings (W021) to Stage 5 manifest inference",
    ),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"write the facts of every pass run to FILE",
    ),
    Flag::new(
        b"--function-sections",
        Takes::Nothing,
        b"",
        b"emit each function in its own section, .text.NAME",
    ),
    Flag::new(
        b"--interface",
        Takes::Value,
        b"FILE",
        b"a module interface that `import` takes declarations from; repeatable",
    ),
    Flag::new(
        b"--min-function-alignment",
        Takes::Value,
        b"N",
        b"minimum power-of-two byte alignment for functions",
    ),
    Flag::new(
        b"--no-cap-table-relocs",
        Takes::Nothing,
        b"",
        b"emit PC-relative capability loads instead of GOT cap table relocations",
    ),
    Flag::new(
        b"--only",
        Takes::Value,
        b"PREFIX",
        b"check only functions whose name starts with PREFIX (check pass)",
    ),
    Flag::new(
        b"--patchable-function-entry",
        Takes::Value,
        b"N[,M]",
        b"emit N patchable NOPs (M before entry) and __patchable_function_entries",
    ),
    Flag::new(
        b"--sanitize-coverage-trace-pc",
        Takes::Nothing,
        b"",
        b"emit call to __sanitizer_cov_trace_pc on function entry",
    ),
    Flag::new(
        b"--sanitize-kcfi",
        Takes::Nothing,
        b"",
        b"emit 4-byte KCFI type hash word before function entry",
    ),
    Flag::new(
        b"--save-restore",
        Takes::Nothing,
        b"",
        b"outline callee-saved prologue/epilogue via __riscv_save_*/__riscv_restore_* millicode",
    ),
    Flag::new(
        b"--shadow-call-stack",
        Takes::Nothing,
        b"",
        b"emit shadow call stack save/restore using gp",
    ),
    Flag::new(b"-o", Takes::Value, b"FILE", b"write the output to FILE"),
    UNIT_FLAG,
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
];

const PATH: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    All,
    Check,
    Lower,
    Emit,
}

fn allocate(
    system: &mut System,
    directory: &[u8],
    temporary: File,
    sink: File,
    registers: usize,
    xlen: u64,
    entry_align: u64,
) -> Result<(), cap_common::lisp::error::Error> {
    if system.seek(temporary, 0).is_err() {
        return Err(cap_common::lisp::error::Error::Window(
            cap_common::window::error::Error::System(-1),
        ));
    }
    let mut a =
        crate::emit::allocate::Allocate::new(system, directory, registers, xlen, entry_align)?;
    let result = a.run(system, temporary, sink);
    a.finish(system);
    result
}

fn end_facts(
    system: &mut System,
    filter: &Filter,
    facts: &mut Option<Facts>,
    status: i32,
    report: &mut Report,
) -> i32 {
    if let Some(f) = facts.as_mut() {
        let length = filter.reader.position.offset;
        let hash = filter.reader.digest.finish();
        if f.end(system, length, hash).is_err() {
            report.bare(system, b"C006", b"the facts file could not be written");
            return 1;
        }
    }
    status
}

fn open_facts(
    system: &mut System,
    directory: &[u8],
    file: File,
    pages: u32,
    unit: u64,
) -> Option<Facts> {
    let output = Output::new(system, file, pages).ok()?;
    let writer = Writer::new(system, directory, output).ok()?;
    Facts::new(system, directory, writer, unit).ok()
}

fn parse_patchable(s: &[u8]) -> Option<(u32, u32)> {
    let mut stream = ByteStream::new(s);
    let n = stream.u64_decimal()?;
    if n > u32::MAX as u64 {
        return None;
    }
    let m = if stream.eat_byte(b',') {
        let v = stream.u64_decimal()?;
        if v > u32::MAX as u64 {
            return None;
        }
        v as u32
    } else {
        0
    };
    if !stream.is_empty() || m > n as u32 {
        return None;
    }
    Some((n as u32, m))
}

fn parse_u32_bytes(s: &[u8]) -> Option<u32> {
    let mut stream = ByteStream::new(s);
    let v = stream.u64_decimal()?;
    if !stream.is_empty() || v > u32::MAX as u64 {
        return None;
    }
    Some(v as u32)
}

#[allow(clippy::too_many_arguments)]
fn passes(
    pass: Pass,
    inputs: &Inputs,
    facts: &mut Option<Facts>,
    path: &[u8],
    system: &mut System,
    directory: &[u8],
    source: File,
    spill: Option<File>,
    sink: File,
    pages: u32,
    given: &mut Option<Target>,
    report: &mut Report,
    verbose: bool,
    lisp: bool,
) -> i32 {
    Page::reset_peak();
    let status = run_pass(
        pass, inputs, facts, path, system, directory, source, spill, sink, pages, given, report,
    );
    if verbose {
        let name: &[u8] = match pass {
            Pass::Lower => b"lower",
            Pass::Emit => b"emit",
            _ => b"check",
        };
        let mut line = Key::new();
        if lisp {
            line.put(b"(status cap-lisp ")
                .put(name)
                .put(b" {:pages ")
                .number(Page::peak() as u128, false)
                .put(b"})\n");
        } else {
            line.put(b"cap-lisp ")
                .put(name)
                .put(b": at most ")
                .number(Page::peak() as u128, false)
                .put(b" pages in use\n");
        }
        let _ = system.write(File::ERROR, line.get());
    }
    status
}

fn reader_code(code: &str) -> &'static [u8] {
    match code.as_bytes() {
        b"R001" => b"R001",
        b"R002" => b"R002",
        b"R003" => b"R003",
        b"R004" => b"R004",
        b"R005" => b"R005",
        b"R006" => b"R006",
        b"R007" => b"R007",
        b"R008" => b"R008",
        b"R009" => b"R009",
        b"R010" => b"R010",
        b"R011" => b"R011",
        b"R013" => b"R013",
        _ => b"R012",
    }
}

pub fn run(system: &mut System) -> i32 {
    let mut arguments = Arguments::new(
        b"cap-lisp",
        b"Check Cap LISP and lower it to assembly LISP (specification section 8).",
        &FLAGS,
    );
    let mut common = Common::new();
    let mut target = Target::new();
    let mut pass = Pass::All;
    let mut input = [0u8; PATH];
    let mut input_length = 0;
    let mut output = [0u8; PATH];
    let mut output_length = 0;
    let mut facts = [0u8; PATH];
    let mut facts_length = 0;
    let mut unit = 0u64;
    let mut inputs = Inputs::new();
    let mut usage: Option<&'static [u8]> = None;
    let mut detail = [0u8; 256];
    let mut detail_length = 0;
    loop {
        match arguments.next(system) {
            Ok(false) => break,
            Ok(true) => {}
            Err(code) => {
                usage = Some(code);
                let v = arguments.value();
                detail_length = if v.len() > 256 { 256 } else { v.len() };
                detail[..detail_length].copy_from_slice(&v[..detail_length]);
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
        let flag: &[u8] = match arguments.flag() {
            Some(f) => f.name,
            None => b"",
        };
        let v = arguments.value();
        match target.parse(flag, v) {
            Ok(true) => continue,
            Ok(false) => {}
            Err(p) => {
                usage = Some(p.code);
                let t = p.text();
                detail_length = if t.len() > 256 { 256 } else { t.len() };
                detail[..detail_length].copy_from_slice(&t[..detail_length]);
                break;
            }
        }
        let ok = if arguments.is(b"--facts") {
            if v.len() > PATH || v.is_empty() {
                false
            } else {
                facts[..v.len()].copy_from_slice(v);
                facts_length = v.len();
                true
            }
        } else if arguments.is(b"--interface") {
            inputs.add_interface(v)
        } else if arguments.is(b"--only") {
            inputs.set_only(v)
        } else if arguments.is(b"--function-sections") {
            inputs.function_sections = true;
            true
        } else if arguments.is(b"--data-sections") {
            inputs.data_sections = true;
            true
        } else if arguments.is(b"--min-function-alignment") {
            match parse_u32_bytes(v) {
                Some(n) if n > 0 && (n & (n - 1)) == 0 => {
                    inputs.min_function_alignment = n as u64;
                    true
                }
                _ => false,
            }
        } else if arguments.is(b"--patchable-function-entry") {
            match parse_patchable(v) {
                Some((n, m)) => {
                    inputs.patchable_total = n;
                    inputs.patchable_before = m;
                    true
                }
                None => false,
            }
        } else if arguments.is(b"--shadow-call-stack") {
            inputs.shadow_call_stack = true;
            true
        } else if arguments.is(b"--sanitize-kcfi") {
            inputs.sanitize_kcfi = true;
            true
        } else if arguments.is(b"--sanitize-coverage-trace-pc") {
            inputs.sanitize_cov_trace_pc = true;
            true
        } else if arguments.is(b"--no-cap-table-relocs") {
            inputs.no_cap_table_relocs = true;
            true
        } else if arguments.is(b"--save-restore") {
            inputs.save_restore = true;
            true
        } else if arguments.is(b"--defer-cross-tu-warnings") {
            inputs.defer_cross_tu_warnings = true;
            true
        } else if arguments.is(b"--unit") {
            match parse_unit(v) {
                Some(n) => {
                    unit = n;
                    true
                }
                None => false,
            }
        } else if arguments.is(b"-o") {
            if v.len() > PATH {
                false
            } else {
                output[..v.len()].copy_from_slice(v);
                output_length = v.len();
                true
            }
        } else if pass == Pass::All
            && input_length == 0
            && (v == b"check" || v == b"lower" || v == b"emit")
        {
            pass = match v {
                b"check" => Pass::Check,
                b"lower" => Pass::Lower,
                _ => Pass::Emit,
            };
            true
        } else if input_length == 0 && !v.is_empty() && v.len() <= PATH {
            input[..v.len()].copy_from_slice(v);
            input_length = v.len();
            true
        } else {
            false
        };
        if !ok {
            usage = Some(b"C002");
            let n = if v.len() > 256 { 256 } else { v.len() };
            detail[..n].copy_from_slice(&v[..n]);
            detail_length = n;
            break;
        }
    }
    let mut directory = [0u8; PATH];
    let temp = common.temp_dir(b".");
    let dn = if temp.len() > PATH { PATH } else { temp.len() };
    directory[..dn].copy_from_slice(&temp[..dn]);
    let directory = &directory[..dn];
    let codes = match Codes::new(system, directory) {
        Ok(c) => c,
        Err(_) => return 2,
    };
    let reporter = Reporter::new(system, File::ERROR, common.format, common.color);
    let input_is_stdin = input_length == 0 || &input[..input_length] == b"-";
    let output_is_stdout = output_length == 0 || &output[..output_length] == b"-";
    let name: &[u8] = if !input_is_stdin {
        &input[..input_length]
    } else {
        b"<stdin>"
    };
    let mut report = Report::new(codes, reporter, name);
    if let Some(code) = usage {
        report.bare(system, code, &detail[..detail_length]);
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
    if let Err(p) = target.check(system, directory) {
        report.bare(system, p.code, p.text());
        return 2;
    }
    if inputs.only_length > 0 && pass != Pass::Check {
        report.bare(system, b"C002", b"--only is only valid with the check pass");
        return 2;
    }
    let mut i = 0;
    while i < inputs.interface_count() {
        let mut path = [0u8; crate::analyze::inputs::PATH];
        let pl = inputs.interface(i, &mut path);
        match system.open(&path[..pl], Access::Read) {
            Ok(f) => system.close(f),
            Err(_) => {
                report.bare(system, b"C006", &path[..pl]);
                return 1;
            }
        }
        i += 1;
    }
    let source = if !input_is_stdin {
        match system.open(&input[..input_length], Access::Read) {
            Ok(f) => f,
            Err(_) => {
                report.bare(system, b"C006", &input[..input_length]);
                return 1;
            }
        }
    } else {
        File::INPUT
    };
    let sink = if !output_is_stdout {
        match system.open(&output[..output_length], Access::Write) {
            Ok(f) => f,
            Err(_) => {
                report.bare(system, b"C006", &output[..output_length]);
                return 1;
            }
        }
    } else {
        File::OUTPUT
    };
    let spill = match common.spill() {
        Some(path) if path == b"-" => match system.open(directory, Access::Temporary) {
            Ok(f) => Some(f),
            Err(_) => {
                report.bare(system, b"C006", b"cannot make a temporary file");
                return 1;
            }
        },
        Some(path) => match system.open(path, Access::Both) {
            Ok(f) => Some(f),
            Err(_) => {
                report.bare(system, b"C006", path);
                return 1;
            }
        },
        None => {
            if system.seek(source, 0).is_err() {
                match system.open(directory, Access::Temporary) {
                    Ok(f) => Some(f),
                    Err(_) => {
                        report.bare(system, b"C006", b"cannot make a temporary file");
                        return 1;
                    }
                }
            } else {
                None
            }
        }
    };
    let facts_file = if facts_length > 0 {
        match system.open(&facts[..facts_length], Access::Write) {
            Ok(f) => Some(f),
            Err(_) => {
                report.bare(system, b"C006", &facts[..facts_length]);
                return 1;
            }
        }
    } else {
        None
    };
    let mut facts = match facts_file {
        Some(f) => match open_facts(system, directory, f, common.window_pages, unit) {
            Some(x) => Some(x),
            None => {
                report.bare(system, b"C006", b"cannot set up the facts window");
                return 1;
            }
        },
        None => None,
    };
    let path: &[u8] = if !input_is_stdin {
        &input[..input_length]
    } else {
        b"<stdin>"
    };
    let mut target = Some(target);
    let status = if pass == Pass::All {
        let checked = system.open(directory, Access::Temporary);
        let lowered = system.open(directory, Access::Temporary);
        match (checked, lowered) {
            (Ok(checked), Ok(lowered)) => {
                let mut status = passes(
                    Pass::Check,
                    &inputs,
                    &mut facts,
                    path,
                    system,
                    directory,
                    source,
                    spill,
                    checked,
                    common.window_pages,
                    &mut target,
                    &mut report,
                    common.verbose,
                    common.format == Format::Lisp,
                );
                if status == 0 {
                    status = passes(
                        Pass::Lower,
                        &inputs,
                        &mut facts,
                        b"<check output>",
                        system,
                        directory,
                        checked,
                        None,
                        lowered,
                        common.window_pages,
                        &mut target,
                        &mut report,
                        common.verbose,
                        common.format == Format::Lisp,
                    );
                }
                if status == 0 {
                    status = passes(
                        Pass::Emit,
                        &inputs,
                        &mut facts,
                        b"<lower output>",
                        system,
                        directory,
                        lowered,
                        None,
                        sink,
                        common.window_pages,
                        &mut target,
                        &mut report,
                        common.verbose,
                        common.format == Format::Lisp,
                    );
                }
                status
            }
            _ => {
                report.bare(
                    system,
                    b"C006",
                    b"cannot make the temporary files between passes",
                );
                1
            }
        }
    } else {
        let spill = if pass == Pass::Lower && spill.is_none() {
            system.open(directory, Access::Temporary).ok()
        } else {
            spill
        };
        passes(
            pass,
            &inputs,
            &mut facts,
            path,
            system,
            directory,
            source,
            spill,
            sink,
            common.window_pages,
            &mut target,
            &mut report,
            common.verbose,
            common.format == Format::Lisp,
        )
    };
    let mut status = status;
    if let Some(mut f) = facts
        && !f.finish(system)
    {
        report.bare(system, b"C006", b"the facts file could not be written");
        status = 1;
    }
    report.reporter.summary(system);
    status
}

#[allow(clippy::too_many_arguments)]
fn run_emit(
    replayable: bool,
    system: &mut System,
    filter: &mut Filter,
    directory: &[u8],
    target: &Target,
    inputs: &Inputs,
    facts: &mut Option<Facts>,
    report: &mut Report,
) -> i32 {
    let mut emit = match Emitting::new(system, directory, target) {
        Ok(mut e) => {
            e.emit.function_sections = inputs.function_sections;
            e.emit.data_sections = inputs.data_sections;
            e.emit.min_function_alignment = inputs.min_function_alignment;
            e.emit.patchable_total = inputs.patchable_total;
            e.emit.patchable_before = inputs.patchable_before;
            e.emit.shadow_call_stack = inputs.shadow_call_stack;
            e.emit.sanitize_kcfi = inputs.sanitize_kcfi;
            e.emit.sanitize_cov_trace_pc = inputs.sanitize_cov_trace_pc;
            e.emit.no_cap_table_relocs = inputs.no_cap_table_relocs;
            e.emit.save_restore = inputs.save_restore;
            e
        }
        Err(_) => {
            report.bare(system, b"C006", b"cannot set up the function store");
            let _ = filter.finish(system);
            return 1;
        }
    };
    if replayable && target.capabilities.purecap() && !inputs.no_cap_table_relocs {
        loop {
            match filter.next(system) {
                Ok(true) => {
                    if emit.scan_no_cap_relocs(system, &mut filter.nodes).is_err() {
                        break;
                    }
                }
                Ok(false) => break,
                Err(_) => break,
            }
        }
        emit.resolve_no_cap_relocs();
        filter.reader.restart();
        filter.forms = 0;
    }
    loop {
        match filter.next(system) {
            Ok(false) => {
                if let Some(f) = facts.as_mut()
                    && f.form(system, &mut filter.nodes).is_err()
                {
                    report.bare(system, b"C006", b"the facts file could not be written");
                }
                break;
            }
            Ok(true) => {
                match crate::shape::shape::refuse_long_names(system, &mut filter.nodes, report) {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(_) => {
                        report.bare(system, b"C006", b"a window could not be read or written");
                        break;
                    }
                }
            }
            Err(e) => {
                let mut m = [0u8; 128];
                let text = e.message().as_bytes();
                let n = if text.len() > 128 { 128 } else { text.len() };
                m[..n].copy_from_slice(&text[..n]);
                report.bare(system, reader_code(e.code()), &m[..n]);
                break;
            }
        }
        if let Some(f) = facts.as_mut()
            && (f.form(system, &mut filter.nodes).is_err()
                || f.lowered(system, &mut filter.nodes).is_err())
        {
            report.bare(system, b"C006", b"the facts file could not be written");
        }
        match emit.form(system, filter, report) {
            Ok(true) => {}
            Ok(false) => break,
            Err(_) => {
                report.bare(system, b"C006", b"a window could not be read or written");
                break;
            }
        }
    }
    if filter.forms == 0 && report.errors == 0 {
        report.bare(
            system,
            b"E008",
            b"the input is empty; `cap-lisp emit` reads lowered LISP",
        );
    }
    let _ = filter.finish(system);
    emit.finish(system);
    if report.errors > 0 { 1 } else { 0 }
}

fn run_lower(
    inputs: &Inputs,
    replayable: bool,
    system: &mut System,
    filter: &mut Filter,
    directory: &[u8],
    target: Target,
    facts: &mut Option<Facts>,
    report: &mut Report,
) -> (i32, Option<Target>) {
    let mut lower = match Lower::new(system, directory, target) {
        Ok(l) => l,
        Err(_) => {
            report.bare(system, b"C006", b"cannot read the built-in selection rules");
            let _ = filter.finish(system);
            return (1, None);
        }
    };
    lower.check.facts = facts.take();
    lower.check.inputs = *inputs;
    if replayable {
        loop {
            match filter.next(system) {
                Ok(true) => {
                    if lower.scan_writes(system, &mut filter.nodes).is_err() {
                        lower.writes_unknown();
                        break;
                    }
                }
                Ok(false) => break,
                Err(_) => {
                    lower.writes_unknown();
                    break;
                }
            }
        }
        filter.reader.restart();
        filter.forms = 0;
    } else {
        lower.writes_unknown();
    }
    loop {
        match filter.next(system) {
            Ok(false) => {
                if let Some(f) = lower.check.facts.as_mut()
                    && f.form(system, &mut filter.nodes).is_err()
                {
                    report.bare(system, b"C006", b"the facts file could not be written");
                }
                break;
            }
            Ok(true) => {
                match crate::shape::shape::refuse_long_names(system, &mut filter.nodes, report) {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(_) => {
                        report.bare(system, b"C006", b"a window could not be read or written");
                        break;
                    }
                }
            }
            Err(e) => {
                let mut m = [0u8; 128];
                let text = e.message().as_bytes();
                let n = if text.len() > 128 { 128 } else { text.len() };
                m[..n].copy_from_slice(&text[..n]);
                report.bare(system, reader_code(e.code()), &m[..n]);
                break;
            }
        }
        if let Some(f) = lower.check.facts.as_mut()
            && f.form(system, &mut filter.nodes).is_err()
        {
            report.bare(system, b"C006", b"the facts file could not be written");
        }
        match lower.form(system, filter, report) {
            Ok(true) => {}
            Ok(false) => break,
            Err(_) => {
                report.bare(system, b"C006", b"a window could not be read or written");
                break;
            }
        }
    }
    if filter.forms == 0 && report.errors == 0 {
        report.bare(
            system,
            b"E008",
            b"the input is empty; `cap-lisp lower` reads checked LISP",
        );
    }
    let _ = filter.finish(system);
    *facts = lower.check.facts.take();
    lower.finish(system);
    lower.check.leases.finish(system);
    lower.check.scopes.finish(system);
    lower.check.spelled.finish(system);
    let status = if report.errors > 0 { 1 } else { 0 };
    (status, Some(lower.check.target))
}

#[allow(clippy::too_many_arguments)]
fn run_pass(
    pass: Pass,
    inputs: &Inputs,
    facts: &mut Option<Facts>,
    path: &[u8],
    system: &mut System,
    directory: &[u8],
    source: File,
    spill: Option<File>,
    sink: File,
    pages: u32,
    given: &mut Option<Target>,
    report: &mut Report,
) -> i32 {
    let target = match given.take() {
        Some(t) => t,
        None => return 1,
    };
    let replayable = spill.is_some() || system.seek(source, 0).is_ok();
    let xlen = if target.has(b"rv64") { 8 } else { 4 };
    let registers = if target.has(b"ilp32e")
        || target.has(b"lp64e")
        || target.capabilities.cheriot_hardware()
    {
        1
    } else {
        11
    };
    let lowered = if pass == Pass::Lower {
        match system.open(directory, Access::Temporary) {
            Ok(f) => Some(f),
            Err(_) => {
                report.bare(system, b"C006", b"cannot make a temporary file");
                return 1;
            }
        }
    } else {
        None
    };
    let first_sink = match lowered {
        Some(f) => f,
        None => sink,
    };
    let mut filter = match Filter::new(system, directory, source, spill, first_sink, pages) {
        Ok(f) => f,
        Err(_) => {
            report.bare(
                system,
                b"C006",
                b"cannot set up the input and output windows",
            );
            return 1;
        }
    };
    let stage = match pass {
        Pass::Lower => 1,
        Pass::Emit => 2,
        _ => 0,
    };
    if let Some(f) = facts.as_mut() {
        f.begin(stage, path);
    }
    if pass == Pass::Lower {
        let entry_align = if target.capabilities.cheriot_hardware() {
            16
        } else if target.has(b"ilp32e") || target.has(b"lp64e") {
            xlen
        } else {
            16
        };
        let (status, back) = run_lower(
            inputs,
            replayable,
            system,
            &mut filter,
            directory,
            target,
            facts,
            report,
        );
        *given = back;
        let mut status = status;
        if let Some(temporary) = lowered {
            if status == 0
                && allocate(
                    system,
                    directory,
                    temporary,
                    sink,
                    registers,
                    xlen,
                    entry_align,
                )
                .is_err()
            {
                report.bare(system, b"C006", b"cannot write the lowered output");
                status = 1;
            }
            system.close(temporary);
        }
        return end_facts(system, &filter, facts, status, report);
    }
    if pass == Pass::Emit {
        let status = run_emit(
            replayable,
            system,
            &mut filter,
            directory,
            &target,
            inputs,
            facts,
            report,
        );
        *given = Some(target);
        return end_facts(system, &filter, facts, status, report);
    }
    let mut check = match Check::new(system, directory, target) {
        Ok(c) => c,
        Err(_) => {
            report.bare(system, b"C006", b"cannot read the built-in form table");
            return end_facts(system, &filter, facts, 1, report);
        }
    };
    check.facts = facts.take();
    check.inputs = *inputs;
    if !path.is_empty() && path[0] != b'<' {
        check.inputs.set_source(path);
    }
    let mut stopped = false;
    loop {
        match filter.next(system) {
            Ok(false) => {
                if let Some(f) = check.facts.as_mut()
                    && f.form(system, &mut filter.nodes).is_err()
                {
                    report.bare(system, b"C006", b"the facts file could not be written");
                }
                break;
            }
            Ok(true) => {
                match crate::shape::shape::refuse_long_names(system, &mut filter.nodes, report) {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(_) => {
                        report.bare(system, b"C006", b"a window could not be read or written");
                        break;
                    }
                }
            }
            Err(e) => {
                let mut m = [0u8; 128];
                let text = e.message().as_bytes();
                let n = if text.len() > 128 { 128 } else { text.len() };
                m[..n].copy_from_slice(&text[..n]);
                report.bare(system, reader_code(e.code()), &m[..n]);
                break;
            }
        }
        if let Some(f) = check.facts.as_mut()
            && f.form(system, &mut filter.nodes).is_err()
        {
            report.bare(system, b"C006", b"the facts file could not be written");
        }
        match check.form(system, &mut filter, report) {
            Ok(true) => {}
            Ok(false) => {
                stopped = true;
                break;
            }
            Err(_) => {
                report.bare(system, b"C006", b"a window could not be read or written");
                break;
            }
        }
    }
    if filter.forms == 0 && report.errors == 0 {
        report.bare(
            system,
            b"E001",
            b"the input is empty; the first form must be (ns name {attrs})",
        );
    }
    if !stopped {
        let _ = filter.write(system);
    }
    let _ = filter.finish(system);
    check.declarations.finish(system);
    check.macros.finish(system);
    *facts = check.facts.take();
    check.leases.finish(system);
    check.types.finish(system);
    check.scopes.finish(system);
    check.spelled.finish(system);
    *given = Some(check.target);
    let status = if report.errors > 0 { 1 } else { 0 };
    end_facts(system, &filter, facts, status, report)
}
