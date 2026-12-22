// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::*;

use cap_ld::table::Row;

const VENDOR: u32 = 191;
const CODE_HI: u32 = 220;
const LO_I: u32 = 221;
const LO_S: u32 = 222;
const SIZE: u32 = 223;
const DATA_HI: u32 = 225;

fn le(w: u32) -> [u8; 4] {
    w.to_le_bytes()
}

const AUICGP_A0: u32 = 0x0000_057b;
const NOP: u32 = 0x0000_0013;
const CINC_A0: u32 = 0x0005_155b;
const CINC_A1: u32 = 0x0005_95db;
const AUICGP_A1: u32 = 0x0000_05fb;
const SETBOUNDS_A0: u32 = 0x0005_255b;
const SW_A0: u32 = 0x00a5_2023;

fn pcc(d: i64) -> (u32, i64) {
    let r = if d < 0 { (d + 0x7ff) & !0x7ff } else { d };
    let lo = if d >= 0 || d & 0x7ff == 0 {
        d & 0x7ff
    } else {
        !0x7ff | (d & 0x7ff)
    };
    (((r >> 11) as u32) & 0xfffff, lo)
}

fn cgp(d: i64) -> (u32, i64) {
    pcc(d)
}

fn scenario(o: &mut Obj) {
    let mut text = Vec::new();
    for w in [
        AUICGP_A0,
        NOP,
        CINC_A0,
        AUICGP_A1,
        NOP,
        CINC_A1,
        SETBOUNDS_A0,
        AUICGP_A0,
        NOP,
        SW_A0,
    ] {
        text.extend_from_slice(&le(w));
    }
    o.cheri = Some("cheriot");
    o.text(".text", &text)
        .global("_start", ".text", 0)
        .local(".L0", ".text", 0)
        .local(".L1", ".text", 12)
        .local(".L2", ".text", 28)
        .vendor("CHERIOT1")
        .rel(0, VENDOR, "CHERIOT1", 0)
        .rel(0, DATA_HI, "x", 0)
        .rel(8, VENDOR, "CHERIOT1", 0)
        .rel(8, LO_I, ".L0", 0)
        .rel(12, VENDOR, "CHERIOT1", 0)
        .rel(12, DATA_HI, "msg", 0)
        .rel(20, VENDOR, "CHERIOT1", 0)
        .rel(20, LO_I, ".L1", 0)
        .rel(24, VENDOR, "CHERIOT1", 0)
        .rel(24, SIZE, "x", 0)
        .rel(28, VENDOR, "CHERIOT1", 0)
        .rel(28, DATA_HI, "x", 0)
        .rel(36, VENDOR, "CHERIOT1", 0)
        .rel(36, LO_S, ".L2", 0)
        .section(".rodata", ALLOC, 4, b"hi\0\0")
        .object_symbol("msg", ".rodata", 0, 3)
        .section(".data", ALLOC | WRITE, 8, &[0; 16])
        .object_symbol("x", ".data", 8, 4)
        .rel(0, 1, "__global_pointer$", 0)
        .undefined("__global_pointer$");
}

fn insn(text: &[u8], at: usize) -> u32 {
    word(&text[at..], 4) as u32
}

pub fn in_range(_row: &Row) {
    let dir = scratch("cheriot-compartment");
    let mut o = Obj::new(32);
    scenario(&mut o);
    o.save(&dir, "a.o");
    link_ok(&dir, &["a.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    let t = elf.contents(".text");
    let text = elf.section(".text").address as i64;
    let x = elf.symbol("x") as i64;
    let msg = elf.symbol("msg") as i64;
    let gp = elf.symbol("__global_pointer$") as i64;
    let (hi, lo) = cgp(x - gp);
    assert_eq!(insn(t, 0), (hi << 12) | 0x500 | 0x7b, "auicgp to x");
    assert_eq!(insn(t, 4), NOP, "the nop stays");
    assert_eq!(insn(t, 8), CINC_A0 | (((lo as u32) & 0xfff) << 20));
    let (hi, lo) = pcc(msg - (text + 12));
    assert_eq!(
        insn(t, 12),
        (hi << 12) | 0x580 | 0x17,
        "made auipcc for .rodata"
    );
    assert_eq!(insn(t, 20), CINC_A1 | (((lo as u32) & 0xfff) << 20));
    assert_eq!(insn(t, 24), SETBOUNDS_A0 | (4 << 20), "SIZE is x's size");
    let (_, lo) = cgp(x - gp);
    let lo = lo as u32;
    assert_eq!(
        insn(t, 36),
        SW_A0 | (((lo >> 5) & 0x7f) << 25) | ((lo & 0x1f) << 7),
        "LO_S"
    );
}

pub fn out_of_range(row: &Row) {
    let dir = scratch(&format!("cheriot-out-{}", row.number));
    let mut o = Obj::new(32);
    o.cheri = Some("cheriot");
    let mut text = Vec::new();
    for w in [AUICGP_A0, NOP, CINC_A0] {
        text.extend_from_slice(&le(w));
    }
    o.text(".text", &text)
        .global("_start", ".text", 0)
        .local(".L0", ".text", 0)
        .vendor("CHERIOT1");
    match row.number {
        SIZE => {
            o.rel(8, VENDOR, "CHERIOT1", 0).rel(8, SIZE, "big", 0);
        }
        LO_S => {
            o.rel(0, VENDOR, "CHERIOT1", 0)
                .rel(0, DATA_HI, "msg", 0)
                .rel(8, VENDOR, "CHERIOT1", 0)
                .rel(8, LO_S, ".L0", 0);
        }
        LO_I => {
            o.rel(8, VENDOR, "CHERIOT1", 0).rel(8, LO_I, ".L0", 0);
        }
        _ => {
            o.rel(0, row.number, "msg", 0);
        }
    }
    o.section(".rodata", ALLOC, 4, b"hi\0\0")
        .object_symbol("msg", ".rodata", 0, 3)
        .section(".data", ALLOC | WRITE, 8, &[0; 8192])
        .object_symbol("big", ".data", 0, 4096);
    o.save(&dir, "a.o");
    let (status, err) = link(&dir, &["a.o", "-o", "prog"]);
    assert_eq!(status, 1, "row {}", row.number);
    let code = if row.number == CODE_HI || row.number == DATA_HI {
        "K007"
    } else {
        "K003"
    };
    assert!(err.contains(code), "row {}: {err}", row.number);
}

#[test]
fn the_compartment_split_counts_2_kib_units() {
    for d in [
        0i64, 1, 0x7ff, 0x800, 0x801, -1, -0x800, -0x801, 0x12345, -0x12345,
    ] {
        let (hi, lo) = cap_ld::cheriot::compartment_split(d).unwrap();
        assert!(
            (-2048..=2047).contains(&lo),
            "lo out of range for {d:#x}: {lo}"
        );
        let back = (((hi as i64) << 44) >> 33) + lo;
        assert_eq!(back, d, "round trip {d:#x}");
    }
    assert!(cap_ld::cheriot::compartment_split(1i64 << 31).is_none());
}

#[test]
fn compartment_groups_follow_the_script() {
    let mut out = [0u8; 64];
    for (input, output) in [
        (".compartment_exports", ".compartment_export_table"),
        (
            ".compartment_exports.__export_c_f",
            ".compartment_export_table",
        ),
        (".compartment_imports.uart", ".compartment_import_table"),
        (".text.f", ".text"),
        (".data.rel.ro.x", ".rodata"),
        (".sdata", ".data"),
        (".sbss.y", ".bss"),
        (".sealed_objects", ".sealed_objects"),
        (".comment", ".comment"),
    ] {
        let n = cap_ld::cheriot::compartment_group(input.as_bytes(), &mut out);
        assert_eq!(&out[..n], output.as_bytes(), "{input}");
    }
}

#[test]
fn cheriot_takes_67_and_68_but_not_193() {
    let dir = scratch("cheriot-67");
    let mut o = Obj::new(32);
    o.cheri = Some("cheriot");
    o.text(".text", &nops(2)).global("_start", ".text", 0);
    o.section(".data", ALLOC | WRITE, 8, &[0; 24])
        .rel(0, 67, "_start", 0)
        .rel(8, 68, "_start", 0)
        .rel(16, 1, "__start___cap_relocs", 0)
        .undefined("__start___cap_relocs");
    o.save(&dir, "a.o");
    link_ok(&dir, &["a.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    let t = elf.contents("__cap_relocs");
    assert_eq!(t.len(), 40);
    assert_eq!(word(&t[20 + 16..], 4), 0x8000_0000);
    let mut bad = Obj::new(32);
    bad.cheri = Some("cheriot");
    bad.text(".text", &nops(2)).global("_start", ".text", 0);
    bad.section(".data", ALLOC | WRITE, 8, &[0; 8])
        .rel(0, 193, "_start", 0);
    bad.save(&dir, "bad.o");
    let (status, err) = link(&dir, &["bad.o", "-o", "bad"]);
    assert_eq!(status, 1);
    assert!(err.contains("K005"), "{err}");
}

#[test]
fn compartment_output_is_laid_out_as_the_script() {
    let dir = scratch("cheriot-compartment-r");
    let mut o = Obj::new(32);
    scenario(&mut o);
    o.section(".compartment_exports", ALLOC, 4, &[0; 4]);
    o.save(&dir, "a.o");
    link_ok(&dir, &["--compartment", "a.o", "-o", "c.o"]);
    let elf = Elf::read(&dir.join("c.o"));
    let names: Vec<&str> = elf
        .sections
        .iter()
        .filter(|s| s.flags & ALLOC != 0)
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(
        &names[..5],
        &[
            ".compartment_export_table",
            ".compartment_import_table",
            ".text",
            ".rodata",
            ".data"
        ]
    );
    let e = elf.contents(".compartment_export_table");
    assert_eq!(e.len(), 24);
    assert_eq!(&e[16..20], &[0xff; 4]);
    assert_eq!(elf.contents(".compartment_import_table").len(), 8);
    let r = elf.relocations(".rela.text");
    assert_eq!(r.iter().filter(|x| x.kind.number() == VENDOR).count(), 7);
    assert!(elf.symbols(".symtab").iter().any(|s| s.name == "CHERIOT1"));
}

fn index_of(elf: &Elf, name: &str) -> u32 {
    elf.sections.iter().position(|s| s.name == name).unwrap() as u32
}

#[test]
fn compartment_start_symbols_are_local() {
    let dir = scratch("cheriot-compartment-local");
    let mut o = Obj::new(32);
    scenario(&mut o);
    o.section(".compartment_exports", ALLOC, 4, &[0; 4])
        .rel(0, 1, "__compartment_pcc_start", 0)
        .undefined("__compartment_pcc_start");
    o.save(&dir, "a.o");
    link_ok(&dir, &["--compartment", "a.o", "-o", "c.o"]);
    let elf = Elf::read(&dir.join("c.o"));
    let symbols = elf.symbols(".symtab");
    let first_global = elf.section(".symtab").info as usize;
    for (name, section) in [
        ("__compartment_pcc_start", ".compartment_import_table"),
        (".compartment_switcher", ".compartment_import_table"),
        ("__compartment_code_start", ".text"),
    ] {
        let at = symbols
            .iter()
            .position(|s| s.name == name)
            .unwrap_or_else(|| panic!("no {name}"));
        let s = &symbols[at];
        assert_eq!(s.binding, 0, "{name} is local");
        assert!(at < first_global, "{name} before sh_info");
        assert_eq!(s.section, index_of(&elf, section), "{name} in {section}");
        assert_eq!(s.value, 0, "{name} at its section's start");
    }
    let start = symbols.iter().position(|s| s.name == "_start").unwrap();
    assert!(start >= first_global && symbols[start].binding == 1);
    let r = elf.relocations(".rela.compartment_export_table");
    let k = r
        .iter()
        .find(|x| x.kind.number() == 1)
        .expect("the R_RISCV_32");
    assert_eq!(symbols[k.symbol as usize].name, "__compartment_pcc_start");
    assert_eq!(k.offset, 20, "after the 20-byte header");
}

#[test]
fn compartment_error_handlers_go_first_and_in_the_header() {
    let dir = scratch("cheriot-compartment-handler");
    let mut o = Obj::new(32);
    scenario(&mut o);
    o.section(".compartment_error_handler", ALLOC | EXEC, 4, &nops(3))
        .global("compartment_error_handler", ".compartment_error_handler", 4)
        .section(
            ".compartment_error_handler_stackless",
            ALLOC | EXEC,
            4,
            &nops(2),
        )
        .global(
            "compartment_error_handler_stackless",
            ".compartment_error_handler_stackless",
            0,
        );
    o.save(&dir, "a.o");
    link_ok(&dir, &["--compartment", "a.o", "-o", "c.o"]);
    let elf = Elf::read(&dir.join("c.o"));
    let symbols = elf.symbols(".symtab");
    let h = symbols
        .iter()
        .find(|s| s.name == "compartment_error_handler")
        .unwrap();
    let hs = symbols
        .iter()
        .find(|s| s.name == "compartment_error_handler_stackless")
        .unwrap();
    assert_eq!(h.binding, 0, "the handler is local");
    assert_eq!(hs.binding, 0, "the stackless handler is local");
    assert_eq!(h.section, index_of(&elf, ".text"));
    assert_eq!(hs.value, 0);
    assert_eq!(h.value, 12);
    assert_eq!(elf.symbol("_start"), 20, "_start after the handlers");
    let e = elf.contents(".compartment_export_table");
    assert_eq!(u16::from_le_bytes([e[16], e[17]]), 12, "errorHandler");
    assert_eq!(
        u16::from_le_bytes([e[18], e[19]]),
        0,
        "errorHandlerStackless"
    );
}

#[test]
fn compartment_without_handlers_keeps_none() {
    let dir = scratch("cheriot-compartment-no-handler");
    let mut o = Obj::new(32);
    scenario(&mut o);
    o.undefined("compartment_error_handler");
    o.save(&dir, "a.o");
    link_ok(&dir, &["--compartment", "a.o", "-o", "c.o"]);
    let elf = Elf::read(&dir.join("c.o"));
    assert_eq!(
        &elf.contents(".compartment_export_table")[16..20],
        &[0xff; 4]
    );
}

#[test]
fn compartment_error_handler_must_be_code() {
    let dir = scratch("cheriot-compartment-handler-data");
    let mut o = Obj::new(32);
    scenario(&mut o);
    o.object_symbol("compartment_error_handler_stackless", ".data", 0, 4);
    o.save(&dir, "a.o");
    let (status, err) = link(&dir, &["--compartment", "a.o", "-o", "c.o"]);
    assert_eq!(status, 1);
    assert!(err.contains("K003"), "{err}");
}

#[test]
fn cheriot_compartment_size_resolves_end_to_end_from_cap_as_to_cap_ld() {
    use std::path::Path;
    use std::process::Command;

    let bin = Path::new(env!("CARGO_BIN_EXE_cap-ld")).parent().unwrap();
    let cap_as = bin.join("cap-as");
    assert!(
        cap_as.is_file(),
        "no cap-as beside {}: build it first (cargo build -p cap-as)",
        bin.display()
    );

    let dir = scratch("cheriot-size-e2e");
    let user_src = "\
(.text)\n\
(.globl _start)\n\
(.type _start function)\n\
(label _start)\n\
(label .Lpcrel.1)\n\
(auicgp a0 (%cheriot_compartment_hi ext_buf))\n\
(addi zero zero 0)\n\
(cincaddrimm a0 a0 (%cheriot_compartment_lo_i .Lpcrel.1))\n\
(csetboundsimm a0 a0 (%cheriot_compartment_size ext_buf))\n\
(label .Lpcrel.2)\n\
(auicgp a1 (%cheriot_compartment_hi max_buf))\n\
(addi zero zero 0)\n\
(cincaddrimm a1 a1 (%cheriot_compartment_lo_i .Lpcrel.2))\n\
(csetboundsimm a1 a1 (%cheriot_compartment_size max_buf))\n\
(cjalr zero ra 0)\n\
(.size _start (- (here) _start))\n";
    let user_lisp = dir.join("user.lisp");
    let user_obj = dir.join("user.o");
    std::fs::write(&user_lisp, user_src).unwrap();
    let as_out = Command::new(&cap_as)
        .args([
            "--target",
            "rv32emc_xcheriot",
            "-o",
            user_obj.to_str().unwrap(),
            user_lisp.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        as_out.status.success(),
        "cap-as failed:\n{}",
        String::from_utf8_lossy(&as_out.stderr)
    );

    let assembled = Elf::read(&user_obj);
    let rels = assembled.relocations(".rela.text");
    assert_eq!(
        rels.iter().filter(|r| r.kind.number() == SIZE).count(),
        2,
        "expected 2 CHERIOT_COMPARTMENT_SIZE relocations in user.o"
    );

    link_ok(&dir, &["--compartment", "user.o", "-o", "comp.o"]);
    let comp = Elf::read(&dir.join("comp.o"));
    assert_eq!(
        comp.relocations(".rela.text")
            .iter()
            .filter(|r| r.kind.number() == SIZE)
            .count(),
        2,
        "expected --compartment to preserve both CHERIOT_COMPARTMENT_SIZE relocations"
    );

    let def_src = "\
(.data)\n\
(.align 4)\n\
(.globl __global_pointer$)\n\
(label __global_pointer$)\n\
(.globl ext_buf)\n\
(.type ext_buf object)\n\
(label ext_buf)\n\
(.zero 64)\n\
(.size ext_buf 64)\n\
(.globl max_buf)\n\
(.type max_buf object)\n\
(label max_buf)\n\
(.zero 4095)\n\
(.size max_buf 4095)\n";
    let def_lisp = dir.join("def.lisp");
    let def_obj = dir.join("def.o");
    std::fs::write(&def_lisp, def_src).unwrap();
    let as_def = Command::new(&cap_as)
        .args([
            "--target",
            "rv32emc_xcheriot",
            "-o",
            def_obj.to_str().unwrap(),
            def_lisp.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        as_def.status.success(),
        "cap-as def.lisp failed:\n{}",
        String::from_utf8_lossy(&as_def.stderr)
    );

    link_ok(&dir, &["user.o", "def.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    let text = elf.contents(".text");
    let setbounds_a1: u32 = 0x0005_a5db;
    assert_eq!(
        insn(text, 12),
        SETBOUNDS_A0 | (64 << 20),
        "ext_buf size (64) patched into csetboundsimm"
    );
    assert_eq!(
        insn(text, 28),
        setbounds_a1 | (4095 << 20),
        "max_buf size (4095) patched into csetboundsimm"
    );
}

#[test]
fn cheriot_compartment_size_rejects_zero_size_linker_boundary_symbol() {
    let dir = scratch("cheriot-size-zero");
    let mut o = Obj::new(32);
    o.cheri = Some("cheriot");
    let mut text = Vec::new();
    for w in [AUICGP_A0, NOP, CINC_A0, SETBOUNDS_A0] {
        text.extend_from_slice(&le(w));
    }
    o.text(".text", &text)
        .global("_start", ".text", 0)
        .local(".L0", ".text", 0)
        .vendor("CHERIOT1")
        .rel(0, VENDOR, "CHERIOT1", 0)
        .rel(0, DATA_HI, "__bss_start", 0)
        .rel(8, VENDOR, "CHERIOT1", 0)
        .rel(8, LO_I, ".L0", 0)
        .rel(12, VENDOR, "CHERIOT1", 0)
        .rel(12, SIZE, "__bss_start", 0)
        .section(".data", ALLOC | WRITE, 8, &[0; 16])
        .global("__global_pointer$", ".data", 0)
        .global("__bss_start", ".data", 16);
    o.save(&dir, "a.o");
    let (status, err) = link(&dir, &["a.o", "-o", "prog"]);
    assert_eq!(status, 1, "zero-size target must be rejected");
    assert!(
        err.contains("K003") && err.contains("no size"),
        "expected K003 naming zero size, got:\n{err}"
    );
}
