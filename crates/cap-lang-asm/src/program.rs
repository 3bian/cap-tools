// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::codes::Codes;
use cap_common::report::reporter::Reporter;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::target::{TARGET_FLAGS, Target};
use cap_common::text::name_buf::NameBuf;
use cap_common::text::path::{basename, dirname};
use cap_common::text::path_buf::PathBuf;
use cap_common::text::text_buf::TextBuf;
use cap_common::window::input::Input;
use cap_common::window::output::Output;

use crate::export::export_gnu;
use crate::import::import_gnu;

static FLAGS: [Flag; 10] = [
    Flag::new(
        b"PASS",
        Takes::Position,
        b"",
        b"import (GNU asm to LISP, default) or export (LISP to GNU)",
    ),
    Flag::new(
        b"INPUT",
        Takes::Position,
        b"",
        b"input file; standard input when omitted",
    ),
    Flag::new(
        b"--module",
        Takes::Value,
        b"NAME",
        b"module name written in `(ns NAME ...)` during import",
    ),
    Flag::new(
        b"-I",
        Takes::Value,
        b"DIR",
        b"search DIR for `.include` files during import",
    ),
    Flag::new(b"-o", Takes::Value, b"FILE", b"write the output to FILE"),
    TARGET_FLAGS[0],
    TARGET_FLAGS[1],
    TARGET_FLAGS[2],
    TARGET_FLAGS[3],
    TARGET_FLAGS[4],
];
const PATH: usize = 1024;
const SEARCH: usize = 2048;

pub fn run(system: &mut System) -> i32 {
    let mut args = Arguments::new(
        b"cap-lang-asm",
        b"Convert RISC-V / RVY / CHERIoT assembly to and from Cap LISP.",
        &FLAGS,
    );
    args.join(&[b"-I"]);
    let mut common = Common::new();
    let mut is_export = false;
    let mut pass_seen = false;
    let mut input_path = PathBuf::new();
    let mut out_path = PathBuf::new();
    let mut mod_name = NameBuf::new();
    let mut search_bytes = [0u8; SEARCH];
    let mut search_len = 0usize;
    let mut target = Target::new();
    let mut usage: Option<&'static [u8]> = None;
    let mut detail = NameBuf::new();

    loop {
        match args.next(system) {
            Ok(false) => break,
            Ok(true) => {}
            Err(code) => {
                usage = Some(code);
                let _ = detail.set(args.value());
                break;
            }
        }
        match common.parse(&args) {
            Ok(true) => continue,
            Ok(false) => {}
            Err(code) => {
                usage = Some(code);
                let _ = detail.set(args.value());
                break;
            }
        }
        let flag: &[u8] = match args.flag() {
            Some(f) => f.name,
            None => b"",
        };
        let v = args.value();
        match target.parse(flag, v) {
            Ok(true) => continue,
            Ok(false) => {}
            Err(p) => {
                usage = Some(p.code);
                let _ = detail.set(p.text());
                break;
            }
        }
        let ok = if args.is(b"-o") {
            !v.is_empty() && v.len() <= PATH && out_path.set(v)
        } else if args.is(b"-I") {
            let mut sb = TextBuf::from_parts(&mut search_bytes, search_len);
            if !v.is_empty() && sb.remaining() > v.len() && sb.append(v) && sb.push(b'\n') {
                search_len = sb.len();
                true
            } else {
                false
            }
        } else if args.is(b"--module") {
            !v.is_empty() && mod_name.set(v)
        } else if flag.is_empty() {
            if !pass_seen && input_path.is_empty() && (v == b"import" || v == b"export") {
                is_export = v == b"export";
                pass_seen = true;
                true
            } else if input_path.is_empty() && !v.is_empty() && v.len() <= PATH {
                input_path.set(v)
            } else {
                false
            }
        } else {
            false
        };
        if !ok {
            usage = Some(b"C002");
            let _ = detail.set(v);
            break;
        }
    }

    let mut temp_buf = PathBuf::new();
    let _ = temp_buf.set(common.temp_dir(b"/tmp"));
    let temp_dir = temp_buf.as_slice();
    let codes = match Codes::new(system, temp_dir) {
        Ok(c) => c,
        Err(_) => return 2,
    };
    let mut reporter = Reporter::new(system, File::ERROR, common.format, common.color);
    if let Some(code) = usage {
        reporter.bare(system, &codes, code, detail.as_slice());
        return 2;
    }
    if common.help {
        args.help(system, File::OUTPUT);
        return 0;
    }
    if common.version {
        args.version(system, File::OUTPUT);
        return 0;
    }
    if common.help_lisp {
        args.help_lisp(system, File::OUTPUT);
        return 0;
    }
    if let Err(p) = target.check(system, temp_dir) {
        reporter.bare(system, &codes, p.code, p.text());
        return 2;
    }

    let dir = if common.temp_dir_length > 0 {
        temp_dir
    } else if !input_path.is_empty() {
        dirname(input_path.as_slice())
    } else {
        b"."
    };
    let mut dir_buf = PathBuf::new();
    let _ = dir_buf.set(dir);

    if !is_export {
        if mod_name.is_empty() {
            let base = if !input_path.is_empty() && !input_path.equals(b"-") {
                basename(input_path.as_slice())
            } else {
                b"asm_unit"
            };
            let mut end = base.len();
            let mut k = 0;
            while k < base.len() {
                if base[k] == b'.' {
                    end = k;
                    break;
                }
                k += 1;
            }
            let _ = mod_name.set(if end > 0 { &base[..end] } else { b"asm_unit" });
        }
        return match import_gnu(
            target,
            mod_name.as_slice(),
            input_path.as_slice(),
            out_path.as_slice(),
            dir_buf.as_slice(),
            &search_bytes[..search_len],
        ) {
            Ok(()) => 0,
            Err(_) => 1,
        };
    }

    let src_file = if input_path.is_empty() || input_path.equals(b"-") {
        File::INPUT
    } else {
        match system.open(input_path.as_slice(), Access::Read) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(system, &codes, b"C006", b"cannot open input file");
                return 1;
            }
        }
    };
    let dst_file = if out_path.is_empty() || out_path.equals(b"-") {
        File::OUTPUT
    } else {
        match system.open(out_path.as_slice(), Access::Write) {
            Ok(f) => f,
            Err(_) => {
                reporter.bare(system, &codes, b"C006", b"cannot open output file");
                return 1;
            }
        }
    };

    let spill = if system.seek(src_file, 0).is_err() {
        match system.open(dir_buf.as_slice(), Access::Temporary) {
            Ok(f) => Some(f),
            Err(_) => return 1,
        }
    } else {
        None
    };
    let input = match Input::new(system, src_file, spill, 4) {
        Ok(inp) => inp,
        Err(_) => {
            if let Some(f) = spill {
                system.close(f);
            }
            return 1;
        }
    };

    let status = {
        let mut out = match Output::new(system, dst_file, 2) {
            Ok(o) => o,
            Err(_) => return 1,
        };
        let mut reader = Reader::new(input, 0, Limits::new());
        let mut nodes = match Nodes::new(system, dir_buf.as_slice(), 4) {
            Ok(ns) => ns,
            Err(_) => return 1,
        };
        let res = export_gnu(system, &mut reader, &mut nodes, &mut out);
        nodes.finish(system);
        let _ = out.finish(system);
        if res.is_ok() { 0 } else { 1 }
    };
    if let Some(f) = spill {
        system.close(f);
    }
    if dst_file != File::OUTPUT {
        system.close(dst_file);
    }
    if src_file != File::INPUT {
        system.close(src_file);
    }
    status
}
