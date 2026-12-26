// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::buffer::Buffer;
use crate::cpp::state::WARNINGS;
use crate::error::Error;
use crate::lex::kind::Kind;
use crate::options::{Options, PATH};
use crate::parse::parser::Parser;
use crate::parse::scope::Scope;
use crate::preprocess::origins::Origins;
use crate::preprocess::predefined::Predefined;
use crate::preprocess::preprocessor::Preprocessor;
use cap_common::facts::writer::Writer;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::output::Output;

pub struct Outcome {
    pub error: Option<Error>,
    pub file: [u8; PATH],
    pub file_length: usize,
    pub macro_name: [u8; 128],
    pub macro_length: usize,
    pub defined: u32,
    pub used: u32,
    pub warnings: [Error; WARNINGS],
    pub warning_files: [[u8; 256]; WARNINGS],
    pub warning_file_lengths: [usize; WARNINGS],
    pub warning_count: usize,
    pub warnings_dropped: usize,
    pub writer: Option<Writer>,
}

impl Outcome {
    fn new() -> Outcome {
        Outcome {
            error: None,
            file: [0; PATH],
            file_length: 0,
            macro_name: [0; 128],
            macro_length: 0,
            defined: 0,
            used: 0,
            warnings: [Error::new(b"W017", &[]); WARNINGS],
            warning_files: [[0; 256]; WARNINGS],
            warning_file_lengths: [0; WARNINGS],
            warning_count: 0,
            warnings_dropped: 0,
            writer: None,
        }
    }
}

fn module_name(path: &[u8], out: &mut [u8; 128]) -> usize {
    if path == b"<stdin>" {
        out[..5].copy_from_slice(b"stdin");
        return 5;
    }
    let mut start = path.len();
    while start > 0 && path[start - 1] != b'/' {
        start -= 1;
    }
    let mut end = path.len();
    let mut i = start;
    while i < path.len() {
        if path[i] == b'.' {
            end = i;
        }
        i += 1;
    }
    if end <= start {
        end = path.len();
    }
    let mut n = 0;
    i = start;
    while i < end && n < out.len() {
        let c = path[i];
        out[n] = if c.is_ascii_alphanumeric() || c == b'_' || c == b'-' {
            c
        } else {
            b'-'
        };
        n += 1;
        i += 1;
    }
    if n == 0 {
        out[..5].copy_from_slice(b"stdin");
        n = 5;
    } else if out[0].is_ascii_digit()
        || out[0] == b'-'
        || &out[..n] == b"true"
        || &out[..n] == b"false"
        || &out[..n] == b"nil"
    {
        let len = if n < out.len() { n } else { out.len() - 1 };
        let mut k = len;
        while k > 0 {
            out[k] = out[k - 1];
            k -= 1;
        }
        out[0] = b'_';
        n = len + 1;
    }
    n
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    system: &mut System,
    options: &Options,
    directory: &[u8],
    pages: u32,
    source: File,
    sink: File,
    facts: Option<File>,
    deps_out: Option<File>,
) -> Outcome {
    let mut outcome = Outcome::new();
    let mut pp: Option<Preprocessor> = None;
    let result = run_pass(
        system,
        options,
        directory,
        pages,
        source,
        sink,
        facts,
        deps_out,
        &mut pp,
        &mut outcome,
    );
    if let Some(p) = &mut pp {
        let mut i = 0;
        while i < outcome.warning_count {
            let file = outcome.warnings[i].file;
            if file > 0
                && let Ok(n) = p.spelling(system, file - 1, &mut outcome.warning_files[i])
            {
                outcome.warning_file_lengths[i] = if n > 256 { 256 } else { n };
            }
            i += 1;
        }
    }
    if let Err(e) = result {
        if let Some(p) = &mut pp {
            if e.file > 0
                && let Ok(n) = p.spelling(system, e.file - 1, &mut outcome.file)
            {
                outcome.file_length = if n > PATH { PATH } else { n };
            }
            if e.expansion > 0
                && let Ok(Some((name, _, defined, used))) = p.origins.kept(system, e.expansion)
                && let Ok(n) = p.spelling(system, name, &mut outcome.macro_name)
            {
                outcome.macro_length = if n > 128 { 128 } else { n };
                outcome.defined = defined;
                outcome.used = used;
            }
        }
        outcome.error = Some(e);
    }
    if let Some(p) = &mut pp {
        if options.pass == crate::options::Pass::Import {
            outcome.writer = p.origins.writer.take();
        }
        if let Err(e) = p.origins.finish(system)
            && outcome.error.is_none()
        {
            outcome.error = Some(e);
        }
        p.finish(system);
    }
    outcome
}

#[allow(clippy::too_many_arguments)]
fn run_pass(
    system: &mut System,
    options: &Options,
    directory: &[u8],
    pages: u32,
    source: File,
    sink: File,
    facts: Option<File>,
    deps_out: Option<File>,
    slot: &mut Option<Preprocessor>,
    outcome: &mut Outcome,
) -> Result<(), Error> {
    let writer = match facts {
        Some(f) => {
            let output = match Output::new(system, f, pages) {
                Ok(o) => o,
                Err(e) => return Err(Error::window(e)),
            };
            match Writer::new(system, directory, output) {
                Ok(w) => Some(w),
                Err(e) => return Err(Error::facts(e)),
            }
        }
        None => None,
    };
    let deps = match deps_out {
        Some(f) => match Output::new(system, f, pages) {
            Ok(o) => Some(o),
            Err(e) => return Err(Error::window(e)),
        },
        None => None,
    };
    let origins = Origins::new(system, directory, pages, writer, deps, options.unit)?;
    *slot = Some(Preprocessor::new(
        system,
        directory,
        pages,
        options.dialect,
        origins,
    )?);
    let pp = match slot {
        Some(p) => p,
        None => return Ok(()),
    };
    pp.includes.keep_comments = options.keep_comments || !options.preprocess_only;
    {
        let input = &options.input[..options.input_length];
        pp.assembly = options.assembler || input.ends_with(b".S") || input.ends_with(b".sx");
        pp.includes.assembly = pp.assembly;
    }
    let mut at = 0;
    while at < options.includes_length {
        let mut end = at;
        while options.includes[end] != 0 {
            end += 1;
        }
        if !pp.includes.directory(&options.includes[at..end]) {
            return Err(Error::new(b"R010", &[b"too many -I folders"]));
        }
        at = end + 1;
    }
    let name: &[u8] = if options.input_length > 0 {
        &options.input[..options.input_length]
    } else {
        b"<stdin>"
    };
    pp.enter(system, name, Some(source))?;
    let mut ends = [0usize; 64];
    let mut count = 0;
    let mut at = 0;
    while at < options.first_length && count < ends.len() {
        while options.first[at] != 0 {
            at += 1;
        }
        ends[count] = at;
        count += 1;
        at += 1;
    }
    while count > 0 {
        count -= 1;
        let end = ends[count];
        let mut start = end;
        while start > 0 && options.first[start - 1] != 0 {
            start -= 1;
        }
        let given = &options.first[start..end];
        let mut found = [0u8; crate::preprocess::includes::PATH];
        let n = match pp
            .includes
            .find(system, &mut pp.names, given, false, 0, &mut found)?
        {
            Some((n, _)) => n,
            None => {
                if given.len() < found.len() {
                    found[..given.len()].copy_from_slice(given);
                }
                given.len()
            }
        };
        let path = &found[..if n > found.len() { found.len() } else { n }];
        if !pp.enter(system, path, None)? {
            return Err(Error::new(
                b"X007",
                &[b"-include ", given, b": no such file"],
            ));
        }
    }
    let switches = crate::preprocess::predefined::Switches {
        short_wchar: options.short_wchar,
        signed_char: options.signed_char,
    };
    pp.has_conditions = Some(crate::preprocess::predefined::Conditions::new(
        options.dialect,
        &options.target,
        switches,
    ));
    let mut predefined = Predefined::new();
    if !options.undef {
        predefined.standard(
            options.dialect,
            &options.target,
            &options.gcc[..options.gcc_length],
            &options.clang[..options.clang_length],
            switches,
        );
    }
    let input = &options.input[..options.input_length];
    if !options.undef && (options.assembler || input.ends_with(b".S") || input.ends_with(b".sx")) {
        predefined.put(&[b"#define __ASSEMBLER__ 1\n"]);
    }
    predefined.put(&[&options.defines[..options.defines_length]]);
    if predefined.overflow {
        return Err(Error::new(
            b"R010",
            &[b"the predefined macros are too long"],
        ));
    }
    let temporary = match system.open(directory, Access::Temporary) {
        Ok(f) => f,
        Err(e) => return Err(Error::window(cap_common::window::error::Error::System(e))),
    };
    if let Err(e) = system.write(temporary, &predefined.text[..predefined.length]) {
        return Err(Error::window(cap_common::window::error::Error::System(e)));
    }
    if let Err(e) = system.seek(temporary, 0) {
        return Err(Error::window(cap_common::window::error::Error::System(e)));
    }
    let base = pp.base;
    pp.enter(system, b"<built-in>", Some(temporary))?;
    pp.base = base;
    let mut out = match Output::new(system, sink, pages) {
        Ok(o) => o,
        Err(e) => return Err(Error::window(e)),
    };
    if options.preprocess_only {
        let result = if options.dump_macros {
            dump(system, pp, &mut out)
        } else {
            preprocess(system, pp, &mut out)
        };
        if let Err(e) = out.finish(system)
            && result.is_ok()
        {
            return Err(Error::window(e));
        }
        return result;
    }
    let p = match slot.take() {
        Some(p) => p,
        None => return Ok(()),
    };
    let statement = Buffer::new(system, directory, pages)?;
    let hoisted = Buffer::new(system, directory, pages)?;
    let scope = Scope::new(system, directory, pages)?;
    let long64 = crate::typing::pass::target(&options.target, false, false).long == 8;
    let mut parser = Parser::new(p, statement, hoisted, out, scope, long64);
    let result = match parser.dialect.cpp {
        true => match parser.cpp.open(system, directory, pages) {
            Ok(()) => parse(
                system,
                &mut parser,
                name,
                &options.compartment[..options.compartment_length],
            ),
            Err(e) => Err(e),
        },
        false => parse(
            system,
            &mut parser,
            name,
            &options.compartment[..options.compartment_length],
        ),
    };
    outcome.warnings = parser.cpp.warnings;
    outcome.warning_count = parser.cpp.warning_count;
    outcome.warnings_dropped = parser.cpp.warnings_dropped;
    parser.cpp.finish(system);
    let finished = parser.sink.finish(system);
    parser.out.finish(system);
    parser.hoisted.finish(system);
    parser.scope.finish(system);
    *slot = Some(parser.pp);
    result?;
    match finished {
        Ok(_) => Ok(()),
        Err(e) => Err(Error::window(e)),
    }
}

fn parse(
    system: &mut System,
    parser: &mut Parser,
    name: &[u8],
    compartment: &[u8],
) -> Result<(), Error> {
    let n = parser.pp.intern(system, b"__builtin_va_list")?;
    parser.scope.bind(system, n, true)?;
    let mut module = [0u8; 128];
    let m = module_name(name, &mut module);
    parser.write(system, b"(ns ")?;
    parser.write(system, &module[..m])?;
    if parser.dialect.cpp {
        let n = parser.pp.intern(system, b"bool")?;
        parser.scope.bind(system, n, true)?;
        let n = parser.pp.intern(system, b"std")?;
        parser.scope.bind(system, n, true)?;
        let characters: [&[u8]; 4] = [b"wchar_t", b"char8_t", b"char16_t", b"char32_t"];
        let mut k = 0;
        while k < characters.len() {
            let n = parser.pp.intern(system, characters[k])?;
            parser.scope.bind(system, n, true)?;
            k += 1;
        }
        parser.write(system, b" {:language :c++")?;
    } else {
        parser.write(system, b" {:language :c")?;
    }
    if !compartment.is_empty() {
        parser.write(system, b", :compartment \"")?;
        parser.write(system, compartment)?;
        parser.write(system, b"\"")?;
    }
    parser.write(system, b"})\n")?;
    parser.flush(system)?;
    parser.translation_unit(system)?;
    parser.flush(system)
}

fn dump(system: &mut System, pp: &mut Preprocessor, out: &mut Output) -> Result<(), Error> {
    loop {
        let t = pp.next(system)?;
        if t.kind == Kind::End {
            break;
        }
    }
    pp.dump_macros(system, out)
}

fn preprocess(system: &mut System, pp: &mut Preprocessor, out: &mut Output) -> Result<(), Error> {
    let mut line = 0u32;
    let mut file = 0u32;
    let mut started = false;
    let mut expanding = 0u64;
    loop {
        let t = pp.next(system)?;
        if t.kind == Kind::End {
            break;
        }
        let inside = expanding != 0 && pp.invocation == expanding;
        expanding = pp.invocation;
        let bytes = if !started {
            started = true;
            &b""[..]
        } else if inside {
            if t.space { &b" "[..] } else { &b""[..] }
        } else if t.file != file || (t.line != line && t.first) {
            &b"\n"[..]
        } else if t.space || t.line != line {
            &b" "[..]
        } else {
            &b""[..]
        };
        line = t.line;
        file = t.file;
        let mut kept = [0u8; crate::lex::lexer::KEPT];
        let kn = pp.includes.take_comments(&mut kept);
        if kn > 0 {
            let w = match out.write(system, bytes) {
                Ok(()) => out.write(system, &kept[..kn]),
                Err(e) => Err(e),
            };
            if let Err(e) = w {
                return Err(Error::window(e));
            }
        }
        let bytes = if kn > 0 { &b" "[..] } else { bytes };
        let w = match out.write(system, bytes) {
            Ok(()) => out.write(system, &pp.text[..t.length]),
            Err(e) => Err(e),
        };
        if let Err(e) = w {
            return Err(Error::window(e));
        }
    }
    if started && let Err(e) = out.write(system, b"\n") {
        return Err(Error::window(e));
    }
    Ok(())
}
