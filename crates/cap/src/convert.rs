// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::commands::Commands;
use cap_common::system::system::System;
use cap_common::text::path::basename;

use crate::build::converter;
use crate::error::{problem, report};
use crate::options::{Options, PATH};
use crate::tool::Tool;
use cap_common::language::Language;
use cap_common::text::path::concat;

pub fn run(system: &mut System, o: &Options, tool: &Tool) -> i32 {
    if o.inputs.count() != 1 {
        report(system, &o.common, b"C002", b"cap convert takes one FILE");
        return 2;
    }
    let to = match o.to {
        Some(t) => t,
        None => {
            report(
                system,
                &o.common,
                b"C002",
                b"cap convert needs --to c|c++|rust|asm|lisp",
            );
            return 2;
        }
    };
    let input = o.inputs.get(0);
    let from = match Language::parse(input) {
        Some(l) if l == Language::Lisp || l.converter().is_some() => l,
        _ => {
            problem(
                system,
                &o.common,
                b"C002",
                &[b"`", input, b"` is not C, C++, Rust, Assembly or Cap LISP"],
            );
            return 2;
        }
    };
    if from == Language::Lisp && to == Language::Lisp {
        problem(
            system,
            &o.common,
            b"C002",
            &[b"`", input, b"` is Cap LISP already"],
        );
        return 2;
    }
    let temp = o.common.temp_dir(b".");
    let mut lb = [0u8; PATH];
    let ln = match concat(&[temp, b"/", basename(input), b".convert.lisp"], &mut lb) {
        Some(n) => n,
        None => {
            report(system, &o.common, b"C002", b"the paths are too long");
            return 2;
        }
    };
    let lisp = &lb[..ln];
    let mut c = Commands::new();
    c.runner = b"cap";
    let mut source = input;
    if let Some(v) = from.converter() {
        converter(o, &mut c, v, b"import", temp);
        if to == Language::Lisp {
            if o.output_length > 0 {
                c.arg(b"-o");
                c.arg(o.output());
            }
        } else {
            c.arg(b"-o");
            c.arg(lisp);
            source = lisp;
        }
        c.arg(input);
    }
    if let Some(v) = to.converter() {
        converter(o, &mut c, v, b"export", temp);
        if o.output_length > 0 {
            c.arg(b"-o");
            c.arg(o.output());
        }
        c.arg(source);
    }
    let status = crate::tool::run_all(system, tool, &c);
    if source == lisp {
        let _ = system.remove(lisp);
    }
    if status != 0 { 1 } else { 0 }
}
