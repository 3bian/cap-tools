// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::path::dirname;
use cap_compat::commands::Commands;
use cap_compat::words::Words;

pub const PATH: usize = 4096;

pub const STACK: usize = cap_common::system::system::TOOL_STACK;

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
        let mut line = Words::new();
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
        let mut whole: [&[u8]; 1025] = [b""; 1025];
        whole[0] = name;
        let mut j = 0;
        while j < k {
            whole[j + 1] = arguments[j];
            j += 1;
        }
        if let Some(status) = call(system, &whole[..k + 1]) {
            return status;
        }
        let mut p = [0u8; PATH];
        let n = match self.path(name, &mut p) {
            Some(n) => n,
            None => return 1,
        };
        match system.spawn(&p[..n], &arguments[..k]) {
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

pub fn is_linked(name: &[u8]) -> bool {
    const LINKED: &[&[u8]] = &[
        b"cap-opt",
        b"cap-query",
        b"cap-as",
        b"cap-ld",
        b"cap-infer",
        b"cap-kernel",
        b"cap-policy",
        b"cap-prove",
        b"cap-lang-asm",
        b"cap-lang-cc",
        b"cap-lang-rustc",
        b"cap-compat",
        b"cap-lisp",
    ];
    let mut i = 0;
    while i < LINKED.len() {
        if LINKED[i] == name {
            return true;
        }
        i += 1;
    }
    false
}

pub fn call(system: &mut System, line: &[&[u8]]) -> Option<i32> {
    if line.is_empty() {
        return None;
    }
    let mark = system.mark();
    system.set_arguments(line);
    let status = match line[0] {
        b"cap-opt" => Some(system.run_with_stack(STACK, cap_opt::program::run)),
        b"cap-query" => Some(system.run_with_stack(STACK, cap_query::program::run)),
        b"cap-as" => Some(system.run_with_stack(STACK, cap_as::program::run)),
        b"cap-ld" => Some(system.run_with_stack(STACK, cap_ld::program::run)),
        b"cap-infer" => Some(system.run_with_stack(STACK, cap_infer::program::run)),
        b"cap-kernel" => Some(system.run_with_stack(STACK, cap_kernel::program::run)),
        b"cap-policy" => Some(system.run_with_stack(STACK, cap_policy::program::run)),
        b"cap-prove" => Some(system.run_with_stack(STACK, cap_prove::program::run)),
        b"cap-lang-asm" => Some(system.run_with_stack(STACK, cap_lang_asm::program::run)),
        b"cap-lang-cc" => Some(system.run_with_stack(STACK, cap_lang_cc::program::run)),
        b"cap-lang-rustc" => Some(system.run_with_stack(STACK, cap_lang_rustc::program::run)),
        b"cap-compat" => Some(system.run_with_stack(STACK, cap_compat::program::run)),
        b"cap-lisp" => Some(system.run_with_stack(STACK, cap_lisp::program::run)),
        _ => None,
    };
    system.clear_arguments();
    system.close_since(mark);
    status
}

pub fn run_all(system: &mut System, tool: &Tool, c: &Commands) -> i32 {
    let mut k = 0;
    while k < c.count() {
        let (start, end) = c.range(k);
        let mut line: [&[u8]; 2048] = [b""; 2048];
        let mut n = 0;
        let mut i = start;
        while i < end && n < line.len() {
            line[n] = c.words.get(i);
            n += 1;
            i += 1;
        }
        let status = match call(system, &line[..n]) {
            Some(s) => s,
            None => c.run_one(system, tool.directory(), k),
        };
        if status != 0 {
            return status;
        }
        k += 1;
    }
    0
}
