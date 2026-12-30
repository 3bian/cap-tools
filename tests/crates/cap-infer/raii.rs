// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{infer, infer_in, module, scratch_dir};

#[test]
fn c99_malloc_and_free_promoted_to_own_slice_mut_and_drop() {
    let src = module(
        "(defn fill [n usize] unit
  (let [buf (the (ptr u8) (c/malloc n))]
    (let [^:mut i (the usize 0)]
      (while (lt i n)
        (set! (index buf i) (the u8 1))
        (set! i (add.trap i 1))))
    (c/free buf)))
",
    );
    let r = infer("raii-malloc-slice", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.raii_unproven, 0, "{}", r.report);
    assert!(r.diagnostics().is_empty(), "{}", r.report);
    assert!(
        r.output.contains("(the (own (slice-mut u8)) (c/malloc n))"),
        "{}",
        r.output
    );
    assert!(r.output.contains("(drop buf)"), "{}", r.output);
}

#[test]
fn fopen_and_fclose_promoted_to_own_and_drop() {
    let dir = scratch_dir("raii-fopen");
    let c_table = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tables/contracts/c.lisp");
    let src = module(
        "(defn read_file [path (ptr u8) {:zero-terminated true}, mode (ptr u8) {:zero-terminated true}] unit
  (let [fp (the (ptr u8) (c/fopen path mode))]
    (c/fclose fp)))
",
    );
    let r = infer_in(&dir, "f.lisp", &src, &["--contracts", c_table]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.raii_unproven, 0, "{}", r.report);
    assert!(r.output.contains("(the (own u8) (c/fopen"), "{}", r.output);
    assert!(r.output.contains("(drop fp)"), "{}", r.output);
}

#[test]
fn goto_cleanup_and_defer_prove_raii_release() {
    let goto_src = module(
        "(defn f [ok bool] i32
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (tagbody
      (if (not ok) (go cleanup))
      (set! (index p 0) (the u8 1))
      cleanup
      (c/free p))
    (the i32 0)))
",
    );
    let r = infer("raii-goto-cleanup", &goto_src, &[]);
    assert_eq!(r.raii_unproven, 0, "{}", r.report);
    assert!(r.count("W030") == 0, "{}", r.report);

    let defer_src = module(
        "(defn g [c bool] i32
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (defer (c/free p))
    (if c (return (the i32 1)))
    (the i32 0)))
",
    );
    let r = infer("raii-defer", &defer_src, &[]);
    assert_eq!(r.raii_unproven, 0, "{}", r.report);
    assert!(r.count("W030") == 0, "{}", r.report);
}

#[test]
fn ownership_transfer_rewrites_to_move() {
    let src = module(
        "(extern consume {:abi :c, :frees [p], :retains :none} [p (ptr u8)] unit)
(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (consume p)))
",
    );
    let r = infer("raii-move", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.raii_unproven, 0, "{}", r.report);
    assert!(r.output.contains("(consume (move p))"), "{}", r.output);
}

#[test]
fn record_destructor_inferred_and_annotated() {
    let src = module(
        "(record Buf [data (ptr u8) {:owned true, :counted-by 4}])
(defn Buf-drop [this (ptr Buf) {:counted-by 1}] unit
  (c/free (field (deref this) data)))
",
    );
    let r = infer("raii-record-dtor", &src, &[]);
    assert!(
        r.output.contains("(record Buf {:destructor Buf-drop}"),
        "{}",
        r.output
    );
}

#[test]
fn w030_conditional_leak_on_early_return() {
    let src = module(
        "(defn f [c bool] i32
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (if c (return (the i32 -1)))
    (c/free p)
    (the i32 0)))
",
    );
    let r = infer("raii-w030", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.raii_unproven, 1, "{}", r.report);
    let lines = r.with_reason("W030", "conditional-leak");
    assert_eq!(lines.len(), 1, "{}", r.report);
    assert!(lines[0].contains(":level :warning"), "{}", lines[0]);
    assert!(
        lines[0].contains(":action [:add-drop \"p\"]"),
        "{}",
        lines[0]
    );
    assert!(lines[0].contains(":fix [["), "{}", lines[0]);

    let strict = infer("raii-w030-strict", &src, &["--strict-safety"]);
    assert_eq!(strict.status, 1, "{}", strict.report);
    assert_eq!(
        strict.with_reason("X003", "conditional-leak").len(),
        1,
        "{}",
        strict.report
    );
    let ignored = infer(
        "raii-w030-ignore",
        &src,
        &["--strict-safety", "--ignore-raii"],
    );
    assert_eq!(ignored.status, 0, "{}", ignored.report);
    assert_eq!(
        ignored.with_reason("W030", "conditional-leak").len(),
        1,
        "{}",
        ignored.report
    );
}

#[test]
fn w031_escaping_owner_into_untracked_global() {
    let src = module(
        "(def g (ptr u8) nil)
(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (set! g p)))
",
    );
    let r = infer("raii-w031", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    let lines = r.with_reason("W031", "escaping-owner");
    assert_eq!(lines.len(), 1, "{}", r.report);
    assert!(lines[0].contains(":owned true"), "{}", lines[0]);
}

#[test]
fn w032_allocator_mismatch_malloc_vs_operator_delete() {
    let src = module(
        "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (cxx/operator-delete p)))
",
    );
    let r = infer("raii-w032", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    let lines = r.with_reason("W032", "allocator-mismatch");
    assert_eq!(lines.len(), 1, "{}", r.report);
    assert!(lines[0].contains(":match-release"), "{}", lines[0]);
    assert!(lines[0].contains("c/free"), "{}", lines[0]);
}

#[test]
fn w033_longjmp_bypass_while_resource_owned() {
    let src = module(
        "(defn f [env (ptr u8)] unit
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (longjmp env (the i32 1))
    (c/free p)))
",
    );
    let r = infer("raii-w033", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    let lines = r.with_reason("W033", "longjmp-bypass");
    assert_eq!(lines.len(), 1, "{}", r.report);
    assert!(lines[0].contains(":mark-unsafe"), "{}", lines[0]);
}

#[test]
fn w034_unknown_destructor_on_unpaired_owned_allocator() {
    let src = module(
        "(declare make_handle {:returns :owned, :result-size (count 1)} [] (ptr u8))
(defn f [] unit
  (let [h (the (ptr u8) (make_handle))]
    (index h 0)))
",
    );
    let r = infer("raii-w034", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    let lines = r.with_reason("W034", "unknown-destructor");
    assert_eq!(lines.len(), 1, "{}", r.report);
    assert!(lines[0].contains(":destructor"), "{}", lines[0]);
}

#[test]
fn standard_c_and_cpp_contract_tables_load_cleanly() {
    let dir = scratch_dir("raii-tables");
    let c_table = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tables/contracts/c.lisp");
    let cpp_table = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tables/contracts/cpp.lisp"
    );
    let src = module(
        "(defn f [] unit
  (let [p (the (ptr u8) (cxx/_Znwm (the usize 16)))]
    (set! (index p 0) (the u8 3))
    (cxx/_ZdlPv p)))
",
    );
    let r = infer_in(
        &dir,
        "t.lisp",
        &src,
        &["--contracts", c_table, "--contracts", cpp_table],
    );
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.proven, 1, "{}", r.report);
}

#[test]
fn inf_tst_003_overwrite_leak_and_cleanup_hazards_and_slice_uaf() {
    // 1. Overwrite-leak: reassigning owned pointer without freeing previous allocation (RETRO-010).
    let overwrite_src = module(
        "(defn leak_overwrite [n usize] unit
  (let [^:mut p (the (ptr u8) (c/malloc n))]
    (set! p (c/malloc n))
    (c/free p)))
",
    );
    let r_ov = infer("raii-overwrite-leak", &overwrite_src, &[]);
    assert!(
        r_ov.report.contains("W030"),
        "expected W030 overwrite-leak diagnostic:\n{}",
        r_ov.report
    );

    // 2. Non-owning slice view UAF after underlying owner is freed (INF-TST-003).
    let slice_uaf = module(
        "(defn slice_uaf [n usize] u8
  (let [p (the (ptr u8) (c/malloc n))
        v (the (ptr u8) p)]
    (c/free p)
    (index v 0)))
",
    );
    let r_uaf = infer("raii-slice-uaf", &slice_uaf, &[]);
    assert!(
        r_uaf.violations > 0 || r_uaf.temporal_unproven > 0 || r_uaf.report.contains("W0"),
        "expected temporal UAF diagnostic on non-owning view after free:\n{}",
        r_uaf.report
    );

    // 3. cleanup.h hazard: plain `return p` after cleanup releases `p` (use-after-free / double-release).
    let cleanup_return = module(
        "(defn bad_cleanup_return [n usize] (ptr u8)
  (let [p (the (ptr u8) (c/malloc n))]
    (c/free p)
    (return p)))
",
    );
    let r_ret = infer("raii-cleanup-return", &cleanup_return, &[]);
    assert!(
        r_ret.violations > 0 || r_ret.temporal_unproven > 0 || r_ret.report.contains("W0"),
        "expected diagnostic when returning pointer freed by cleanup:\n{}",
        r_ret.report
    );
}

#[test]
fn retrofitting_dependent_bounds_lattice_polonius_profiles_and_rust_ffi() {
    use cap_infer::retrofit::{
        FfiParamMeta, LifetimeMode, Loan, LoanIssue, OriginSet, QuarantineKind, SpatialClass,
        SpatialProfile, WildnessGraph, classify_quarantine, emit_rust_ffi_signature,
    };

    // 1.5 Quarantine classification (ABI opt-out vs file-wide pragma vs site-level UNSAFE_TODO).
    assert!(
        classify_quarantine(b"__ptrcheck_abi_assume_unsafe_indexable();")
            == QuarantineKind::AbiAssumeUnsafeIndexable
    );
    assert!(
        classify_quarantine(b"#pragma allow_unsafe_buffers")
            == QuarantineKind::FileWideAllowUnsafeBuffers
    );
    assert!(classify_quarantine(b"UNSAFE_TODO(p[i])") == QuarantineKind::SiteLevelUnsafeTodo);

    // 2.1 Dependent bounds (:sized-by / :counted-by-or-null recognized by cap-infer).
    let sized_src = module(
        "(defn sum_bytes [p (ptr u8) {:sized-by n}, n usize] u8
  (if (lt 0 n) (index p 0) (the u8 0)))
",
    );
    let r_sz = infer("retro-sized-by", &sized_src, &[]);
    assert_eq!(r_sz.status, 0, "{}", r_sz.report);
    assert_eq!(r_sz.proven, 1, "{}", r_sz.report);

    // 2.2 Non-unification wildness localization + unlocking-impact ranking + cross-TU lattice.
    let mut wg = WildnessGraph::new(5);
    wg.class[0] = SpatialClass::Buffer;
    wg.class[1] = SpatialClass::Single;
    wg.mark_wild(0);
    wg.mark_itype_boundary(3);
    wg.add_flow(0, 1);
    wg.add_flow(1, 2);
    wg.add_flow(2, 3);
    wg.add_flow(3, 4);
    wg.solve();
    assert!(wg.wild[0] && wg.wild[1] && wg.wild[2]);
    assert!(
        !wg.wild[3] && !wg.wild[4],
        "itype boundary must stop wildness"
    );
    assert!(wg.class[2] == SpatialClass::Buffer, "cross-TU lattice join");
    assert_eq!(wg.top_unlock_root(), Some((0, 3)));

    // 2.3 Polonius permissive (Must) vs strict (May) lifetime modes.
    let mut origins = OriginSet::new();
    origins.add(Loan::new(1));
    origins.mark_container_mutated(1);
    assert!(origins.check_use(LifetimeMode::Permissive).is_ok());
    assert!(origins.check_use(LifetimeMode::Strict) == Err(LoanIssue::ContainerInvalidated));
    origins.mark_destroyed(1, true);
    assert!(origins.check_use(LifetimeMode::Permissive) == Err(LoanIssue::UseAfterDestructor));

    // 2.8 Versioned -fspatial-safety=N profile with argv & one-past-the-end exclusions.
    let prof = SpatialProfile::new(2, true);
    assert!(!prof.should_warn(true, b"argv", true, false));
    assert!(!prof.should_warn(false, b"end", false, true));
    assert!(prof.should_warn(false, b"buf", true, false));

    // 2.9 Lowered C/C++ lifetimebound + counted-by -> lifetime-checked Rust FFI signature.
    let params = [
        FfiParamMeta {
            name: b"buf",
            elem_ty: b"u8",
            is_mut: false,
            lifetimebound: true,
            noescape: false,
            has_count: true,
        },
        FfiParamMeta {
            name: b"ctx",
            elem_ty: b"u32",
            is_mut: true,
            lifetimebound: false,
            noescape: true,
            has_count: false,
        },
    ];
    let mut sig = [0u8; 128];
    let n = emit_rust_ffi_signature(b"slice_head", &params, Some(b"u8"), false, &mut sig);
    assert_eq!(
        &sig[..n],
        b"pub fn slice_head<'a>(buf: &'a [u8], ctx: &mut u32) -> &'a u8"
    );
}

#[test]
fn lisp_direct_retrofitting_expansion_five_case_suite() {
    use cap_common::lisp::limits::Limits;
    use cap_common::lisp::nodes::Nodes;
    use cap_common::lisp::reader::Reader;
    use cap_common::system::system::System;
    use cap_common::window::input::Input;
    use cap_infer::retrofit::{
        AllocationSite, AssuranceMode, CrossTuSummary, EdgeCaseDecision, EscapeState,
        OwnershipTarget, PinningViolation, ReentrancySite, RepairCandidate, RepairOracleKind,
        RepairRejectReason, RetrofitProfile, RetrofitProfileError, RetrofitStrategy, SpatialClass,
        SummaryNode, SummaryNodeKind, check_reentrancy_pinning, classify_escape_ownership,
        evaluate_array_index_edge, evaluate_callback_abi_edge, evaluate_pointer_forging_edge,
        lisp_record_has_uncounted_member, verify_repair_or_lift_gate,
    };

    // 1. RETRO-015: 4-constraint RetrofitProfile selection + ISO C++ Safety Profiles caveat
    let abi_profile = RetrofitProfile {
        abi_stable: true,
        allow_runtime_traps: true,
        allow_signature_rewrites: false,
        assurance_mode: AssuranceMode::Sound,
        assumes_iso_cpp_safety_profiles: false,
        claims_soundness_from_bug_finder: false,
    };
    assert!(abi_profile.validate() == Ok(RetrofitStrategy::DependentBoundsAbiStable));
    let iso_profile = RetrofitProfile {
        assumes_iso_cpp_safety_profiles: true,
        ..abi_profile
    };
    assert!(
        iso_profile.validate() == Err(RetrofitProfileError::AssumesUnimplementedIsoCppProfiles)
    );
    let conflated = RetrofitProfile {
        assurance_mode: AssuranceMode::BugFinding,
        claims_soundness_from_bug_finder: true,
        ..abi_profile
    };
    assert!(conflated.validate() == Err(RetrofitProfileError::ConflatedSoundnessWithBugFinding));
    let abi_conflict = RetrofitProfile {
        abi_stable: true,
        allow_signature_rewrites: true,
        ..abi_profile
    };
    assert!(abi_conflict.validate() == Err(RetrofitProfileError::AbiRewriteConflict));

    // 2. RETRO-016 / INF-008: Cross-TU .facts summary + transitive edge reduction
    let mut tu_a = CrossTuSummary::new();
    let mut p0 = SummaryNode::new(SummaryNodeKind::Param, 10);
    p0.spatial = SpatialClass::Buffer;
    p0.escape = EscapeState::EscapesToCallee;
    let a_param = tu_a.add_node(p0).unwrap();
    let a_local = tu_a
        .add_node(SummaryNode::new(SummaryNodeKind::Local, 12))
        .unwrap();
    let a_ret = tu_a
        .add_node(SummaryNode::new(SummaryNodeKind::Return, 15))
        .unwrap();
    tu_a.add_edge(a_param, a_local);
    tu_a.add_edge(a_local, a_ret);
    let red_a = tu_a.reduce_transitive();
    assert_eq!(red_a.count, 2, "local node eliminated by SSAF reduction");
    assert_eq!(
        red_a.edge_count, 1,
        "transitive param->return edge preserved"
    );
    assert!(red_a.nodes[1].spatial == SpatialClass::Buffer);
    let mut tu_b = CrossTuSummary::new();
    let b_param = tu_b
        .add_node(SummaryNode::new(SummaryNodeKind::Param, 40))
        .unwrap();
    let mut b_cb = SummaryNode::new(SummaryNodeKind::CallbackArg, 44);
    b_cb.itype_boundary = true;
    let b_cb_id = tu_b.add_node(b_cb).unwrap();
    tu_b.add_edge(b_param, b_cb_id);
    let linked = CrossTuSummary::link(&red_a, &tu_b, &[(1, 0)]);
    assert!(linked.nodes[2].spatial == SpatialClass::Buffer);
    let mut facts_buf = [0u8; 512];
    let flen = linked.emit_facts(&mut facts_buf);
    let facts_str = std::str::from_utf8(&facts_buf[..flen]).unwrap();
    assert!(
        facts_str.contains(":spatial :buffer") && facts_str.contains(":line 15"),
        "expected provenance-preserving retrofit facts, got:\n{facts_str}"
    );

    // 3. INF-TST-004 Cases 1 & 2: libwebp & spanify semantic edge cases
    assert!(
        evaluate_callback_abi_edge(true, true, true)
            == Some(EdgeCaseDecision::PreserveSingleCallbackAbi)
    );
    assert!(
        evaluate_pointer_forging_edge(true) == Some(EdgeCaseDecision::RefactorToExplicitSizeField)
    );
    assert!(
        evaluate_array_index_edge(true, Some(3), 8, false)
            == EdgeCaseDecision::CastSignedIndexChecked
    );
    assert!(
        evaluate_array_index_edge(false, Some(8), 8, true)
            == EdgeCaseDecision::LowerToEmptyTailSubspan
    );
    assert!(
        evaluate_array_index_edge(false, Some(8), 8, false) == EdgeCaseDecision::RejectOutOfBounds
    );
    assert!(
        evaluate_array_index_edge(true, Some(-1), 8, true) == EdgeCaseDecision::RejectOutOfBounds
    );

    // 4. INF-TST-004 Case 3: ptr-tidy escape analysis + template gsl::owner<T> preservation
    assert!(
        classify_escape_ownership(&AllocationSite {
            escapes_function: false,
            shared_across_owners: false,
            cyclic_back_edge: false,
            is_gsl_owner_template_alias: false,
            is_unverifiable_void_ptr: false,
            loc_line: 20,
        }) == OwnershipTarget::OwnUnique
    );
    assert!(
        classify_escape_ownership(&AllocationSite {
            escapes_function: true,
            shared_across_owners: false,
            cyclic_back_edge: false,
            is_gsl_owner_template_alias: true,
            is_unverifiable_void_ptr: false,
            loc_line: 22,
        }) == OwnershipTarget::OwnUnique
    );
    assert!(
        classify_escape_ownership(&AllocationSite {
            escapes_function: true,
            shared_across_owners: true,
            cyclic_back_edge: true,
            is_gsl_owner_template_alias: false,
            is_unverifiable_void_ptr: false,
            loc_line: 24,
        }) == OwnershipTarget::BorrowedLease
    );
    assert!(
        classify_escape_ownership(&AllocationSite {
            escapes_function: true,
            shared_across_owners: false,
            cyclic_back_edge: false,
            is_gsl_owner_template_alias: false,
            is_unverifiable_void_ptr: true,
            loc_line: 26,
        }) == OwnershipTarget::RawQuarantined
    );

    // 5. INF-TST-004 Case 4 (RETRO-017 / RETRO-008): LISP-direct re-entrancy stack-pinning
    let unpinned_member = ReentrancySite {
        has_uncounted_record_member: true,
        passes_unpinned_raw_arg_across_reentrant_call: false,
        holds_unpinned_local_across_reentrant_call: false,
        closure_captures_uncounted_ptr: false,
        uses_borrowed_slice_view: false,
        protected_by_cap_lease: false,
        protected_by_cheri_hardware: false,
        locally_pinned_with_protect: false,
    };
    assert!(check_reentrancy_pinning(&unpinned_member) == Err(PinningViolation::UncountedMember));
    let unpinned_arg = ReentrancySite {
        has_uncounted_record_member: false,
        passes_unpinned_raw_arg_across_reentrant_call: true,
        ..unpinned_member
    };
    assert!(check_reentrancy_pinning(&unpinned_arg) == Err(PinningViolation::UncountedCallArg));
    let pinned_ok = ReentrancySite {
        locally_pinned_with_protect: true,
        uses_borrowed_slice_view: true,
        protected_by_cap_lease: true,
        ..unpinned_arg
    };
    assert!(check_reentrancy_pinning(&pinned_ok) == Ok(()));
    let unprotected_span = ReentrancySite {
        protected_by_cap_lease: false,
        protected_by_cheri_hardware: false,
        ..pinned_ok
    };
    assert!(
        check_reentrancy_pinning(&unprotected_span)
            == Err(PinningViolation::UnprotectedBorrowedView)
    );

    // Verify LISP-direct Nodes record scanner on real parsed CAP LISP forms:
    let dir = scratch_dir("retro-reentrancy-nodes");
    let raw_rec = crate::write(&dir, "raw.lisp", "(record Node [child (ptr u8)])\n");
    let safe_rec = crate::write(&dir, "safe.lisp", "(record Node [child (own u8)])\n");
    let mut sys = System::new();
    let mut nodes_raw = Nodes::new(&mut sys, dir.to_str().unwrap().as_bytes(), 2)
        .ok()
        .unwrap();
    let f_raw = sys
        .open(
            raw_rec.to_str().unwrap().as_bytes(),
            cap_common::system::access::Access::Read,
        )
        .ok()
        .unwrap();
    let mut r_raw = Reader::new(
        Input::new(&mut sys, f_raw, None, 2).ok().unwrap(),
        0,
        Limits::new(),
    );
    assert!(r_raw.run(&mut sys, &mut nodes_raw).ok().unwrap());
    assert!(
        lisp_record_has_uncounted_member(&mut sys, &mut nodes_raw, 0)
            .ok()
            .unwrap()
    );
    r_raw.input.finish();
    nodes_raw.finish(&mut sys);
    sys.close(f_raw);

    let mut nodes_safe = Nodes::new(&mut sys, dir.to_str().unwrap().as_bytes(), 2)
        .ok()
        .unwrap();
    let f_safe = sys
        .open(
            safe_rec.to_str().unwrap().as_bytes(),
            cap_common::system::access::Access::Read,
        )
        .ok()
        .unwrap();
    let mut r_safe = Reader::new(
        Input::new(&mut sys, f_safe, None, 2).ok().unwrap(),
        0,
        Limits::new(),
    );
    assert!(r_safe.run(&mut sys, &mut nodes_safe).ok().unwrap());
    assert!(
        !lisp_record_has_uncounted_member(&mut sys, &mut nodes_safe, 0)
            .ok()
            .unwrap()
    );
    r_safe.input.finish();
    nodes_safe.finish(&mut sys);
    sys.close(f_safe);

    // 6. INF-TST-004 Case 5 (RETRO-018): Compiler & cap-kernel (:axioms 0) repair/lift gate
    let sound_repair = RepairCandidate {
        oracle: RepairOracleKind::SoundAbstractInterp,
        cap_lisp_check_ok: true,
        cap_infer_clean: true,
        cap_kernel_verified: true,
        kernel_axioms: 0,
        introduces_double_free: false,
        introduces_uaf: false,
        unwinds_panic_across_ffi: false,
        claims_sound_absence_of_bugs: true,
    };
    assert!(verify_repair_or_lift_gate(&sound_repair) == Ok(()));
    assert!(
        verify_repair_or_lift_gate(&RepairCandidate {
            oracle: RepairOracleKind::DynamicTestsOnly,
            ..sound_repair
        }) == Err(RepairRejectReason::DynamicTestsOnlyForbidden)
    );
    assert!(
        verify_repair_or_lift_gate(&RepairCandidate {
            oracle: RepairOracleKind::UnderApproxIsl,
            claims_sound_absence_of_bugs: true,
            ..sound_repair
        }) == Err(RepairRejectReason::UnderApproxClaimedSound)
    );
    assert!(
        verify_repair_or_lift_gate(&RepairCandidate {
            introduces_double_free: true,
            ..sound_repair
        }) == Err(RepairRejectReason::IntroducesDoubleFree)
    );
    assert!(
        verify_repair_or_lift_gate(&RepairCandidate {
            kernel_axioms: 1,
            ..sound_repair
        }) == Err(RepairRejectReason::NonZeroAxioms)
    );
    assert!(
        verify_repair_or_lift_gate(&RepairCandidate {
            unwinds_panic_across_ffi: true,
            ..sound_repair
        }) == Err(RepairRejectReason::CrossFfiPanicUnwind)
    );
}

#[test]
fn two_arg_free_helper_is_not_tagged_as_record_destructor() {
    let source = "\
(ns mod {:language :c})
(record Wksp [n u32])
(record Alloc [tag u32])
(defn Wksp_free [w (ptr Wksp), a Alloc] unit (return unit))
";
    let r = crate::infer("two-arg-free-not-destructor", source, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert!(
        !r.output.contains(":destructor Wksp_free"),
        "2-arg *_free must not be tagged as :destructor:\n{}",
        r.output
    );
}
