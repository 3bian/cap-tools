// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::*;

const TEXT: u64 = 0x10000;

fn word32(b: &[u8]) -> u32 {
    word(b, 4) as u32
}

fn call_object(relax: bool) -> Obj {
    let mut o = Obj::new(64);
    let mut text = vec![0x97, 0x00, 0x00, 0x00, 0xe7, 0x80, 0x00, 0x00];
    text.extend(nops(1));
    o.text(".text", &text)
        .global("_start", ".text", 0)
        .local("after", ".text", 8)
        .rel(0, 19, "f", 0);
    if relax {
        o.rel(0, 51, "", 0);
    }
    o.text(".text.f", &nops(1)).global("f", ".text.f", 0);
    o.section(".data", ALLOC | WRITE, 8, &[0; 8])
        .rel(0, 2, "section .text", 8);
    o
}

fn link_object(o: &Obj, label: &str, extra: &[&str]) -> Elf {
    let dir = scratch(label);
    o.save(&dir, "a.o");
    let mut args = vec!["a.o", "-o", "prog", "--text-start", "0x10000"];
    args.extend_from_slice(extra);
    link_ok(&dir, &args);
    Elf::read(&dir.join("prog"))
}

#[test]
fn a_near_call_becomes_jal() {
    let elf = link_object(&call_object(true), "relax-call", &[]);
    let text = elf.contents(".text");
    assert_eq!(text.len(), 12);
    let jal = word32(&text[0..4]);
    assert_eq!(jal & 0xfff, 0x0ef, "jal ra: {jal:#x}");
    let f = elf.symbol("f");
    assert_eq!(f, TEXT + 8);
    let imm =
        (((jal >> 21) & 0x3ff) << 1) | (((jal >> 20) & 1) << 11) | (((jal >> 12) & 0xff) << 12);
    assert_eq!(TEXT + imm as u64, f);
    assert_eq!(elf.symbol("after"), TEXT + 4);
    assert_eq!(word(elf.contents(".data"), 8), TEXT + 4);
}

#[test]
fn no_relax_keeps_the_assembled_code() {
    let relaxed_off = link_object(&call_object(true), "relax-off", &["--no-relax"]);
    let unmarked = link_object(&call_object(false), "relax-unmarked", &[]);
    assert_eq!(relaxed_off.bytes, unmarked.bytes);
    assert_eq!(relaxed_off.contents(".text").len(), 16);
}

#[test]
fn a_near_tail_in_rvc_becomes_c_j() {
    let mut o = Obj::new(64);
    o.text(".text", &[0x17, 0x03, 0, 0, 0x67, 0x00, 0x03, 0x00])
        .global("_start", ".text", 0)
        .rel(0, 19, "f", 0)
        .rel(0, 51, "", 0)
        .text(".text.f", &nops(1))
        .global("f", ".text.f", 0);
    let elf = link_object(&o, "relax-tail", &[]);
    let text = elf.contents(".text");
    let cj = word(&text[0..2], 2);
    assert_eq!(cj & 0xe003, 0xa001, "c.j: {cj:#x}");
    assert_eq!(elf.symbol("f"), TEXT + 2);
}

#[test]
fn align_padding_is_trimmed() {
    let mut o = Obj::new(64);
    o.text(".text", &[0x01, 0x00, 0x01, 0x00, 0x13, 0, 0, 0])
        .global("_start", ".text", 0)
        .rel(0, 43, "", 2);
    o.sections[0].align = 4;
    let elf = link_object(&o, "relax-align", &[]);
    assert_eq!(elf.contents(".text"), &[0x01, 0x00, 0x13, 0, 0, 0]);
}

#[test]
fn a_small_absolute_address_drops_its_lui() {
    let mut o = Obj::new(64);
    o.text(".text", &[0x37, 0x05, 0, 0, 0x13, 0x05, 0x05, 0])
        .global("_start", ".text", 0)
        .rel(0, 26, "t", 0)
        .rel(0, 51, "", 0)
        .rel(4, 27, "t", 0)
        .rel(4, 51, "", 0)
        .undefined("t");
    let elf = link_object(&o, "relax-lui", &["--define", "t=0x100"]);
    assert_eq!(elf.contents(".text"), &0x1000_0513u32.to_le_bytes());
}

fn tls_object(o: &mut Obj) {
    o.nobits(".tbss", ALLOC | WRITE | TLS, 8, 0x40)
        .tls("x", ".tbss", 0x30);
}

#[test]
fn static_general_dynamic_needs_no_tls_get_addr() {
    let mut o = Obj::new(64);
    let mut text = Vec::new();
    for w in [0x0000_0517u32, 0x0005_0513, 0x0000_0097, 0x0000_80e7] {
        text.extend(w.to_le_bytes());
    }
    o.text(".text", &text)
        .global("_start", ".text", 0)
        .local(".L0", ".text", 0)
        .rel(0, 22, "x", 0)
        .rel(0, 51, "", 0)
        .rel(4, 24, ".L0", 0)
        .rel(4, 51, "", 0)
        .rel(8, 19, "__tls_get_addr", 0)
        .rel(8, 51, "", 0)
        .undefined("__tls_get_addr");
    tls_object(&mut o);
    let elf = link_object(&o, "relax-gd", &[]);
    let text = elf.contents(".text");
    assert_eq!(text.len(), 12);
    assert_eq!(word32(&text[0..4]), 0x0000_0537);
    assert_eq!(word32(&text[4..8]), 0x0305_0513);
    assert_eq!(word32(&text[8..12]), 0x0045_0533);
    assert!(!elf.has(".got"));
}

#[test]
fn static_tlsdesc_becomes_local_exec() {
    let mut o = Obj::new(64);
    let mut text = Vec::new();
    for w in [0x0000_0517u32, 0x0005_3283, 0x0005_0513, 0x0002_82e7] {
        text.extend(w.to_le_bytes());
    }
    o.text(".text", &text)
        .global("_start", ".text", 0)
        .local(".L0", ".text", 0)
        .rel(0, 62, "x", 0)
        .rel(0, 51, "", 0)
        .rel(4, 63, ".L0", 0)
        .rel(4, 51, "", 0)
        .rel(8, 64, ".L0", 0)
        .rel(8, 51, "", 0)
        .rel(12, 65, ".L0", 0)
        .rel(12, 51, "", 0);
    tls_object(&mut o);
    let elf = link_object(&o, "relax-tlsdesc", &[]);
    let text = elf.contents(".text");
    assert_eq!(text.len(), 8);
    assert_eq!(word32(&text[0..4]), 0x0000_0537);
    assert_eq!(word32(&text[4..8]), 0x0305_0513);
    assert!(!elf.has(".got"));
}

#[test]
fn pcrel_hi20_relaxes_to_gp_and_no_relax_gp_keeps_auipc() {
    let mut o = Obj::new(64);
    o.text(".text", &[0x17, 0x05, 0x00, 0x00, 0x13, 0x05, 0x05, 0x00])
        .global("_start", ".text", 0)
        .local(".L0", ".text", 0)
        .rel(0, 23, "g", 0)
        .rel(0, 51, "", 0)
        .rel(4, 24, ".L0", 0)
        .rel(4, 51, "", 0)
        .undefined("__global_pointer$")
        .section(".sdata", ALLOC | WRITE, 8, &[0; 128])
        .object_symbol("g", ".sdata", 64, 8);

    let relaxed = link_object(&o, "relax-gp-on", &[]);
    let text = relaxed.contents(".text");
    assert_eq!(text.len(), 4, "auipc should be deleted by gp relaxation");
    let insn = word32(&text[0..4]);
    assert_eq!(
        insn & 0x000f_ffff,
        0x0001_8513,
        "expected addi a0, gp, imm: {insn:#x}"
    );
    let imm = ((insn as i32) >> 20) as i64;
    let gp = relaxed.symbol("__global_pointer$");
    let g = relaxed.symbol("g");
    assert_eq!(gp.wrapping_add(imm as u64), g);

    let no_gp = link_object(&o, "relax-gp-off", &["--no-relax-gp"]);
    assert_eq!(no_gp.contents(".text").len(), 8);
    assert_eq!(word32(&no_gp.contents(".text")[0..4]) & 0x7f, 0x17);
}

#[test]
fn capability_relocations_stay_unrelaxed_when_text_shrinks() {
    let mut o = Obj::new(64);
    o.cheri = Some("y");
    let mut text = vec![0x97, 0x00, 0x00, 0x00, 0xe7, 0x80, 0x00, 0x00];
    text.extend(nops(1));
    o.text(".text", &text)
        .global("_start", ".text", 0)
        .rel(0, 19, "target", 0)
        .rel(0, 51, "", 0)
        .text(".text.target", &nops(2))
        .global("target", ".text.target", 0)
        .section(".data", ALLOC | WRITE, 16, &[0; 16])
        .object_symbol("cap_ptr", ".data", 0, 16)
        .rel(0, 193, "target", 0);

    let relaxed = link_object(&o, "relax-cap", &[]);
    assert_eq!(relaxed.contents(".text").len(), 16);
    let target_addr = relaxed.symbol("target");
    assert_eq!(target_addr, TEXT + 8);
    assert_eq!(word(relaxed.contents(".data"), 8), target_addr);
    let cap_relocs = relaxed.contents("__cap_relocs");
    assert_eq!(cap_relocs.len(), 40);
    assert_eq!(word(&cap_relocs[0..8], 8), relaxed.symbol("cap_ptr"));
    assert_eq!(word(&cap_relocs[8..16], 8), target_addr);
}
