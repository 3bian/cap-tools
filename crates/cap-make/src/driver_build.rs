// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::commands::Commands;
use cap_common::command::words::{WORDS, Words};
use cap_common::language::{Converter, Language};
use cap_common::report::color::{GREEN, RESET};
use cap_common::runtime;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::environment::Environment;
use cap_common::text::number::decimal;
use cap_common::text::path::{basename, concat, dirname};

use crate::cache::{Cache, file_contains};
use crate::driver::{Options, PATH, Tool, format_clojure_in_place, problem, report, run_all};
use crate::driver_record;

pub fn status(system: &mut System, o: &Options, verb: &[u8], rest: &[&[u8]]) {
    if o.common.quiet {
        return;
    }
    let colored = o.common.color.enabled(system, File::ERROR);
    let mut line = [0u8; 1024];
    let mut n = 0;
    if colored {
        line[n..n + GREEN.len()].copy_from_slice(GREEN);
        n += GREEN.len();
    }
    let mut pad = 0;
    while pad + verb.len() < 12 {
        line[n] = b' ';
        n += 1;
        pad += 1;
    }
    line[n..n + verb.len()].copy_from_slice(verb);
    n += verb.len();
    if colored {
        line[n..n + RESET.len()].copy_from_slice(RESET);
        n += RESET.len();
    }
    line[n] = b' ';
    n += 1;
    let mut k = 0;
    while k < rest.len() {
        let p = rest[k];
        let mut i = 0;
        while i < p.len() && n < line.len() - 1 {
            line[n] = p[i];
            n += 1;
            i += 1;
        }
        k += 1;
    }
    line[n] = b'\n';
    let _ = system.write(File::ERROR, &line[..n + 1]);
}

pub fn words(c: &mut Commands, w: &Words) {
    let mut i = 0;
    while i < w.count() {
        c.arg(w.get(i));
        i += 1;
    }
}

pub fn converter(o: &Options, c: &mut Commands, v: &Converter, pass: &[u8], temp: &[u8]) {
    c.add(v.program);
    c.arg(pass);
    c.arg(b"--temp-dir");
    c.arg(temp);
    if !v.dialect.is_empty() {
        c.arg(b"--language");
        c.arg(v.dialect);
    }
    if v.target {
        words(c, &o.target_flags);
    }
    if v.infer {
        if o.ignore_spatial {
            c.arg(b"--ignore-spatial");
        }
        if o.ignore_temporal {
            c.arg(b"--ignore-temporal");
        }
        if o.ignore_raii {
            c.arg(b"--ignore-raii");
        }
        if o.strict_safety {
            c.arg(b"--strict-safety");
        }
        if o.defer_cross_tu_warnings {
            c.arg(b"--defer-cross-tu-warnings");
        }
        if o.signatures_length > 0 {
            c.arg(b"--emit-signatures");
            c.arg(o.signatures());
        }
    }
    words(c, &o.contracts);
    words(c, &o.common_flags);
    if !o.common.verbose && !o.common.quiet {
        c.arg(b"-q");
    }
}

pub fn step(o: &Options, c: &mut Commands, program: &[u8], temp: &[u8]) {
    c.add(program);
    c.arg(b"--temp-dir");
    c.arg(temp);
    words(c, &o.target_flags);
    words(c, &o.common_flags);
}

pub fn remove_all(system: &mut System, files: &Words) {
    let mut i = 0;
    while i < files.count() {
        let _ = system.remove(files.get(i));
        i += 1;
    }
}

pub fn full(system: &mut System, o: &Options, files: &Words) -> i32 {
    report(
        system,
        &o.common,
        b"C002",
        b"the command lines are too long",
    );
    remove_all(system, files);
    2
}

pub fn keep(files: &mut Words, word: &[u8]) -> bool {
    files.add(word)
}

pub fn run(system: &mut System, o: &Options, tool: &Tool, link: bool) -> i32 {
    let count = o.inputs.count();
    if count == 0 {
        report(system, &o.common, b"C002", b"no input files");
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
    let mut languages = [Language::Object; WORDS];
    let mut inferred = 0;
    let mut units = 0;
    let mut k = 0;
    while k < count {
        let input = o.inputs.get(k);
        languages[k] = match Language::parse(input) {
            Some(l) => l,
            None => {
                problem(
                    system,
                    &o.common,
                    b"C002",
                    &[b"no converter for the extension of `", input, b"`"],
                );
                return 2;
            }
        };
        if languages[k] == Language::C || languages[k] == Language::Cpp {
            inferred += 1;
        }
        if languages[k] != Language::Object {
            units += 1;
        }
        k += 1;
    }
    if o.signatures_length > 0 && inferred != 1 {
        report(
            system,
            &o.common,
            b"C002",
            b"--emit-signatures needs exactly one C or C++ file",
        );
        return 2;
    }
    let hosted = o.target.environment == Environment::Hosted;
    if link && hosted && o.target.has(b"cheriot") && !o.target.has(b"soft-caps") {
        let mut name = [0u8; 2048];
        let n = o.target.name(&mut name);
        problem(
            system,
            &o.common,
            b"C002",
            &[
                b"hardware CHERIoT (",
                &name[..n],
                b") runs freestanding or as firmware; use --environment freestanding or cap make",
            ],
        );
        return 2;
    }
    let output: &[u8] = if o.output_length > 0 {
        o.output()
    } else {
        b"a.out"
    };
    let temp = o.common.temp_dir(dirname(output));
    let build_dir = o.build_dir();
    if system.make_directory(build_dir).is_err() {
        report(system, &o.common, b"C006", build_dir);
        return 1;
    }
    let base: &[u8] = if link { basename(output) } else { b"cap-check" };
    let label = &o.target.given[..o.target.given_length];
    let cache = if o.no_cache {
        Cache::inactive()
    } else {
        Cache::open(system, o.cache_dir())
    };
    let mut objects = Words::new();
    let mut facts = Words::new();
    let mut steps = Words::new();
    let mut sources = Words::new();
    let mut made = Words::new();
    let mut persisted_lisp = Words::new();
    let mut earlier = Words::new();
    k = 0;
    while k < count {
        let input = o.inputs.get(k);
        let language = languages[k];
        k += 1;
        if language == Language::Object {
            if link && !keep(&mut objects, input) {
                return full(system, o, &made);
            }
            continue;
        }
        let verb: &[u8] = if link { b"Compiling" } else { b"Checking" };
        let mut number = [0u8; 20];
        let nn = decimal(k as u64, &mut number);
        let unit = &number[..nn];
        let mut lsb = [0u8; PATH];
        let lsn = match concat(&[build_dir, b"/", base, b".", unit], &mut lsb) {
            Some(n) => n,
            None => return full(system, o, &made),
        };
        let lisp_stem = &lsb[..lsn];
        let mut sb = [0u8; PATH];
        let sn = match concat(&[temp, b"/", base, b".", unit], &mut sb) {
            Some(n) => n,
            None => return full(system, o, &made),
        };
        let stem = &sb[..sn];
        let mut paths = [[0u8; PATH]; 7];
        let lowered_suffix: &[u8] = if link { b".s.lisp" } else { b".checked.lisp" };
        let suffixes: [&[u8]; 7] = [
            b".cap.lisp",
            b".opt.lisp",
            lowered_suffix,
            b".s.opt.lisp",
            b".o",
            b".facts",
            b".pp.s",
        ];
        let mut lengths = [0usize; 7];
        let mut i = 0;
        while i < 7 {
            let dir_stem = if i < 4 { lisp_stem } else { stem };
            lengths[i] = match concat(&[dir_stem, suffixes[i]], &mut paths[i]) {
                Some(n) => n,
                None => return full(system, o, &made),
            };
            i += 1;
        }
        let lisp = &paths[0][..lengths[0]];
        let optimised = &paths[1][..lengths[1]];
        let lowered = &paths[2][..lengths[2]];
        let lowered_optimised = &paths[3][..lengths[3]];
        let object = &paths[4][..lengths[4]];
        let unit_facts = &paths[5][..lengths[5]];
        let preprocessed = &paths[6][..lengths[6]];
        let mut m = 4;
        while m < 7 {
            let _ = system.keep_in_memory(&paths[m][..lengths[m]]);
            m += 1;
        }
        let mut c = Commands::new();
        c.runner = b"cap";
        let mut source: &[u8] = input;
        let mut announced = false;
        if let Some(v) = language.converter() {
            source = lisp;
            if !keep(&mut persisted_lisp, lisp) {
                return full(system, o, &made);
            }
            let mut imp_key = cache.key(b"file-import");
            let can_cache_import = cache.active
                && o.facts_length == 0
                && o.signatures_length == 0
                && language == Language::Rust
                && !file_contains(system, input, b"include_bytes!")
                && {
                    imp_key.add_words(b"target", &o.target_flags);
                    let mut ok_k = imp_key.add_file(system, b"in", input);
                    let mut ci = 1;
                    while ok_k && ci < o.contracts.count() {
                        ok_k = imp_key.add_file(system, b"ct", o.contracts.get(ci));
                        ci += 2;
                    }
                    ok_k
                };
            if can_cache_import && cache.fetch(system, &imp_key, b".cap.lisp", lisp) {
            } else {
                status(system, o, verb, &[input, b" (", label, b")"]);
                announced = true;
                let mut ic = Commands::new();
                ic.runner = b"cap";
                converter(o, &mut ic, v, b"import", temp);
                ic.arg(b"-o");
                ic.arg(lisp);
                ic.arg(input);
                if ic.full() {
                    return full(system, o, &made);
                }
                if o.facts_length > 0 {
                    converter(o, &mut c, v, b"import", temp);
                    c.arg(b"-o");
                    c.arg(lisp);
                    c.arg(input);
                } else {
                    if run_all(system, tool, &ic) != 0 {
                        remove_all(system, &made);
                        return 1;
                    }
                    if can_cache_import {
                        let _ = cache.store(system, &imp_key, b".cap.lisp", lisp);
                    }
                }
            }
        }
        let unit_source: &[u8] = source;
        let mut assembly: &[u8] = input;
        if language == Language::GnuPreprocessed
            && let Some(v) = Language::C.converter()
        {
            if !announced {
                status(system, o, verb, &[input, b" (", label, b")"]);
                announced = true;
            }
            converter(o, &mut c, v, b"parse", temp);
            c.arg(b"-E");
            c.arg(b"-o");
            c.arg(preprocessed);
            c.arg(input);
            assembly = preprocessed;
            if !keep(&mut made, preprocessed) {
                return full(system, o, &made);
            }
        }
        let mut unit_key = cache.key(if link { b"file-build" } else { b"file-check" });
        let can_cache_unit = cache.active
            && o.facts_length == 0
            && !language.is_assembly()
            && !file_contains(system, source, b"include-bytes")
            && {
                unit_key.add_words(b"target", &o.target_flags);
                unit_key.add_u64(if o.release { 1 } else { 0 });
                if !link {
                    unit_key.add_bytes(b"only", o.only());
                }
                let mut ok_k = unit_key.add_file(system, b"src", source);
                if o.release {
                    let mut e = 0;
                    while ok_k && e < earlier.count() && e < 16 {
                        ok_k = unit_key.add_file(system, b"inl", earlier.get(e));
                        e += 1;
                    }
                }
                ok_k
            };
        let mut unit_cached = false;
        if can_cache_unit {
            if !link && cache.has(system, &unit_key, b".ok") {
                unit_cached = true;
            } else if link && cache.fetch(system, &unit_key, b".o", object) {
                if !keep(&mut objects, object) || !keep(&mut made, object) {
                    return full(system, o, &made);
                }
                unit_cached = true;
            }
        }
        if unit_cached {
            if !announced {
                status(system, o, b"Cached", &[input, b" (", label, b")"]);
            }
            if !language.is_assembly() && !earlier.add(unit_source) {
                return full(system, o, &made);
            }
            continue;
        }
        if !announced {
            status(system, o, verb, &[input, b" (", label, b")"]);
        }
        if !language.is_assembly() {
            if o.release {
                step(o, &mut c, b"cap-opt", temp);
                let mut e = 0;
                while e < earlier.count() && e < 16 {
                    c.arg(b"--inline-from");
                    c.arg(earlier.get(e));
                    e += 1;
                }
                c.arg(b"-o");
                c.arg(optimised);
                c.arg(source);
                source = optimised;
            }
            step(o, &mut c, b"cap-lisp", temp);
            if !link {
                c.arg(b"check");
                if o.only_length > 0 {
                    c.arg(b"--only");
                    c.arg(o.only());
                }
            }
            if o.facts_length > 0 {
                c.arg(b"--facts");
                c.arg(unit_facts);
                c.arg(b"--unit");
                c.arg(unit);
                if !keep(&mut facts, unit_facts) || !keep(&mut made, unit_facts) {
                    return full(system, o, &made);
                }
            }
            c.arg(b"-o");
            c.arg(lowered);
            c.arg(source);
            assembly = lowered;
        }
        if link {
            if language.is_gnu() {
                step(o, &mut c, b"cap-lang-asm", temp);
                c.arg(b"import");
                c.arg(b"-o");
                c.arg(lowered);
                c.arg(assembly);
                assembly = lowered;
            }
            if o.release && !language.is_gnu() {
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
            if !keep(&mut objects, object) || !keep(&mut made, object) {
                return full(system, o, &made);
            }
        }
        if c.full() {
            return full(system, o, &made);
        }
        if o.facts_length > 0 {
            let mut line = [0u8; driver_record::LINE];
            let ln = driver_record::steps_line(&c, &mut line);
            if !steps.add(&line[..ln]) || !sources.add(input) {
                return full(system, o, &made);
            }
        }
        if run_all(system, tool, &c) != 0 {
            remove_all(system, &made);
            return 1;
        }
        if can_cache_unit {
            if !link {
                let _ = cache.mark(system, &unit_key, b".ok");
            } else {
                let _ = cache.store(system, &unit_key, b".o", object);
            }
        }
        if !language.is_assembly() && !earlier.add(unit_source) {
            return full(system, o, &made);
        }
    }
    if link {
        let hosted_link = link_objects(system, o, tool, temp, base, output, &objects, &mut made);
        if hosted_link != 0 {
            return hosted_link;
        }
    }
    if o.facts_length > 0
        && driver_record::write(system, temp, o.facts(), &o.target, &facts, &steps, &sources)
            .is_none()
    {
        report(system, &o.common, b"C006", o.facts());
        remove_all(system, &made);
        return 1;
    }
    remove_all(system, &made);
    let mut pi = 0;
    while pi < persisted_lisp.count() {
        let _ = format_clojure_in_place(system, tool, persisted_lisp.get(pi));
        pi += 1;
    }
    let mut number = [0u8; 20];
    let nn = decimal(units as u64, &mut number);
    let noun: &[u8] = if units == 1 { b" unit" } else { b" units" };
    status(system, o, b"Finished", &[&number[..nn], noun]);
    0
}

#[allow(clippy::too_many_arguments)]
pub fn link_objects(
    system: &mut System,
    o: &Options,
    tool: &Tool,
    temp: &[u8],
    base: &[u8],
    output: &[u8],
    objects: &Words,
    made: &mut Words,
) -> i32 {
    let no_cache = Cache::inactive();
    link_objects_with_runtime(
        system, o, tool, &no_cache, temp, base, output, objects, false, made,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn link_rust_objects(
    system: &mut System,
    o: &Options,
    tool: &Tool,
    cache: &Cache,
    temp: &[u8],
    base: &[u8],
    output: &[u8],
    objects: &Words,
    made: &mut Words,
) -> i32 {
    link_objects_with_runtime(
        system, o, tool, cache, temp, base, output, objects, true, made,
    )
}

#[allow(clippy::too_many_arguments)]
fn link_objects_with_runtime(
    system: &mut System,
    o: &Options,
    tool: &Tool,
    cache: &Cache,
    temp: &[u8],
    base: &[u8],
    output: &[u8],
    objects: &Words,
    rust_runtime: bool,
    made: &mut Words,
) -> i32 {
    let hosted = o.target.environment == Environment::Hosted;
    let mut c = Commands::new();
    c.runner = b"cap";
    let mut first = Words::new();
    let mut rest = Words::new();
    if hosted {
        let parts = runtime::parts_for_target(&o.target);
        let mut j = 0;
        while j < parts.len() {
            let mut tb = [0u8; PATH];
            let mut ob = [0u8; PATH];
            let (tn, on) = match (
                concat(
                    &[temp, b"/", base, b".rt.", parts[j].name, b".lisp"],
                    &mut tb,
                ),
                concat(&[temp, b"/", base, b".rt.", parts[j].name, b".o"], &mut ob),
            ) {
                (Some(t), Some(b)) => (t, b),
                _ => return full(system, o, made),
            };
            if !keep(made, &tb[..tn]) || !keep(made, &ob[..on]) {
                return full(system, o, made);
            }
            let _ = system.keep_in_memory(&tb[..tn]);
            let _ = system.keep_in_memory(&ob[..on]);
            let written = match system.open(&tb[..tn], Access::Write) {
                Ok(f) => {
                    let w = system.write(f, parts[j].text).is_ok();
                    system.close(f);
                    w
                }
                Err(_) => false,
            };
            if !written {
                report(system, &o.common, b"C006", &tb[..tn]);
                remove_all(system, made);
                return 1;
            }
            step(o, &mut c, b"cap-as", temp);
            c.arg(b"-o");
            c.arg(&ob[..on]);
            c.arg(&tb[..tn]);
            let added = if j == 0 {
                first.add(&ob[..on])
            } else {
                rest.add(&ob[..on])
            };
            if !added {
                return full(system, o, made);
            }
            j += 1;
        }
        if rust_runtime {
            let rparts = runtime::rust_parts_for_target(&o.target);
            if !rparts.is_empty() {
                let mut rust_objs = Words::new();
                let mut rj = 0;
                while rj < rparts.len() {
                    let mut lb = [0u8; PATH];
                    let mut sb = [0u8; PATH];
                    let mut ob = [0u8; PATH];
                    let (ln, sn, on) = match (
                        concat(
                            &[temp, b"/", base, b".rt.", rparts[rj].name, b".cap.lisp"],
                            &mut lb,
                        ),
                        concat(
                            &[temp, b"/", base, b".rt.", rparts[rj].name, b".s"],
                            &mut sb,
                        ),
                        concat(
                            &[temp, b"/", base, b".rt.", rparts[rj].name, b".o"],
                            &mut ob,
                        ),
                    ) {
                        (Some(l), Some(s), Some(b)) => (l, s, b),
                        _ => return full(system, o, made),
                    };
                    if !keep(made, &lb[..ln]) || !keep(made, &sb[..sn]) || !keep(made, &ob[..on]) {
                        return full(system, o, made);
                    }
                    let mut rkey = cache.key(b"rust-rt");
                    rkey.add_words(b"target", &o.target_flags);
                    rkey.add_bytes(b"name", rparts[rj].name);
                    rkey.add_bytes(b"src", rparts[rj].text);
                    if !(cache.active
                        && cache.has(system, &rkey, b".o")
                        && cache.fetch(system, &rkey, b".o", &ob[..on]))
                    {
                        let written = match system.open(&lb[..ln], Access::Write) {
                            Ok(f) => {
                                let w = system.write(f, rparts[rj].text).is_ok();
                                system.close(f);
                                w
                            }
                            Err(_) => false,
                        };
                        if !written {
                            report(system, &o.common, b"C006", &lb[..ln]);
                            remove_all(system, made);
                            return 1;
                        }
                        let mut rc = Commands::new();
                        rc.runner = b"cap";
                        step(o, &mut rc, b"cap-lisp", temp);
                        rc.arg(b"-o");
                        rc.arg(&sb[..sn]);
                        rc.arg(&lb[..ln]);
                        step(o, &mut rc, b"cap-as", temp);
                        rc.arg(b"-o");
                        rc.arg(&ob[..on]);
                        rc.arg(&sb[..sn]);
                        if rc.full() {
                            return full(system, o, made);
                        }
                        if run_all(system, tool, &rc) != 0 {
                            remove_all(system, made);
                            return 1;
                        }
                        if cache.active {
                            let _ = cache.store(system, &rkey, b".o", &ob[..on]);
                        }
                    }
                    if !rust_objs.add(&ob[..on]) {
                        return full(system, o, made);
                    }
                    rj += 1;
                }
                let mut ab = [0u8; PATH];
                let an = match concat(&[temp, b"/", base, b".rt.rust.a"], &mut ab) {
                    Some(n) => n,
                    None => return full(system, o, made),
                };
                if !keep(made, &ab[..an]) {
                    return full(system, o, made);
                }
                let _ = system.remove(&ab[..an]);
                c.add(b"cap-compat");
                c.arg(b"ar");
                c.arg(b"rcs");
                c.arg(&ab[..an]);
                words(&mut c, &rust_objs);
                if !rest.add(&ab[..an]) {
                    return full(system, o, made);
                }
            }
        }
    }
    c.add(b"cap-ld");
    c.arg(b"--no-lisp");
    c.arg(b"--temp-dir");
    c.arg(temp);
    words(&mut c, &o.common_flags);
    c.arg(b"-o");
    c.arg(output);
    words(&mut c, &first);
    words(&mut c, objects);
    words(&mut c, &rest);
    if c.full() {
        return full(system, o, made);
    }
    status(system, o, b"Linking", &[output]);
    if run_all(system, tool, &c) != 0 {
        remove_all(system, made);
        return 1;
    }
    0
}
