// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err, clippy::large_enum_variant)]
#![allow(
    clippy::manual_unwrap_or,
    clippy::manual_unwrap_or_default,
    clippy::manual_map
)]

use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::problem::Problem;
use crate::query::{Query, STATEMENT};

static FLAGS: [Flag; 7] = [
    Flag::new(
        b"--manifest",
        Takes::Value,
        b"FILE",
        b"load whole-tree <stem>.facts beside a .build.lisp manifest",
    ),
    Flag::new(
        b"--source",
        Takes::Value,
        b"FILE",
        b"a LISP source to query and edit (repeatable)",
    ),
    Flag::new(
        b"--fix",
        Takes::Value,
        b"FILE",
        b"apply the fixes in a file of LISP diagnostics",
    ),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"after edits, write the sources' new facts to FILE",
    ),
    Flag::new(
        b"--dry-run",
        Takes::Nothing,
        b"",
        b"print the rows an edit would change, and change nothing",
    ),
    Flag::new(b"FACTS", Takes::Position, b"", b"fact stream files"),
    Flag::new(
        b"STATEMENT",
        Takes::Position,
        b"",
        b"statements, each starting with `(`",
    ),
];

const LIST: usize = 16;
const PATH: usize = 1024;

struct Paths {
    paths: [[u8; PATH]; LIST],
    lengths: [usize; LIST],
    count: usize,
}

impl Paths {
    fn new() -> Paths {
        Paths {
            paths: [[0; PATH]; LIST],
            lengths: [0; LIST],
            count: 0,
        }
    }

    fn add(&mut self, path: &[u8]) -> bool {
        if self.count == LIST || path.len() > PATH {
            return false;
        }
        self.paths[self.count][..path.len()].copy_from_slice(path);
        self.lengths[self.count] = path.len();
        self.count += 1;
        true
    }

    fn get(&self, i: usize) -> &[u8] {
        &self.paths[i][..self.lengths[i]]
    }
}

fn starts_statement(text: &[u8]) -> bool {
    let mut i = 0;
    while i < text.len() && (text[i] == b' ' || text[i] == b'\n' || text[i] == b'\t') {
        i += 1;
    }
    i < text.len() && text[i] == b'('
}

fn position(text: &[u8], offset: u64) -> Position {
    let mut p = Position::new();
    let mut i = 0;
    while (i as u64) < offset && i < text.len() {
        p = p.next(text[i]);
        i += 1;
    }
    p
}

pub fn run(system: &mut System) -> i32 {
    let mut arguments = Arguments::new(
        b"cap-query",
        b"Query and edit code as facts (specification section 12).",
        &FLAGS,
    );
    let mut common = Common::new();
    let mut facts = Paths::new();
    let mut manifests = Paths::new();
    let mut sources = Paths::new();
    let mut fixes = Paths::new();
    let mut out_facts = [0u8; PATH];
    let mut out_facts_length = 0;
    let mut statements = [0u8; STATEMENT];
    let mut statements_length = 0;
    let mut dry_run = false;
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
        let v = arguments.value();
        let ok = if arguments.is(b"--manifest") {
            manifests.add(v)
        } else if arguments.is(b"--source") {
            sources.add(v)
        } else if arguments.is(b"--fix") {
            fixes.add(v)
        } else if arguments.is(b"--facts") {
            if v.len() > PATH {
                false
            } else {
                out_facts[..v.len()].copy_from_slice(v);
                out_facts_length = v.len();
                true
            }
        } else if arguments.is(b"--dry-run") {
            dry_run = true;
            true
        } else if starts_statement(v) {
            if statements_length + v.len() + 1 > STATEMENT {
                false
            } else {
                statements[statements_length..statements_length + v.len()].copy_from_slice(v);
                statements_length += v.len();
                statements[statements_length] = b'\n';
                statements_length += 1;
                true
            }
        } else {
            facts.add(v)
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
    let mut query = match Query::new(system, &directory[..dn]) {
        Ok(q) => q,
        Err(p) => {
            report(system, &mut reporter, &codes, &p, None, b"");
            return 1;
        }
    };
    query.dry_run = dry_run;
    let mut output = match Output::new(system, File::OUTPUT, 4) {
        Ok(o) => o,
        Err(_) => return 1,
    };
    let result = execute(
        system,
        &mut query,
        &manifests,
        &facts,
        &sources,
        &fixes,
        &statements[..statements_length],
        &out_facts[..out_facts_length],
        &mut output,
    );
    let _ = output.finish(system);
    let status = match result {
        Ok(()) => 0,
        Err(p) => {
            let path_unit = match p.source {
                Some(s) => Some(s.0),
                None => None,
            };
            let mut path = [0u8; PATH];
            let mut pl = 0;
            if let Some(u) = path_unit
                && u < query.sources.count
            {
                let s = query.sources.path(u);
                pl = s.len();
                path[..pl].copy_from_slice(s);
            }
            let file = if pl > 0 { Some(&path[..pl]) } else { None };
            report(
                system,
                &mut reporter,
                &codes,
                &p,
                file,
                &statements[..statements_length],
            );
            1
        }
    };
    query.finish(system);
    status
}

fn manifest_facts_path(manifest: &[u8], out: &mut [u8; PATH]) -> usize {
    let suffix = b".build.lisp";
    let stem = if manifest.len() >= suffix.len()
        && &manifest[manifest.len() - suffix.len()..] == suffix
    {
        &manifest[..manifest.len() - suffix.len()]
    } else {
        manifest
    };
    let ext = b".facts";
    if stem.len() + ext.len() > PATH {
        return 0;
    }
    out[..stem.len()].copy_from_slice(stem);
    out[stem.len()..stem.len() + ext.len()].copy_from_slice(ext);
    stem.len() + ext.len()
}

#[allow(clippy::too_many_arguments)]
fn execute(
    system: &mut System,
    query: &mut Query,
    manifests: &Paths,
    facts: &Paths,
    sources: &Paths,
    fixes: &Paths,
    statements: &[u8],
    out_facts: &[u8],
    output: &mut Output,
) -> Result<(), Problem> {
    let mut i = 0;
    while i < manifests.count {
        let mut fpath = [0u8; PATH];
        let fn_len = manifest_facts_path(manifests.get(i), &mut fpath);
        if fn_len == 0 {
            return Err(Problem::new(b"C006", &[b"manifest facts path too long"]));
        }
        query.facts.read(system, &fpath[..fn_len])?;
        i += 1;
    }
    i = 0;
    while i < facts.count {
        query.facts.read(system, facts.get(i))?;
        i += 1;
    }
    i = 0;
    while i < sources.count {
        query
            .sources
            .load(system, &mut query.facts, sources.get(i))?;
        i += 1;
    }
    i = 0;
    while i < fixes.count {
        query.fixes(system, fixes.get(i))?;
        i += 1;
    }
    if !statements.is_empty() {
        query.run(system, statements, output)?;
    }
    if !query.dry_run {
        query.apply_all(system)?;
        if !out_facts.is_empty() {
            query.write_facts(system, out_facts)?;
        }
    }
    Ok(())
}

fn report(
    system: &mut System,
    reporter: &mut Reporter,
    codes: &Codes,
    p: &Problem,
    file: Option<&[u8]>,
    statements: &[u8],
) {
    let d = match (file, p.source, p.at) {
        (Some(f), Some((_, at, length)), _) => {
            Diagnostic::new(codes, Severity::Error, p.code, f, Span::new(0, at, length))
        }
        (_, _, Some((offset, length))) => Diagnostic::new(
            codes,
            Severity::Error,
            p.code,
            b"<statement>",
            Span::new(0, position(statements, offset), length),
        ),
        _ => Diagnostic::bare(codes, Severity::Error, p.code),
    };
    if let Some(mut d) = d {
        d.detail(p.text());
        let mut line = [0u8; 256];
        let n = match p.at {
            Some((offset, _)) if file.is_none() => source_line(statements, offset, &mut line),
            _ => 0,
        };
        reporter.report(system, &d, &line[..n]);
    }
}

fn source_line(text: &[u8], offset: u64, out: &mut [u8; 256]) -> usize {
    let mut start = offset as usize;
    if start > text.len() {
        start = text.len();
    }
    while start > 0 && text[start - 1] != b'\n' {
        start -= 1;
    }
    let mut n = 0;
    while start + n < text.len() && text[start + n] != b'\n' && n < 256 {
        out[n] = text[start + n];
        n += 1;
    }
    n
}
