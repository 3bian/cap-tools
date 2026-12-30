// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::commands::Commands;
use cap_common::command::words::Words;
use cap_common::language::{Converter, Language};
use cap_common::runtime;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::target::environment::Environment;
use cap_common::text::number::decimal;
use cap_common::text::path::concat;
use cap_common::text::path::{basename, dirname};
use crate::cache::{Cache, file_contains};
use crate::driver::{Options, PATH, Tool, format_clojure_in_place, problem, report, run_all};
use crate::driver_build::{
    converter, full, keep, link_rust_objects, remove_all, status, step, words,
};

const CONTRACTS: usize = 1024;
const LIST: usize = 65536;
const MODULES: usize = 256;
const TESTS: usize = 512;

struct Crate {
    names: Words,
    files: Words,
    folders: Words,
    tests: Words,
    test_modules: [usize; TESTS],
    marks: Words,
}

fn add_all(to: &mut Words, from: &Words, skip: usize) -> bool {
    let mut i = 0;
    while i < from.count() {
        if i != skip && !to.add(from.get(i)) {
            return false;
        }
        i += 1;
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn add_module(
    system: &mut System,
    o: &Options,
    k: &mut Crate,
    parent: &[u8],
    file: &[u8],
    folder: &[u8],
    child: &[u8],
    given: &[u8],
) -> i32 {
    if k.names.count() == MODULES {
        report(
            system,
            &o.common,
            b"C002",
            b"more than 256 module files in one crate",
        );
        return 2;
    }
    let mut slashed = [0u8; 256];
    let cn = if child.len() > 256 { 256 } else { child.len() };
    let mut i = 0;
    while i < cn {
        slashed[i] = if child[i] == b'.' { b'/' } else { child[i] };
        i += 1;
    }
    let s = &slashed[..cn];
    let mut path = [0u8; PATH];
    let mut sub = [0u8; PATH];
    let mut pn = 0;
    let mut sn = 0;
    if !given.is_empty() {
        pn = concat(&[dirname(file), b"/", given], &mut path).unwrap_or(0);
        let d = dirname(&path[..pn]);
        let dl = d.len();
        let mut copy_of = [0u8; PATH];
        copy_of[..dl].copy_from_slice(d);
        sn = concat(&[&copy_of[..dl]], &mut sub).unwrap_or(0);
    } else {
        let one = concat(&[folder, b"/", s, b".rs"], &mut path).unwrap_or(0);
        if one > 0 && exists(system, &path[..one]) {
            pn = one;
        } else {
            let two = concat(&[folder, b"/", s, b"/mod.rs"], &mut path).unwrap_or(0);
            if two > 0 && exists(system, &path[..two]) {
                pn = two;
            }
        }
        if pn > 0 {
            sn = concat(&[folder, b"/", s], &mut sub).unwrap_or(0);
        }
    }
    if pn == 0 || !exists(system, &path[..pn]) {
        problem(
            system,
            &o.common,
            b"C006",
            &[
                b"no file for module `",
                child,
                b"` of `",
                parent,
                b"` (",
                folder,
                b"/",
                s,
                b".rs or ",
                s,
                b"/mod.rs)",
            ],
        );
        return 1;
    }
    let mut nb = [0u8; PATH];
    let nl = concat(&[parent, b".", child], &mut nb).unwrap_or(0);
    if nl == 0 || !k.names.add(&nb[..nl]) || !k.files.add(&path[..pn]) || !k.folders.add(&sub[..sn])
    {
        report(
            system,
            &o.common,
            b"C002",
            b"the crate's module list is too long",
        );
        return 2;
    }
    0
}

fn copy(system: &mut System, from: &[u8], to: &[u8]) -> bool {
    let input = match system.open(from, Access::Read) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let output = match system.open(to, Access::Write) {
        Ok(f) => f,
        Err(_) => {
            system.close(input);
            return false;
        }
    };
    let mut buffer = [0u8; 4096];
    let mut ok = true;
    loop {
        match system.read(input, &mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                if system.write(output, &buffer[..n]).is_err() {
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
    system.close(input);
    system.close(output);
    ok
}

fn crate_name(o: &Options, root: &[u8], out: &mut [u8; 256]) -> usize {
    if o.crate_name_length > 0 {
        out[..o.crate_name_length].copy_from_slice(&o.crate_name[..o.crate_name_length]);
        return o.crate_name_length;
    }
    let file = basename(root);
    let stem = if file.len() > 3 && &file[file.len() - 3..] == b".rs" {
        &file[..file.len() - 3]
    } else {
        file
    };
    let n = if stem.len() > 256 { 256 } else { stem.len() };
    let mut i = 0;
    while i < n {
        out[i] = if stem[i] == b'-' { b'_' } else { stem[i] };
        i += 1;
    }
    n
}

fn dep_info(system: &mut System, o: &Options, output: &[u8], k: &Crate) -> i32 {
    let mut text = [0u8; LIST];
    let mut n = 0;
    let mut ok = output.len() < LIST;
    if ok {
        text[..output.len()].copy_from_slice(output);
        n = output.len();
        text[n] = b':';
        n += 1;
    }
    let mut m = 0;
    while ok && m < k.files.count() {
        let f = k.files.get(m);
        if n + f.len() + 2 > LIST {
            ok = false;
        } else {
            text[n] = b' ';
            text[n + 1..n + 1 + f.len()].copy_from_slice(f);
            n += f.len() + 1;
        }
        m += 1;
    }
    if !ok {
        report(
            system,
            &o.common,
            b"C002",
            b"the crate's file list is too long for --dep-info",
        );
        return 2;
    }
    text[n] = b'\n';
    n += 1;
    let path = &o.dep_info[..o.dep_info_length];
    if !write_all(system, path, &text[..n]) {
        report(system, &o.common, b"C006", path);
        return 1;
    }
    0
}

#[allow(clippy::too_many_arguments)]
fn discover(
    system: &mut System,
    o: &Options,
    tool: &Tool,
    temp: &[u8],
    base: &[u8],
    v: &Converter,
    flags: &Words,
    k: &mut Crate,
    made: &mut Words,
) -> i32 {
    let mut lb = [0u8; PATH];
    let ln = match concat(&[temp, b"/", base, b".modules"], &mut lb) {
        Some(n) => n,
        None => return full(system, o, made),
    };
    let list = &lb[..ln];
    if !keep(made, list) {
        return full(system, o, made);
    }
    let mut m = 0;
    while m < k.names.count() {
        let mut name = [0u8; PATH];
        let mut file = [0u8; PATH];
        let mut folder = [0u8; PATH];
        let nn = k.names.get(m).len();
        name[..nn].copy_from_slice(k.names.get(m));
        if runtime::system_shim_contract(&name[..nn]).is_some() {
            m += 1;
            continue;
        }
        let fln = k.files.get(m).len();
        file[..fln].copy_from_slice(k.files.get(m));
        let fdn = k.folders.get(m).len();
        folder[..fdn].copy_from_slice(k.folders.get(m));
        let mut c = Commands::new();
        c.runner = b"cap";
        importer(o, &mut c, v, b"modules", temp, flags, &name[..nn]);
        c.arg(b"-o");
        c.arg(list);
        c.arg(&file[..fln]);
        if c.full() {
            return full(system, o, made);
        }
        if run_all(system, tool, &c) != 0 {
            return 1;
        }
        let mut text = [0u8; LIST];
        let n = match read_all(system, list, &mut text) {
            Some(n) => n,
            None => {
                report(system, &o.common, b"C006", list);
                return 1;
            }
        };
        let mut start = 0;
        while start < n {
            let mut end = start;
            while end < n && text[end] != b'\n' {
                end += 1;
            }
            let line = &text[start..end];
            start = end + 1;
            if line.len() > 4 && &line[..4] == b"mod " {
                let rest = &line[4..];
                let mut space = 0;
                while space < rest.len() && rest[space] != b' ' {
                    space += 1;
                }
                let child = &rest[..space];
                let given = if space < rest.len() {
                    &rest[space + 1..]
                } else {
                    b"" as &[u8]
                };
                let status = add_module(
                    system,
                    o,
                    k,
                    &name[..nn],
                    &file[..fln],
                    &folder[..fdn],
                    child,
                    given,
                );
                if status != 0 {
                    return status;
                }
            } else if line.len() > 5 && &line[..5] == b"test " {
                let rest = &line[5..];
                let mut space = 0;
                while space < rest.len() && rest[space] != b' ' {
                    space += 1;
                }
                let t = k.tests.count();
                if t == TESTS {
                    report(
                        system,
                        &o.common,
                        b"C002",
                        b"more than 512 #[test] functions in one crate",
                    );
                    return 2;
                }
                if !k.tests.add(&rest[..space]) || !k.marks.add(&rest[space..]) {
                    return full(system, o, made);
                }
                k.test_modules[t] = m;
            }
        }
        m += 1;
    }
    0
}

fn display(module: &[u8], test: &[u8], out: &mut [u8; 1024]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < module.len() && module[i] != b'.' {
        i += 1;
    }
    let parts: [&[u8]; 2] = [
        if i < module.len() {
            &module[i + 1..]
        } else {
            b""
        },
        test,
    ];
    let mut p = 0;
    while p < 2 {
        let part = parts[p];
        if !part.is_empty() {
            if n > 0 && n + 2 < out.len() {
                out[n] = b':';
                out[n + 1] = b':';
                n += 2;
            }
            let mut j = 0;
            while j < part.len() && n + 2 < out.len() {
                if part[j] == b'.' {
                    out[n] = b':';
                    out[n + 1] = b':';
                    n += 2;
                } else {
                    out[n] = part[j];
                    n += 1;
                }
                j += 1;
            }
        }
        p += 1;
    }
    n
}

fn exists(system: &mut System, path: &[u8]) -> bool {
    system.size(path).is_ok()
}

fn externs(system: &mut System, o: &Options, faces: &mut Words, libraries: &mut Words) -> i32 {
    let mut e = 0;
    while e < o.externs.count() {
        let given = o.externs.get(e);
        e += 1;
        let mut eq = 0;
        while eq < given.len() && given[eq] != b'=' {
            eq += 1;
        }
        if eq == 0 || eq + 1 >= given.len() {
            problem(
                system,
                &o.common,
                b"C002",
                &[b"--extern takes NAME=PATH, not `", given, b"`"],
            );
            return 2;
        }
        let path = &given[eq + 1..];
        if !libraries.add(path) {
            report(system, &o.common, b"C002", b"too many --extern crates");
            return 2;
        }
        let mut lb = [0u8; PATH];
        let ln = concat(&[path, b".cap/modules"], &mut lb).unwrap_or(0);
        let mut text = [0u8; LIST];
        let n = match read_all(system, &lb[..ln], &mut text) {
            Some(n) => n,
            None => {
                problem(
                    system,
                    &o.common,
                    b"C006",
                    &[
                        b"no interfaces for --extern `",
                        given,
                        b"`: ",
                        &lb[..ln],
                        b" cannot be read (was it built by cap?)",
                    ],
                );
                return 1;
            }
        };
        let mut start = 0;
        while start < n {
            let mut end = start;
            while end < n && text[end] != b'\n' {
                end += 1;
            }
            if end > start {
                let mut fb = [0u8; PATH];
                let fln = concat(&[path, b".cap/", &text[start..end]], &mut fb).unwrap_or(0);
                if fln == 0 || !faces.add(&fb[..fln]) {
                    report(system, &o.common, b"C002", b"too many --extern interfaces");
                    return 2;
                }
            }
            start = end + 1;
        }
    }
    0
}

fn importer(
    o: &Options,
    c: &mut Commands,
    v: &Converter,
    pass: &[u8],
    temp: &[u8],
    flags: &Words,
    module: &[u8],
) {
    converter(o, c, v, pass, temp);
    words(c, flags);
    c.arg(b"--module");
    c.arg(module);
}

#[allow(clippy::too_many_arguments)]
fn interfaces_for(
    system: &mut System,
    temp: &[u8],
    base: &[u8],
    count: usize,
    m: usize,
    first: bool,
    externs: &Words,
    out: &mut Words,
) -> bool {
    let mut j = 0;
    while j < count {
        if j != m {
            let mut b = [0u8; PATH];
            let n = unit(
                temp,
                base,
                b"m",
                j,
                if first { b".i1" } else { b".cpi" },
                &mut b,
            );
            if n > 0 && exists(system, &b[..n]) && !out.add(&b[..n]) {
                return false;
            }
        }
        j += 1;
    }
    j = 0;
    while j < externs.count() {
        if !out.add(externs.get(j)) {
            return false;
        }
        j += 1;
    }
    true
}

pub fn list_files(system: &mut System, o: &Options, tool: &Tool, out: &mut Words) {
    if o.inputs.count() != 1 {
        return;
    }
    let root = o.inputs.get(0);
    let v = match Language::Rust.converter() {
        Some(v) => v,
        None => {
            let _ = out.add(root);
            return;
        }
    };
    let mut nb = [0u8; 256];
    let nl = crate_name(o, root, &mut nb);
    let edition: &[u8] = if o.edition_length > 0 {
        &o.edition[..o.edition_length]
    } else {
        b"2024"
    };
    let mut flags = Words::new();
    let _ = flags.add(b"--edition") && flags.add(edition);
    let mut i = 0;
    while i < o.cfg.count() {
        let _ = flags.add(b"--cfg") && flags.add(o.cfg.get(i));
        i += 1;
    }
    if o.test {
        let _ = flags.add(b"--test") && flags.add(b"--cfg") && flags.add(b"test");
    }
    let mut k = Crate {
        names: Words::new(),
        files: Words::new(),
        folders: Words::new(),
        tests: Words::new(),
        test_modules: [0; TESTS],
        marks: Words::new(),
    };
    if !k.names.add(&nb[..nl]) || !k.files.add(root) || !k.folders.add(dirname(root)) {
        let _ = out.add(root);
        return;
    }
    let temp = o.common.temp_dir(dirname(root));
    let mut made = Words::new();
    let rc = discover(
        system,
        o,
        tool,
        temp,
        b"cap-watch",
        v,
        &flags,
        &mut k,
        &mut made,
    );
    remove_all(system, &made);
    if rc != 0 {
        let _ = out.add(root);
        return;
    }
    let mut m = 0;
    while m < k.files.count() {
        let _ = out.add(k.files.get(m));
        m += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn lower(
    system: &mut System,
    o: &Options,
    tool: &Tool,
    cache: &Cache,
    module_file: &[u8],
    temp: &[u8],
    source: &[u8],
    lisp_stem: &[u8],
    stem: &[u8],
    interfaces: &Words,
    link: bool,
    made: &mut Words,
    objects: &mut Words,
) -> i32 {
    let lowered_suffix: &[u8] = if link { b".s.lisp" } else { b".checked.lisp" };
    let suffixes: [&[u8]; 4] = [b".opt.lisp", lowered_suffix, b".s.opt.lisp", b".o"];
    let mut paths = [[0u8; PATH]; 4];
    let mut lengths = [0usize; 4];
    let mut i = 0;
    while i < 4 {
        let dir_stem = if i < 3 { lisp_stem } else { stem };
        lengths[i] = match concat(&[dir_stem, suffixes[i]], &mut paths[i]) {
            Some(n) => n,
            None => return full(system, o, made),
        };
        i += 1;
    }
    let optimised = &paths[0][..lengths[0]];
    let lowered = &paths[1][..lengths[1]];
    let lowered_optimised = &paths[2][..lengths[2]];
    let object = &paths[3][..lengths[3]];
    let label = &o.target.given[..o.target.given_length];
    let mut s3_key = cache.key(if link { b"crate-build" } else { b"crate-check" });
    let can_cache = cache.active && !file_contains(system, source, b"include-bytes") && {
        s3_key.add_words(b"target", &o.target_flags);
        s3_key.add_u64(if o.release { 1 } else { 0 });
        if !link {
            s3_key.add_bytes(b"only", o.only());
        }
        let mut ok_k = s3_key.add_file(system, b"src", source);
        let mut j = 0;
        while ok_k && j < interfaces.count() {
            ok_k = s3_key.add_file(system, b"if", interfaces.get(j));
            j += 1;
        }
        ok_k
    };
    if can_cache {
        if !link && cache.has(system, &s3_key, b".ok") {
            if !module_file.is_empty() {
                status(system, o, b"Cached", &[module_file, b" (", label, b")"]);
            }
            return 0;
        }
        if link && cache.fetch(system, &s3_key, b".o", object) {
            if !keep(objects, object) || !keep(made, object) {
                return full(system, o, made);
            }
            if !module_file.is_empty() {
                status(system, o, b"Cached", &[module_file, b" (", label, b")"]);
            }
            return 0;
        }
    }
    let mut c = Commands::new();
    c.runner = b"cap";
    let mut from: &[u8] = source;
    if o.release {
        step(o, &mut c, b"cap-opt", temp);
        c.arg(b"-o");
        c.arg(optimised);
        c.arg(from);
        from = optimised;
    }
    step(o, &mut c, b"cap-lisp", temp);
    if !link {
        c.arg(b"check");
        if o.only_length > 0 {
            c.arg(b"--only");
            c.arg(o.only());
        }
    }
    if o.defer_cross_tu_warnings {
        c.arg(b"--defer-cross-tu-warnings");
    }
    i = 0;
    while i < interfaces.count() {
        c.arg(b"--interface");
        c.arg(interfaces.get(i));
        i += 1;
    }
    c.arg(b"-o");
    c.arg(lowered);
    c.arg(from);
    if link {
        let mut assembly: &[u8] = lowered;
        if o.release {
            step(o, &mut c, b"cap-opt", temp);
            c.arg(b"-o");
            c.arg(lowered_optimised);
            c.arg(assembly);
            assembly = lowered_optimised;
        }
        step(o, &mut c, b"cap-as", temp);
        c.arg(b"-o");
        c.arg(object);
        c.arg(assembly);
        if !keep(objects, object) || !keep(made, object) {
            return full(system, o, made);
        }
    }
    if c.full() {
        return full(system, o, made);
    }
    if run_all(system, tool, &c) != 0 {
        return 1;
    }
    if can_cache {
        if !link {
            let _ = cache.mark(system, &s3_key, b".ok");
        } else {
            let _ = cache.store(system, &s3_key, b".o", object);
        }
    }
    0
}

fn read_all(system: &mut System, path: &[u8], out: &mut [u8]) -> Option<usize> {
    let f = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return None,
    };
    let mut n = 0;
    let mut ok = true;
    loop {
        if n == out.len() {
            ok = false;
            break;
        }
        match system.read(f, &mut out[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(_) => {
                ok = false;
                break;
            }
        }
    }
    system.close(f);
    if ok { Some(n) } else { None }
}

pub fn run(system: &mut System, o: &Options, tool: &Tool, link: bool) -> i32 {
    if o.inputs.count() != 1 || Language::parse(o.inputs.get(0)) != Some(Language::Rust) {
        report(
            system,
            &o.common,
            b"C002",
            b"--crate-type takes exactly one Rust file, the crate's root",
        );
        return 2;
    }
    if o.facts_length > 0 || o.signatures_length > 0 {
        report(
            system,
            &o.common,
            b"C002",
            b"--facts and --emit-signatures are not taken with --crate-type",
        );
        return 2;
    }
    if link && o.only_length > 0 {
        report(
            system,
            &o.common,
            b"C002",
            b"--only is only valid with cap check",
        );
        return 2;
    }
    let v = match Language::Rust.converter() {
        Some(v) => v,
        None => return 2,
    };
    let root = o.inputs.get(0);
    let library = &o.crate_type[..o.crate_type_length] != b"bin";
    if library && o.test {
        report(
            system,
            &o.common,
            b"C002",
            b"--test builds programs: give --crate-type bin",
        );
        return 2;
    }
    let mut nb = [0u8; 256];
    let nl = crate_name(o, root, &mut nb);
    let name = &nb[..nl];
    let edition: &[u8] = if o.edition_length > 0 {
        &o.edition[..o.edition_length]
    } else {
        b"2024"
    };
    let mut ob = [0u8; PATH];
    let output: &[u8] = if o.output_length > 0 {
        o.output()
    } else if library {
        let n = concat(&[b"lib", name, b".rlib"], &mut ob).unwrap_or(0);
        &ob[..n]
    } else {
        b"a.out"
    };
    let purecap_rv64y = o.target.has(b"cheri")
        && o.target.has(b"purecap")
        && !o.target.has(b"soft-caps")
        && o.target.base.bits() == 64;
    if link
        && !library
        && o.target.environment == Environment::Hosted
        && o.target.capabilities.exist()
        && !purecap_rv64y
    {
        let mut target = [0u8; 2048];
        let n = o.target.name(&mut target);
        problem(
            system,
            &o.common,
            b"C002",
            &[
                b"cap build links a hosted run time only for targets without capabilities, not ",
                &target[..n],
                b"; use --environment freestanding and link your own start-up",
            ],
        );
        return 2;
    }
    let temp = o.common.temp_dir(dirname(output));
    let build_dir = o.build_dir();
    if system.make_directory(build_dir).is_err() {
        report(system, &o.common, b"C006", build_dir);
        return 1;
    }
    let base = basename(output);
    let label = &o.target.given[..o.target.given_length];
    let mut flags = Words::new();
    let mut ok = flags.add(b"--edition") && flags.add(edition);
    let mut i = 0;
    while i < o.cfg.count() {
        ok = ok && flags.add(b"--cfg") && flags.add(o.cfg.get(i));
        i += 1;
    }
    if o.test {
        ok = ok && flags.add(b"--test") && flags.add(b"--cfg") && flags.add(b"test");
    }
    let mut made = Words::new();
    if !ok {
        return full(system, o, &made);
    }
    let mut faces = Words::new();
    let mut libraries = Words::new();
    let e = externs(system, o, &mut faces, &mut libraries);
    if e != 0 {
        return e;
    }
    let mut k = Crate {
        names: Words::new(),
        files: Words::new(),
        folders: Words::new(),
        tests: Words::new(),
        test_modules: [0; TESTS],
        marks: Words::new(),
    };
    if !k.names.add(name) || !k.files.add(root) || !k.folders.add(dirname(root)) {
        return full(system, o, &made);
    }
    let d = discover(system, o, tool, temp, base, v, &flags, &mut k, &mut made);
    if d != 0 {
        remove_all(system, &made);
        return d;
    }
    let count = k.names.count();
    if o.dep_info_length > 0 {
        let d = dep_info(system, o, output, &k);
        if d != 0 {
            remove_all(system, &made);
            return d;
        }
    }
    if count - 1 + faces.count() > CONTRACTS {
        report(
            system,
            &o.common,
            b"C002",
            b"more than 1024 other modules and --extern interfaces: the importer takes at most 1024 contracts",
        );
        remove_all(system, &made);
        return 2;
    }
    let cache = if o.no_cache {
        Cache::inactive()
    } else {
        Cache::open(system, o.cache_dir())
    };
    let mut round = 0;
    while round < 2 {
        let mut m = 0;
        while m < count {
            let mut lisp = [0u8; PATH];
            let mut face = [0u8; PATH];
            let lisp_dir = if round == 0 { temp } else { build_dir };
            let ln = unit(
                lisp_dir,
                base,
                b"m",
                m,
                if round == 0 { b".l1" } else { b".cap.lisp" },
                &mut lisp,
            );
            let fln = unit(
                temp,
                base,
                b"m",
                m,
                if round == 0 { b".i1" } else { b".cpi" },
                &mut face,
            );
            if ln == 0
                || fln == 0
                || (round == 0 && !keep(&mut made, &lisp[..ln]))
                || !keep(&mut made, &face[..fln])
            {
                return full(system, o, &made);
            }
            let mut given = Words::new();
            if round == 1 && !interfaces_for(system, temp, base, count, m, true, &faces, &mut given)
            {
                return full(system, o, &made);
            }
            let mod_file = k.files.get(m);
            let mod_name = k.names.get(m);
            if let Some(contract) = runtime::system_shim_contract(mod_name) {
                if !write_shim_interface(system, mod_name, contract, &lisp[..ln], &face[..fln]) {
                    report(system, &o.common, b"C006", &face[..fln]);
                    remove_all(system, &made);
                    return 1;
                }
                m += 1;
                continue;
            }
            let mut r_key = cache.key(if round == 0 { b"crate-r0" } else { b"crate-r1" });
            let can_cache =
                cache.active && !file_contains(system, mod_file, b"include_bytes!") && {
                    r_key.add_words(b"target", &o.target_flags);
                    r_key.add_words(b"flags", &flags);
                    r_key.add_bytes(b"mod", mod_name);
                    let mut ok_k = r_key.add_file(system, b"src", mod_file);
                    let mut ci = 1;
                    while ok_k && ci < o.contracts.count() {
                        ok_k = r_key.add_file(system, b"ct", o.contracts.get(ci));
                        ci += 2;
                    }
                    if round == 1 {
                        let mut j = 0;
                        while ok_k && j < given.count() {
                            ok_k = r_key.add_file(system, b"if", given.get(j));
                            j += 1;
                        }
                    }
                    ok_k
                };
            let lex = if round == 0 {
                b".l1" as &[u8]
            } else {
                b".cap.lisp"
            };
            let fex = if round == 0 { b".i1" as &[u8] } else { b".cpi" };
            if can_cache
                && cache.has(system, &r_key, lex)
                && cache.has(system, &r_key, fex)
                && cache.fetch(system, &r_key, lex, &lisp[..ln])
                && cache.fetch(system, &r_key, fex, &face[..fln])
            {
                m += 1;
                continue;
            }
            let mut c = Commands::new();
            c.runner = b"cap";
            importer(o, &mut c, v, b"import", temp, &flags, mod_name);
            if round == 1 {
                let verb: &[u8] = if link { b"Compiling" } else { b"Checking" };
                status(system, o, verb, &[mod_file, b" (", label, b")"]);
                let mut j = 0;
                while j < given.count() {
                    c.arg(b"--contracts");
                    c.arg(given.get(j));
                    j += 1;
                }
            }
            c.arg(b"--interface-out");
            c.arg(&face[..fln]);
            c.arg(b"-o");
            c.arg(&lisp[..ln]);
            c.arg(mod_file);
            if c.full() {
                return full(system, o, &made);
            }
            let rc = run_all(system, tool, &c);
            if rc != 0 && round == 1 {
                remove_all(system, &made);
                return 1;
            }
            if can_cache && rc == 0 {
                let _ = cache.store(system, &r_key, lex, &lisp[..ln]);
                let _ = cache.store(system, &r_key, fex, &face[..fln]);
            }
            m += 1;
        }
        round += 1;
    }
    let mut objects = Words::new();
    let mut m = 0;
    while m < count {
        if runtime::system_shim_contract(k.names.get(m)).is_some() {
            m += 1;
            continue;
        }
        let mut lisp = [0u8; PATH];
        let mut lisp_stem = [0u8; PATH];
        let mut stem = [0u8; PATH];
        let ln = unit(build_dir, base, b"m", m, b".cap.lisp", &mut lisp);
        let lsn = unit(build_dir, base, b"m", m, b"", &mut lisp_stem);
        let sn = unit(temp, base, b"m", m, b"", &mut stem);
        let mut given = Words::new();
        if !interfaces_for(system, temp, base, count, m, false, &faces, &mut given) {
            return full(system, o, &made);
        }
        if lower(
            system,
            o,
            tool,
            &cache,
            k.files.get(m),
            temp,
            &lisp[..ln],
            &lisp_stem[..lsn],
            &stem[..sn],
            &given,
            link,
            &mut made,
            &mut objects,
        ) != 0
        {
            remove_all(system, &made);
            return 1;
        }
        m += 1;
    }
    let mut result = 0;
    if library {
        if link {
            let _ = system.remove(output);
            let mut c = Commands::new();
            c.runner = b"cap";
            c.add(b"cap-compat");
            c.arg(b"ar");
            c.arg(b"rcs");
            c.arg(output);
            words(&mut c, &objects);
            if c.full() {
                return full(system, o, &made);
            }
            status(system, o, b"Archiving", &[output]);
            if run_all(system, tool, &c) != 0 {
                remove_all(system, &made);
                return 1;
            }
        }
        if link || o.output_length > 0 {
            result = write_interfaces(system, o, output, temp, base, &k);
        }
    } else if link && !o.test {
        let mut all = Words::new();
        let added =
            add_all(&mut all, &objects, usize::MAX) && add_all(&mut all, &libraries, usize::MAX);
        if !added {
            return full(system, o, &made);
        }
        result = link_rust_objects(system, o, tool, &cache, temp, base, output, &all, &mut made);
        if result != 0 {
            return result;
        }
    } else if link {
        result = tests(
            system, o, tool, temp, build_dir, base, output, v, &flags, &k, &faces, &objects,
            &libraries, &mut made,
        );
        if result != 0 {
            return result;
        }
    }
    remove_all(system, &made);
    if result != 0 {
        return result;
    }
    let mut fm = 0;
    while fm < count {
        if runtime::system_shim_contract(k.names.get(fm)).is_none() {
            let mut lisp = [0u8; PATH];
            let ln = unit(build_dir, base, b"m", fm, b".cap.lisp", &mut lisp);
            if ln > 0 {
                let _ = format_clojure_in_place(system, tool, &lisp[..ln]);
            }
        }
        fm += 1;
    }
    let mut number = [0u8; 20];
    let nn = decimal(count as u64, &mut number);
    let noun: &[u8] = if count == 1 { b" module" } else { b" modules" };
    status(system, o, b"Finished", &[name, b": ", &number[..nn], noun]);
    0
}

#[allow(clippy::too_many_arguments)]
fn tests(
    system: &mut System,
    o: &Options,
    tool: &Tool,
    temp: &[u8],
    build_dir: &[u8],
    base: &[u8],
    output: &[u8],
    v: &Converter,
    flags: &Words,
    k: &Crate,
    faces: &Words,
    objects: &Words,
    libraries: &Words,
    made: &mut Words,
) -> i32 {
    let count = k.names.count();
    let mut list = [0u8; LIST];
    let mut n = 0;
    let mut t = 0;
    while t < k.tests.count() {
        let m = k.test_modules[t];
        let mut lisp = [0u8; PATH];
        let mut lisp_stem = [0u8; PATH];
        let mut stem = [0u8; PATH];
        let ln = unit(build_dir, base, b"t", t + 1, b".cap.lisp", &mut lisp);
        let lsn = unit(build_dir, base, b"t", t + 1, b"", &mut lisp_stem);
        let sn = unit(temp, base, b"t", t + 1, b"", &mut stem);
        if ln == 0 || lsn == 0 || sn == 0 {
            return full(system, o, made);
        }
        let mut c = Commands::new();
        c.runner = b"cap";
        importer(o, &mut c, v, b"import", temp, flags, k.names.get(m));
        c.arg(b"--test-main");
        c.arg(k.tests.get(t));
        let mut given = Words::new();
        if !interfaces_for(system, temp, base, count, m, true, faces, &mut given) {
            return full(system, o, made);
        }
        let mut j = 0;
        while j < given.count() {
            c.arg(b"--contracts");
            c.arg(given.get(j));
            j += 1;
        }
        c.arg(b"-o");
        c.arg(&lisp[..ln]);
        c.arg(k.files.get(m));
        if c.full() {
            return full(system, o, made);
        }
        if run_all(system, tool, &c) != 0 {
            remove_all(system, made);
            return 1;
        }
        let mut faces_of = Words::new();
        if !interfaces_for(system, temp, base, count, m, false, faces, &mut faces_of) {
            return full(system, o, made);
        }
        let mut own = Words::new();
        let no_cache = Cache::inactive();
        if lower(
            system,
            o,
            tool,
            &no_cache,
            b"",
            temp,
            &lisp[..ln],
            &lisp_stem[..lsn],
            &stem[..sn],
            &faces_of,
            true,
            made,
            &mut own,
        ) != 0
        {
            remove_all(system, made);
            return 1;
        }
        let mut all = Words::new();
        if !add_all(&mut all, objects, m)
            || !add_all(&mut all, &own, usize::MAX)
            || !add_all(&mut all, libraries, usize::MAX)
        {
            return full(system, o, made);
        }
        let mut number = [0u8; 20];
        let d = decimal((t + 1) as u64, &mut number);
        let mut pb = [0u8; PATH];
        let pn = match concat(&[output, b".test.", &number[..d]], &mut pb) {
            Some(p) => p,
            None => return full(system, o, made),
        };
        let no_cache = Cache::inactive();
        let r = link_rust_objects(
            system,
            o,
            tool,
            &no_cache,
            temp,
            base,
            &pb[..pn],
            &all,
            made,
        );
        if r != 0 {
            return r;
        }
        let mut shown = [0u8; 1024];
        let sl = display(k.names.get(m), k.tests.get(t), &mut shown);
        let marks = k.marks.get(t);
        if n + pn + sl + marks.len() + 2 > LIST {
            report(system, &o.common, b"C002", b"the test list is too long");
            remove_all(system, made);
            return 2;
        }
        let parts: [&[u8]; 5] = [&pb[..pn], b" ", &shown[..sl], marks, b"\n"];
        let mut p = 0;
        while p < 5 {
            list[n..n + parts[p].len()].copy_from_slice(parts[p]);
            n += parts[p].len();
            p += 1;
        }
        t += 1;
    }
    if !write_all(system, output, &list[..n]) {
        report(system, &o.common, b"C006", output);
        remove_all(system, made);
        return 1;
    }
    0
}

fn unit(
    temp: &[u8],
    base: &[u8],
    kind: &[u8],
    n: usize,
    suffix: &[u8],
    out: &mut [u8; PATH],
) -> usize {
    let mut number = [0u8; 20];
    let d = decimal(n as u64, &mut number);
    concat(&[temp, b"/", base, b".", kind, &number[..d], suffix], out).unwrap_or(0)
}

fn write_all(system: &mut System, path: &[u8], bytes: &[u8]) -> bool {
    match system.open(path, Access::Write) {
        Ok(f) => {
            let w = system.write(f, bytes).is_ok();
            system.close(f);
            w
        }
        Err(_) => false,
    }
}

fn write_interfaces(
    system: &mut System,
    o: &Options,
    output: &[u8],
    temp: &[u8],
    base: &[u8],
    k: &Crate,
) -> i32 {
    let mut db = [0u8; PATH];
    let dn = match concat(&[output, b".cap"], &mut db) {
        Some(n) => n,
        None => return 2,
    };
    let dir = &db[..dn];
    let _ = system.make_directory(dir);
    let mut list = [0u8; LIST];
    let mut n = 0;
    let mut m = 0;
    while m < k.names.count() {
        let mut from = [0u8; PATH];
        let fln = unit(temp, base, b"m", m, b".cpi", &mut from);
        let mut to = [0u8; PATH];
        let tn = concat(&[dir, b"/", k.names.get(m), b".cpi"], &mut to).unwrap_or(0);
        if fln == 0 || tn == 0 || !copy(system, &from[..fln], &to[..tn]) {
            report(system, &o.common, b"C006", &to[..tn]);
            return 1;
        }
        let entry = k.names.get(m);
        if n + entry.len() + 5 > LIST {
            report(
                system,
                &o.common,
                b"C002",
                b"the interface list is too long",
            );
            return 2;
        }
        list[n..n + entry.len()].copy_from_slice(entry);
        n += entry.len();
        list[n..n + 5].copy_from_slice(b".cpi\n");
        n += 5;
        m += 1;
    }
    let mut lb = [0u8; PATH];
    let ln = concat(&[dir, b"/modules"], &mut lb).unwrap_or(0);
    if ln == 0 || !write_all(system, &lb[..ln], &list[..n]) {
        report(system, &o.common, b"C006", &lb[..ln]);
        return 1;
    }
    0
}

fn write_shim_interface(
    system: &mut System,
    mod_name: &[u8],
    contract: &[u8],
    lisp_path: &[u8],
    face_path: &[u8],
) -> bool {
    let lf = match system.open(lisp_path, Access::Write) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let l_ok = system.write(lf, b"(ns ").is_ok()
        && system.write(lf, mod_name).is_ok()
        && system.write(lf, b")\n").is_ok();
    system.close(lf);
    if !l_ok {
        return false;
    }

    let ff = match system.open(face_path, Access::Write) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut ok = true;
    let mut i = 0;
    while ok && i < contract.len() {
        let mut end = i;
        while end < contract.len() && contract[end] != b'\n' {
            end += 1;
        }
        let line = &contract[i..end];
        if line.len() >= 4 && &line[..4] == b"(ns " {
            ok = system.write(ff, b"(ns ").is_ok()
                && system.write(ff, mod_name).is_ok()
                && system.write(ff, b")\n").is_ok();
        } else {
            ok = system.write(ff, line).is_ok() && system.write(ff, b"\n").is_ok();
        }
        i = if end < contract.len() { end + 1 } else { end };
    }
    system.close(ff);
    ok
}
