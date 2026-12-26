// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::options::arguments::Arguments;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::error::report;
use crate::options::{FLAGS, Options};
use crate::print::{Print, format_file_clojure_in_place, format_file_in_place};

pub fn run(system: &mut System) -> i32 {
    let mut arguments = Arguments::new(
        b"cap-fmt",
        b"Print a LISP file in canonical layout (design D22).",
        &FLAGS,
    );
    let mut o = Options::new();
    if let Err(u) = o.parse(system, &mut arguments) {
        report(system, &o.common, u.code, u.text());
        return 2;
    }
    if o.common.help {
        arguments.set_color(o.common.color);
        arguments.help(system, File::OUTPUT);
        return 0;
    }
    if o.common.version {
        arguments.version(system, File::OUTPUT);
        return 0;
    }
    if o.common.help_lisp {
        arguments.help_lisp(system, File::OUTPUT);
        return 0;
    }
    if o.inputs.count() != 1 {
        report(system, &o.common, b"C002", b"cap-fmt takes one FILE");
        return 2;
    }
    let path = o.inputs.get(0);
    if o.in_place || (o.output_length > 0 && o.output() == path) {
        let ok = if o.clojure {
            format_file_clojure_in_place(system, path)
        } else {
            format_file_in_place(system, path)
        };
        return if ok { 0 } else { 1 };
    }
    let input = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            report(system, &o.common, b"C006", path);
            return 1;
        }
    };
    let output = if o.output_length > 0 {
        match system.open(o.output(), Access::Write) {
            Ok(f) => f,
            Err(_) => {
                system.close(input);
                report(system, &o.common, b"C006", o.output());
                return 1;
            }
        }
    } else {
        File::OUTPUT
    };
    let mut print = Print::new(output);
    let ok = match (o.clojure, o.pretty) {
        (true, true) => print.run_clojure_pretty(system, input),
        (true, false) => print.run_clojure(system, input),
        (false, true) => print.run_pretty(system, input),
        (false, false) => print.run(system, input),
    };
    system.close(input);
    if o.output_length > 0 {
        system.close(output);
    }
    if ok { 0 } else { 1 }
}
