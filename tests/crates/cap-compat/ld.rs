// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{compat, scratch};

const KERNEL: &str = "\t.section .head.text,\"ax\"
\t.globl _start
_start:
\tcall start_kernel
\t.text
\t.globl start_kernel
start_kernel:
\tld a0, jiffies
\tret
\t.section .text.unused,\"ax\"
\t.globl unused
unused:
\tret
\t.section .rodata,\"a\"
banner:
\t.word 7
\t.data
\t.globl jiffies_64
jiffies_64:
\t.dword 1
";

const SCRIPT: &str = "/* vmlinux.lds-style */
OUTPUT_ARCH(riscv)
ENTRY(_start)
jiffies = jiffies_64;
SECTIONS
{
\t. = 0x80200000;
\t.head.text : { KEEP(*(.head.text)) }
\t.text : { *(.text .text.*) }
\t. = ALIGN(4096);
\t.rodata : { *(.rodata .rodata.*) }
\t.data : { *(.data .data.*) }
}
";

fn sections(path: &std::path::Path) -> Vec<(String, u64)> {
    let b = std::fs::read(path).unwrap();
    let u16_at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as usize;
    let u64_at = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let u32_at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize;
    assert_eq!(b[4], 2, "ELF64");
    let shoff = u64_at(0x28) as usize;
    let (size, count, names) = (u16_at(0x3a), u16_at(0x3c), u16_at(0x3e));
    let strtab = u64_at(shoff + names * size + 0x18) as usize;
    let mut out = Vec::new();
    for k in 1..count {
        let h = shoff + k * size;
        let flags = u64_at(h + 8);
        if flags & 2 == 0 {
            continue;
        }
        let name = &b[strtab + u32_at(h)..];
        let end = name.iter().position(|&c| c == 0).unwrap();
        out.push((
            String::from_utf8_lossy(&name[..end]).to_string(),
            u64_at(h + 0x10),
        ));
    }
    out
}

fn symbols(path: &std::path::Path) -> Vec<(String, u64)> {
    let b = std::fs::read(path).unwrap();
    let u16_at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as usize;
    let u32_at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) as usize;
    let u64_at = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    assert_eq!(b[4], 2, "ELF64");
    let shoff = u64_at(0x28) as usize;
    let (size, count) = (u16_at(0x3a), u16_at(0x3c));
    let mut out = Vec::new();
    for k in 1..count {
        let h = shoff + k * size;
        if u32_at(h + 4) != 2 {
            continue;
        }
        let sym_off = u64_at(h + 0x18) as usize;
        let sym_size = u64_at(h + 0x20) as usize;
        let link = u32_at(h + 0x28);
        let entsize = u64_at(h + 0x38) as usize;
        let str_off = u64_at(shoff + link * size + 0x18) as usize;
        let mut off = 0;
        while off + entsize <= sym_size {
            let s = sym_off + off;
            let name_idx = u32_at(s);
            let name = &b[str_off + name_idx..];
            let end = name.iter().position(|&c| c == 0).unwrap();
            if end > 0 {
                out.push((
                    String::from_utf8_lossy(&name[..end]).to_string(),
                    u64_at(s + 8),
                ));
            }
            off += entsize;
        }
    }
    out
}

fn entry(path: &std::path::Path) -> u64 {
    let b = std::fs::read(path).unwrap();
    u64::from_le_bytes(b[0x18..0x20].try_into().unwrap())
}

#[test]
fn the_assembler_runs_cap_as_in_gnu_syntax() {
    let dir = scratch("as");
    std::fs::write(dir.join("k.s"), KERNEL).unwrap();
    let r = compat(&dir, "as", &["--version"]);
    assert_eq!(r.stdout, "GNU assembler (Cap cap-compat-as) 2.42\n");
    let r = compat(
        &dir,
        "as",
        &[
            "--print",
            "-march=rv64imac",
            "-mabi=lp64",
            "-o",
            "k.o",
            "k.s",
        ],
    );
    assert_eq!(
        r.stdout.trim(),
        "cap-lang-asm import --temp-dir . --target rv64imac --abi lp64 -o k.s.lisp k.s\ncap-as --temp-dir . --target rv64imac --abi lp64 -o k.o k.s.lisp"
    );
    let r = compat(&dir, "as", &["-mno-relax", "-o", "k.o", "k.s"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(&std::fs::read(dir.join("k.o")).unwrap()[..4], b"\x7fELF");
    assert!(dir.join("k.s.lisp").is_file(), "default as keeps sibling k.s.lisp");
    let r = compat(&dir, "as", &["-mfoo", "k.s"]);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("'-mfoo'"), "{}", r.stderr);
}

#[test]
fn ld_flags_become_cap_ld_flags() {
    let dir = scratch("ld-flags");
    let r = compat(&dir, "ld", &["--version"]);
    assert!(
        r.stdout.starts_with("GNU ld (Cap cap-compat-ld) 2.42\n"),
        "{}",
        r.stdout
    );
    let r = compat(
        &dir,
        "ld",
        &[
            "--print",
            "-m",
            "elf64lriscv",
            "-shared",
            "-Bsymbolic",
            "-z",
            "notext",
            "-z",
            "norelro",
            "--no-relax-gp",
            "--gc-sections",
            "-e",
            "go",
            "--defsym=x=1",
            "-o",
            "out.so",
            "a.o",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        r.stdout.trim(),
        "cap-ld --temp-dir . -o out.so -shared -Bsymbolic --no-relax-gp --gc --entry go --define x=1 a.o"
    );
    let r = compat(
        &dir,
        "ld",
        &[
            "--print",
            "-r",
            "-Ttext",
            "0x1000",
            "--oformat=binary",
            "a.o",
        ],
    );
    assert_eq!(
        r.stdout.trim(),
        "cap-ld --temp-dir . -o a.out -r --text-start 0x1000 --raw a.o"
    );
    for (args, named) in [
        (&["-z", "no-such-keyword", "a.o"][..], "'no-such-keyword'"),
        (&["--build-id=uuid", "a.o"][..], "'--build-id=uuid'"),
        (&["-m", "elf_x86_64", "a.o"][..], "'-m'"),
        (&["--bogus-ld-flag", "a.o"][..], "'--bogus-ld-flag'"),
        (&["-lnothere", "a.o"][..], "'-lnothere'"),
        (&["--icf=all", "a.o"][..], "--icf=all"),
        (&["--crel", "a.o"][..], "--crel"),
        (&["-z", "crel", "a.o"][..], "'crel'"),
    ] {
        let r = compat(&dir, "ld", args);
        assert_eq!(r.status, 1, "{args:?}");
        assert!(r.stderr.contains(named), "{args:?}: {}", r.stderr);
    }
    let ok_icf = compat(
        &dir,
        "ld",
        &[
            "--print",
            "--gc-sections",
            "--print-gc-sections",
            "--icf=safe",
            "-z",
            "relro",
            "-z",
            "now",
            "-z",
            "nostart-stop-gc",
            "a.o",
        ],
    );
    assert_eq!(ok_icf.status, 0, "{}", ok_icf.stderr);
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(dir.join("lib/libk.a"), "!<arch>\n").unwrap();
    let r = compat(&dir, "ld", &["--print", "-Llib", "-lk", "a.o"]);
    assert!(r.stdout.trim().ends_with(" lib/libk.a a.o"), "{}", r.stdout);
}

#[test]
fn a_vmlinux_style_script_links_where_it_says() {
    let dir = scratch("ld-script");
    std::fs::write(dir.join("k.s"), KERNEL).unwrap();
    std::fs::write(dir.join("vmlinux.lds"), SCRIPT).unwrap();
    let r = compat(&dir, "as", &["-o", "k.o", "k.s"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(
        &dir,
        "ld",
        &["--print", "-T", "vmlinux.lds", "-o", "vmlinux", "k.o"],
    );
    assert_eq!(
        r.stdout.trim(),
        "cap-ld --temp-dir . -o vmlinux --script vmlinux.lds k.o"
    );
    let r = compat(&dir, "ld", &["-T", "vmlinux.lds", "-o", "vmlinux", "k.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        dir.join("vmlinux.build.lisp").is_file(),
        "auto-emitted vmlinux.build.lisp when companion k.s.lisp exists"
    );
    let image = dir.join("vmlinux");
    assert_eq!(entry(&image), 0x8020_0000);
    let s = sections(&image);
    let names: Vec<&str> = s.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, [".head.text", ".text", ".rodata", ".data"], "{s:?}");
    assert_eq!(s[0].1, 0x8020_0000);
    assert_eq!(s[2].1 % 4096, 0, "{s:?}");
    let r = compat(
        &dir,
        "ld",
        &["-T", "vmlinux.lds", "--gc-sections", "-o", "gc", "k.o"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let names: Vec<String> = sections(&dir.join("gc"))
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, [".head.text", ".text", ".data"]);
}

#[test]
fn zephyr_linker_script_features_translate_and_link() {
    let dir = scratch("ld-zephyr-script");
    std::fs::write(
        dir.join("z.s"),
        concat!(
            ".section .text.entry, \"ax\"\n",
            ".globl __start\n",
            "__start:\n",
            "    addi a0, zero, 0\n",
            "    ret\n",
            ".section .z_init_EARLY_0, \"a\"\n",
            ".word 0x11111111\n",
            ".section .z_init_POST_KERNEL_0, \"a\"\n",
            ".word 0x22222222\n",
            ".section .custom_rw, \"aw\"\n",
            ".word 0x33333333\n",
            ".section .bss.z, \"aw\", @nobits\n",
            ".space 16\n",
        ),
    )
    .unwrap();
    let r = compat(&dir, "as", &["-march=rv64imac", "-o", "z.o", "z.s"]);
    assert_eq!(r.status, 0, "{}", r.stderr);

    std::fs::write(
        dir.join("linker.cmd"),
        concat!(
            "OUTPUT_FORMAT(\"elf64-littleriscv\")\n",
            "ENTRY(__start)\n",
            "MEMORY {\n",
            "    RAM (wx) : ORIGIN = 0x80000000, LENGTH = 0x100000\n",
            "}\n",
            "SECTIONS {\n",
            "    __rom_region_start = 0x80000000;\n",
            "    .text : {\n",
            "        *(.text.entry)\n",
            "        *(.text*)\n",
            "    } > RAM\n",
            "    initlevel : SUBALIGN(4) {\n",
            "        __init_start = .;\n",
            "        __init_EARLY_start = .;\n",
            "        KEEP(*(SORT(.z_init_EARLY*)));\n",
            "        __init_POST_KERNEL_start = .;\n",
            "        KEEP(*(SORT(.z_init_POST_KERNEL*)));\n",
            "        __init_end = .;\n",
            "    } > RAM\n",
            "    .data : {\n",
            "        __data_start = .;\n",
            "        KEEP(*(.custom_rw))\n",
            "        __data_end = .;\n",
            "    } > RAM\n",
            "    .bss (NOLOAD) : {\n",
            "        __bss_start = .;\n",
            "        KEEP(*(.bss*))\n",
            "        __bss_end = .;\n",
            "    } > RAM\n",
            "    PROVIDE(__data_load_start = LOADADDR(.data));\n",
            "    HIDDEN(__data_size = __data_end - __data_start);\n",
            "    ASSERT(__init_end >= __init_start, \"init bounds\");\n",
            "}\n",
        ),
    )
    .unwrap();

    let r = compat(
        &dir,
        "ld",
        &[
            "-T",
            "linker.cmd",
            "--gc-sections",
            "-u",
            "__start",
            "-Map=zephyr.map",
            "-o",
            "zephyr.elf",
            "z.o",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        dir.join("zephyr.map").exists(),
        "map file should be written"
    );
    let image = dir.join("zephyr.elf");
    assert_eq!(entry(&image), 0x8000_0000);
    let syms = symbols(&image);
    let sym = |name: &str| -> u64 {
        syms.iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("missing symbol {name} in {syms:?}"))
            .1
    };
    assert_eq!(sym("__rom_region_start"), 0x8000_0000);
    assert!(sym("__init_POST_KERNEL_start") > sym("__init_EARLY_start"));
    assert!(sym("__init_end") > sym("__init_POST_KERNEL_start"));
    assert_eq!(sym("__data_load_start"), sym("__data_start"));
    assert_eq!(sym("__data_size"), sym("__data_end") - sym("__data_start"));
    assert!(sym("__data_size") >= 4);
    assert!(sym("__bss_end") >= sym("__bss_start") + 16);
}

#[test]
fn a_script_feature_cap_ld_lacks_is_named_with_its_line() {
    let dir = scratch("ld-unsupported");
    for (script, named) in [
        (
            "SECTIONS {\n .text : AT(foo) { *(.text) }\n}\n",
            "2: unsupported linker script feature: AT of something not a number",
        ),
        (
            "SECTIONS {\n .text : { . = 0x1000; *(.text) }\n}\n",
            "2: unsupported linker script feature: setting . inside an output section",
        ),
        (
            "INSERT AFTER .text;\n",
            "1: unsupported linker script feature: INSERT",
        ),
        (
            "SECTIONS {\n OVERLAY : { .a { *(.a) } }\n}\n",
            "2: unsupported linker script feature: OVERLAY",
        ),
    ] {
        std::fs::write(dir.join("x.lds"), script).unwrap();
        let r = compat(&dir, "ld", &["-T", "x.lds", "a.o"]);
        assert_eq!(r.status, 1, "{script}");
        assert!(
            r.stderr.contains(&format!("x.lds:{named}")),
            "{script}: {}",
            r.stderr
        );
    }
}

#[test]
fn linux_vmlinux_and_vdso_linker_scripts_link_end_to_end() {
    let dir = scratch("ld-linux-scripts");
    std::fs::write(
        dir.join("k.s"),
        concat!(
            ".section .head.text, \"ax\"\n",
            ".globl _start\n",
            "_start:\n",
            "    addi a0, zero, 0\n",
            "    ret\n",
            ".section .text.alpha, \"ax\"\n",
            ".globl alpha\n",
            "alpha:\n",
            "    ret\n",
            ".section runtime_ptr_foo, \"a\"\n",
            ".word 0x12345678\n",
            ".section .data..init_thread_info, \"aw\"\n",
            ".word 1\n",
        ),
    )
    .unwrap();
    let r = compat(&dir, "as", &["-march=rv64imac", "-o", "k.o", "k.s"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    std::fs::write(
        dir.join("vmlinux.lds"),
        concat!(
            "__alias_end = __late_end;\n",
            "OUTPUT_ARCH(riscv)\n",
            "ENTRY(_start)\n",
            "SECTIONS {\n",
            "  . = ((((-1))) - 0x80000000 + 1);\n",
            "  .head.text : AT(ADDR(.head.text) - ((((-1))) - 0x80000000 + 1)) { KEEP(*(.head.text)) }\n",
            "  . = ALIGN((1 << 12));\n",
            "  .text : { *(.text .text.[a-z]*) }\n",
            "  runtime_ptr_foo : { __start_runtime_ptr_foo = .; KEEP(*(runtime_ptr_foo)) __stop_runtime_ptr_foo = .; }\n",
            "  .data : { . = ALIGN(4096); __start_stack = .; KEEP(*(.data..init_thread_info)) . = __start_stack + ((1 << 12) << 2); __end_stack = .; }\n",
            "  .pad : { BYTE(0); . = ALIGN(0x200); }\n",
            "  __late_end = .;\n",
            "  size$_stack = ABSOLUTE(__end_stack - __start_stack);\n",
            "}\n",
        ),
    )
    .unwrap();
    let r = compat(&dir, "ld", &["-T", "vmlinux.lds", "-o", "vmlinux", "k.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        dir.join("vmlinux.build.lisp").is_file(),
        "auto-emitted vmlinux.build.lisp when companion k.s.lisp exists"
    );
    let syms = symbols(&dir.join("vmlinux"));
    let sym = |name: &str| -> u64 {
        syms.iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("missing {name} in {syms:?}"))
            .1
    };
    assert_eq!(sym("_start"), 0xffff_ffff_8000_0000);
    assert!(sym("__start_runtime_ptr_foo") >= 0xffff_ffff_8000_1000);
    assert_eq!(
        sym("__stop_runtime_ptr_foo") - sym("__start_runtime_ptr_foo"),
        4
    );
    assert_eq!(sym("size$_stack"), 16384);
    assert_eq!(sym("__alias_end"), sym("__late_end"));

    std::fs::write(
        dir.join("vdso.s"),
        concat!(
            ".text\n",
            ".globl __vdso_rt_sigreturn\n",
            "__vdso_rt_sigreturn:\n",
            "    call helper\n",
            "    ret\n",
            ".globl helper\n",
            "helper:\n",
            "    ret\n",
        ),
    )
    .unwrap();
    let r = compat(&dir, "as", &["-march=rv64imac", "-o", "vdso.o", "vdso.s"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    std::fs::write(
        dir.join("vdso.lds"),
        concat!(
            "OUTPUT_ARCH(riscv)\n",
            "SECTIONS {\n",
            "  PROVIDE(vdso_u_data = . - 4 * (1 << 12));\n",
            "  . = SIZEOF_HEADERS;\n",
            "  .text : { *(.text) } :text\n",
            "}\n",
            "PHDRS { text PT_LOAD FLAGS(5) FILEHDR PHDRS; }\n",
            "VERSION { LINUX_4.15 { global: __vdso_rt_sigreturn; local: *; }; }\n",
        ),
    )
    .unwrap();
    let r = compat(
        &dir,
        "ld",
        &["-shared", "-T", "vdso.lds", "-o", "vdso.so", "vdso.o"],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(&dir, "readelf", &["-rW", "vdso.so"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("R_RISCV_JUMP_SLOT"),
        "VERSION local:* should bind internal calls locally:\n{}",
        r.stdout
    );
}

#[test]
fn bit_for_bit_parity_between_cap_ld_and_cap_compat_ld_scripts() {
    let dir = scratch("ld-script-parity");
    std::fs::write(dir.join("k.s"), KERNEL).unwrap();
    std::fs::write(dir.join("vmlinux.lds"), SCRIPT).unwrap();
    let r = compat(&dir, "as", &["-o", "k.o", "k.s"]);
    assert_eq!(r.status, 0, "{}", r.stderr);

    let r = compat(&dir, "ld", &["-T", "vmlinux.lds", "-o", "via-compat", "k.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);

    let cap_ld = std::path::PathBuf::from(env!("CARGO_BIN_EXE_cap-compat"))
        .parent()
        .unwrap()
        .join("cap-ld");
    let direct = std::process::Command::new(&cap_ld)
        .args(["-T", "vmlinux.lds", "-o", "via-cap-ld", "k.o"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert_eq!(
        direct.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&direct.stderr)
    );
    assert_eq!(
        std::fs::read(dir.join("via-compat")).unwrap(),
        std::fs::read(dir.join("via-cap-ld")).unwrap(),
        "cap-compat-ld -T and cap-ld -T must produce bit-for-bit identical ELF outputs"
    );
}

#[test]
fn lto_and_verdict_axioms_flags_forwarded() {
    let dir = scratch("ld-step2-flags");
    let r = compat(
        &dir,
        "ld",
        &[
            "--print",
            "--lto",
            "--emit-verdict-axioms",
            "out.verdict.axioms",
            "-o",
            "out",
            "a.o",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("--lto"), "{}", r.stdout);
    assert!(
        r.stdout.contains("--emit-verdict-axioms out.verdict.axioms"),
        "{}",
        r.stdout
    );
}

#[test]
fn version_script_symbolic_functions_soname_and_rv64y_triple_forward() {
    let dir = scratch("ld-ver-flags-rv64y");
    let r = compat(
        &dir,
        "ld",
        &[
            "--print",
            "-shared",
            "--version-script=lib.map",
            "-Bsymbolic-functions",
            "-soname",
            "libdemo.so.1",
            "-o",
            "libdemo.so",
            "a.o",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("--version-script lib.map"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("-Bsymbolic-functions"), "{}", r.stdout);
    assert!(r.stdout.contains("--soname libdemo.so.1"), "{}", r.stdout);

    let r = compat(
        &dir,
        "ld",
        &[
            "--print",
            "--pie",
            "--dynamic-linker=/lib/ld-linux-riscv64-l64pc128d.so.1",
            "-o",
            "app",
            "a.o",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("--dynamic-linker /lib/ld-linux-riscv64-l64pc128d.so.1"),
        "{}",
        r.stdout
    );

    // Verify riscv64y-linux-gnu and riscv64y-unknown-linux-gnu triples in cap-compat-gcc
    for triple in ["riscv64y-linux-gnu", "riscv64y-unknown-linux-gnu"] {
        let ma = compat(
            &dir,
            "gcc",
            &[&format!("--target={triple}"), "-print-multiarch"],
        );
        assert_eq!(ma.status, 0, "{triple}: {}", ma.stderr);
        assert_eq!(ma.stdout, "riscv64y-linux-gnu\n");

        std::fs::write(dir.join("probe.c"), "int ok(void) { return 0; }\n").unwrap();
        let pr = compat(
            &dir,
            "gcc",
            &[
                "--print",
                &format!("--target={triple}"),
                "-c",
                "probe.c",
                "-o",
                "probe.o",
            ],
        );
        assert_eq!(pr.status, 0, "{triple}: {}", pr.stderr);
        assert!(pr.stdout.contains("rv64imafdcy"), "{triple}: {}", pr.stdout);
        assert!(pr.stdout.contains("--allow-draft y=0.9.10"), "{triple}: {}", pr.stdout);
    }

    // Verify -Wl,--version-script= and -Wl,-Bsymbolic-functions forwarding via cap-compat-gcc
    let pr = compat(
        &dir,
        "gcc",
        &[
            "--print",
            "--target=riscv64y-linux-gnu",
            "-shared",
            "-nostdlib",
            "-Wl,--version-script=lib.map,-Bsymbolic-functions,-soname,libx.so.1",
            "probe.c",
            "-o",
            "libx.so",
        ],
    );
    assert_eq!(pr.status, 0, "{}", pr.stderr);
    assert!(
        pr.stdout.contains("--version-script=lib.map"),
        "{}",
        pr.stdout
    );
    assert!(pr.stdout.contains("-Bsymbolic-functions"), "{}", pr.stdout);
}
