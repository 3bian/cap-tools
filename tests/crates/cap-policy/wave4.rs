// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;
use std::path::PathBuf;

use cap_policy::cheriot_audit::{AuditViolation, audit_compartment_needs};

use crate::{cap, combined, scratch};

#[test]
fn compartment_needs_exceeding_grant_fails_strict_and_allowed_passes() {
    // Programmatic CHERIoT audit helper test.
    assert!(audit_compartment_needs(&[b":net", b":log"], &[b":net", b":log", b":clock"]).is_ok());
    assert!(
        audit_compartment_needs(&[b":net", b":fs"], &[b":net"])
            == Err(AuditViolation::UnauthorizedMmioOwner)
    );
    assert!(
        audit_compartment_needs(&[b":net"], &[]) == Err(AuditViolation::UnauthorizedMmioOwner)
    );

    let dir = scratch("policy-needs");
    let rules = dir.join("grants.lisp");
    fs::write(&rules, b"(grant-compartment net [:socket :log])\n").unwrap();

    // Clean compartment function requesting only granted capabilities passes under `--strict`.
    let good = dir.join("net_ok.lisp");
    fs::write(
        &good,
        br#"(ns net {:compartment net})
(defn handle {:needs [:socket :log]} [x u32] u32 x)
"#,
    )
    .unwrap();
    let r_ok = cap(
        &dir,
        &[
            "--strict",
            "--rules",
            rules.to_str().unwrap(),
            good.to_str().unwrap(),
        ],
    );
    assert!(
        r_ok.status.success(),
        "allowed :needs must pass --strict:\n{}",
        combined(&r_ok)
    );

    // Undeclared host capability `:fs` fails non-zero under `--strict` with P010!
    let bad = dir.join("net_bad.lisp");
    fs::write(
        &bad,
        br#"(ns net {:compartment net})
(defn sneaky {:needs [:socket :fs]} [x u32] u32 x)
"#,
    )
    .unwrap();
    let r_bad = cap(
        &dir,
        &[
            "--strict",
            "--rules",
            rules.to_str().unwrap(),
            bad.to_str().unwrap(),
        ],
    );
    let out_bad = combined(&r_bad);
    assert!(
        !r_bad.status.success(),
        "undeclared :needs must fail --strict:\n{out_bad}"
    );
    assert!(out_bad.contains("P010"), "{out_bad}");
    assert!(out_bad.contains(":fs"), "{out_bad}");
}

#[test]
fn specs_vs_proofs_separation_and_unlinked_module_audit() {
    let dir = scratch("policy-specs-proofs");
    let specs_dir = dir.join("specs");
    let proofs_dir = dir.join("proofs");
    fs::create_dir_all(&specs_dir).unwrap();
    fs::create_dir_all(&proofs_dir).unwrap();

    let proof_mod = proofs_dir.join("lemmas.lisp");
    fs::write(
        &proof_mod,
        b"(ns proofs.lemmas)\n(defn helper [x u32] u32 x)\n",
    )
    .unwrap();

    let bad_spec = specs_dir.join("api.lisp");
    fs::write(
        &bad_spec,
        b"(ns specs.api)\n(import proofs.lemmas)\n(defn spec_fn [x u32] u32 x)\n",
    )
    .unwrap();

    let unlinked = dir.join("shadow_unlinked.lisp");
    fs::write(&unlinked, b"(ns shadow)\n(defn skipped [x u32] u32 x)\n").unwrap();

    // 1. Spec importing proof-internal module MUST fail with P012!
    let r_sep = cap(
        &dir,
        &[
            "--strict",
            "--specs-dir",
            specs_dir.to_str().unwrap(),
            "--proofs-dir",
            proofs_dir.to_str().unwrap(),
            bad_spec.to_str().unwrap(),
            proof_mod.to_str().unwrap(),
        ],
    );
    let out_sep = combined(&r_sep);
    assert!(
        !r_sep.status.success(),
        "spec importing proofs/ must fail:\n{out_sep}"
    );
    assert!(out_sep.contains("P012"), "{out_sep}");
    assert!(out_sep.contains("proofs.lemmas"), "{out_sep}");

    // 2. Unlinked module omitted from `--linked` MUST fail with P007!
    let clean_spec = specs_dir.join("clean.lisp");
    fs::write(&clean_spec, b"(ns specs.clean)\n(defn ok [x u32] u32 x)\n").unwrap();
    let r_unlinked = cap(
        &dir,
        &[
            "--strict",
            "--linked",
            clean_spec.to_str().unwrap(),
            clean_spec.to_str().unwrap(),
            unlinked.to_str().unwrap(),
        ],
    );
    let out_un = combined(&r_unlinked);
    assert!(
        !r_unlinked.status.success(),
        "unlinked module must fail --strict:\n{out_un}"
    );
    assert!(out_un.contains("P007"), "{out_un}");
    assert!(out_un.contains("shadow_unlinked.lisp"), "{out_un}");
}

#[test]
fn verified_asm_refines_exempts_p005_while_unrefined_asm_still_flagged() {
    let dir = scratch("policy-asm-refine");
    let src = dir.join("ll.lisp");
    let cert = dir.join("ll.proof.lisp");
    fs::write(
        &src,
        br#"(ns ll)
(asm-fn fast_add {:pre [(>= x 0)], :spec (+ x y)} [x y] [0x00b50533 0x00008067])
(defn raw_asm [x u32] u32 (asm "nop"))
"#,
    )
    .unwrap();
    fs::write(
        &cert,
        b"(asm-refines :isa rv64imc :symbol fast_add :code [0x00b50533 0x00008067] :params [x y] :pre [(>= x 0)] :spec (+ x y) :proofs [(refl)])\n",
    )
    .unwrap();

    let r = cap(&dir, &["--strict", src.to_str().unwrap(), cert.to_str().unwrap()]);
    let out = combined(&r);
    assert!(!r.status.success(), "unrefined raw_asm must still fail:\n{out}");
    assert!(out.contains("P005") && out.contains("raw_asm"), "{out}");
    assert!(
        !out.contains("fast_add"),
        "verified asm-fn with (asm-refines ...) must NOT trigger P005:\n{out}"
    );
}

#[test]
fn threat_model_exists_documents_tcb_and_has_zero_misc_refs() {
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    root.pop();
    root.pop();
    let tm = fs::read_to_string(root.join("THREAT_MODEL.md")).expect("THREAT_MODEL.md must exist");
    assert!(tm.contains("cap-kernel"), "must document cap-kernel TCB");
    assert!(tm.contains("cap-common-elf"), "must document TCB crates");
    assert!(tm.contains("cap-common-riscv"), "must document TCB crates");
    assert!(tm.contains(".verdict.axioms"), "must document verdict ledger");
    let forbidden = concat!(".", "misc");
    assert!(!tm.contains(forbidden), "THREAT_MODEL.md must never reference internal scratch dir");
}

#[test]
fn sbom_sha256_pin_and_caps_budget_policy_audit() {
    let dir = scratch("policy-sbom");
    let dep = dir.join("dep.lisp");
    let dep_bytes = b"(ns dep)\n(defn f [x u32] u32 x)\n";
    fs::write(&dep, dep_bytes).unwrap();
    let mut dep_hex = [0u8; 64];
    cap_kernel::inspect::sha256_hex(dep_bytes, &mut dep_hex);
    let dep_sha = std::str::from_utf8(&dep_hex).unwrap();

    // 1. Clean SBOM with matching SHA-256 and caps within budget passes --strict.
    let good_sbom = dir.join("good.sbom.lisp");
    fs::write(
        &good_sbom,
        format!(
            r#"(sbom
  {{:version 1
    :project "demo"
    :caps [:uart :pure]
    :packages [{{:name "dep", :path "{}", :sha256 "{dep_sha}", :caps [:pure]}}]
    :compartments [{{:name "app", :kind :compartment, :caps [:uart]}}]
    :units []}})
"#,
            dep.to_str().unwrap()
        ),
    )
    .unwrap();
    let r_ok = cap(&dir, &["--strict", good_sbom.to_str().unwrap()]);
    assert!(
        r_ok.status.success(),
        "valid SBOM must pass --strict:\n{}",
        combined(&r_ok)
    );

    // 2. Tampered dependency file fails --strict with P012!
    fs::write(&dep, b"(ns dep)\n;; tampered\n").unwrap();
    let r_tamper = cap(&dir, &["--strict", good_sbom.to_str().unwrap()]);
    let out_tamper = combined(&r_tamper);
    assert!(
        !r_tamper.status.success(),
        "tampered SBOM package must fail --strict:\n{out_tamper}"
    );
    assert!(out_tamper.contains("P012"), "{out_tamper}");

    // 3. Over-broad capability exceeding SBOM budget fails --strict with P010!
    fs::write(&dep, dep_bytes).unwrap();
    let bad_caps_sbom = dir.join("bad_caps.sbom.lisp");
    fs::write(
        &bad_caps_sbom,
        format!(
            r#"(sbom
  {{:version 1
    :project "demo"
    :caps [:uart :pure]
    :packages [{{:name "dep", :path "{}", :sha256 "{dep_sha}", :caps [:fs]}}]
    :compartments [{{:name "app", :kind :compartment, :caps [:unrestricted]}}]
    :units []}})
"#,
            dep.to_str().unwrap()
        ),
    )
    .unwrap();
    let r_caps = cap(&dir, &["--strict", bad_caps_sbom.to_str().unwrap()]);
    let out_caps = combined(&r_caps);
    assert!(
        !r_caps.status.success(),
        "over-broad SBOM :caps must fail --strict:\n{out_caps}"
    );
    assert!(out_caps.contains("P010"), "{out_caps}");
}

#[test]
fn manifest_stage5_policy_strict_gate() {
    let dir = scratch("policy-manifest");
    let man = dir.join("app.build.lisp");
    let facts = dir.join("app.facts");
    fs::write(&man, "(build-manifest {:version 1 :output \"app\" :units []})\n").unwrap();

    // 1. Clean manifest (only init-only/unreachable unsafe regions) passes --strict.
    fs::write(
        &facts,
        r#"(facts unsafe_region [0 10 "init_boot" spatial])
(facts reachability_tier [0 10 "init_boot" init-only])
"#,
    )
    .unwrap();
    let r_clean = cap(&dir, &["--strict", "--manifest", man.to_str().unwrap()]);
    assert!(
        r_clean.status.success(),
        "init-only unsafe_region must not fail --strict:\n{}",
        combined(&r_clean)
    );

    // 2. Unwaived attack-surface unsafe_region fails --strict with P004.
    fs::write(
        &facts,
        r#"(facts unsafe_region [0 10 "handle_pkt" spatial])
(facts reachability_tier [0 10 "handle_pkt" attack-surface])
"#,
    )
    .unwrap();
    let r_surface = cap(&dir, &["--strict", "--manifest", man.to_str().unwrap()]);
    let out_surface = combined(&r_surface);
    assert!(
        !r_surface.status.success(),
        "unwaived attack-surface unsafe_region must fail --strict:\n{out_surface}"
    );
    assert!(out_surface.contains("P004"), "{out_surface}");

    // 3. Explicitly waived (--allow P004) or hardware-cheri backed passes --strict.
    let r_waived = cap(
        &dir,
        &["--strict", "--allow", "P004", "--manifest", man.to_str().unwrap()],
    );
    assert!(
        r_waived.status.success(),
        "waived attack-surface site must pass --strict:\n{}",
        combined(&r_waived)
    );
    fs::write(
        &facts,
        r#"(facts unsafe_region [0 10 "handle_pkt" spatial])
(facts reachability_tier [0 10 "handle_pkt" attack-surface])
(facts enforced_by [0 10 "handle_pkt" spatial hardware-cheri])
"#,
    )
    .unwrap();
    let r_cheri = cap(&dir, &["--strict", "--manifest", man.to_str().unwrap()]);
    assert!(
        r_cheri.status.success(),
        "hardware-cheri backed attack-surface site must pass --strict:\n{}",
        combined(&r_cheri)
    );

    // 4. Cross-TU X001/X002 violation always fails even without --strict.
    fs::write(
        &facts,
        "(facts verdict [0 5 \"main\" temporal violation used-after-free])\n",
    )
    .unwrap();
    let r_viol = cap(&dir, &["--manifest", man.to_str().unwrap()]);
    let out_viol = combined(&r_viol);
    assert!(
        !r_viol.status.success(),
        "cross-TU violation must fail cap-policy --manifest:\n{out_viol}"
    );
    assert!(out_viol.contains("used-after-free"), "{out_viol}");
}
