// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::options::common::Common;
use crate::report::codes::Codes;
use crate::report::diagnostic::Diagnostic;
use crate::report::reporter::Reporter;
use crate::report::severity::Severity;
use crate::system::access::Access;
use crate::system::file::File;
use crate::system::system::System;
use crate::text::path::{dirname, join};
use crate::text::path_buf::PathBuf;
use crate::text::text_buf::TextBuf;

use super::commands::Commands;
use super::words::Words;

pub const PATH: usize = 4096;

#[derive(Clone, Copy)]
pub struct Tool {
    directory: PathBuf,
    runner: &'static [u8],
}

impl Tool {
    pub fn directory(&self) -> &[u8] {
        self.directory.as_slice()
    }

    pub fn exists(&self, system: &mut System, name: &[u8]) -> bool {
        let mut p = [0u8; PATH];
        let n = match self.path(name, &mut p) {
            Some(n) => n,
            None => return false,
        };
        match system.open(&p[..n], Access::Read) {
            Ok(f) => {
                system.close(f);
                true
            }
            Err(_) => false,
        }
    }

    pub fn find(system: &System) -> Option<Tool> {
        Tool::find_as(system, b"cap")
    }

    pub fn find_as(system: &System, runner: &'static [u8]) -> Option<Tool> {
        let mut program = [0u8; PATH];
        let n = match system.program(&mut program) {
            Some(n) if n <= PATH => n,
            _ => return None,
        };
        let d = dirname(&program[..n]);
        Tool::from_directory(d, runner)
    }

    pub fn from_directory(directory: &[u8], runner: &'static [u8]) -> Option<Tool> {
        let dir = if directory.is_empty() {
            b"."
        } else {
            directory
        };
        let buf = PathBuf::from_slice(dir)?;
        Some(Tool {
            directory: buf,
            runner,
        })
    }

    pub fn path(&self, name: &[u8], out: &mut [u8]) -> Option<usize> {
        join(self.directory.as_slice(), name, out)
    }

    pub fn path_buf(&self, name: &[u8]) -> Option<PathBuf> {
        let mut out = self.directory;
        if out.join(name) { Some(out) } else { None }
    }

    pub fn run(&self, system: &mut System, name: &[u8], first: usize) -> i32 {
        self.run_with_prefix(system, name, &[], first)
    }

    pub fn run_commands(&self, system: &mut System, commands: &Commands) -> i32 {
        commands.run(system, self.directory.as_slice())
    }

    pub fn run_pipeline(&self, system: &mut System, commands: &Commands) -> i32 {
        commands.run_pipeline(system, self.directory.as_slice())
    }

    pub fn run_with_prefix(
        &self,
        system: &mut System,
        name: &[u8],
        prefix: &[&[u8]],
        first: usize,
    ) -> i32 {
        if !self.exists(system, name) {
            report_missing(system, self.runner, name);
            return 2;
        }
        let mut line = Words::new();
        let mut pi = 0;
        while pi < prefix.len() {
            if !line.add(prefix[pi]) {
                write_too_long(system, self.runner);
                return 2;
            }
            pi += 1;
        }
        let mut word = [0u8; 65536];
        let mut i = first;
        while let Some(n) = system.arguments(i, &mut word) {
            if n > word.len() || !line.add(&word[..n]) {
                write_too_long(system, self.runner);
                return 2;
            }
            i += 1;
        }
        let mut arguments: [&[u8]; 1024] = [b""; 1024];
        if line.count() > arguments.len() {
            write_too_long(system, self.runner);
            return 2;
        }
        let mut k = 0;
        while k < line.count() {
            arguments[k] = line.get(k);
            k += 1;
        }
        self.spawn_exact(system, name, &arguments[..k])
    }

    pub fn runner(&self) -> &'static [u8] {
        self.runner
    }

    pub fn spawn(&self, system: &mut System, name: &[u8], arguments: &[&[u8]]) -> Result<i32, i32> {
        let mut p = [0u8; PATH];
        let n = match self.path(name, &mut p) {
            Some(n) => n,
            None => return Err(1),
        };
        match system.spawn(&p[..n], arguments) {
            Ok(status) => Ok(status),
            Err(_) => Err(1),
        }
    }

    pub fn spawn_exact(&self, system: &mut System, name: &[u8], arguments: &[&[u8]]) -> i32 {
        let mut p = [0u8; PATH];
        let n = match self.path(name, &mut p) {
            Some(n) => n,
            None => return 1,
        };
        match system.spawn(&p[..n], arguments) {
            Ok(status) => status,
            Err(_) => {
                let _ = system.write(File::ERROR, self.runner);
                let _ = system.write(File::ERROR, b": cannot run ");
                let _ = system.write(File::ERROR, &p[..n]);
                let _ = system.write(File::ERROR, b"\n");
                1
            }
        }
    }

    pub fn with_runner(mut self, runner: &'static [u8]) -> Tool {
        self.runner = runner;
        self
    }
}

fn report_missing(system: &mut System, runner: &[u8], name: &[u8]) {
    let mut raw = [0u8; 1024];
    let mut detail = TextBuf::new(&mut raw);
    let _ = detail.append(b"there is no ");
    let _ = detail.append(name);
    let _ = detail.append(b" beside ");
    let _ = detail.append(runner);
    let common = Common::new();
    let directory = common.temp_dir(b".");
    let codes = match Codes::new(system, directory) {
        Ok(c) => c,
        Err(_) => {
            let _ = system.write(File::ERROR, runner);
            let _ = system.write(File::ERROR, b": error C002: ");
            let _ = system.write(File::ERROR, detail.as_slice());
            let _ = system.write(File::ERROR, b"\n");
            return;
        }
    };
    let mut reporter = Reporter::new(system, File::ERROR, common.format, common.color);
    if let Some(mut d) = Diagnostic::bare(&codes, Severity::Error, b"C002") {
        d.detail(detail.as_slice());
        reporter.report(system, &d, b"");
    }
}

fn write_too_long(system: &mut System, runner: &[u8]) {
    let _ = system.write(File::ERROR, runner);
    let _ = system.write(File::ERROR, b": the command line is too long\n");
}
