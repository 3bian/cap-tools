// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::options::common::Common;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::file::File;
use cap_common::system::system::System;

pub fn report(system: &mut System, common: &Common, code: &[u8], detail: &[u8]) {
    let directory = common.temp_dir(b".");
    let codes = match Codes::new(system, directory) {
        Ok(c) => c,
        Err(_) => {
            let _ = system.write(File::ERROR, b"cap-inspect: error ");
            let _ = system.write(File::ERROR, code);
            let _ = system.write(File::ERROR, b": ");
            let _ = system.write(File::ERROR, detail);
            let _ = system.write(File::ERROR, b"\n");
            return;
        }
    };
    let mut reporter = Reporter::new(system, File::ERROR, common.format, common.color);
    if let Some(mut d) = Diagnostic::bare(&codes, Severity::Error, code) {
        d.detail(detail);
        reporter.report(system, &d, b"");
    }
}

pub fn problem(system: &mut System, common: &Common, code: &[u8], parts: &[&[u8]]) {
    let mut detail = [0u8; 1024];
    let mut n = 0;
    let mut k = 0;
    while k < parts.len() {
        let p = parts[k];
        let mut i = 0;
        while i < p.len() && n < detail.len() {
            detail[n] = p[i];
            n += 1;
            i += 1;
        }
        k += 1;
    }
    report(system, common, code, &detail[..n]);
}
