// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::assemble::{
    Elf, R_RISCV_ADD32, R_RISCV_PCREL_HI20, R_RISCV_PCREL_LO12_I, R_RISCV_SUB32, assemble, folder,
    run,
};

const RV64: [&str; 2] = ["--target", "rv64imac"];

fn gnu(dir: &std::path::Path, text: &str) -> Vec<u8> {
    gnu_with(dir, text, &[])
}

fn gnu_with(dir: &std::path::Path, text: &str, more: &[&str]) -> Vec<u8> {
    let path = dir.join("input.s");
    std::fs::write(&path, text).unwrap();
    let mut args = vec!["--gnu", path.to_str().unwrap(), "--target", "rv64imac"];
    args.extend_from_slice(more);
    let r = run(dir, &args, b"");
    assert_eq!(r.status, 0, "assembly failed:\n{text}\n{}", r.stderr);
    r.stdout
}

#[test]
fn numeric_local_labels() {
    let dir = folder("gnu-numeric");
    let o = Elf::read(gnu(
        &dir,
        "1: addi a0,a0,-1; bnez a0,1b\nj 1f\nnop\n1: nop\n",
    ));
    assert_eq!(
        o.section(".text"),
        &[0x7d, 0x15, 0x7d, 0xfd, 0x11, 0xa0, 0x01, 0x00, 0x01, 0x00]
    );
}

#[test]
fn macros_conditions_sections_and_insn() {
    let dir = folder("gnu-features");
    let o = Elf::read(gnu(
        &dir,
        "\t.macro twice op, r\n\t\\op \\r, \\r, 1\n\t\\op \\r, \\r, 1\n\t.endm\n\
         \t.text\n1:\taddi a0, a0, -1\n\tbnez a0, 1b\n\tj 1f\n\tnop\n\
         1:\ttwice addi, a1\n\t.if 0\n\tadd a0, a0, a0\n\t.else\n\
         \t.rept 2\n\tnop\n\t.endr\n\t.endif\n\
         \t.pushsection .data\n\t.word 7\n\t.popsection\n\
         \t.option push\n\t.option norvc\n\tnop\n\t.option pop\n\
         \t.insn r 0x33, 0, 0, a0, a1, a2\n",
    ));
    assert_eq!(
        o.section(".text"),
        &[
            0x7d, 0x15, 0x7d, 0xfd, 0x11, 0xa0, 0x01, 0x00, 0x85, 0x05, 0x85, 0x05, 0x01, 0x00,
            0x01, 0x00, 0x13, 0x00, 0x00, 0x00, 0x33, 0x85, 0xc5, 0x00
        ]
    );
    assert_eq!(o.section(".data"), &[7, 0, 0, 0]);
}

#[test]
fn same_object_as_the_equivalent_lisp() {
    let dir = folder("gnu-equivalent");
    let g = gnu(
        &dir,
        "\t.data\n\t.p2align 3\ntable:\n\t.dword\t1, count\n\t.asciz\t\"hi\"\n\
         \t.text\n\t.globl\tcount\n\t.type\tcount, @function\ncount:\n\
         \tli\ta1, 0\n.Lloop:\n\taddi\ta1, a1, 1\n\tbne\ta1, a0, .Lloop\n\
         \tlla\ta2, table\n\tld\ta3, 8(a2)\n\tcall\thelper\n\tret\n\
         \t.size\tcount, .-count\n",
    );
    let l = assemble(
        &dir,
        "(.data)\n(.p2align 3)\n(label table)\n(.dword 1 count)\n(.asciz \"hi\")\n\
         (.text)\n(.globl count)\n(.type count function)\n(label count)\n\
         (addi a1 zero 0)\n(label .Lloop)\n(addi a1 a1 1)\n(bne a1 a0 .Lloop)\n\
         (label .Lpcrel_hi0)\n(auipc a2 (%pcrel_hi table))\n\
         (addi a2 a2 (%pcrel_lo .Lpcrel_hi0))\n(ld a3 (mem a2 8))\n\
         (auipc ra (%call_plt helper))\n(jalr ra ra 0)\n(jalr zero ra 0)\n\
         (.size count (- (here) count))\n",
        &RV64,
    );
    assert!(g == l, "the GNU and LISP objects differ");
}

#[test]
fn asm_text_inside_lisp() {
    let dir = folder("gnu-asm-text");
    let o = Elf::read(assemble(
        &dir,
        "(.text)\n(addi a0 a0 1)\n(asm-text \"1: addi a0, a0, -1\\n bnez a0, 1b\")\n(addi a0 a0 1)\n",
        &RV64,
    ));
    assert_eq!(
        o.section(".text"),
        &[0x05, 0x05, 0x7d, 0x15, 0x7d, 0xfd, 0x05, 0x05]
    );
}

#[test]
fn errors_point_into_the_gnu_file() {
    let dir = folder("gnu-error");
    let path = dir.join("bad.s");
    std::fs::write(&path, ".text\nnop\nfrobnicate a0\n").unwrap();
    let r = run(
        &dir,
        &["--gnu", path.to_str().unwrap(), "--target", "rv64imac"],
        b"",
    );
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("[A004]"), "{}", r.stderr);
    assert!(r.stderr.contains("bad.s:3:1"), "{}", r.stderr);
}

#[test]
fn commutative_forms_compress() {
    let dir = folder("gnu-commutative");
    let o = Elf::read(gnu(&dir, ".text\nor a1, a3, a1\n"));
    assert_eq!(o.section(".text"), &[0xd5, 0x8d]);
}

#[test]
fn code_section_end_is_padded() {
    let dir = folder("gnu-padding");
    let o = Elf::read(gnu(&dir, ".text\naddi a0,a0,1\n.p2align 3\naddi a0,a0,1\n"));
    assert_eq!(
        o.section(".text"),
        &[5, 5, 1, 0, 0x13, 0, 0, 0, 5, 5, 1, 0, 0x13, 0, 0, 0]
    );
}

#[test]
fn local_pcrel_pairs() {
    let dir = folder("gnu-pcrel");
    let o = Elf::read(gnu(&dir, ".text\nlla a0, .Lt\nnop\n.Lt: nop\n"));
    assert_eq!(
        o.section(".text"),
        &[0x17, 5, 0, 0, 0x13, 5, 0xa5, 0, 1, 0, 1, 0]
    );
    assert!(o.relocations(".text").is_empty());
    let o = Elf::read(gnu(&dir, ".text\nt: nop\nlla a0, t\nnop\n"));
    let r = o.relocations(".text");
    assert_eq!(r.len(), 2);
    assert_eq!(
        (r[0].kind, r[1].kind),
        (R_RISCV_PCREL_HI20, R_RISCV_PCREL_LO12_I)
    );
    let o = Elf::read(gnu_with(
        &dir,
        ".text\nlla a0, .Lt\nnop\n.Lt: nop\n",
        &["--relax"],
    ));
    assert!(o.relocations(".text").len() >= 2);
}

#[test]
fn difference_with_here() {
    let dir = folder("gnu-difference");
    let o = Elf::read(gnu(&dir, ".data\n.4byte 0\n.4byte f - .\n.text\nf: nop\n"));
    let r = o.relocations(".data");
    assert_eq!(r.len(), 2);
    assert_eq!(
        (r[0].offset, r[0].kind, r[0].symbol.as_str()),
        (4, R_RISCV_ADD32, "f")
    );
    assert_eq!((r[1].offset, r[1].kind), (4, R_RISCV_SUB32));
    assert_eq!(r[1].addend, 4);
    let o = Elf::read(gnu(&dir, ".data\nl: .4byte 1\n.4byte l - .\n"));
    assert_eq!(o.section(".data"), &[1, 0, 0, 0, 0xfc, 0xff, 0xff, 0xff]);
    assert!(o.relocations(".data").is_empty());
}

#[test]
fn subsections_follow_each_other() {
    let dir = folder("gnu-subsection");
    let o = Elf::read(gnu(
        &dir,
        ".text\nnop\n.subsection 1\naddi a0,a0,1\n.subsection 0\naddi a1,a1,1\n",
    ));
    assert_eq!(o.section(".text"), &[1, 0, 0x85, 5, 5, 5]);
}

#[test]
fn option_arch_in_push_and_pop() {
    let dir = folder("gnu-option-arch");
    let o = Elf::read(gnu(
        &dir,
        ".text\n.option push\n.option arch, +zbb\norc.b a0, a0\n.option pop\n",
    ));
    assert_eq!(o.section(".text"), &[0x13, 0x55, 0x75, 0x28]);
    let path = dir.join("after.s");
    std::fs::write(
        &path,
        ".text\n.option push\n.option arch, +zbb\n.option pop\norc.b a0, a0\n",
    )
    .unwrap();
    let r = run(
        &dir,
        &["--gnu", path.to_str().unwrap(), "--target", "rv64imac"],
        b"",
    );
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("[A001]"), "{}", r.stderr);
}

#[test]
fn alias_takes_type_and_size() {
    let dir = folder("gnu-alias");
    let o = Elf::read(gnu(
        &dir,
        ".text\n.type f, @function\nf: nop\nnop\n.size f, .-f\n.globl g\n.set g, f\n",
    ));
    let syms = o.symbols();
    let g = syms.iter().find(|s| s.name == "g").unwrap();
    assert_eq!((g.size, g.info & 15, g.info >> 4), (4, 2, 1));
}

#[test]
fn sfence_vma_operands_default_to_zero() {
    let dir = folder("gnu-sfence");
    let words = [0x12000073u32, 0x12050073, 0x12b50073];
    let want: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let o = Elf::read(gnu(
        &dir,
        ".text\nsfence.vma\nsfence.vma a0\nsfence.vma a0, a1\n",
    ));
    assert_eq!(o.section(".text"), &want[..]);
    let o = Elf::read(assemble(
        &dir,
        "(.section \".text\" {:flags \"ax\"})\n(sfence.vma)\n(sfence.vma a0)\n(sfence.vma a0 a1)\n",
        &RV64,
    ));
    assert_eq!(o.section(".text"), &want[..]);
}

#[test]
fn include_reads_beside_the_input_then_each_i_folder() {
    let dir = folder("gnu-include");
    let more = dir.join("more");
    std::fs::create_dir_all(&more).unwrap();
    std::fs::write(dir.join("here.s"), "\t.macro two\n\tnop\n\tnop\n\t.endm\n").unwrap();
    std::fs::write(more.join("there.s"), "\t.word 7").unwrap();
    let with = Elf::read(gnu_with(
        &dir,
        "\t.include \"here.s\"\n\t.text\n\ttwo\n\t.data\n\t.include \"there.s\"\n",
        &["-I", more.to_str().unwrap()],
    ));
    let plain = Elf::read(gnu(&dir, "\t.text\n\tnop\n\tnop\n\t.data\n\t.word 7\n"));
    assert_eq!(with.section(".text"), plain.section(".text"));
    assert_eq!(with.section(".data"), plain.section(".data"));
}

#[test]
fn include_of_a_missing_file_is_c006() {
    let dir = folder("gnu-include-missing");
    let path = dir.join("input.s");
    std::fs::write(&path, "\t.include \"nowhere.s\"\n").unwrap();
    let r = run(
        &dir,
        &["--gnu", path.to_str().unwrap(), "--target", "rv64imac"],
        b"",
    );
    assert_ne!(r.status, 0);
    assert!(
        r.stderr.contains("C006") && r.stderr.contains("nowhere.s"),
        "{}",
        r.stderr
    );
}

#[test]
fn comdat_groups_are_kept() {
    let dir = folder("gnu-comdat");
    let object = gnu(
        &dir,
        ".section .compartment_exports.sealing_type.c.k,\"awG\",@progbits,sealing_type.c.k,comdat\n.globl __export.sealing_type.c.k\n__export.sealing_type.c.k:\n.half 0\n.previous\n",
    );
    let names = String::from_utf8_lossy(&object);
    assert!(names.contains(".group"), "no .group section name");
    let shoff = u64::from_le_bytes(object[0x28..0x30].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes(object[0x3c..0x3e].try_into().unwrap()) as usize;
    let mut found = false;
    for i in 0..count {
        let h = shoff + i * 64;
        let kind = u32::from_le_bytes(object[h + 4..h + 8].try_into().unwrap());
        if kind == 17 {
            let at = u64::from_le_bytes(object[h + 0x18..h + 0x20].try_into().unwrap()) as usize;
            assert_eq!(
                u32::from_le_bytes(object[at..at + 4].try_into().unwrap()),
                1,
                "GRP_COMDAT"
            );
            found = true;
        }
    }
    assert!(found, "no SHT_GROUP section");
}

#[test]
fn semicolon_separated_macro_invocations_are_all_expanded() {
    let dir = folder("gnu-semi-macro");
    let with_macros = Elf::read(gnu(
        &dir,
        ".macro sr, rs, mem\nsd \\rs, \\mem\n.endm\n.text\nsr t0, 8(sp); sr t1, 16(sp); sr a0, 64(sp); sr ra, 0(sp)\n",
    ));
    let plain = Elf::read(gnu(
        &dir,
        ".text\nsd t0, 8(sp)\nsd t1, 16(sp)\nsd a0, 64(sp)\nsd ra, 0(sp)\n",
    ));
    assert_eq!(with_macros.section(".text"), plain.section(".text"));
}

#[test]
fn set_alias_to_undefined_external_symbol_redirects_relocation() {
    let dir = folder("gnu-set-undef-alias");
    let object = gnu(
        &dir,
        ".set memmove, __GI_memmove\n.text\n.globl f\nf:\ncall memmove\nret\n",
    );
    let elf = Elf::read(object);
    let syms = String::from_utf8_lossy(elf.section(".strtab"));
    assert!(
        syms.contains("__GI_memmove"),
        "expected call memmove to redirect to __GI_memmove: {syms}"
    );
}

#[test]
fn yadd_tprel_add_is_accepted_on_rv64y() {
    let dir = folder("gnu-yadd-tprel");
    let path = dir.join("tprel.s");
    std::fs::write(
        &path,
        ".text\n.globl f\nf:\n.option push\n.option norelax\nlui t1, %tprel_hi(errno)\nyadd t1, tp, t1, %tprel_add(errno)\n.option pop\nret\n",
    )
    .unwrap();
    let r = run(
        &dir,
        &[
            "--gnu",
            path.to_str().unwrap(),
            "--target",
            "rv64imafdcy_zicsr_zifencei",
            "--allow-draft",
            "y=0.9.10",
            "--abi",
            "lp64d",
        ],
        b"",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn legacy_frsr_and_fssr_pseudos_assemble_to_frcsr_and_fscsr() {
    let dir = folder("gnu-frsr-fssr");
    let p_leg = dir.join("leg.s");
    let p_mod = dir.join("mod.s");
    std::fs::write(&p_leg, ".text\nfrsr a0\nfssr a1\nfssr a2, a1\n").unwrap();
    std::fs::write(&p_mod, ".text\nfrcsr a0\nfscsr a1\nfscsr a2, a1\n").unwrap();
    let r1 = run(
        &dir,
        &["--gnu", p_leg.to_str().unwrap(), "--target", "rv64imafdc"],
        b"",
    );
    let r2 = run(
        &dir,
        &["--gnu", p_mod.to_str().unwrap(), "--target", "rv64imafdc"],
        b"",
    );
    assert_eq!(r1.status, 0, "{}", r1.stderr);
    assert_eq!(r2.status, 0, "{}", r2.stderr);
    let legacy = Elf::read(r1.stdout);
    let modern = Elf::read(r2.stdout);
    assert_eq!(legacy.section(".text"), modern.section(".text"));
}

#[test]
fn chained_weak_set_aliases_resolve_in_either_order() {
    let dir = folder("gnu-chained-weak-set");
    let fwd = Elf::read(gnu(
        &dir,
        ".text\n.globl __foo\n__foo:\nret\n.weak foo\n.set foo, __foo\n.weak __GI_foo\n.set __GI_foo, foo\n",
    ));
    let rev = Elf::read(gnu(
        &dir,
        ".text\n.globl __foo\n__foo:\nret\n.weak __GI_foo\n.set __GI_foo, foo\n.weak foo\n.set foo, __foo\n",
    ));
    assert_eq!(fwd.section(".text"), rev.section(".text"));
}
