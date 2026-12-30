// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_kernel::check::Reject;
use cap_kernel::program::check_script;

#[test]
fn rvwmo_mp_fenced_forbids_stale_read_and_unfenced_allows_it() {
    let mut sys = System::new();

    // MP+fence.w.w+fence.r.r: stale read r1=1, r2=0 is FORBIDDEN under RVWMO.
    let mp_fenced = br#"
(rvwmo-litmus mp-fence
  :events [
    (e0 :hart 0 :kind store :addr 0 :val 1)
    (e1 :hart 0 :kind fence :pred w :succ w)
    (e2 :hart 0 :kind store :addr 1 :val 1)
    (e3 :hart 1 :kind load  :addr 1 :val 1)
    (e4 :hart 1 :kind fence :pred r :succ r)
    (e5 :hart 1 :kind load  :addr 0 :val 0)
  ]
  :rf [(e2 e3)]
  :co []
  :expect forbidden)
"#;
    let stats = match check_script(&mut sys, mp_fenced, false) {
        Ok(s) => s,
        Err(_) => panic!("MP+fence must be forbidden"),
    };
    assert_eq!(stats.checked, 1);
    assert_eq!(stats.axioms, 0);

    // MP without fences: stale read r1=1, r2=0 is ALLOWED under RVWMO.
    let mp_relaxed = br#"
(rvwmo-litmus mp-relaxed
  :events [
    (e0 :hart 0 :kind store :addr 0 :val 1)
    (e1 :hart 0 :kind store :addr 1 :val 1)
    (e2 :hart 1 :kind load  :addr 1 :val 1)
    (e3 :hart 1 :kind load  :addr 0 :val 0)
  ]
  :rf [(e1 e2)]
  :co []
  :expect allowed)
"#;
    let stats = match check_script(&mut sys, mp_relaxed, false) {
        Ok(s) => s,
        Err(_) => panic!("MP unfenced must be allowed"),
    };
    assert_eq!(stats.checked, 1);

    // Negative check: claiming unfenced MP is forbidden must fail closed.
    let mp_false_claim = br#"
(rvwmo-litmus mp-false
  :events [
    (e0 :hart 0 :kind store :addr 0 :val 1)
    (e1 :hart 0 :kind store :addr 1 :val 1)
    (e2 :hart 1 :kind load  :addr 1 :val 1)
    (e3 :hart 1 :kind load  :addr 0 :val 0)
  ]
  :rf [(e1 e2)]
  :co []
  :expect forbidden)
"#;
    assert!(check_script(&mut sys, mp_false_claim, false) == Err(Reject::Rv64Failed));
}

#[test]
fn rvwmo_mp_release_acquire_and_sb_fence_and_lb_dep() {
    let mut sys = System::new();

    // MP with release store + acquire load: stale read is FORBIDDEN under RVWMO.
    let mp_rel_acq = br#"
(rvwmo-litmus mp-rel-acq
  :events [
    (e0 :hart 0 :kind store :addr 0 :val 1)
    (e1 :hart 0 :kind store :addr 1 :val 1 :ord rl)
    (e2 :hart 1 :kind load  :addr 1 :val 1 :ord aq)
    (e3 :hart 1 :kind load  :addr 0 :val 0)
  ]
  :rf [(e1 e2)]
  :co []
  :expect forbidden)
"#;
    assert!(check_script(&mut sys, mp_rel_acq, false).is_ok());

    // Store Buffering (SB) with fence.rw.rw: both reading 0 is FORBIDDEN.
    let sb_fenced = br#"
(rvwmo-litmus sb-fenced
  :events [
    (e0 :hart 0 :kind store :addr 0 :val 1)
    (e1 :hart 0 :kind fence :pred w :succ r)
    (e2 :hart 0 :kind load  :addr 1 :val 0)
    (e3 :hart 1 :kind store :addr 1 :val 1)
    (e4 :hart 1 :kind fence :pred w :succ r)
    (e5 :hart 1 :kind load  :addr 0 :val 0)
  ]
  :rf []
  :co []
  :expect forbidden)
"#;
    assert!(check_script(&mut sys, sb_fenced, false).is_ok());

    // Store Buffering (SB) without fences: both reading 0 is ALLOWED under RVWMO.
    let sb_relaxed = br#"
(rvwmo-litmus sb-relaxed
  :events [
    (e0 :hart 0 :kind store :addr 0 :val 1)
    (e1 :hart 0 :kind load  :addr 1 :val 0)
    (e2 :hart 1 :kind store :addr 1 :val 1)
    (e3 :hart 1 :kind load  :addr 0 :val 0)
  ]
  :rf []
  :co []
  :expect allowed)
"#;
    assert!(check_script(&mut sys, sb_relaxed, false).is_ok());

    // Load Buffering (LB) with syntactic dependencies: cyclic rf+dep is FORBIDDEN.
    let lb_dep = br#"
(rvwmo-litmus lb-dep
  :events [
    (e0 :hart 0 :kind load  :addr 0 :val 1)
    (e1 :hart 0 :kind store :addr 1 :val 1 :dep e0)
    (e2 :hart 1 :kind load  :addr 1 :val 1)
    (e3 :hart 1 :kind store :addr 0 :val 1 :dep e2)
  ]
  :rf [(e1 e2) (e3 e0)]
  :co []
  :expect forbidden)
"#;
    assert!(check_script(&mut sys, lb_dep, false).is_ok());
}
