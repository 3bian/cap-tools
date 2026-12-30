// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err)]
#![allow(clippy::manual_unwrap_or_default, clippy::manual_unwrap_or)]

use cap_common::lisp::limits::Limits;
use cap_common::lisp::reader::Reader;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::codes::Codes;
use cap_common::report::reporter::Reporter;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::file::File as Handle;
use cap_common::system::system::System;
use cap_common::target::target::{TARGET_FLAGS, Target};
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common::window::page::SIZE;

use crate::declared::Declared;
use crate::edition::Edition;
use crate::lexer::Lexer;
use crate::parser::{CFG, Parser};
use crate::printer::Printer;
use crate::problem::Problem;
use crate::typing::Typing;
use crate::typing::export::Placing;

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
    Flag::new(
        b"--cfg",
        Takes::Value,
        b"NAME[=\"VALUE\"]",
        b"set a #[cfg] name, as rustc's --cfg; repeatable (names not set are false)",
    ),
    Flag::new(
        b"--contracts",
        Takes::Value,
        b"FILE",
        b"items (extern, declare, record...) the type pass may use; repeatable",
    ),
    Flag::new(
        b"--edition",
        Takes::Value,
        b"2021|2024",
        b"the Rust edition of the input (default 2024)",
    ),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"import and export: write the origins of the forms lowered between languages (an origin note read back or written) as facts to FILE",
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
    Flag::new(b"-o", Takes::Value, b"FILE", b"write the output to FILE"),
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
];

const PATH: usize = 1024;
const RUST_CONTRACTS: &[u8] = include_bytes!("../../../tables/contracts/rust.lisp");
const SYSTEM: &[u8] = include_bytes!("../../../tables/contracts/system.lisp");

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
    parser.configure(&cfg[..cfg_length], test_build, &test_main[..test_main_length]);
    let mut result = Declared::run(&mut parser);
    if result.is_ok() {
        let window = pages as u64 * SIZE as u64;
        if !seekable && spill.is_none() && parser.past_offset(window) {
            reporter.bare(
                parser.system_mut(),
                &codes,
                b"C003",
                b"piped Rust is read twice; give --spill FILE",
            );
            return restore(caller, parser.into_system(), 1);
        }
        result = Declared::replay(&mut parser);
    }
    let mut status = 0;
    if let Err(p) = result {
        parser.report_error(&mut reporter, &codes, name, &p);
        status = 1;
    } else {
        parser.flush_stray();
        parser.report_strays(&mut reporter, &codes, name);
    }
    if !parser.finish_output() && status == 0 {
        reporter.bare(
            parser.system_mut(),
            &codes,
            b"C006",
            b"the output could not be written",
        );
        status = 1;
    }
    parser.finish_input();
    if listing && status == 0 && !parser.write_listing(sink) {
        status = 1;
    }
    if !import || status != 0 {
        reporter.summary(parser.system_mut());
        return restore(caller, parser.into_system(), status);
    }
    let mut system = parser.into_system();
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
    typing.set_address(address);
    typing.set_folder(&folder[..folder_length]);
    if canonical {
        typing.set_module(module);
    }
    if interface_length > 0 && !typing.open_interface(&interface[..interface_length], pages) {
        reporter.bare(
            typing.system_mut(),
            &codes,
            b"C006",
            &interface[..interface_length],
        );
        return release(caller, typing, 1);
    }
    if !typing.open_facts(
        facts_file,
        &directory[..dn],
        pages,
        name,
        cap_common::facts::stage::RUST_IMPORT,
    ) {
        reporter.bare(typing.system_mut(), &codes, b"C006", b"the facts");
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
                reporter.bare(typing.system_mut(), &codes, b"C006", path);
                return release(caller, typing, 1);
            }
            Err(p) => result = Err(p),
        }
        k += 1;
    }
    if result.is_ok() {
        result = reading(&mut typing, between, pages, true);
    }
    let mut const_pass = 0;
    while result.is_ok() && typing.has_unresolved_const() && const_pass < 8 {
        const_pass += 1;
        match reading_constants(&mut typing, between, pages) {
            Ok(true) => {}
            Ok(false) => break,
            Err(p) => result = Err(p),
        }
    }
    if result.is_ok() {
        result = reading(&mut typing, between, pages, false);
    }
    let mut status = 0;
    match result {
        Err(p) => {
            typing.report_output(p);
            typing.report_diagnostic(&mut reporter, &codes, name);
            status = 1;
        }
        Ok(()) => {
            if typing.failed() {
                typing.report_diagnostic(&mut reporter, &codes, name);
                status = 1;
            }
        }
    }
    let interface_ok = typing.finish_interface();
    if !typing.finish_output() || !interface_ok || !typing.finish_facts() {
        if status == 0 {
            reporter.bare(
                typing.system_mut(),
                &codes,
                b"C006",
                b"the output could not be written",
            );
        }
        status = 1;
    }
    typing.system_mut().close(between);
    reporter.summary(typing.system_mut());
    release(caller, typing, status)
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
    typing.set_address(address);
    if !typing.open_facts(
        facts,
        directory,
        pages,
        name,
        cap_common::facts::stage::EXPORT,
    ) {
        reporter.bare(typing.system_mut(), codes, b"C006", b"the facts");
        return release(caller, typing, 1);
    }
    let mut placing = Placing::new();
    let mut result = match Input::new(typing.system_mut(), files[0], None, pages) {
        Ok(input) => {
            let mut reader = Reader::new(input, 0, Limits::new());
            let r = typing.export_first(&mut reader, &mut placing);
            reader.input.finish();
            r
        }
        Err(e) => Err(crate::tys::window(e)),
    };
    if result.is_ok() {
        let first = Input::new(typing.system_mut(), files[0], None, pages);
        let second = Input::new(typing.system_mut(), files[1], None, pages);
        result = match (first, second) {
            (Ok(a), Ok(b)) => {
                let mut reader = Reader::new(a, 0, Limits::new());
                let mut jump = Reader::new(b, 0, Limits::new());
                let r = typing.export_second(&mut reader, &mut jump, &mut placing);
                reader.input.finish();
                jump.input.finish();
                r
            }
            (Err(e), _) | (_, Err(e)) => Err(crate::tys::window(e)),
        };
    }
    let mut status = 0;
    match result {
        Err(p) => {
            typing.report_output(p);
            typing.report_diagnostic(&mut reporter, codes, name);
            status = 1;
        }
        Ok(()) => {
            if typing.failed() {
                typing.report_diagnostic(&mut reporter, codes, name);
                status = 1;
            }
        }
    }
    if !typing.finish_output() || !typing.finish_facts() {
        if status == 0 {
            reporter.bare(
                typing.system_mut(),
                codes,
                b"C006",
                b"the output could not be written",
            );
        }
        status = 1;
    }
    reporter.summary(typing.system_mut());
    release(caller, typing, status)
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

fn reading(typing: &mut Typing, file: Handle, pages: u32, first: bool) -> Result<(), Problem> {
    let input = match Input::new(typing.system_mut(), file, None, pages) {
        Ok(i) => i,
        Err(e) => return Err(crate::tys::window(e)),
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

fn reading_constants(typing: &mut Typing, file: Handle, pages: u32) -> Result<bool, Problem> {
    let input = match Input::new(typing.system_mut(), file, None, pages) {
        Ok(i) => i,
        Err(e) => return Err(crate::tys::window(e)),
    };
    let mut reader = Reader::new(input, 0, Limits::new());
    let result = typing.first_constants(&mut reader);
    reader.input.finish();
    result
}

fn release(caller: &mut System, typing: Typing, status: i32) -> i32 {
    let system = typing.finish_all();
    restore(caller, system, status)
}

fn restore(caller: &mut System, system: System, status: i32) -> i32 {
    *caller = system;
    status
}

fn stem(path: &[u8]) -> &[u8] {
    let name = cap_common::text::path::basename(path);
    if name.len() > 3 && name.ends_with(b".rs") {
        return &name[..name.len() - 3];
    }
    name
}
