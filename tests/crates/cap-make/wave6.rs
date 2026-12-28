// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;

use cap_make::sbom::Sha256;

use crate::{run, scratch, write};

static SIBLINGS: Once = Once::new();

fn build_siblings() {
    SIBLINGS.call_once(|| {
        let status = Command::new(env!("CARGO"))
            .args([
                "build",
                "-q",
                "-p",
                "cap-lang-cc",
                "-p",
                "cap-lang-rustc",
                "-p",
                "cap-opt",
                "-p",
                "cap-lisp",
                "-p",
                "cap-as",
                "-p",
                "cap-ld",
                "-p",
                "cap-infer",
                "-p",
                "cap-policy",
                "-p",
                "cap-prove",
                "-p",
                "cap-kernel",
            ])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(status.success(), "building sibling CAP tools failed");
    });
}

fn bin_dir() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_cap-make"))
        .parent()
        .unwrap()
        .to_path_buf()
}

fn sha256_hex_bytes(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    let d = h.finish();
    let mut s = String::with_capacity(64);
    for b in d {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

#[test]
fn make_cache_dir_warm_hit_prune_no_cache_and_stateless_default() {
    build_siblings();
    let dir = scratch("wave6-cache");
    write(
        &dir,
        &[
            (
                "app.lisp",
                "(ns app)\n(defn _start [] i32 (return 42))\n(defn main [] i32 (return 42))\n",
            ),
            (
                "project.lisp",
                r#"
(project cache_demo
  {:target "rv64imac"
   :output :elf
   :mode :debug})

(compartment app {:sources ["app.lisp"]})

(firmware cache_demo
  {:compartments [app]})
"#,
            ),
        ],
    );

    // 1. Stateless default (no --cache-dir): builds cleanly, emits SBOM, creates no cache dir.
    let build1 = dir.join("b1");
    let (rc1, _out1, err1) = run(
        &dir,
        &[
            "build",
            "project.lisp",
            "--build-dir",
            build1.to_str().unwrap(),
        ],
    );
    assert_eq!(rc1, 0, "default build failed:\n{err1}");
    let elf1 = build1.join("cache_demo.elf");
    let sbom1 = build1.join("cache_demo.elf.sbom.lisp");
    assert!(elf1.exists(), "expected ELF output at {}", elf1.display());
    assert!(sbom1.exists(), "expected automatic SBOM at {}", sbom1.display());
    assert!(!dir.join(".cap-cache").exists(), "stateless default must not create hidden cache");

    // 2. Opt-in --cache-dir populates cache and gives warm hit in a fresh build directory.
    let cache_dir = dir.join("cache");
    let build2 = dir.join("b2");
    let (rc2, _out2, err2) = run(
        &dir,
        &[
            "build",
            "project.lisp",
            "--build-dir",
            build2.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
        ],
    );
    assert_eq!(rc2, 0, "cold cached build failed:\n{err2}");

    let (rc_info, out_info, err_info) = run(&dir, &["cache", "info", cache_dir.to_str().unwrap()]);
    assert_eq!(rc_info, 0, "cache info failed:\n{err_info}");
    assert!(
        out_info.contains("entries") && !out_info.contains("(0 entries"),
        "expected populated cache entries:\n{out_info}"
    );

    let build3 = dir.join("b3");
    let (rc3, _out3, err3) = run(
        &dir,
        &[
            "build",
            "project.lisp",
            "--build-dir",
            build3.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
            "--verbose",
        ],
    );
    assert_eq!(rc3, 0, "warm cached build failed:\n{err3}");
    assert!(
        err3.contains("Cached"),
        "expected warm cache hits in fresh build dir:\n{err3}"
    );
    assert_eq!(
        fs::read(&elf1).unwrap(),
        fs::read(build3.join("cache_demo.elf")).unwrap(),
        "cached build must produce byte-identical ELF"
    );

    // 3. --no-cache bypasses both local record.lisp and --cache-dir.
    let (rc4, _out4, err4) = run(
        &dir,
        &[
            "build",
            "project.lisp",
            "--build-dir",
            build3.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
            "--no-cache",
            "--verbose",
        ],
    );
    assert_eq!(rc4, 0, "--no-cache build failed:\n{err4}");
    assert!(
        err4.contains("(--no-cache)") && !err4.contains("Cached") && !err4.contains("Fresh"),
        "--no-cache must force full rebuild:\n{err4}"
    );

    // 4. cache prune empties cache cleanly.
    let (rc_prune, _out_p, err_p) = run(&dir, &["cache", "prune", cache_dir.to_str().unwrap()]);
    assert_eq!(rc_prune, 0, "cache prune failed:\n{err_p}");
    let (rc_info2, out_info2, _) = run(&dir, &["cache", "info", cache_dir.to_str().unwrap()]);
    assert_eq!(rc_info2, 0);
    assert!(out_info2.contains("(0 entries"), "expected 0 entries after prune:\n{out_info2}");

    // 5. Single-file driver supports --no-cache cleanly.
    write(&dir, &[("drv.lisp", "(ns drv)\n(defn main [] i32 (return 0))\n")]);
    let drv_out = dir.join("drv.elf");
    let drv_build = dir.join("drv-build");
    let (rc_drv, _od, err_drv) = run(
        &dir,
        &[
            "build",
            "drv.lisp",
            "--target",
            "rv64imac",
            "--build-dir",
            drv_build.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
            "--no-cache",
            "-o",
            drv_out.to_str().unwrap(),
        ],
    );
    assert_eq!(rc_drv, 0, "driver build --no-cache failed:\n{err_drv}");
    assert!(drv_out.exists());
}

#[test]
fn release_intra_compartment_cross_language_inline_from_compress_and_isolation() {
    build_siblings();
    let dir = scratch("wave6-lto-inline");
    write(
        &dir,
        &[
            (
                "helper.c",
                "int helper_add(int a, int b) { return a + b; }\n",
            ),
            (
                "caller.rs",
                "pub fn rust_inc(x: i32) -> i32 { x + 1 }\n",
            ),
            (
                "entry.lisp",
                "(ns alpha)\n(declare helper_add [a i32, b i32] i32)\n(declare rust_inc [x i32] i32)\n(defn _start [] i32 (return (helper_add (rust_inc 20) 21)))\n",
            ),
            (
                "secret.c",
                "int secret_key(int x) { return x ^ 0x55; }\n",
            ),
            (
                "project.lisp",
                r#"
(project cross_lang
  {:target "rv64imac"
   :output :elf
   :mode :release})

(compartment alpha {:sources ["helper.c" "caller.rs" "entry.lisp"]})
(compartment beta  {:sources ["secret.c"]})

(firmware cross_lang
  {:compartments [alpha beta]})
"#,
            ),
        ],
    );

    let bdir = dir.join("out");
    let (rc_plan, out_plan, err_plan) = run(
        &dir,
        &[
            "plan",
            "project.lisp",
            "--mode",
            "release",
            "--build-dir",
            bdir.to_str().unwrap(),
        ],
    );
    assert_eq!(rc_plan, 0, "plan failed:\n{err_plan}");

    // Verify `--inline-from` wires alpha's C <-> Base Rust siblings strictly within alpha,
    // NEVER leaking beta into alpha or alpha into beta!
    assert!(
        out_plan.contains("source-opt.alpha.caller.rs")
            && out_plan.contains("--inline-from")
            && out_plan.contains("alpha/helper.c.lisp"),
        "expected intra-compartment C -> Rust --inline-from in alpha:\n{out_plan}"
    );
    assert!(
        out_plan.contains("--compress"),
        "expected --compress for rv64imac in :release mode:\n{out_plan}"
    );
    // Split plan by operation forms and verify beta's source-opt never mentions alpha!
    for section in out_plan.split("(operation ") {
        if section.contains("source-opt.beta.secret.c") {
            assert!(
                !section.contains("--inline-from") && !section.contains("alpha"),
                "beta compartment must NOT receive --inline-from from alpha:\n{section}"
            );
        }
        if section.contains("source-opt.alpha.") {
            assert!(
                !section.contains("beta/secret"),
                "alpha compartment must NOT receive --inline-from from beta:\n{section}"
            );
        }
    }

    // Build --emit-lisp in release mode and verify optimized LISP passes cap-prove validate-opt
    // + standalone cap-kernel with :axioms 0!
    let (rc_build, _ob, err_build) = run(
        &dir,
        &[
            "build",
            "project.lisp",
            "--mode",
            "release",
            "--emit-lisp",
            "--build-dir",
            bdir.to_str().unwrap(),
        ],
    );
    assert_eq!(rc_build, 0, "release emit-lisp build failed:\n{err_build}");

    let before = bdir.join("alpha/helper.c.lisp");
    let after = bdir.join("alpha/helper.c.opt.lisp");
    assert!(before.exists() && after.exists(), "expected alpha helper.c source & opt lisp");

    let cert = bdir.join("helper.validate.proof.lisp");
    let prove_out = Command::new(bin_dir().join("cap-prove"))
        .args([
            "validate-opt",
            "--emit-proofs",
            cert.to_str().unwrap(),
            before.to_str().unwrap(),
            after.to_str().unwrap(),
        ])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(
        prove_out.status.success(),
        "cap-prove validate-opt failed:\n{}{}",
        String::from_utf8_lossy(&prove_out.stdout),
        String::from_utf8_lossy(&prove_out.stderr)
    );
    let kernel_out = Command::new(bin_dir().join("cap-kernel"))
        .args([cert.to_str().unwrap()])
        .current_dir(&dir)
        .output()
        .unwrap();
    let ktxt = format!(
        "{}{}",
        String::from_utf8_lossy(&kernel_out.stdout),
        String::from_utf8_lossy(&kernel_out.stderr)
    );
    assert!(kernel_out.status.success(), "cap-kernel failed:\n{ktxt}");
    assert!(ktxt.contains(":axioms 0"), "expected zero axioms:\n{ktxt}");
}

#[test]
fn dependencies_sha256_pins_caps_budget_and_sbom_emission() {
    build_siblings();
    let dir = scratch("wave6-sbom-deps");
    let dep_bytes = b"(ns dep_crypto)\n(defn xor_tag [x i32] i32 (return x))\n";
    let dep_sha = sha256_hex_bytes(dep_bytes);

    write(
        &dir,
        &[
            ("deps/crypto.lisp", std::str::from_utf8(dep_bytes).unwrap()),
            ("app.lisp", "(ns app)\n(defn _start [] i32 (return 0))\n"),
            (
                "project.lisp",
                &format!(
                    r#"
(project pinned_demo
  {{:target "rv64imac"
    :output :elf
    :mode :debug
    :caps [:uart :pure]
    :dependencies [{{:name "crypto"
                     :path "deps/crypto.lisp"
                     :sha256 "{dep_sha}"
                     :caps [:pure]}}]}})

(compartment app
  {{:sources ["app.lisp"]
    :caps [:uart]}})

(firmware pinned_demo
  {{:compartments [app]}})
"#
                ),
            ),
        ],
    );

    let bdir = dir.join("build");
    let (rc_ok, _o, err_ok) = run(
        &dir,
        &[
            "build",
            "project.lisp",
            "--build-dir",
            bdir.to_str().unwrap(),
        ],
    );
    assert_eq!(rc_ok, 0, "valid pinned build failed:\n{err_ok}");

    let sbom_path = bdir.join("pinned_demo.elf.sbom.lisp");
    let sbom = fs::read_to_string(&sbom_path).expect("SBOM must be emitted automatically");
    assert!(sbom.starts_with("(sbom"), "{sbom}");
    assert!(sbom.contains(":project \"pinned_demo\""), "{sbom}");
    assert!(sbom.contains(&dep_sha), "SBOM must record pinned dep SHA-256:\n{sbom}");
    assert!(sbom.contains(":caps [:uart :pure]"), "{sbom}");
    assert!(sbom.contains(":compartments"), "{sbom}");
    assert!(sbom.contains(":units"), "{sbom}");

    // Tamper 1 byte of pinned dependency -> MUST fail non-zero with B005 SHA-256 mismatch!
    fs::write(dir.join("deps/crypto.lisp"), b"(ns dep_crypto)\n;; tampered\n").unwrap();
    let (rc_tamper, _ot, err_tamper) = run(&dir, &["check", "project.lisp"]);
    assert_ne!(rc_tamper, 0, "tampered dependency MUST fail");
    assert!(
        err_tamper.contains("B005") && err_tamper.contains("SHA-256 mismatch"),
        "expected B005 SHA-256 mismatch:\n{err_tamper}"
    );

    // Restore valid dep, test over-broad `:caps` failure -> MUST fail non-zero with B005!
    fs::write(dir.join("deps/crypto.lisp"), dep_bytes).unwrap();
    write(
        &dir,
        &[(
            "bad_caps.lisp",
            &format!(
                r#"
(project bad_caps
  {{:target "rv64imac"
    :output :elf
    :caps [:uart]
    :dependencies [{{:name "crypto"
                     :path "deps/crypto.lisp"
                     :sha256 "{dep_sha}"
                     :caps [:fs]}}]}})

(compartment app {{:sources ["app.lisp"] :caps [:uart]}})
(firmware bad_caps {{:compartments [app]}})
"#
            ),
        )],
    );
    let (rc_caps, _oc, err_caps) = run(&dir, &["check", "bad_caps.lisp"]);
    assert_ne!(rc_caps, 0, "over-broad :caps exceeding project budget MUST fail");
    assert!(err_caps.contains("B005"), "expected B005 capability violation:\n{err_caps}");
}

#[test]
fn audit_command_runs_stage5_manifest_infer_and_policy() {
    build_siblings();
    let dir = scratch("wave6-audit");
    write(
        &dir,
        &[
            (
                "callee.c",
                "int read_first(const int *p) { return p[0]; }\n",
            ),
            (
                "caller.c",
                "extern int read_first(const int *p);\nint _start(void) { int a[2] = {1, 2}; return read_first(a); }\n",
            ),
            (
                "project.lisp",
                r#"
(project audit_demo
  {:target "rv64imac"
   :output :elf
   :mode :release
   :ignore [:spatial :temporal]})

(compartment app {:sources ["callee.c" "caller.c"]})
(firmware audit_demo {:compartments [app]})
"#,
            ),
        ],
    );

    // 1. Default `plan`/`build` defers unproven per-file W035/W036 warnings to Stage 5 whole-tree audit.
    let bdir = dir.join("out");
    let (rc_plan, out_plan, err_plan) =
        run(&dir, &["plan", "project.lisp", "--build-dir", bdir.to_str().unwrap()]);
    assert_eq!(rc_plan, 0, "{err_plan}");
    assert!(
        out_plan.contains("--defer-cross-tu-warnings"),
        "default cap-make plan/build must defer per-file unproven W035/W036 to whole-tree audit:\n{out_plan}"
    );

    // 2. Explicit `--defer-cross-tu-warnings` remains accepted and forwarded to cap-lang-cc.
    let (rc_plan2, out_plan2, err_plan2) = run(
        &dir,
        &[
            "plan",
            "project.lisp",
            "--build-dir",
            bdir.to_str().unwrap(),
            "--defer-cross-tu-warnings",
        ],
    );
    assert_eq!(rc_plan2, 0, "{err_plan2}");
    assert!(
        out_plan2.contains("--defer-cross-tu-warnings"),
        "opt-in --defer-cross-tu-warnings must be passed to cap-lang-cc:\n{out_plan2}"
    );

    // 3. `cap-make audit --strict` builds + runs Stage 5 cap-infer --manifest + cap-policy --manifest --strict.
    let (rc_audit, out_audit, err_audit) = run(
        &dir,
        &[
            "audit",
            "project.lisp",
            "--build-dir",
            bdir.to_str().unwrap(),
            "--strict",
        ],
    );
    assert_eq!(
        rc_audit, 0,
        "cap-make audit --strict failed:\nstdout:\n{out_audit}\nstderr:\n{err_audit}"
    );
    assert!(out_audit.contains("Whole-tree audit"), "{out_audit}");
    assert!(bdir.join("audit_demo.elf.build.lisp").is_file());
    assert!(bdir.join("audit_demo.elf.facts").is_file());
}
