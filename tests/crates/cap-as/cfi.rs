// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::assemble::{Elf, assemble, folder};

#[test]
fn cfi_directives_emit_eh_frame() {
    let dir = folder("cfi-eh-frame");
    let src = "\
(.section \".text\" {:flags \"ax\"})
(.globl f)
(.type f function)
(label f)
(.cfi_startproc)
(addi sp sp -16)
(.cfi_def_cfa_offset 16)
(sd ra (mem sp 8))
(.cfi_offset 1 -8)
(ld ra (mem sp 8))
(addi sp sp 16)
(jalr zero ra 0)
(.cfi_endproc)
";
    let obj = assemble(&dir, src, &["--target", "rv64imac"]);
    let elf = Elf::read(obj);
    assert!(elf.index(".eh_frame").is_some(), "missing .eh_frame");
    assert!(
        elf.index(".rela.eh_frame").is_some(),
        "missing .rela.eh_frame"
    );
    let eh = elf.section(".eh_frame");
    assert!(eh.len() >= 32, ".eh_frame too short: {} bytes", eh.len());
    let cie_len = u32::from_le_bytes([eh[0], eh[1], eh[2], eh[3]]) as usize;
    let cie_id = u32::from_le_bytes([eh[4], eh[5], eh[6], eh[7]]);
    assert_eq!(cie_id, 0);
    let fde_at = 4 + cie_len;
    assert!(fde_at + 12 <= eh.len());
    let fde_cie_ptr = u32::from_le_bytes([
        eh[fde_at + 4],
        eh[fde_at + 5],
        eh[fde_at + 6],
        eh[fde_at + 7],
    ]);
    assert_ne!(fde_cie_ptr, 0, "FDE must point back to CIE");
}

#[test]
fn cfi_personality_and_lsda_emit_zplr_cie_and_except_table() {
    let dir = folder("cfi-lsda");
    let src = "\
(.section \".text\" {:flags \"ax\"})
(.globl throwing)
(label throwing)
(.cfi_startproc)
(.cfi_personality 0x1b __cap_eh_personality)
(.cfi_lsda 0x1b .Llsda0)
(addi a0 zero 0)
(jalr zero ra 0)
(.cfi_endproc)
(.section \".gcc_except_table\" {:flags \"a\"})
(label .Llsda0)
(.byte 0xff 0xff 0x01 0x00)
";
    let obj = assemble(&dir, src, &["--target", "rv64imac"]);
    let elf = Elf::read(obj);
    assert!(elf.index(".eh_frame").is_some());
    assert!(elf.index(".gcc_except_table").is_some());
    let eh = elf.section(".eh_frame");
    assert!(
        eh.windows(5).any(|w| w == b"zPLR\0"),
        "expected zPLR augmentation in .eh_frame"
    );
}

#[test]
fn asm_section_form_assembles_directly() {
    let dir = folder("asm-section");
    let src = "\
(asm-section \".text\" {:flags \"ax\"}
  (.globl entry)
  (label entry)
  (addi a0 zero 42)
  (jalr zero ra 0))
";
    let obj = assemble(&dir, src, &["--target", "rv64imac"]);
    let elf = Elf::read(obj);
    assert!(elf.index(".text").is_some());
    let syms = elf.symbols();
    assert!(
        syms.iter().any(|s| s.name == "entry"),
        "missing entry symbol"
    );
}

#[test]
fn symver_emits_versioned_aliases_and_renames_undefined_refs() {
    let dir = folder("symver-gnu");
    let gnu = "\
.text
.globl foo_v1
.type foo_v1, @function
.symver foo_v1, foo@GLIBC_2.27
foo_v1:
  addi a0, zero, 1
  ret
.size foo_v1, .-foo_v1

.globl foo_v2
.type foo_v2, @function
.symver foo_v2, foo@@GLIBC_2.34, remove
foo_v2:
  addi a0, zero, 2
  ret
.size foo_v2, .-foo_v2

.globl caller
.type caller, @function
.symver ext_fn, ext_fn@GLIBC_2.27
caller:
  call ext_fn
  ret
.size caller, .-caller
";
    let obj = assemble(&dir, gnu, &["--gnu", "--target", "rv64imac"]);
    let elf = Elf::read(obj);
    let syms = elf.symbols();
    let v1 = syms
        .iter()
        .find(|s| s.name == "foo@GLIBC_2.27")
        .expect("missing foo@GLIBC_2.27");
    let raw_v1 = syms
        .iter()
        .find(|s| s.name == "foo_v1")
        .expect("foo_v1 should remain");
    assert_eq!(v1.value, raw_v1.value);
    assert_eq!(v1.size, raw_v1.size);
    assert_eq!(v1.info & 0xf, raw_v1.info & 0xf);

    let v2 = syms
        .iter()
        .find(|s| s.name == "foo@@GLIBC_2.34")
        .expect("missing foo@@GLIBC_2.34");
    assert_eq!(v2.info >> 4, 1);
    // foo_v2 was marked remove, so it must no longer be global
    if let Some(raw_v2) = syms.iter().find(|s| s.name == "foo_v2") {
        assert_eq!(raw_v2.info >> 4, 0);
    }
    assert!(
        syms.iter().any(|s| s.name == "ext_fn@GLIBC_2.27"),
        "undefined .symver symbol should be renamed to ext_fn@GLIBC_2.27"
    );
}

#[test]
fn purecap_rvy_cfi_16byte_cap_registers_and_operands_assemble() {
    let dir = folder("rvy-cfi-cap");
    let gnu = "\
.text
.globl cap_frame
.type cap_frame, @function
cap_frame:
  .cfi_startproc
  .cfi_personality 0x1b, __gxx_personality_v0
  .cfi_lsda 0x1b, .Llsda_cap
  yaddi csp, csp, -32
  .cfi_def_cfa_offset 32
  sy cra, 16(csp)
  .cfi_offset cra, -16
  sy cs0, 0(csp)
  .cfi_offset cs0, -32
  mv ca0, ca1
  addi ca0, ca0, 16
  lr.y.aqrl ct0, (ca0)
  sc.y.rl t1, ct0, (ca0)
  .cfi_remember_state
  ly cs0, 0(csp)
  .cfi_restore cs0
  ly cra, 16(csp)
  .cfi_restore cra
  yaddi csp, csp, 32
  .cfi_def_cfa_offset 0
  ret
  .cfi_restore_state
  .cfi_endproc
.section .gcc_except_table, \"a\"
.Llsda_cap:
  .byte 0xff, 0xff, 0x01, 0x00
";
    let obj = assemble(
        &dir,
        gnu,
        &["--gnu", "--target", "rv64imafdcy", "--allow-draft", "y=0.9.10"],
    );
    let elf = Elf::read(obj);
    assert!(elf.index(".eh_frame").is_some(), "missing .eh_frame");
    let eh = elf.section(".eh_frame");
    assert!(
        eh.windows(5).any(|w| w == b"zPLR\0"),
        "expected zPLR augmentation"
    );
    // Verify 16-byte capability save encodings:
    // DW_CFA_offset(ra=1, factored=16/8=2) => [0x81, 0x02]
    // DW_CFA_offset(s0=8, factored=32/8=4) => [0x88, 0x04]
    assert!(
        eh.windows(2).any(|w| w == [0x81, 0x02]),
        "missing DW_CFA_offset cra (-16 => factored 2)"
    );
    assert!(
        eh.windows(2).any(|w| w == [0x88, 0x04]),
        "missing DW_CFA_offset cs0 (-32 => factored 4)"
    );
    // Verify DW_CFA_restore(ra=1) => 0xc1 and DW_CFA_restore(s0=8) => 0xc8
    assert!(eh.contains(&0xc1), "missing DW_CFA_restore cra");
    assert!(eh.contains(&0xc8), "missing DW_CFA_restore cs0");
}
