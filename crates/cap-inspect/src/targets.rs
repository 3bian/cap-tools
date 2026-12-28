// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::{CYAN, GREEN, RESET};
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::capabilities::Format;
use cap_common::target::target::Target;

use crate::error::report;
use crate::options::Options;

pub const ROWS: [&[u8]; 7] = [
    b"rv64imac",
    b"rv64imacy",
    b"rv64imacy-hybrid",
    b"rv32emc_xcheriot",
    b"rv64imac-softcaps",
    b"rv64imac-softcaps-hybrid",
    b"rv32imac-softcaps",
];

fn column(system: &mut System, text: &[u8], width: usize, style: &[u8]) {
    if !style.is_empty() {
        let _ = system.write(File::OUTPUT, style);
    }
    let _ = system.write(File::OUTPUT, text);
    if !style.is_empty() {
        let _ = system.write(File::OUTPUT, RESET);
    }
    let mut n = text.len();
    while n < width {
        let _ = system.write(File::OUTPUT, b" ");
        n += 1;
    }
    if text.len() >= width {
        let _ = system.write(File::OUTPUT, b" ");
    }
}

pub fn emulator(t: &Target) -> &'static [u8] {
    if t.capabilities.hardware() {
        return match t.capabilities.format {
            Format::Cheriot => b"cap-riscv (CHERIoT)",
            _ => b"cap-riscv (RVY)",
        };
    }
    if t.base.bits() == 32 {
        b"qemu-riscv32 (-cpu from ISA)"
    } else {
        b"qemu-riscv64 (-cpu from ISA)"
    }
}

fn write_header(system: &mut System, colored: bool) {
    let hdr = if colored { GREEN } else { b"" };
    column(system, b"TARGET", 26, hdr);
    column(system, b"FORMAT", 8, hdr);
    column(system, b"CHECKED", 9, hdr);
    column(system, b"POINTERS", 9, hdr);
    if colored {
        let _ = system.write(File::OUTPUT, GREEN);
    }
    let _ = system.write(File::OUTPUT, b"EMULATOR");
    if colored {
        let _ = system.write(File::OUTPUT, RESET);
    }
    let _ = system.write(File::OUTPUT, b"\n");
}

fn write_row(system: &mut System, row: &[u8], t: &Target, colored: bool) {
    let tgt = if colored { CYAN } else { b"" };
    let c = t.capabilities;
    let pointers: &[u8] = if c.format == Format::None {
        b"plain"
    } else if c.hybrid {
        b"hybrid"
    } else {
        b"purecap"
    };
    column(system, row, 26, tgt);
    column(system, c.format.name(), 8, b"");
    column(system, c.checked.name(), 9, b"");
    column(system, pointers, 9, b"");
    let _ = system.write(File::OUTPUT, emulator(t));
    let _ = system.write(File::OUTPUT, b"\n");
}

pub fn run(system: &mut System, o: &Options) -> i32 {
    if o.args.count() > 1 {
        report(
            system,
            &o.common,
            b"C002",
            b"cap-inspect targets takes at most one TARGET",
        );
        return 2;
    }
    let directory = o.common.temp_dir(b".");
    let colored = o.common.color.enabled(system, File::OUTPUT);
    if o.args.count() == 1 {
        let given = o.args.get(0);
        let mut t = Target::new();
        let checked = match t.parse(b"--target", given) {
            Ok(_) => t.check(system, directory),
            Err(p) => Err(p),
        };
        if let Err(p) = checked {
            report(system, &o.common, p.code, p.text());
            return 2;
        }
        write_header(system, colored);
        write_row(system, given, &t, colored);
        return 0;
    }
    write_header(system, colored);
    let mut i = 0;
    while i < ROWS.len() {
        let mut t = Target::new();
        let checked = match t.parse(b"--target", ROWS[i]) {
            Ok(_) => t.check(system, directory),
            Err(p) => Err(p),
        };
        if let Err(p) = checked {
            report(system, &o.common, p.code, p.text());
            return 1;
        }
        write_row(system, ROWS[i], &t, colored);
        i += 1;
    }
    let _ = system.write(
        File::OUTPUT,
        b"\nAny ISA string or profile may replace the base (rv64gc, rv32imac_zba,\n\
rva23u64y). y or xcheriot in the ISA part is capability hardware;\n\
-softcaps checks capabilities in software (RVY's format on RV64,\n\
CHERIoT's on RV32); -hybrid keeps integer pointers beside capabilities.\n\
RVY needs --allow-draft y=0.9.10.\n",
    );
    0
}
