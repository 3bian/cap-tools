// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::options::arguments::Arguments;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::path::dirname;

use crate::error::report;
use crate::options::{FLAGS, Options, PATH};

pub fn run(system: &mut System) -> i32 {
    let mut arguments = Arguments::new(
        b"cap-lint",
        b"Check Cap LISP against the lint rules of tables/lint (cap explain W001).",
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
    let mut program = [0u8; PATH];
    let n = match system.program(&mut program) {
        Some(n) if n <= PATH => n,
        _ => {
            let _ = system.write(
                File::ERROR,
                b"cap-lint: cannot tell which folder it was run from\n",
            );
            return 1;
        }
    };
    let directory = dirname(&program[..n]);
    crate::lint::run(system, &o, directory)
}
