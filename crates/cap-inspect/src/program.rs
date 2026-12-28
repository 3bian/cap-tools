// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::options::arguments::Arguments;
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::error::report;
use crate::options::{Command, Options, TOP_FLAGS, table};

pub fn run(system: &mut System) -> i32 {
    let mut arguments = Arguments::new(
        b"cap-inspect",
        b"Inspect CAP diagnostic codes, targets, ELF objects, archives, and manifests.",
        &TOP_FLAGS,
    );
    let mut o = Options::new();
    if let Err(u) = o.parse(system, &mut arguments) {
        report(system, &o.common, u.code, u.text());
        return 2;
    }
    if o.common.help {
        if let Some(cmd) = o.command {
            let (flags, program, summary) = table(cmd);
            let mut sub = Arguments::new(program, summary, flags);
            sub.set_color(o.common.color);
            sub.help(system, File::OUTPUT);
        } else {
            arguments.set_color(o.common.color);
            arguments.help(system, File::OUTPUT);
        }
        return 0;
    }
    if o.common.version {
        arguments.version(system, File::OUTPUT);
        return 0;
    }
    if o.common.help_lisp {
        if let Some(cmd) = o.command {
            let (flags, program, summary) = table(cmd);
            Arguments::new(program, summary, flags).help_lisp(system, File::OUTPUT);
        } else {
            arguments.help_lisp(system, File::OUTPUT);
        }
        return 0;
    }
    match o.command {
        Some(Command::Explain) => crate::explain::run(system, &o),
        Some(Command::Targets) => crate::targets::run(system, &o),
        Some(Command::Inspect) => crate::inspect::run(system, &o),
        None => {
            report(
                system,
                &o.common,
                b"C002",
                b"cap-inspect requires explain, targets, or inspect",
            );
            2
        }
    }
}
