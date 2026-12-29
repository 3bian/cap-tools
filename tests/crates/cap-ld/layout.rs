// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::*;

fn program(bits: u32) -> Obj {
    let mut o = Obj::new(bits);
    o.text(".text", &[0x97, 0, 0, 0, 0xe7, 0x80, 0, 0, 0x13, 0, 0, 0])
        .rel(0, 19, "helper", 0)
        .global("_start", ".text", 0)
        .text(".text.helper", &nops(2))
        .global("helper", ".text.helper", 0)
        .text(".text.unused", &nops(4))
        .global("unused", ".text.unused", 0)
        .text(".init", &nops(1))
        .global("init_code", ".init", 0)
        .section(".rodata", ALLOC, 8, &[1, 2, 3, 4, 5, 6, 7, 8])
        .section(".data", ALLOC | WRITE, 8, &[9; 16])
        .nobits(".bss", ALLOC | WRITE, 16, 64);
    o
}

#[test]
fn text_start_and_entry() {
    let dir = scratch("text-start");
    program(32).save(&dir, "a.o");
    link_ok(
        &dir,
        &[
            "a.o",
            "-o",
            "prog",
            "--entry",
            "_start",
            "--text-start",
            "0x80000000",
        ],
    );
    let elf = Elf::read(&dir.join("prog"));
    assert_eq!(elf.section(".text").address, 0x8000_0000);
    assert_eq!(elf.entry, elf.symbol("_start"));
    assert_eq!(elf.entry, 0x8000_0000);
    golden("text-start.table", &elf.table());
}

#[test]
fn default_layout_loads_the_headers() {
    let dir = scratch("default");
    program(64).save(&dir, "a.o");
    link_ok(&dir, &["a.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    let first = &elf.segments[0];
    assert_eq!(first.offset, 0);
    assert_eq!(first.address, 0x10000);
    golden("default.table", &elf.table());
}

#[test]
fn gc_keeps_what_entry_and_init_reach() {
    let dir = scratch("gc");
    program(64).save(&dir, "a.o");
    link_ok(&dir, &["a.o", "-o", "prog", "--gc", "--keep", ".init"]);
    let elf = Elf::read(&dir.join("prog"));
    let names: Vec<String> = elf
        .symbols(".symtab")
        .iter()
        .map(|s| s.name.clone())
        .collect();
    assert!(names.contains(&"helper".to_string()));
    assert!(names.contains(&"init_code".to_string()));
    assert!(!names.contains(&"unused".to_string()));
    assert_eq!(elf.section(".text").size, 12 + 8);
    assert!(!elf.has(".rodata") && !elf.has(".data") && !elf.has(".bss"));
    golden("gc.table", &elf.table());
    link_ok(&dir, &["a.o", "-o", "prog2", "--gc"]);
    let elf = Elf::read(&dir.join("prog2"));
    assert!(!elf.has(".init"));
}

#[test]
fn section_start_order_and_align() {
    let dir = scratch("flags");
    program(64).save(&dir, "a.o");
    link_ok(
        &dir,
        &[
            "a.o",
            "-o",
            "prog",
            "--section-start",
            ".data=0x40000000",
            "--order",
            ".rodata,.text",
            "--align",
            ".text=64",
        ],
    );
    let elf = Elf::read(&dir.join("prog"));
    assert_eq!(elf.section(".data").address, 0x4000_0000);
    assert!(elf.section(".rodata").address < elf.section(".text").address);
    assert_eq!(elf.section(".text").address % 64, 0);
    assert_eq!(elf.section(".text").align, 64);
    golden("flags.table", &elf.table());
}

#[test]
fn overlapping_section_start_is_k003() {
    let dir = scratch("overlap");
    program(64).save(&dir, "a.o");
    let (status, err) = link(
        &dir,
        &[
            "a.o",
            "-o",
            "prog",
            "--text-start",
            "0x20000",
            "--section-start",
            ".data=0x20004",
        ],
    );
    assert_eq!(status, 1);
    assert!(err.contains("K003") && err.contains("overlap"), "{err}");
}

#[test]
fn define_number_and_alias() {
    let dir = scratch("define");
    let mut o = Obj::new(64);
    o.text(".text", &nops(1)).global("_start", ".text", 0);
    o.section(".data", ALLOC | WRITE, 8, &[0; 16])
        .rel(0, 2, "where", 0)
        .rel(8, 2, "other", 4);
    o.undefined("where").undefined("other");
    o.save(&dir, "a.o");
    link_ok(
        &dir,
        &[
            "a.o",
            "-o",
            "prog",
            "--define",
            "where=0x1234",
            "--define",
            "other=_start",
        ],
    );
    let elf = Elf::read(&dir.join("prog"));
    let data = elf.contents(".data");
    assert_eq!(word(&data[0..], 8), 0x1234);
    assert_eq!(word(&data[8..], 8), elf.symbol("_start") + 4);
}

#[test]
fn missing_entry_is_k006_or_k001_when_named() {
    let dir = scratch("entry");
    let mut o = Obj::new(64);
    o.text(".text", &nops(1));
    o.save(&dir, "a.o");
    for args in [
        &["a.o", "-o", "prog"][..],
        &["a.o", "--pie", "-o", "prog"][..],
    ] {
        let (status, err) = link(&dir, args);
        assert_eq!(status, 1, "{args:?}");
        assert!(err.contains("K006") && err.contains("`_start`"), "{err}");
        assert!(!dir.join("prog").exists(), "{args:?}");
    }
    let (status, err) = link(&dir, &["a.o", "-o", "prog", "--entry", "begin"]);
    assert_eq!(status, 1);
    assert!(err.contains("K001") && err.contains("begin"), "{err}");
    link_ok(&dir, &["a.o", "--raw", "-o", "prog.bin"]);
    link_ok(&dir, &["-r", "a.o", "-o", "a2.o"]);
    let mut s = Obj::new(64);
    s.text(".text", &nops(2));
    s.global("_start", ".text", 4);
    s.save(&dir, "s.o");
    link_ok(&dir, &["s.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    assert_eq!(elf.entry, elf.section(".text").address + 4);
}

#[test]
fn bad_flags_are_command_line_errors() {
    let dir = scratch("flags-bad");
    program(64).save(&dir, "a.o");
    for args in [
        &["a.o", "--align", ".text=3"][..],
        &["a.o", "--section-start", ".text"][..],
        &["a.o", "-r", "--pie"][..],
        &["a.o", "--no-such-flag", "x.ld"][..],
    ] {
        let (status, _) = link(&dir, args);
        assert_eq!(status, 2, "{args:?}");
    }
}

#[test]
fn linker_symbols() {
    let dir = scratch("provided");
    let mut o = program(64);
    o.section(".data.refs", ALLOC | WRITE, 8, &[0; 32])
        .rel(0, 2, "__global_pointer$", 0)
        .rel(8, 2, "_end", 0)
        .rel(16, 2, "__bss_start", 0)
        .rel(24, 2, "_edata", 0);
    o.undefined("__global_pointer$")
        .undefined("_end")
        .undefined("__bss_start")
        .undefined("_edata");
    o.save(&dir, "a.o");
    link_ok(&dir, &["a.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    let refs = elf.contents(".data");
    let data = elf.section(".data");
    let bss = elf.section(".bss");
    assert_eq!(word(&refs[16..], 8), data.address + 0x800);
    assert_eq!(word(&refs[24..], 8), bss.address + bss.size);
    assert_eq!(word(&refs[32..], 8), bss.address);
    assert_eq!(word(&refs[40..], 8), data.address + data.size);
}
