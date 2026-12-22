// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err)]
#![allow(clippy::manual_unwrap_or_default, clippy::manual_unwrap_or)]

use cap_common::facts::writer::Writer;
use cap_common::lisp::span::Span;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::target::{TARGET_FLAGS, Target};
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common::window::page::SIZE;

use crate::declared::Declared;
use crate::edition::Edition;
use crate::export::Placing;
use crate::lexer::Lexer;
use crate::parser::{CFG, Parser};
use crate::printer::Printer;
use crate::problem::Problem;
use crate::typing::Typing;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::reader::Reader;
use cap_common::system::file::File as Handle;

const SYSTEM: &[u8] = include_bytes!("../../../tables/contracts/system.lisp");
const RUST_CONTRACTS: &[u8] = include_bytes!("../../../tables/contracts/rust.lisp");

const CONTRACTS: usize = 1024;
const CONTRACTS_BYTES: usize = 262144;

static FLAGS: [Flag; 16] = [
    Flag::new(
        b"PASS",
        Takes::Position,
        b"",
        b"import (every import pass), parse, export (Cap LISP to Rust), or modules (the `mod x;` files and `#[test]` functions, one per line); import when omitted",
    ),
    Flag::new(
        b"INPUT",
        Takes::Position,
        b"",
        b"the Rust (Cap LISP for export) file to read; standard input when omitted",
    ),
    Flag::new(b"-o", Takes::Value, b"FILE", b"write the output to FILE"),
    Flag::new(
        b"--edition",
        Takes::Value,
        b"2021|2024",
        b"the Rust edition of the input (default 2024)",
    ),
    Flag::new(
        b"--contracts",
        Takes::Value,
        b"FILE",
        b"items (extern, declare, record...) the type pass may use; repeatable",
    ),
    Flag::new(
        b"--interface-out",
        Takes::Value,
        b"FILE",
        b"import: also write the module's interface (its ns, declare, record, variant, enum, deftype and def ^:const forms) to FILE",
    ),
    Flag::new(
        b"--module",
        Takes::Value,
        b"NAME",
        b"import: the module's dotted name, when its file path does not give it (a #[path] module)",
    ),
    Flag::new(
        b"--cfg",
        Takes::Value,
        b"NAME[=\"VALUE\"]",
        b"set a #[cfg] name, as rustc's --cfg; repeatable (names not set are false)",
    ),
    Flag::new(
        b"--test",
        Takes::Nothing,
        b"",
        b"a test build: #[test] functions are kept and fn main is renamed main_replaced_by_test",
    ),
    Flag::new(
        b"--test-main",
        Takes::Value,
        b"NAME",
        b"write a main that calls the test function NAME (its name in this file, tests.t)",
    ),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"import and export: write the origins of the forms lowered between languages (an origin note read back or written) as facts to FILE",
    ),
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
];

const PATH: usize = 1024;

fn stem(path: &[u8]) -> &[u8] {
    let name = cap_common::text::path::basename(path);
    if name.len() > 3 && name.ends_with(b".rs") {
        return &name[..name.len() - 3];
    }
    name
}

fn module_name(path: &[u8], out: &mut [u8; 256]) -> usize {
    let mut src = usize::MAX;
    let mut i = 0;
    while i + 4 <= path.len() {
        if &path[i..i + 4] == b"src/" && (i == 0 || path[i - 1] == b'/') {
            src = i;
        }
        i += 1;
    }
    if src == usize::MAX || src < 2 {
        return 0;
    }
    let mut c = src - 1;
    while c > 0 && path[c - 1] != b'/' {
        c -= 1;
    }
    let krate = &path[c..src - 1];
    let mut rest = &path[src + 4..];
    if rest.len() > 3 && &rest[rest.len() - 3..] == b".rs" {
        rest = &rest[..rest.len() - 3];
    }
    if rest.len() >= 4 && &rest[rest.len() - 4..] == b"/mod" {
        rest = &rest[..rest.len() - 4];
    }
    if rest == b"lib" || rest == b"main" || rest == b"mod" {
        rest = b"";
    }
    let mut l = 0;
    let mut k = 0;
    while k < krate.len() && l < out.len() {
        out[l] = if krate[k] == b'-' { b'_' } else { krate[k] };
        l += 1;
        k += 1;
    }
    if !rest.is_empty() && l + 1 + rest.len() <= out.len() {
        out[l] = b'.';
        l += 1;
        let mut k = 0;
        while k < rest.len() {
            out[l] = if rest[k] == b'/' { b'.' } else { rest[k] };
            l += 1;
            k += 1;
        }
    }
    l
}

#[allow(clippy::too_many_arguments)]
fn exporting(
    caller: &mut System,
    mut system: System,
    mut reporter: Reporter,
    codes: &Codes,
    directory: &[u8],
    files: [Handle; 2],
    sink: Handle,
    facts: Option<Handle>,
    pages: u32,
    name: &[u8],
    address: u32,
) -> i32 {
    let out = match Output::new(&mut system, sink, pages) {
        Ok(o) => o,
        Err(_) => {
            reporter.bare(&mut system, codes, b"C006", b"<output>");
            return restore(caller, system, 1);
        }
    };
    let mut typing = match Typing::new(system, directory, Printer::new(out), pages) {
        Ok(t) => t,
        Err((mut system, _, _)) => {
            reporter.bare(
                &mut system,
                codes,
                b"C006",
                b"cannot make the export pass's tables",
            );
            return restore(caller, system, 1);
        }
    };
    typing.address = address;
    if !facts_writer(
        &mut typing,
        facts,
        directory,
        pages,
        name,
        cap_common::facts::stage::EXPORT,
    ) {
        reporter.bare(&mut typing.system, codes, b"C006", b"the facts");
        return release(caller, typing, 1);
    }
    let mut placing = Placing::new();
    let mut result = match Input::new(&mut typing.system, files[0], None, pages) {
        Ok(input) => {
            let mut reader = Reader::new(input, 0, Limits::new());
            let r = typing.export_first(&mut reader, &mut placing);
            reader.input.finish();
            r
        }
        Err(e) => Err(crate::ty::window(e)),
    };
    if result.is_ok() {
        let first = Input::new(&mut typing.system, files[0], None, pages);
        let second = Input::new(&mut typing.system, files[1], None, pages);
        result = match (first, second) {
            (Ok(a), Ok(b)) => {
                let mut reader = Reader::new(a, 0, Limits::new());
                let mut jump = Reader::new(b, 0, Limits::new());
                let r = typing.export_second(&mut reader, &mut jump, &mut placing);
                reader.input.finish();
                jump.input.finish();
                r
            }
            (Err(e), _) | (_, Err(e)) => Err(crate::ty::window(e)),
        };
    }
    let mut status = 0;
    match result {
        Err(p) => {
            typing.report.output(p);
            typed(&mut typing, &mut reporter, codes, name);
            status = 1;
        }
        Ok(()) => {
            if typing.failed {
                typed(&mut typing, &mut reporter, codes, name);
                status = 1;
            }
        }
    }
    if typing.out.flush(&mut typing.system, true).is_err()
        || typing.out.output.finish(&mut typing.system).is_err()
        || !facts_finished(&mut typing)
    {
        if status == 0 {
            reporter.bare(
                &mut typing.system,
                codes,
                b"C006",
                b"the output could not be written",
            );
        }
        status = 1;
    }
    reporter.summary(&mut typing.system);
    release(caller, typing, status)
}

fn facts_writer(
    typing: &mut Typing,
    file: Option<Handle>,
    directory: &[u8],
    pages: u32,
    name: &[u8],
    stage: u64,
) -> bool {
    let f = match file {
        Some(f) => f,
        None => return true,
    };
    let output = match Output::new(&mut typing.system, f, pages) {
        Ok(o) => o,
        Err(_) => return false,
    };
    match Writer::new(&mut typing.system, directory, output) {
        Ok(mut w) => {
            let r =
                cap_common::export::lower::input_fact(&mut typing.system, &mut w, name, 0, stage);
            typing.facts = Some(w);
            r.is_ok()
        }
        Err(_) => false,
    }
}

fn facts_finished(typing: &mut Typing) -> bool {
    match typing.facts.as_mut() {
        Some(w) => w.finish(&mut typing.system).is_ok(),
        None => true,
    }
}

fn reading(typing: &mut Typing, file: Handle, pages: u32, first: bool) -> Result<(), Problem> {
    let input = match Input::new(&mut typing.system, file, None, pages) {
        Ok(i) => i,
        Err(e) => return Err(crate::ty::window(e)),
    };
    let mut reader = Reader::new(input, 0, Limits::new());
    let result = if first {
        typing.first(&mut reader)
    } else {
        typing.second(&mut reader)
    };
    reader.input.finish();
    result
}

fn typed(typing: &mut Typing, reporter: &mut Reporter, codes: &Codes, file: &[u8]) {
    let p = &typing.report;
    let span = Span::new(0, p.at, 0);
    let mut d = match Diagnostic::new(codes, Severity::Error, p.code, file, span) {
        Some(d) => d,
        None => return,
    };
    d.detail(p.text());
    reporter.report(&mut typing.system, &d, b"");
}

fn located(parser: &mut Parser, reporter: &mut Reporter, codes: &Codes, file: &[u8], p: &Problem) {
    parser.lexer.report.output(*p);
    let p = &parser.lexer.report;
    let span = Span::new(0, p.at, p.length);
    let mut d = match Diagnostic::new(codes, Severity::Error, p.code, file, span) {
        Some(d) => d,
        None => return,
    };
    d.detail(p.text());
    let at = p.at;
    let mut line = [0u8; 256];
    let start = at.offset + 1 - at.column as u64;
    let n = match parser
        .lexer
        .input
        .history(&mut parser.system, start, start + 256, &mut line)
    {
        Ok(n) => n,
        Err(_) => 0,
    };
    let mut end = 0;
    while end < n && line[end] != b'\n' {
        end += 1;
    }
    reporter.report(&mut parser.system, &d, &line[..end]);
}

fn strays(parser: &mut Parser, reporter: &mut Reporter, codes: &Codes, file: &[u8]) {
    let count = parser.lexer.stray_count;
    let mut i = 0;
    while i < count && i < crate::lexer::STRAYS {
        let span = Span::new(0, parser.lexer.strays[i], 0);
        if let Some(mut d) = Diagnostic::new(codes, Severity::Warning, b"W018", file, span) {
            d.detail(b"dropped; a note belongs just before a parenthesised expression");
            reporter.report(&mut parser.system, &d, b"");
        }
        i += 1;
    }
}

fn left_out(parser: &mut Parser, reporter: &mut Reporter, codes: &Codes, file: &[u8]) {
    let mut i = 0;
    while i < parser.left_out_count {
        let (at, what) = parser.left_out[i];
        let span = Span::new(0, at, 0);
        if let Some(mut d) = Diagnostic::new(codes, Severity::Warning, b"W017", file, span) {
            let mut text = [0u8; 128];
            let head = b"left out: ";
            let n = (head.len() + what.len()).min(text.len());
            text[..head.len()].copy_from_slice(head);
            text[head.len()..n].copy_from_slice(&what[..n - head.len()]);
            d.detail(&text[..n]);
            reporter.report(&mut parser.system, &d, b"");
        }
        i += 1;
    }
}

fn release(caller: &mut System, mut typing: Typing, status: i32) -> i32 {
    typing.tys.finish(&mut typing.system);
    typing.scope.finish(&mut typing.system);
    typing.nodes.finish(&mut typing.system);
    restore(caller, typing.system, status)
}

fn restore(caller: &mut System, system: System, status: i32) -> i32 {
    *caller = system;
    status
}

pub fn run(caller: &mut System) -> i32 {
    let mut system = caller.take();
    let mut arguments = Arguments::new(
        b"cap-lang-rustc",
        b"Convert base Rust to Cap LISP (specification section 11).",
        &FLAGS,
    );
    let mut common = Common::new();
    let mut edition = Edition::Rust2024;
    let mut pass_given = false;
    let mut input = [0u8; PATH];
    let mut input_length = 0;
    let mut output = [0u8; PATH];
    let mut output_length = 0;
    let mut interface = [0u8; PATH];
    let mut interface_length = 0;
    let mut facts = [0u8; PATH];
    let mut facts_length = 0;
    let mut usage: Option<&'static [u8]> = None;
    let mut detail = [0u8; 256];
    let mut detail_length = 0;
    let mut import = true;
    let mut export = false;
    let mut contracts = [0u8; CONTRACTS_BYTES];
    let mut contract_starts = [0usize; CONTRACTS + 1];
    let mut contract_count = 0;
    let mut module_given = [0u8; 256];
    let mut module_given_length = 0;
    let mut cfg = [0u8; CFG];
    cfg[..4].copy_from_slice(b"cap\n");
    let mut cfg_length = 4;
    let mut test_build = false;
    let mut test_main = [0u8; 256];
    let mut test_main_length = 0;
    let mut listing = false;
    let mut target = Target::new();
    loop {
        match arguments.next(&mut system) {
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
        let v = arguments.value();
        let flag: &[u8] = match arguments.flag() {
            Some(f) => f.name,
            None => b"",
        };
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
        let ok = if arguments.is(b"-o") {
            if v.len() > PATH || v.is_empty() {
                false
            } else {
                output[..v.len()].copy_from_slice(v);
                output_length = v.len();
                true
            }
        } else if arguments.is(b"--interface-out") {
            if v.len() > PATH || v.is_empty() {
                false
            } else {
                interface[..v.len()].copy_from_slice(v);
                interface_length = v.len();
                true
            }
        } else if arguments.is(b"--facts") {
            if v.len() > PATH || v.is_empty() {
                false
            } else {
                facts[..v.len()].copy_from_slice(v);
                facts_length = v.len();
                true
            }
        } else if arguments.is(b"--module") {
            if v.is_empty() || v.len() > module_given.len() {
                false
            } else {
                module_given[..v.len()].copy_from_slice(v);
                module_given_length = v.len();
                true
            }
        } else if arguments.is(b"--edition") {
            match Edition::parse(v) {
                Some(e) => {
                    edition = e;
                    true
                }
                None => false,
            }
        } else if arguments.is(b"--cfg") {
            if v.is_empty() || cfg_length + v.len() + 1 > CFG {
                false
            } else {
                cfg[cfg_length..cfg_length + v.len()].copy_from_slice(v);
                cfg[cfg_length + v.len()] = b'\n';
                cfg_length += v.len() + 1;
                true
            }
        } else if arguments.is(b"--test") {
            test_build = true;
            true
        } else if arguments.is(b"--test-main") {
            if v.is_empty() || v.len() > test_main.len() {
                false
            } else {
                test_main[..v.len()].copy_from_slice(v);
                test_main_length = v.len();
                true
            }
        } else if arguments.is(b"--contracts") {
            let at = contract_starts[contract_count];
            if v.is_empty()
                || v.len() > PATH
                || contract_count == CONTRACTS
                || at + v.len() > CONTRACTS_BYTES
            {
                false
            } else {
                contracts[at..at + v.len()].copy_from_slice(v);
                contract_count += 1;
                contract_starts[contract_count] = at + v.len();
                true
            }
        } else if !pass_given
            && input_length == 0
            && (v == b"import" || v == b"parse" || v == b"export" || v == b"modules")
        {
            pass_given = true;
            import = v == b"import";
            export = v == b"export";
            listing = v == b"modules";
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
    let dn = cap_common::text::words::copy(&mut directory, temp);
    let codes = match Codes::new(&mut system, &directory[..dn]) {
        Ok(c) => c,
        Err(_) => return restore(caller, system, 2),
    };
    let mut reporter = Reporter::new(&mut system, File::ERROR, common.format, common.color);
    if let Some(code) = usage {
        reporter.bare(&mut system, &codes, code, &detail[..detail_length]);
        return restore(caller, system, 2);
    }
    if common.help {
        arguments.help(&mut system, File::OUTPUT);
        return restore(caller, system, 0);
    }
    if common.version {
        arguments.version(&mut system, File::OUTPUT);
        return restore(caller, system, 0);
    }
    if common.help_lisp {
        arguments.help_lisp(&mut system, File::OUTPUT);
        return restore(caller, system, 0);
    }
    if let Err(p) = target.check(&mut system, &directory[..dn]) {
        reporter.bare(&mut system, &codes, p.code, p.text());
        return restore(caller, system, 2);
    }
    let address = target.isa.bits;
    if target.capabilities.format == cap_common::target::capabilities::Format::Cheriot {
        let family = b"target_family=\"cheriot\"\n";
        if cfg_length + family.len() <= CFG {
            cfg[cfg_length..cfg_length + family.len()].copy_from_slice(family);
            cfg_length += family.len();
        }
    }
    let name: &[u8] = if input_length > 0 {
        &input[..input_length]
    } else {
        b"<stdin>"
    };
    let source = if input_length > 0 {
        match system.open(&input[..input_length], Access::Read) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(&mut system, &codes, b"C006", name);
                return restore(caller, system, 1);
            }
        }
    } else {
        File::INPUT
    };
    let sink = if output_length > 0 {
        match system.open(&output[..output_length], Access::Write) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(&mut system, &codes, b"C006", &output[..output_length]);
                return restore(caller, system, 1);
            }
        }
    } else {
        File::OUTPUT
    };
    let spill = match common.spill() {
        Some(path) => match system.open(path, Access::Both) {
            Ok(f) => Some(f),
            Err(_) => {
                reporter.bare(&mut system, &codes, b"C006", path);
                return restore(caller, system, 1);
            }
        },
        None => None,
    };
    let facts_file = if facts_length > 0 {
        match system.open(&facts[..facts_length], Access::Write) {
            Ok(f) => Some(f),
            Err(_) => {
                reporter.bare(&mut system, &codes, b"C006", &facts[..facts_length]);
                return restore(caller, system, 1);
            }
        }
    } else {
        None
    };
    let seekable = system.seek(source, 0).is_ok();
    let pages = common.window_pages;
    if export {
        if input_length == 0 || !seekable {
            reporter.bare(
                &mut system,
                &codes,
                b"C003",
                b"export reads its input twice; give a file",
            );
            return restore(caller, system, 1);
        }
        let again = match system.open(&input[..input_length], Access::Read) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(&mut system, &codes, b"C006", name);
                return restore(caller, system, 1);
            }
        };
        return exporting(
            caller,
            system,
            reporter,
            &codes,
            &directory[..dn],
            [source, again],
            sink,
            facts_file,
            pages,
            name,
            address,
        );
    }
    let reader = match Input::new(&mut system, source, spill, pages) {
        Ok(i) => i,
        Err(_) => {
            reporter.bare(&mut system, &codes, b"C006", name);
            return restore(caller, system, 1);
        }
    };
    let between = if import || listing {
        match system.open(&directory[..dn], Access::Temporary) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(
                    &mut system,
                    &codes,
                    b"C006",
                    b"cannot make the temporary file between passes",
                );
                return restore(caller, system, 1);
            }
        }
    } else {
        sink
    };
    let writer = match Output::new(&mut system, between, pages) {
        Ok(o) => o,
        Err(_) => {
            reporter.bare(&mut system, &codes, b"C006", b"<output>");
            return restore(caller, system, 1);
        }
    };
    let mut module_buffer = [0u8; 256];
    let mut canonical = false;
    let module: &[u8] = if module_given_length > 0 {
        canonical = true;
        module_buffer[..module_given_length].copy_from_slice(&module_given[..module_given_length]);
        &module_buffer[..module_given_length]
    } else if input_length > 0 {
        let l = module_name(&input[..input_length], &mut module_buffer);
        canonical = l > 0;
        if l > 0 {
            &module_buffer[..l]
        } else {
            stem(&input[..input_length])
        }
    } else {
        b"stdin"
    };
    let mut parser = Parser::new(
        system,
        Lexer::new(reader, edition),
        Printer::new(writer),
        module,
        name,
    );
    parser.cfg[..cfg_length].copy_from_slice(&cfg[..cfg_length]);
    parser.cfg_length = cfg_length;
    parser.test_build = test_build;
    parser.test_main[..test_main_length].copy_from_slice(&test_main[..test_main_length]);
    parser.test_main_length = test_main_length;
    let mut result = Declared::run(&mut parser);
    if result.is_ok() {
        let window = pages as u64 * SIZE as u64;
        if !seekable && spill.is_none() && parser.lexer.position.offset > window {
            reporter.bare(
                &mut parser.system,
                &codes,
                b"C003",
                b"piped Rust is read twice; give --spill FILE",
            );
            return restore(caller, parser.system, 1);
        }
        result = Declared::replay(&mut parser);
    }
    let mut status = 0;
    if let Err(p) = result {
        located(&mut parser, &mut reporter, &codes, name, &p);
        status = 1;
    } else {
        parser.lexer.stray();
        strays(&mut parser, &mut reporter, &codes, name);
        left_out(&mut parser, &mut reporter, &codes, name);
    }
    if parser.out.output.finish(&mut parser.system).is_err() && status == 0 {
        reporter.bare(
            &mut parser.system,
            &codes,
            b"C006",
            b"the output could not be written",
        );
        status = 1;
    }
    parser.lexer.input.finish();
    if listing && status == 0 {
        let n = parser.listing_length;
        if parser.system.write(sink, &parser.listing[..n]).is_err() {
            status = 1;
        }
    }
    if !import || status != 0 {
        reporter.summary(&mut parser.system);
        return restore(caller, parser.system, status);
    }
    let system = parser.system;
    let mut folder = [0u8; PATH];
    let mut folder_length = 0;
    if input_length > 0 {
        let mut i = 0;
        while i < input_length {
            if input[i] == b'/' {
                folder_length = i;
            }
            i += 1;
        }
        if folder_length == 0 && input[0] == b'/' {
            folder_length = 1;
        }
        folder[..folder_length].copy_from_slice(&input[..folder_length]);
    }
    let mut system = system;
    let out = match Output::new(&mut system, sink, pages) {
        Ok(o) => o,
        Err(_) => {
            reporter.bare(&mut system, &codes, b"C006", b"<output>");
            return restore(caller, system, 1);
        }
    };
    let mut typing = match Typing::new(system, &directory[..dn], Printer::new(out), pages) {
        Ok(t) => t,
        Err((mut system, _, _)) => {
            reporter.bare(
                &mut system,
                &codes,
                b"C006",
                b"cannot make the type pass's tables",
            );
            return restore(caller, system, 1);
        }
    };
    typing.address = address;
    typing.folder[..folder_length].copy_from_slice(&folder[..folder_length]);
    if canonical {
        let ml = module.len();
        typing.module[..ml].copy_from_slice(module);
        typing.module_length = ml;
        let mut c = 0;
        while c < ml && module[c] != b'.' {
            c += 1;
        }
        typing.crate_length = c;
    }
    if interface_length > 0 {
        let opened = match typing
            .system
            .open(&interface[..interface_length], Access::Write)
        {
            Ok(f) => Output::new(&mut typing.system, f, pages).ok(),
            Err(_) => None,
        };
        if opened.is_none() {
            reporter.bare(
                &mut typing.system,
                &codes,
                b"C006",
                &interface[..interface_length],
            );
            return release(caller, typing, 1);
        }
        typing.interface = opened;
    }
    typing.folder_length = folder_length;
    if !facts_writer(
        &mut typing,
        facts_file,
        &directory[..dn],
        pages,
        name,
        cap_common::facts::stage::RUST_IMPORT,
    ) {
        reporter.bare(&mut typing.system, &codes, b"C006", b"the facts");
        return release(caller, typing, 1);
    }
    let mut result = typing.contracts(&directory[..dn], SYSTEM);
    if result.is_ok() {
        result = typing.contracts(&directory[..dn], RUST_CONTRACTS);
    }
    let mut k = 0;
    while result.is_ok() && k < contract_count {
        let path = &contracts[contract_starts[k]..contract_starts[k + 1]];
        match typing.contracts_file(path, pages) {
            Ok(true) => {}
            Ok(false) => {
                reporter.bare(&mut typing.system, &codes, b"C006", path);
                return release(caller, typing, 1);
            }
            Err(p) => result = Err(p),
        }
        k += 1;
    }
    if result.is_ok() {
        result = reading(&mut typing, between, pages, true);
    }
    if result.is_ok() {
        result = reading(&mut typing, between, pages, false);
    }
    let mut status = 0;
    match result {
        Err(p) => {
            typing.report.output(p);
            typed(&mut typing, &mut reporter, &codes, name);
            status = 1;
        }
        Ok(()) => {
            if typing.failed {
                typed(&mut typing, &mut reporter, &codes, name);
                status = 1;
            }
        }
    }
    let mut interface_failed = false;
    if let Some(o) = typing.interface.as_mut() {
        interface_failed = o.finish(&mut typing.system).is_err();
    }
    if typing.out.flush(&mut typing.system, true).is_err()
        || typing.out.output.finish(&mut typing.system).is_err()
        || interface_failed
        || !facts_finished(&mut typing)
    {
        if status == 0 {
            reporter.bare(
                &mut typing.system,
                &codes,
                b"C006",
                b"the output could not be written",
            );
        }
        status = 1;
    }
    typing.system.close(between);
    reporter.summary(&mut typing.system);
    release(caller, typing, status)
}
