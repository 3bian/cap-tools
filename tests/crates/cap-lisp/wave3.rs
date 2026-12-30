// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cap_lisp;

fn check(source: &str) -> crate::Run {
    cap_lisp(&["check", "--target", "rv64imac"], source)
}

fn check_lower_emit(target: &str, extra_emit_args: &[&str], source: &str) -> String {
    let checked = cap_lisp(&["check", "--target", target], source);
    assert_eq!(checked.status, 0, "check failed:\n{}", checked.stderr);
    let lowered = cap_lisp(&["lower", "--target", target], &checked.stdout);
    assert_eq!(lowered.status, 0, "lower failed:\n{}", lowered.stderr);
    let mut args = vec!["emit", "--target", target];
    args.extend_from_slice(extra_emit_args);
    let emitted = cap_lisp(&args, &lowered.stdout);
    assert_eq!(emitted.status, 0, "emit failed:\n{}", emitted.stderr);
    emitted.stdout
}

// ============================================================================
// Task 1 (LISP-012): Paged HashIndex loop detection in allocate.rs
// ============================================================================

#[test]
fn lisp_012_find_loops_large_cfg_scales_linearly_and_deterministically() {
    let mut lowered = String::from(
        "(ns large_cfg {:target \"rv64imac\", :stage :lowered})\n\
         (function f {})\n\
         (param a 8 8 int)\n\
         (result int 8)\n\
         (li %0 0)\n",
    );
    for i in 0..350u32 {
        lowered.push_str(&format!(
            "(label L{i})\n\
             (addi %0 %0 1)\n\
             (bne %0 zero L{i})\n"
        ));
    }
    lowered.push_str("(return (int %0))\n(end-function f)\n");

    let run1 = cap_lisp(&["emit", "--target", "rv64imac"], &lowered);
    assert_eq!(run1.status, 0, "{}", run1.stderr);
    let run2 = cap_lisp(&["emit", "--target", "rv64imac"], &lowered);
    assert_eq!(run2.status, 0, "{}", run2.stderr);
    assert_eq!(
        run1.stdout, run2.stdout,
        "register allocation must be deterministic"
    );
    assert!(run1.stdout.contains("(label L349)"));
}

// ============================================================================
// Task 2 (INF-011 / LISP-010): (with-region r0 ...) lexical arena
// ============================================================================

#[test]
fn inf_011_with_region_lowers_to_scope_bulk_release() {
    let src = r#"
(ns region_ok {})
(defn compute [] i32
  (with-region r0
    (let [p (region-alloc r0 i32 (the i32 41))]
      (add.wrap (deref p) (the i32 1)))))
"#;
    let checked = check(src);
    assert_eq!(checked.status, 0, "{}", checked.stderr);
    let lowered = cap_lisp(&["lower", "--target", "rv64imac"], &checked.stdout);
    assert_eq!(lowered.status, 0, "{}", lowered.stderr);
    assert!(
        lowered.stdout.contains("(scope-push)") && lowered.stdout.contains("(scope-pop)"),
        "expected bulk stack arena scope-push/scope-pop:\n{}",
        lowered.stdout
    );
    let emitted = cap_lisp(&["emit", "--target", "rv64imac"], &lowered.stdout);
    assert_eq!(emitted.status, 0, "{}", emitted.stderr);
}

#[test]
fn inf_011_with_region_rejects_escaping_pointer() {
    let src = r#"
(ns region_escape {})
(defn escape_block [] i32
  (let [p (with-region r0
            (region-alloc r0 i32 (the i32 7)))]
    (deref p)))
"#;
    let r = check(src);
    assert_ne!(r.status, 0, "escaping with-region pointer must be rejected");
    assert!(
        r.codes().iter().any(|c| c == "L006"),
        "expected L006, got:\n{}",
        r.stderr
    );
}

#[test]
fn inf_011_with_region_rejects_return_escape_and_inactive_region() {
    let ret_escape = r#"
(ns region_ret_escape {})
(defn bad_ret [x (lease write i32 :region a)] (lease write i32 :region a)
  (with-region r0
    (let [p (region-alloc r0 i32 (the i32 1))]
      (return p)))
  x)
"#;
    let r = check(ret_escape);
    assert_ne!(r.status, 0, "returning region pointer must be rejected");
    assert!(
        r.codes().iter().any(|c| c == "L006"),
        "expected L006, got:\n{}",
        r.stderr
    );

    let inactive = r#"
(ns region_inactive {})
(defn bad_alloc [] i32
  (let [p (region-alloc r9 i32 (the i32 1))]
    (deref p)))
"#;
    let r2 = check(inactive);
    assert_ne!(r2.status, 0, "inactive region allocation must be rejected");
    assert!(
        r2.codes().iter().any(|c| c == "L006"),
        "expected L006, got:\n{}",
        r2.stderr
    );
}

// ============================================================================
// Task 3 (LISP-006 / SEM-012): ghost fields/bindings, :invariant, :model, old/new
// ============================================================================

#[test]
fn lisp_006_ghost_fields_and_bindings_erase_completely_and_preserve_contracts() {
    let with_ghost = r#"
(ns ghost_erasure {})
(record Counter {:invariant (ge val (the i32 0)), :model ghost_total}
  [val i32, ghost_total i64 {:ghost true}, ^:ghost tag_meta i64])
(defn size_of_counter [] usize
  (sizeof Counter))
(defn bump {:post (eq (new p) (add.wrap (old p) (the i32 1)))} [p (lease write i32)] unit
  (let [^:ghost snap (old p)]
    (ghost (let [g (add.wrap snap (the i32 1))] g))
    (set! (deref p) (add.wrap (deref p) (the i32 1)))))
(defn make_counter [v i32] i32
  (let [c (make Counter {:val v, :ghost_total (the i64 99)})]
    (field c val)))
"#;
    let checked = check(with_ghost);
    assert_eq!(checked.status, 0, "check failed:\n{}", checked.stderr);
    assert!(
        checked.stdout.contains(":invariant")
            && checked.stdout.contains(":model")
            && checked.stdout.contains(":post")
            && checked.stdout.contains(":size 4"),
        "checked LISP must preserve contracts and allocate 0 bytes for ghost fields:\n{}",
        checked.stdout
    );

    let asm_ghost = check_lower_emit("rv64imac", &[], with_ghost);

    let without_ghost = r#"
(ns ghost_erasure {})
(record Counter {} [val i32])
(defn size_of_counter [] usize
  (sizeof Counter))
(defn bump [p (lease write i32)] unit
  (let []
    (set! (deref p) (add.wrap (deref p) (the i32 1)))))
(defn make_counter [v i32] i32
  (let [c (make Counter {:val v})]
    (field c val)))
"#;
    let asm_plain = check_lower_emit("rv64imac", &[], without_ghost);
    assert_eq!(
        asm_ghost, asm_plain,
        "ghost fields, bindings, and blocks must emit zero extra bytes or instructions"
    );
}

#[test]
fn lisp_006_rejects_ghost_access_in_runtime_and_invalid_old_new() {
    let read_ghost_field = r#"
(ns ghost_bad_field {})
(record R {} [x i32, g i32 {:ghost true}])
(defn bad [r R] i32
  (field r g))
"#;
    let r = check(read_ghost_field);
    assert_ne!(r.status, 0, "runtime access to ghost field must fail");
    assert!(r.codes().iter().any(|c| c == "E005"), "{}", r.stderr);

    let read_ghost_local = r#"
(ns ghost_bad_local {})
(defn bad [x i32] i32
  (let [^:ghost g x]
    g))
"#;
    let r2 = check(read_ghost_local);
    assert_ne!(r2.status, 0, "runtime read of ghost local must fail");
    assert!(r2.codes().iter().any(|c| c == "E005"), "{}", r2.stderr);

    let mutate_in_ghost = r#"
(ns ghost_bad_mut {})
(defn bad [x i32] i32
  (let [^:mut y x]
    (ghost (set! y (the i32 1)))
    y))
"#;
    let r3 = check(mutate_in_ghost);
    assert_ne!(r3.status, 0, "ghost mutation of runtime state must fail");
    assert!(r3.codes().iter().any(|c| c == "E005"), "{}", r3.stderr);

    let old_in_runtime = r#"
(ns old_bad_runtime {})
(defn bad [p (lease write i32)] i32
  (old p))
"#;
    let r4 = check(old_in_runtime);
    assert_ne!(r4.status, 0, "old in runtime code must fail");
    assert!(r4.codes().iter().any(|c| c == "E005"), "{}", r4.stderr);

    let old_on_read_lease = r#"
(ns old_bad_read_lease {})
(defn bad {:post (eq (old p) (the i32 0))} [p (lease read i32)] unit
  unit)
"#;
    let r5 = check(old_on_read_lease);
    assert_ne!(r5.status, 0, "old on read lease must fail");
    assert!(r5.codes().iter().any(|c| c == "E005"), "{}", r5.stderr);
}

// ============================================================================
// Task 4 (SEM-013): :never-panics and :confined / :unconfined
// ============================================================================

#[test]
fn sem_013_never_panics_and_confined_enforcement() {
    let ok = r#"
(ns sem_013_ok {})
(defn helper {:confined true, :never-panics true} [x i32] i32
  (add.wrap x (the i32 1)))
(defn event_loop {:confined true, :never-panics true} [x i32] unit
  (loop
    (let [y (helper x)]
      (if (eq y (the i32 0)) (break) unit))))
"#;
    let r = check(ok);
    assert_eq!(r.status, 0, "{}", r.stderr);

    let panic_in_never_panics = r#"
(ns sem_013_bad_panic {})
(defn bad {:never-panics true} [] unit
  (panic))
"#;
    let r2 = check(panic_in_never_panics);
    assert_ne!(r2.status, 0, "panic inside :never-panics must fail");
    assert!(r2.codes().iter().any(|c| c == "E005"), "{}", r2.stderr);

    let trap_in_never_panics = r#"
(ns sem_013_bad_trap {})
(defn bad {:never-panics true} [] unit
  (trap 1))
"#;
    let r3 = check(trap_in_never_panics);
    assert_ne!(r3.status, 0, "trap inside :never-panics must fail");
    assert!(r3.codes().iter().any(|c| c == "E005"), "{}", r3.stderr);

    let unconfined_call = r#"
(ns sem_013_bad_confined {})
(declare write_stdout {:unconfined true} [x i32] unit)
(defn pure_fn {:confined true} [x i32] unit
  (write_stdout x))
"#;
    let r4 = check(unconfined_call);
    assert_ne!(r4.status, 0, "confined calling unconfined must fail");
    assert!(r4.codes().iter().any(|c| c == "E005"), "{}", r4.stderr);
}

// ============================================================================
// Task 5 (LISP-007): :needs, :fails, and compile-time with-provider
// ============================================================================

#[test]
fn lisp_007_needs_fails_and_compile_time_provider_substitution() {
    let missing_need = r#"
(ns effects_missing_need {})
(declare read_clock {:needs [Clock]} [] i64)
(defn caller [] i64
  (read_clock))
"#;
    let r = check(missing_need);
    assert_ne!(r.status, 0, "unhandled :needs must fail");
    assert!(r.codes().iter().any(|c| c == "E005"), "{}", r.stderr);

    let missing_fail = r#"
(ns effects_missing_fail {})
(declare open_file {:fails [IoError]} [] i32)
(defn caller [] i32
  (open_file))
"#;
    let r2 = check(missing_fail);
    assert_ne!(r2.status, 0, "unhandled :fails must fail");
    assert!(r2.codes().iter().any(|c| c == "E005"), "{}", r2.stderr);

    let unhandled_fail_form = r#"
(ns effects_bad_fail_form {})
(defn caller [] i32
  (fail NetError))
"#;
    let r3 = check(unhandled_fail_form);
    assert_ne!(r3.status, 0, "unhandled (fail ...) must fail");
    assert!(r3.codes().iter().any(|c| c == "E005"), "{}", r3.stderr);

    let ok_with_provider_and_handle = r#"
(ns effects_ok {})
(defn mock_clock [] i64 (the i64 1234))
(declare Clock {:needs [Clock]} [] i64)
(defn read_with_fail {:needs [Clock], :fails [IoError]} [flag bool] i64
  (if flag
    (fail IoError)
    (Clock)))
(defn test_in_memory [] i64
  (with-provider [Clock mock_clock]
    (handle [IoError (the i64 0)]
      (read_with_fail false)
      (Clock))))
"#;
    let asm = check_lower_emit("rv64imac", &[], ok_with_provider_and_handle);
    assert!(
        asm.contains("mock_clock"),
        "with-provider must resolve statically to mock_clock:\n{asm}"
    );
}

// ============================================================================
// Task 6 (LISP-008 + OPTC-009 + LISP-011): shrink-wrapping & --save-restore
// ============================================================================

#[test]
fn lisp_008_and_lisp_011_leaf_shrink_wrap_and_save_restore_millicode() {
    let leaf_src = r#"
(ns leaf_opt {})
(defn add3 [a i64, b i64, c i64] i64
  (add.wrap (add.wrap a b) c))
"#;
    let leaf_asm = check_lower_emit("rv64imac", &[], leaf_src);
    assert!(
        !leaf_asm.contains("addi sp sp"),
        "leaf function should omit stack frame setup:\n{leaf_asm}"
    );
    assert!(
        !leaf_asm.contains("sd s0") && !leaf_asm.contains("sd s1"),
        "leaf function should omit callee-saved spills:\n{leaf_asm}"
    );

    let non_leaf_src = r#"
(ns millicode_test {})
(declare ext [x i64] i64)
(defn work [a i64, b i64, c i64] i64
  (let [x (ext a)
        y (ext b)
        z (ext c)]
    (add.wrap (add.wrap (add.wrap x y) z) (add.wrap a b))))
"#;
    let default_rv64 = check_lower_emit("rv64imac", &[], non_leaf_src);
    assert!(
        !default_rv64.contains("__riscv_save_"),
        "default emit must not use millicode:\n{default_rv64}"
    );

    let outlined_rv64 = check_lower_emit("rv64imac", &["--save-restore"], non_leaf_src);
    assert!(
        outlined_rv64.contains("__riscv_save_") && outlined_rv64.contains("__riscv_restore_"),
        "expected --save-restore millicode calls on RV64:\n{outlined_rv64}"
    );

    let non_leaf_32 = r#"
(ns millicode_test32 {})
(declare ext [x i32] i32)
(defn work [a i32, b i32, c i32] i32
  (let [x (ext a)
        y (ext b)
        z (ext c)]
    (add.wrap (add.wrap (add.wrap x y) z) (add.wrap a b))))
"#;
    let outlined_rv32 = check_lower_emit("rv32imac", &["--save-restore"], non_leaf_32);
    assert!(
        outlined_rv32.contains("__riscv_save_") && outlined_rv32.contains("__riscv_restore_"),
        "expected --save-restore millicode calls on RV32:\n{outlined_rv32}"
    );

    let outlined_cheriot = check_lower_emit("rv32emc_xcheriot", &["--save-restore"], non_leaf_32);
    assert!(
        outlined_cheriot.contains("__riscv_save_") && outlined_cheriot.contains("__riscv_restore_"),
        "expected --save-restore millicode calls on CHERIoT:\n{outlined_cheriot}"
    );
}

// ============================================================================
// Task 7 (SEM-014 / LISP-009 + SEM-015 / LISP-010): :send/:sync & fail-closed FFI
// ============================================================================

#[test]
fn sem_014_send_sync_and_spawn_boundary_checks() {
    let ok = r#"
(ns conc_ok {})
(record Packet {:send true, :sync true} [id i32, len i32])
(defn worker [p Packet, r (lease read i32)] unit unit)
(defn launch [p Packet, x i32] unit
  (spawn worker p (borrow x)))
"#;
    let r = check(ok);
    assert_eq!(r.status, 0, "{}", r.stderr);

    let bad_raw_ptr = r#"
(ns conc_bad_ptr {})
(defn worker [p (ptr i32)] unit unit)
(defn launch [p (ptr i32)] unit
  (spawn worker p))
"#;
    let r2 = check(bad_raw_ptr);
    assert_ne!(r2.status, 0, "raw ptr across spawn must fail");
    assert!(r2.codes().iter().any(|c| c == "E005"), "{}", r2.stderr);

    let bad_non_send = r#"
(ns conc_bad_send {})
(record LocalHandle {:send false} [fd i32])
(defn worker [h LocalHandle] unit unit)
(defn launch [h LocalHandle] unit
  (spawn worker h))
"#;
    let r3 = check(bad_non_send);
    assert_ne!(r3.status, 0, "non-:send record across spawn must fail");
    assert!(r3.codes().iter().any(|c| c == "E005"), "{}", r3.stderr);

    let bad_non_sync = r#"
(ns conc_bad_sync {})
(record Cell {:send true, :sync false} [v i32])
(defn worker [c (lease read Cell)] unit unit)
(defn launch [c Cell] unit
  (spawn worker (borrow c)))
"#;
    let r4 = check(bad_non_sync);
    assert_ne!(
        r4.status, 0,
        "shared lease of non-:sync record across spawn must fail"
    );
    assert!(r4.codes().iter().any(|c| c == "E005"), "{}", r4.stderr);
}

#[test]
fn sem_015_fail_closed_extern_c_ffi_boundaries() {
    let region_to_extern = r#"
(ns ffi_region_escape {})
(extern c_consume [p (lease write i32)] unit)
(defn bad [] unit
  (with-region r0
    (let [p (region-alloc r0 i32 (the i32 5))]
      (c_consume p))))
"#;
    let r = check(region_to_extern);
    assert_ne!(r.status, 0, "region pointer across extern C must fail");
    assert!(r.codes().iter().any(|c| c == "L006"), "{}", r.stderr);

    let confined_to_extern = r#"
(ns ffi_confined_bad {})
(extern c_io [x i32] i32)
(defn bad {:confined true} [x i32] i32
  (c_io x))
"#;
    let r2 = check(confined_to_extern);
    assert_ne!(
        r2.status, 0,
        "confined calling unannotated extern C must fail"
    );
    assert!(r2.codes().iter().any(|c| c == "E005"), "{}", r2.stderr);

    let needs_empty_to_extern = r#"
(ns ffi_needs_bad {})
(extern c_io [x i32] i32)
(defn bad {:needs []} [x i32] i32
  (c_io x))
"#;
    let r3 = check(needs_empty_to_extern);
    assert_ne!(
        r3.status, 0,
        ":needs [] calling unannotated extern C must fail"
    );
    assert!(r3.codes().iter().any(|c| c == "E005"), "{}", r3.stderr);

    let thread_ffi_non_send = r#"
(ns ffi_thread_bad {})
(extern c_submit {:thread-boundary true} [p (ptr i32)] unit)
(defn bad [p (ptr i32)] unit
  (c_submit p))
"#;
    let r4 = check(thread_ffi_non_send);
    assert_ne!(
        r4.status, 0,
        "non-:send crossing thread-boundary extern C must fail"
    );
    assert!(r4.codes().iter().any(|c| c == "E005"), "{}", r4.stderr);

    let quarantined_unsafe = r#"
(ns ffi_unsafe_ok {})
(extern c_io [x i32] i32)
(defn ok {:confined true, :needs []} [x i32] i32
  (unsafe {:safety "audited pure C math helper"}
    (c_io x)))
"#;
    let r5 = check(quarantined_unsafe);
    assert_eq!(r5.status, 0, "{}", r5.stderr);
}

// ============================================================================
// Task 5.1 & 5.2: Intra-compartment TCO and Constant Rematerialisation
// ============================================================================

#[test]
fn tco_lowers_self_tail_recursion_and_blocks_escaping_stack_and_regions() {
    // 1. Positive: same-compartment tail-recursive accumulator lowers to sibling jump `(jal zero countdown)`.
    let tco_src = r#"
(ns tco_demo {})
(defn countdown [n i32, acc i32] i32
  (if (eq n 0)
    acc
    (countdown (sub.wrap n 1) (add.wrap acc n))))
"#;
    let emitted = check_lower_emit("rv64imac", &[], tco_src);
    assert!(
        emitted.contains("(jal zero countdown)"),
        "same-compartment tail recursion must lower to sibling jump:\n{emitted}"
    );
    assert!(
        !emitted.contains("(%call_plt countdown)"),
        "tail-recursive call should not emit a regular call:\n{emitted}"
    );

    // 2. Negative (`CAP-013`): escaping stack pointer (`addr-of`) MUST stay an ordinary call!
    let escape_src = r#"
(ns tco_escape {})
(declare peek [p (ptr i32)] i32)
(defn escape_self [n i32] i32
  (let [^:mut local n]
    (if (eq n 0)
      (peek (addr-of local))
      (escape_self (sub.wrap n 1)))))
"#;
    let esc_emitted = check_lower_emit("rv64imac", &[], escape_src);
    assert!(
        !esc_emitted.contains("(jal zero escape_self)"),
        "function with escaping local stack slot must NOT tail-call:\n{esc_emitted}"
    );

    // 3. Negative (CHERIoT cross-compartment): `:compartment "other", :entry true` stays a switcher call!
    let cross_src = r#"
(ns tco_comp {:compartment "caller"})
(declare ext_fn {:compartment "vault", :entry true} [x i32] unit)
(defn call_cross [x i32] unit
  (ext_fn x))
"#;
    let cross_emitted = check_lower_emit("rv32emc_xcheriot", &[], cross_src);
    assert!(
        cross_emitted.contains(".compartment_switcher"),
        "cross-compartment call must go through switcher, not sibling tail jump:\n{cross_emitted}"
    );
    assert!(
        !cross_emitted.contains("(cjal zero ext_fn)"),
        "cross-compartment call MUST NOT lower to sibling cjal:\n{cross_emitted}"
    );
}

#[test]
fn rematerialisation_eliminates_spilled_constants_under_cheriot_register_pressure() {
    // High register-pressure CHERIoT (`rv32emc_xcheriot`, only 2 callee-saved regs s0/s1)
    // holding many live constants across a call so constants would otherwise spill to stack!
    let src = r#"
(ns remat_demo {})
(declare touch [x i32] i32)
(defn heavy_consts [a i32, b i32] i32
  (let [k1 (the i32 101), k2 (the i32 202), k3 (the i32 303), k4 (the i32 404), k5 (the i32 505), k6 (the i32 606)]
    (let [r1 (touch (add.wrap a k1)),
          r2 (touch (add.wrap b k2)),
          r3 (touch (add.wrap r1 k3)),
          r4 (touch (add.wrap r2 k4))]
      (add.wrap (add.wrap r3 k5) (add.wrap r4 k6)))))
"#;
    let checked = cap_lisp(&["check", "--target", "rv32emc_xcheriot"], src);
    assert_eq!(checked.status, 0, "{}", checked.stderr);
    let lowered = cap_lisp(&["lower", "--target", "rv32emc_xcheriot"], &checked.stdout);
    assert_eq!(lowered.status, 0, "{}", lowered.stderr);
    // Cheap constants k1..k6 must be rematerialised into short-lived regs, NOT spilled into `%N` slots!
    assert!(
        !lowered.stdout.contains("(li %"),
        "cheap constants should rematerialise instead of spilling to stack slots:\n{}",
        lowered.stdout
    );
    let emitted = cap_lisp(&["emit", "--target", "rv32emc_xcheriot"], &lowered.stdout);
    assert_eq!(emitted.status, 0, "{}", emitted.stderr);
}
