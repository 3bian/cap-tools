// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod contracts;
mod converter;
mod coverage_cases;
mod gate;
mod leasing;
mod names;
mod pipeline;
mod raii;
mod reasons;
mod relations;
mod spatial;
mod targets;
mod temporal;

use std::path::{Path, PathBuf};

use cap_common::report::format::Format;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_infer::options::{Options, Path as OptionPath};
use cap_infer::pass::Infer;

pub fn scratch_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cap-infer-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p
}

pub struct Run {
    pub status: i32,
    pub report: String,
    pub output: String,
    pub facts: String,
    pub signatures: String,
    pub functions: u64,
    pub proven: u64,
    pub capability: u64,
    pub soft_capability: u64,
    pub temporal_unproven: u64,
    pub spatial_unproven: u64,
    pub raii_unproven: u64,
    pub violations: u64,
}

impl Run {
    pub fn lines(&self, code: &str) -> Vec<String> {
        let needle = format!(":code {code},");
        self.report
            .lines()
            .filter(|l| l.contains(&needle))
            .map(|l| l.to_string())
            .collect()
    }

    pub fn count(&self, code: &str) -> usize {
        self.lines(code).len()
    }

    pub fn with_reason(&self, code: &str, reason: &str) -> Vec<String> {
        let needle = format!(":reason [:{reason} ");
        self.lines(code)
            .into_iter()
            .filter(|l| l.contains(&needle))
            .collect()
    }

    pub fn diagnostics(&self) -> Vec<String> {
        self.report
            .lines()
            .filter(|l| l.starts_with("(diagnostic "))
            .map(|l| l.to_string())
            .collect()
    }
}

pub fn infer_in(dir: &Path, name: &str, source: &str, flags: &[&str]) -> Run {
    let input = write(dir, name, source);
    infer_file(dir, &input, flags, 8)
}

pub fn infer(label: &str, source: &str, flags: &[&str]) -> Run {
    let dir = scratch_dir(label);
    infer_in(&dir, "input.lisp", source, flags)
}

pub fn infer_target(label: &str, source: &str, target_name: &str, flags: &[&str]) -> Run {
    let dir = scratch_dir(label);
    let input = write(&dir, "input.lisp", source);
    let target_name = target_name.to_string();
    let flags: Vec<String> = flags.iter().map(|f| f.to_string()).collect();
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            let flags: Vec<&str> = flags.iter().map(|f| f.as_str()).collect();
            run_pass_target(&dir, &input, &flags, Some(&target_name), 8)
        })
        .unwrap()
        .join()
        .unwrap()
}

pub fn infer_file(dir: &Path, input: &Path, flags: &[&str], pointer_bytes: u64) -> Run {
    let dir = dir.to_path_buf();
    let input = input.to_path_buf();
    let flags: Vec<String> = flags.iter().map(|f| f.to_string()).collect();
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            let flags: Vec<&str> = flags.iter().map(|f| f.as_str()).collect();
            run_pass_target(&dir, &input, &flags, None, pointer_bytes)
        })
        .unwrap()
        .join()
        .unwrap()
}

fn run_pass_target(
    dir: &Path,
    input: &Path,
    flags: &[&str],
    target_name: Option<&str>,
    pointer_bytes: u64,
) -> Run {
    let mut system = System::new();
    let mut options = Options::new();
    options.format = Format::Lisp;
    options.pointer_bytes = pointer_bytes;
    options.directory = OptionPath::from(dir.to_str().unwrap().as_bytes()).unwrap();
    if let Some(tname) = target_name {
        let mut target = Target::new();
        assert!(
            target.parse(b"--target", tname.as_bytes()).ok() == Some(true),
            "bad target {tname}"
        );
        target
            .check(&mut system, dir.to_str().unwrap().as_bytes())
            .ok()
            .unwrap();
        options.set_target(&target);
    }
    let facts = dir.join("out.facts");
    options.facts = OptionPath::from(facts.to_str().unwrap().as_bytes()).unwrap();
    let mut i = 0;
    while i < flags.len() {
        let flag = flags[i];
        let value = if flag == "--contracts" || flag == "--emit-signatures" {
            i += 1;
            flags[i]
        } else {
            ""
        };
        assert!(
            options.parse(flag.as_bytes(), value.as_bytes()),
            "flag {flag}"
        );
        i += 1;
    }
    let out_path = dir.join("out.lisp");
    let report_path = dir.join("report.lisp");
    let out = system
        .open(out_path.to_str().unwrap().as_bytes(), Access::Write)
        .ok()
        .unwrap();
    let report = system
        .open(report_path.to_str().unwrap().as_bytes(), Access::Write)
        .ok()
        .unwrap();
    let mut infer = Infer::new(&mut system, &options).ok().unwrap();
    let outcome = infer.run(
        &mut system,
        &options,
        input.to_str().unwrap().as_bytes(),
        out,
        report,
    );
    infer.finish(&mut system);
    system.close(out);
    system.close(report);
    let signatures = if options.emit_signatures.is_empty() {
        String::new()
    } else {
        std::fs::read_to_string(std::str::from_utf8(options.emit_signatures.get()).unwrap())
            .unwrap_or_default()
    };
    Run {
        status: outcome.status,
        report: std::fs::read_to_string(&report_path).unwrap(),
        output: std::fs::read_to_string(&out_path).unwrap(),
        facts: std::fs::read_to_string(&facts).unwrap_or_default(),
        signatures,
        functions: outcome.counts.functions,
        proven: outcome.counts.proven,
        capability: outcome.counts.capability,
        soft_capability: outcome.counts.soft_capability,
        temporal_unproven: outcome.counts.temporal_unproven,
        spatial_unproven: outcome.counts.spatial_unproven,
        raii_unproven: outcome.counts.raii_unproven,
        violations: outcome.counts.violations,
    }
}

pub fn module(forms: &str) -> String {
    format!("(ns m {{:stage :checked}})\n{forms}")
}
