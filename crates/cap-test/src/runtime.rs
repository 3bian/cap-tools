// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;

use cap_query::problem::Problem;

const PATH: usize = 1024;

pub static PARTS: [(&[u8], &[u8], &[u8]); 11] = [
    (b"softcap-rv64.lisp", b"rv64im", b"soft/soft-y.lisp"),
    (b"softcap-rv32.lisp", b"rv32im", b"soft/soft-cheriot.lisp"),
    (b"alloc-soft-y.lisp", b"rv64im", b"alloc/soft-y.lisp"),
    (
        b"alloc-soft-cheriot.lisp",
        b"rv32im",
        b"alloc/soft-cheriot.lisp",
    ),
    (b"alloc-none.lisp", b"rv64im", b"alloc/none-rv64.lisp"),
    (b"alloc-none.lisp", b"rv32im", b"alloc/none-rv32.lisp"),
    (b"int64-rv32.lisp", b"rv32im", b"support/int64-rv32.lisp"),
    (b"int64-rv32.lisp", b"rv32em", b"support/int64-rv32e.lisp"),
    (
        b"int64-rv32.lisp",
        b"rv32emc_xcheriot",
        b"support/int64-cheriot.lisp",
    ),
    (b"int128-rv32.lisp", b"rv32im", b"support/int128-rv32.lisp"),
    (b"int128-rv64.lisp", b"rv64im", b"support/int128-rv64.lisp"),
];

pub struct Path {
    bytes: [u8; PATH],
    length: usize,
}

impl Path {
    pub fn of(parts: &[&[u8]]) -> Result<Path, Problem> {
        let mut p = Path {
            bytes: [0; PATH],
            length: 0,
        };
        let mut i = 0;
        while i < parts.len() {
            let s = parts[i];
            if p.length + s.len() > PATH {
                return Err(Problem::new(b"Q001", &[b"path too long"]));
            }
            p.bytes[p.length..p.length + s.len()].copy_from_slice(s);
            p.length += s.len();
            i += 1;
        }
        Ok(p)
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

fn bin_directory(system: &mut System) -> Result<Path, Problem> {
    let mut b = [0u8; PATH];
    let n = match system.program(&mut b) {
        Some(n) => n,
        None => return Err(Problem::new(b"Q001", &[b"cannot find this program's path"])),
    };
    let mut end = 0;
    let mut i = 0;
    while i < n {
        if b[i] == b'/' {
            end = i;
        }
        i += 1;
    }
    if end == 0 {
        return Path::of(&[b"."]);
    }
    Path::of(&[&b[..end]])
}

fn failed(what: &[u8], path: &[u8]) -> Problem {
    Problem::new(b"Q001", &[what, path])
}

fn step(system: &mut System, program: &[u8], target: &[u8], input: &[u8], output: &[u8]) -> bool {
    let arguments: [&[u8]; 9] = [
        b"--target",
        target,
        b"--code-model",
        b"medany",
        b"--environment",
        b"freestanding",
        input,
        b"-o",
        output,
    ];
    match system.spawn(program, &arguments) {
        Ok(status) => status == 0,
        Err(_) => false,
    }
}

pub fn runtime(system: &mut System, tables: &[u8]) -> Result<u8, Problem> {
    let bin = bin_directory(system)?;
    let lisp = Path::of(&[bin.get(), b"/cap-lisp"])?;
    let opt = Path::of(&[bin.get(), b"/cap-opt"])?;
    let mut i = 0;
    while i < PARTS.len() {
        let (source, target, output) = PARTS[i];
        let input = Path::of(&[tables, b"/runtime/src/", source])?;
        let dest = Path::of(&[tables, b"/runtime/", output])?;
        let optimised = Path::of(&[dest.get(), b".opt"])?;
        let emitted = Path::of(&[dest.get(), b".emit"])?;
        let lowered = Path::of(&[dest.get(), b".lowered"])?;
        let mut failure: &[u8] = b"";
        if !step(system, opt.get(), target, input.get(), optimised.get()) {
            failure = b"cap-opt failed for ";
        } else if !step(system, lisp.get(), target, optimised.get(), emitted.get()) {
            failure = b"cap-lisp failed for ";
        } else if !step(system, opt.get(), target, emitted.get(), lowered.get()) {
            failure = b"cap-opt failed on the assembly LISP of ";
        }
        let copied = if failure.is_empty() {
            copy_with_header(system, lowered.get(), dest.get(), source, target)
        } else {
            Err(failed(failure, input.get()))
        };
        let _ = system.remove(optimised.get());
        let _ = system.remove(emitted.get());
        let _ = system.remove(lowered.get());
        copied?;
        i += 1;
    }
    Ok(0)
}

fn copy_with_header(
    system: &mut System,
    from: &[u8],
    dest: &[u8],
    source: &[u8],
    target: &[u8],
) -> Result<(), Problem> {
    let input = match system.open(from, Access::Read) {
        Ok(f) => f,
        Err(_) => return Err(failed(b"cannot read ", from)),
    };
    let output = match system.open(dest, Access::Write) {
        Ok(f) => f,
        Err(_) => {
            system.close(input);
            return Err(failed(b"cannot write ", dest));
        }
    };
    let _ = (source, target);
    let header: [&[u8]; 2] = [
        b";; Copyright 3bian Limited and Contributors.\n",
        b";; SPDX-License-Identifier: MIT\n\n",
    ];
    let mut result = Ok(());
    let mut k = 0;
    while k < header.len() && result.is_ok() {
        if system.write(output, header[k]).is_err() {
            result = Err(failed(b"cannot write ", dest));
        }
        k += 1;
    }
    let mut buffer = [0u8; 4096];
    let mut more = result.is_ok();
    while more {
        match system.read(input, &mut buffer) {
            Ok(0) => more = false,
            Ok(n) => {
                if system.write(output, &buffer[..n]).is_err() {
                    result = Err(failed(b"cannot write ", dest));
                    more = false;
                }
            }
            Err(_) => {
                result = Err(failed(b"cannot read ", from));
                more = false;
            }
        }
    }
    system.close(input);
    system.close(output);
    result
}
