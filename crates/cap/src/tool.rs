// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::words::Words;
use cap_common::options::common::Common;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::path::dirname;

use crate::error::problem;

pub const PATH: usize = 4096;

pub struct Tool {
    directory: [u8; PATH],
    length: usize,
}

impl Tool {
    pub fn find(system: &System) -> Option<Tool> {
        let mut program = [0u8; PATH];
        let n = match system.program(&mut program) {
            Some(n) if n <= PATH => n,
            _ => return None,
        };
        let d = dirname(&program[..n]);
        let mut t = Tool {
            directory: [0; PATH],
            length: d.len(),
        };
        t.directory[..d.len()].copy_from_slice(d);
        Some(t)
    }

    pub fn directory(&self) -> &[u8] {
        &self.directory[..self.length]
    }

    pub fn path(&self, name: &[u8], out: &mut [u8; PATH]) -> Option<usize> {
        let n = self.length + 1 + name.len();
        if n > PATH {
            return None;
        }
        out[..self.length].copy_from_slice(self.directory());
        out[self.length] = b'/';
        out[self.length + 1..n].copy_from_slice(name);
        Some(n)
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

    pub fn run(&self, system: &mut System, name: &[u8], first: usize) -> i32 {
        self.run_with_prefix(system, name, &[], first)
    }

    pub fn run_with_prefix(
        &self,
        system: &mut System,
        name: &[u8],
        prefix: &[&[u8]],
        first: usize,
    ) -> i32 {
        if !self.exists(system, name) {
            let common = Common::new();
            problem(
                system,
                &common,
                b"C002",
                &[b"there is no ", name, b" beside cap"],
            );
            return 2;
        }
        let mut line = Words::new();
        let mut pi = 0;
        while pi < prefix.len() {
            if !line.add(prefix[pi]) {
                let _ = system.write(File::ERROR, b"cap: the command line is too long\n");
                return 2;
            }
            pi += 1;
        }
        let mut word = [0u8; 65536];
        let mut i = first;
        while let Some(n) = system.arguments(i, &mut word) {
            if n > word.len() || !line.add(&word[..n]) {
                let _ = system.write(File::ERROR, b"cap: the command line is too long\n");
                return 2;
            }
            i += 1;
        }
        let mut arguments: [&[u8]; 1024] = [b""; 1024];
        let mut k = 0;
        while k < line.count() {
            arguments[k] = line.get(k);
            k += 1;
        }
        self.spawn_exact(system, name, &arguments[..k])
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
                let _ = system.write(File::ERROR, b"cap: cannot run ");
                let _ = system.write(File::ERROR, &p[..n]);
                let _ = system.write(File::ERROR, b"\n");
                1
            }
        }
    }
}
