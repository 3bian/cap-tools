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
use cap_common::text::number::{decimal, parse_decimal};
use cap_common::window::output::Output;
use cap_query::problem::Problem;
use cap_test::cone::{ConeIndex, emit_affected};
use cap_test::coverage::check;
use cap_test::diff_fuzz::generate_lisp_program;
use cap_test::doc_anchor::DocAnchor;
use cap_test::ebnf::check_parser_coverage;
use cap_test::generator::Generator;
use cap_test::prop::{VerdictKind, replay_property, run_property};

static COMMANDS: [(&[u8], usize, Command); 5] = [
    (b"acid", 2, run_acid),
    (b"check", 2, run_check),
    (b"generate", 2, generate),
    (b"runtime", 1, run_runtime),
    (b"tables", 1, run_tables),
];
type Command = fn(&mut System, &[u8], &[u8], &Words, &mut Output) -> Result<u8, Problem>;
static FLAGS: [Flag; 11] = [
    Flag::new(
        b"--cache-dir",
        Takes::Value,
        b"DIR",
        b"opt-in content-addressed cone cache directory",
    ),
    Flag::new(
        b"--count",
        Takes::Value,
        b"K",
        b"number of generated programs/samples for prop or diff-fuzz",
    ),
    Flag::new(
        b"--crate",
        Takes::Value,
        b"NAME",
        b"docs: crate name under --root/crates/ to audit",
    ),
    Flag::new(
        b"--docs-root",
        Takes::Value,
        b"DIR",
        b"docs: root directory of mirrored external reference docs",
    ),
    Flag::new(
        b"--list",
        Takes::Value,
        b"SYMBOL",
        b"list tests and proofs transitively reaching SYMBOL across FILE...",
    ),
    Flag::new(
        b"--no-cache",
        Takes::Nothing,
        b"",
        b"ignore cached cone verdicts and recompute fresh",
    ),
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
        b"--seed",
        Takes::Value,
        b"N",
        b"deterministic PRNG seed for prop or diff-fuzz",
    ),
    Flag::new(
        b"COMMAND",
        Takes::Position,
        b"",
        b"acid, check, diff-fuzz, docs, ebnf, generate, list, prop, runtime or tables",
    ),
    Flag::new(
        b"ARGUMENTS",
        Takes::Position,
        b"",
        b"command arguments or FILE... inputs",
    ),
];
const PATH: usize = 1024;
const WORDS: usize = 32;

struct Words {
    words: [[u8; PATH]; WORDS],
    lengths: [usize; WORDS],
    count: usize,
    release: bool,
    list_sym: [u8; 64],
    list_sym_len: usize,
    cache_dir: [u8; PATH],
    cache_dir_len: usize,
    docs_root: [u8; PATH],
    docs_root_len: usize,
    crate_name: [u8; 64],
    crate_name_len: usize,
    no_cache: bool,
    seed: u64,
    samples: u32,
}

impl Words {
    fn get(&self, i: usize) -> &[u8] {
        &self.words[i][..self.lengths[i]]
    }
}

fn demo_prop(t: &mut cap_test::prop::Tape) -> bool {
    let a = t.draw_u32();
    let b = t.draw_u32();
    a.wrapping_add(b) == b.wrapping_add(a)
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
        list_sym: [0; 64],
        list_sym_len: 0,
        cache_dir: [0; PATH],
        cache_dir_len: 0,
        docs_root: [0; PATH],
        docs_root_len: 0,
        crate_name: [0; 64],
        crate_name_len: 0,
        no_cache: false,
        seed: 1,
        samples: 0,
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
        } else if arguments.is(b"--list") {
            let take = if v.len() > 64 { 64 } else { v.len() };
            words.list_sym[..take].copy_from_slice(&v[..take]);
            words.list_sym_len = take;
            take > 0
        } else if arguments.is(b"--cache-dir") {
            words.cache_dir[..v.len()].copy_from_slice(v);
            words.cache_dir_len = v.len();
            !v.is_empty()
        } else if arguments.is(b"--docs-root") {
            words.docs_root[..v.len()].copy_from_slice(v);
            words.docs_root_len = v.len();
            !v.is_empty()
        } else if arguments.is(b"--crate") {
            let take = if v.len() > 64 { 64 } else { v.len() };
            words.crate_name[..take].copy_from_slice(&v[..take]);
            words.crate_name_len = take;
            take > 0
        } else if arguments.is(b"--no-cache") {
            words.no_cache = true;
            true
        } else if arguments.is(b"--seed") {
            match parse_decimal(v, u64::MAX) {
                Some(n) => {
                    words.seed = n;
                    true
                }
                None => false,
            }
        } else if arguments.is(b"--count") {
            match parse_decimal(v, u32::MAX as u64) {
                Some(n) => {
                    words.samples = n as u32;
                    true
                }
                None => false,
            }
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
        if words.list_sym_len > 0 {
            if words.count > 0 {
                command = Some(run_list);
            } else {
                usage = Some(b"C002");
            }
        } else if words.count > 0 && words.get(0) == b"list" {
            if words.count >= 3 {
                command = Some(run_list);
            } else {
                usage = Some(b"C002");
            }
        } else if words.count > 0 && words.get(0) == b"prop" {
            command = Some(run_prop);
        } else if words.count > 0 && words.get(0) == b"diff-fuzz" {
            command = Some(run_diff_fuzz);
        } else if words.count > 0 && words.get(0) == b"ebnf" {
            if words.count >= 3 {
                command = Some(run_ebnf);
            } else {
                usage = Some(b"C002");
            }
        } else if words.count > 0 && words.get(0) == b"docs" {
            if (words.crate_name_len > 0 && words.docs_root_len > 0)
                || (words.docs_root_len > 0 && words.count >= 2)
                || (words.docs_root_len == 0 && words.count == 3)
            {
                command = Some(run_docs);
            } else {
                usage = Some(b"C002");
            }
        } else {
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

fn run_diff_fuzz(
    system: &mut System,
    _root: &[u8],
    _directory: &[u8],
    words: &Words,
    out: &mut Output,
) -> Result<u8, Problem> {
    let count = if words.samples == 0 { 4 } else { words.samples };
    let mut i = 0u32;
    while i < count {
        let s = words.seed.wrapping_add(i as u64);
        let prog = generate_lisp_program(s, 2);
        let _ = out.write(system, b";; diff-fuzz seed ");
        let mut nbuf = [0u8; 20];
        let nlen = decimal(s, &mut nbuf);
        let _ = out.write(system, &nbuf[..nlen]);
        let _ = out.write(system, b"\n");
        let _ = out.write(system, prog.slice());
        i += 1;
    }
    Ok(0)
}

fn run_docs(
    system: &mut System,
    root: &[u8],
    _directory: &[u8],
    words: &Words,
    out: &mut Output,
) -> Result<u8, Problem> {
    let mut anchor = DocAnchor::new();
    let docs_root = &words.docs_root[..words.docs_root_len];
    if words.crate_name_len > 0 {
        if docs_root.is_empty() {
            return Ok(2);
        }
        anchor.check_crate(
            system,
            root,
            &words.crate_name[..words.crate_name_len],
            docs_root,
            out,
        )?;
    } else if !docs_root.is_empty() {
        if words.count < 2 {
            return Ok(2);
        }
        let mut i = 1;
        while i < words.count {
            anchor.check_mirrored(system, words.get(i), docs_root, out)?;
            i += 1;
        }
    } else if words.count == 3 {
        anchor.check_pair(system, words.get(1), words.get(2), out)?;
    } else {
        return Ok(2);
    }
    anchor.emit_summary(system, out);
    Ok(if anchor.mismatches() > 0 { 1 } else { 0 })
}

fn run_ebnf(
    system: &mut System,
    _root: &[u8],
    _directory: &[u8],
    words: &Words,
    out: &mut Output,
) -> Result<u8, Problem> {
    if words.count < 3 {
        return Ok(2);
    }
    let mut parsers: [&[u8]; WORDS] = [b""; WORDS];
    let mut pcount = 0usize;
    let mut i = 2;
    while i < words.count && pcount < WORDS {
        parsers[pcount] = words.get(i);
        pcount += 1;
        i += 1;
    }
    let missing = check_parser_coverage(system, words.get(1), &parsers[..pcount], out)?;
    Ok(if missing > 0 { 1 } else { 0 })
}

fn run_list(
    system: &mut System,
    _root: &[u8],
    _directory: &[u8],
    words: &Words,
    out: &mut Output,
) -> Result<u8, Problem> {
    let mut index = ConeIndex::new();
    let (sym, start_idx) = if words.list_sym_len > 0 {
        (&words.list_sym[..words.list_sym_len], 0usize)
    } else if words.count >= 2 {
        (words.get(1), 2usize)
    } else {
        return Ok(2);
    };
    let mut i = start_idx;
    while i < words.count {
        let _ = index.index_file(system, words.get(i));
        i += 1;
    }
    let cache = &words.cache_dir[..words.cache_dir_len];
    let _ = emit_affected(system, &index, sym, cache, words.no_cache, out);
    Ok(0)
}

fn run_prop(
    system: &mut System,
    _root: &[u8],
    _directory: &[u8],
    words: &Words,
    out: &mut Output,
) -> Result<u8, Problem> {
    if words.count >= 2 && words.get(1).starts_with(b"bt1_") {
        let v = replay_property(words.get(1), demo_prop);
        let _ = out.write(system, b"(prop-verdict {:verdict :");
        let _ = out.write(system, v.as_bytes());
        let _ = out.write(system, b"})\n");
        return Ok(if v == VerdictKind::Violated { 1 } else { 0 });
    }
    let samples = if words.samples == 0 {
        64
    } else {
        words.samples
    };
    let outcome = run_property(words.seed, samples, 16, demo_prop);
    let mut nbuf = [0u8; 20];
    let nlen = decimal(outcome.samples_run as u64, &mut nbuf);
    let _ = out.write(system, b"(prop-verdict {:verdict :");
    let _ = out.write(system, outcome.verdict.as_bytes());
    let _ = out.write(system, b", :samples ");
    let _ = out.write(system, &nbuf[..nlen]);
    if outcome.verdict == VerdictKind::Violated {
        let _ = out.write(system, b", :replay \"");
        let _ = out.write(system, outcome.replay_token.slice());
        let _ = out.write(system, b"\"");
    }
    let _ = out.write(system, b"})\n");
    Ok(if outcome.verdict == VerdictKind::Violated {
        1
    } else {
        0
    })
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

fn run_tables(
    system: &mut System,
    root: &[u8],
    directory: &[u8],
    words: &Words,
    _out: &mut Output,
) -> Result<u8, Problem> {
    cap_test::tables::tables(system, root, directory, words.get(1))
}
