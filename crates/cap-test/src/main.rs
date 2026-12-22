// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err, clippy::large_enum_variant)]
#![allow(
    clippy::manual_unwrap_or,
    clippy::manual_unwrap_or_default,
    clippy::manual_map
)]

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

use cap_query::problem::Problem;

use cap_test::coverage::check;
use cap_test::generator::Generator;

static FLAGS: [Flag; 4] = [
    Flag::new(
        b"--release",
        Takes::Nothing,
        b"",
        b"acid: run cap-opt before cap-lisp emit, as cap build --release does",
    ),
    Flag::new(
        b"--root",
        Takes::Value,
        b"DIR",
        b"the directory paths in coverage files are relative to (default .)",
    ),
    Flag::new(
        b"COMMAND",
        Takes::Position,
        b"",
        b"generate, check, acid, runtime or tables",
    ),
    Flag::new(
        b"ARGUMENTS",
        Takes::Position,
        b"",
        b"generate: COVERAGE OUT; check: COVERAGE COVERS; acid: MANIFEST OUT; runtime: TABLES; tables: OUT",
    ),
];

const PATH: usize = 1024;
const WORDS: usize = 3;

struct Words {
    words: [[u8; PATH]; WORDS],
    lengths: [usize; WORDS],
    count: usize,
    release: bool,
}

impl Words {
    fn get(&self, i: usize) -> &[u8] {
        &self.words[i][..self.lengths[i]]
    }
}

type Command = fn(&mut System, &[u8], &[u8], &Words, &mut Output) -> Result<u8, Problem>;

static COMMANDS: [(&[u8], usize, Command); 5] = [
    (b"generate", 2, generate),
    (b"check", 2, run_check),
    (b"acid", 2, run_acid),
    (b"runtime", 1, run_runtime),
    (b"tables", 1, run_tables),
];

fn run_tables(
    system: &mut System,
    root: &[u8],
    directory: &[u8],
    words: &Words,
    _out: &mut Output,
) -> Result<u8, Problem> {
    cap_test::tables::tables(system, root, directory, words.get(1))
}

fn run_runtime(
    system: &mut System,
    _root: &[u8],
    _directory: &[u8],
    words: &Words,
    _out: &mut Output,
) -> Result<u8, Problem> {
    cap_test::runtime::runtime(system, words.get(1))
}

fn run_acid(
    system: &mut System,
    root: &[u8],
    directory: &[u8],
    words: &Words,
    out: &mut Output,
) -> Result<u8, Problem> {
    cap_test::acid::acid(
        system,
        root,
        directory,
        words.get(1),
        words.get(2),
        words.release,
        out,
    )
}

fn generate(
    system: &mut System,
    root: &[u8],
    directory: &[u8],
    words: &Words,
    _out: &mut Output,
) -> Result<u8, Problem> {
    let mut g = Generator::new(system, root, directory)?;
    let result = g.run(system, words.get(1), Some(words.get(2)));
    g.finish(system);
    result?;
    Ok(0)
}

fn run_check(
    system: &mut System,
    root: &[u8],
    directory: &[u8],
    words: &Words,
    out: &mut Output,
) -> Result<u8, Problem> {
    let missing = check(system, root, words.get(1), words.get(2), directory, out)?;
    Ok(if missing > 0 { 1 } else { 0 })
}

fn main() {
    let mut system = System::new();
    let mut arguments = Arguments::new(
        b"cap-test",
        b"Generate tests from data and check coverage (design D21).",
        &FLAGS,
    );
    let mut common = Common::new();
    let mut root = [0u8; PATH];
    root[0] = b'.';
    let mut root_length = 1;
    let mut words = Words {
        words: [[0; PATH]; WORDS],
        lengths: [0; WORDS],
        count: 0,
        release: false,
    };
    let mut usage: Option<&'static [u8]> = None;
    let mut detail = [0u8; 256];
    let mut detail_length = 0;
    loop {
        match arguments.next(&mut system) {
            Ok(false) => break,
            Ok(true) => {}
            Err(code) => {
                usage = Some(code);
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
        let ok = if v.len() > PATH {
            false
        } else if arguments.is(b"--release") {
            words.release = true;
            true
        } else if arguments.is(b"--root") {
            root[..v.len()].copy_from_slice(v);
            root_length = v.len();
            true
        } else if words.count < WORDS {
            words.words[words.count][..v.len()].copy_from_slice(v);
            words.lengths[words.count] = v.len();
            words.count += 1;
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
    let codes = match Codes::new(&mut system, &directory[..dn]) {
        Ok(c) => c,
        Err(_) => system.exit(2),
    };
    let mut reporter = Reporter::new(&mut system, File::ERROR, common.format, common.color);
    if common.help {
        arguments.help(&mut system, File::OUTPUT);
        system.exit(0);
    }
    if common.version {
        arguments.version(&mut system, File::OUTPUT);
        system.exit(0);
    }
    if common.help_lisp {
        arguments.help_lisp(&mut system, File::OUTPUT);
        system.exit(0);
    }
    let mut command: Option<Command> = None;
    if usage.is_none() {
        let mut i = 0;
        while i < COMMANDS.len() {
            if words.count > 0 && words.get(0) == COMMANDS[i].0 {
                if words.count == COMMANDS[i].1 + 1 {
                    command = Some(COMMANDS[i].2);
                } else {
                    usage = Some(b"C002");
                }
            }
            i += 1;
        }
        if command.is_none() && usage.is_none() {
            usage = Some(b"C002");
            if words.count > 0 {
                let w = words.get(0);
                let n = if w.len() > 256 { 256 } else { w.len() };
                detail[..n].copy_from_slice(&w[..n]);
                detail_length = n;
            }
        }
    }
    if let Some(code) = usage {
        if let Some(mut d) = Diagnostic::bare(&codes, Severity::Error, code) {
            d.detail(&detail[..detail_length]);
            reporter.report(&mut system, &d, b"");
        }
        system.exit(2);
    }
    let mut output = match Output::new(&mut system, File::OUTPUT, 4) {
        Ok(o) => o,
        Err(_) => system.exit(1),
    };
    let result = match command {
        Some(c) => c(
            &mut system,
            &root[..root_length],
            &directory[..dn],
            &words,
            &mut output,
        ),
        None => Ok(2),
    };
    let _ = output.finish(&mut system);
    let status = match result {
        Ok(s) => s as i32,
        Err(p) => {
            if let Some(mut d) = Diagnostic::bare(&codes, Severity::Error, p.code) {
                d.detail(p.text());
                reporter.report(&mut system, &d, b"");
            }
            1
        }
    };
    system.exit(status);
}
