// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_infer::concurrency::{ConcurrencyAnalysis, ConcurrencyIssueKind};
use cap_infer::crown::{CrownAnalysis, CrownSolver, CrownVerdict, DEFAULT_CROWN_STEPS};
use cap_infer::octagon::{DEFAULT_OCTAGON_STEPS, OctVerdict, Octagon, OctagonSpatial};
use cap_infer::points_to::{
    DEFAULT_ANDERSEN_STEPS, DEFAULT_POLONIUS_STEPS, DEREF_FIELD_ID, PointsTo, PointsToStatus,
    PoloniusCfg, PoloniusStatus, TemporalFallback, field_id_of,
};
use cap_infer::regions::{BiAbduction, FootprintRole, RegionScope, RegionSynth};
use cap_infer::retrofit::{NllIssueKind, NllLeasePass, PointerKind, WildnessPass};
use cap_infer::safety::{EnforcedBy, Enforcement};
use cap_infer::text::{Name, Text};

use crate::{infer, infer_target, module, scratch_dir, write};

fn parse_single_form(label: &str, form: &str, f: impl FnOnce(&mut System, &mut Nodes)) {
    let dir = scratch_dir(label);
    let path = write(&dir, "form.lisp", form);
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let input = Input::new(&mut system, file, None, 16).ok().unwrap();
    let mut reader = Reader::new(input, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, dir.to_str().unwrap().as_bytes(), 16)
        .ok()
        .unwrap();
    assert!(reader.run(&mut system, &mut nodes).ok().unwrap());
    f(&mut system, &mut nodes);
    nodes.finish(&mut system);
    reader.input.finish();
    system.close(file);
}

#[test]
fn crown_unique_struct_field_transfer_and_cyclic_graph_rejection() {
    // 1. Acyclic struct-field transfer passes unique ownership + post-dominator lifting.
    let acyclic = "(defn list_transfer [] unit
  (let [head (the (ptr Node) (c/malloc (the usize 16)))
        child (the (ptr Node) (c/malloc (the usize 16)))]
    (set! (field (deref head) next) child)
    (c/free head)))";
    parse_single_form("crown-acyclic", acyclic, |sys, nodes| {
        let res = CrownAnalysis::analyse_function(sys, nodes, DEFAULT_CROWN_STEPS)
            .ok()
            .unwrap();
        assert!(res.verdict == CrownVerdict::UniqueOwner);
        assert_eq!(res.candidate_count, 2);
        assert!(res.candidates[0].can_lift_own, "head lifts to (own Node)");
        assert!(res.candidates[0].post_dominated_cleanup);
        assert!(!res.candidates[0].escapes);
    });

    // 2. Doubly-linked cyclic graph rejects unique ownership cleanly.
    let cyclic = "(defn dll_cycle [] unit
  (let [a (the (ptr Node) (c/malloc (the usize 16)))
        b (the (ptr Node) (c/malloc (the usize 16)))]
    (set! (field (deref a) next) b)
    (set! (field (deref b) prev) a)
    (c/free a)))";
    parse_single_form("crown-cyclic", cyclic, |sys, nodes| {
        let res = CrownAnalysis::analyse_function(sys, nodes, DEFAULT_CROWN_STEPS)
            .ok()
            .unwrap();
        assert!(res.verdict == CrownVerdict::Cyclic);
        assert!(!res.candidates[0].can_lift_own);
        assert!(!res.candidates[1].can_lift_own);
    });

    // 3. End-to-end through `infer`: cyclic ownership is flagged and not promoted.
    let full = module(
        "(record Node [next (ptr Node), prev (ptr Node)])
(defn dll_cycle [] unit
  (let [a (the (ptr Node) (c/malloc (the usize 16)))
        b (the (ptr Node) (c/malloc (the usize 16)))]
    (set! (field (deref a) next) b)
    (set! (field (deref b) prev) a)
    (c/free a)
    (c/free b)))
",
    );
    let r = infer("crown-e2e-cycle", &full, &[]);
    assert!(
        r.report.contains("cyclic pointer ownership"),
        "expected cyclic ownership diagnostic, got:\n{}",
        r.report
    );
    assert!(r.raii_unproven >= 1, "{}", r.report);
}

#[test]
fn tofte_talpin_regions_widening_and_biabductive_stubs() {
    // 1. Loop-local temporary allocation folds into enclosing lexical `(with-region r0 ...)`.
    let local_src = "(defn sum_scratch [n usize] u8
  (let [^:mut acc (the u8 0)]
    (let [tmp (the (ptr u8) (c/malloc (the usize 32)))]
      (set! (index tmp 0) (the u8 7))
      (set! acc (index tmp 0)))
    acc))";
    parse_single_form("region-local", local_src, |sys, nodes| {
        let synth = RegionSynth::analyse_function(sys, nodes).ok().unwrap();
        assert_eq!(synth.alloc_count, 1);
        assert!(matches!(synth.allocs[0].target_scope, RegionScope::Local(_)));
        assert!(synth.allocs[0].has_read_effect);
        assert!(synth.allocs[0].has_write_effect);
        assert_eq!(synth.region_count, 1);
        let mut emitted = Text::new();
        assert!(synth.emit_with_region(&mut emitted));
        let s = std::str::from_utf8(emitted.get()).unwrap();
        assert!(s.contains("(with-region r0"), "{s}");
        assert!(s.contains("tmp"), "{s}");
    });

    // 2. Escaping allocation widens to Caller / Static instead of freeing early.
    let escape_src = "(defn make_buf [] (ptr u8)
  (let [p (the (ptr u8) (c/malloc (the usize 64)))]
    (set! (index p 0) (the u8 1))
    (return p)))";
    parse_single_form("region-escape", escape_src, |sys, nodes| {
        let synth = RegionSynth::analyse_function(sys, nodes).ok().unwrap();
        assert_eq!(synth.alloc_count, 1);
        assert!(synth.allocs[0].target_scope == RegionScope::Caller);
        assert!(synth.allocs[0].escapes_return);
        assert_eq!(synth.region_count, 0, "escaping allocation must not free locally");
    });

    // 3. Bi-abduction emits reviewable `:assurance :bug-finding` stubs for consumer & borrower.
    let consumer_src = "(defn drop_helper [p (ptr u8)] unit (c/free p))";
    parse_single_form("biab-consumer", consumer_src, |sys, nodes| {
        let stub = BiAbduction::discover(sys, nodes).ok().unwrap();
        assert!(!stub.auto_trusted);
        assert_eq!(stub.param_count, 1);
        assert!(stub.roles[0] == FootprintRole::Consumer);
        let mut out = Text::new();
        stub.emit_stub(&mut out);
        let text = std::str::from_utf8(out.get()).unwrap();
        assert!(text.contains(":assurance :bug-finding"), "{text}");
        assert!(text.contains(":frees [p]"), "{text}");
        assert!(!text.contains(":proven"), "{text}");
    });

    let borrower_src = "(defn read_helper [p (ptr u8)] u8 (index p 0))";
    parse_single_form("biab-borrower", borrower_src, |sys, nodes| {
        let stub = BiAbduction::discover(sys, nodes).ok().unwrap();
        assert!(!stub.auto_trusted);
        assert!(stub.roles[0] == FootprintRole::BorrowerRead);
        let mut out = Text::new();
        stub.emit_stub(&mut out);
        let text = std::str::from_utf8(out.get()).unwrap();
        assert!(text.contains(":assurance :bug-finding"), "{text}");
        assert!(text.contains(":reads [p]"), "{text}");
    });
}

#[test]
fn interprocedural_steensgaard_andersen_points_to_beyond_64_locals_and_32_sites() {
    let dir = scratch_dir("points-to-120");
    let mut system = System::new();
    let mut pt = PointsTo::new(&mut system, dir.to_str().unwrap().as_bytes(), 4)
        .ok()
        .unwrap();

    // Allocate 120 pointer locals and 60 distinct heap sites (well beyond 64 locals / 32 sites).
    let mut vars = Vec::new();
    for _ in 0..120 {
        vars.push(pt.new_var().ok().unwrap());
    }
    let mut sites = Vec::new();
    for _ in 0..60 {
        sites.push(pt.new_site());
    }
    for i in 0..60 {
        pt.add_alloc(vars[i], sites[i]);
    }

    // Interprocedural callee + struct field flow:
    // container `box_var` points to site 50; callee stores `vars[10]` (site 10) into `(*box_var).data`;
    // caller loads `q = (*box_var).data`; double-indirection `*pp = q; alias_out = *pp`.
    let box_var = vars[50];
    let data_field = field_id_of(b"data");
    let callee_param = vars[90];
    let q_loaded = vars[91];
    let pp = vars[92];
    let pp_site = pt.new_site();
    let alias_out = vars[93];
    let disjoint_ptr = vars[11]; // points only to site 11

    pt.add_copy(callee_param, vars[10]).ok().unwrap();
    pt.add_store(box_var, data_field, callee_param).ok().unwrap();
    pt.add_load(q_loaded, box_var, data_field).ok().unwrap();
    pt.add_alloc(pp, pp_site);
    pt.add_store(pp, DEREF_FIELD_ID, q_loaded).ok().unwrap();
    pt.add_load(alias_out, pp, DEREF_FIELD_ID).ok().unwrap();

    let status = pt.solve(&mut system, DEFAULT_ANDERSEN_STEPS).ok().unwrap();
    assert!(status == PointsToStatus::Solved);
    assert_eq!(pt.var_count(), 120 + 2); // +2 synthesized field vars (box.data, *pp)

    // May-Alias at free(vars[10]): alias_out and q_loaded MUST alias vars[10]!
    assert!(pt.may_alias(vars[10], q_loaded));
    assert!(pt.may_alias(vars[10], alias_out));
    assert!(pt.points_to_site(alias_out, sites[10]));

    // Disjoint pointer stays cleanly separated (Steensgaard disjoint class -> false).
    assert!(!pt.may_alias(vars[10], disjoint_ptr));
    assert!(!pt.may_alias(alias_out, disjoint_ptr));
    assert!(!pt.may_alias(vars[0], vars[59]));

    pt.finish(&mut system);
}

#[test]
fn polonius_cfg_temporal_limit_isolation_and_cheriot_hardware_backstop() {
    let uaf_alias = "(defn alias_uaf [] u8
  (let [p (the (ptr u8) (c/malloc (the usize 8)))
        q p]
    (c/free p)
    (index q 0)))";

    // 1. Non-revoking target: pinpoints exact invalidation + live-use CFG nodes with SharedOrClone fallback.
    parse_single_form("polonius-rv64", uaf_alias, |sys, nodes| {
        let cfg = PoloniusCfg::analyse_function(
            sys,
            nodes,
            Enforcement::none(),
            DEFAULT_POLONIUS_STEPS,
        )
        .ok()
        .unwrap();
        assert!(cfg.status == PoloniusStatus::Complete);
        assert!(cfg.conflict_count >= 1, "expected temporal-limit conflict node");
        let c = cfg.conflicts[0];
        assert!(c.alias_var.is(b"q"), "expected alias `q`");
        assert!(c.invalidated_at_node < c.live_use_node);
        assert!(c.fallback == TemporalFallback::SharedOrClone);
        assert!(c.fallback.enforced_by() == EnforcedBy::None);
    });

    // 2. CHERIoT target: records HardwareCheriot fallback (`:enforced-by :hardware-cheriot`, zero CETS).
    let cheriot_enf = Enforcement {
        spatial: EnforcedBy::HardwareCheriot,
        temporal: EnforcedBy::HardwareCheriot,
        raii: EnforcedBy::None,
    };
    parse_single_form("polonius-cheriot", uaf_alias, |sys, nodes| {
        let cfg = PoloniusCfg::analyse_function(sys, nodes, cheriot_enf, DEFAULT_POLONIUS_STEPS)
            .ok()
            .unwrap();
        assert!(cfg.conflict_count >= 1);
        assert!(cfg.conflicts[0].fallback == TemporalFallback::HardwareCheriot);
        assert!(cfg.conflicts[0].fallback.enforced_by() == EnforcedBy::HardwareCheriot);
    });

    // 3. End-to-end CHERIoT target run keeps `:enforced-by :hardware-cheriot` and zero software CETS.
    let src = module(
        "(declare opaque [] (ptr u8))
(defn f [] u8
  (let [p (the (ptr u8) (opaque))]
    (index p 0)))
",
    );
    let cheriot = infer_target("polonius-cheriot-e2e", &src, "rv32emc_xcheriot", &[]);
    assert!(
        cheriot.facts.contains("temporal hardware-cheriot"),
        "{}",
        cheriot.facts
    );
    assert!(
        !cheriot.output.contains("cets") && !cheriot.facts.contains("cets"),
        "zero software CETS instrumentation"
    );
}

#[test]
fn live_wildness_graph_quarantines_cast_and_emits_top_unlock_root_facts() {
    let src = module(
        "(defn mixed [clean_one (ptr u8), buf (ptr u8) {:counted-by n}, n usize] u8
  (let [raw_wild (cast (ptr u8) 4096)
        downstream raw_wild
        safe_view (quarantine downstream)]
    (set! (index buf 0) (deref clean_one))
    (index buf 0)))
",
    );
    parse_single_form(
        "wildness-unit",
        "(defn mixed [clean_one (ptr u8), buf (ptr u8) {:counted-by n}, n usize] u8
  (let [raw_wild (cast (ptr u8) 4096)
        downstream raw_wild
        safe_view (quarantine downstream)]
    (set! (index buf 0) (deref clean_one))
    (index buf 0)))",
        |sys, nodes| {
            let wp = WildnessPass::analyse_function(sys, nodes).ok().unwrap();
            assert!(wp.kind_of(b"clean_one") == Some(PointerKind::Safe));
            assert!(wp.kind_of(b"buf") == Some(PointerKind::Seq));
            assert!(wp.kind_of(b"raw_wild") == Some(PointerKind::Wild));
            assert!(wp.kind_of(b"downstream") == Some(PointerKind::Wild));
            // Quarantined `safe_view` behind itype boundary is NOT tainted by `downstream`.
            assert!(wp.kind_of(b"safe_view") == Some(PointerKind::Safe));
            let (root, impact, _) = wp.top_unlock_root_named().expect("wild root ranked");
            assert!(root.is(b"raw_wild"));
            assert_eq!(impact, 2, "fixing raw_wild unlocks raw_wild + downstream");
        },
    );

    let r = infer("wildness-e2e", &src, &[]);
    assert!(
        r.facts.contains("(facts top_unlock_root") && r.facts.contains("\"raw_wild\""),
        "expected top_unlock_root fact, got:\n{}",
        r.facts
    );
    assert!(
        r.facts.contains("\"clean_one\" safe") && r.facts.contains("\"buf\" seq"),
        "expected SAFE/SEQ pointer_kind facts, got:\n{}",
        r.facts
    );
}

#[test]
fn octagon_dbm_24_variable_function_proves_bounds_and_rejects_oob() {
    // Direct 64-dim Octagon test with 24 live variables: 0 <= i < len <= cap.
    let mut oct = Octagon::new(24).unwrap();
    for v in 0..24 {
        oct.add_ge_const(v, 0);
    }
    // Chain v0 <= v1 <= ... <= v21 < v22 <= v23
    for v in 0..21 {
        oct.add_le_diff(v, v + 1, 0);
    }
    oct.add_le_diff(21, 22, -1); // i < len
    oct.add_le_diff(22, 23, 0); // len <= cap
    assert!(oct.proves_in_bounds(0, 22, DEFAULT_OCTAGON_STEPS));
    assert!(oct.proves_in_bounds(21, 23, DEFAULT_OCTAGON_STEPS));
    assert!(!oct.proves_out_of_bounds(21, 22, DEFAULT_OCTAGON_STEPS));
    oct.finish();

    // Full 24-variable CAP LISP function exceeding `relations.rs` DIMS=10!
    // Uses 21 padding integer parameters + `i`, `len`, `cap` (24 live integer variables).
    let ok_src = module(
        "(defn big24 [buf (ptr u8) {:counted-by cap},
  v0 usize, v1 usize, v2 usize, v3 usize, v4 usize,
  v5 usize, v6 usize, v7 usize, v8 usize, v9 usize,
  v10 usize, v11 usize, v12 usize, v13 usize, v14 usize,
  v15 usize, v16 usize, v17 usize, v18 usize, v19 usize,
  v20 usize, i usize, len usize, cap usize] u8
  (if (and (lt v0 v1) (and (lt v2 v3) (and (lt v4 v5) (and (lt v6 v7) (and (lt v8 v9) (and (lt v10 v11) (and (lt i len) (le len cap))))))))
    (index buf i)
    (the u8 0)))
",
    );
    let ok_run = infer("oct-24-ok", &ok_src, &[]);
    assert_eq!(ok_run.spatial_unproven, 0, "{}", ok_run.report);
    assert_eq!(ok_run.count("W036"), 0, "{}", ok_run.report);
    assert_eq!(ok_run.count("X002"), 0, "{}", ok_run.report);

    // Negative case: `i == cap` is out-of-bounds and rejected by Octagon DBM!
    let oob_src = "(defn big24_oob [buf (ptr u8) {:counted-by cap},
  v0 usize, v1 usize, v2 usize, v3 usize, v4 usize,
  v5 usize, v6 usize, v7 usize, v8 usize, v9 usize,
  v10 usize, v11 usize, v12 usize, v13 usize, v14 usize,
  v15 usize, v16 usize, v17 usize, v18 usize, v19 usize,
  v20 usize, i usize, len usize, cap usize] u8
  (if (eq i cap)
    (index buf i)
    (the u8 0)))";
    parse_single_form("oct-24-oob", oob_src, |sys, nodes| {
        let oct_res = OctagonSpatial::analyse_function(sys, nodes, DEFAULT_OCTAGON_STEPS)
            .ok()
            .unwrap();
        assert_eq!(oct_res.result_count, 1);
        assert!(oct_res.results[0].verdict == OctVerdict::OutOfBounds);
    });
}

#[test]
fn nll_last_use_lease_shortening_and_origin_inferred_view_diagnostics() {
    // 1. Read lease ends at last use before subsequent mutation -> accepted!
    let ok_last_use = "(defn nll_ok [^:mut x i32] i32
  (let [r (borrow x)
        v (deref r)]
    (set! x (add.wrap v 1))
    x))";
    parse_single_form("nll-last-use-ok", ok_last_use, |sys, nodes| {
        let pass = NllLeasePass::analyse_function(sys, nodes).ok().unwrap();
        assert_eq!(pass.issue_count, 0, "lease ended at last use before set!");
    });

    // 2. Mutation while read lease is still live downstream -> rejected!
    let bad_mut = "(defn nll_bad_mut [^:mut x i32] i32
  (let [r (borrow x)]
    (set! x 42)
    (deref r)))";
    parse_single_form("nll-bad-mut", bad_mut, |sys, nodes| {
        let pass = NllLeasePass::analyse_function(sys, nodes).ok().unwrap();
        assert_eq!(pass.issue_count, 1);
        assert!(pass.issues[0].kind == NllIssueKind::MutationWhileLeased);
        assert!(pass.issues[0].holder.is(b"r"));
    });

    // 3. Returning a view from stack-local storage rejected naming the originating local binding!
    let escape_src = module(
        "(defn escape_local [] (ptr i32)
  (let [local_storage (the i32 7)
        view (addr-of local_storage)]
    view))
",
    );
    let r = infer("nll-escape-e2e", &escape_src, &[]);
    assert_eq!(r.status, 1, "{}", r.report);
    assert!(
        r.report.contains("local_storage"),
        "expected originating local binding name in diagnostic, got:\n{}",
        r.report
    );

    // 4. Multi-input `:from [a b]` origin ceiling accepts {a, b} and rejects undeclared `c`.
    let ceiling_bad = "(defn pick {:from [a b]} [a (ptr u8), b (ptr u8), c (ptr u8), k bool] (ptr u8)
  (let [v (if k (borrow a) (borrow c))]
    v))";
    parse_single_form("nll-ceiling", ceiling_bad, |sys, nodes| {
        let pass = NllLeasePass::analyse_function(sys, nodes).ok().unwrap();
        assert_eq!(pass.issue_count, 1);
        assert!(pass.issues[0].kind == NllIssueKind::OriginCeilingMismatch);
        assert!(pass.issues[0].origin_local.is(b"c"));
    });
}

#[test]
fn concurrency_lockset_data_race_deadlock_isr_race_and_unwind_bypass() {
    // 1. Unsynchronized shared write across threads + AB-BA lock-order inversion.
    let race_and_deadlock = module(
        "(def shared_counter u64 0)
(def lock_a u32 0)
(def lock_b u32 0)
(defn t1 {:thread true} [] unit
  (set! shared_counter 1)
  (lock lock_a)
  (lock lock_b)
  (unlock lock_b)
  (unlock lock_a))
(defn t2 {:thread true} [] unit
  (set! shared_counter 2)
  (lock lock_b)
  (lock lock_a)
  (unlock lock_a)
  (unlock lock_b))
",
    );
    let r = infer("conc-race-deadlock", &race_and_deadlock, &[]);
    assert!(
        r.report.contains("data-race"),
        "expected data-race diagnostic, got:\n{}",
        r.report
    );
    assert!(
        r.report.contains("lock-order-deadlock"),
        "expected AB-BA deadlock diagnostic, got:\n{}",
        r.report
    );
    assert!(
        r.facts.contains("concurrency_issue"),
        "expected concurrency_issue facts, got:\n{}",
        r.facts
    );

    // 2. Properly lock-guarded shared writes with consistent lock order pass clean!
    let safe_conc = module(
        "(def shared_val u64 0)
(def guard_lock u32 0)
(defn w1 {:thread true} [] unit
  (with-lock guard_lock
    (set! shared_val 10)))
(defn w2 {:thread true} [] unit
  (with-lock guard_lock
    (set! shared_val 20)))
",
    );
    let ok = infer("conc-safe", &safe_conc, &[]);
    assert!(!ok.report.contains("data-race"), "{}", ok.report);
    assert!(!ok.report.contains("lock-order-deadlock"), "{}", ok.report);

    // 3. ISR-vs-thread race: spinlock WITHOUT interrupt masking is flagged; with-irq-disabled passes!
    let isr_race = module(
        "(def dma_status u32 0)
(def spin_m u32 0)
(defn isr_timer {:isr true} [] unit
  (set! dma_status 1))
(defn worker {:thread true} [] unit
  (with-lock spin_m
    (set! dma_status 2)))
",
    );
    let ir = infer("conc-isr-race", &isr_race, &[]);
    assert!(
        ir.report.contains("isr-race"),
        "spinlock without irq masking must flag isr-race, got:\n{}",
        ir.report
    );

    let isr_safe = module(
        "(def dma_status u32 0)
(defn isr_timer {:isr true} [] unit
  (set! dma_status 1))
(defn worker {:thread true} [] unit
  (with-irq-disabled
    (set! dma_status 2)))
",
    );
    let ir_ok = infer("conc-isr-safe", &isr_safe, &[]);
    assert!(
        !ir_ok.report.contains("isr-race"),
        "with-irq-disabled synchronizes against ISR, got:\n{}",
        ir_ok.report
    );

    // 4. `longjmp` / `compartment-fault` bypassing `(with-region r0 ...)` emits unwind-bypass hazard!
    let unwind_src = "(defn region_unwind [env (ptr u8)] unit
  (with-region r0
    (let [tmp (the (ptr u8) (c/malloc (the usize 16)))]
      (set! (index tmp 0) (the u8 1))
      (longjmp env (the i32 1)))))";
    parse_single_form("region-unwind", unwind_src, |sys, nodes| {
        let synth = RegionSynth::analyse_function(sys, nodes).ok().unwrap();
        assert_eq!(synth.hazard_count, 1);
        assert!(synth.hazards[0].bypasses_region);
        assert_eq!(
            synth.region_count, 0,
            "unwind bypass must refuse silent arena synthesis"
        );

        let mut conc = ConcurrencyAnalysis::new();
        conc.note_top_form(sys, nodes).ok().unwrap();
        conc.finalize();
        assert_eq!(conc.issue_count, 1);
        assert!(conc.issues[0].kind == ConcurrencyIssueKind::UnwindBypass);
    });
}

#[test]
fn deterministic_solver_step_caps_fail_closed_cleanly() {
    // 1. CROWN solver step cap hits BudgetExceeded cleanly.
    let mut crown = CrownSolver::new(3);
    let mut prev = crown.add_path(Name::from(b"p0").unwrap()).unwrap();
    for i in 1..16 {
        let nm = Name::from(format!("p{i}").as_bytes()).unwrap();
        let cur = crown.add_path(nm).unwrap();
        crown.add_monotonicity(prev, cur);
        prev = cur;
    }
    assert!(crown.solve() == CrownVerdict::BudgetExceeded);

    // 2. Octagon DBM step cap falls back fail-closed to top (`budget_exceeded == true`).
    let mut oct = Octagon::new(24).unwrap();
    oct.add_le_diff(0, 1, -1);
    oct.add_ge_const(0, 0);
    let _ = oct.close(5);
    assert!(oct.budget_exceeded());
    assert!(!oct.proves_in_bounds(0, 1, 5), "fail-closed must not prove");
    oct.finish();

    // 3. Andersen points-to step cap falls back fail-closed (`may_alias == true`).
    let dir = scratch_dir("andersen-cap");
    let mut system = System::new();
    let mut pt = PointsTo::new(&mut system, dir.to_str().unwrap().as_bytes(), 4)
        .ok()
        .unwrap();
    let mut v = Vec::new();
    for _ in 0..32 {
        v.push(pt.new_var().ok().unwrap());
    }
    let s0 = pt.new_site();
    pt.add_alloc(v[0], s0);
    for i in 0..31 {
        pt.add_copy(v[i + 1], v[i]).ok().unwrap();
    }
    let st = pt.solve(&mut system, 5).ok().unwrap();
    assert!(st == PointsToStatus::BudgetExceeded);
    assert!(
        pt.may_alias(v[0], v[31]),
        "fail-closed must conservatively report may-alias"
    );
    pt.finish(&mut system);

    // 4. Polonius CFG step cap hits BudgetExceeded cleanly.
    let mut pol = PoloniusCfg::new();
    let sp = cap_common::lisp::span::Span::new(0, cap_common::lisp::position::Position::new(), 0);
    for i in 0..20 {
        let n = pol.add_node(sp);
        if i > 0 {
            pol.add_edge(n - 1, n);
        }
    }
    let o0 = pol.add_origin(Name::from(b"x").unwrap());
    pol.mark_origin_use(o0, 19);
    let st = pol.solve(Enforcement::none(), 3);
    assert!(st == PoloniusStatus::BudgetExceeded);
}

#[test]
fn borrow_mut_nil_local_slot_produces_one_element_lease_without_false_x002() {
    let src = module(
        "(defn init_ptr [out (lease write (ptr u8))] unit
  (set! (deref out) nil))
(defn caller [] unit
  (let [^:mut __cap_ref.1 (the (ptr u8) nil)]
    (init_ptr (borrow-mut __cap_ref.1))))
",
    );
    let r = infer("borrow-mut-nil-slot", &src, &[]);
    assert!(
        !r.report.contains("X002"),
        "borrowing a nil-initialized local slot must produce a 1-element lease without false X002:\n{}",
        r.report
    );
    assert_eq!(r.status, 0, "expected clean inference:\n{}", r.report);
}
