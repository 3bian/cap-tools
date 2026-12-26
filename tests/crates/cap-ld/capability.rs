// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::*;

fn pointers(cheri: Option<&'static str>) -> Obj {
    let mut o = Obj::new(32);
    o.cheri = cheri;
    o.text(".text", &[0x17, 0x05, 0, 0, 0x03, 0x25, 0x05, 0])
        .global("_start", ".text", 0)
        .local(".L0", ".text", 0)
        .rel(0, 20, "x", 0)
        .rel(4, 24, ".L0", 0)
        .text(".text.f", &nops(2))
        .global("f", ".text.f", 0)
        .section(".rodata", ALLOC, 4, b"hi\0\0")
        .object_symbol("msg", ".rodata", 0, 3)
        .section(".data", ALLOC | WRITE, 8, &[0; 40])
        .object_symbol("x", ".data", 32, 4)
        .rel(0, 67, "x", 0)
        .rel(8, 67, "f", 0)
        .rel(16, 67, "msg", 1)
        .rel(24, 1, "__start___cap_relocs", 0)
        .rel(28, 1, "__stop___cap_relocs", 0)
        .undefined("__start___cap_relocs")
        .undefined("__stop___cap_relocs");
    o
}

fn entries(elf: &Elf) -> String {
    let t = elf.contents("__cap_relocs");
    let mut out = String::new();
    for e in t.chunks(20) {
        let w: Vec<u64> = (0..5).map(|k| word(&e[4 * k..], 4)).collect();
        out.push_str(&format!(
            "location={:#x} object={:#x} offset={} length={} flags={:#x}\n",
            w[0], w[1], w[2], w[3], w[4]
        ));
    }
    out
}

#[test]
fn cheriot_global_pointers_get_table_entries() {
    cheriot_table();
}

pub fn cheriot_table() {
    let dir = scratch("cheriot-table");
    pointers(Some("cheriot")).save(&dir, "a.o");
    link_ok(&dir, &["a.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    let table = elf.section("__cap_relocs");
    assert_eq!(table.size, 4 * 20);
    assert_eq!(table.flags & WRITE, 0);
    let x = elf.symbol("x");
    let data = elf.section(".data").address;
    let got = elf.section(".got");
    assert_eq!(got.align, 8);
    let text = entries(&elf);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        format!(
            "location={:#x} object={x:#x} offset=0 length=4 flags=0x0",
            got.address + 8
        )
    );
    assert_eq!(
        lines[1],
        format!("location={data:#x} object={x:#x} offset=0 length=4 flags=0x0")
    );
    let f = elf.symbol("f");
    assert_eq!(
        lines[2],
        format!(
            "location={:#x} object={f:#x} offset=0 length=8 flags=0x80000000",
            data + 8
        )
    );
    let msg = elf.symbol("msg");
    assert_eq!(
        lines[3],
        format!(
            "location={:#x} object={msg:#x} offset=1 length=3 flags=0x40000000",
            data + 16
        )
    );
    golden("cheriot-cap-relocs.table", &text);
    let d = elf.contents(".data");
    assert_eq!(word(d, 4), x);
    assert_eq!(word(&d[4..], 4), 0);
    assert_eq!(word(&d[8..], 4), f);
    assert_eq!(word(&d[16..], 4), msg + 1);
    assert_eq!(word(&d[24..], 4), table.address);
    assert_eq!(word(&d[28..], 4), table.address + table.size);
    assert_eq!(word(&elf.contents(".got")[8..], 4), x);
}

#[test]
fn capability_relocations_need_hardware_capabilities() {
    let dir = scratch("cap-k005");
    for cheri in [None, Some("soft-cheriot")] {
        pointers(cheri).save(&dir, "a.o");
        let (status, err) = link(&dir, &["a.o", "-o", "prog"]);
        assert_eq!(status, 1, "{cheri:?}");
        assert!(
            err.contains("K005") && err.contains("without capabilities"),
            "{err}"
        );
    }
    pointers(Some("cheriot")).save(&dir, "a.o");
    let (status, err) = link(&dir, &["a.o", "-o", "prog", "--pie"]);
    assert_eq!(status, 1);
    assert!(
        err.contains("K005") && err.contains("start-up code"),
        "{err}"
    );
    link_ok(&dir, &["-r", "a.o", "-o", "r.o"]);
    let r = Elf::read(&dir.join("r.o"));
    assert_eq!(
        r.relocations(".rela.data")
            .iter()
            .filter(|x| x.kind.number() == 67)
            .count(),
        3
    );
    assert!(!r.has("__cap_relocs"));
}

#[test]
fn misaligned_capability_is_k003() {
    misaligned();
}

pub fn misaligned() {
    let dir = scratch("cap-k003");
    let mut o = Obj::new(64);
    o.cheri = Some("y");
    o.text(".text", &nops(1)).global("_start", ".text", 0);
    o.section(".data", ALLOC | WRITE, 16, &[0; 32])
        .rel(8, 193, "_start", 0);
    o.save(&dir, "a.o");
    let (status, err) = link(&dir, &["a.o", "-o", "prog"]);
    assert_eq!(status, 1);
    assert!(
        err.contains("K003") && err.contains("capability-aligned"),
        "{err}"
    );
}

#[test]
fn rvy_table_has_64_bit_entries() {
    let dir = scratch("rvy-table");
    let mut o = Obj::new(64);
    o.cheri = Some("y");
    o.text(".text", &nops(1)).global("_start", ".text", 0);
    o.section(".data", ALLOC | WRITE, 16, &[0; 32])
        .object_symbol("v", ".data", 16, 16)
        .rel(0, 193, "v", 0);
    o.save(&dir, "a.o");
    link_ok(&dir, &["a.o", "-o", "prog"]);
    let elf = Elf::read(&dir.join("prog"));
    let t = elf.contents("__cap_relocs");
    assert_eq!(t.len(), 40);
    let v = elf.symbol("v");
    assert_eq!(word(t, 8), elf.section(".data").address);
    assert_eq!(word(&t[8..], 8), v);
    assert_eq!(word(&t[24..], 8), 16);
    assert_eq!(word(&elf.contents(".data")[8..], 8), 0);
}

#[test]
fn a_read_only_capability_relocation_flags_its_entry() {
    for (cheri, bits, cap) in [("y", 64u32, 16u64), ("cheriot", 32, 8)] {
        let dir = scratch(&format!("read-only-{cheri}"));
        let mut o = Obj::new(bits);
        o.cheri = Some(cheri);
        o.text(".text", &nops(1))
            .global("_start", ".text", 0)
            .vendor("CAP");
        let plain = if cheri == "cheriot" { 67 } else { 193 };
        o.section(".data", ALLOC | WRITE, cap, &vec![0; 4 * cap as usize])
            .object_symbol("v", ".data", 3 * cap, cap)
            .rel(0, plain, "v", 0)
            .rel(cap, 191, "CAP", 0)
            .rel(cap, 250, "v", 0)
            .rel(2 * cap, 191, "CAP", 0)
            .rel(2 * cap, 250, "_start", 0);
        o.save(&dir, "a.o");
        link_ok(&dir, &["a.o", "-o", "prog"]);
        let mut bad = Obj::new(bits);
        bad.cheri = Some(cheri);
        bad.text(".text", &nops(1)).global("_start", ".text", 0);
        bad.section(".data", ALLOC | WRITE, cap, &vec![0; 2 * cap as usize])
            .object_symbol("v", ".data", cap, cap)
            .rel(0, 250, "v", 0);
        bad.save(&dir, "bad.o");
        let (status, err) = link(&dir, &["bad.o", "-o", "bad"]);
        assert_ne!(status, 0, "{cheri}");
        assert!(
            err.contains("K007") && err.contains("R_RISCV_VENDOR"),
            "{cheri}: {err}"
        );
        let elf = Elf::read(&dir.join("prog"));
        let t = elf.contents("__cap_relocs");
        let w = (bits / 8) as usize;
        let entry = ENTRY_WORDS * w;
        assert_eq!(t.len(), 3 * entry, "{cheri}");
        let flags: Vec<u64> = (0..3).map(|i| word(&t[i * entry + 4 * w..], w)).collect();
        assert_eq!(
            flags,
            vec![0, 1 << (bits - 2), 1 << (bits - 1)],
            "{cheri}: plain, read-only, function"
        );
        assert_eq!(word(&t[entry + w..], w), elf.symbol("v"), "{cheri}");
    }
}

const ENTRY_WORDS: usize = 5;
