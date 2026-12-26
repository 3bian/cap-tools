// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;

use cap_common_elf::flags::Flags;
use cap_common_elf::header::Header;
use cap_common_elf::relocation_type::Number;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::segment::Segment;
use cap_common_riscv::flavour::EF_RISCV_RVY_V1_0;

use crate::*;

static TOOLS: Once = Once::new();

fn build_tools() {
    TOOLS.call_once(|| {
        let status = Command::new(env!("CARGO"))
            .args([
                "build",
                "-q",
                "-p",
                "cap-as",
                "-p",
                "cap-opt",
                "-p",
                "cap-lisp",
                "-p",
                "cap-prove",
                "-p",
                "cap-kernel",
                "-p",
                "cap-riscv",
            ])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(status.success(), "building sibling CAP tools failed");
    });
}

fn bin_dir() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_cap-ld"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn run_tool(dir: &Path, tool: &str, args: &[&str]) -> (i32, String, String) {
    build_tools();
    let out = Command::new(bin_dir().join(tool))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn assemble_file(dir: &Path, src_name: &str, text: &str, out_name: &str, extra: &[&str]) {
    std::fs::write(dir.join(src_name), text).unwrap();
    let mut args = vec!["-o", out_name];
    args.extend_from_slice(extra);
    args.push(src_name);
    let (status, _, err) = run_tool(dir, "cap-as", &args);
    assert_eq!(status, 0, "cap-as {args:?} failed:\n{err}");
}

fn ar_header(name: &str, size: usize) -> [u8; 60] {
    let mut h = [b' '; 60];
    let nb = name.as_bytes();
    h[..nb.len().min(16)].copy_from_slice(&nb[..nb.len().min(16)]);
    h[16] = b'0';
    h[28] = b'0';
    h[34] = b'0';
    h[40..46].copy_from_slice(b"100644");
    let sz = size.to_string();
    h[48..48 + sz.len()].copy_from_slice(sz.as_bytes());
    h[58] = b'`';
    h[59] = b'\n';
    h
}

fn write_ar(dir: &Path, name: &str, thin: bool, members: &[(&str, &[u8], &[&str])]) {
    let mut out = Vec::new();
    out.extend_from_slice(if thin { b"!<thin>\n" } else { b"!<arch>\n" });
    let mut sym_count = 0usize;
    let mut str_bytes = Vec::new();
    for (_, _, syms) in members {
        for s in *syms {
            sym_count += 1;
            str_bytes.extend_from_slice(s.as_bytes());
            str_bytes.push(0);
        }
    }
    let symtab_size = 4 + 4 * sym_count + str_bytes.len();
    let symtab_padded = symtab_size + (symtab_size & 1);
    let mut member_offsets = Vec::new();
    let mut cur = 8 + 60 + symtab_padded;
    for (_, data, _) in members {
        member_offsets.push(cur as u32);
        cur += 60;
        if !thin {
            cur += data.len() + (data.len() & 1);
        }
    }
    let mut symtab = Vec::with_capacity(symtab_size);
    symtab.extend_from_slice(&(sym_count as u32).to_be_bytes());
    for (idx, (_, _, syms)) in members.iter().enumerate() {
        for _ in *syms {
            symtab.extend_from_slice(&member_offsets[idx].to_be_bytes());
        }
    }
    symtab.extend_from_slice(&str_bytes);
    out.extend_from_slice(&ar_header("/", symtab.len()));
    out.extend_from_slice(&symtab);
    if symtab.len() & 1 != 0 {
        out.push(b'\n');
    }
    for (mname, data, _) in members {
        let mut hname = String::from(*mname);
        hname.push('/');
        out.extend_from_slice(&ar_header(&hname, data.len()));
        if !thin {
            out.extend_from_slice(data);
            if data.len() & 1 != 0 {
                out.push(b'\n');
            }
        }
    }
    std::fs::write(dir.join(name), out).unwrap();
}

#[test]
fn rvy_profile_matching_and_mismatch_rejected() {
    let dir = scratch("rvy-profile-mismatch");
    let a_src = "(.text)\n(.global _start)\n(label _start)\n(jal ra helper)\n(ret)\n";
    let b_src = "(.text)\n(.global helper)\n(label helper)\n(ret)\n";

    assemble_file(
        &dir,
        "a_09.s.lisp",
        a_src,
        "a_09.o",
        &["--target", "rv64imacy", "--allow-draft", "y=0.9.10"],
    );
    assemble_file(
        &dir,
        "b_09.s.lisp",
        b_src,
        "b_09.o",
        &["--target", "rv64imacy", "--allow-draft", "y=0.9.10"],
    );
    assemble_file(
        &dir,
        "a_10.s.lisp",
        a_src,
        "a_10.o",
        &[
            "--target",
            "rv64imacy",
            "--allow-draft",
            "y=0.9.10",
            "--rvy-profile",
            "rvy-1.0",
        ],
    );
    assemble_file(
        &dir,
        "b_10.s.lisp",
        b_src,
        "b_10.o",
        &[
            "--target",
            "rv64imacy",
            "--allow-draft",
            "y=0.9.10",
            "--rvy-profile",
            "rvy-1.0",
        ],
    );

    // Positive: rvy-0.9.10 + rvy-0.9.10
    link_ok(&dir, &["a_09.o", "b_09.o", "-o", "ok_09"]);
    let e09 = Elf::read(&dir.join("ok_09"));
    assert_eq!(e09.flags & EF_RISCV_RVY_V1_0, 0);

    // Positive: rvy-1.0 + rvy-1.0
    link_ok(&dir, &["a_10.o", "b_10.o", "-o", "ok_10"]);
    let e10 = Elf::read(&dir.join("ok_10"));
    assert_eq!(e10.flags & EF_RISCV_RVY_V1_0, EF_RISCV_RVY_V1_0);

    // Negative: rvy-0.9.10 + rvy-1.0 rejected with K004 naming both profiles
    let (status, err) = link(&dir, &["a_09.o", "b_10.o", "-o", "bad_mix"]);
    assert_ne!(status, 0, "mismatched RVY profiles must fail");
    assert!(err.contains("[K004]"), "expected K004: {err}");
    assert!(err.contains("rvy-0.9.10"), "expected rvy-0.9.10: {err}");
    assert!(err.contains("rvy-1.0"), "expected rvy-1.0: {err}");
}

#[test]
fn purecap_rvy_dynamic_shared_pie_tls_init_array_eh_frame() {
    let dir = scratch("purecap-rvy-dyn");

    // Object with RV64Y capability relocation, TLS, priority-ordered .init_array, and .eh_frame
    let mut a = Obj::new(64);
    a.flags = Header::RVC | Header::CHERIABI | Header::CAP_MODE;
    a.cheri = Some("y");
    a.text(".text", &nops(4))
        .global("_start", ".text", 0)
        .global("ctor_early", ".text", 4)
        .global("ctor_late", ".text", 8)
        .section(".rodata", ALLOC, 16, &[0x42u8; 16])
        .object_symbol("ro_val", ".rodata", 0, 16)
        .section(".data", ALLOC | WRITE, 16, &[0u8; 16])
        .rel(0, Number::CHERI_CAPABILITY_Y, "ro_val", 0)
        .section(".tdata", ALLOC | WRITE | TLS, 8, &[1, 2, 3, 4, 5, 6, 7, 8])
        .tls("tls_var", ".tdata", 0)
        .section(".init_array.00200", ALLOC | WRITE, 8, &[0u8; 8])
        .rel(0, Number::WORD64, "ctor_late", 0)
        .section(".init_array.00101", ALLOC | WRITE, 8, &[0u8; 8])
        .rel(0, Number::WORD64, "ctor_early", 0);
    // Minimal valid CIE + FDE in .eh_frame so .eh_frame_hdr and PT_GNU_EH_FRAME are emitted
    let mut eh = Vec::new();
    // CIE: length=16, id=0, version=1, aug="\0", code_align=1, data_align=1, ra=1, pad
    eh.extend_from_slice(&16u32.to_le_bytes());
    eh.extend_from_slice(&0u32.to_le_bytes());
    eh.extend_from_slice(&[1, 0, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0]);
    // FDE: length=16, cie_ptr=24, pc_begin=0, pc_range=16, pad
    eh.extend_from_slice(&16u32.to_le_bytes());
    eh.extend_from_slice(&24u32.to_le_bytes());
    eh.extend_from_slice(&0u32.to_le_bytes());
    eh.extend_from_slice(&16u32.to_le_bytes());
    eh.extend_from_slice(&0u32.to_le_bytes());
    a.section(".eh_frame", ALLOC, 8, &eh);
    a.sections.last_mut().unwrap().kind = SectionType::Progbits;
    a.save(&dir, "unit.o");

    // 1. Shared object (-shared)
    link_ok(&dir, &["-shared", "unit.o", "-o", "libunit.so"]);
    let so = Elf::read(&dir.join("libunit.so"));
    assert_eq!(so.kind, Header::SHARED);
    assert!(so.has("__cap_relocs"), "shared purecap RV64Y must have __cap_relocs");
    assert!(so.has(".dynamic"));
    assert!(so.has(".eh_frame"));
    assert!(so.has(".eh_frame_hdr"));
    assert!(so.segments.iter().any(|s| s.kind == Segment::GNU_EH_FRAME));
    let tls_seg = so
        .segments
        .iter()
        .find(|s| s.kind == Segment::TLS)
        .expect("PT_TLS segment");
    assert!(
        tls_seg.align >= 16,
        "purecap PT_TLS alignment must be >= 16 bytes for ctp bounds, got {}",
        tls_seg.align
    );
    // Verify __cap_relocs preserves exact bounds (base=ro_val, length=16)
    let cr = so.contents("__cap_relocs");
    assert!(cr.len() >= 40, "expected at least 1 40-byte cap reloc entry");
    let cap_base = word(&cr[8..16], 8);
    let cap_len = word(&cr[24..32], 8);
    assert_eq!(cap_base, so.symbol("ro_val"));
    assert_eq!(cap_len, 16);
    // Verify DT_INIT_ARRAY (25) and DT_INIT_ARRAYSZ (27) in .dynamic
    let dyn_bytes = so.contents(".dynamic");
    let mut has_init_arr = false;
    let mut has_init_arr_sz = false;
    let mut pos = 0;
    while pos + 16 <= dyn_bytes.len() {
        let tag = word(&dyn_bytes[pos..pos + 8], 8);
        let val = word(&dyn_bytes[pos + 8..pos + 16], 8);
        if tag == 25 {
            has_init_arr = val == so.section(".init_array").address;
        }
        if tag == 27 {
            has_init_arr_sz = val == 16;
        }
        pos += 16;
    }
    assert!(has_init_arr && has_init_arr_sz, "missing DT_INIT_ARRAY/SZ");
    // Verify priority ordering: .init_array.00101 (ctor_early) precedes .init_array.00200 (ctor_late)
    let ia = so.contents(".init_array");
    assert_eq!(ia.len(), 16);
    assert_eq!(word(&ia[0..8], 8), so.symbol("ctor_early"));
    assert_eq!(word(&ia[8..16], 8), so.symbol("ctor_late"));

    // 2. Purecap PIE executable (--pie)
    link_ok(&dir, &["--pie", "unit.o", "-o", "prog.pie"]);
    let pie = Elf::read(&dir.join("prog.pie"));
    assert_eq!(pie.kind, Header::SHARED);
    assert!(pie.has("__cap_relocs"));
    assert!(pie.has(".eh_frame_hdr"));
    assert!(pie.segments.iter().any(|s| s.kind == Segment::TLS && s.align >= 16));
}

#[test]
fn intra_compartment_lto_verified_and_cross_compartment_refused() {
    let dir = scratch("lto-compartment");
    build_tools();

    // Two TUs inside the same compartment compiled to LISP -> .s.lisp -> .o
    let tu1_lisp =
        "(ns helper_mod {:compartment :math})\n(defn add_one [x i64] i64 (add.wrap x 1))\n";
    let tu2_lisp =
        "(ns main_mod {:compartment :math})\n(declare add_one [x i64] i64)\n(defn _start [x i64] i64 (add_one x))\n";
    std::fs::write(dir.join("tu1.lisp"), tu1_lisp).unwrap();
    std::fs::write(dir.join("tu2.lisp"), tu2_lisp).unwrap();

    for name in ["tu1", "tu2"] {
        let (st, _, err) = run_tool(
            &dir,
            "cap-lisp",
            &[
                "--target",
                "rv64imac",
                "-o",
                &format!("{name}.s.lisp"),
                &format!("{name}.lisp"),
            ],
        );
        assert_eq!(st, 0, "cap-lisp {name}: {err}");
        let (st, _, err) = run_tool(
            &dir,
            "cap-as",
            &[
                "--target",
                "rv64imac",
                "--embed-lisp",
                &format!("{name}.lisp"),
                "-o",
                &format!("{name}.o"),
                &format!("{name}.s.lisp"),
            ],
        );
        assert_eq!(st, 0, "cap-as {name}: {err}");
    }

    // Intra-compartment LTO succeeds and links cleanly
    link_ok(&dir, &["--lto", "tu1.o", "tu2.o", "-o", "math_prog"]);
    let elf = Elf::read(&dir.join("math_prog"));
    assert!(elf.symbol("_start") > 0);
    // Validate the LTO optimization artifact with cap-prove validate-opt + standalone cap-kernel (:axioms 0)
    let lto_in = dir.join("math_prog.lto.lisp");
    let lto_opt = dir.join("math_prog.lto.opt.lisp");
    assert!(lto_in.is_file() && lto_opt.is_file());
    let cert = dir.join("math_prog.lto.proof.lisp");
    let (st, _, err) = run_tool(
        &dir,
        "cap-prove",
        &[
            "validate-opt",
            lto_in.to_str().unwrap(),
            lto_opt.to_str().unwrap(),
            "--emit-proofs",
            cert.to_str().unwrap(),
        ],
    );
    assert_eq!(st, 0, "cap-prove validate-opt failed:\n{err}");
    let (kst, kout, kerr) = run_tool(&dir, "cap-kernel", &[cert.to_str().unwrap()]);
    assert_eq!(kst, 0, "cap-kernel failed:\n{kerr}");
    assert!(
        kout.contains(":axioms 0") || kerr.contains(":axioms 0") || !std::fs::read_to_string(&cert).unwrap().contains("(axiom "),
        "expected zero axioms in LTO proof certificate"
    );

    // Negative: LTO refuses merging two distinct sealed compartments (`K004`)
    let other_lisp =
        "(ns vault_mod {:compartment :vault})\n(defn secret [x i64] i64 (add.wrap x 2))\n";
    std::fs::write(dir.join("vault.lisp"), other_lisp).unwrap();
    let (st, _, err) = run_tool(
        &dir,
        "cap-lisp",
        &["--target", "rv64imac", "-o", "vault.s.lisp", "vault.lisp"],
    );
    assert_eq!(st, 0, "{err}");
    let (st, _, err) = run_tool(
        &dir,
        "cap-as",
        &[
            "--target",
            "rv64imac",
            "--embed-lisp",
            "vault.lisp",
            "-o",
            "vault.o",
            "vault.s.lisp",
        ],
    );
    assert_eq!(st, 0, "{err}");
    let (st, err) = link(&dir, &["--lto", "tu2.o", "vault.o", "-o", "bad_cross"]);
    assert_ne!(st, 0, "cross-compartment LTO must be refused");
    assert!(err.contains("[K004]"), "expected K004:\n{err}");
}

#[test]
fn archive_thin_and_regular_manifest_and_dual_source_lto() {
    let dir = scratch("archive-manifest-lto");
    build_tools();

    // Create 3 units: main (direct), used_thin (in thin .a with sibling .lisp),
    // unused_thin (in thin .a, unpulled), used_reg (in regular .a with .cap.lisp),
    // unused_reg (in regular .a, unpulled).
    std::fs::write(
        dir.join("main.lisp"),
        "(ns main_m {})\n(declare thin_fn [x i64] i64)\n(declare reg_fn [x i64] i64)\n(defn _start [x i64] i64 (add.wrap (thin_fn x) (reg_fn x)))\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("used_thin.lisp"),
        "(ns thin_m {})\n(defn thin_fn [x i64] i64 (add.wrap x 3))\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("unused_thin.lisp"),
        "(ns unused_t {})\n(defn dead_thin [x i64] i64 (add.wrap x 9))\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("used_reg.lisp"),
        "(ns reg_m {})\n(defn reg_fn [x i64] i64 (add.wrap x 5))\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("unused_reg.lisp"),
        "(ns unused_r {})\n(defn dead_reg [x i64] i64 (add.wrap x 11))\n",
    )
    .unwrap();

    for name in ["main", "used_thin", "unused_thin", "used_reg", "unused_reg"] {
        let (st, _, err) = run_tool(
            &dir,
            "cap-lisp",
            &[
                "--target",
                "rv64imac",
                "-o",
                &format!("{name}.s.lisp"),
                &format!("{name}.lisp"),
            ],
        );
        assert_eq!(st, 0, "cap-lisp {name}: {err}");
        let mut as_args = vec!["--target", "rv64imac"];
        if name.ends_with("reg") {
            as_args.push("--embed-lisp");
            as_args.push(if name == "used_reg" {
                "used_reg.lisp"
            } else {
                "unused_reg.lisp"
            });
        }
        as_args.push("-o");
        let o_name = format!("{name}.o");
        let s_name = format!("{name}.s.lisp");
        as_args.push(&o_name);
        as_args.push(&s_name);
        let (st, _, err) = run_tool(&dir, "cap-as", &as_args);
        assert_eq!(st, 0, "cap-as {name}: {err}");
    }

    // Build thin archive (`!<thin>\n`) and regular archive (`!<arch>\n`) from assembled .o files
    let used_thin_bytes = std::fs::read(dir.join("used_thin.o")).unwrap();
    let unused_thin_bytes = std::fs::read(dir.join("unused_thin.o")).unwrap();
    write_ar(
        &dir,
        "libthin.a",
        true,
        &[
            ("used_thin.o", &used_thin_bytes, &["thin_fn"]),
            ("unused_thin.o", &unused_thin_bytes, &["dead_thin"]),
        ],
    );
    let used_reg_bytes = std::fs::read(dir.join("used_reg.o")).unwrap();
    let unused_reg_bytes = std::fs::read(dir.join("unused_reg.o")).unwrap();
    write_ar(
        &dir,
        "libreg.a",
        false,
        &[
            ("used_reg.o", &used_reg_bytes, &["reg_fn"]),
            ("unused_reg.o", &unused_reg_bytes, &["dead_reg"]),
        ],
    );

    // Link without --lto first to check `<output>.build.lisp` manifest
    link_ok(
        &dir,
        &["main.o", "libthin.a", "libreg.a", "-o", "app"],
    );
    let man = std::fs::read_to_string(dir.join("app.build.lisp")).unwrap();
    assert!(man.contains(":archive-kind :thin"), "missing thin archive record:\n{man}");
    assert!(man.contains("used_thin.lisp"), "missing sibling .lisp for thin member:\n{man}");
    assert!(man.contains(":forms 2"), "missing FormIndex :forms summary:\n{man}");
    assert!(man.contains(":archive-kind :regular"), "missing regular archive record:\n{man}");
    assert!(man.contains(":member \"used_reg.o\""), "missing regular member name:\n{man}");
    assert!(man.contains(":has-cap-lisp true"), "missing .cap.lisp presence:\n{man}");
    assert!(!man.contains("unused_thin"), "unpulled thin member must be omitted:\n{man}");
    assert!(!man.contains("unused_reg"), "unpulled regular member must be omitted:\n{man}");

    // Now test dual-source LTO pulling sibling .lisp (thin) + .cap.lisp (regular)!
    // Remove used_reg.lisp from disk to prove regular archive falls back to .cap.lisp ELF section.
    std::fs::remove_file(dir.join("used_reg.lisp")).unwrap();
    link_ok(
        &dir,
        &["--lto", "main.o", "libthin.a", "libreg.a", "-o", "app_lto"],
    );
    let lto_elf = Elf::read(&dir.join("app_lto"));
    assert!(lto_elf.symbol("_start") > 0);
}

#[test]
fn millicode_save_restore_synthesis_and_validation() {
    let dir = scratch("millicode-save-restore");
    build_tools();

    // Unreferenced: zero millicode symbols or bytes synthesized
    assemble_file(
        &dir,
        "plain.s.lisp",
        "(.text)\n(.global _start)\n(label _start)\n(addi a0 zero 0)\n(ret)\n",
        "plain.o",
        &["--target", "rv64imac"],
    );
    link_ok(&dir, &["plain.o", "-o", "plain_prog"]);
    let plain_elf = Elf::read(&dir.join("plain_prog"));
    assert!(
        !plain_elf
            .symbols(".symtab")
            .iter()
            .any(|s| s.name.starts_with("__riscv_save_")),
        "millicode must emit 0 bytes when unreferenced"
    );

    // Multi-function LISP compiled with and without --save-restore on RV64
    let mut src = String::from("(ns mc {})\n");
    src.push_str("(declare ext_fn [x i64] i64)\n");
    for i in 0..6 {
        src.push_str(&format!(
            "(defn f{i} [a i64, b i64, c i64, d i64] i64\n\
               (let [x (ext_fn a)\n\
                     y (ext_fn b)\n\
                     z (ext_fn c)\n\
                     w (ext_fn d)]\n\
                 (add.wrap (add.wrap x y) (add.wrap z w))))\n"
        ));
    }
    src.push_str("(defn _start [x i64] i64 (f0 x x x x))\n");
    std::fs::write(dir.join("mc.lisp"), &src).unwrap();
    assemble_file(
        &dir,
        "ext.s.lisp",
        "(.text)\n(.global ext_fn)\n(label ext_fn)\n(ret)\n",
        "ext.o",
        &["--target", "rv64imac"],
    );

    // Without --save-restore
    let (st, _, err) = run_tool(
        &dir,
        "cap-lisp",
        &["--target", "rv64imac", "-o", "mc_norm.s.lisp", "mc.lisp"],
    );
    assert_eq!(st, 0, "{err}");
    let (st, _, err) = run_tool(
        &dir,
        "cap-as",
        &["--target", "rv64imac", "-o", "mc_norm.o", "mc_norm.s.lisp"],
    );
    assert_eq!(st, 0, "{err}");
    link_ok(&dir, &["mc_norm.o", "ext.o", "-o", "prog_norm"]);
    let norm_size = Elf::read(&dir.join("prog_norm")).section(".text").size;

    // With --save-restore
    let (st, _, err) = run_tool(
        &dir,
        "cap-lisp",
        &[
            "--target",
            "rv64imac",
            "--save-restore",
            "-o",
            "mc_sr.s.lisp",
            "mc.lisp",
        ],
    );
    assert_eq!(st, 0, "{err}");
    let (st, _, err) = run_tool(
        &dir,
        "cap-as",
        &["--target", "rv64imac", "-o", "mc_sr.o", "mc_sr.s.lisp"],
    );
    assert_eq!(st, 0, "{err}");
    link_ok(&dir, &["mc_sr.o", "ext.o", "-o", "prog_sr"]);
    let sr_elf = Elf::read(&dir.join("prog_sr"));
    let sr_size = sr_elf.section(".text").size;
    assert!(
        sr_elf
            .symbols(".symtab")
            .iter()
            .any(|s| s.name.starts_with("__riscv_save_")),
        "expected synthesized __riscv_save_* symbol"
    );
    assert!(
        sr_size < norm_size,
        "expected --save-restore .text ({sr_size}) < normal ({norm_size})"
    );

    // Also verify RV32 and CHERIoT millicode synthesis links cleanly
    for (label, target) in [("rv32", "rv32imac"), ("cheriot", "rv32ec_xcheriot")] {
        let s_name = format!("mc_{label}.s.lisp");
        let o_name = format!("mc_{label}.o");
        let stub = if label == "cheriot" {
            "(.text)\n(.global _start)\n(label _start)\n(cjal ct0 __riscv_save_1)\n(cjal cnull __riscv_restore_1)\n(cjalr cnull cra 0)\n"
        } else {
            "(.text)\n(.global _start)\n(label _start)\n(jal t0 __riscv_save_1)\n(jal zero __riscv_restore_1)\n(ret)\n"
        };
        if label == "cheriot" {
            assemble_file(
                &dir,
                &s_name,
                stub,
                &o_name,
                &["--target", target, "--allow-draft", "cheriot=1.0"],
            );
        } else {
            assemble_file(&dir, &s_name, stub, &o_name, &["--target", target]);
        }
        let out = format!("prog_{label}");
        link_ok(&dir, &[&o_name, "-o", &out]);
        let e = Elf::read(&dir.join(&out));
        assert!(e.symbol("__riscv_save_1") > 0);
        assert!(e.symbol("__riscv_restore_1") > 0);
    }

    // Validate lowered save-restore object with cap-prove validate + cap-kernel (:axioms 0)
    let pure_lisp = "(ns mc_pure {})\n(defn add4 [a i64, b i64, c i64, d i64] i64 (add.wrap (add.wrap a b) (add.wrap c d)))\n";
    std::fs::write(dir.join("mc_pure.lisp"), pure_lisp).unwrap();
    let (st, _, err) = run_tool(
        &dir,
        "cap-lisp",
        &[
            "--target",
            "rv64imac",
            "--save-restore",
            "-o",
            "mc_pure.s.lisp",
            "mc_pure.lisp",
        ],
    );
    assert_eq!(st, 0, "{err}");
    let (st, _, err) = run_tool(
        &dir,
        "cap-as",
        &["--target", "rv64imac", "-o", "mc_pure.o", "mc_pure.s.lisp"],
    );
    assert_eq!(st, 0, "{err}");
    let cert = dir.join("mc_sr.proof.lisp");
    let (st, _, err) = run_tool(
        &dir,
        "cap-prove",
        &[
            "validate",
            "--isa",
            "rv64imc",
            "mc_pure.lisp",
            "mc_pure.o",
            "--emit-proofs",
            cert.to_str().unwrap(),
        ],
    );
    assert_eq!(st, 0, "cap-prove validate failed:\n{err}");
    let (kst, _, kerr) = run_tool(&dir, "cap-kernel", &[cert.to_str().unwrap()]);
    assert_eq!(kst, 0, "cap-kernel failed:\n{kerr}");
    assert!(!std::fs::read_to_string(&cert).unwrap().contains("(axiom "));
}

#[test]
fn rodata_merge_dedup_alignment_locality_and_relax_convergence() {
    let dir = scratch("rodata-merge-locality");

    // Two objects with duplicate SHF_MERGE|SHF_STRINGS and duplicate 16-byte aligned constants
    let mut a = Obj::new(64);
    a.text(".text", &nops(2))
        .global("_start", ".text", 0)
        .rel(0, Number::CALL, "hot_callee", 0)
        .undefined("hot_callee")
        .section(
            ".rodata.str1.1",
            ALLOC | Flags::MERGE | Flags::STRINGS,
            1,
            b"shared-string-literal\0",
        )
        .object_symbol("str_a", ".rodata.str1.1", 0, 22)
        .section(
            ".rodata.cst16",
            ALLOC | Flags::MERGE,
            16,
            &[0xaa; 16],
        )
        .object_symbol("cst_a", ".rodata.cst16", 0, 16);
    a.save(&dir, "a.o");

    let mut cold = Obj::new(64);
    cold.text(".text", &nops(8))
        .global("cold_fn", ".text", 0);
    cold.save(&dir, "cold.o");

    let mut b = Obj::new(64);
    b.text(".text", &nops(2))
        .global("hot_callee", ".text", 0)
        .section(
            ".rodata.str1.1",
            ALLOC | Flags::MERGE | Flags::STRINGS,
            1,
            b"shared-string-literal\0",
        )
        .object_symbol("str_b", ".rodata.str1.1", 0, 22)
        .section(
            ".rodata.cst16",
            ALLOC | Flags::MERGE,
            16,
            &[0xaa; 16],
        )
        .object_symbol("cst_b", ".rodata.cst16", 0, 16);
    b.save(&dir, "b.o");

    // With relaxation/merge enabled
    link_ok(&dir, &["a.o", "cold.o", "b.o", "-o", "merged"]);
    let em = Elf::read(&dir.join("merged"));
    // Deduplication: str_a == str_b and cst_a == cst_b, and 16-byte capability alignment preserved!
    assert_eq!(em.symbol("str_a"), em.symbol("str_b"));
    assert_eq!(em.symbol("cst_a"), em.symbol("cst_b"));
    assert_eq!(em.symbol("cst_a") % 16, 0, "16-byte capability alignment must be preserved");
    // Locality ordering: hot_callee placed right after _start, ahead of cold_fn!
    assert!(
        em.symbol("hot_callee") < em.symbol("cold_fn"),
        "expected hot_callee ({:#x}) placed ahead of cold_fn ({:#x})",
        em.symbol("hot_callee"),
        em.symbol("cold_fn")
    );

    // Compare against --no-relax where dedup is off
    link_ok(&dir, &["--no-relax", "a.o", "cold.o", "b.o", "-o", "unmerged"]);
    let eu = Elf::read(&dir.join("unmerged"));
    assert!(
        em.section(".rodata").size < eu.section(".rodata").size,
        "merged .rodata ({}) should be smaller than unmerged ({})",
        em.section(".rodata").size,
        eu.section(".rodata").size
    );
}

#[test]
fn verdict_axioms_auto_explicit_missing_and_axiom_negative() {
    let dir = scratch("verdict-axioms");
    build_tools();

    // 1. Unproved C build: zero .verdict.axioms emitted by default
    let mut a = Obj::new(64);
    a.text(".text", &nops(2))
        .global("_start", ".text", 0)
        .global("helper", ".text", 4);
    a.save(&dir, "plain.o");
    link_ok(&dir, &["plain.o", "-o", "plain_out"]);
    assert!(
        !dir.join("plain_out.verdict.axioms").exists(),
        "unproved builds must NOT emit .verdict.axioms"
    );

    // 2. Explicit --emit-verdict-axioms on unproved object -> :incomplete with :missing-symbols
    link_ok(
        &dir,
        &[
            "plain.o",
            "--emit-verdict-axioms",
            "explicit.verdict.axioms",
            "-o",
            "explicit_out",
        ],
    );
    let exp = std::fs::read_to_string(dir.join("explicit.verdict.axioms")).unwrap();
    assert!(exp.contains("(verdict-axioms {:status :incomplete"), "{exp}");
    assert!(exp.contains("_start"), "{exp}");
    assert!(exp.contains(":axiom-count 0"), "{exp}");
    assert!(exp.contains(":sha256 \""), "{exp}");

    // 3. Companion valid .proof.lisp covering all functions -> auto-emitted :proved
    let good_cert = "\
(theorem _start :hyps [(>= x 0) (= result (+ x 1))] :goal (>= result x) :proof (farkas [(1 :ge 1)] 1))\n\
(theorem helper :hyps [(>= x 0) (= result (+ x 1))] :goal (>= result x) :proof (farkas [(1 :ge 1)] 1))\n";
    std::fs::write(dir.join("plain.proof.lisp"), good_cert).unwrap();
    link_ok(&dir, &["plain.o", "-o", "proved_out"]);
    let proved = std::fs::read_to_string(dir.join("proved_out.verdict.axioms")).unwrap();
    assert!(proved.contains(":status :proved"), "{proved}");
    assert!(proved.contains(":missing-symbols []"), "{proved}");
    assert!(proved.contains(":axiom-count 0"), "{proved}");

    // 4. Companion .proof.lisp containing an unexpected FFI (axiom ...) -> :axioms-present
    let ax_cert = "\
(axiom ffi_trust (>= x 0))\n\
(theorem _start :hyps [(>= x 0) (= result (+ x 1))] :goal (>= result x) :proof (farkas [(1 :ge 1)] 1))\n\
(theorem helper :hyps [(>= x 0) (= result (+ x 1))] :goal (>= result x) :proof (farkas [(1 :ge 1)] 1))\n";
    std::fs::write(dir.join("plain.proof.lisp"), ax_cert).unwrap();
    link_ok(&dir, &["plain.o", "-o", "ax_out"]);
    let ax = std::fs::read_to_string(dir.join("ax_out.verdict.axioms")).unwrap();
    assert!(
        ax.contains(":status :axioms-present") || ax.contains(":status :rejected"),
        "expected :axioms-present or :rejected when axiom present: {ax}"
    );
    assert!(ax.contains(":axiom-count 1"), "{ax}");
    assert!(ax.contains("ffi_trust"), "{ax}");
}

#[test]
fn mixed_cheriot_llvm_and_cap_compartment_firmware_run() {
    let clang = match std::env::var("CAP_CHERIOT_CLANG") {
        Ok(p) if !p.is_empty() && Path::new(&p).exists() => p,
        _ => {
            eprintln!("SKIP: CAP_CHERIOT_CLANG not set");
            return;
        }
    };
    let dir = scratch("mixed-cheriot-llvm");
    build_tools();

    // 1. Compile an external CHERIoT C compartment object using cheriot-llvm clang
    let c_src = r#"
__attribute__((cheri_compartment("llvm_comp")))
int llvm_add(int a, int b) {
    return a + b + 7;
}
"#;
    std::fs::write(dir.join("llvm_comp.c"), c_src).unwrap();
    let clang_out = Command::new(&clang)
        .current_dir(&dir)
        .args([
            "--target=riscv32-unknown-unknown",
            "-mcpu=cheriot",
            "-mabi=cheriot",
            "-mxcheri-rvc",
            "-mrelax",
            "-O2",
            "-c",
            "llvm_comp.c",
            "-o",
            "llvm_comp.in.o",
        ])
        .output()
        .unwrap();
    assert!(
        clang_out.status.success(),
        "cheriot-llvm clang failed:\n{}",
        String::from_utf8_lossy(&clang_out.stderr)
    );
    link_ok(
        &dir,
        &[
            "--compartment",
            "llvm_comp.in.o",
            "-o",
            "llvm_comp.compartment.o",
        ],
    );

    let cheriot_flags =
        Header::RVC | Header::RVE | Header::CHERIABI | Header::CAP_MODE | Header::CHERIOT;

    // 2. Compile a CAP compartment + minimal loader/switcher/scheduler/allocator/token_library
    let mut cap_comp = Obj::new(32);
    cap_comp.flags = cheriot_flags;
    cap_comp.cheri = Some("cheriot");
    cap_comp
        .text(".text", &nops(2))
        .section(".data", ALLOC | WRITE, 4, &[1, 2, 3, 4])
        .section(".compartment_exports", ALLOC, 4, &[0; 4])
        .global("__export_cap_comp__Z5entryv", ".compartment_exports", 0);
    cap_comp.save(&dir, "cap_comp.in.o");
    link_ok(
        &dir,
        &[
            "--compartment",
            "cap_comp.in.o",
            "-o",
            "cap_comp.compartment.o",
        ],
    );

    // Minimal RTOS scaffolding compartments/libraries
    for (name, lib) in [
        ("scheduler", false),
        ("allocator", false),
        ("token_library", true),
    ] {
        let mut o = Obj::new(32);
        o.flags = cheriot_flags;
        o.cheri = Some("cheriot");
        o.text(".text", &nops(2))
            .section(".compartment_exports", ALLOC, 4, &[0; 4]);
        let inp = format!("{name}.in.o");
        let out = format!(
            "{name}.{}.o",
            if lib { "library" } else { "compartment" }
        );
        o.save(&dir, &inp);
        link_ok(&dir, &["--compartment", &inp, "-o", &out]);
    }
    let mut sw = Obj::new(32);
    sw.flags = cheriot_flags;
    sw.cheri = Some("cheriot");
    sw.text(".text", &nops(2))
        .section(".cheriot_compartment_header", ALLOC, 1, &[0; 24])
        .section(".cheriot_export_table", ALLOC, 8, &[0; 20])
        .absolute("__cheriot_switcher_trusted_stack_base_size", 0x40)
        .absolute("__cheriot_switcher_trusted_stack_frame_size", 0x18);
    sw.save(&dir, "switcher.in.o");
    link_ok(
        &dir,
        &["--compartment", "switcher.in.o", "-o", "switcher.library.o"],
    );

    // Loader executes a clean CHERIoT ecall exit (li a7, 93; li a0, 0; ecall) so cap-riscv terminates cleanly
    assemble_file(
        &dir,
        "loader.s.lisp",
        "(.section .loader_start \"ax\")\n(.global _loader_start)\n(label _loader_start)\n(addi a7 zero 93)\n(addi a0 zero 0)\n(ecall)\n(.text)\n(nop)\n",
        "loader.in.o",
        &["--target", "rv32ec_xcheriot", "--allow-draft", "cheriot=1.0"],
    );
    link_ok(
        &dir,
        &["--compartment", "loader.in.o", "-o", "loader.library.o"],
    );

    let project = "\
(chosen {:board sail, :firmware fw, :mode :debug})
(board sail {:revoker :hardware,
             :devices {:uart {:address 268435456, :size 256}},
             :memory {:ram {:origin 2147483648, :size 262144}}})
(compartment scheduler {:role :scheduler})
(compartment allocator {:role :allocator})
(library token_library {:role :token-library})
(library switcher {:role :switcher})
(library loader {:role :loader})
(compartment llvm_comp {})
(compartment cap_comp {})
(firmware fw {:compartments [llvm_comp cap_comp],
              :threads [{:name cap_comp, :compartment cap_comp, :entry entry,
                         :priority 1, :stack-size 512, :trusted-stack-frames 2}]})
(member llvm_comp {:kind :compartment})
(member cap_comp {:kind :compartment})
(member scheduler {:kind :compartment})
(member allocator {:kind :compartment})
(member token_library {:kind :library})
(member switcher {:kind :library})
(member loader {:kind :library})
";
    std::fs::write(dir.join("resolved.lisp"), project).unwrap();
    link_ok(
        &dir,
        &[
            "--firmware",
            "resolved.lisp",
            "-o",
            "mixed_fw.elf",
            "scheduler.compartment.o",
            "allocator.compartment.o",
            "token_library.library.o",
            "switcher.library.o",
            "loader.library.o",
            "llvm_comp.compartment.o",
            "cap_comp.compartment.o",
        ],
    );
    let fw = Elf::read(&dir.join("mixed_fw.elf"));
    assert!(fw.has(".llvm_comp_pcc") || fw.sections.iter().any(|s| s.name.contains("llvm_comp")));
    assert!(fw.has(".cap_comp_pcc") || fw.sections.iter().any(|s| s.name.contains("cap_comp")));

    // 3. Execute the linked mixed firmware image on cap-riscv (exit 0 or 122 = step budget reached cleanly)
    let (rst, _, rerr) = run_tool(
        &dir,
        "cap-riscv",
        &["--target", "rv32ec_xcheriot", "--steps", "16", "mixed_fw.elf"],
    );
    assert!(
        (rst == 0 || rst == 122) && rerr.is_empty(),
        "cap-riscv execution of mixed firmware failed (exit={rst}):\n{rerr}"
    );
}
