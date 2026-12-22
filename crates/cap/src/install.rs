// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_compat::tool::NAMES;

use crate::build::status;
use crate::error::report;
use crate::options::{Options, PATH};
use crate::tool::Tool;
use cap_common::text::number::decimal;
use cap_common::text::path::concat;

pub static PROGRAMS: [(&[u8], &[u8]); 21] = [
    (b"cap", b"cap"),
    (b"cap-lisp", b"cap-lisp"),
    (b"cap-infer", b"cap-infer"),
    (b"cap-kernel", b"cap-kernel"),
    (b"cap-prove", b"cap-prove"),
    (b"cap-make", b"cap-make"),
    (b"cap-lang-asm", b"cap-lang-asm"),
    (b"cap-lang-cc", b"cap-lang-cc"),
    (b"cap-lang-cc", b"cap-lang-c++"),
    (b"cap-lang-rustc", b"cap-lang-rustc"),
    (b"cap-as", b"cap-as"),
    (b"cap-as", b"cap-as-riscv"),
    (b"cap-as", b"cap-as-riscv-y"),
    (b"cap-as", b"cap-as-riscv-cheriot"),
    (b"cap-ld", b"cap-ld"),
    (b"cap-opt", b"cap-opt"),
    (b"cap-query", b"cap-query"),
    (b"cap-riscv", b"cap-riscv"),
    (b"cap-riscv-bridge", b"cap-riscv-bridge"),
    (b"cap-test", b"cap-test"),
    (b"cap-compat", b"cap-compat"),
];

const CHUNK: usize = 65536;

fn same(system: &mut System, a: &[u8], b: &[u8]) -> bool {
    let fa = match system.open(a, Access::Read) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let fb = match system.open(b, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            system.close(fa);
            return false;
        }
    };
    let mut x = [0u8; CHUNK];
    let mut y = [0u8; CHUNK];
    let mut equal = true;
    loop {
        let (n, m) = match (system.read(fa, &mut x), system.read(fb, &mut y)) {
            (Ok(n), Ok(m)) => (n, m),
            _ => {
                equal = false;
                break;
            }
        };
        if n != m || x[..n] != y[..m] {
            equal = false;
            break;
        }
        if n == 0 {
            break;
        }
    }
    system.close(fa);
    system.close(fb);
    equal
}

fn copy(system: &mut System, from: &[u8], to: &[u8]) -> Option<bool> {
    let source = match system.open(from, Access::Read) {
        Ok(f) => f,
        Err(_) => return Some(false),
    };
    let sink = match system.open(to, Access::Executable) {
        Ok(f) => f,
        Err(_) => {
            system.close(source);
            return Some(true);
        }
    };
    let mut buffer = [0u8; CHUNK];
    let mut ok = true;
    loop {
        match system.read(source, &mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                if system.write(sink, &buffer[..n]).is_err() {
                    ok = false;
                    break;
                }
            }
            Err(_) => {
                ok = false;
                break;
            }
        }
    }
    system.close(source);
    system.close(sink);
    if ok { None } else { Some(true) }
}

fn install(system: &mut System, o: &Options, tool: &Tool, program: &[u8], name: &[u8]) -> bool {
    let mut fb = [0u8; PATH];
    let mut tb = [0u8; PATH];
    let fnn = match tool.path(program, &mut fb) {
        Some(n) => n,
        None => return false,
    };
    let tn = match concat(&[o.inputs.get(0), b"/", name], &mut tb) {
        Some(n) => n,
        None => return false,
    };
    if program != name {
        let _ = system.remove(&tb[..tn]);
        if system.symlink(program, &tb[..tn]).is_ok() {
            return true;
        }
    }
    if same(system, &fb[..fnn], &tb[..tn]) {
        return true;
    }
    match copy(system, &fb[..fnn], &tb[..tn]) {
        None => true,
        Some(false) => {
            report(system, &o.common, b"C006", &fb[..fnn]);
            false
        }
        Some(true) => {
            report(system, &o.common, b"C006", &tb[..tn]);
            false
        }
    }
}

pub fn run(system: &mut System, o: &Options, tool: &Tool) -> i32 {
    if o.inputs.count() != 1 {
        report(system, &o.common, b"C002", b"cap install takes one DIR");
        return 2;
    }
    let mut count = 0u64;
    let mut i = 0;
    while i < PROGRAMS.len() {
        if !install(system, o, tool, PROGRAMS[i].0, PROGRAMS[i].1) {
            return 1;
        }
        count += 1;
        i += 1;
    }
    i = 0;
    while i < NAMES.len() {
        let mut nb = [0u8; PATH];
        let nn = match concat(&[b"cap-compat-", NAMES[i].0], &mut nb) {
            Some(n) => n,
            None => return 1,
        };
        if !install(system, o, tool, b"cap-compat", &nb[..nn]) {
            return 1;
        }
        count += 1;
        i += 1;
    }
    let mut number = [0u8; 20];
    let n = decimal(count, &mut number);
    status(
        system,
        o,
        b"Installed",
        &[&number[..n], b" programs in ", o.inputs.get(0)],
    );
    0
}
