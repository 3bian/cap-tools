// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod wave4;

#[allow(dead_code)]
#[path = "../cap/reader.rs"]
mod reader;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "../../helpers/scratch.rs"]
mod scratch_hygiene;

fn scratch(label: &str) -> PathBuf {
    scratch_hygiene::managed("cap-policy", label)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn cap(dir: &Path, args: &[&str]) -> Output {
    let policy_args = match args.first() {
        Some(&"policy") => &args[1..],
        _ => args,
    };
    Command::new(env!("CARGO_BIN_EXE_cap-policy"))
        .args(policy_args)
        .current_dir(dir)
        .env_clear()
        .output()
        .unwrap()
}

fn combined(r: &Output) -> String {
    format!("{}{}", text(&r.stdout), text(&r.stderr))
}

#[test]
fn explain_covers_p001_through_p012() {
    use cap_common::report::codes::Codes;
    use cap_common::system::system::System;
    let dir = scratch("policy-explain");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let mut system = System::new();
    let codes = Codes::new(&mut system, dir_bytes).ok().unwrap();
    for n in 1..=12 {
        let code = format!("P{n:03}");
        let mut buf = [0u8; 4096];
        let len = codes
            .explain(&mut system, dir_bytes, code.as_bytes(), &mut buf)
            .ok()
            .unwrap()
            .unwrap();
        assert!(len > 20, "{code}: missing explain text");
    }
}

#[test]
fn policy_help_lists_options() {
    let dir = scratch("policy-help");
    let r = cap(&dir, &["policy", "--help"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let out = text(&r.stdout);
    for flag in [
        "--rules",
        "--strict",
        "--allow",
        "--deny",
        "--no-semantic",
        "--facts",
    ] {
        assert!(out.contains(flag), "missing {flag} in:\n{out}");
    }
}

#[test]
fn p001_vacuous_postconditions() {
    let dir = scratch("policy-p001");
    std::fs::write(
        dir.join("vacuous_true.lisp"),
        "(ns vacuous_true {:language :c})\n(defn f {:post true} [x i32] i32 x)\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "vacuous_true.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(1), "{out}");
    assert!(out.contains("P001"), "{out}");

    std::fs::write(
        dir.join("vacuous_eq.lisp"),
        "(ns vacuous_eq {:language :c})\n(defn f {:post (= x x)} [x i32] i32 x)\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "vacuous_eq.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(1), "{out}");
    assert!(out.contains("P001"), "{out}");

    std::fs::write(
        dir.join("valid_post.lisp"),
        "(ns valid_post {:language :c})\n(defn f {:pre (>= x 0), :post (>= ret 0)} [x i32] i32 x)\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "valid_post.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(!out.contains("P001"), "{out}");
}

#[test]
fn p002_unsatisfiable_preconditions() {
    let dir = scratch("policy-p002");
    std::fs::write(
        dir.join("pre_false.lisp"),
        "(ns pre_false {:language :c})\n(defn f {:pre false, :post (>= ret 0)} [x i32] i32 x)\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "pre_false.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(1), "{out}");
    assert!(out.contains("P002"), "{out}");

    std::fs::write(
        dir.join("pre_unsat.lisp"),
        "(ns pre_unsat {:language :c})\n(defn f {:pre (and (< x 0) (> x 10)), :post (>= ret 0)} [x i32] i32 x)\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "pre_unsat.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(1), "{out}");
    assert!(out.contains("P002"), "{out}");

    let r = cap(&dir, &["policy", "--no-semantic", "pre_unsat.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(!out.contains("P002"), "{out}");

    std::fs::write(
        dir.join("pre_sat.lisp"),
        "(ns pre_sat {:language :c})\n(defn f {:pre (and (>= x 0) (< x 10)), :post (>= ret 0)} [x i32] i32 x)\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "pre_sat.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(!out.contains("P002"), "{out}");
}

#[test]
fn p003_proof_axioms() {
    let dir = scratch("policy-p003");
    std::fs::write(
        dir.join("with_axiom.proof.lisp"),
        "(theorem trusted-lemma\n  :hyps [(>= x 0)]\n  :goal (>= x 0)\n  :proof (axiom external-lemma))\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "with_axiom.proof.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(1), "{out}");
    assert!(out.contains("P003"), "{out}");

    std::fs::write(
        dir.join("clean.proof.lisp"),
        "(theorem inc-post\n  :hyps [(>= x 0) (<= x 100) (= result (+ x 1))]\n  :goal (>= result x)\n  :proof (farkas [(2 :ge 1)] 1))\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "clean.proof.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(!out.contains("P003"), "{out}");
}

#[test]
fn p004_unsafe_blocks_and_level_overrides() {
    let dir = scratch("policy-p004");
    std::fs::write(
        dir.join("unsafe_block.lisp"),
        "(ns unsafe_block {:language :c})\n(defn f [x i32] i32\n  (unsafe {:ignore [:spatial] :safety \"test\"} x))\n",
    )
    .unwrap();

    let r = cap(&dir, &["policy", "unsafe_block.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(out.contains("P004"), "{out}");

    let r = cap(&dir, &["policy", "--allow", "P004", "unsafe_block.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(!out.contains("P004"), "{out}");

    let r = cap(&dir, &["policy", "--deny", "P004", "unsafe_block.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(1), "{out}");
    assert!(out.contains("P004"), "{out}");

    let r = cap(&dir, &["policy", "--strict", "unsafe_block.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(1), "{out}");
    assert!(out.contains("P004"), "{out}");
}

#[test]
fn p005_extern_asm_and_assembly_sources() {
    let dir = scratch("policy-p005");
    std::fs::write(
        dir.join("ext.lisp"),
        "(ns ext {:language :c})\n(extern ext_fn [x i32] i32)\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "ext.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(out.contains("P005"), "{out}");

    std::fs::write(
        dir.join("inline_asm.lisp"),
        "(ns inline_asm {:language :c})\n(defn f [] unit (asm {:volatile true} [] \"nop\"))\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "inline_asm.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(out.contains("P005"), "{out}");

    std::fs::write(
        dir.join("project.lisp"),
        "(project asm_proj {})\n(compartment boot {:sources [\"start.S\"]})\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "project.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(out.contains("P005"), "{out}");
}

#[test]
fn p006_entry_requires_contracts() {
    let dir = scratch("policy-p006");
    std::fs::write(
        dir.join("entry_missing.lisp"),
        "(ns entry_missing {:language :c})\n(defn handle {:compartment \"svc\", :entry true} [x i32] i32 x)\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "entry_missing.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(out.contains("P006"), "{out}");

    std::fs::write(
        dir.join("entry_ok.lisp"),
        "(ns entry_ok {:language :c})\n(defn handle {:compartment \"svc\", :entry true, :pre (>= x 0), :post (>= ret 0)} [x i32] i32 x)\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "entry_ok.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(!out.contains("P006"), "{out}");
}

#[test]
fn p007_contracted_defn_requires_theorem() {
    let dir = scratch("policy-p007");
    let src =
        "(ns foo_mod {:language :c})\n(defn foo {:pre (>= x 0), :post (>= ret 0)} [x i32] i32 x)\n";

    let missing = dir.join("missing");
    std::fs::create_dir_all(&missing).unwrap();
    std::fs::write(missing.join("foo.lisp"), src).unwrap();
    std::fs::write(
        missing.join("foo.proof.lisp"),
        "(theorem other\n  :hyps [(>= x 0)]\n  :goal (>= x 0)\n  :proof (farkas [(0 1)] 1))\n",
    )
    .unwrap();
    let r = cap(&missing, &["policy", "foo.lisp", "foo.proof.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(1), "{out}");
    assert!(out.contains("P007"), "{out}");

    let matched = dir.join("matched");
    std::fs::create_dir_all(&matched).unwrap();
    std::fs::write(matched.join("foo.lisp"), src).unwrap();
    std::fs::write(
        matched.join("foo.proof.lisp"),
        "(theorem foo\n  :hyps [(>= x 0)]\n  :goal (>= x 0)\n  :proof (farkas [(0 1)] 1))\n",
    )
    .unwrap();
    let r = cap(&matched, &["policy", "foo.lisp", "foo.proof.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(!out.contains("P007"), "{out}");
}

#[test]
fn p008_theorem_without_rv64_refines() {
    let dir = scratch("policy-p008");
    let src =
        "(ns foo_mod {:language :c})\n(defn foo {:pre (>= x 0), :post (>= ret 0)} [x i32] i32 x)\n";

    let unrefined = dir.join("unrefined");
    std::fs::create_dir_all(&unrefined).unwrap();
    std::fs::write(unrefined.join("foo.lisp"), src).unwrap();
    std::fs::write(
        unrefined.join("foo.proof.lisp"),
        "(theorem foo\n  :hyps [(>= x 0)]\n  :goal (>= x 0)\n  :proof (farkas [(0 1)] 1))\n",
    )
    .unwrap();
    let r = cap(&unrefined, &["policy", "foo.lisp", "foo.proof.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(out.contains("P008"), "{out}");

    let refined = dir.join("refined");
    std::fs::create_dir_all(&refined).unwrap();
    std::fs::write(refined.join("foo.lisp"), src).unwrap();
    std::fs::write(
        refined.join("foo.proof.lisp"),
        "(theorem foo\n  :hyps [(>= x 0)]\n  :goal (>= x 0)\n  :proof (farkas [(0 1)] 1))\n\
         (rv64-refines foo :isa rv64imc :object \"foo.o\" :symbol foo :params [x] :pre [] :spec x :proofs [(refl)])\n\
         (rv64-refines :isa rv64imc :object \"foo.o\" :symbol foo :params [x] :pre [] :spec x :proofs [(refl)])\n",
    )
    .unwrap();
    let r = cap(&refined, &["policy", "foo.lisp", "foo.proof.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(!out.contains("P008"), "{out}");
}

#[test]
fn p009_entry_raw_pointer_requires_bounds() {
    let dir = scratch("policy-p009");
    std::fs::write(
        dir.join("raw_ptr.lisp"),
        "(ns raw_ptr {:language :c})\n\
         (defn recv {:compartment \"net\", :entry true, :pre (>= n 0), :post (>= ret 0)} [buf (ptr u8), n usize] i32\n\
           (the i32 0))\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "raw_ptr.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(out.contains("P009"), "{out}");

    std::fs::write(
        dir.join("counted_ptr.lisp"),
        "(ns counted_ptr {:language :c})\n\
         (defn recv {:compartment \"net\", :entry true, :pre (>= n 0), :post (>= ret 0)} [buf (ptr u8) {:counted-by n}, n usize] i32\n\
           (the i32 0))\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "counted_ptr.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(!out.contains("P009"), "{out}");
}

#[test]
fn p010_compartment_mmio_and_shared_objects() {
    let dir = scratch("policy-p010");

    let mmio = dir.join("mmio");
    std::fs::create_dir_all(&mmio).unwrap();
    std::fs::write(
        mmio.join("project.lisp"),
        "(project mmio_demo {})\n\
         (compartment uart_drv\n\
           {:mmio [{:name uart, :base 0x10001000, :size 0x1000}]\n\
            :sources [\"uart.lisp\"]})\n",
    )
    .unwrap();
    let r = cap(&mmio, &["policy", "project.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(out.contains("P010"), "{out}");

    let shared = dir.join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(
        shared.join("project.lisp"),
        "(project shared_demo {})\n\
         (compartment shared_drv\n\
           {:shared-objects [{:name ring_buf, :size 64}]\n\
            :sources [\"ring.lisp\"]})\n",
    )
    .unwrap();
    let r = cap(&shared, &["policy", "project.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(out.contains("P010"), "{out}");

    let clean = dir.join("clean");
    std::fs::create_dir_all(&clean).unwrap();
    std::fs::write(
        clean.join("project.lisp"),
        "(project clean_demo {})\n\
         (compartment app {:defines [\"CHERIOT_NO_AMBIENT_MALLOC\"] :sources [\"app.lisp\"]})\n",
    )
    .unwrap();
    let r = cap(&clean, &["policy", "project.lisp"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(!out.contains("P010"), "{out}");
}

#[test]
fn p011_unsafe_region_budget() {
    let dir = scratch("policy-p011");
    let project = "(project budget_demo {})\n\
                   (compartment app {:sources [\"app.lisp\"]})\n\
                   (firmware budget_fw\n\
                     {:unsafe-regions 1\n\
                      :compartments [app]})\n";

    let over = dir.join("over");
    std::fs::create_dir_all(&over).unwrap();
    std::fs::write(over.join("project.lisp"), project).unwrap();
    std::fs::write(
        over.join("build.facts"),
        "(relation unsafe_region [unit u64, node u64, function str, ignores sym] {:key [unit node ignores]})\n\
         (facts unsafe_region [0 10 \"f\" temporal])\n\
         (facts unsafe_region [0 20 \"g\" spatial])\n",
    )
    .unwrap();
    let r = cap(&over, &["policy", "project.lisp", "build.facts"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(1), "{out}");
    assert!(out.contains("P011"), "{out}");

    let within = dir.join("within");
    std::fs::create_dir_all(&within).unwrap();
    std::fs::write(within.join("project.lisp"), project).unwrap();
    std::fs::write(
        within.join("build.facts"),
        "(relation unsafe_region [unit u64, node u64, function str, ignores sym] {:key [unit node ignores]})\n\
         (facts unsafe_region [0 10 \"f\" temporal])\n",
    )
    .unwrap();
    let r = cap(&within, &["policy", "project.lisp", "build.facts"]);
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(!out.contains("P011"), "{out}");
}

#[test]
fn p012_custom_policy_rules() {
    let dir = scratch("policy-p012");
    std::fs::write(
        dir.join("rules.lisp"),
        "(policy parser-hardening\n\
           {:match {:name-prefix \"parse_\"}\n\
            :forbid [:extern :unsafe]\n\
            :require {:pre true, :post true, :total true}\n\
            :max-unsafe 0\n\
            :level :error})\n",
    )
    .unwrap();

    std::fs::write(
        dir.join("bad_parser.lisp"),
        "(ns bad_parser {:language :c})\n\
         (defn parse_header [x i32] i32\n\
           (unsafe {:ignore [:spatial] :safety \"raw\"} x))\n",
    )
    .unwrap();
    let r = cap(
        &dir,
        &["policy", "--rules", "rules.lisp", "bad_parser.lisp"],
    );
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(1), "{out}");
    assert!(out.contains("P012"), "{out}");

    std::fs::write(
        dir.join("good_parser.lisp"),
        "(ns good_parser {:language :c})\n\
         (defn parse_header {:pre (>= x 0), :post (>= ret 0), :total true} [x i32] i32 x)\n\
         (defn helper_fn [x i32] i32 x)\n",
    )
    .unwrap();
    let r = cap(
        &dir,
        &["policy", "--rules", "rules.lisp", "good_parser.lisp"],
    );
    let out = combined(&r);
    assert_eq!(r.status.code(), Some(0), "{out}");
    assert!(!out.contains("P012"), "{out}");
}

#[test]
fn facts_output_emits_valid_policy_finding_rows() {
    let dir = scratch("policy-facts");
    std::fs::write(
        dir.join("bad.lisp"),
        "(ns bad {:language :c})\n\
         (defn f {:post true} [x i32] i32\n\
           (unsafe {:ignore [:spatial] :safety \"test\"} x))\n",
    )
    .unwrap();
    let r = cap(&dir, &["policy", "--facts", "out.facts", "bad.lisp"]);
    assert_eq!(r.status.code(), Some(1), "{}", combined(&r));
    let facts_path = dir.join("out.facts");
    assert!(facts_path.is_file(), "expected out.facts to be written");
    let bytes = std::fs::read(&facts_path).unwrap();
    let forms = crate::reader::forms(&bytes).unwrap();
    assert!(!forms.is_empty(), "out.facts had no LISP forms");
    let facts_text = text(&bytes);
    assert!(
        facts_text.contains("policy_finding"),
        "missing policy_finding rows:\n{facts_text}"
    );
}

#[test]
fn no_color_and_color_never_emit_no_ansi_escapes() {
    let dir = scratch("policy-color");
    std::fs::write(
        dir.join("bad.lisp"),
        "(ns bad {:language :c})\n(defn f {:post true} [x i32] i32 x)\n",
    )
    .unwrap();
    for flags in [
        vec!["policy", "--no-color", "bad.lisp"],
        vec!["policy", "--color", "never", "bad.lisp"],
    ] {
        let r = cap(&dir, &flags);
        let out = combined(&r);
        assert_eq!(r.status.code(), Some(1), "{flags:?}: {out}");
        assert!(out.contains("P001"), "{flags:?}: {out}");
        assert!(!r.stdout.contains(&0x1b), "ANSI in stdout for {flags:?}");
        assert!(!r.stderr.contains(&0x1b), "ANSI in stderr for {flags:?}");
    }
}

#[test]
fn real_cheriot_manifests_run_cleanly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for manifest in [
        "examples/cheriot-rtos/examples/hello-rust/project.lisp",
        "examples/cheriot-network-stack/examples/01.SNTP/project.lisp",
    ] {
        let r = cap(&root, &["policy", manifest]);
        assert_eq!(r.status.code(), Some(0), "{manifest}: {}", combined(&r));
    }
}

#[test]
fn cheriot_post_link_audits_and_rust_ffi_unwind_checks() {
    use cap_policy::cheriot_audit::{
        AuditViolation, BoardDevice, DynamicCapTrace, MmioGrant, RtosGlobalState, SealedLayout,
        audit_rtos_invariants, audit_rust_ffi_unwind, audit_sealed_object_abi,
        audit_shared_library_imports, sha256, structural_export_matches, verify_dynamic_trace,
        verify_elf_against_facts_digest,
    };

    let board = [
        BoardDevice {
            device: b"revoker",
            base: 0x1000_0000,
            size: 0x1000,
        },
        BoardDevice {
            device: b"clint",
            base: 0x0200_0000,
            size: 0x10000,
        },
        BoardDevice {
            device: b"uart",
            base: 0x1000_2000,
            size: 0x100,
        },
    ];
    let good_grants = [
        MmioGrant {
            compartment: b"allocator",
            device: b"revoker",
            base: 0x1000_0000,
            size: 0x1000,
        },
        MmioGrant {
            compartment: b"scheduler",
            device: b"clint",
            base: 0x0200_0000,
            size: 0x10000,
        },
    ];
    let good_state = RtosGlobalState {
        board_devices: &board,
        mmio_grants: &good_grants,
        malloc_quotas: &[4096, 4096],
        heap_size: 16384,
        hazard_pointers_size: 64,
        thread_count: 2,
        allocator_epoch_size: 4,
    };
    assert!(audit_rtos_invariants(&good_state) == Ok(()));

    // QRY-009 / QRY-TST-004: fail-closed non-vacuity on empty grants + unauthorized shared library.
    let empty_state = RtosGlobalState {
        mmio_grants: &[],
        ..good_state
    };
    assert!(audit_rtos_invariants(&empty_state) == Err(AuditViolation::EmptyRelationFailClosed));
    let rogue_grants = [MmioGrant {
        compartment: b"net",
        device: b"revoker",
        base: 0x1000_0000,
        size: 0x1000,
    }];
    assert!(
        audit_rtos_invariants(&RtosGlobalState {
            mmio_grants: &rogue_grants,
            ..good_state
        }) == Err(AuditViolation::UnauthorizedMmioOwner)
    );
    assert!(
        audit_shared_library_imports(&[(b"untrusted", b"libshared", true)], &[b"net"])
            == Err(AuditViolation::UnauthorizedSharedLibraryAccess)
    );
    assert!(
        audit_shared_library_imports(&[], &[b"net"])
            == Err(AuditViolation::EmptyRelationFailClosed)
    );

    // QRY-008 / QRY-TST-005: structural matching across Itanium C++, Rust, and extern "C".
    assert!(structural_export_matches(b"do_it", b"do_it"));
    assert!(structural_export_matches(
        b"__export_hello_rust__Z5do_iti",
        b"do_it"
    ));
    assert!(structural_export_matches(
        b"_ZN10hello_rust5do_it17h1234567890abcdefE",
        b"do_it"
    ));
    assert!(structural_export_matches(
        b"_RNvCs123_10hello_rust5do_it",
        b"do_it"
    ));
    assert!(!structural_export_matches(b"_Z5otherv", b"do_it"));

    // QRY-TST-006: SealedObject ABI drift detection (field reorder / padding shift).
    let expected = SealedLayout {
        name: b"SockSeal",
        size: 24,
        align: 8,
        field_offsets: &[0, 8, 16],
    };
    let drifted = SealedLayout {
        name: b"SockSeal",
        size: 24,
        align: 8,
        field_offsets: &[0, 4, 16],
    };
    assert!(audit_sealed_object_abi(&expected, &expected) == Ok(()));
    assert!(
        audit_sealed_object_abi(&expected, &drifted) == Err(AuditViolation::SealedObjectAbiDrift)
    );

    // QRY-010 / QRY-TST-007: ELF vs facts SHA-256 cross-check + dynamic otype/register trace.
    let section_bytes = b"\x13\x00\x00\x00\x67\x80\x00\x00";
    let digest = sha256(section_bytes);
    assert!(verify_elf_against_facts_digest(section_bytes, &digest) == Ok(()));
    let tampered = b"\x13\x00\x00\x00\x00\x00\x00\x00";
    assert!(
        verify_elf_against_facts_digest(tampered, &digest)
            == Err(AuditViolation::ElfFactsDigestMismatch)
    );
    let good_trace = DynamicCapTrace {
        otype: 9,
        expected_otype: 9,
        sealed: true,
        perms: 0x03,
        forbidden_perms: 0x80,
        delegated_reg_mask: 0b0011,
        allowed_reg_mask: 0b0111,
    };
    assert!(verify_dynamic_trace(&good_trace) == Ok(()));
    let bad_trace = DynamicCapTrace {
        delegated_reg_mask: 0b1001,
        ..good_trace
    };
    assert!(verify_dynamic_trace(&bad_trace).is_err());

    // RUSTC-005 / RETRO-012: post-lift Safe Rust FFI unwind audit.
    let bad_ffi = b"#[no_mangle] pub extern \"C\" fn f(x: Option<u32>) -> u32 { x.unwrap() }";
    assert!(audit_rust_ffi_unwind(bad_ffi, false) == Err(AuditViolation::RustFfiUnwindRisk));
    assert!(audit_rust_ffi_unwind(bad_ffi, true) == Ok(()));

    // Task 2.6: Synthesized permission flags, low 3 sealing header sw-perm bits, MallocKey zeroing.
    use cap_policy::cheriot_audit::{
        NetworkStackPolicy, SealedSocketCap, SynthesizedPerms, audit_malloc_key_trailing_zeros,
        audit_network_stack_valid, audit_sealing_header_type, audit_synthesized_permissions,
    };
    let ro_allowed = SynthesizedPerms {
        permits_load: true,
        permits_store: false,
        permits_load_mutable: false,
        permits_load_store_capabilities: false,
    };
    let rw_escalated = SynthesizedPerms {
        permits_store: true,
        ..ro_allowed
    };
    assert!(audit_synthesized_permissions(ro_allowed, ro_allowed) == Ok(()));
    assert!(
        audit_synthesized_permissions(rw_escalated, ro_allowed)
            == Err(AuditViolation::InvalidSynthesizedPermissions)
    );
    assert!(audit_sealing_header_type(0x1001, 0x3) == Ok(()));
    assert!(
        audit_sealing_header_type(0x1004, 0x3) == Err(AuditViolation::InvalidSealingHeaderBits)
    );
    let mut mkey = [0u8; 20];
    mkey[0] = 0x10;
    assert!(audit_malloc_key_trailing_zeros(&mkey) == Ok(()));
    mkey[12] = 1;
    assert!(
        audit_malloc_key_trailing_zeros(&mkey)
            == Err(AuditViolation::NonZeroMallocKeyTrailingBytes)
    );

    // Task 2.8: data.network_stack.valid policy parity.
    let good_socks = [SealedSocketCap {
        owner_compartment: b"sntp_client",
        host: b"pool.ntp.org",
        port: 123,
        is_tcp: false,
        sealed: true,
    }];
    let good_net = NetworkStackPolicy {
        tcpip_owner: b"tcpip",
        firewall_owner: b"firewall",
        ethernet_mmio_owners: &[b"firewall"],
        sockets: &good_socks,
        allowed_ports: &[53, 123, 443],
    };
    assert!(audit_network_stack_valid(&good_net) == Ok(()));
    let rogue_net = NetworkStackPolicy {
        ethernet_mmio_owners: &[b"untrusted_app"],
        ..good_net
    };
    assert!(
        audit_network_stack_valid(&rogue_net) == Err(AuditViolation::NetworkStackPolicyViolation)
    );

    // OPT-017 / OPT-018 / OPT-019 / OPT-020 / OPT-021 / OPTC-005 / LD-005 / Task 2.7
    use cap_policy::cheriot_audit::{
        BinaryVendorCompartment, CapOptRewrite, CheriotCompartmentBudget, CheriotLibcallAudit,
        StackBoundsSite, TargetTier, audit_binary_vendor_compartment_sbom, audit_build_flag_policy,
        audit_cap_opt_rewrite, audit_cheriot_relaxation_and_libcalls, audit_stack_bounds_elision,
    };

    // 1. Target-tiered build flag & OpenSSF hardening policy (OPT-017, OPT-020, OPT-021)
    assert!(
        audit_build_flag_policy(
            TargetTier::StandardRiscv,
            &[
                b"-O2",
                b"-ftrivial-auto-var-init=zero",
                b"-fstack-protector-strong"
            ],
            true,
        ) == Ok(())
    );
    assert!(
        audit_build_flag_policy(
            TargetTier::RiscvY,
            &[b"-O2", b"-ftrivial-auto-var-init=zero", b"--icf=safe"],
            true,
        ) == Ok(())
    );
    assert!(
        audit_build_flag_policy(
            TargetTier::Cheriot,
            &[
                b"-Oz",
                b"-ftrivial-auto-var-init=zero",
                b"-fstack-protector-strong"
            ],
            true,
        ) == Err(AuditViolation::HardeningProfileMismatch)
    );
    for bad_flag in [
        b"-Ofast" as &[u8],
        b"-ffast-math",
        b"-march=native",
        b"--icf=all",
        b"--crel",
    ] {
        assert!(
            audit_build_flag_policy(TargetTier::StandardRiscv, &[bad_flag], false)
                == Err(AuditViolation::ProhibitedOptOrBinaryFlag)
        );
    }
    assert!(
        audit_build_flag_policy(TargetTier::RiscvY, &[b"--bolt"], false)
            == Err(AuditViolation::ProhibitedOptOrBinaryFlag)
    );
    assert!(
        audit_build_flag_policy(TargetTier::Cheriot, &[b"--propeller"], false)
            == Err(AuditViolation::ProhibitedOptOrBinaryFlag)
    );

    // 2. Non-integral capability provenance, CLEN copies, & superopt monotonicity (OPTC-005, OPT-018)
    let good_rw = CapOptRewrite {
        synthesizes_inttoptr: false,
        mixes_allocation_provenance: false,
        copy_width_bytes: 16,
        is_capability_copy: true,
        before_base: 0x1000,
        before_top: 0x1100,
        before_perms: 0x0f,
        after_base: 0x1010,
        after_top: 0x1080,
        after_perms: 0x07,
        after_tag_preserved: true,
    };
    assert!(audit_cap_opt_rewrite(TargetTier::RiscvY, &good_rw) == Ok(()));
    assert!(
        audit_cap_opt_rewrite(
            TargetTier::RiscvY,
            &CapOptRewrite {
                copy_width_bytes: 8,
                ..good_rw
            },
        ) == Err(AuditViolation::CapabilityProvenanceViolation)
    );
    assert!(
        audit_cap_opt_rewrite(
            TargetTier::RiscvY,
            &CapOptRewrite {
                after_top: 0x1200,
                ..good_rw
            },
        ) == Err(AuditViolation::SuperoptMetadataWeakened)
    );

    // 3. Static stack-bounds elision & Mon CHERI init-safety guard (OPT-019)
    assert!(
        audit_stack_bounds_elision(&StackBoundsSite {
            escapes: false,
            dynamic_index: false,
            subobject_safe_field_addr: false,
            write_before_read: true,
            entry_block_dominates_init: true,
            bounds_elided: true,
        }) == Ok(())
    );
    assert!(
        audit_stack_bounds_elision(&StackBoundsSite {
            escapes: false,
            dynamic_index: false,
            subobject_safe_field_addr: false,
            write_before_read: true,
            entry_block_dominates_init: false,
            bounds_elided: true,
        }) == Err(AuditViolation::UnsafeBoundsElision)
    );

    // 4. CHERIoT <=4 KiB CGP, <=64 KiB export displacement, & libcall purity (LD-005)
    let good_comps = [CheriotCompartmentBudget {
        name: b"crypto",
        mutable_globals_bytes: 2048,
        cgp_waived: false,
        max_export_displacement: 4096,
    }];
    let good_libs = [CheriotLibcallAudit {
        name: b"freestanding_memcpy",
        mutable_globals_bytes: 0,
        bypasses_switcher: true,
    }];
    assert!(audit_cheriot_relaxation_and_libcalls(&good_comps, &good_libs) == Ok(()));
    let over_cgp = [CheriotCompartmentBudget {
        mutable_globals_bytes: 4097,
        ..good_comps[0]
    }];
    assert!(
        audit_cheriot_relaxation_and_libcalls(&over_cgp, &good_libs)
            == Err(AuditViolation::CheriotBudgetExceeded)
    );
    let impure_lib = [CheriotLibcallAudit {
        mutable_globals_bytes: 8,
        ..good_libs[0]
    }];
    assert!(
        audit_cheriot_relaxation_and_libcalls(&good_comps, &impure_lib)
            == Err(AuditViolation::SharedLibMutableGlobalOrSwitcher)
    );

    // 5. Binary-only third-party vendor compartment ELF SBOM sandboxing (Task 2.7)
    let vendor_bytes = b"\x7fELFvendor-compartment-binary-only-payload";
    let sbom_digest = sha256(vendor_bytes);
    let vendor_ok = BinaryVendorCompartment {
        name: b"vendor_codec",
        pre_link_elf_section: vendor_bytes,
        post_link_elf_section: vendor_bytes,
        expected_sbom_sha256: sbom_digest,
        allowed_exports: &[b"decode_frame"],
        actual_exports: &[b"__export_vendor_codec__Z12decode_framePvh"],
        mmio_grants: &[],
    };
    assert!(audit_binary_vendor_compartment_sbom(&vendor_ok) == Ok(()));
    let vendor_tampered = BinaryVendorCompartment {
        post_link_elf_section: b"\x7fELFtampered-binary-payload",
        ..vendor_ok
    };
    assert!(
        audit_binary_vendor_compartment_sbom(&vendor_tampered)
            == Err(AuditViolation::BinaryVendorSbomViolation)
    );

    // 6. Four-constraint RetrofitProfile policy check (RETRO-015)
    use cap_policy::cheriot_audit::{RetrofitPolicyProfile, audit_retrofit_profile};
    let good_retro = RetrofitPolicyProfile {
        abi_stable: true,
        allow_runtime_traps: true,
        allow_signature_rewrites: false,
        is_sound_mode: true,
        assumes_iso_cpp_safety_profiles: false,
        claims_soundness_from_bug_finder: false,
    };
    assert!(audit_retrofit_profile(&good_retro) == Ok(()));
    assert!(
        audit_retrofit_profile(&RetrofitPolicyProfile {
            assumes_iso_cpp_safety_profiles: true,
            ..good_retro
        }) == Err(AuditViolation::InvalidRetrofitProfile)
    );
    assert!(
        audit_retrofit_profile(&RetrofitPolicyProfile {
            is_sound_mode: false,
            claims_soundness_from_bug_finder: true,
            ..good_retro
        }) == Err(AuditViolation::InvalidRetrofitProfile)
    );
}
