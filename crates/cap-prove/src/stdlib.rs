// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Reusable CAP LISP standard proof lemma library (`PRV-010`):
//! arithmetic overflow, alignment preservation, slice splitting, and capability-bounds
//! monotonicity - verified directly by standalone `cap-kernel` with `:axioms 0`.

use cap_common::system::system::System;
use cap_kernel::check::Reject;
use cap_kernel::program::check_script;

pub const STDLIB_LEMMAS: &[u8] = b"\
;; CAP Standard Proof Lemma Library (pure :axioms 0, regalloc-resilient)
(theorem stdlib/add-no-overflow-u32
  :hyps [(>= a 0) (<= a 2147483647) (>= b 0) (<= b 2147483647)]
  :goal (<= (+ a b) 4294967295)
  :proof (farkas [(1 1) (3 1)] 1))
(theorem stdlib/add-no-overflow-u64
  :hyps [(>= a 0) (<= a 4611686018427387903) (>= b 0) (<= b 4611686018427387903)]
  :goal (<= (+ a b) 9223372036854775807)
  :proof (farkas [(1 1) (3 1)] 1))
(theorem stdlib/align-step-8
  :hyps [(= (band base 7) 0)]
  :goal (= (band (+ base (* idx 8)) 7) 0)
  :proof (bv-lemma aligned-step base idx 3 (assume 0) (assume 1)))
(theorem stdlib/align-step-16
  :hyps [(= (band base 15) 0)]
  :goal (= (band (+ base (* idx 16)) 15) 0)
  :proof (bv-lemma aligned-step base idx 4 (assume 0) (assume 1)))
(theorem stdlib/slice-split-bounds
  :hyps [(>= off 0) (>= mid 0) (<= mid len) (<= (+ off len) cap)]
  :goal (<= (+ (+ off mid) (- len mid)) cap)
  :proof (farkas [(3 1)] 1))
(theorem stdlib/cap-bounds-monotonic
  :hyps [(>= sub_base base) (<= sub_top top) (<= sub_base sub_top)]
  :goal (and (>= sub_base base) (<= sub_top top))
  :proof (and-intro (assume 0) (assume 1)))
";

/// Verify the entire standard proof lemma library through standalone `cap-kernel` (`:axioms 0`).
pub fn verify_stdlib(system: &mut System) -> Result<u32, Reject> {
    let stats = check_script(system, STDLIB_LEMMAS, false)?;
    if stats.axioms != 0 {
        return Err(Reject::AxiomDisallowed);
    }
    Ok(stats.checked)
}
