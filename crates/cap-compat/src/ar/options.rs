// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::text::path::{basename, dirname};
use cap_common::window::input::Input;
use cap_common_elf::error::Error;
use cap_obj::archive_builder::{ArchiveBuilder, PATH};
use crate::flags::{scan_color, write_error_parts, write_help_colored};
use crate::gcc::probes::BINUTILS;
use crate::words::Words;
pub use super::operation::Operation;
pub use super::place::Place;
pub use super::request::Request;

const AR_HELP: &[u8] = b"\
Usage: cap-compat-ar [-]{dmpqrstx}[abcDfioPsSTuvU] [member] archive [file...]
       cap-compat-ar [--thin] [options] archive [file...]
Cap ar-compatible archive tool.
Operations:
  d            Remove named members from the archive
  m[abi]       Reorder named members within the archive
  p            Write archive member contents to stdout
  q            Append files to the end of the archive
  r[abiu]      Insert or replace archive members
  s            Write or refresh the archive symbol table
  t            List member names stored in the archive
  x            Extract members from the archive
Modifiers:
  [a|b|i]      Position files after or before [member]
  c            Create archive silently when missing
  D            Write zeroed timestamps and owner IDs (default)
  o            Preserve original timestamps (accepted for compatibility)
  P            Match member paths verbatim
  s            Include a symbol index in the archive
  S            Omit the archive symbol index
  T, --thin    Write a thin archive referencing external files
  u            Replace only members older than the input files
  U            Accepted for compatibility (Cap writes deterministic metadata)
  v            Print verbose progress
Options:
  -h, --help     Show this usage summary
  -V, --version  Print version information
";

const RANLIB_HELP: &[u8] = b"\
Usage: cap-compat-ranlib [options] archive...
Cap ranlib-compatible archive symbol index generator.
Options:
  -D                 Write deterministic zeroed index metadata (default)
  -U                 Accepted for compatibility (Cap writes deterministic metadata)
  -t                 Refresh the archive symbol index
  -h, --help         Show this usage summary
  -v, -V, --version  Print version information
";

fn copy_back(system: &mut System, from: File, path: &[u8]) -> Result<(), i32> {
    system.seek(from, 0)?;
    let to = system.open(path, Access::Write)?;
    let mut buffer = [0u8; 65536];
    loop {
        let n = system.read(from, &mut buffer)?;
        if n == 0 {
            break;
        }
        system.write(to, &buffer[..n])?;
    }
    system.close(to);
    Ok(())
}

fn extract_members(
    system: &mut System,
    ar: &ArchiveBuilder,
    archive: &[u8],
    line: &Words,
    from: usize,
    verbose: bool,
    full_paths: bool,
) -> i32 {
    let mut old: Option<Input> = None;
    let mut old_file: Option<File> = None;
    if !ar.thin()
        && let Ok(f) = system.open(archive, Access::Read)
    {
        match Input::new(system, f, None, 16) {
            Ok(i) => {
                old = Some(i);
                old_file = Some(f);
            }
            Err(_) => system.close(f),
        }
    }
    let all = from >= line.count();
    let mut status = 0;
    let mut k = 0;
    while k < ar.count() {
        let shown = ar.member_shown(k);
        let raw_name = ar.member_name(k);
        if !all {
            let mut matched = false;
            let mut j = from;
            while j < line.count() {
                let mut want = [0u8; PATH];
                let wn = ar.name_for(line.get(j), &mut want);
                if raw_name == &want[..wn] || shown == line.get(j) || basename(shown) == line.get(j)
                {
                    matched = true;
                    break;
                }
                j += 1;
            }
            if !matched {
                k += 1;
                continue;
            }
        }
        let target_name = if full_paths { raw_name } else { basename(shown) };
        if target_name.is_empty() || target_name == b"." || target_name == b".." {
            k += 1;
            continue;
        }
        let mut out_path = [0u8; PATH];
        let olen = if target_name.len() > PATH {
            PATH
        } else {
            target_name.len()
        };
        out_path[..olen].copy_from_slice(&target_name[..olen]);
        match system.open(&out_path[..olen], Access::Write) {
            Ok(out_file) => {
                ar.copy_member_to(system, &mut old, k, out_file);
                system.close(out_file);
                if verbose {
                    let _ = system.write(File::OUTPUT, b"x - ");
                    let _ = system.write(File::OUTPUT, &out_path[..olen]);
                    let _ = system.write(File::OUTPUT, b"\n");
                }
            }
            Err(_) => {
                say(system, &[&out_path[..olen], b": cannot extract member"]);
                status = 1;
                break;
            }
        }
        k += 1;
    }
    if let Some(mut i) = old {
        i.finish();
    }
    if let Some(f) = old_file {
        system.close(f);
    }
    status
}

fn print_members(
    system: &mut System,
    ar: &ArchiveBuilder,
    archive: &[u8],
    line: &Words,
    from: usize,
    verbose: bool,
) -> i32 {
    let mut old: Option<Input> = None;
    let mut old_file: Option<File> = None;
    if !ar.thin()
        && let Ok(f) = system.open(archive, Access::Read)
    {
        match Input::new(system, f, None, 16) {
            Ok(i) => {
                old = Some(i);
                old_file = Some(f);
            }
            Err(_) => system.close(f),
        }
    }
    let all = from >= line.count();
    let mut k = 0;
    while k < ar.count() {
        let shown = ar.member_shown(k);
        if !all {
            let mut matched = false;
            let mut j = from;
            while j < line.count() {
                let mut want = [0u8; PATH];
                let wn = ar.name_for(line.get(j), &mut want);
                if ar.member_name(k) == &want[..wn] || shown == line.get(j) {
                    matched = true;
                    break;
                }
                j += 1;
            }
            if !matched {
                k += 1;
                continue;
            }
        }
        if verbose {
            let _ = system.write(File::OUTPUT, b"\n<");
            let _ = system.write(File::OUTPUT, shown);
            let _ = system.write(File::OUTPUT, b">\n\n");
        }
        ar.copy_member_to(system, &mut old, k, File::OUTPUT);
        k += 1;
    }
    if let Some(mut i) = old {
        i.finish();
    }
    if let Some(f) = old_file {
        system.close(f);
    }
    0
}

pub fn request(letters: &[u8]) -> Result<Request, u8> {
    let mut r = Request {
        create_quietly: false,
        full_paths: false,
        index: None,
        operation: Operation::Index,
        place: Place::End,
        thin: false,
        verbose: false,
    };
    let mut operation = false;
    let mut i = if !letters.is_empty() && letters[0] == b'-' {
        1
    } else {
        0
    };
    while i < letters.len() {
        let c = letters[i];
        i += 1;
        let op = match c {
            b'r' => Some(Operation::Replace),
            b'q' => Some(Operation::Quick),
            b'd' => Some(Operation::Delete),
            b'm' => Some(Operation::Move),
            b't' => Some(Operation::List),
            b'p' => Some(Operation::Print),
            b'x' => Some(Operation::Extract),
            _ => None,
        };
        if let Some(o) = op {
            if operation {
                return Err(c);
            }
            operation = true;
            r.operation = o;
            continue;
        }
        match c {
            b'c' => r.create_quietly = true,
            b'D' | b'o' | b'u' | b'U' => {}
            b'P' => r.full_paths = true,
            b'T' => r.thin = true,
            b'v' => r.verbose = true,
            b'S' => r.index = Some(false),
            b's' => r.index = Some(true),
            b'a' => r.place = Place::After,
            b'b' | b'i' => r.place = Place::Before,
            _ => return Err(c),
        }
    }
    if !operation && r.index != Some(true) {
        return Err(b'?');
    }
    Ok(r)
}

pub fn run(system: &mut System, line: &Words) -> i32 {
    let mut force_thin = false;
    let mut color = Color::Automatic;
    let mut idx = 0;
    while idx < line.count() {
        let a = line.get(idx);
        if a == b"--color" {
            if idx + 1 < line.count()
                && let Some(c) = Color::parse(line.get(idx + 1))
            {
                color = c;
                idx += 2;
                continue;
            }
            write_error_parts(
                system,
                b"cap-compat-ar",
                color,
                b"C001",
                &[b"--color takes auto, always or never"],
            );
            return 1;
        }
        if a.starts_with(b"--color=") {
            if let Some(c) = Color::parse(&a[8..]) {
                color = c;
                idx += 1;
                continue;
            }
            write_error_parts(
                system,
                b"cap-compat-ar",
                color,
                b"C001",
                &[b"--color takes auto, always or never"],
            );
            return 1;
        }
        if a == b"--help" || a == b"-h" {
            let eff = if color != Color::Automatic {
                color
            } else {
                scan_color(line)
            };
            write_help_colored(system, eff, AR_HELP);
            return 0;
        }
        if a == b"--version" || a == b"-V" {
            let _ = system.write(File::OUTPUT, b"GNU ar (Cap cap-compat-ar) ");
            let _ = system.write(File::OUTPUT, BINUTILS);
            let _ = system.write(File::OUTPUT, b"\n");
            return 0;
        }
        if a == b"--thin" {
            force_thin = true;
            idx += 1;
            continue;
        }
        break;
    }
    if idx >= line.count() {
        write_error_parts(
            system,
            b"cap-compat-ar",
            color,
            b"",
            &[b"no operation given"],
        );
        return 1;
    }
    let mut r = match request(line.get(idx)) {
        Ok(r) => r,
        Err(c) => {
            let one = [c];
            write_error_parts(
                system,
                b"cap-compat-ar",
                color,
                b"C001",
                &[
                    b"unsupported operation or modifier '",
                    if c == b'?' { b"(none)" } else { &one },
                    b"' in '",
                    line.get(idx),
                    b"'",
                ],
            );
            return 1;
        }
    };
    if force_thin {
        r.thin = true;
    }
    let mut next = idx + 1;
    while next < line.count() && line.get(next) == b"--thin" {
        r.thin = true;
        next += 1;
    }
    let relative_to = if r.place != Place::End {
        if next >= line.count() {
            say(system, &[b"error: the position member is missing"]);
            return 1;
        }
        let pos = next;
        next += 1;
        Some(pos)
    } else {
        None
    };
    while next < line.count() && line.get(next) == b"--thin" {
        r.thin = true;
        next += 1;
    }
    if next >= line.count() {
        say(system, &[b"error: no archive given"]);
        return 1;
    }
    let archive = line.get(next);
    next += 1;
    let mut ar = ArchiveBuilder::new();
    ar.set_folder(archive);
    ar.set_full_paths(r.full_paths);
    let exists = match ar.load(system, archive) {
        Ok(e) => e,
        Err(_) => {
            say(system, &[archive, b": file format not recognized"]);
            return 1;
        }
    };
    if !exists {
        if r.operation != Operation::Replace && r.operation != Operation::Quick {
            say(system, &[archive, b": No such file or directory"]);
            return 1;
        }
        ar.set_thin(r.thin);
        if !r.create_quietly {
            say(system, &[b"creating ", archive]);
        }
    } else if r.thin && !ar.thin() && ar.count() > 0 {
        say(
            system,
            &[archive, b": cannot convert an existing archive to thin"],
        );
        return 1;
    } else if r.thin {
        ar.set_thin(true);
    }
    ar.set_index(r.index != Some(false));
    if r.operation == Operation::List {
        let mut k = 0;
        while k < ar.count() {
            let m = ar.member(k);
            let shown = ar.member_shown(k);
            if r.verbose {
                let mut sz = [0u8; 24];
                let sn = decimal(m.size, &mut sz);
                let _ = system.write(File::OUTPUT, b"rw-r--r-- 0/0 ");
                let _ = system.write(File::OUTPUT, &sz[..sn]);
                let _ = system.write(File::OUTPUT, b" Jan  1 00:00 1970 ");
            }
            let _ = system.write(File::OUTPUT, shown);
            let _ = system.write(File::OUTPUT, b"\n");
            k += 1;
        }
        return 0;
    }
    if r.operation == Operation::Print {
        return print_members(system, &ar, archive, line, next, r.verbose);
    }
    if r.operation == Operation::Extract {
        return extract_members(
            system,
            &ar,
            archive,
            line,
            next,
            r.verbose,
            r.full_paths,
        );
    }
    let mut position = ar.count();
    if let Some(p) = relative_to {
        match ar.find(line.get(p)) {
            Some(k) => position = if r.place == Place::After { k + 1 } else { k },
            None => {
                say(system, &[line.get(p), b": no entry in archive"]);
                return 1;
            }
        }
    }
    match r.operation {
        Operation::Replace | Operation::Quick => {
            while next < line.count() {
                let given = line.get(next);
                next += 1;
                let replace = r.operation == Operation::Replace;
                let before = ar.count();
                match ar.add(system, given, position, replace) {
                    Ok(_) => {
                        position += ar.count() - before;
                    }
                    Err(Error::Limit) => {
                        say(system, &[given, b": too many members or too long a name"]);
                        return 1;
                    }
                    Err(_) => {
                        say(system, &[given, b": No such file or directory"]);
                        return 1;
                    }
                }
            }
        }
        Operation::Delete | Operation::Move => {
            let mut moved = 0;
            while next < line.count() {
                let given = line.get(next);
                next += 1;
                let k = match ar.find(given) {
                    Some(k) => k,
                    None => {
                        say(system, &[given, b": no entry in archive"]);
                        return 1;
                    }
                };
                let m = ar.remove(k);
                if k < position {
                    position -= 1;
                }
                if r.operation == Operation::Move {
                    ar.insert(position + moved, m);
                    moved += 1;
                }
            }
        }
        _ => {}
    }
    write_with_runner(system, &mut ar, archive, b"cap-compat-ar")
}

pub fn run_ranlib(system: &mut System, line: &Words) -> i32 {
    let mut archives = Words::new();
    let mut end_of_options = false;
    let mut color = Color::Automatic;
    let mut i = 0;
    while i < line.count() {
        let a = line.get(i);
        i += 1;
        if !end_of_options && !a.is_empty() && a[0] == b'-' {
            if a == b"--" {
                end_of_options = true;
                continue;
            }
            if a == b"--color" {
                if i < line.count()
                    && let Some(c) = Color::parse(line.get(i))
                {
                    color = c;
                    i += 1;
                    continue;
                }
                write_error_parts(
                    system,
                    b"cap-compat-ranlib",
                    color,
                    b"C001",
                    &[b"--color takes auto, always or never"],
                );
                return 1;
            }
            if a.starts_with(b"--color=") {
                if let Some(c) = Color::parse(&a[8..]) {
                    color = c;
                    continue;
                }
                write_error_parts(
                    system,
                    b"cap-compat-ranlib",
                    color,
                    b"C001",
                    &[b"--color takes auto, always or never"],
                );
                return 1;
            }
            if a == b"-h" || a == b"--help" {
                let eff = if color != Color::Automatic {
                    color
                } else {
                    scan_color(line)
                };
                write_help_colored(system, eff, RANLIB_HELP);
                return 0;
            }
            if a == b"-V" || a == b"-v" || a == b"--version" {
                let _ = system.write(File::OUTPUT, b"GNU ranlib (Cap cap-compat-ranlib) ");
                let _ = system.write(File::OUTPUT, BINUTILS);
                let _ = system.write(File::OUTPUT, b"\n");
                return 0;
            }
            if a == b"-D" || a == b"-U" || a == b"-t" {
                continue;
            }
            write_error_parts(
                system,
                b"cap-compat-ranlib",
                color,
                b"C001",
                &[b"unrecognized command-line option '", a, b"'"],
            );
            return 1;
        }
        let _ = archives.add(a);
    }
    if archives.count() == 0 {
        write_error_parts(
            system,
            b"cap-compat-ranlib",
            color,
            b"",
            &[b"no archive given"],
        );
        return 1;
    }
    let mut k = 0;
    while k < archives.count() {
        let archive = archives.get(k);
        k += 1;
        let mut ar = ArchiveBuilder::new();
        ar.set_folder(archive);
        let exists = match ar.load(system, archive) {
            Ok(e) => e,
            Err(_) => {
                say_as(
                    system,
                    b"cap-compat-ranlib",
                    &[archive, b": file format not recognized"],
                );
                return 1;
            }
        };
        if !exists {
            say_as(
                system,
                b"cap-compat-ranlib",
                &[archive, b": No such file or directory"],
            );
            return 1;
        }
        ar.set_index(true);
        let status = write_with_runner(system, &mut ar, archive, b"cap-compat-ranlib");
        if status != 0 {
            return status;
        }
    }
    0
}

fn say(system: &mut System, parts: &[&[u8]]) {
    say_as(system, b"cap-compat-ar", parts);
}

fn say_as(system: &mut System, runner: &[u8], parts: &[&[u8]]) {
    let _ = system.write(File::ERROR, runner);
    let _ = system.write(File::ERROR, b": ");
    let mut k = 0;
    while k < parts.len() {
        let _ = system.write(File::ERROR, parts[k]);
        k += 1;
    }
    let _ = system.write(File::ERROR, b"\n");
}

fn write_with_runner(
    system: &mut System,
    ar: &mut ArchiveBuilder,
    archive: &[u8],
    runner: &[u8],
) -> i32 {
    let mut old: Option<Input> = None;
    let mut old_file: Option<File> = None;
    if let Ok(f) = system.open(archive, Access::Read) {
        match Input::new(system, f, None, 16) {
            Ok(i) => {
                old = Some(i);
                old_file = Some(f);
            }
            Err(_) => system.close(f),
        }
    }
    let folder = dirname(archive);
    let target = match system.open(folder, Access::Temporary) {
        Ok(t) => t,
        Err(_) => {
            if let Some(mut i) = old {
                i.finish();
            }
            if let Some(f) = old_file {
                system.close(f);
            }
            say_as(
                system,
                runner,
                &[folder, b": cannot make a temporary file there"],
            );
            return 1;
        }
    };
    let result = ar.write(system, &mut old, target);
    if let Some(mut i) = old {
        i.finish();
    }
    if let Some(f) = old_file {
        system.close(f);
    }
    if result.is_err() {
        system.close(target);
        say_as(
            system,
            runner,
            &[
                archive,
                b": cannot be written (a member is missing, changed or too large)",
            ],
        );
        return 1;
    }
    let copied = copy_back(system, target, archive);
    system.close(target);
    if copied.is_err() {
        say_as(system, runner, &[archive, b": cannot be written"]);
        return 1;
    }
    0
}
