// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::options::arguments::Arguments;
use cap_common::options::common::VERSION;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::report::color::{Color, RED, RESET};
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common_riscv::tables::set::Set;

use crate::check::{Context, Reject, Stats, check_theorem_form, read_token};
use crate::expr::{skip_sexpr, skip_ws};
use crate::inspect::{show_symbol, write_hashes};
use crate::rv64::{check_asm_refines_form, check_rv64_equiv_form, check_rv64_form, load_rv64_set};
use crate::rvwmo::check_rvwmo_form;

static FLAGS: [Flag; 4] = [
    Flag::new(
        b"FILE",
        Takes::Position,
        b"",
        b"proof certificate script (.proof.lisp) to verify",
    ),
    Flag::new(
        b"--allow-axioms",
        Takes::Nothing,
        b"",
        b"permit explicit (axiom NAME) proof steps",
    ),
    Flag::new(
        b"--hashes",
        Takes::Nothing,
        b"",
        b"emit deterministic SHA-256 content hashes for checked items",
    ),
    Flag::new(
        b"--show",
        Takes::Value,
        b"SYMBOL",
        b"print elaborated theorem statement, transitive deps, and axioms for SYMBOL",
    ),
];

const MAX_FILE: usize = 262_144;

pub fn check_script(system: &mut System, src: &[u8], allow_axioms: bool) -> Result<Stats, Reject> {
    let mut ctx = Context::new();
    ctx.allow_axioms = allow_axioms;
    let mut stats = Stats::new();
    let mut pos = 0usize;
    let mut set_loaded = false;
    let mut set = Set::new();

    loop {
        skip_ws(src, &mut pos);
        if pos >= src.len() {
            break;
        }
        if src[pos] != b'(' {
            return Err(Reject::Syntax);
        }
        pos += 1;
        let head = read_token(src, &mut pos).ok_or(Reject::Syntax)?;
        if head == b"theorem" {
            check_theorem_form(&mut ctx, src, &mut pos)?;
            stats.checked += 1;
            stats.axioms += ctx.axioms_used;
        } else if head == b"rv64-refines" {
            if !set_loaded {
                load_rv64_set(system, &mut set)?;
                set_loaded = true;
            }
            check_rv64_form(system, &set, &mut ctx, src, &mut pos)?;
            stats.checked += 1;
            stats.rv64_validated += 1;
            stats.axioms += ctx.axioms_used;
        } else if head == b"rv64-equiv" {
            if !set_loaded {
                load_rv64_set(system, &mut set)?;
                set_loaded = true;
            }
            check_rv64_equiv_form(system, &set, &mut ctx, src, &mut pos)?;
            stats.checked += 1;
            stats.rv64_validated += 1;
            stats.axioms += ctx.axioms_used;
        } else if head == b"asm-refines" {
            if !set_loaded {
                load_rv64_set(system, &mut set)?;
                set_loaded = true;
            }
            check_asm_refines_form(system, &set, &mut ctx, src, &mut pos)?;
            stats.checked += 1;
            stats.rv64_validated += 1;
            stats.axioms += ctx.axioms_used;
        } else if head == b"rvwmo-litmus" {
            check_rvwmo_form(src, &mut pos)?;
            stats.checked += 1;
            stats.rv64_validated += 1;
        } else if head == b"depends" {
            let _sym = read_token(src, &mut pos).ok_or(Reject::Syntax)?;
            skip_sexpr(src, &mut pos).ok_or(Reject::Syntax)?;
            skip_ws(src, &mut pos);
            if pos >= src.len() || src[pos] != b')' {
                return Err(Reject::Syntax);
            }
            pos += 1;
        } else {
            return Err(Reject::Syntax);
        }
    }
    Ok(stats)
}

fn kernel_error(system: &mut System, color: Color, message: &[u8]) {
    if color.enabled(system, File::ERROR) {
        let _ = system.write(File::ERROR, RED);
        let _ = system.write(File::ERROR, b"error[V002]");
        let _ = system.write(File::ERROR, RESET);
    } else {
        let _ = system.write(File::ERROR, b"error[V002]");
    }
    let _ = system.write(File::ERROR, b": ");
    let _ = system.write(File::ERROR, message);
    let _ = system.write(File::ERROR, b"\n");
}

pub fn run(system: &mut System) -> i32 {
    let mut arguments = Arguments::new(
        b"cap-kernel",
        b"Verify proof certificates and RV64I refinement obligations.",
        &FLAGS,
    );
    let mut allow_axioms = false;
    let mut show_hashes = false;
    let mut show_sym = [0u8; 64];
    let mut show_sym_len = 0usize;
    let mut color = Color::Automatic;
    let mut want_help = false;
    let mut want_help_lisp = false;
    let mut want_version = false;
    let mut path = [0u8; 512];
    let mut path_len = 0usize;
    let mut i = 1usize;
    let mut arg = [0u8; 512];
    while let Some(n) = system.arguments(i, &mut arg) {
        let a = &arg[..n];
        if a == b"--help" || a == b"-h" {
            want_help = true;
        } else if a == b"--help-lisp" {
            want_help_lisp = true;
        } else if a == b"--version" || a == b"-V" {
            want_version = true;
        } else if a == b"--color" {
            i += 1;
            let mut val = [0u8; 64];
            match system.arguments(i, &mut val) {
                Some(vn) => match Color::parse(&val[..vn]) {
                    Some(c) => color = c,
                    None => {
                        kernel_error(
                            system,
                            color,
                            b"bad --color value (use auto, always, never)",
                        );
                        return 2;
                    }
                },
                None => {
                    kernel_error(
                        system,
                        color,
                        b"--color requires a value (auto, always, never)",
                    );
                    return 2;
                }
            }
        } else if a.starts_with(b"--color=") {
            match Color::parse(&a[8..]) {
                Some(c) => color = c,
                None => {
                    kernel_error(
                        system,
                        color,
                        b"bad --color value (use auto, always, never)",
                    );
                    return 2;
                }
            }
        } else if a == b"--allow-axioms" {
            allow_axioms = true;
        } else if a == b"--hashes" {
            show_hashes = true;
        } else if a == b"--show" {
            i += 1;
            let mut val = [0u8; 64];
            match system.arguments(i, &mut val) {
                Some(vn) if vn > 0 => {
                    let take = if vn > show_sym.len() {
                        show_sym.len()
                    } else {
                        vn
                    };
                    show_sym[..take].copy_from_slice(&val[..take]);
                    show_sym_len = take;
                }
                _ => {
                    kernel_error(system, color, b"--show requires a symbol name");
                    return 2;
                }
            }
        } else if !a.is_empty() && a[0] != b'-' && path_len == 0 {
            let take = if n > path.len() { path.len() } else { n };
            let mut k = 0;
            while k < take {
                path[k] = arg[k];
                k += 1;
            }
            path_len = take;
        } else {
            kernel_error(system, color, b"unknown or extra argument");
            return 2;
        }
        i += 1;
    }

    arguments.set_color(color);
    if want_help {
        arguments.help(system, File::OUTPUT);
        return 0;
    }
    if want_help_lisp {
        arguments.help_lisp(system, File::OUTPUT);
        return 0;
    }
    if want_version {
        let _ = system.write(File::OUTPUT, b"cap-kernel ");
        let _ = system.write(File::OUTPUT, VERSION);
        let _ = system.write(File::OUTPUT, b"\n");
        return 0;
    }

    if path_len == 0 {
        kernel_error(system, color, b"missing proof file");
        return 2;
    }

    let fd = match system.open(&path[..path_len], Access::Read) {
        Ok(f) => f,
        Err(_) => {
            kernel_error(system, color, b"cannot open proof file");
            return 2;
        }
    };
    let mut buf = [0u8; MAX_FILE];
    let mut total = 0usize;
    loop {
        if total >= buf.len() {
            system.close(fd);
            kernel_error(system, color, b"proof file exceeds limit");
            return 2;
        }
        match system.read(fd, &mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(_) => {
                system.close(fd);
                kernel_error(system, color, b"read error");
                return 2;
            }
        }
    }
    system.close(fd);

    if show_sym_len > 0 {
        // Verify proof steps strictly (permitting axioms only so --show can enumerate them).
        if let Err(e) = check_script(system, &buf[..total], true) {
            let _ = system.write(File::ERROR, b"error[V002]: proof certificate rejected: ");
            let _ = system.write(File::ERROR, e.message());
            let _ = system.write(File::ERROR, b"\n");
            return 1;
        }
        return match show_symbol(system, &buf[..total], &show_sym[..show_sym_len], show_hashes) {
            Ok(()) => 0,
            Err(e) => {
                let _ = system.write(File::ERROR, b"error[V002]: symbol inspection failed: ");
                let _ = system.write(File::ERROR, e.message());
                let _ = system.write(File::ERROR, b"\n");
                1
            }
        };
    }

    match check_script(system, &buf[..total], allow_axioms) {
        Ok(stats) => {
            let mut n1 = [0u8; 16];
            let mut n2 = [0u8; 16];
            let mut n3 = [0u8; 16];
            let l1 = decimal(stats.checked as u64, &mut n1);
            let l2 = decimal(stats.rv64_validated as u64, &mut n2);
            let l3 = decimal(stats.axioms as u64, &mut n3);
            let _ = system.write(File::OUTPUT, b"(kernel-ok {:checked ");
            let _ = system.write(File::OUTPUT, &n1[..l1]);
            let _ = system.write(File::OUTPUT, b", :rv64 ");
            let _ = system.write(File::OUTPUT, &n2[..l2]);
            let _ = system.write(File::OUTPUT, b", :axioms ");
            let _ = system.write(File::OUTPUT, &n3[..l3]);
            let _ = system.write(File::OUTPUT, b"})\n");
            if show_hashes {
                let _ = write_hashes(system, &buf[..total]);
            }
            0
        }
        Err(e) => {
            let _ = system.write(File::ERROR, b"error[V002]: proof certificate rejected: ");
            let _ = system.write(File::ERROR, e.message());
            let _ = system.write(File::ERROR, b"\n");
            1
        }
    }
}
