// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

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

use crate::options::{FLAGS as INFER_FLAGS, Options, PATH, Path};
use crate::pass::Infer;
use crate::whole_tree::{ManifestConfig, run_manifest};

pub static FLAGS: [Flag; 23] = [
    Flag::new(
        b"INPUT",
        Takes::Position,
        b"",
        b"checked Cap LISP file (stdin when omitted)",
    ),
    Flag::new(
        b"--facts",
        Takes::Value,
        b"FILE",
        b"write verdict and unsafe_region facts to FILE",
    ),
    Flag::new(
        b"--follow-shared-libs",
        Takes::Nothing,
        b"",
        b"follow :shared-libs :manifest paths in --manifest",
    ),
    Flag::new(
        b"--manifest",
        Takes::Value,
        b"FILE",
        b"Stage 5 whole-tree inference over .build.lisp",
    ),
    Flag::new(
        b"--no-facts",
        Takes::Nothing,
        b"",
        b"skip default <stem>.facts output in --manifest",
    ),
    Flag::new(
        b"--roots",
        Takes::Value,
        b"SYMS",
        b"comma-separated attack-surface roots for --manifest",
    ),
    Flag::new(
        b"--strict-cross-tu",
        Takes::Nothing,
        b"",
        b"fail --manifest on any unresolved cross-TU site",
    ),
    Flag::new(
        b"-o",
        Takes::Value,
        b"FILE",
        b"write annotated Cap LISP to FILE (default stdout)",
    ),
    UNIT_FLAG,
    INFER_FLAGS[0],
    INFER_FLAGS[1],
    INFER_FLAGS[2],
    INFER_FLAGS[3],
    INFER_FLAGS[4],
    INFER_FLAGS[5],
    INFER_FLAGS[6],
    INFER_FLAGS[7],
    INFER_FLAGS[8],
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
];

fn copy_path(to: &mut [u8; PATH], from: &[u8]) -> Option<usize> {
    if from.is_empty() || from.len() > PATH {
        return None;
    }
    to[..from.len()].copy_from_slice(from);
    Some(from.len())
}

pub fn run(system: &mut System) -> i32 {
    let mut arguments = Arguments::new(
        b"cap-infer",
        b"Infer RAII ownership, temporal safety, and spatial bounds over checked Cap LISP.",
        &FLAGS,
    );
    let mut common = Common::new();
    let mut target = Target::new();
    let mut options = Options::new();
    let mut manifest_cfg = ManifestConfig::new();
    let mut input = [0u8; PATH];
    let mut input_length = 0usize;
    let mut output = [0u8; PATH];
    let mut output_length = 0usize;
    let mut usage: Option<&'static [u8]> = None;
    let mut detail = [0u8; 256];
    let mut detail_length = 0usize;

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
        let ok = if !flag.is_empty() && options.parse(flag, v) {
            true
        } else if arguments.is(b"--manifest") {
            match copy_path(&mut manifest_cfg.manifest, v) {
                Some(n) => {
                    manifest_cfg.manifest_length = n;
                    true
                }
                None => false,
            }
        } else if arguments.is(b"--follow-shared-libs") {
            manifest_cfg.follow_shared_libs = true;
            true
        } else if arguments.is(b"--strict-cross-tu") {
            manifest_cfg.strict_cross_tu = true;
            true
        } else if arguments.is(b"--no-facts") {
            manifest_cfg.no_facts = true;
            true
        } else if arguments.is(b"--roots") {
            if v.is_empty() || v.len() > manifest_cfg.roots.len() {
                false
            } else {
                manifest_cfg.roots[..v.len()].copy_from_slice(v);
                manifest_cfg.roots_length = v.len();
                true
            }
        } else if arguments.is(b"-o") {
            match copy_path(&mut output, v) {
                Some(n) => {
                    output_length = n;
                    true
                }
                None => false,
            }
        } else if arguments.is(b"--facts") {
            match Path::from(v) {
                Some(p) => {
                    options.facts = p;
                    true
                }
                None => false,
            }
        } else if arguments.is(b"--unit") {
            match parse_unit(v) {
                Some(n) => {
                    options.unit = n;
                    true
                }
                None => false,
            }
        } else if flag.is_empty() && input_length == 0 {
            match copy_path(&mut input, v) {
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
    let dir_slice = &directory[..dn];
    if let Some(p) = Path::from(dir_slice) {
        options.directory = p;
    }

    let codes = match Codes::new(system, dir_slice) {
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
    if let Err(p) = target.check(system, dir_slice) {
        reporter.bare(system, &codes, p.code, p.text());
        return 2;
    }

    options.set_target(&target);
    if options.format == cap_common::report::format::Format::Human {
        options.format = common.format;
    }
    options.color = common.color;
    options.quiet = common.quiet;
    options.report_only = options.report.is_active() && output_length == 0;

    if manifest_cfg.has_manifest() {
        return run_manifest(system, &options, &manifest_cfg, &codes, &mut reporter);
    }

    let mut spooled: Option<File> = None;
    let label: &[u8] = if input_length > 0 {
        &input[..input_length]
    } else {
        match spool_stdin(system, dir_slice) {
            Some(f) => {
                options.source = Some(f);
                spooled = Some(f);
                b"<stdin>"
            }
            None => {
                reporter.bare(system, &codes, b"C006", b"<stdin>");
                return 1;
            }
        }
    };

    let (sink, close_sink) = if output_length > 0 {
        match system.open(&output[..output_length], Access::Write) {
            Ok(f) => (f, true),
            Err(_) => {
                if let Some(f) = spooled {
                    system.close(f);
                }
                reporter.bare(system, &codes, b"C006", &output[..output_length]);
                return 1;
            }
        }
    } else {
        (File::OUTPUT, false)
    };

    let mut infer = match Infer::new(system, &options) {
        Ok(i) => i,
        Err(e) => {
            if close_sink {
                system.close(sink);
            }
            if let Some(f) = spooled {
                system.close(f);
            }
            reporter.bare(system, &codes, e.code(), e.detail());
            return 1;
        }
    };
    let outcome = infer.run(system, &options, label, sink, File::ERROR);
    infer.finish(system);
    if close_sink {
        system.close(sink);
    }
    if let Some(f) = spooled {
        system.close(f);
    }
    outcome.status
}

fn spool_stdin(system: &mut System, directory: &[u8]) -> Option<File> {
    let tmp = match system.open(directory, Access::Temporary) {
        Ok(f) => f,
        Err(_) => return None,
    };
    let mut buf = [0u8; 4096];
    loop {
        match system.read(File::INPUT, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if system.write(tmp, &buf[..n]).is_err() {
                    system.close(tmp);
                    return None;
                }
            }
            Err(_) => {
                system.close(tmp);
                return None;
            }
        }
    }
    if system.seek(tmp, 0).is_err() {
        system.close(tmp);
        return None;
    }
    Some(tmp)
}
