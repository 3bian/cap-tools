// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err, clippy::large_enum_variant)]

use crate::run::Settings;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::{Common, UNIT_FLAG, parse_unit};
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::codes::Codes;
use cap_common::report::reporter::Reporter;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::target::{TARGET_FLAGS, Target};
use cap_common::text::number::decimal;

static FLAGS: [Flag; 10] = [
    Flag::new(
        b"INPUT",
        Takes::Position,
        b"",
        b"the file to read; standard input when omitted",
    ),
    Flag::new(b"-o", Takes::Value, b"FILE", b"write the output to FILE"),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"write the input's facts and the changes' origins to FILE",
    ),
    UNIT_FLAG,
    Flag::new(
        b"--inline-from",
        Takes::Value,
        b"FILE",
        b"inline small functions from LISP in FILE (up to 16)",
    ),
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
];

const PATH: usize = 1024;
const LIBRARIES: usize = 16;

fn copy(to: &mut [u8; PATH], from: &[u8]) -> Option<usize> {
    if from.is_empty() || from.len() > PATH {
        return None;
    }
    to[..from.len()].copy_from_slice(from);
    Some(from.len())
}

pub fn run(system: &mut System) -> i32 {
    let mut arguments = Arguments::new(
        b"cap-opt",
        b"Optimise source, lowered or assembly LISP (specification section 8.5).\nComments inside a form a rule changes may be lost; the rest are kept.",
        &FLAGS,
    );
    let mut common = Common::new();
    let mut target = Target::new();
    let mut input = [0u8; PATH];
    let mut input_length = 0;
    let mut output = [0u8; PATH];
    let mut output_length = 0;
    let mut facts = [0u8; PATH];
    let mut facts_length = 0;
    let mut unit = 0u64;
    let mut libraries = [[0u8; PATH]; LIBRARIES];
    let mut library_lengths = [0usize; LIBRARIES];
    let mut library_count = 0usize;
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
            match copy(&mut facts, v) {
                Some(n) => {
                    facts_length = n;
                    true
                }
                None => false,
            }
        } else if arguments.is(b"--inline-from") {
            if library_count == LIBRARIES {
                false
            } else {
                match copy(&mut libraries[library_count], v) {
                    Some(n) => {
                        library_lengths[library_count] = n;
                        library_count += 1;
                        true
                    }
                    None => false,
                }
            }
        } else if arguments.is(b"--unit") {
            match parse_unit(v) {
                Some(n) => {
                    unit = n;
                    true
                }
                None => false,
            }
        } else if arguments.is(b"-o") {
            match copy(&mut output, v) {
                Some(n) => {
                    output_length = n;
                    true
                }
                None => false,
            }
        } else if input_length == 0 {
            match copy(&mut input, v) {
                Some(n) => {
                    input_length = n;
                    true
                }
                None => false,
            }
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
    if let Err(p) = target.check(system, directory) {
        reporter.bare(system, &codes, p.code, p.text());
        return 2;
    }
    let path: &[u8] = if input_length > 0 {
        &input[..input_length]
    } else {
        b"<stdin>"
    };
    let source = if input_length > 0 {
        match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(system, &codes, b"C006", path);
                return 1;
            }
        }
    } else {
        File::INPUT
    };
    let sink = if output_length > 0 {
        match system.open(&output[..output_length], Access::Write) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(system, &codes, b"C006", &output[..output_length]);
                return 1;
            }
        }
    } else {
        File::OUTPUT
    };
    let spill = match common.spill() {
        Some(p) => match system.open(p, Access::Both) {
            Ok(f) => Some(f),
            Err(_) => {
                reporter.bare(system, &codes, b"C006", p);
                return 1;
            }
        },
        None => None,
    };
    let facts_file = if facts_length > 0 {
        match system.open(&facts[..facts_length], Access::Write) {
            Ok(f) => Some(f),
            Err(_) => {
                reporter.bare(system, &codes, b"C006", &facts[..facts_length]);
                return 1;
            }
        }
    } else {
        None
    };
    let mut library_files = [File::INPUT; LIBRARIES];
    let mut l = 0;
    while l < library_count {
        let name = &libraries[l][..library_lengths[l]];
        library_files[l] = match system.open(name, Access::Read) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(system, &codes, b"C006", name);
                return 1;
            }
        };
        l += 1;
    }
    let settings = Settings {
        directory,
        input: source,
        spill,
        output: sink,
        facts: facts_file,
        unit,
        pages: common.window_pages,
        path,
        libraries: &library_files[..library_count],
    };
    match crate::run::run(system, &settings, &target) {
        Ok(summary) => {
            if common.verbose {
                let mut line = [0u8; 128];
                let mut n = 0;
                let parts: [&[u8]; 3] = [b"cap-opt: ", summary.kind.name(), b" LISP, "];
                let mut p = 0;
                while p < parts.len() {
                    line[n..n + parts[p].len()].copy_from_slice(parts[p]);
                    n += parts[p].len();
                    p += 1;
                }
                n += decimal(summary.fired, &mut line[n..]);
                let end: &[u8] = b" rules fired\n";
                line[n..n + end.len()].copy_from_slice(end);
                n += end.len();
                let _ = system.write(File::ERROR, &line[..n]);
            }
            0
        }
        Err(f) => {
            reporter.bare(system, &codes, f.code(), path);
            1
        }
    }
}
