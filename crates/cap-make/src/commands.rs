// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::plan::{Operation, Plan, TARGET, Tool};
use crate::print::Out;
use crate::problem::Problems;
use crate::resolve::Resolved;
use crate::value::{NONE, PATH, Store};
use cap_common::system::system::System;
use cap_common::text::path::{dirname, join};
use cap_common::text::words::copy;
use cap_common::window::input::Input;
use cap_common_elf::reader::Reader;

fn operation(system: &mut System, store: &Store, op: &Operation, out: &mut Out) {
    out.put(system, b"(operation ");
    out.string(system, op.id());
    out.put(system, b"\n  {:tool ");
    out.put(
        system,
        match op.tool {
            Tool::Internal => b":cap-make" as &[u8],
            Tool::Cap => b":cap",
        },
    );
    out.put(system, b", :program ");
    out.string(system, op.program());
    let lists: [(&[u8], usize); 3] = [(b":arguments", 0), (b":inputs", 1), (b":outputs", 2)];
    let mut l = 0;
    while l < 3 {
        out.put(system, b"\n   ");
        out.put(system, lists[l].0);
        out.put(system, b" [");
        let words = match lists[l].1 {
            0 => &op.arguments,
            1 => &op.inputs,
            _ => &op.outputs,
        };
        let mut i = 0;
        while i < words.count() {
            if i > 0 {
                out.put(system, b" ");
            }
            out.string(system, words.get(i));
            i += 1;
        }
        out.put(system, b"]");
        l += 1;
    }
    if op.origin.file != u16::MAX {
        out.put(system, b"\n   :origin {:file ");
        out.string(system, store.path(op.origin.file));
        out.put(system, b", :line ");
        out.number(system, op.origin.line as u64);
        out.put(system, b", :column ");
        out.number(system, op.origin.column as u64);
        out.put(system, b"}");
    }
    out.put(system, b"})\n");
}

pub fn plan(system: &mut System, store: &Store, plan: &Plan, out: &mut Out) {
    out.put(system, b";; cap-make's plan for a clean build.\n");
    let mut i = 0;
    while i < plan.count() {
        let op = plan.get(i);
        operation(system, store, &op, out);
        i += 1;
    }
}

pub fn explain(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    plan: &Plan,
    id: &[u8],
    out: &mut Out,
) -> i32 {
    let index = match plan.find(id) {
        Some(i) => i,
        None => {
            problems.parts(system, store, NONE, b"B014", &[id]);
            return 2;
        }
    };
    let op = plan.get(index);
    operation(system, store, &op, out);
    let mut k = 0;
    while k < op.inputs.count() {
        let input = op.inputs.get(k);
        out.put(system, b"(input ");
        out.string(system, input);
        match plan.producer(input) {
            Some(p) => {
                let prod = plan.get(p);
                out.put(system, b" {:made-by ");
                out.string(system, prod.id());
                out.put(system, b"})\n");
            }
            None => out.put(system, b" {:source true})\n"),
        }
        k += 1;
    }
    0
}

pub fn clean(
    system: &mut System,
    plan: &Plan,
    build: &[u8],
    quiet: bool,
    color: cap_common::report::color::Color,
) -> i32 {
    let colored = color.enabled(system, cap_common::system::file::File::ERROR);
    let mut i = 0;
    while i < plan.count() {
        let op = plan.get(i);
        let mut k = 0;
        while k < op.outputs.count() {
            let path = op.outputs.get(k);
            if system.remove(path).is_ok() && !quiet {
                if colored {
                    let _ = system.write(
                        cap_common::system::file::File::ERROR,
                        cap_common::report::color::GREEN,
                    );
                }
                let _ = system.write(cap_common::system::file::File::ERROR, b"    Removing");
                if colored {
                    let _ = system.write(
                        cap_common::system::file::File::ERROR,
                        cap_common::report::color::RESET,
                    );
                }
                let _ = system.write(cap_common::system::file::File::ERROR, b" ");
                let _ = system.write(cap_common::system::file::File::ERROR, path);
                let _ = system.write(cap_common::system::file::File::ERROR, b"\n");
            }
            k += 1;
        }
        i += 1;
    }
    let mut p = [0u8; PATH];
    let n = join(build, b"record.lisp", &mut p).unwrap_or(0);
    let _ = system.remove(&p[..n]);
    let n = join(build, b"resolved.lisp", &mut p).unwrap_or(0);
    let _ = system.remove(&p[..n]);
    0
}

pub fn size(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    path: &[u8],
    out: &mut Out,
) -> i32 {
    let file = match system.open(path, cap_common::system::access::Access::Read) {
        Ok(f) => f,
        Err(_) => {
            problems.parts(
                system,
                store,
                NONE,
                b"B001",
                &[path, b" cannot be opened; build it first"],
            );
            return 1;
        }
    };
    let mut input = match Input::new(system, file, None, 2) {
        Ok(i) => i,
        Err(_) => {
            system.close(file);
            return 1;
        }
    };
    let status = sections(system, &mut input, path, out);
    input.finish();
    system.close(file);
    if status != 0 {
        problems.parts(
            system,
            store,
            NONE,
            b"B001",
            &[path, b" is not an ELF file cap-make can read"],
        );
    }
    status
}

fn sections(system: &mut System, input: &mut Input, path: &[u8], out: &mut Out) -> i32 {
    let reader = match Reader::new(system, input, 0) {
        Ok(r) => r,
        Err(_) => return 1,
    };
    let header = reader.header();
    let names = match reader.section(system, input, header.names) {
        Ok(s) => s,
        Err(_) => return 1,
    };
    out.put(system, b"(sizes ");
    out.string(system, path);
    out.put(system, b"\n  {");
    let mut total = 0u64;
    let mut first = true;
    let mut i = 1;
    while i < header.section_count {
        let section = match reader.section(system, input, i) {
            Ok(s) => s,
            Err(_) => return 1,
        };
        if section.flags.has(cap_common_elf::flags::Flags::ALLOC) && section.size > 0 {
            let mut name = [0u8; 256];
            let n = reader
                .name(system, input, &names, section.name, &mut name)
                .unwrap_or(0);
            if !first {
                out.put(system, b"\n   ");
            }
            first = false;
            out.string(system, &name[..n]);
            out.put(system, b" ");
            out.number(system, section.size);
            total += section.size;
        }
        i += 1;
    }
    out.put(system, b"}\n  :total ");
    out.number(system, total);
    out.put(system, b")\n");
    0
}

pub fn run(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    resolved: &Resolved,
    image: &[u8],
) -> i32 {
    let run = if resolved.board == NONE {
        NONE
    } else {
        let board = Resolved::body(store, resolved.board);
        store.lookup(board, b":run")
    };
    let target = if run != NONE {
        store.lookup(run, b":target")
    } else {
        NONE
    };
    let target: &[u8] = if target != NONE {
        store.text(target)
    } else {
        let ft = store.lookup(Resolved::body(store, resolved.firmware), b":target");
        if ft != NONE {
            store.text(ft)
        } else {
            let pt = store.lookup(Resolved::body(store, resolved.project), b":target");
            if pt != NONE { store.text(pt) } else { TARGET }
        }
    };
    let mut own = [0u8; PATH];
    let on = system.program(&mut own).unwrap_or(0);
    let folder = dirname(&own[..on]);
    let mut program = [0u8; PATH];
    let pn = join(
        if folder.is_empty() { b"." } else { folder },
        b"cap-riscv",
        &mut program,
    )
    .unwrap_or(0);
    let mut words = [[0u8; PATH]; 34];
    let mut lengths = [0usize; 34];
    let mut n = 0;
    lengths[n] = copy(&mut words[n], b"--target");
    n += 1;
    lengths[n] = copy(&mut words[n], target);
    n += 1;
    let options = if run == NONE {
        NONE
    } else {
        store.lookup(run, b":options")
    };
    let mut e = if options == NONE {
        NONE
    } else {
        store.first(options)
    };
    while e != NONE && n < 33 {
        lengths[n] = copy(&mut words[n], store.text(e));
        n += 1;
        e = store.next(e);
    }
    lengths[n] = copy(&mut words[n], image);
    n += 1;
    let mut slices: [&[u8]; 34] = [b""; 34];
    let mut i = 0;
    while i < n {
        slices[i] = &words[i][..lengths[i]];
        i += 1;
    }
    match system.spawn(&program[..pn], &slices[..n]) {
        Ok(status) => status,
        Err(_) => {
            problems.parts(
                system,
                store,
                NONE,
                b"B011",
                &[b"cap-riscv cannot be started from ", &program[..pn]],
            );
            1
        }
    }
}
