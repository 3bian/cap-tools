// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Once;

#[path = "../../helpers/scratch.rs"]
mod scratch_hygiene;

static TOOLS: Once = Once::new();

fn build_siblings() {
    TOOLS.call_once(|| {
        let status = Command::new(env!("CARGO"))
            .args([
                "build",
                "-q",
                "-p",
                "cap",
                "-p",
                "cap-inspect",
                "-p",
                "cap-as",
                "-p",
                "cap-compat",
                "-p",
                "cap-make",
            ])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(status.success(), "building sibling CAP tools failed");
    });
}

fn bin_dir() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_cap-inspect"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn run_bin(exe: &Path, dir: &Path, args: &[&str]) -> Output {
    Command::new(exe)
        .args(args)
        .current_dir(dir)
        .env_clear()
        .output()
        .unwrap()
}

fn inspect(dir: &Path, args: &[&str]) -> Output {
    run_bin(Path::new(env!("CARGO_BIN_EXE_cap-inspect")), dir, args)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn make_minimal_elf_with_cap_lisp(dir: &Path, name: &str, with_cap_lisp: bool) -> PathBuf {
    build_siblings();
    let src = dir.join(format!("{name}.s.lisp"));
    let obj = dir.join(format!("{name}.o"));
    std::fs::write(&src, "(label main)\n(addi a0 zero 42)\n(ret)\n").unwrap();
    let r = run_bin(
        &bin_dir().join("cap-as"),
        dir,
        &[
            "--target",
            "rv64imac",
            "-o",
            obj.to_str().unwrap(),
            src.to_str().unwrap(),
        ],
    );
    assert_eq!(r.status.code(), Some(0), "cap-as: {}", text(&r.stderr));
    if !with_cap_lisp {
        return obj;
    }
    // Append a real `.cap.lisp` section into the ELF64 object using cap-common-elf types.
    let mut bytes = std::fs::read(&obj).unwrap();
    let shoff = u64::from_le_bytes(bytes[40..48].try_into().unwrap()) as usize;
    let shentsize = u16::from_le_bytes(bytes[58..60].try_into().unwrap()) as usize;
    let shnum = u16::from_le_bytes(bytes[60..62].try_into().unwrap()) as usize;
    let shstrndx = u16::from_le_bytes(bytes[62..64].try_into().unwrap()) as usize;
    assert_eq!(shentsize, 64);

    let shstr_off = shoff + shstrndx * 64;
    let old_str_offset = u64::from_le_bytes(bytes[shstr_off + 24..shstr_off + 32].try_into().unwrap()) as usize;
    let old_str_size = u64::from_le_bytes(bytes[shstr_off + 32..shstr_off + 40].try_into().unwrap()) as usize;
    let mut new_shstrtab = bytes[old_str_offset..old_str_offset + old_str_size].to_vec();
    let cap_name_off = new_shstrtab.len() as u32;
    new_shstrtab.extend_from_slice(b".cap.lisp\0");

    let cap_payload = b"(ns demo)\n(defn main [] i32 (return 42))\n";
    let cap_data_off = bytes.len() as u64;
    bytes.extend_from_slice(cap_payload);

    let new_str_off = bytes.len() as u64;
    bytes.extend_from_slice(&new_shstrtab);
    while !bytes.len().is_multiple_of(8) {
        bytes.push(0);
    }

    let mut shdrs = bytes[shoff..shoff + shnum * 64].to_vec();
    // Update shstrtab entry offset and size.
    let s_at = shstrndx * 64;
    shdrs[s_at + 24..s_at + 32].copy_from_slice(&new_str_off.to_le_bytes());
    shdrs[s_at + 32..s_at + 40].copy_from_slice(&(new_shstrtab.len() as u64).to_le_bytes());

    // Build new `.cap.lisp` SHT_PROGBITS section header.
    let mut cap_shdr = [0u8; 64];
    cap_shdr[0..4].copy_from_slice(&cap_name_off.to_le_bytes());
    cap_shdr[4..8].copy_from_slice(&1u32.to_le_bytes()); // SHT_PROGBITS
    cap_shdr[24..32].copy_from_slice(&cap_data_off.to_le_bytes());
    cap_shdr[32..40].copy_from_slice(&(cap_payload.len() as u64).to_le_bytes());
    cap_shdr[48..56].copy_from_slice(&1u64.to_le_bytes());
    shdrs.extend_from_slice(&cap_shdr);

    let new_shoff = bytes.len() as u64;
    bytes.extend_from_slice(&shdrs);
    bytes[40..48].copy_from_slice(&new_shoff.to_le_bytes());
    bytes[60..62].copy_from_slice(&((shnum + 1) as u16).to_le_bytes());

    let out_obj = dir.join(format!("{name}_cap.o"));
    std::fs::write(&out_obj, &bytes).unwrap();
    out_obj
}

fn build_archive_header(name: &str, size: usize) -> [u8; 60] {
    let mut hdr = [b' '; 60];
    let n = name.as_bytes();
    hdr[..n.len()].copy_from_slice(n);
    hdr[16..17].copy_from_slice(b"0");
    hdr[28..29].copy_from_slice(b"0");
    hdr[34..35].copy_from_slice(b"0");
    hdr[40..43].copy_from_slice(b"644");
    let sz = size.to_string();
    hdr[48..48 + sz.len()].copy_from_slice(sz.as_bytes());
    hdr[58] = b'`';
    hdr[59] = b'\n';
    hdr
}

#[test]
fn help_version_and_coloring_honor_auto_always_never() {
    let dir = scratch_hygiene::managed("cap-inspect", "color");
    let h_always = inspect(&dir, &["--color", "always", "--help"]);
    let h_never = inspect(&dir, &["--color", "never", "--help"]);
    let h_auto = inspect(&dir, &["--help"]);
    assert_eq!(h_always.status.code(), Some(0));
    assert_eq!(h_never.status.code(), Some(0));
    assert_eq!(h_auto.status.code(), Some(0));
    assert!(text(&h_always.stdout).contains("\x1b["));
    assert!(!text(&h_never.stdout).contains("\x1b["));
    assert!(!text(&h_auto.stdout).contains("\x1b["));
    assert!(text(&h_never.stdout).contains("Usage: cap-inspect"));

    let e_always = inspect(&dir, &["--color", "always", "--no-such-flag"]);
    let e_never = inspect(&dir, &["--color", "never", "--no-such-flag"]);
    let e_auto = inspect(&dir, &["--no-such-flag"]);
    assert_eq!(e_always.status.code(), Some(2));
    assert_eq!(e_never.status.code(), Some(2));
    assert_eq!(e_auto.status.code(), Some(2));
    assert!(text(&e_always.stderr).contains("\x1b["));
    assert!(!text(&e_never.stderr).contains("\x1b["));
    assert!(!text(&e_auto.stderr).contains("\x1b["));

    let ver = inspect(&dir, &["--version"]);
    assert_eq!(ver.status.code(), Some(0));
    assert_eq!(text(&ver.stdout), "cap-inspect 0.1.0\n");
}

#[test]
fn explain_and_targets_work_and_color_cleanly() {
    let dir = scratch_hygiene::managed("cap-inspect", "explain-targets");
    let r = inspect(&dir, &["explain", "L002"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let out = text(&r.stdout);
    assert!(out.starts_with("L002: use after free\n\n"), "{out}");
    assert!(!out.contains("\x1b["));

    let rc = inspect(&dir, &["explain", "--color", "always", "L002"]);
    assert_eq!(rc.status.code(), Some(0));
    assert!(text(&rc.stdout).contains("\x1b["));

    let t = inspect(&dir, &["targets"]);
    assert_eq!(t.status.code(), Some(0), "{}", text(&t.stderr));
    let tout = text(&t.stdout);
    assert!(tout.contains("rv64imacy") && tout.contains("rv32emc_xcheriot"), "{tout}");

    let t1 = inspect(&dir, &["targets", "rv32emc_xcheriot"]);
    assert_eq!(t1.status.code(), Some(0), "{}", text(&t1.stderr));
    assert!(text(&t1.stdout).contains("cheriot") && text(&t1.stdout).contains("purecap"));
}

#[test]
fn inspect_elf_with_and_without_cap_lisp_section() {
    let dir = scratch_hygiene::managed("cap-inspect", "elf");
    let plain = make_minimal_elf_with_cap_lisp(&dir, "plain", false);
    let r1 = inspect(&dir, &["inspect", plain.to_str().unwrap()]);
    assert_eq!(r1.status.code(), Some(0), "{}", text(&r1.stderr));
    let o1 = text(&r1.stdout);
    assert!(o1.contains("format: ELF64"), "{o1}");
    assert!(o1.contains("RISC-V"), "{o1}");
    assert!(o1.contains("cap-lisp: none"), "{o1}");
    assert!(o1.contains("section .text"), "{o1}");

    let with_lisp = make_minimal_elf_with_cap_lisp(&dir, "with_lisp", true);
    let r2 = inspect(&dir, &["inspect", with_lisp.to_str().unwrap()]);
    assert_eq!(r2.status.code(), Some(0), "{}", text(&r2.stderr));
    let o2 = text(&r2.stdout);
    assert!(o2.contains("cap-lisp: present ("), "{o2}");
    assert!(o2.contains("section .cap.lisp"), "{o2}");
}

#[test]
fn inspect_regular_and_thin_archives_detect_cap_lisp() {
    let dir = scratch_hygiene::managed("cap-inspect", "archives");
    let plain = make_minimal_elf_with_cap_lisp(&dir, "m1", false);
    let with_lisp = make_minimal_elf_with_cap_lisp(&dir, "m2", true);

    // 1. Regular archive (`!<arch>\n`) via cap-compat-ar
    let regular = dir.join("libregular.a");
    let ar = run_bin(
        &bin_dir().join("cap-compat"),
        &dir,
        &[
            "ar",
            "rcs",
            regular.to_str().unwrap(),
            plain.to_str().unwrap(),
            with_lisp.to_str().unwrap(),
        ],
    );
    assert_eq!(ar.status.code(), Some(0), "ar: {}", text(&ar.stderr));
    let r_reg = inspect(&dir, &["inspect", regular.to_str().unwrap()]);
    assert_eq!(r_reg.status.code(), Some(0), "{}", text(&r_reg.stderr));
    let o_reg = text(&r_reg.stdout);
    assert!(o_reg.contains("regular archive (!<arch>)"), "{o_reg}");
    assert!(o_reg.contains("members: 2"), "{o_reg}");
    assert!(o_reg.contains("cap-lisp-members: 1"), "{o_reg}");

    // 2. Thin archive (`!<thin>\n`) referencing sibling objects on disk
    let thin = dir.join("libthin.a");
    let mut thin_bytes = Vec::new();
    thin_bytes.extend_from_slice(b"!<thin>\n");
    let m1_name = plain.file_name().unwrap().to_str().unwrap();
    let m2_name = with_lisp.file_name().unwrap().to_str().unwrap();
    let m1_sz = std::fs::metadata(&plain).unwrap().len() as usize;
    let m2_sz = std::fs::metadata(&with_lisp).unwrap().len() as usize;
    thin_bytes.extend_from_slice(&build_archive_header(&format!("{m1_name}/"), m1_sz));
    thin_bytes.extend_from_slice(&build_archive_header(&format!("{m2_name}/"), m2_sz));
    std::fs::write(&thin, &thin_bytes).unwrap();

    let r_thin = inspect(&dir, &["inspect", thin.to_str().unwrap()]);
    assert_eq!(r_thin.status.code(), Some(0), "{}", text(&r_thin.stderr));
    let o_thin = text(&r_thin.stdout);
    assert!(o_thin.contains("thin archive (!<thin>)"), "{o_thin}");
    assert!(o_thin.contains("members: 2"), "{o_thin}");
    assert!(o_thin.contains("cap-lisp-members: 1"), "{o_thin}");
}

#[test]
fn inspect_build_manifest_and_verdict_axioms() {
    let dir = scratch_hygiene::managed("cap-inspect", "manifests");
    let bman = dir.join("prog.build.lisp");
    std::fs::write(
        &bman,
        "(build-manifest\n  {:version 1\n   :output \"prog\"\n   :entry \"_start\"\n   :bits 64\n   :units\n   [{:object \"a.o\" :source-lisp \"a.lisp\" :lowered-lisp \"a.s.lisp\"}\n    {:object \"b.o\" :archive \"libb.a\" :member \"b.o\"}]})\n",
    )
    .unwrap();
    let r1 = inspect(&dir, &["inspect", bman.to_str().unwrap()]);
    assert_eq!(r1.status.code(), Some(0), "{}", text(&r1.stderr));
    let o1 = text(&r1.stdout);
    assert!(o1.contains("format: build-manifest"), "{o1}");
    assert!(o1.contains("output: prog"), "{o1}");
    assert!(o1.contains("units: 2"), "{o1}");
    assert!(o1.contains("unit a.o"), "{o1}");
    assert!(o1.contains("unit b.o"), "{o1}");

    let vman = dir.join("prog.verdict.axioms");
    std::fs::write(
        &vman,
        "(verdict {:status :verified :proved 4 :failed 0 :axioms 0})\n",
    )
    .unwrap();
    let r2 = inspect(&dir, &["inspect", vman.to_str().unwrap()]);
    assert_eq!(r2.status.code(), Some(0), "{}", text(&r2.stderr));
    let o2 = text(&r2.stdout);
    assert!(o2.contains("format: verdict-axioms"), "{o2}");
    assert!(o2.contains("proved: 4"), "{o2}");
    assert!(o2.contains("axioms: 0"), "{o2}");
}

#[test]
fn negative_cases_reject_invalid_codes_targets_and_corrupt_files() {
    let dir = scratch_hygiene::managed("cap-inspect", "negatives");

    // Unknown diagnostic code (INSP-TST-001)
    let bad_code = inspect(&dir, &["explain", "Z999"]);
    assert_eq!(bad_code.status.code(), Some(2));
    assert!(text(&bad_code.stderr).contains("Z999"));

    // Unknown target (INSP-TST-001)
    let bad_tgt = inspect(&dir, &["targets", "not-a-real-isa"]);
    assert_ne!(bad_tgt.status.code(), Some(0));
    assert!(!bad_tgt.stderr.is_empty());

    // Missing file
    let missing = inspect(&dir, &["inspect", "does-not-exist.elf"]);
    assert_ne!(missing.status.code(), Some(0));
    assert!(text(&missing.stderr).contains("C006"));

    // Empty file
    let empty = dir.join("empty.bin");
    std::fs::write(&empty, b"").unwrap();
    let r_empty = inspect(&dir, &["inspect", empty.to_str().unwrap()]);
    assert_eq!(r_empty.status.code(), Some(2));

    // Truncated ELF header
    let bad_elf = dir.join("trunc.o");
    std::fs::write(&bad_elf, b"\x7fELF\x02\x01\x01\x00truncated").unwrap();
    let r_elf = inspect(&dir, &["inspect", bad_elf.to_str().unwrap()]);
    assert_eq!(r_elf.status.code(), Some(2));
    assert!(text(&r_elf.stderr).contains("C002"));

    // Corrupt archive header
    let bad_ar = dir.join("corrupt.a");
    std::fs::write(&bad_ar, b"!<arch>\nbroken-header-without-trailer").unwrap();
    let r_ar = inspect(&dir, &["inspect", bad_ar.to_str().unwrap()]);
    assert_eq!(r_ar.status.code(), Some(2));
    assert!(text(&r_ar.stderr).contains("C002"));

    // Malformed .build.lisp manifest
    let bad_man = dir.join("bad.build.lisp");
    std::fs::write(&bad_man, b"(build-manifest {:unclosed").unwrap();
    let r_man = inspect(&dir, &["inspect", bad_man.to_str().unwrap()]);
    assert_eq!(r_man.status.code(), Some(2));
    assert!(text(&r_man.stderr).contains("C002"));
}

#[test]
fn cap_router_spawn_parity_matches_standalone_cap_inspect() {
    build_siblings();
    let dir = scratch_hygiene::managed("cap-inspect", "parity");
    let obj = make_minimal_elf_with_cap_lisp(&dir, "parity", true);
    let cap_bin = bin_dir().join("cap");
    let inspect_bin = Path::new(env!("CARGO_BIN_EXE_cap-inspect"));

    for args in [
        vec!["explain", "L002"],
        vec!["explain", "Z999"],
        vec!["targets"],
        vec!["inspect", obj.to_str().unwrap()],
    ] {
        let direct = run_bin(inspect_bin, &dir, &args);
        let routed = run_bin(&cap_bin, &dir, &args);
        assert_eq!(routed.status.code(), direct.status.code(), "{args:?}");
        assert_eq!(routed.stdout, direct.stdout, "stdout parity: {args:?}");
        assert_eq!(routed.stderr, direct.stderr, "stderr parity: {args:?}");
    }
}

#[test]
fn inspect_sbom_lisp_manifest_and_malformed_rejection() {
    let dir = scratch_hygiene::managed("cap-inspect", "sbom");
    let sbom = dir.join("demo.elf.sbom.lisp");
    std::fs::write(
        &sbom,
        r#"(sbom
  {:version 1
   :project "demo"
   :output "build/demo.elf"
   :sha256 "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
   :target "rv64imac"
   :mode :release
   :caps [:uart :pure]
   :packages
   [{:name "crypto", :path "deps/crypto.lisp", :sha256 "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", :caps [:pure]}]
   :compartments
   [{:name "app", :kind :compartment, :caps [:uart]}]
   :units
   [{:object "build/app/app.o", :sha256 "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}]})
"#,
    )
    .unwrap();

    let r = inspect(&dir, &["--color", "never", "inspect", sbom.to_str().unwrap()]);
    let out = text(&r.stdout);
    let err = text(&r.stderr);
    assert_eq!(r.status.code(), Some(0), "inspect sbom failed:\n{err}");
    assert!(out.contains("format: sbom"), "{out}");
    assert!(out.contains("project: demo"), "{out}");
    assert!(out.contains("target: rv64imac"), "{out}");
    assert!(out.contains("packages: 1"), "{out}");
    assert!(out.contains("package crypto"), "{out}");
    assert!(out.contains("compartments: 1"), "{out}");
    assert!(out.contains("compartment app"), "{out}");
    assert!(out.contains("units: 1"), "{out}");

    let bad = dir.join("bad.sbom.lisp");
    std::fs::write(&bad, b"(sbom {:broken").unwrap();
    let r_bad = inspect(&dir, &["--color", "never", "inspect", bad.to_str().unwrap()]);
    assert_eq!(r_bad.status.code(), Some(2));
    assert!(text(&r_bad.stderr).contains("C002"));
}

#[test]
fn inspect_build_manifest_summarizes_shared_libs() {
    let dir = scratch_hygiene::managed("cap-inspect", "shared-libs");
    let bman = dir.join("app.build.lisp");
    std::fs::write(
        &bman,
        "(build-manifest\n  {:version 1\n   :output \"app\"\n   :entry \"_start\"\n   :bits 64\n   :units\n   [{:object \"app.o\" :source-lisp \"app.lisp\"}]\n   :shared-libs\n   [{:soname \"libhelper.so\"\n     :path \"/tmp/libhelper.so\"\n     :sha1 \"0123456789abcdef0123456789abcdef01234567\"\n     :manifest \"/tmp/libhelper.so.build.lisp\"}\n    {:soname \"libc.so\"\n     :path \"/lib/libc.so\"\n     :sha1 \"fedcba9876543210fedcba9876543210fedcba98\"}]})\n",
    )
    .unwrap();
    let r = inspect(&dir, &["--color", "never", "inspect", bman.to_str().unwrap()]);
    let out = text(&r.stdout);
    let err = text(&r.stderr);
    assert_eq!(r.status.code(), Some(0), "inspect failed:\n{err}");
    assert!(out.contains("units: 1"), "{out}");
    assert!(out.contains("shared-libs: 2"), "{out}");
    assert!(
        out.contains("shared-lib libhelper.so path=/tmp/libhelper.so sha1=0123456789abcdef0123456789abcdef01234567 manifest=/tmp/libhelper.so.build.lisp"),
        "{out}"
    );
    assert!(
        out.contains("shared-lib libc.so path=/lib/libc.so sha1=fedcba9876543210fedcba9876543210fedcba98 manifest=none"),
        "{out}"
    );
}
