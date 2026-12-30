// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::format::Format;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::name_buf::NameBuf;
use cap_common::text::number::decimal;
use cap_common::text::text_buf::TextBuf;
use cap_common::window::page::Page;

use crate::options::{FLAGS, Options, PATH, Pass};
use crate::pass;
use crate::typing::passes::{self, Context};

static ACCEPTED: [&[u8]; 18] = [
    b"-g",
    b"-nostdinc",
    b"-nostdinc++",
    b"-ffreestanding",
    b"-ffunction-sections",
    b"-fdata-sections",
    b"-fomit-frame-pointer",
    b"-fexceptions",
    b"-fno-exceptions",
    b"-fno-cxx-exceptions",
    b"-frtti",
    b"-fno-rtti",
    b"-fno-c++-static-destructors",
    b"-fno-asynchronous-unwind-tables",
    b"-fno-unwind-tables",
    b"-fno-common",
    b"-fno-builtin",
    b"-fno-stack-protector",
];

static JOINED: [&[u8]; 3] = [b"-I", b"-D", b"-U"];

pub fn run(system: &mut System) -> i32 {
    let mut run_name = [0u8; PATH];
    let run_as_cpp = match system.arguments(0, &mut run_name) {
        Some(n) => n >= 3 && n <= PATH && &run_name[n - 3..n] == b"c++",
        None => false,
    };
    let mut arguments = if run_as_cpp {
        Arguments::new(
            b"cap-lang-c++",
            b"Convert C++ (the C++23 subset of specification section 11.4) to plain Cap LISP.",
            &FLAGS,
        )
    } else {
        Arguments::new(
            b"cap-lang-cc",
            b"Convert C to plain Cap LISP (specification section 11).",
            &FLAGS,
        )
    };
    arguments.join(&JOINED);
    let mut common = Common::new();
    let mut options = Options::new();
    let mut usage: Option<&'static [u8]> = None;
    let mut detail = NameBuf::new();
    loop {
        match arguments.next(system) {
            Ok(false) => break,
            Ok(true) => {}
            Err(b"C001") if arguments.value() == b"-ffreestanding" => {
                let _ = options.target.parse(b"--environment", b"freestanding");
                continue;
            }
            Err(b"C001")
                if arguments.value() == b"-fno-exceptions"
                    || arguments.value() == b"-fno-cxx-exceptions" =>
            {
                options.no_exceptions = true;
                continue;
            }
            Err(b"C001") if arguments.value() == b"-fexceptions" => {
                options.no_exceptions = false;
                continue;
            }
            Err(b"C001") if arguments.value() == b"-fno-rtti" => {
                options.no_rtti = true;
                continue;
            }
            Err(b"C001") if arguments.value() == b"-frtti" => {
                options.no_rtti = false;
                continue;
            }
            Err(b"C001") if accepted(arguments.value()) => continue,
            Err(code) => {
                usage = Some(code);
                let v = arguments.value();
                let take = if v.len() > detail.capacity() {
                    detail.capacity()
                } else {
                    v.len()
                };
                let _ = detail.set(&v[..take]);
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
        match options.target.parse(flag, v) {
            Ok(true) => continue,
            Ok(false) => {}
            Err(p) => {
                usage = Some(p.code);
                let t = p.text();
                let take = if t.len() > detail.capacity() {
                    detail.capacity()
                } else {
                    t.len()
                };
                let _ = detail.set(&t[..take]);
                break;
            }
        }
        if !options.parse(&arguments) {
            usage = Some(b"C002");
            let take = if v.len() > detail.capacity() {
                detail.capacity()
            } else {
                v.len()
            };
            let _ = detail.set(&v[..take]);
            break;
        }
    }
    if usage.is_none() && !options.settle(run_as_cpp) {
        usage = Some(b"C002");
        let _ = detail.set(b"-std names a dialect of the other language than --language");
    }
    let mut directory = [0u8; PATH];
    let temp = common.temp_dir(b".");
    let dn = cap_common::text::words::copy(&mut directory, temp);
    let directory = &directory[..dn];
    let codes = match Codes::new(system, directory) {
        Ok(c) => c,
        Err(_) => return 2,
    };
    let mut reporter = Reporter::new(system, File::ERROR, common.format, common.color);
    if let Some(code) = usage {
        reporter.bare(system, &codes, code, detail.as_slice());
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
    if let Err(p) = options.target.check(system, directory) {
        reporter.bare(system, &codes, p.code, p.text());
        return 2;
    }
    let input_is_stdin =
        options.input_length == 0 || &options.input[..options.input_length] == b"-";
    let output_is_stdout =
        options.output_length == 0 || &options.output[..options.output_length] == b"-";
    let source = if !input_is_stdin {
        match system.open(&options.input[..options.input_length], Access::Read) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(
                    system,
                    &codes,
                    b"C006",
                    &options.input[..options.input_length],
                );
                return 1;
            }
        }
    } else {
        File::INPUT
    };
    let sink = if !output_is_stdout {
        match system.open(&options.output[..options.output_length], Access::Write) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(
                    system,
                    &codes,
                    b"C006",
                    &options.output[..options.output_length],
                );
                return 1;
            }
        }
    } else {
        File::OUTPUT
    };
    let facts = if options.facts_length > 0 {
        match system.open(&options.facts[..options.facts_length], Access::Write) {
            Ok(f) => Some(f),
            Err(_) => {
                reporter.bare(
                    system,
                    &codes,
                    b"C006",
                    &options.facts[..options.facts_length],
                );
                return 1;
            }
        }
    } else {
        None
    };
    let deps_out = if options.deps_out_length > 0 {
        match system.open(&options.deps_out[..options.deps_out_length], Access::Write) {
            Ok(f) => Some(f),
            Err(_) => {
                reporter.bare(
                    system,
                    &codes,
                    b"C006",
                    &options.deps_out[..options.deps_out_length],
                );
                return 1;
            }
        }
    } else {
        None
    };
    Page::reset_peak();
    let context = Context {
        options: &options,
        directory,
        pages: common.window_pages,
        codes: &codes,
        format: common.format,
        color: common.color,
        quiet: common.quiet,
    };
    if options.pass == Pass::Export {
        let status = passes::export(system, &context, &mut reporter, source, sink, facts);
        if status != 0 {
            reporter.summary(system);
        }
        return status;
    }
    if options.pass == Pass::Type || options.pass == Pass::Infer {
        let name: &[u8] = if !input_is_stdin {
            &options.input[..options.input_length]
        } else {
            b"<stdin>"
        };
        let status = if options.pass == Pass::Type {
            passes::typing(system, &context, &mut reporter, source, sink)
        } else {
            passes::infer(system, &context, &mut reporter, source, name, sink)
        };
        if status != 0 && options.pass == Pass::Type {
            reporter.summary(system);
        }
        return status;
    }
    let parsed = if options.pass == Pass::Import {
        match system.open(directory, Access::Temporary) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(system, &codes, b"C006", b"<temporary>");
                return 1;
            }
        }
    } else {
        sink
    };
    let mut outcome = pass::run(
        system,
        &options,
        directory,
        common.window_pages,
        source,
        parsed,
        facts,
        deps_out,
    );
    let mut status = 0;
    if let Some(e) = outcome.error {
        status = 1;
        let position = Position {
            offset: 0,
            line: e.line,
            column: e.column,
        };
        let file = if outcome.file_length > 0 {
            &outcome.file[..outcome.file_length]
        } else {
            &options.input[..options.input_length]
        };
        let span = if e.line > 0 {
            Span::new(0, position, e.length)
        } else {
            Span::new(0, Position::new(), 0)
        };
        let file: &[u8] = if e.line > 0 { file } else { b"" };
        match Diagnostic::new(&codes, Severity::Error, e.code, file, span) {
            Some(mut d) => {
                let mut raw = [0u8; 512];
                let mut text = TextBuf::new(&mut raw);
                let p = e.text();
                let m = if p.len() > 256 { 256 } else { p.len() };
                let _ = text.append(&p[..m]);
                if !outcome.macro_name.is_empty() {
                    let _ = text.append(b" (in the expansion of macro `");
                    let _ = text.append(outcome.macro_name.as_slice());
                    let _ = text.append(b"`, defined on line ");
                    let _ = text.decimal(outcome.defined as u64);
                    let _ = text.append(b", used on line ");
                    let _ = text.decimal(outcome.used as u64);
                    let _ = text.push(b')');
                }
                d.detail(text.as_slice());
                reporter.report(system, &d, b"");
            }
            None => reporter.bare(system, &codes, b"C006", e.text()),
        }
    }
    let primary_input: &[u8] = if !input_is_stdin {
        &options.input[..options.input_length]
    } else {
        b"<stdin>"
    };
    let defer_header_w017 =
        options.infer.defer_cross_tu_warnings && !options.infer.strict_safety;
    let mut i = 0;
    while i < outcome.warning_count {
        let w = &outcome.warnings[i];
        let file = outcome.warning_files[i].as_slice();
        let suppress = defer_header_w017
            && w.code == b"W017"
            && !file.is_empty()
            && file != primary_input;
        if !suppress {
            let position = Position {
                offset: 0,
                line: w.line,
                column: w.column,
            };
            let span = if w.line > 0 && !file.is_empty() {
                Span::new(0, position, w.length)
            } else {
                Span::new(0, Position::new(), 0)
            };
            let file: &[u8] = if w.line > 0 { file } else { b"" };
            if let Some(mut d) = Diagnostic::new(&codes, Severity::Warning, w.code, file, span) {
                d.detail(w.text());
                reporter.report(system, &d, b"");
            }
        }
        i += 1;
    }
    if common.verbose {
        let mut number = [0u8; 20];
        let l = decimal(Page::peak() as u64, &mut number);
        if common.format == Format::Lisp {
            let _ = system.write(File::ERROR, b"(status cap-lang-cc parse {:pages ");
            let _ = system.write(File::ERROR, &number[..l]);
            let _ = system.write(File::ERROR, b"})\n");
        } else {
            let _ = system.write(File::ERROR, b"cap-lang-cc parse: at most ");
            let _ = system.write(File::ERROR, &number[..l]);
            let _ = system.write(File::ERROR, b" pages in use\n");
        }
    }
    let mut writer = outcome.writer.take();
    if status == 0 && options.pass == Pass::Import {
        let status = passes::import(system, &context, &mut reporter, parsed, sink, &mut writer);
        if let Some(w) = &mut writer
            && w.finish(system).is_err()
        {
            reporter.bare(
                system,
                &codes,
                b"C006",
                &options.facts[..options.facts_length],
            );
            return 1;
        }
        if reporter.status() != 0 {
            reporter.summary(system);
        }
        return status;
    }
    if let Some(w) = &mut writer {
        let _ = w.finish(system);
    }
    reporter.summary(system);
    status
}

fn accepted(f: &[u8]) -> bool {
    ACCEPTED.contains(&f)
        || f.starts_with(b"-fno-builtin-")
        || f == b"-w"
        || (f.len() >= 2 && (f[1] == b'O' || f[1] == b'W'))
}
