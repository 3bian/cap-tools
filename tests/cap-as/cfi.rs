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
(.cfi_personality #x1b __cap_eh_personality)
(.cfi_lsda #x1b .Llsda0)
(addi a0 zero 0)
(jalr zero ra 0)
(.cfi_endproc)
(.section \".gcc_except_table\" {:flags \"a\"})
(label .Llsda0)
(.byte #xff #xff #x01 #x00)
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
