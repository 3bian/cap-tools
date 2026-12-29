// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::writer::Writer;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::color::Color;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::format::Format;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_infer::pass::Infer;

use crate::error::Error;
use crate::options::Options;
use crate::typing::pass::{rewindable, run, target};

use super::state::{Flags, Place};

pub(crate) struct Context<'a> {
    pub options: &'a Options,
    pub directory: &'a [u8],
    pub pages: u32,
    pub codes: &'a Codes,
    pub format: Format,
    pub color: Color,
    pub quiet: bool,
}

pub(crate) fn export(
    system: &mut System,
    c: &Context,
    reporter: &mut Reporter,
    source: File,
    sink: File,
    facts: Option<File>,
) -> i32 {
    let input = match rewindable(system, source, c.directory) {
        Ok(f) => f,
        Err(e) => {
            report(system, c, reporter, &e, None);
            return 1;
        }
    };
    let t = target(
        &c.options.target,
        c.options.signed_char,
        c.options.short_wchar,
    );
    let unit = c.options.unit;
    let path: &[u8] = if c.options.input_length > 0 {
        &c.options.input[..c.options.input_length]
    } else {
        b"<stdin>"
    };
    match crate::export::pass::run(
        system,
        c.directory,
        c.pages,
        input,
        sink,
        t.long,
        facts,
        unit,
        path,
    ) {
        Ok(()) => 0,
        Err(e) => {
            report(system, c, reporter, &e, None);
            1
        }
    }
}

pub(crate) fn import(
    system: &mut System,
    c: &Context,
    reporter: &mut Reporter,
    parsed: File,
    sink: File,
    writer: &mut Option<Writer>,
) -> i32 {
    let typed = match system.open(c.directory, Access::Temporary) {
        Ok(f) => f,
        Err(_) => {
            report(
                system,
                c,
                reporter,
                &Error::new(b"C006", &[b"cannot make the temporary file between passes"]),
                None,
            );
            return 1;
        }
    };
    let status = typing(system, c, reporter, parsed, typed);
    if status != 0 {
        return status;
    }
    let name: &[u8] = if c.options.output_length > 0 {
        &c.options.output[..c.options.output_length]
    } else {
        b"<stdout>"
    };
    run_infer(
        system,
        c,
        reporter,
        typed,
        name,
        sink,
        writer,
        cap_common::facts::stage::base(cap_common::facts::stage::IMPORT_INFER),
    )
}

pub(crate) fn infer(
    system: &mut System,
    c: &Context,
    reporter: &mut Reporter,
    source: File,
    name: &[u8],
    sink: File,
) -> i32 {
    run_infer(system, c, reporter, source, name, sink, &mut None, 0)
}

fn report(
    system: &mut System,
    c: &Context,
    reporter: &mut Reporter,
    e: &Error,
    place: Option<Place>,
) {
    let mut file = [0u8; 1024];
    let mut n = 0;
    let mut span = Span::new(0, Position::new(), 0);
    if let Some(p) = place
        && p.line > 0
        && e.line > 0
    {
        file[..p.file_length].copy_from_slice(&p.file[..p.file_length]);
        n = p.file_length;
        span = Span::new(
            0,
            Position {
                offset: 0,
                line: e.line,
                column: e.column,
            },
            0,
        );
    }
    match Diagnostic::new(c.codes, Severity::Error, e.code, &file[..n], span) {
        Some(mut d) => {
            d.detail(e.text());
            reporter.report(system, &d, b"");
        }
        None => reporter.bare(system, c.codes, b"C006", e.text()),
    }
}

fn run_infer(
    system: &mut System,
    c: &Context,
    reporter: &mut Reporter,
    source: File,
    name: &[u8],
    sink: File,
    writer: &mut Option<Writer>,
    node_base: u64,
) -> i32 {
    let input = match rewindable(system, source, c.directory) {
        Ok(f) => f,
        Err(e) => {
            report(system, c, reporter, &e, None);
            return 1;
        }
    };
    let mut o = cap_infer::options::Options::new();
    o.ignore = c.options.infer.ignore;
    o.strict_safety = c.options.infer.strict_safety;
    o.defer_cross_tu_warnings = c.options.infer.defer_cross_tu_warnings;
    o.contracts = c.options.infer.contracts;
    o.contract_count = c.options.infer.contract_count;
    o.emit_signatures = c.options.infer.emit_signatures;
    o.unit = c.options.unit;
    o.node_base = node_base;
    o.format = c.format;
    o.color = c.color;
    o.pointer_bytes = target(&c.options.target, false, false).pointer;
    o.address_bytes = target(&c.options.target, false, false).long;
    o.checks = cap_infer::safety::Checks::from_target(&c.options.target);
    o.enforcement = Some(cap_infer::safety::Enforcement::from_target(
        &c.options.target,
    ));
    if let Some(p) = cap_infer::options::Path::from(c.directory) {
        o.directory = p;
    }
    if c.options.facts_length > 0
        && let Some(p) = cap_infer::options::Path::from(&c.options.facts[..c.options.facts_length])
    {
        o.facts = p;
    }
    o.source = Some(input);
    o.map_locations = true;
    o.quiet = c.quiet;
    let mut infer = match Infer::new(system, &o) {
        Ok(i) => i,
        Err(_) => {
            report(
                system,
                c,
                reporter,
                &Error::new(b"C006", &[b"cannot make the inference tables"]),
                None,
            );
            return 1;
        }
    };
    infer.writer = writer.take();
    let outcome = infer.run(system, &o, name, sink, File::ERROR);
    *writer = infer.writer.take();
    infer.finish(system);
    outcome.status
}

pub(crate) fn typing(
    system: &mut System,
    c: &Context,
    reporter: &mut Reporter,
    source: File,
    sink: File,
) -> i32 {
    let input = match rewindable(system, source, c.directory) {
        Ok(f) => f,
        Err(e) => {
            report(system, c, reporter, &e, None);
            return 1;
        }
    };
    let flags = Flags {
        wrapv: c.options.wrapv,
        strict_aliasing: c.options.strict_aliasing,
        prune_headers: c.options.prune_headers,
    };
    let t = target(
        &c.options.target,
        c.options.signed_char,
        c.options.short_wchar,
    );
    let main: &[u8] = if c.options.pass == crate::options::Pass::Import {
        let input = &c.options.input[..c.options.input_length];
        if input.is_empty() || input == b"-" {
            b"<stdin>"
        } else {
            input
        }
    } else {
        b""
    };
    let mut notes = [super::state::Note::NEW; super::state::NOTES];
    let (r, place, count) = run(
        system,
        c.directory,
        c.pages,
        input,
        sink,
        t,
        flags,
        main,
        &mut notes,
    );
    let defer_header_w017 =
        c.options.infer.defer_cross_tu_warnings && !c.options.infer.strict_safety;
    let mut ni = 0;
    while ni < count {
        let n = &notes[ni];
        let note_file = &n.file[..n.file_length];
        let suppress = defer_header_w017
            && !main.is_empty()
            && !note_file.is_empty()
            && note_file != main;
        if !suppress {
            let span = Span::new(
                0,
                Position {
                    offset: 0,
                    line: n.line,
                    column: n.column,
                },
                0,
            );
            if let Some(mut d) =
                Diagnostic::new(c.codes, Severity::Warning, b"W017", note_file, span)
            {
                d.detail(&n.text[..n.text_length]);
                reporter.report(system, &d, b"");
            }
        }
        ni += 1;
    }
    match r {
        Ok(()) => 0,
        Err(e) => {
            report(system, c, reporter, &e, place);
            1
        }
    }
}
