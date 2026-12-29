// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::tool::Tool as Runner;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::number::hex;
use cap_common::text::path::join;
use cap_common::text::words::{append, copy};
use cap_common::window::input::Input;
use cap_common_elf::binding::Binding;
use cap_common_elf::reader::Reader;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;
use crate::plan::{Operation, Plan, TARGET, Tool};
use crate::print::Out;
use crate::problem::Problems;
use crate::resolve::Resolved;
use crate::value::{NONE, PATH, Shape, Store};

pub const MAX_GUARDS: usize = 32;

pub fn audit(
    system: &mut System,
    store: &Store,
    problems: &mut Problems,
    image: &[u8],
    strict: bool,
    color: cap_common::report::color::Color,
) -> i32 {
    let mut manifest = [0u8; PATH];
    let mn = match cap_common::text::path::concat(&[image, b".build.lisp"], &mut manifest) {
        Some(n) => n,
        None => {
            problems.parts(
                system,
                store,
                NONE,
                b"B001",
                &[image, b".build.lisp path too long"],
            );
            return 1;
        }
    };
    let manifest_slice = &manifest[..mn];
    let runner = match Runner::find_as(system, b"cap-make") {
        Some(r) => r,
        None => match Runner::from_directory(b".", b"cap-make") {
            Some(r) => r,
            None => return 1,
        },
    };
    let color_val: &[u8] = match color {
        cap_common::report::color::Color::Automatic => b"auto",
        cap_common::report::color::Color::Always => b"always",
        cap_common::report::color::Color::Never => b"never",
    };

    let mut infer_bin = [0u8; PATH];
    let in_len = runner.path(b"cap-infer", &mut infer_bin).unwrap_or(0);
    let infer_args: [&[u8]; 4] = [b"--color", color_val, b"--manifest", manifest_slice];
    let infer_rc = match runner.spawn(system, b"cap-infer", &infer_args) {
        Ok(rc) => rc,
        Err(_) => {
            problems.parts(
                system,
                store,
                NONE,
                b"B011",
                &[b"cap-infer cannot be started from ", &infer_bin[..in_len]],
            );
            return 1;
        }
    };
    if infer_rc != 0 {
        return infer_rc;
    }

    let mut policy_bin = [0u8; PATH];
    let pn_len = runner.path(b"cap-policy", &mut policy_bin).unwrap_or(0);
    let policy_res = if strict {
        let args: [&[u8]; 5] = [
            b"--color",
            color_val,
            b"--strict",
            b"--manifest",
            manifest_slice,
        ];
        runner.spawn(system, b"cap-policy", &args)
    } else {
        let args: [&[u8]; 4] = [b"--color", color_val, b"--manifest", manifest_slice];
        runner.spawn(system, b"cap-policy", &args)
    };
    match policy_res {
        Ok(rc) => rc,
        Err(_) => {
            problems.parts(
                system,
                store,
                NONE,
                b"B011",
                &[b"cap-policy cannot be started from ", &policy_bin[..pn_len]],
            );
            1
        }
    }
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

pub fn elf_guard_regions(
    system: &mut System,
    path: &[u8],
    out: &mut [(u64, u64); MAX_GUARDS],
) -> usize {
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return 0,
    };
    let mut input = match Input::new(system, file, None, 2) {
        Ok(i) => i,
        Err(_) => {
            system.close(file);
            return 0;
        }
    };
    let count = read_elf_guards(system, &mut input, out);
    input.finish();
    system.close(file);
    count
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

pub fn firmware_uses_guard_pages(store: &Store, resolved: &Resolved) -> bool {
    let fw = Resolved::body(store, resolved.firmware);
    if is_true(store, store.lookup(fw, b":guard-pages")) {
        return true;
    }
    let threads = store.lookup(fw, b":threads");
    if threads == NONE {
        return false;
    }
    let mut t = store.first(threads);
    while t != NONE {
        if is_true(store, store.lookup(t, b":guard-page")) {
            return true;
        }
        t = store.next(t);
    }
    false
}

pub fn format_guard_spec(address: u64, size: u64, out: &mut [u8]) -> usize {
    let mut a = [0u8; 24];
    let an = hex(address, b"0x", &mut a);
    let mut s = [0u8; 24];
    let sn = hex(size, b"0x", &mut s);
    let n = append(out, 0, &a[..an]);
    let n = append(out, n, b",");
    let n = append(out, n, &s[..sn]);
    append(out, n, b",perm=none")
}

fn is_true(store: &Store, node: u32) -> bool {
    node != NONE && store.shape(node) == Shape::Boolean && store.get(node).value != 0
}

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

fn read_elf_guards(
    system: &mut System,
    input: &mut Input,
    out: &mut [(u64, u64); MAX_GUARDS],
) -> usize {
    let reader = match Reader::new(system, input, 0) {
        Ok(r) => r,
        Err(_) => return 0,
    };
    let header = reader.header();
    let names = match reader.section(system, input, header.names) {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let mut count = 0;
    let mut symtab_index = None;
    let mut i = 1;
    while i < header.section_count {
        let section = match reader.section(system, input, i) {
            Ok(s) => s,
            Err(_) => return count,
        };
        if section.kind == SectionType::Symtab {
            symtab_index = Some(i);
        }
        if section.size > 0 && count < MAX_GUARDS {
            let mut name = [0u8; 256];
            let n = reader
                .name(system, input, &names, section.name, &mut name)
                .unwrap_or(0);
            if name[..n].starts_with(b".guard_stack_") {
                out[count] = (section.address, section.size);
                count += 1;
            }
        }
        i += 1;
    }
    if count > 0 {
        return count;
    }
    let sym_idx = match symtab_index {
        Some(idx) => idx,
        None => return 0,
    };
    let symtab = match reader.section(system, input, sym_idx) {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let strtab = match reader.section(system, input, symtab.link) {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let mut labels = [[0u8; 64]; MAX_GUARDS];
    let mut label_lens = [0usize; MAX_GUARDS];
    let mut starts = [0u64; MAX_GUARDS];
    let mut has_start = [false; MAX_GUARDS];
    let mut ends = [0u64; MAX_GUARDS];
    let mut has_end = [false; MAX_GUARDS];
    let mut tracked = 0usize;
    let mut batch = [Symbol::new(0, Binding::Local, 0, 0, 0); 32];
    let mut first = 0u64;
    while let Ok(got) = reader.symbols(system, input, &symtab, first, &mut batch) {
        if got == 0 {
            break;
        }
        let mut k = 0;
        while k < got {
            let sym = batch[k];
            k += 1;
            let mut name = [0u8; 256];
            let n = reader
                .name(system, input, &strtab, sym.name, &mut name)
                .unwrap_or(0);
            let slice = &name[..n];
            if !slice.starts_with(b"__guard_stack_") {
                continue;
            }
            let rest = &slice[14..];
            let (label, is_start) = if rest.ends_with(b"_start") && rest.len() > 6 {
                (&rest[..rest.len() - 6], true)
            } else if rest.ends_with(b"_end") && rest.len() > 4 {
                (&rest[..rest.len() - 4], false)
            } else {
                continue;
            };
            if label.len() > 64 {
                continue;
            }
            let mut slot = tracked;
            let mut j = 0;
            while j < tracked {
                if &labels[j][..label_lens[j]] == label {
                    slot = j;
                    break;
                }
                j += 1;
            }
            if slot == tracked {
                if tracked >= MAX_GUARDS {
                    continue;
                }
                labels[tracked][..label.len()].copy_from_slice(label);
                label_lens[tracked] = label.len();
                tracked += 1;
            }
            if is_start {
                starts[slot] = sym.value;
                has_start[slot] = true;
            } else {
                ends[slot] = sym.value;
                has_end[slot] = true;
            }
        }
        first += got as u64;
    }
    let mut j = 0;
    while j < tracked && count < MAX_GUARDS {
        if has_start[j] && has_end[j] && ends[j] > starts[j] {
            out[count] = (starts[j], ends[j] - starts[j]);
            count += 1;
        }
        j += 1;
    }
    count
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
    let runner = match Runner::find_as(system, b"cap-make") {
        Some(r) => r,
        None => match Runner::from_directory(b".", b"cap-make") {
            Some(r) => r,
            None => return 1,
        },
    };
    let mut program = [0u8; PATH];
    let pn = runner.path(b"cap-riscv", &mut program).unwrap_or(0);
    let mut words = [[0u8; PATH]; 128];
    let mut lengths = [0usize; 128];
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
    while e != NONE && n < 127 {
        lengths[n] = copy(&mut words[n], store.text(e));
        n += 1;
        e = store.next(e);
    }
    if firmware_uses_guard_pages(store, resolved) {
        let mut guards = [(0u64, 0u64); MAX_GUARDS];
        let guard_count = elf_guard_regions(system, image, &mut guards);
        let mut g = 0;
        while g < guard_count && n + 2 < 128 {
            lengths[n] = copy(&mut words[n], b"--guard");
            n += 1;
            lengths[n] = format_guard_spec(guards[g].0, guards[g].1, &mut words[n]);
            n += 1;
            g += 1;
        }
    }
    lengths[n] = copy(&mut words[n], image);
    n += 1;
    let mut slices: [&[u8]; 128] = [b""; 128];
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
