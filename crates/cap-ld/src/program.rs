// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err)]
#![allow(clippy::manual_unwrap_or_default, clippy::manual_unwrap_or)]

use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::report::codes::Codes;
use cap_common::report::reporter::Reporter;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::text::names::Names;
use cap_common::text::path::dirname;
use cap_common::window::output::Output;
use cap_common::window::store::Store;
use crate::dynamic::Dynamic;
use crate::image::Image;
use crate::linker::{Linker, NONE};
use crate::object::OBJECT;
use crate::options::{FLAGS, Options, PATH, Usage};
use crate::part::PART;
use crate::placement::Layout;
use crate::section::OUTPUT;
use crate::slots::Slots;
use crate::symbols::Symbols;
use crate::table::Relocations;

const SUMMARY: &[u8] = b"Link RISC-V objects and archives (specification section 10).";

fn apply_script(
    system: &mut System,
    options: &mut Options,
    reporter: &mut Reporter,
    codes: &Codes,
) -> bool {
    if options.script_length == 0 {
        return true;
    }
    let mut path = [0u8; PATH];
    let plen = options.script_length;
    path[..plen].copy_from_slice(&options.script[..plen]);
    let file = &path[..plen];
    if options.compartment && file.ends_with(b"compartment.ldscript") {
        return true;
    }
    let mut script = crate::script::Script::new();
    if let Err(msg) = script.load(system, file) {
        let mut detail = [0u8; cap_common::report::diagnostic::DETAIL];
        let mut n = 0usize;
        n = cap_common::text::words::append(&mut detail, n, msg);
        n = cap_common::text::words::append(&mut detail, n, b": ");
        n = cap_common::text::words::append(&mut detail, n, file);
        reporter.bare(system, codes, b"C006", &detail[..n]);
        return false;
    }
    if let Err(u) = script.apply(system, options) {
        let mut digits = [0u8; 10];
        let dn = cap_common::text::number::decimal(u.line() as u64, &mut digits);
        let mut detail = [0u8; cap_common::report::diagnostic::DETAIL];
        let mut n = 0usize;
        n = cap_common::text::words::append(&mut detail, n, file);
        n = cap_common::text::words::append(&mut detail, n, b":");
        n = cap_common::text::words::append(&mut detail, n, &digits[..dn]);
        n = cap_common::text::words::append(
            &mut detail,
            n,
            b": unsupported linker script feature: ",
        );
        n = cap_common::text::words::append(&mut detail, n, u.feature());
        if u.end() > u.start() {
            n = cap_common::text::words::append(&mut detail, n, b" ('");
            n = cap_common::text::words::append(&mut detail, n, script.slice(u.start(), u.end()));
            n = cap_common::text::words::append(&mut detail, n, b"')");
        }
        reporter.bare(system, codes, b"C001", &detail[..n]);
        return false;
    }
    true
}

fn build_id(linker: &mut Linker, output: &[u8]) -> Result<(), i32> {
    let s = match linker.section(linker.layout.build_id) {
        Ok(s) => s,
        Err(_) => return Err(1),
    };
    let at = s.offset + 16;
    let file = linker.system.open(output, Access::Both)?;
    let mut h = cap_common::text::sha1::Sha1::new();
    let mut buffer = [0u8; 65536];
    loop {
        match linker.system.read(file, &mut buffer) {
            Ok(0) => break,
            Ok(n) => h.update(&buffer[..n]),
            Err(e) => {
                linker.system.close(file);
                return Err(e);
            }
        }
    }
    let digest = h.finish();
    let r = match linker.system.seek(file, at) {
        Ok(()) => linker.system.write(file, &digest),
        Err(e) => Err(e),
    };
    linker.system.close(file);
    match r {
        Ok(_) => Ok(()),
        Err(e) => Err(e),
    }
}

fn link_all(linker: &mut Linker, output: &[u8]) -> i32 {
    if linker.load().is_err() || linker.errors > 0 {
        return 1;
    }
    if linker.options.lto && (linker.run_lto(output).is_err() || linker.errors > 0) {
        return 1;
    }
    let mut slots = match Slots::new(linker) {
        Ok(s) => s,
        Err(_) => return 1,
    };
    let mut dynamic = match Dynamic::new(linker) {
        Ok(d) => d,
        Err(_) => {
            slots.finish(linker);
            return 1;
        }
    };
    let status = place_and_write(linker, &mut slots, &mut dynamic, output);
    slots.finish(linker);
    dynamic.finish(linker);
    status
}

#[allow(clippy::type_complexity)]
fn make_windows(
    system: &mut System,
    d: &[u8],
    pages: u32,
) -> Option<(
    Store,
    Store,
    Store,
    Symbols,
    Names,
    Store,
    Names,
    Bytes,
    Layout,
    Names,
)> {
    let objects = Store::new(system, d, OBJECT, pages).ok()?;
    let parts = Store::new(system, d, PART, pages).ok()?;
    let map = Store::new(system, d, 12, pages).ok()?;
    let symbols = Symbols::new(system, d, pages)?;
    let section_names = Names::new(system, d, pages).ok()?;
    let sections = Store::new(system, d, OUTPUT, pages).ok()?;
    let members = Names::new(system, d, pages).ok()?;
    let texts = Bytes::new(system, d, pages).ok()?;
    let layout = Layout::new(system, d, pages)?;
    let comdats = Names::new(system, d, pages).ok()?;
    Some((
        objects,
        parts,
        map,
        symbols,
        section_names,
        sections,
        members,
        texts,
        layout,
        comdats,
    ))
}

fn place_and_write(
    linker: &mut Linker,
    slots: &mut Slots,
    dynamic: &mut Dynamic,
    output: &[u8],
) -> i32 {
    let placed = linker.gc().is_ok()
        && linker.compartment_tables().is_ok()
        && linker.firmware_layout().is_ok()
        && linker.group_sections().is_ok()
        && linker.synthesize_millicode().is_ok()
        && linker.merge_rodata().is_ok()
        && linker.locality_order_text().is_ok()
        && linker.define().is_ok()
        && linker.apply_versioning().is_ok()
        && linker.scan(slots).is_ok()
        && linker.make_sections(slots).is_ok()
        && linker.tables().is_ok()
        && linker.order().is_ok()
        && linker.addresses().is_ok()
        && linker.firmware_symbols().is_ok()
        && linker.symbol_addresses().is_ok()
        && linker.relax(slots).is_ok()
        && linker.number_symbols().is_ok()
        && linker.number_sections().is_ok()
        && linker.dynamic_relocations(slots, dynamic).is_ok()
        && linker.capability_table(slots).is_ok();
    if !placed || linker.errors > 0 {
        return 1;
    }
    if linker.layout.section_count >= 0xff00 {
        linker.error(b"R010", &[b"more than 65279 output sections"]);
        return 1;
    }
    let access = match linker.options.image {
        Image::Relocatable | Image::Raw => Access::Write,
        _ => Access::Executable,
    };
    let file = match linker.system.open(output, access) {
        Ok(f) => f,
        Err(_) => {
            linker.error(b"C006", &[output, b": cannot be written"]);
            return 1;
        }
    };
    let window = match Output::new(&mut linker.system, file, linker.pages) {
        Ok(o) => o,
        Err(_) => {
            linker.system.close(file);
            linker.error(b"C006", &[output, b": cannot be written"]);
            return 1;
        }
    };
    let mut status = 0;
    match linker.write(window, slots, dynamic) {
        Ok(mut out) => {
            if out.finish(&mut linker.system).is_err() {
                linker.error(b"C006", &[output, b": cannot be written"]);
                status = 1;
            }
        }
        Err(_) => status = 1,
    }
    linker.system.close(file);
    if status == 0 && linker.layout.build_id != NONE && build_id(linker, output).is_err() {
        linker.error(b"C006", &[output, b": cannot be written"]);
        status = 1;
    }
    if status == 0 && linker.errors == 0 && linker.write_facts().is_err() {
        status = 1;
    }
    if status == 0
        && linker.errors == 0
        && crate::manifest::write_build_manifest(linker, output).is_err()
    {
        status = 1;
    }
    if status == 0
        && linker.errors == 0
        && crate::verdict::write_verdict_axioms(linker, output).is_err()
    {
        status = 1;
    }
    if status != 0 || linker.errors > 0 {
        let _ = linker.system.remove(output);
        return 1;
    }
    0
}

pub fn run(system: &mut System) -> i32 {
    let mut arguments = Arguments::new(b"cap-ld", SUMMARY, &FLAGS);
    arguments.join(&[b"-T"]);
    let mut common = Common::new();
    let mut output = [0u8; PATH];
    let mut output_length = 5;
    output[..5].copy_from_slice(b"a.out");
    let mut usage: Option<Usage> = None;
    loop {
        match arguments.next(system) {
            Ok(false) => break,
            Ok(true) => {}
            Err(code) => {
                usage = Some(Usage::new(code, arguments.value()));
                break;
            }
        }
        match common.parse(&arguments) {
            Ok(true) => continue,
            Ok(false) => {}
            Err(code) => {
                usage = Some(Usage::new(code, arguments.value()));
                break;
            }
        }
        if arguments.is(b"-o") {
            let v = arguments.value();
            if !v.is_empty() && v.len() <= PATH {
                output[..v.len()].copy_from_slice(v);
                output_length = v.len();
            }
        }
    }
    let beside = dirname(&output[..output_length]);
    let mut directory = [0u8; PATH];
    let temp = common.temp_dir(beside);
    let dn = if temp.len() > PATH { PATH } else { temp.len() };
    directory[..dn].copy_from_slice(&temp[..dn]);
    let codes = match Codes::new(system, &directory[..dn]) {
        Ok(c) => c,
        Err(_) => return 2,
    };
    let mut reporter = Reporter::new(system, File::ERROR, common.format, common.color);
    if let Some(u) = usage {
        reporter.bare(system, &codes, u.code, &u.detail[..u.detail_length]);
        return 2;
    }
    if common.help {
        arguments.help(system, File::OUTPUT);
        return 0;
    }
    if common.version {
        arguments.version(system, File::OUTPUT);
        return 0;
    }
    if common.help_lisp {
        arguments.help_lisp(system, File::OUTPUT);
        return 0;
    }
    let pages = if common.window_pages == cap_common::window::window::DEFAULT_PAGES {
        128
    } else {
        common.window_pages
    };
    let d = &directory[..dn];
    let mut options = match Options::new(system, d, pages) {
        Some(o) => o,
        None => {
            reporter.bare(system, &codes, b"C006", d);
            return 1;
        }
    };
    let mut again = Arguments::new(b"cap-ld", SUMMARY, &FLAGS);
    again.join(&[b"-T"]);
    let mut skip = Common::new();
    loop {
        match again.next(system) {
            Ok(false) => break,
            Ok(true) => {}
            Err(_) => break,
        }
        match skip.parse(&again) {
            Ok(true) => continue,
            Ok(false) => {}
            Err(_) => break,
        }
        if let Err(u) = options.take(system, &again) {
            options.finish_windows(system);
            reporter.bare(system, &codes, u.code, &u.detail[..u.detail_length]);
            return 2;
        }
    }
    if !apply_script(system, &mut options, &mut reporter, &codes) {
        options.finish_windows(system);
        return 1;
    }
    if let Err(u) = options.finish() {
        options.finish_windows(system);
        reporter.bare(system, &codes, u.code, &u.detail[..u.detail_length]);
        return 2;
    }
    let rows = match Relocations::new() {
        Some(r) => r,
        None => {
            reporter.bare(
                system,
                &codes,
                b"C006",
                b"tables/relocations.lisp is malformed",
            );
            return 1;
        }
    };
    let windows = make_windows(system, d, pages);
    let (objects, parts, map, symbols, section_names, sections, members, texts, layout, comdats) =
        match windows {
            Some(w) => w,
            None => {
                reporter.bare(system, &codes, b"C006", b"a table window failed");
                return 1;
            }
        };
    let merged = match crate::merge::Merged::new(system, d, pages) {
        Some(m) => m,
        None => {
            reporter.bare(system, &codes, b"C006", b"a table window failed");
            return 1;
        }
    };
    let mut linker = Linker {
        system: system.take(),
        reporter,
        codes,
        options,
        rows,
        directory,
        directory_length: dn,
        pages,
        open: NONE,
        file: File::INPUT,
        input: None,
        objects,
        parts,
        map,
        symbols,
        section_names,
        sections,
        members,
        texts,
        comdats,
        first: NONE,
        bits: 0,
        flags: 0,
        cheri: [0; crate::object::CAPABILITIES],
        cheri_length: 0,
        errors: 0,
        layout,
        merged,
        encodings: None,
        firmware: None,
        versioning: crate::versioning::Versioning::new(),
    };
    let status = link_all(&mut linker, &output[..output_length]);
    linker.finish();
    linker.reporter.summary(&mut linker.system);
    *system = linker.system;
    status
}
