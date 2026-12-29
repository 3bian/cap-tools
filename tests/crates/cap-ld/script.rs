// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::*;

fn vmlinux_object() -> Obj {
    let mut o = Obj::new(64);
    o.text(".head.text", &[0x97, 0, 0, 0, 0xe7, 0x80, 0, 0])
        .rel(0, 19, "start_kernel", 0)
        .global("_start", ".head.text", 0)
        .text(".text", &nops(2))
        .global("start_kernel", ".text", 0)
        .text(".text.unused", &nops(4))
        .global("unused", ".text.unused", 0)
        .section(".rodata", ALLOC, 4, &[7, 0, 0, 0])
        .section(".data", ALLOC | WRITE, 8, &[1, 0, 0, 0, 0, 0, 0, 0])
        .global("jiffies_64", ".data", 0)
        .section(".note.discard", ALLOC, 4, &[0xde, 0xad, 0xbe, 0xef]);
    o
}

#[test]
fn native_script_vmlinux_layout_and_gc() {
    let dir = scratch("script-vmlinux");
    vmlinux_object().save(&dir, "k.o");
    let script = "\
/* vmlinux.lds-style */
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
\t/DISCARD/ : { *(.note.discard) }
}
";
    std::fs::write(dir.join("vmlinux.lds"), script).unwrap();

    link_ok(&dir, &["-T", "vmlinux.lds", "-o", "vmlinux-t", "k.o"]);
    link_ok(
        &dir,
        &["--script", "vmlinux.lds", "-o", "vmlinux-long", "k.o"],
    );
    link_ok(
        &dir,
        &["--script=vmlinux.lds", "-o", "vmlinux-eq", "k.o"],
    );
    link_ok(&dir, &["-Tvmlinux.lds", "-o", "vmlinux-joined", "k.o"]);

    let base = std::fs::read(dir.join("vmlinux-t")).unwrap();
    assert_eq!(base, std::fs::read(dir.join("vmlinux-long")).unwrap());
    assert_eq!(base, std::fs::read(dir.join("vmlinux-eq")).unwrap());
    assert_eq!(base, std::fs::read(dir.join("vmlinux-joined")).unwrap());

    let elf = Elf::read(&dir.join("vmlinux-t"));
    assert_eq!(elf.entry, 0x8020_0000);
    let alloc_names: Vec<&str> = elf
        .sections
        .iter()
        .filter(|s| s.flags & ALLOC != 0)
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(alloc_names, [".head.text", ".text", ".rodata", ".data"]);
    assert_eq!(elf.section(".head.text").address, 0x8020_0000);
    assert_eq!(elf.section(".rodata").address % 4096, 0);
    assert_eq!(elf.symbol("jiffies"), elf.symbol("jiffies_64"));
    assert!(!elf.has(".note.discard"));

    // Bit-for-bit parity against equivalent explicit cap-ld flags.
    link_ok(
        &dir,
        &[
            "-o",
            "vmlinux-explicit",
            "--entry",
            "_start",
            "--define",
            "jiffies=jiffies_64",
            "--keep",
            ".head.text",
            "--section-start",
            ".head.text=0x80200000",
            "--align",
            ".rodata=4096",
            "--discard",
            ".note.discard",
            "--order",
            ".head.text,.text,.rodata,.data",
            "k.o",
        ],
    );
    assert_eq!(base, std::fs::read(dir.join("vmlinux-explicit")).unwrap());

    // GC keeps .head.text, reachable .text, and .data (referenced by jiffies = jiffies_64).
    link_ok(&dir, &["-T", "vmlinux.lds", "--gc", "-o", "gc", "k.o"]);
    let gc = Elf::read(&dir.join("gc"));
    let gc_names: Vec<&str> = gc
        .sections
        .iter()
        .filter(|s| s.flags & ALLOC != 0)
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(gc_names, [".head.text", ".text", ".data"]);
}

#[test]
fn native_script_zephyr_memory_sort_provide_and_subalign() {
    let dir = scratch("script-zephyr");
    let mut o = Obj::new(64);
    o.text(".text.entry", &nops(2))
        .global("__start", ".text.entry", 0)
        .section(".z_init_POST_KERNEL_0", ALLOC, 4, &[0x22; 4])
        .section(".z_init_EARLY_0", ALLOC, 4, &[0x11; 4])
        .section(".custom_rw", ALLOC | WRITE, 4, &[0x33; 4])
        .nobits(".bss.z", ALLOC | WRITE, 8, 16);
    o.save(&dir, "z.o");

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

    link_ok(
        &dir,
        &["-T", "linker.cmd", "--gc", "-o", "zephyr.elf", "z.o"],
    );
    let elf = Elf::read(&dir.join("zephyr.elf"));
    assert_eq!(elf.entry, 0x8000_0000);
    assert_eq!(elf.symbol("__rom_region_start"), 0x8000_0000);
    assert!(elf.symbol("__init_POST_KERNEL_start") > elf.symbol("__init_EARLY_start"));
    assert!(elf.symbol("__init_end") > elf.symbol("__init_POST_KERNEL_start"));
    assert_eq!(elf.symbol("__data_load_start"), elf.symbol("__data_start"));
    assert_eq!(
        elf.symbol("__data_size"),
        elf.symbol("__data_end") - elf.symbol("__data_start")
    );
    assert!(elf.symbol("__data_size") >= 4);
    assert!(elf.symbol("__bss_end") >= elf.symbol("__bss_start") + 16);
}

#[test]
fn native_script_linux_vmlinux_and_vdso_phdrs_version() {
    let dir = scratch("script-linux");
    let mut k = Obj::new(64);
    k.text(".head.text", &nops(2))
        .global("_start", ".head.text", 0)
        .text(".text.alpha", &nops(1))
        .global("alpha", ".text.alpha", 0)
        .section("runtime_ptr_foo", ALLOC, 4, &[0x78, 0x56, 0x34, 0x12])
        .section(".data..init_thread_info", ALLOC | WRITE, 4, &[1, 0, 0, 0]);
    k.save(&dir, "k.o");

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

    link_ok(&dir, &["-T", "vmlinux.lds", "-o", "vmlinux", "k.o"]);
    let elf = Elf::read(&dir.join("vmlinux"));
    assert_eq!(elf.symbol("_start"), 0xffff_ffff_8000_0000);
    assert!(elf.symbol("__start_runtime_ptr_foo") >= 0xffff_ffff_8000_1000);
    assert_eq!(
        elf.symbol("__stop_runtime_ptr_foo") - elf.symbol("__start_runtime_ptr_foo"),
        4
    );
    assert_eq!(elf.symbol("size$_stack"), 16384);
    assert_eq!(elf.symbol("__alias_end"), elf.symbol("__late_end"));

    // vDSO script with PHDRS single-load and VERSION { local: *; }
    let mut vdso = Obj::new(64);
    vdso.text(".text", &[0x97, 0, 0, 0, 0xe7, 0x80, 0, 0, 0x67, 0x80, 0, 0])
        .rel(0, 19, "helper", 0)
        .global("__vdso_rt_sigreturn", ".text", 0)
        .text(".text.helper", &[0x67, 0x80, 0, 0])
        .global("helper", ".text.helper", 0);
    vdso.save(&dir, "vdso.o");

    std::fs::write(
        dir.join("vdso.lds"),
        concat!(
            "OUTPUT_ARCH(riscv)\n",
            "SECTIONS {\n",
            "  PROVIDE(vdso_u_data = . - 4 * (1 << 12));\n",
            "  . = SIZEOF_HEADERS;\n",
            "  .text : { *(.text .text.*) } :text\n",
            "}\n",
            "PHDRS { text PT_LOAD FLAGS(5) FILEHDR PHDRS; }\n",
            "VERSION { LINUX_4.15 { global: __vdso_rt_sigreturn; local: *; }; }\n",
        ),
    )
    .unwrap();

    link_ok(
        &dir,
        &["-shared", "-T", "vdso.lds", "-o", "vdso.so", "vdso.o"],
    );
    let so = Elf::read(&dir.join("vdso.so"));
    let load_segs = so.segments.iter().filter(|s| s.kind == 1).count();
    assert_eq!(load_segs, 1, "PHDRS single PT_LOAD should emit one load segment");
    assert!(
        !so.has(".rela.plt"),
        "VERSION local:* should bind internal calls locally without PLT jump slots"
    );
}

#[test]
fn native_script_search_dir_input_and_group() {
    let dir = scratch("script-input-group");
    std::fs::create_dir_all(dir.join("libs")).unwrap();

    let mut main_obj = Obj::new(64);
    main_obj
        .text(".text", &[0x97, 0, 0, 0, 0xe7, 0x80, 0, 0])
        .rel(0, 19, "lib_fn", 0)
        .global("_start", ".text", 0)
        .undefined("lib_fn");
    main_obj.save(&dir, "main.o");

    let mut lib_obj = Obj::new(64);
    lib_obj
        .text(".text", &nops(2))
        .global("lib_fn", ".text", 0);
    archive(&dir.join("libs"), "libhelper.a", &[("helper.o", &lib_obj)]);

    std::fs::write(
        dir.join("group.lds"),
        concat!(
            "SEARCH_DIR(\"libs\")\n",
            "INPUT(main.o)\n",
            "GROUP(AS_NEEDED(-lhelper))\n",
            "ENTRY(_start)\n",
            "SECTIONS {\n",
            "  . = 0x80000000;\n",
            "  .text : { *(.text) }\n",
            "}\n",
        ),
    )
    .unwrap();

    link_ok(&dir, &["-T", "group.lds", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    assert_eq!(elf.entry, 0x8000_0000);
    assert!(elf.symbol("lib_fn") >= 0x8000_0000);
}

#[test]
fn native_script_unsupported_and_missing_diagnostics() {
    let dir = scratch("script-errors");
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
        let (status, err) = link(&dir, &["-T", "x.lds", "a.o"]);
        assert_eq!(status, 1, "{script}");
        assert!(
            err.contains(&format!("x.lds:{named}")),
            "{script}:\n{err}"
        );
    }

    let (status, err) = link(&dir, &["--script", "no-such-script.lds", "a.o"]);
    assert_eq!(status, 1);
    assert!(
        err.contains("cannot read the linker script") && err.contains("no-such-script.lds"),
        "{err}"
    );
}

#[test]
fn dot_plus_equals_reserves_noload_heap_and_stacks() {
    let dir = scratch("script-dot-plus-eq");
    let mut o = Obj::new(32);
    o.text(".text", &nops(2)).global("_start", ".text", 0);
    o.save(&dir, "a.o");
    let script = "\
OUTPUT_ARCH(riscv)
ENTRY(_start)
MEMORY { RAM (rwx) : ORIGIN = 0x80000000, LENGTH = 128M }
SECTIONS {
  .text : { *(.text) } > RAM
  .heap (NOLOAD) : ALIGN(64) {
    _heap_start = .;
    . += 8192;
    _heap_end = .;
  } > RAM
  .stacks (NOLOAD) : ALIGN(64) {
    _user_stack_bottom = .;
    . += 1024;
    _user_stack_top = .;
    _machine_stack_bottom = .;
    . += 1024;
    _machine_stack_top = .;
  } > RAM
}
";
    std::fs::write(dir.join("m.lds"), script).unwrap();
    link_ok(&dir, &["-T", "m.lds", "-o", "out.elf", "a.o"]);
    let elf = Elf::read(&dir.join("out.elf"));
    let hs = elf.symbol("_heap_start");
    let he = elf.symbol("_heap_end");
    let ub = elf.symbol("_user_stack_bottom");
    let ut = elf.symbol("_user_stack_top");
    let mb = elf.symbol("_machine_stack_bottom");
    let mt = elf.symbol("_machine_stack_top");
    assert_eq!(he - hs, 8192, "heap size must be 8192");
    assert_eq!(ut - ub, 1024, "user stack size must be 1024");
    assert_eq!(mb, ut, "machine stack starts where user stack ends");
    assert_eq!(mt - mb, 1024, "machine stack size must be 1024");
}
