// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod ingest;
mod lisp;
mod manifest;
mod project;
mod rules;
mod state;

use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::format::Format;
use cap_common::report::reporter::Reporter;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::error::{problem, report};
use crate::options::Options;
use crate::policy::ingest::process_input_file;
use crate::policy::manifest::{audit_manifest, read_source_line, write_fact_line, write_summary};
use crate::policy::rules::{cross_link_and_audit, load_rules_file};
use crate::policy::state::{
    AuditState, CODES, Config, Loc, MAX_FILES, MAX_LINE, MAX_RULE_FILES, MsgBuf, PathBuf,
};

pub fn run(system: &mut System, o: &Options) -> i32 {
    if o.inputs.count() == 0 && o.manifest_length == 0 {
        report(system, &o.common, b"C002", b"no input files");
        return 2;
    }
    if o.inputs.count() > MAX_FILES {
        report(system, &o.common, b"C002", b"too many input files");
        return 2;
    }
    if o.policy_rules.count() > MAX_RULE_FILES {
        report(
            system,
            &o.common,
            b"C002",
            b"too many --rules files (maximum 8)",
        );
        return 2;
    }
    let cfg = match Config::from_options(o) {
        Ok(c) => c,
        Err(idx) => {
            if idx >= 1000 {
                problem(
                    system,
                    &o.common,
                    b"C002",
                    &[
                        b"--deny ",
                        o.policy_deny.get(idx - 1000),
                        b": expected policy code P001..P012",
                    ],
                );
            } else {
                problem(
                    system,
                    &o.common,
                    b"C002",
                    &[
                        b"--allow ",
                        o.policy_allow.get(idx),
                        b": expected policy code P001..P012",
                    ],
                );
            }
            return 2;
        }
    };

    let mut state = AuditState::new();

    let mut r = 0;
    while r < o.policy_rules.count() {
        let rc = load_rules_file(system, o, o.policy_rules.get(r), &mut state);
        if rc != 0 {
            return rc;
        }
        r += 1;
    }

    let mut i = 0;
    while i < o.inputs.count() {
        let path = o.inputs.get(i);
        state.files[state.file_count] = PathBuf::from_slice(path);
        let file_idx = state.file_count;
        state.file_count += 1;
        if !process_input_file(system, o, path, file_idx, &cfg, &mut state) {
            return 1;
        }
        i += 1;
    }

    if o.manifest_length > 0 && !audit_manifest(system, o, &cfg, &mut state) {
        return 1;
    }

    cross_link_and_audit(&cfg, &mut state);

    let mut breport = crate::boundaries::BoundaryReport::new();
    crate::boundaries::audit_boundaries(system, o, &mut breport);
    let mut bi = 0;
    while bi < breport.count {
        let bf = breport.findings[bi];
        let loc = Loc {
            file_idx: bf.file_idx,
            pos: bf.pos,
            length: 1,
        };
        let mut msg = MsgBuf::empty();
        msg.put(bf.msg_slice());
        state.emit(&cfg, bf.code_idx as usize, loc, bf.subject_slice(), msg);
        bi += 1;
    }

    let temp = o.common.temp_dir(b".");
    let codes = match Codes::new(system, temp) {
        Ok(c) => c,
        Err(_) => return 1,
    };
    let mut reporter = Reporter::new(system, File::ERROR, o.common.format, o.common.color);

    let facts_fd = if o.facts_length > 0 {
        match system.open(o.facts(), Access::Write) {
            Ok(f) => Some(f),
            Err(_) => {
                report(system, &o.common, b"C006", o.facts());
                return 1;
            }
        }
    } else {
        None
    };

    let mut line_buf = [0u8; MAX_LINE];
    let mut fi = 0;
    while fi < state.finding_count {
        let f = state.findings[fi];
        let fpath = state.files[f.loc.file_idx].slice();
        let code = CODES[f.code_idx as usize];
        let span = Span::new(f.loc.file_idx as u32, f.loc.pos, f.loc.length);
        if let Some(mut d) = Diagnostic::new(&codes, f.level.severity(), code, fpath, span) {
            d.detail(f.message.slice());
            let ln = read_source_line(system, fpath, f.loc.pos.offset, &mut line_buf);
            reporter.report(system, &d, &line_buf[..ln]);
        }
        if let Some(fd) = facts_fd
            && !write_fact_line(system, fd, &state, &f)
        {
            system.close(fd);
            report(system, &o.common, b"C006", o.facts());
            return 1;
        }
        fi += 1;
    }

    if let Some(fd) = facts_fd {
        system.close(fd);
    }

    if o.common.format == Format::Human
        && !(o.common.quiet && reporter.errors == 0 && reporter.warnings == 0)
    {
        write_summary(
            system,
            reporter.colored,
            state.func_count,
            reporter.errors,
            reporter.warnings,
        );
    }

    if reporter.errors > 0 { 1 } else { 0 }
}
