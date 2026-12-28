// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::codes::Codes;
use cap_common::report::color::{BOLD, CYAN, RESET};
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::error::{problem, report};
use crate::options::Options;

pub fn run(system: &mut System, o: &Options) -> i32 {
    if o.args.count() != 1 {
        report(system, &o.common, b"C002", b"cap-inspect explain takes one CODE");
        return 2;
    }
    let name = o.args.get(0);
    let directory = o.common.temp_dir(b".");
    let codes = match Codes::new(system, directory) {
        Ok(c) => c,
        Err(_) => return 1,
    };
    let code = match codes.find(name) {
        Some(c) if !name.is_empty() => c,
        _ => {
            problem(
                system,
                &o.common,
                b"C002",
                &[b"no diagnostic code `", name, b"`"],
            );
            return 2;
        }
    };
    let colored = o.common.color.enabled(system, File::OUTPUT);
    if colored {
        let _ = system.write(File::OUTPUT, CYAN);
    }
    let _ = system.write(File::OUTPUT, name);
    if colored {
        let _ = system.write(File::OUTPUT, RESET);
    }
    let _ = system.write(File::OUTPUT, b": ");
    if colored {
        let _ = system.write(File::OUTPUT, BOLD);
    }
    let _ = system.write(File::OUTPUT, &code.message[..code.message_length]);
    if colored {
        let _ = system.write(File::OUTPUT, RESET);
    }
    let _ = system.write(File::OUTPUT, b"\n\n");
    let mut text = [0u8; 8192];
    match codes.explain(system, directory, name, &mut text) {
        Ok(Some(n)) => {
            let _ = system.write(File::OUTPUT, &text[..n]);
            if n == 0 || text[n - 1] != b'\n' {
                let _ = system.write(File::OUTPUT, b"\n");
            }
            0
        }
        Ok(None) => {
            problem(
                system,
                &o.common,
                b"C002",
                &[b"code `", name, b"` has no explanation"],
            );
            1
        }
        Err(_) => 1,
    }
}
