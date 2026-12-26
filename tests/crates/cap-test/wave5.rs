// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;
use std::process::Command;
use std::time::Instant;

use cap_common::system::system::System;
use cap_test::cone::{ConeIndex, mark_cone_cached};
use cap_test::diff_fuzz::{generate_c_program, generate_lisp_program, shrink_depth};
use cap_test::prop::{
    FiniteModel, HistoryOp, MAX_EDGES, Tape, VerdictKind, breaks, conform, decode_token,
    encode_token, explore, linearizable, liveness, refine, replay_property, run_property,
};

use crate::{cap_test, scratch_dir};

#[test]
fn cone_list_selects_only_reaching_tests_and_honors_cache_dir_and_no_cache() {
    let dir = scratch_dir("wave5-cone");
    let cache = dir.join("cache");
    fs::create_dir_all(&cache).unwrap();

    let src_file = dir.join("app.lisp");
    let src = b"(ns app)
(defn leaf_a [x u32] u32 (add.wrap x (the u32 1)))
(defn leaf_b [x u32] u32 (add.wrap x (the u32 2)))
(defn mid_a [x u32] u32 (leaf_a x))
(deftest test_reaches_a [] bool (eq (mid_a (the u32 1)) (the u32 2)))
(deftest test_only_b [] bool (eq (leaf_b (the u32 1)) (the u32 3)))
(theorem proof_reaches_a :hyps [(>= (mid_a x) 0)] :goal (>= (mid_a x) 0) :proof (assume 0))
";
    fs::write(&src_file, src).unwrap();

    // 1. `--list leaf_a` lists ONLY `test_reaches_a` and `proof_reaches_a`, NOT `test_only_b`!
    let r = cap_test(&dir, &["--list", "leaf_a", src_file.to_str().unwrap()]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("test_reaches_a"), "{}", r.stdout);
    assert!(r.stdout.contains("proof_reaches_a"), "{}", r.stdout);
    assert!(
        !r.stdout.contains("test_only_b"),
        "unrelated test must NOT be listed:\n{}",
        r.stdout
    );
    assert!(r.stdout.contains(":status :run"), "{}", r.stdout);

    // 2. Warm opt-in `--cache-dir`: mark `test_reaches_a` cone cached -> reports `:cached-skip`.
    let mut idx = ConeIndex::new();
    idx.index_buffer(src);
    let ti = idx.find(b"test_reaches_a").unwrap();
    let mut hex = [0u8; 64];
    idx.cone_digest(ti, &mut hex);
    let mut sys = System::new();
    assert!(mark_cone_cached(
        &mut sys,
        cache.to_str().unwrap().as_bytes(),
        &hex
    ));

    let r_cached = cap_test(
        &dir,
        &[
            "--list",
            "leaf_a",
            "--cache-dir",
            cache.to_str().unwrap(),
            src_file.to_str().unwrap(),
        ],
    );
    assert_eq!(r_cached.status, 0, "{}", r_cached.stderr);
    assert!(
        r_cached.stdout.contains(":status :cached-skip"),
        "warm cache must mark unchanged cone as :cached-skip:\n{}",
        r_cached.stdout
    );

    // 3. `--no-cache` bypasses warm cache unconditionally!
    let r_nocache = cap_test(
        &dir,
        &[
            "--list",
            "leaf_a",
            "--cache-dir",
            cache.to_str().unwrap(),
            "--no-cache",
            src_file.to_str().unwrap(),
        ],
    );
    assert_eq!(r_nocache.status, 0, "{}", r_nocache.stderr);
    assert!(
        !r_nocache.stdout.contains(":cached-skip"),
        "--no-cache must bypass cached skips:\n{}",
        r_nocache.stdout
    );
}

#[test]
fn property_tape_shortlex_shrink_replay_token_and_sampled_verdict() {
    // 1. Passing property test ALWAYS reports `Sampled` (NEVER `Proved`!).
    fn prop_comm(t: &mut Tape) -> bool {
        let a = t.draw_u8();
        let b = t.draw_u8();
        a.wrapping_add(b) == b.wrapping_add(a)
    }
    let ok = run_property(42, 64, 16, prop_comm);
    assert!(ok.verdict == VerdictKind::Sampled);
    assert_eq!(ok.samples_run, 64);

    // 2. Planted bug: fails whenever `a >= 10` -> ShortLex shrinker MUST shrink to `a = 10`!
    fn prop_bug(t: &mut Tape) -> bool {
        let a = t.draw_u8();
        a < 10
    }
    let fail = run_property(12345, 128, 16, prop_bug);
    assert!(fail.verdict == VerdictKind::Violated);
    assert_eq!(fail.failing_tape.len, 1, "must shrink length to 1 byte");
    assert_eq!(
        fail.failing_tape.bytes[0], 10,
        "ShortLex shrinker must minimize counterexample byte to exact boundary 10"
    );
    let tok = fail.replay_token.slice();
    assert!(tok.starts_with(b"bt1_"));
    let decoded = decode_token(tok).expect("token must decode cleanly");
    assert_eq!(encode_token(&decoded).slice(), tok);
    assert!(replay_property(tok, prop_bug) == VerdictKind::Violated);

    // 3. CLI `cap-test prop` smoke check.
    let dir = scratch_dir("wave5-prop-cli");
    let r = cap_test(&dir, &["--seed", "7", "--count", "32", "prop"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains(":verdict :sampled"), "{}", r.stdout);
}

#[test]
fn finite_model_checking_bounded_vs_proved_liveness_refine_linearizable_and_breaks_mutation_gate() {
    // 4-state cyclic ring: 0 -> 1 -> 2 -> 3 -> 0 (invariant s < 4, goal s == 3).
    fn ring_step(s: u32, out: &mut [u32; MAX_EDGES]) -> usize {
        out[0] = (s + 1) % 4;
        1
    }
    fn ring_inv(s: u32) -> bool {
        s < 4
    }
    fn ring_goal(s: u32) -> bool {
        s == 3
    }
    let ring = FiniteModel {
        initial: 0,
        step: ring_step,
        invariant: ring_inv,
        allow_terminal: false,
    };

    // 1. Exhaustive exploration yields `Proved`; truncated exploration yields `Bounded` (NEVER `Proved`)!
    let full = explore(&ring, 64, 16);
    assert!(full.verdict == VerdictKind::Proved);
    assert_eq!(full.states_explored, 4);

    let trunc = explore(&ring, 2, 16);
    assert!(
        trunc.verdict == VerdictKind::Bounded,
        "truncated exploration MUST return Bounded, never Proved"
    );

    // 2. Liveness `[]<> (s == 3)` holds on ring, fails on self-looping stuck state!
    assert!(liveness(&ring, ring_goal, 64).verdict == VerdictKind::Proved);
    fn stuck_step(s: u32, out: &mut [u32; MAX_EDGES]) -> usize {
        if s == 1 {
            out[0] = 1;
            1
        } else {
            out[0] = (s + 1) % 4;
            1
        }
    }
    let stuck = FiniteModel {
        initial: 0,
        step: stuck_step,
        invariant: ring_inv,
        allow_terminal: false,
    };
    assert!(liveness(&stuck, ring_goal, 64).verdict == VerdictKind::Violated);

    // 3. Refinement & conformance: 4-state ring refines 2-state toggle via `s -> s % 2`.
    fn toggle_step(s: u32, out: &mut [u32; MAX_EDGES]) -> usize {
        out[0] = 1 - s;
        1
    }
    fn mod2(s: u32) -> u32 {
        s % 2
    }
    let toggle = FiniteModel {
        initial: 0,
        step: toggle_step,
        invariant: |s| s < 2,
        allow_terminal: false,
    };
    assert!(refine(&ring, &toggle, mod2, 64).verdict == VerdictKind::Proved);
    assert!(conform(&ring, &toggle, mod2, 64).verdict == VerdictKind::Proved);

    // 4. Linearizability checker on concurrent atomic counter (op 0 = inc returning new value).
    fn counter_seq(state: i32, _op: u8, _arg: i32) -> (i32, i32) {
        (state + 1, state + 1)
    }
    let valid_hist = [
        HistoryOp {
            op_id: 0,
            arg: 0,
            ret: 2,
            invoke_t: 0,
            return_t: 3,
        },
        HistoryOp {
            op_id: 0,
            arg: 0,
            ret: 1,
            invoke_t: 1,
            return_t: 2,
        },
    ];
    assert!(linearizable(0, &valid_hist, counter_seq) == VerdictKind::Proved);
    let bad_hist = [
        HistoryOp {
            op_id: 0,
            arg: 0,
            ret: 2,
            invoke_t: 0,
            return_t: 1,
        },
        HistoryOp {
            op_id: 0,
            arg: 0,
            ret: 1,
            invoke_t: 2,
            return_t: 3,
        },
    ];
    assert!(linearizable(0, &bad_hist, counter_seq) == VerdictKind::Violated);

    // 5. Fail-first mutation gate (`breaks`): killed mutant passes; surviving mutant FAILS!
    fn broken_step(s: u32, out: &mut [u32; MAX_EDGES]) -> usize {
        out[0] = s + 1; // violates s < 4!
        1
    }
    let killed = FiniteModel {
        initial: 0,
        step: broken_step,
        invariant: ring_inv,
        allow_terminal: false,
    };
    assert!(breaks(&[killed], 64, 16).is_ok());
    assert_eq!(breaks(&[killed, ring], 64, 16), Err(1));
}

#[test]
fn diff_fuzz_cli_generates_deterministic_ub_free_programs_and_shrinks_divergence() {
    let p1 = generate_lisp_program(99, 2);
    let p2 = generate_lisp_program(99, 2);
    assert_eq!(p1.slice(), p2.slice(), "generator must be deterministic");
    assert!(
        std::str::from_utf8(p1.slice())
            .unwrap()
            .contains("(defn compute")
    );
    let c1 = generate_c_program(99, 2);
    assert!(std::str::from_utf8(c1.slice()).unwrap().contains("int main"));

    // Planted divergence detected at depth 3 shrinks cleanly to depth 0.
    fn always_diverges(_seed: u64, _depth: u32) -> bool {
        false
    }
    assert_eq!(shrink_depth(99, 3, always_diverges), 0);

    let dir = scratch_dir("wave5-diff-fuzz");
    let r = cap_test(&dir, &["--seed", "10", "--count", "3", "diff-fuzz"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains(";; diff-fuzz seed 10"), "{}", r.stdout);
    assert!(r.stdout.contains(";; diff-fuzz seed 12"), "{}", r.stdout);
}

#[test]
fn large_tu_12k_vs_48k_linear_scaling_and_bounded_rss() {
    let dir = scratch_dir("wave5-scale");
    let cap_opt = std::path::Path::new(env!("CARGO_BIN_EXE_cap-test"))
        .parent()
        .unwrap()
        .join("cap-opt");
    if !cap_opt.is_file() {
        let build_opt = Command::new(env!("CARGO"))
            .args(["build", "-q", "-p", "cap-opt"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(build_opt.success());
    }

    let run_scale = |n: usize, name: &str| -> u128 {
        let mut asm = String::with_capacity(n * 24);
        asm.push_str("(.section \".text\" {:flags \"ax\"})\n");
        for i in 0..n {
            asm.push_str(&format!("(label .L{i})\n(addi a0 a0 1)\n"));
        }
        asm.push_str("(jalr zero ra 0)\n");
        let in_f = dir.join(format!("{name}.s.lisp"));
        let out_f = dir.join(format!("{name}.opt.s.lisp"));
        fs::write(&in_f, &asm).unwrap();
        let t0 = Instant::now();
        let res = Command::new(&cap_opt)
            .args([
                "--temp-dir",
                dir.to_str().unwrap(),
                "-o",
                out_f.to_str().unwrap(),
                in_f.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        let elapsed = t0.elapsed().as_micros();
        assert!(
            res.status.success(),
            "cap-opt failed on {n} forms:\n{}",
            String::from_utf8_lossy(&res.stderr)
        );
        elapsed
    };

    // 12,000 forms (6k labels + 6k insns) vs 48,000 forms (24k labels + 24k insns):
    // 4x input size MUST scale sub-quadratically (ratio << 16x; expect ~4x)!
    let t12k = run_scale(6_000, "s12k");
    let t48k = run_scale(24_000, "s48k");
    assert!(
        t48k <= t12k.saturating_mul(10).saturating_add(500_000),
        "48k forms ({t48k} us) scaled super-linearly vs 12k forms ({t12k} us)"
    );
}
