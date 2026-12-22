// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_lisp::desugar::effects::{
    CAP_BORROW, CAP_BORROW_MUT, CAP_MOVE, CoroutinePlan, KIND_FN, KIND_FN_MUT, KIND_FN_ONCE,
    SM_RUST_ASYNC, UnwindTable, infer_closure_kind, parse_capture_mode,
};

#[test]
fn closure_kind_inference_matches_rust_fn_hierarchy() {
    assert_eq!(parse_capture_mode(b":move"), Some(CAP_MOVE));
    assert_eq!(infer_closure_kind(&[CAP_BORROW]), KIND_FN);
    assert_eq!(
        infer_closure_kind(&[CAP_BORROW, CAP_BORROW_MUT]),
        KIND_FN_MUT
    );
    assert_eq!(
        infer_closure_kind(&[CAP_BORROW_MUT, CAP_MOVE]),
        KIND_FN_ONCE
    );
}

#[test]
fn coroutine_plan_and_unwind_table_track_states() {
    let mut plan = CoroutinePlan::new(SM_RUST_ASYNC);
    plan.add_live_local(CAP_MOVE, b"x", b"u32").unwrap();
    let s1 = plan.add_suspend(10, 0b1).unwrap();
    let s2 = plan.add_suspend(20, 0b1).unwrap();
    assert_eq!(s1, 1);
    assert_eq!(s2, 2);
    assert_eq!(plan.done_state(), 3);
    assert_eq!(plan.local_count(), 1);
    plan.finish();

    let mut unwind = UnwindTable::new();
    unwind.add_region(1, 2, 3, 1, b"_ZTI3Err").unwrap();
    assert_eq!(unwind.count(), 1);
    unwind.finish();
}
