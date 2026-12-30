// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{compat, scratch};
use std::path::Path;

const UNIT: &str = "\t.text
\t.globl _start
_start:
\tcall helper
\tret
\t.globl second
\t.type second, @function
second:
\tret
\t.size second, 2
\t.section .rodata,\"a\"
\t.globl banner
banner:
\t.word 7
\t.data
\t.globl counter
\t.type counter, @object
counter:
\t.dword 1
\t.size counter, 8
\t.local hidden
hidden:
\t.word 2
\t.bss
\t.globl buffer
buffer:
\t.zero 64
";

const HELPER: &str = "\t.text
\t.globl helper
helper:
\tret
\t.globl unused
unused:
\tret
";

fn assemble(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(format!("{name}.s")), text).unwrap();
    let r = compat(
        dir,
        "as",
        &["-o", &format!("{name}.o"), &format!("{name}.s")],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn nm_lists_symbols_as_gnu_nm_does() {
    let dir = scratch("nm");
    assemble(&dir, "unit", UNIT);
    let r = compat(&dir, "nm", &["unit.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let expected = [
        "0000000000000000 T _start",
        "0000000000000000 R banner",
        "0000000000000000 B buffer",
        "0000000000000000 D counter",
        "                 U helper",
        "0000000000000008 d hidden",
        "000000000000000a T second",
    ];
    assert_eq!(
        r.stdout.lines().collect::<Vec<_>>(),
        expected,
        "{}",
        r.stdout
    );
    let r = compat(&dir, "nm", &["-n", "-S", "unit.o"]);
    assert_eq!(
        r.stdout.lines().collect::<Vec<_>>(),
        [
            "                 U helper",
            "0000000000000000 T _start",
            "0000000000000000 R banner",
            "0000000000000000 B buffer",
            "0000000000000000 0000000000000008 D counter",
            "0000000000000008 d hidden",
            "000000000000000a 0000000000000002 T second",
        ],
        "{}",
        r.stdout
    );
    let r = compat(&dir, "nm", &["-u", "unit.o"]);
    assert_eq!(r.stdout, "                 U helper\n");
    let r = compat(&dir, "nm", &["-gp", "unit.o"]);
    assert!(!r.stdout.contains("hidden"), "{}", r.stdout);
    let r = compat(&dir, "nm", &["--format=posix", "unit.o"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("'--format=posix'"), "{}", r.stderr);
}

fn thin_names(path: &Path) -> Vec<String> {
    let b = std::fs::read(path).unwrap();
    assert_eq!(&b[..8], b"!<thin>\n");
    let mut at = 8;
    while at + 60 <= b.len() {
        let size: usize = String::from_utf8_lossy(&b[at + 48..at + 58])
            .trim()
            .parse()
            .unwrap();
        if &b[at..at + 2] == b"//" {
            let table = String::from_utf8_lossy(&b[at + 60..at + 60 + size]).to_string();
            return table
                .lines()
                .map(|l| l.trim_end_matches('/').to_string())
                .collect();
        }
        at += 60 + size + (size & 1);
    }
    Vec::new()
}

#[test]
fn ar_writes_thin_archives_as_kbuild_uses_them() {
    let dir = scratch("ar-thin");
    std::fs::create_dir_all(dir.join("drivers/net")).unwrap();
    std::fs::create_dir_all(dir.join("kernel")).unwrap();
    for (name, text) in [
        ("drivers/net/a", UNIT),
        ("drivers/b", HELPER),
        ("kernel/c", HELPER),
    ] {
        assemble(&dir, name, text);
    }
    let r = compat(
        &dir,
        "ar",
        &[
            "cDPrST",
            "drivers/built-in.a",
            "drivers/net/a.o",
            "drivers/b.o",
        ],
    );
    assert_eq!((r.status, r.stderr.as_str()), (0, ""));
    assert_eq!(
        thin_names(&dir.join("drivers/built-in.a")),
        ["net/a.o", "b.o"]
    );
    let r = compat(&dir, "ar", &["cDPrST", "kernel/built-in.a", "kernel/c.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(
        &dir,
        "ar",
        &[
            "cDPrST",
            "vmlinux.a",
            "drivers/built-in.a",
            "kernel/built-in.a",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(&dir, "ar", &["t", "vmlinux.a"]);
    assert_eq!(r.stdout, "drivers/net/a.o\ndrivers/b.o\nkernel/c.o\n");
    let r = compat(
        &dir,
        "ar",
        &["mPiT", "drivers/net/a.o", "vmlinux.a", "kernel/c.o"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(&dir, "ar", &["t", "vmlinux.a"]);
    assert_eq!(r.stdout, "kernel/c.o\ndrivers/net/a.o\ndrivers/b.o\n");
    let r = compat(&dir, "ar", &["cDPrsT", "lib.a", "drivers/b.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let b = std::fs::read(dir.join("lib.a")).unwrap();
    assert_eq!(&b[8..10], b"/ ");
    let count = u32::from_be_bytes(b[68..72].try_into().unwrap());
    assert_eq!(count, 2, "helper and unused");
    let first = u32::from_be_bytes(b[72..76].try_into().unwrap()) as usize;
    assert_eq!(&b[first..first + 2], b"/0", "the member's header");
    let again = compat(&dir, "ar", &["cDPrsT", "lib2.a", "drivers/b.o"]);
    assert_eq!(again.status, 0);
    assert_eq!(std::fs::read(dir.join("lib2.a")).unwrap(), b);
}

#[test]
fn an_ordinary_archive_links_with_cap_ld() {
    let dir = scratch("ar-link");
    assemble(&dir, "unit", UNIT);
    assemble(&dir, "helper", HELPER);
    let r = compat(&dir, "ar", &["rcs", "libhelp.a", "helper.o"]);
    assert_eq!((r.status, r.stderr.as_str()), (0, ""));
    let b = std::fs::read(dir.join("libhelp.a")).unwrap();
    assert_eq!(&b[..8], b"!<arch>\n");
    assert_eq!(&b[16 + 8..16 + 8 + 12], b"0           ", "date 0");
    let r = compat(&dir, "nm", &["libhelp.a"]);
    assert_eq!(
        r.stdout,
        "\nhelper.o:\n0000000000000000 T helper\n0000000000000002 T unused\n"
    );
    assemble(
        &dir,
        "other",
        HELPER
            .replace("helper", "other")
            .replace("unused", "spare")
            .as_str(),
    );
    let r = compat(&dir, "ar", &["r", "libhelp.a", "other.o", "helper.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        compat(&dir, "ar", &["t", "libhelp.a"]).stdout,
        "helper.o\nother.o\n"
    );
    let r = compat(&dir, "ar", &["d", "libhelp.a", "other.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(compat(&dir, "ar", &["t", "libhelp.a"]).stdout, "helper.o\n");
    let r = compat(&dir, "ld", &["-o", "prog", "unit.o", "-L.", "-lhelp"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(&dir, "nm", &["prog"]);
    assert!(r.stdout.contains(" T helper\n"), "{}", r.stdout);
    let r = compat(&dir, "ar", &["z", "libhelp.a"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("'z'"), "{}", r.stderr);
}

#[test]
fn objcopy_writes_the_raw_image_cap_ld_would() {
    let dir = scratch("objcopy");
    assemble(&dir, "unit", UNIT);
    assemble(&dir, "helper", HELPER);
    let script = "SECTIONS {\n . = 0x80200000;\n .text : { *(.text) }\n . = ALIGN(4096);\n .rodata : { *(.rodata) }\n .data : { *(.data) }\n .bss : { *(.bss) }\n}\n";
    std::fs::write(dir.join("k.lds"), script).unwrap();
    let r = compat(
        &dir,
        "ld",
        &["-T", "k.lds", "-o", "vmlinux", "unit.o", "helper.o"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(
        &dir,
        "ld",
        &[
            "-T",
            "k.lds",
            "--oformat=binary",
            "-o",
            "raw",
            "unit.o",
            "helper.o",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(
        &dir,
        "objcopy",
        &[
            "-O",
            "binary",
            "-R",
            ".note",
            "-R",
            ".note.gnu.build-id",
            "-R",
            ".comment",
            "-S",
            "vmlinux",
            "Image",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let image = std::fs::read(dir.join("Image")).unwrap();
    assert_eq!(image, std::fs::read(dir.join("raw")).unwrap());
    assert_eq!(image.len(), 8192 + 12);
    assert!(image[16..4096].iter().all(|&b| b == 0), "the gap is zeros");
    assert_eq!(&image[4096..4100], &7u32.to_le_bytes());
    assert_eq!(&image[8192..8200], &1u64.to_le_bytes());
    let r = compat(
        &dir,
        "objcopy",
        &["-j", ".rodata", "-O", "binary", "vmlinux", "ro"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(std::fs::read(dir.join("ro")).unwrap(), 7u32.to_le_bytes());
    let r = compat(
        &dir,
        "objcopy",
        &[
            "-O", "binary", "-R", ".rodata", "-R", ".data", "vmlinux", "text",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(std::fs::read(dir.join("text")).unwrap(), &image[..16]);
    let r = compat(&dir, "objcopy", &["-R", ".comment", "vmlinux", "copy"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(&dir, "objcopy", &["-G", "_start", "vmlinux", "kept"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(&dir, "nm", &["kept"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains(" T _start\n"), "{}", r.stdout);
    let r = compat(&dir, "objcopy", &["-S", "kept", "stripped"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(&dir, "readelf", &["-rW", "stripped"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("no relocations"), "{}", r.stdout);
    let r = compat(&dir, "objdump", &["-r", "unit.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("R_RISCV_"), "{}", r.stdout);
    let r = compat(
        &dir,
        "objcopy",
        &[
            "--prefix-symbols=__pi_",
            "--prefix-alloc-sections=.init.pi",
            "helper.o",
            "helper.pi.o",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(&dir, "nm", &["helper.pi.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains(" T __pi_helper\n"), "{}", r.stdout);
    let r = compat(&dir, "readelf", &["-S", "helper.pi.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains(".init.pi.text"), "{}", r.stdout);
    let r = compat(&dir, "strip", &["-o", "strip-out", "vmlinux"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn ranlib_and_binutils_help_version_and_extra_flags() {
    let dir = scratch("binutils-extra");
    assemble(&dir, "unit", UNIT);
    assemble(&dir, "helper", HELPER);

    let r = compat(&dir, "ar", &["rcS", "libhelp.a", "helper.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let before = std::fs::read(dir.join("libhelp.a")).unwrap();
    assert_ne!(&before[8..10], b"/ ", "created without index");

    let r = compat(&dir, "ranlib", &["-D", "libhelp.a"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let after = std::fs::read(dir.join("libhelp.a")).unwrap();
    assert_eq!(&after[8..10], b"/ ", "ranlib wrote the symbol index");

    let r = compat(&dir, "ld", &["-o", "prog", "unit.o", "-L.", "-lhelp"]);
    assert_eq!(r.status, 0, "{}", r.stderr);

    let r = compat(&dir, "ar", &["--thin", "rc", "thin.a", "helper.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        std::fs::read(dir.join("thin.a"))
            .unwrap()
            .starts_with(b"!<thin>\n")
    );
    let tv = compat(&dir, "ar", &["tv", "libhelp.a"]);
    assert_eq!(tv.status, 0, "{}", tv.stderr);
    assert!(tv.stdout.contains("helper.o"), "{}", tv.stdout);
    let p = compat(&dir, "ar", &["p", "libhelp.a", "helper.o"]);
    assert_eq!(p.status, 0, "{}", p.stderr);
    assert!(p.stdout.starts_with("\x7fELF"));

    let nma = compat(&dir, "nm", &["-A", "-U", "unit.o"]);
    assert_eq!(nma.status, 0, "{}", nma.stderr);
    assert!(nma.stdout.contains("unit.o:"), "{}", nma.stdout);
    assert!(!nma.stdout.contains(" U helper"), "{}", nma.stdout);
    let nmj = compat(&dir, "nm", &["-j", "helper.o"]);
    assert_eq!(nmj.status, 0, "{}", nmj.stderr);
    assert_eq!(nmj.stdout, "helper\nunused\n");

    for (tool, ver_prefix) in [
        ("as", "GNU assembler (Cap cap-compat-as) 2.42\n"),
        ("ld", "GNU ld (Cap cap-compat-ld) 2.42\n"),
        ("ar", "GNU ar (Cap cap-compat-ar) 2.42\n"),
        ("ranlib", "GNU ranlib (Cap cap-compat-ranlib) 2.42\n"),
        ("nm", "GNU nm (Cap cap-compat-nm) 2.42\n"),
        ("objcopy", "GNU objcopy (Cap cap-compat-objcopy) 2.42\n"),
    ] {
        let h1 = compat(&dir, tool, &["--help"]);
        assert_eq!(h1.status, 0, "{tool} --help: {}", h1.stderr);
        assert!(h1.stdout.contains("Usage:"), "{tool}: {}", h1.stdout);
        let h2 = compat(&dir, tool, &["-h"]);
        assert_eq!(h2.status, 0, "{tool} -h: {}", h2.stderr);
        assert!(h2.stdout.contains("Usage:"), "{tool}: {}", h2.stdout);
        let v1 = compat(&dir, tool, &["-V"]);
        assert_eq!(
            (v1.status, v1.stdout.as_str()),
            (0, ver_prefix),
            "{tool} -V"
        );
        let v2 = compat(&dir, tool, &["--version"]);
        assert_eq!(
            (v2.status, v2.stdout.as_str()),
            (0, ver_prefix),
            "{tool} --version"
        );
    }
}

#[test]
fn assembler_emit_lisp_parity_and_target_forwarding() {
    let dir = scratch("as-emit-lisp-parity");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(
        dir.join("boot.s"),
        "\t.text\n\t.globl _start\n_start:\n\tret\n",
    )
    .unwrap();

    // Default output is <stem>.s.lisp (not a.lisp).
    let def = compat(&dir, "as", &["--emit-lisp", "boot.s"]);
    assert_eq!(def.status, 0, "{}", def.stderr);
    assert!(dir.join("boot.s.lisp").is_file());
    assert!(!dir.join("a.lisp").exists());

    // -march / -mabi are validated and forwarded on --emit-lisp.
    let pr = compat(
        &dir,
        "as",
        &[
            "--print",
            "--emit-lisp",
            "-march=rv64imac",
            "-mabi=lp64",
            "boot.s",
        ],
    );
    assert_eq!(pr.status, 0, "{}", pr.stderr);
    assert!(pr.stdout.contains("--target rv64imac"), "{}", pr.stdout);
    assert!(pr.stdout.contains("--abi lp64"), "{}", pr.stdout);

    let bad = compat(&dir, "as", &["--emit-lisp", "-march=not-an-isa", "boot.s"]);
    assert_eq!(bad.status, 1, "{}", bad.stderr);

    // Side-by-side --emit-lisp-dir mirrors .s.lisp alongside .o.
    let side = compat(
        &dir,
        "as",
        &["--emit-lisp-dir", "mirror", "-o", "sub/boot.o", "boot.s"],
    );
    assert_eq!(side.status, 0, "{}", side.stderr);
    assert!(dir.join("sub/boot.o").is_file());
    assert!(dir.join("mirror/sub/boot.s.lisp").is_file());
}

#[test]
fn ar_extracts_all_selected_and_thin_members() {
    let dir = scratch("ar-extract");
    std::fs::write(dir.join("one.s"), ".text\n.globl one\none:\n ret\n").unwrap();
    std::fs::write(dir.join("two.s"), ".text\n.globl two\ntwo:\n ret\n").unwrap();
    let r = compat(&dir, "as", &["-o", "one.o", "one.s"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(&dir, "as", &["-o", "two.o", "two.s"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let orig_one = std::fs::read(dir.join("one.o")).unwrap();
    let orig_two = std::fs::read(dir.join("two.o")).unwrap();

    let r = compat(&dir, "ar", &["rcs", "libpair.a", "one.o", "two.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);

    // Extract all members into a clean subdirectory (matching GNU libtool `ar x`)
    let ext_all = dir.join("ext-all");
    std::fs::create_dir_all(&ext_all).unwrap();
    let r = crate::cap(&ext_all, "cap-compat", &["ar", "xv", "../libpair.a"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("x - one.o"), "{}", r.stdout);
    assert!(r.stdout.contains("x - two.o"), "{}", r.stdout);
    assert_eq!(std::fs::read(ext_all.join("one.o")).unwrap(), orig_one);
    assert_eq!(std::fs::read(ext_all.join("two.o")).unwrap(), orig_two);

    // Extract only a selected member with `xo` modifier
    let ext_one = dir.join("ext-one");
    std::fs::create_dir_all(&ext_one).unwrap();
    let r = crate::cap(&ext_one, "cap-compat", &["ar", "xo", "../libpair.a", "two.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(!ext_one.join("one.o").exists());
    assert_eq!(std::fs::read(ext_one.join("two.o")).unwrap(), orig_two);

    // Extract from a thin archive
    let r = compat(&dir, "ar", &["--thin", "rc", "thinpair.a", "one.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let ext_thin = dir.join("ext-thin");
    std::fs::create_dir_all(&ext_thin).unwrap();
    let r = crate::cap(&ext_thin, "cap-compat", &["ar", "x", "../thinpair.a"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(std::fs::read(ext_thin.join("one.o")).unwrap(), orig_one);
}
