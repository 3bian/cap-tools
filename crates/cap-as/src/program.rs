// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err)]
#![allow(clippy::manual_unwrap_or_default, clippy::manual_unwrap_or)]

use cap_common::facts::writer::Writer;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::{Common, UNIT_FLAG, parse_unit};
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
use cap_common::text::path::dirname;
use cap_common::text::words::copy;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common::window::page::SIZE;
use cap_common_riscv::flavour::{Flavour, RvyProfile};

use crate::assembler::{Assembler, PATH, Source};
use crate::facts::Facts;
use crate::fault::Fault;
use crate::syntax::gnu::Gnu;
use crate::syntax::reader::Reader;

static FLAGS: [Flag; 16] = [
    Flag::new(
        b"INPUT",
        Takes::Position,
        b"",
        b"assembly LISP to read (an object with --disassemble); standard input when omitted",
    ),
    Flag::new(b"-o", Takes::Value, b"FILE", b"write the output to FILE"),
    Flag::new(
        b"--disassemble",
        Takes::Nothing,
        b"",
        b"turn the object INPUT into assembly LISP",
    ),
    Flag::new(b"--gnu", Takes::Nothing, b"", b"read GNU assembler syntax"),
    Flag::new(
        b"--to-lisp",
        Takes::Nothing,
        b"",
        b"with --gnu: write the input as assembly LISP to -o, not an object",
    ),
    Flag::new(
        b"-I",
        Takes::Value,
        b"DIR",
        b"search DIR for `.include` files, after the input's own folder (with --gnu)",
    ),
    Flag::new(
        b"--relax",
        Takes::Nothing,
        b"",
        b"allow linker relaxation (R_RISCV_RELAX)",
    ),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"write the input's nodes and an insn fact per instruction to FILE",
    ),
    Flag::new(
        b"--rvy-profile",
        Takes::Value,
        b"PROFILE",
        b"RVY ISA/ABI profile version: rvy-0.9.10 (default) or rvy-1.0",
    ),
    Flag::new(
        b"--embed-lisp",
        Takes::Value,
        b"FILE",
        b"embed canonical CAP LISP and FormIndex summary into .cap.lisp section",
    ),
    UNIT_FLAG,
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
];

struct Options {
    input: [u8; PATH],
    input_length: usize,
    output: [u8; PATH],
    output_length: usize,
    disassemble: bool,
    gnu: bool,
    to_lisp: bool,
    relax: bool,
    facts: [u8; PATH],
    facts_length: usize,
    rvy_profile: RvyProfile,
    embed_lisp: [u8; PATH],
    embed_lisp_length: usize,
    unit: u64,
    search: [u8; SEARCH],
    search_length: usize,
}

const SEARCH: usize = 2048;

fn assemble(
    asm: &mut Assembler,
    src: &mut Source,
    reporter: &mut Reporter,
    codes: &Codes,
    o: &Options,
    input: Input,
    name: &[u8],
) -> i32 {
    if src.gnu_input {
        src.gnu.open(input);
        let mut folder = [0u8; PATH];
        let fl = copy(&mut folder, dirname(&o.input[..o.input_length]));
        if !src.gnu.search(&folder[..fl], &o.search[..o.search_length]) {
            reporter.bare(&mut asm.system, codes, b"C002", b"too many -I folders");
            return 1;
        }
    } else {
        let d = asm.directory;
        let dn = asm.directory_length;
        match Reader::new(&mut asm.system, &d[..dn], input) {
            Ok(r) => src.lisp = Some(r),
            Err(f) => {
                reporter.bare(&mut asm.system, codes, f.code(), f.text());
                return 1;
            }
        }
    }
    if o.to_lisp {
        return to_lisp(asm, src, reporter, codes, o, name);
    }
    let mut status = 0;
    if let Err(f) = asm.assemble(src) {
        asm.stage = crate::assembler::Pass::Encode;
        asm.fault(f);
    }
    let mut i = 0;
    while i < asm.fault_count {
        let f = asm.faults[i];
        located(asm, src, reporter, codes, name, &f);
        status = 1;
        i += 1;
    }
    if status != 0 {
        return status;
    }
    let sink = if o.output_length > 0 && &o.output[..o.output_length] != b"-" {
        match asm.system.open(&o.output[..o.output_length], Access::Write) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(
                    &mut asm.system,
                    codes,
                    b"C006",
                    &o.output[..o.output_length],
                );
                return 1;
            }
        }
    } else {
        File::OUTPUT
    };
    let mut output = match Output::new(&mut asm.system, sink, asm.pages) {
        Ok(out) => out,
        Err(_) => {
            reporter.bare(&mut asm.system, codes, b"C006", b"<output>");
            return 1;
        }
    };
    if let Err(f) = asm.write_object(&mut output) {
        reporter.bare(&mut asm.system, codes, f.code(), f.text());
        status = 1;
    }
    if output.finish(&mut asm.system).is_err() && status == 0 {
        reporter.bare(
            &mut asm.system,
            codes,
            b"C006",
            b"the output could not be written",
        );
        status = 1;
    }
    if sink != File::OUTPUT {
        asm.system.close(sink);
    }
    if let Some(mut f) = asm.facts.take() {
        let (length, hash) = match &src.lisp {
            Some(r) => (r.lisp.position.offset, r.lisp.digest.finish()),
            None => (0, 0),
        };
        if f.end(&mut asm.system, name, length, hash).is_err() && status == 0 {
            reporter.bare(
                &mut asm.system,
                codes,
                b"C006",
                b"the facts file could not be written",
            );
            status = 1;
        }
    }
    status
}

fn to_lisp(
    asm: &mut Assembler,
    src: &mut Source,
    reporter: &mut Reporter,
    codes: &Codes,
    o: &Options,
    name: &[u8],
) -> i32 {
    let sink = if o.output_length > 0 && &o.output[..o.output_length] != b"-" {
        match asm.system.open(&o.output[..o.output_length], Access::Write) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(
                    &mut asm.system,
                    codes,
                    b"C006",
                    &o.output[..o.output_length],
                );
                return 1;
            }
        }
    } else {
        File::OUTPUT
    };
    match Output::new(&mut asm.system, sink, asm.pages) {
        Ok(out) => asm.lisp_out = Some(out),
        Err(_) => {
            reporter.bare(&mut asm.system, codes, b"C006", b"<output>");
            return 1;
        }
    }
    let mut status = 0;
    if let Err(f) = asm.assemble(src) {
        asm.stage = crate::assembler::Pass::Encode;
        asm.fault(f);
    }
    let mut i = 0;
    while i < asm.fault_count {
        let f = asm.faults[i];
        located(asm, src, reporter, codes, name, &f);
        status = 1;
        i += 1;
    }
    if let Some(mut out) = asm.lisp_out.take()
        && out.finish(&mut asm.system).is_err()
        && status == 0
    {
        reporter.bare(
            &mut asm.system,
            codes,
            b"C006",
            b"the output could not be written",
        );
        status = 1;
    }
    if sink != File::OUTPUT {
        asm.system.close(sink);
    }
    status
}

fn disassemble(
    asm: &mut Assembler,
    reporter: &mut Reporter,
    codes: &Codes,
    o: &Options,
    input: Input,
) -> i32 {
    let sink = if o.output_length > 0 && &o.output[..o.output_length] != b"-" {
        match asm.system.open(&o.output[..o.output_length], Access::Write) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(
                    &mut asm.system,
                    codes,
                    b"C006",
                    &o.output[..o.output_length],
                );
                return 1;
            }
        }
    } else {
        File::OUTPUT
    };
    let mut output = match Output::new(&mut asm.system, sink, asm.pages) {
        Ok(out) => out,
        Err(_) => {
            reporter.bare(&mut asm.system, codes, b"C006", b"<output>");
            return 1;
        }
    };
    let mut status = 0;
    if let Err(f) = asm.disassemble(input, &mut output) {
        reporter.bare(&mut asm.system, codes, f.code(), f.text());
        status = 1;
    }
    if output.finish(&mut asm.system).is_err() && status == 0 {
        reporter.bare(
            &mut asm.system,
            codes,
            b"C006",
            b"the output could not be written",
        );
        status = 1;
    }
    if sink != File::OUTPUT {
        asm.system.close(sink);
    }
    status
}

fn located(
    asm: &mut Assembler,
    src: &mut Source,
    reporter: &mut Reporter,
    codes: &Codes,
    file: &[u8],
    f: &Fault,
) {
    if f.at.line == 0 {
        reporter.bare(&mut asm.system, codes, f.code(), f.text());
        return;
    }
    let span = Span::new(0, f.at, if f.length == 0 { 1 } else { f.length });
    let mut d = match Diagnostic::new(codes, Severity::Error, f.code(), file, span) {
        Some(d) => d,
        None => return,
    };
    d.detail(f.text());
    let mut line = [0u8; 256];
    let start = line_start(f.at);
    let n = match &mut src.lisp {
        Some(r) => match r
            .lisp
            .input
            .history(&mut asm.system, start, start + 256, &mut line)
        {
            Ok(n) => n,
            Err(_) => 0,
        },
        None => src.gnu.history(&mut asm.system, start, &mut line),
    };
    let mut end = 0;
    while end < n && line[end] != b'\n' {
        end += 1;
    }
    reporter.report(&mut asm.system, &d, &line[..end]);
}

fn line_start(at: Position) -> u64 {
    (at.offset + 1).saturating_sub(at.column as u64)
}

pub fn run(system: &mut System) -> i32 {
    let mut zero = [0u8; PATH];
    let zn = match system.arguments(0, &mut zero) {
        Some(n) => n,
        None => 0,
    };
    let named = Flavour::from_name(&zero[..zn]);
    let mut arguments = Arguments::new(
        b"cap-as",
        b"Assemble assembly LISP into an ELF object (specification section 9).",
        &FLAGS,
    );
    arguments.join(&[b"-I"]);
    let mut common = Common::new();
    let mut target = Target::new();
    let mut o = Options {
        input: [0; PATH],
        input_length: 0,
        output: [0; PATH],
        output_length: 0,
        disassemble: false,
        gnu: false,
        to_lisp: false,
        relax: false,
        facts: [0; PATH],
        facts_length: 0,
        rvy_profile: RvyProfile::DEFAULT,
        embed_lisp: [0; PATH],
        embed_lisp_length: 0,
        unit: 0,
        search: [0; SEARCH],
        search_length: 0,
    };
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
        let ok = if arguments.is(b"-I") {
            if v.is_empty() || o.search_length + v.len() + 1 > SEARCH {
                false
            } else {
                o.search[o.search_length..o.search_length + v.len()].copy_from_slice(v);
                o.search[o.search_length + v.len()] = b'\n';
                o.search_length += v.len() + 1;
                true
            }
        } else if arguments.is(b"-o") {
            if v.is_empty() || v.len() > PATH {
                false
            } else {
                o.output[..v.len()].copy_from_slice(v);
                o.output_length = v.len();
                true
            }
        } else if arguments.is(b"--disassemble") {
            o.disassemble = true;
            true
        } else if arguments.is(b"--gnu") {
            o.gnu = true;
            true
        } else if arguments.is(b"--to-lisp") {
            o.to_lisp = true;
            true
        } else if arguments.is(b"--relax") {
            o.relax = true;
            true
        } else if arguments.is(b"--facts") {
            if v.is_empty() || v.len() > PATH {
                false
            } else {
                o.facts[..v.len()].copy_from_slice(v);
                o.facts_length = v.len();
                true
            }
        } else if arguments.is(b"--rvy-profile") {
            match RvyProfile::parse(v) {
                Some(p) => {
                    o.rvy_profile = p;
                    true
                }
                None => {
                    usage = Some(b"C004");
                    let n = if v.len() > 256 { 256 } else { v.len() };
                    detail[..n].copy_from_slice(&v[..n]);
                    detail_length = n;
                    break;
                }
            }
        } else if arguments.is(b"--embed-lisp") {
            if v.is_empty() || v.len() > PATH {
                false
            } else {
                o.embed_lisp[..v.len()].copy_from_slice(v);
                o.embed_lisp_length = v.len();
                true
            }
        } else if arguments.is(b"--unit") {
            match parse_unit(v) {
                Some(n) => {
                    o.unit = n;
                    true
                }
                None => false,
            }
        } else if arguments.flag().is_none()
            && o.input_length == 0
            && !v.is_empty()
            && v.len() <= PATH
        {
            o.input[..v.len()].copy_from_slice(v);
            o.input_length = v.len();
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
    if let Some(f) = named {
        let extension: &[u8] = match f {
            Flavour::Y => b"y",
            Flavour::Cheriot => b"xcheriot",
            Flavour::Plain => b"",
        };
        if !extension.is_empty() && !target.add_extension(extension) {
            usage = Some(b"C002");
        }
    }
    if usage.is_none() && o.to_lisp && (!o.gnu || o.disassemble) {
        usage = Some(b"C002");
        let t: &[u8] = b"--to-lisp reads GNU text: give --gnu";
        detail[..t.len()].copy_from_slice(t);
        detail_length = t.len();
    }
    let mut directory = [0u8; PATH];
    let temp = common.temp_dir(b".");
    let dn = if temp.len() > PATH { PATH } else { temp.len() };
    directory[..dn].copy_from_slice(&temp[..dn]);
    let codes = match Codes::new(system, &directory[..dn]) {
        Ok(c) => c,
        Err(_) => return 2,
    };
    let mut reporter = Reporter::new(system, File::ERROR, common.format, common.color);
    if let Some(code) = usage {
        reporter.bare(system, &codes, code, &detail[..detail_length]);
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
    if let Err(p) = target.check(system, &directory[..dn]) {
        reporter.bare(system, &codes, p.code, p.text());
        return 2;
    }
    let flavour = if target.capabilities.y_hardware() {
        Flavour::Y
    } else if target.capabilities.cheriot_hardware() {
        Flavour::Cheriot
    } else {
        Flavour::Plain
    };
    let input_is_stdin = o.input_length == 0 || &o.input[..o.input_length] == b"-";
    let name: &[u8] = if !input_is_stdin {
        &o.input[..o.input_length]
    } else {
        b"<stdin>"
    };
    let source = if !input_is_stdin {
        match system.open(&o.input[..o.input_length], Access::Read) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(system, &codes, b"C006", name);
                return 1;
            }
        }
    } else {
        File::INPUT
    };
    let spill = match common.spill() {
        Some(path) if path == b"-" => match system.open(&directory[..dn], Access::Temporary) {
            Ok(f) => Some(f),
            Err(_) => {
                reporter.bare(system, &codes, b"C006", b"cannot make a temporary file");
                return 1;
            }
        },
        Some(path) => match system.open(path, Access::Both) {
            Ok(f) => Some(f),
            Err(_) => {
                reporter.bare(system, &codes, b"C006", path);
                return 1;
            }
        },
        None => None,
    };
    let seekable = system.seek(source, 0).is_ok();
    let pages = common.window_pages;
    let input = match Input::new(system, source, spill, pages) {
        Ok(i) => i,
        Err(_) => {
            reporter.bare(system, &codes, b"C006", name);
            return 1;
        }
    };
    let mut asm = match Assembler::new(system.take(), target, flavour, &directory[..dn], pages) {
        Ok(a) => a,
        Err((mut owned, f)) => {
            reporter.bare(&mut owned, &codes, f.code(), f.text());
            *system = owned;
            return 1;
        }
    };
    asm.relax_default = o.relax;
    asm.rvy_profile = o.rvy_profile;
    asm.embed_lisp[..o.embed_lisp_length].copy_from_slice(&o.embed_lisp[..o.embed_lisp_length]);
    asm.embed_lisp_length = o.embed_lisp_length;
    if o.facts_length > 0 && !o.disassemble {
        let path = &o.facts[..o.facts_length];
        let object: &[u8] = if o.output_length > 0 {
            &o.output[..o.output_length]
        } else {
            b"<stdout>"
        };
        let d = asm.directory;
        let dn = asm.directory_length;
        let facts = match asm.system.open(path, Access::Write) {
            Ok(f) => match Output::new(&mut asm.system, f, pages) {
                Ok(out) => match Writer::new(&mut asm.system, &d[..dn], out) {
                    Ok(w) => Some(Facts::new(w, o.unit, object)),
                    Err(_) => None,
                },
                Err(_) => None,
            },
            Err(_) => None,
        };
        if facts.is_none() {
            reporter.bare(&mut asm.system, &codes, b"C006", path);
            asm.finish();
            *system = asm.system;
            return 1;
        }
        asm.facts = facts;
    }
    let mut src = Source {
        lisp: None,
        gnu: Gnu::new(),
        gnu_input: o.gnu,
        replayable: seekable || spill.is_some(),
        window: pages as u64 * SIZE as u64,
    };
    let status = if o.disassemble {
        disassemble(&mut asm, &mut reporter, &codes, &o, input)
    } else {
        assemble(&mut asm, &mut src, &mut reporter, &codes, &o, input, name)
    };
    src.finish(&mut asm.system);
    if let Some(f) = spill {
        asm.system.close(f);
    }
    asm.finish();
    reporter.summary(&mut asm.system);
    *system = asm.system;
    status
}
