// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::options::arguments::Arguments;
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::error::report;
use crate::options::{FLAGS, Options};

pub fn run(system: &mut System) -> i32 {
    let mut arguments = Arguments::new(
        b"cap-lsp",
        b"Language Server Protocol (LSP) server for CAP LISP.",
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
    crate::server::serve(system, &o)
}
