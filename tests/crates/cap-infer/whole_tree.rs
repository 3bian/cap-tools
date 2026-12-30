// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::Path;
use std::process::{Command, Output};

use crate::*;

fn run_infer_cli(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cap-infer"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

fn as_str(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn whole_tree_safe_cross_tu_callee_clears_stage1_warning() {
    let dir = scratch_dir("wt-safe-callee");
    write(
        &dir,
        "callee.lisp",
        r#"(ns callee {:language :c})
(defn read_first [p (ptr i32)] i32
  (return (index p 0)))
(defn sum_buf [p (ptr i32), n i32] i32
  (let [s 0, i 0]
    (while (lt i n)
      (set! s (add.wrap s (index p i)))
      (set! i (add.wrap i 1)))
    (return s)))
"#,
    );
    write(
        &dir,
        "caller.lisp",
        r#"(ns caller {:language :c})
(declare c/read_first [p (ptr i32)] i32)
(declare c/sum_buf [p (ptr i32), n i32] i32)
(defn _start [] i32
  (let [a (the (array i32 4) 0)]
    (unsafe {:ignore :spatial, :safety "imported with --ignore-spatial: how much of `a` `c/read_first` reads or writes is not known"}
      (c/read_first a))
    (unsafe {:ignore [:spatial :temporal], :safety "imported with --ignore-temporal and --ignore-spatial: how much of `a` `c/sum_buf` reads or writes is not known"}
      (c/sum_buf a 4))
    (return 0)))
"#,
    );
    write(
        &dir,
        "app.build.lisp",
        r#"(build-manifest
  {:version 1
   :output "app"
   :entry "_start"
   :bits 64
   :units
   [{:object "caller.o" :source-lisp "caller.lisp"}
    {:object "callee.o" :source-lisp "callee.lisp"}]})
"#,
    );

    let out = run_infer_cli(
        &dir,
        &["--color", "never", "--manifest", "app.build.lisp", "--strict-cross-tu"],
    );
    let stdout = as_str(&out.stdout);
    let stderr = as_str(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(stdout.contains("2 -> 0 (2 resolved)"), "{stdout}");
    assert!(stdout.contains("0 X001, 0 X002"), "{stdout}");
    assert!(dir.join("app.facts").is_file(), "default app.facts must be written");
    let facts = std::fs::read_to_string(dir.join("app.facts")).unwrap();
    assert!(facts.contains("(facts reachability_tier"), "{facts}");
    assert!(
        !facts.contains("(facts unsafe_region"),
        "resolved sites must not remain in unsafe_region:\n{facts}"
    );
}

#[test]
fn whole_tree_cross_tu_uaf_catches_x001_and_cross_tu_oob_catches_x002() {
    let dir = scratch_dir("wt-uaf-oob");

    // 1. Multi-file cross-TU UAF: alloc.c -> drop.c -> use.c
    write(
        &dir,
        "alloc.lisp",
        r#"(ns alloc {:language :c})
(defn make_buf [] (ptr i32)
  (return (c/malloc 16)))
"#,
    );
    write(
        &dir,
        "drop.lisp",
        r#"(ns drop {:language :c})
(defn drop_buf [p (ptr i32)] unit
  (c/free p))
"#,
    );
    write(
        &dir,
        "use.lisp",
        r#"(ns use {:language :c})
(defn read_buf [p (ptr i32)] i32
  (return (index p 0)))
"#,
    );
    write(
        &dir,
        "main.lisp",
        r#"(ns main {:language :c})
(defn main [] i32
  (let [p (c/make_buf)]
    (c/drop_buf p)
    (return (c/read_buf p))))
"#,
    );
    write(
        &dir,
        "uaf.build.lisp",
        r#"(build-manifest
  {:version 1
   :output "uaf"
   :entry "main"
   :bits 64
   :units
   [{:object "alloc.o" :source-lisp "alloc.lisp"}
    {:object "drop.o" :source-lisp "drop.lisp"}
    {:object "use.o" :source-lisp "use.lisp"}
    {:object "main.o" :source-lisp "main.lisp"}]})
"#,
    );

    let r_uaf = run_infer_cli(&dir, &["--color", "never", "--manifest", "uaf.build.lisp"]);
    let out_uaf = as_str(&r_uaf.stdout);
    let err_uaf = as_str(&r_uaf.stderr);
    assert_eq!(r_uaf.status.code(), Some(1), "cross-TU UAF must fail:\n{out_uaf}\n{err_uaf}");
    assert!(err_uaf.contains("X001"), "expected X001:\n{err_uaf}");
    assert!(
        err_uaf.contains("make_buf") && err_uaf.contains("drop_buf") && err_uaf.contains("read_buf"),
        "X001 must name allocating, freeing, and use functions:\n{err_uaf}"
    );
    let uaf_facts = std::fs::read_to_string(dir.join("uaf.facts")).unwrap();
    assert!(
        uaf_facts.contains("violation") && uaf_facts.contains("used-after-free"),
        "{uaf_facts}"
    );

    // 2. Cross-TU OOB: callee accesses p[10], caller passes 2-element array
    write(
        &dir,
        "oob_callee.lisp",
        r#"(ns oob_callee {:language :c})
(defn read_tenth [p (ptr i32)] i32
  (return (index p 10)))
"#,
    );
    write(
        &dir,
        "oob_caller.lisp",
        r#"(ns oob_caller {:language :c})
(defn main [] i32
  (let [a (the (array i32 2) 0)]
    (return (c/read_tenth a))))
"#,
    );
    write(
        &dir,
        "oob.build.lisp",
        r#"(build-manifest
  {:version 1
   :output "oob"
   :entry "main"
   :bits 64
   :units
   [{:object "oob_callee.o" :source-lisp "oob_callee.lisp"}
    {:object "oob_caller.o" :source-lisp "oob_caller.lisp"}]})
"#,
    );
    let r_oob = run_infer_cli(&dir, &["--color", "never", "--manifest", "oob.build.lisp"]);
    let err_oob = as_str(&r_oob.stderr);
    assert_eq!(r_oob.status.code(), Some(1), "cross-TU OOB must fail:\n{err_oob}");
    assert!(err_oob.contains("X002"), "expected X002:\n{err_oob}");
}

#[test]
fn whole_tree_bounded_scale_reachability_tiers_and_callee_blame() {
    let dir = scratch_dir("wt-scale-tiers");
    let mut units = String::new();
    for i in 0..48 {
        let name = format!("u{i}.lisp");
        write(
            &dir,
            &name,
            &format!(
                "(ns u{i} {{:language :c}})\n(defn helper_{i} [p (ptr i32)] i32 (return (index p 0)))\n"
            ),
        );
        units.push_str(&format!("    {{:object \"u{i}.o\" :source-lisp \"{name}\"}}\n"));
    }
    write(
        &dir,
        "surface.lisp",
        r#"(ns surface {:language :c})
(defn handle_packet [p (ptr u8)] i32
  (unsafe {:ignore :spatial, :safety "imported with --ignore-spatial: how much of `p` `c/ext_parse` reads or writes is not known"}
    (c/ext_parse p))
  (return 0))
(defn init_boot [p (ptr u8)] i32
  (unsafe {:ignore :spatial, :safety "imported with --ignore-spatial: how much of `p` `c/ext_parse` reads or writes is not known"}
    (c/ext_parse p))
  (return 0))
(defn dead_code [p (ptr u8)] i32
  (unsafe {:ignore :spatial, :safety "imported with --ignore-spatial: how much of `p` `c/ext_dead` reads or writes is not known"}
    (c/ext_dead p))
  (return 0))
"#,
    );
    units.push_str("    {:object \"surface.o\" :source-lisp \"surface.lisp\"}\n");
    write(
        &dir,
        "scale.build.lisp",
        &format!(
            "(build-manifest\n  {{:version 1\n   :output \"scale\"\n   :entry \"init_boot\"\n   :bits 64\n   :units\n   [\n{units}   ]}})\n"
        ),
    );

    let r = run_infer_cli(
        &dir,
        &[
            "--color",
            "never",
            "--manifest",
            "scale.build.lisp",
            "--roots",
            "handle_packet",
            "--facts",
            "ranked.facts",
        ],
    );
    let stdout = as_str(&r.stdout);
    let stderr = as_str(&r.stderr);
    assert_eq!(r.status.code(), Some(0), "stdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(stdout.contains("units: 49"), "{stdout}");
    assert!(
        stdout.contains("tiers: attack-surface=1, init-only=1, unreachable=1"),
        "{stdout}"
    );
    assert!(stdout.contains("ext_parse (2 sites)"), "{stdout}");
    let facts = std::fs::read_to_string(dir.join("ranked.facts")).unwrap();
    assert!(facts.contains("\"handle_packet\" attack-surface"), "{facts}");
    assert!(facts.contains("\"init_boot\" init-only"), "{facts}");
    assert!(facts.contains("\"dead_code\" unreachable"), "{facts}");
    assert!(facts.contains("(facts callee_blame"), "{facts}");
    assert!(facts.contains("\"ext_parse\" 2 attack-surface"), "{facts}");
}

#[test]
fn whole_tree_foreign_so_stays_fail_closed_and_follows_cap_so_manifest() {
    let dir = scratch_dir("wt-shared-libs");
    write(
        &dir,
        "caplib.lisp",
        r#"(ns caplib {:language :c})
(defn cap_safe_read [p (ptr i32)] i32
  (return (index p 0)))
"#,
    );
    write(
        &dir,
        "libcap.so.build.lisp",
        r#"(build-manifest
  {:version 1
   :output "libcap.so"
   :bits 64
   :units
   [{:object "caplib.o" :source-lisp "caplib.lisp"}]})
"#,
    );
    write(
        &dir,
        "app.lisp",
        r#"(ns app {:language :c})
(defn _start [] i32
  (let [a (the (array i32 4) 0)]
    (unsafe {:ignore :spatial, :safety "imported with --ignore-spatial: how much of `a` `c/cap_safe_read` reads or writes is not known"}
      (c/cap_safe_read a))
    (unsafe {:ignore :spatial, :safety "imported with --ignore-spatial: how much of `a` `c/foreign_opaque` reads or writes is not known"}
      (c/foreign_opaque a))
    (return 0)))
"#,
    );
    write(
        &dir,
        "dyn.build.lisp",
        r#"(build-manifest
  {:version 1
   :output "dyn"
   :entry "_start"
   :bits 64
   :capabilities ":format :y :checked :hardware :hybrid false"
   :units
   [{:object "app.o" :source-lisp "app.lisp"}]
   :shared-libs
   [{:soname "libcap.so" :path "libcap.so" :manifest "libcap.so.build.lisp"}
    {:soname "libforeign.so" :path "libforeign.so"}]})
"#,
    );

    let r = run_infer_cli(
        &dir,
        &[
            "--color",
            "never",
            "--manifest",
            "dyn.build.lisp",
            "--follow-shared-libs",
        ],
    );
    let stdout = as_str(&r.stdout);
    let stderr = as_str(&r.stderr);
    assert_eq!(r.status.code(), Some(0), "stdout:\n{stdout}\nstderr:\n{stderr}");
    assert!(stdout.contains("shared-libs: 2 (foreign: 1)"), "{stdout}");
    assert!(stdout.contains("2 -> 1 (1 resolved)"), "{stdout}");
    assert!(stdout.contains("foreign_opaque (1 sites)"), "{stdout}");
    let facts = std::fs::read_to_string(dir.join("dyn.facts")).unwrap();
    assert!(
        facts.contains("hardware-cheri"),
        "RV64Y/CHERIoT foreign .so boundary must be tagged hardware-cheri:\n{facts}"
    );
}

#[test]
fn defer_cross_tu_warnings_hides_unknown_callee_w036_but_keeps_local_x001_x002() {
    let source = r#"(ns demo)
(declare ext_callee [p (ptr i32)] i32)
(defn call_ext [] i32
  (let [a (the (array i32 4) 0)]
    (return (ext_callee (addr-of (index a 0))))))
"#;
    let normal = infer("defer-normal", source, &["--ignore-spatial", "--ignore-temporal"]);
    let deferred = infer(
        "defer-on",
        source,
        &["--ignore-spatial", "--ignore-temporal", "--defer-cross-tu-warnings"],
    );
    assert_eq!(normal.status, 0);
    assert_eq!(deferred.status, 0);
    assert!(
        normal.count("W036") + normal.count("W035") > 0,
        "without --defer-cross-tu-warnings, external callee must warn:\n{}",
        normal.report
    );
    assert_eq!(
        deferred.count("W036") + deferred.count("W035"),
        0,
        "with --defer-cross-tu-warnings, external-callee W035/W036 must be suppressed:\n{}",
        deferred.report
    );
    assert!(
        deferred.output.contains("(unsafe {:ignore"),
        "deferred mode must still wrap unproven sites in LISP output:\n{}",
        deferred.output
    );

    // Definite local X002 OOB MUST remain an immediate Stage 1 error even with --defer-cross-tu-warnings!
    let oob_src = r#"(ns bad)
(defn bad_idx [] i32
  (let [a (the (array i32 2) 0)]
    (return (index a 5))))
"#;
    let oob = infer(
        "defer-local-x002",
        oob_src,
        &["--ignore-spatial", "--ignore-temporal", "--defer-cross-tu-warnings"],
    );
    assert_ne!(oob.status, 0, "definite local X002 must never be deferred");
    assert!(oob.count("X002") >= 1, "{}", oob.report);

    // Parameter unknown-length spatial warnings (W036) are also deferred when compiling a single TU,
    // while remaining wrapped as (unsafe {:ignore :spatial}) for Stage 5 whole-tree resolution.
    let param_src = r#"(ns param)
(defn first_elem [p (ptr i32)] i32
  (return (deref p)))
"#;
    let param_deferred = infer(
        "defer-param-len",
        param_src,
        &["--ignore-spatial", "--ignore-temporal", "--defer-cross-tu-warnings"],
    );
    assert_eq!(param_deferred.status, 0);
    assert_eq!(
        param_deferred.count("W036") + param_deferred.count("W035"),
        0,
        "parameter unknown-length W036 must be deferred on per-file compile:\n{}",
        param_deferred.report
    );
    assert!(
        param_deferred.output.contains("(unsafe {:ignore :spatial"),
        "deferred parameter site must still record :unproven / unsafe in LISP:\n{}",
        param_deferred.output
    );
}

#[test]
fn whole_tree_conditional_free_callee_stays_unproven_without_false_x001() {
    let dir = scratch_dir("wt-may-free");
    write(
        &dir,
        "allocator.lisp",
        r#"(ns allocator {:language :c})
(defn maybe_realloc [p (ptr u8), n usize] (ptr u8)
  (if (eq n (the usize 0))
    (begin
      (kfree p)
      (return nil)))
  (return p))
(defn maybe_release [p (ptr u8), inflight i32] i32
  (if (eq inflight (the i32 0))
    (kfree p))
  (return inflight))
"#,
    );
    write(
        &dir,
        "caller.lisp",
        r#"(ns caller {:language :c})
(defn _start [] i32
  (let [p (the (ptr u8) (malloc 64))]
    (let [n (the (ptr u8)
              (unsafe {:ignore :temporal, :safety "imported with --ignore-temporal: `p` may be kept or freed by `c/maybe_realloc`, which has no contract"}
                (c/maybe_realloc p (the usize 128))))]
      (if (eq n nil)
        (kfree p)))
    (if (ne (c/maybe_release p (the i32 1)) (the i32 0))
      (set! (deref p) (the u8 1)))
    (return 0)))
"#,
    );
    write(
        &dir,
        "mayfree.build.lisp",
        r#"(build-manifest
  {:version 1
   :output "mayfree"
   :entry "_start"
   :bits 64
   :units
   [{:object "allocator.o" :source-lisp "allocator.lisp"}
    {:object "caller.o" :source-lisp "caller.lisp"}]})
"#,
    );

    let r = run_infer_cli(
        &dir,
        &["--color", "never", "--manifest", "mayfree.build.lisp"],
    );
    let stdout = as_str(&r.stdout);
    let stderr = as_str(&r.stderr);
    assert_eq!(
        r.status.code(),
        Some(0),
        "conditional may-free callee must not emit false X001:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(stdout.contains("cross-TU errors: 0 X001, 0 X002"), "{stdout}");
    assert!(
        stdout.contains("unsafe regions: 1 -> 1 (0 resolved)"),
        "conditional may-free callee must remain fail-closed unproven:\n{stdout}"
    );
}

#[test]
fn defer_cross_tu_warnings_defers_w019_w020_w022_raii_while_keeping_w032_immediate() {
    // 1. W022 (capability-lifetime) & W020 (capability-bounds) on non-{:owned true} struct pointer field
    //    (modeled on Linux fs/proc/base.c `struct tgid_iter { struct task_struct *task; }`).
    let iter_src = r#"(ns proc_base {:language :c})
(record task_struct [pid i32])
(record tgid_iter [tgid u32, task (ptr task_struct)])
(defn next_tgid [it (ptr tgid_iter)] i32
  (let [t (field (deref it) task)]
    (if (ne t nil)
      (return (field (deref t) pid)))
    (return 0)))
"#;
    // Plain RV64 without --defer-cross-tu-warnings emits W020/W022/W036; with --defer-cross-tu-warnings emits 0 warnings!
    let mdir = scratch_dir("wt-w022-manifest");
    write(&mdir, "iter.lisp", iter_src);

    let rv64_direct = run_infer_cli(
        &mdir,
        &[
            "--color",
            "never",
            "--target",
            "rv64imac",
            "iter.lisp",
            "-o",
            "rv64_direct.lisp",
        ],
    );
    let rv64_direct_err = as_str(&rv64_direct.stderr);
    assert_eq!(rv64_direct.status.code(), Some(0), "{rv64_direct_err}");
    assert!(
        rv64_direct_err.contains("W022") && rv64_direct_err.contains("W020"),
        "explicit cap-infer on RV64 must emit W020 and W022:\n{rv64_direct_err}"
    );
    let rv64_deferred = run_infer_cli(
        &mdir,
        &[
            "--color",
            "never",
            "--target",
            "rv64imac",
            "--defer-cross-tu-warnings",
            "iter.lisp",
            "-o",
            "rv64_defer.lisp",
        ],
    );
    let rv64_defer_err = as_str(&rv64_deferred.stderr);
    let rv64_defer_out = std::fs::read_to_string(mdir.join("rv64_defer.lisp")).unwrap();
    assert_eq!(rv64_deferred.status.code(), Some(0), "{rv64_defer_err}");
    assert!(
        !rv64_defer_err.contains("W020")
            && !rv64_defer_err.contains("W022")
            && !rv64_defer_err.contains("W036"),
        "per-file RV64 --defer-cross-tu-warnings must suppress W020/W022/W036:\n{rv64_defer_err}"
    );
    assert!(
        rv64_defer_out.contains(":lifetime :capability")
            && rv64_defer_out.contains(":bounds :capability")
            && rv64_defer_out.contains("(unsafe {:ignore"),
        "deferred RV64 output must preserve :lifetime/:bounds :capability and unsafe annotations:\n{rv64_defer_out}"
    );

    // Purecap RV64Y (hardware bounds, no hardware Cornucopia revocation): explicit cap-infer emits W022,
    // --defer-cross-tu-warnings suppresses W022 while preserving {:lifetime :capability} + unsafe for Stage 5 --manifest.
    let rvy_direct = run_infer_cli(
        &mdir,
        &[
            "--color",
            "never",
            "--target",
            "rv64imacy",
            "--allow-draft",
            "y=0.9.10",
            "iter.lisp",
            "-o",
            "rvy_direct.lisp",
        ],
    );
    let rvy_direct_err = as_str(&rvy_direct.stderr);
    assert_eq!(rvy_direct.status.code(), Some(0), "{rvy_direct_err}");
    assert!(
        rvy_direct_err.contains("W022"),
        "explicit cap-infer on RV64Y must report W022 capability-lifetime:\n{rvy_direct_err}"
    );
    let rvy_deferred = run_infer_cli(
        &mdir,
        &[
            "--color",
            "never",
            "--target",
            "rv64imacy",
            "--allow-draft",
            "y=0.9.10",
            "--defer-cross-tu-warnings",
            "iter.lisp",
            "-o",
            "proc_base.lisp",
        ],
    );
    let rvy_defer_err = as_str(&rvy_deferred.stderr);
    let rvy_defer_out = std::fs::read_to_string(mdir.join("proc_base.lisp")).unwrap();
    assert_eq!(rvy_deferred.status.code(), Some(0), "{rvy_defer_err}");
    assert!(
        !rvy_defer_err.contains("W022")
            && !rvy_defer_err.contains("W020")
            && !rvy_defer_err.contains("W035"),
        "per-file RV64Y --defer-cross-tu-warnings must emit zero W022/W020/W035:\n{rvy_defer_err}"
    );
    assert!(
        rvy_defer_out.contains(":lifetime :capability")
            && rvy_defer_out.contains("(unsafe {:ignore")
            && rvy_defer_out.contains(":temporal"),
        "deferred RV64Y output must preserve {{:lifetime :capability}} and temporal unsafe site:\n{rvy_defer_out}"
    );

    // Feed the deferred RV64Y .lisp output into Stage 5 `cap-infer --manifest` and confirm Stage 5 sees the unresolved site!
    write(
        &mdir,
        "vmlinux.build.lisp",
        r#"(build-manifest
  {:version 1
   :output "vmlinux"
   :entry "next_tgid"
   :bits 64
   :target "rv64imacy"
   :units
   [{:object "proc_base.o" :source-lisp "proc_base.lisp"}]})
"#,
    );
    let m_out = run_infer_cli(
        &mdir,
        &[
            "--color",
            "never",
            "--target",
            "rv64imacy",
            "--allow-draft",
            "y=0.9.10",
            "--manifest",
            "vmlinux.build.lisp",
        ],
    );
    let m_stdout = as_str(&m_out.stdout);
    assert_eq!(m_out.status.code(), Some(0), "{m_stdout}");
    assert!(
        m_stdout.contains("unsafe regions: 1 -> 1 (0 resolved)"),
        "Stage 5 --manifest must surface the deferred W022 temporal region:\n{m_stdout}"
    );
    let m_facts = std::fs::read_to_string(mdir.join("vmlinux.facts")).unwrap();
    assert!(
        m_facts.contains("(facts unsafe_region") && m_facts.contains("temporal"),
        "Stage 5 facts must record temporal unsafe_region:\n{m_facts}"
    );

    // 2. W019 (signature-cycle) on mutually recursive functions that cannot settle a pure signature:
    let cycle_src = r#"(ns cyc)
(declare sink [p (ptr i32)] unit)
(declare fb [p (ptr i32), n i32] i32)
(defn fa [p (ptr i32), n i32] i32
  (if (le n 0) (return 0))
  (if (eq n 1) (sink p))
  (return (fb p (sub.wrap n 1))))
(defn fb [p (ptr i32), n i32] i32
  (if (le n 0) (return 0))
  (return (fa p (sub.wrap n 1))))
"#;
    let cyc_direct = infer("w019-direct", cycle_src, &[]);
    assert!(
        cyc_direct.count("W019") >= 1,
        "explicit cap-infer must report W019 on unsettled signature cycle:\n{}",
        cyc_direct.report
    );
    let cyc_defer = infer("w019-defer", cycle_src, &["--defer-cross-tu-warnings"]);
    assert_eq!(
        cyc_defer.count("W019"),
        0,
        "--defer-cross-tu-warnings must defer W019:\n{}",
        cyc_defer.report
    );

    // 3. Unproven RAII warnings W030, W031, W033, W034 are deferred, while definite local W032 remains immediate!
    for (code, src) in [
        ("W030", crate::coverage_cases::W030_CONDITIONAL_LEAK),
        ("W031", crate::coverage_cases::W031_ESCAPING_OWNER),
        ("W033", crate::coverage_cases::W033_LONGJMP_BYPASS),
        ("W034", crate::coverage_cases::W034_UNKNOWN_DESTRUCTOR),
    ] {
        let full = format!("(ns raii_defer)\n{src}\n");
        let direct = infer(&format!("{code}-direct"), &full, &[]);
        assert!(
            direct.count(code) >= 1,
            "explicit cap-infer must report {code}:\n{}",
            direct.report
        );
        let deferred = infer(
            &format!("{code}-defer"),
            &full,
            &["--defer-cross-tu-warnings"],
        );
        assert_eq!(
            deferred.count(code),
            0,
            "--defer-cross-tu-warnings must defer {code}:\n{}",
            deferred.report
        );
    }

    let w032_full = format!(
        "(ns raii_w032)\n{}\n",
        crate::coverage_cases::W032_ALLOCATOR_MISMATCH
    );
    let w032_deferred = infer(
        "w032-immediate",
        &w032_full,
        &["--defer-cross-tu-warnings"],
    );
    assert!(
        w032_deferred.count("W032") >= 1,
        "definite local allocator mismatch W032 must remain immediate under --defer-cross-tu-warnings:\n{}",
        w032_deferred.report
    );
}

#[test]
fn manifest_report_emits_purecap_hotspots_and_infer_finding_facts() {
    let dir = scratch_dir("wt-manifest-report");
    write(
        &dir,
        "port.lisp",
        r#"(ns port {:language :c})
(declare sink [p (ptr u8)] unit)
(defn _start [p (ptr u8)] i32
  (let [raw (cast u64 p)]
    (unsafe {:ignore :spatial, :safety "imported with --ignore-spatial: `p` passed to `sink`"}
      (sink p))
    (return (cast i32 raw))))
"#,
    );
    write(
        &dir,
        "port.build.lisp",
        r#"(build-manifest
  {:version 1
   :output "port"
   :entry "_start"
   :bits 64
   :units
   [{:object "port.o" :source-lisp "port.lisp"}]})
"#,
    );

    let facts = dir.join("port.facts");
    let r = run_infer_cli(
        &dir,
        &[
            "--color",
            "never",
            "--target",
            "rv64imacy",
            "--abi",
            "lp64",
            "--manifest",
            "port.build.lisp",
            "--report",
            "all",
            "--facts",
            facts.to_str().unwrap(),
        ],
    );
    let stdout = as_str(&r.stdout);
    let stderr = as_str(&r.stderr);
    assert_eq!(r.status.code(), Some(0), "stderr:\n{stderr}");
    assert!(stdout.contains("cap-infer report [view=all]"), "{stdout}");
    assert!(stdout.contains("ptr-to-int-cast"), "{stdout}");
    assert!(stdout.contains("unresolved-cross-tu"), "{stdout}");

    let ftext = std::fs::read_to_string(&facts).unwrap();
    assert!(ftext.contains("(facts infer_finding "), "{ftext}");
    assert!(ftext.contains("ptr-to-int-cast"), "{ftext}");
    assert!(ftext.contains("unresolved-cross-tu"), "{ftext}");

    let lisp_r = run_infer_cli(
        &dir,
        &[
            "--color",
            "never",
            "--target",
            "rv64imacy",
            "--abi",
            "lp64",
            "--manifest",
            "port.build.lisp",
            "--report",
            "purecap",
            "--format",
            "lisp",
        ],
    );
    let lout = as_str(&lisp_r.stdout);
    assert_eq!(lisp_r.status.code(), Some(0), "{}", as_str(&lisp_r.stderr));
    assert!(lout.trim_start().starts_with("(report {:view :purecap"), "{lout}");
    assert!(lout.contains(":domain :purecap"), "{lout}");
}
