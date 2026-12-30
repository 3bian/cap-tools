// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod rvwmo;
mod wave4;

use cap_common::system::system::System;
use cap_common_riscv::encoding::order::{SLOTS, of};
use cap_common_riscv::encoding::word::place;
use cap_common_riscv::tables::set::Set;
use cap_kernel::check::{Context, Reject, Stats};
use cap_kernel::program::check_script;
use cap_kernel::rv64::{
    CapParam, Exploration, ObligationKind, TargetIsa, explore_function_isa, load_target_set,
};

fn unwrap_ok<T>(res: Result<T, Reject>) -> T {
    match res {
        Ok(v) => v,
        Err(e) => panic!(
            "unexpected Reject: {}",
            String::from_utf8_lossy(e.message())
        ),
    }
}

fn expect_ok(res: Result<Stats, Reject>) -> Stats {
    match res {
        Ok(s) => s,
        Err(e) => panic!(
            "expected valid proof to pass, got: {}",
            String::from_utf8_lossy(e.message())
        ),
    }
}

fn expect_err(res: Result<Stats, Reject>, want: Reject) {
    match res {
        Ok(_) => panic!("expected proof rejection, but kernel accepted it!"),
        Err(e) => assert!(
            e == want,
            "expected {}, got {}",
            String::from_utf8_lossy(want.message()),
            String::from_utf8_lossy(e.message())
        ),
    }
}

#[test]
fn valid_farkas_linear_arithmetic_passes() {
    let mut sys = System::new();
    let script = br#"
(theorem inc-post
  :hyps [(>= x 0) (<= x 100) (= result (+ x 1))]
  :goal (>= result x)
  :proof (farkas [(2 :ge 1)] 1))
"#;
    let stats = expect_ok(check_script(&mut sys, script, false));
    assert_eq!(stats.checked, 1);
    assert_eq!(stats.axioms, 0);
}

#[test]
fn forged_farkas_negative_weight_is_rejected() {
    let mut sys = System::new();
    let script = br#"
(theorem forged
  :hyps [(>= x 0)]
  :goal (<= x -1)
  :proof (farkas [(0 -1)] 1))
"#;
    expect_err(check_script(&mut sys, script, false), Reject::BadWeight);
}

#[test]
fn forged_farkas_nonzero_variable_coefficient_is_rejected() {
    let mut sys = System::new();
    let script = br#"
(theorem forged-coeff
  :hyps [(>= x 0)]
  :goal (>= x 10)
  :proof (farkas [(0 1)] 1))
"#;
    expect_err(
        check_script(&mut sys, script, false),
        Reject::NotContradiction,
    );
}

#[test]
fn ite_branch_and_farkas_prove_clamp_bounds() {
    let mut sys = System::new();
    let script = br#"
(theorem clamp-lo
  :hyps [(<= lo hi)]
  :goal (>= (ite (< x lo) lo (ite (> x hi) hi x)) lo)
  :proof
    (ite-branch (< x lo)
      (farkas [] 1)
      (ite-branch (> x hi)
        (farkas [(0 1)] 1)
        (farkas [(1 1)] 1))))
"#;
    let stats = expect_ok(check_script(&mut sys, script, false));
    assert_eq!(stats.checked, 1);
}

#[test]
fn axiom_rejected_by_default_and_counted_when_enabled() {
    let mut sys = System::new();
    let script = br#"
(theorem trusted-lemma
  :hyps []
  :goal (= x y)
  :proof (axiom external-lemma))
"#;
    expect_err(
        check_script(&mut sys, script, false),
        Reject::AxiomDisallowed,
    );
    let stats = expect_ok(check_script(&mut sys, script, true));
    assert_eq!(stats.checked, 1);
    assert_eq!(stats.axioms, 1);
}

fn encode_insn(set: &Set, mnemonic: &[u8], vals: &[i64]) -> Vec<u8> {
    let mut found = None;
    let mut i = 0;
    while i < set.row_count {
        let r = set.rows[i];
        if r.usable && r.replaced_by == u16::MAX && r.name.get() == mnemonic {
            found = Some(i);
            break;
        }
        i += 1;
    }
    let r = found.unwrap_or_else(|| {
        panic!(
            "usable row `{}` not found",
            String::from_utf8_lossy(mnemonic)
        )
    });
    let order = of(set, r);
    let mut slots = [0i64; SLOTS];
    for (k, &v) in vals.iter().enumerate() {
        slots[k] = v;
    }
    let word = place(set, r, &order, &slots)
        .unwrap_or_else(|_| panic!("failed to encode `{}`", String::from_utf8_lossy(mnemonic)));
    if set.rows[r].wide {
        word.to_le_bytes().to_vec()
    } else {
        (word as u16).to_le_bytes().to_vec()
    }
}

#[test]
fn rvy_capability_bounds_narrowing_proves_and_rejects_oob() {
    let mut sys = System::new();
    let mut set = Box::new(Set::new());
    load_target_set(&mut sys, TargetIsa::Rv64Imcy, &mut set).unwrap_or_else(|e| {
        panic!(
            "load_target_set failed: {}",
            String::from_utf8_lossy(e.message())
        )
    });

    let mut code = Vec::new();
    code.extend(encode_insn(&set, b"yaddi", &[10, 10, 16]));
    code.extend(encode_insn(&set, b"ybndsw", &[10, 10, 11]));
    code.extend(encode_insn(&set, b"ylenr", &[10, 10]));
    code.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));

    let mut ctx = Context::new();
    let b0 = ctx.exprs.var(b"b0").unwrap();
    let t0 = ctx.exprs.var(b"t0").unwrap();
    let len = ctx.exprs.var(b"len").unwrap();
    let perms = ctx.exprs.var(b"p0").unwrap();
    let p_dummy = ctx.exprs.var(b"cap_in").unwrap();

    let mut pos = 0;
    let h0 = ctx.exprs.parse(b"(>= len 0)", &mut pos).unwrap();
    pos = 0;
    let h1 = ctx
        .exprs
        .parse(b"(<= (+ (+ b0 16) len) t0)", &mut pos)
        .unwrap();

    let cap_in = CapParam {
        reg: 10,
        base: b0,
        top: t0,
        addr: b0,
        perms,
    };
    let mut exp = Exploration::new();
    explore_function_isa(
        &set,
        TargetIsa::Rv64Imcy,
        &code,
        &mut ctx.exprs,
        &[p_dummy, len],
        &[cap_in],
        &[h0, h1],
        len,
        &mut exp,
    )
    .unwrap_or_else(|e| {
        panic!(
            "explore_function_isa failed: {}",
            String::from_utf8_lossy(e.message())
        )
    });

    assert_eq!(exp.count, 4);
    assert!(exp.obligations[0].kind == ObligationKind::CapBounds);
    assert!(exp.obligations[1].kind == ObligationKind::CapBounds);
    assert!(exp.obligations[2].kind == ObligationKind::CapBounds);
    assert!(exp.obligations[3].kind == ObligationKind::ReturnMatches);

    let proofs: [&[u8]; 4] = [
        b"(assume 0)",
        b"(farkas [] 1)",
        b"(assume 1)",
        b"(eq-split (farkas [] 1) (farkas [] 1))",
    ];
    for (k, proof) in proofs.iter().enumerate() {
        ctx.hyps = exp.obligations[k].hyps;
        ctx.hyp_count = exp.obligations[k].hyp_count;
        ctx.verify(exp.obligations[k].goal, proof)
            .unwrap_or_else(|e| {
                panic!(
                    "obligation {k} failed: {}",
                    String::from_utf8_lossy(e.message())
                )
            });
    }

    ctx.hyps = exp.obligations[2].hyps;
    ctx.hyp_count = 1;
    assert!(
        ctx.verify(exp.obligations[2].goal, b"(farkas [(0 1)] 1)")
            .is_err()
    );
}

#[test]
fn cheriot_capability_bounds_and_cleartag_proof() {
    let mut sys = System::new();
    let mut set = Box::new(Set::new());
    load_target_set(&mut sys, TargetIsa::Cheriot, &mut set).unwrap_or_else(|e| {
        panic!(
            "load_target_set cheriot failed: {}",
            String::from_utf8_lossy(e.message())
        )
    });

    let mut code = Vec::new();
    code.extend(encode_insn(&set, b"cincaddrimm", &[10, 10, 8]));
    code.extend(encode_insn(&set, b"csetboundsexact", &[10, 10, 11]));
    code.extend(encode_insn(&set, b"ccleartag", &[11, 10]));
    code.extend(encode_insn(&set, b"cgettag", &[10, 11]));
    code.extend(encode_insn(&set, b"cjalr", &[0, 1, 0]));

    let mut ctx = Context::new();
    let b0 = ctx.exprs.var(b"b0").unwrap();
    let t0 = ctx.exprs.var(b"t0").unwrap();
    let len = ctx.exprs.var(b"len").unwrap();
    let perms = ctx.exprs.var(b"p0").unwrap();
    let p_dummy = ctx.exprs.var(b"cap_in").unwrap();
    let zero = ctx.exprs.int(0).unwrap();

    let mut pos = 0;
    let h0 = ctx.exprs.parse(b"(>= len 0)", &mut pos).unwrap();
    pos = 0;
    let h1 = ctx
        .exprs
        .parse(b"(<= (+ (+ b0 8) len) t0)", &mut pos)
        .unwrap();

    let cap_in = CapParam {
        reg: 10,
        base: b0,
        top: t0,
        addr: b0,
        perms,
    };
    let mut exp = Exploration::new();
    explore_function_isa(
        &set,
        TargetIsa::Cheriot,
        &code,
        &mut ctx.exprs,
        &[p_dummy, len],
        &[cap_in],
        &[h0, h1],
        zero,
        &mut exp,
    )
    .unwrap_or_else(|e| {
        panic!(
            "explore_function_isa cheriot failed: {}",
            String::from_utf8_lossy(e.message())
        )
    });

    assert_eq!(exp.count, 4);
    let proofs: [&[u8]; 4] = [b"(assume 0)", b"(farkas [] 1)", b"(assume 1)", b"(refl)"];
    for (k, proof) in proofs.iter().enumerate() {
        ctx.hyps = exp.obligations[k].hyps;
        ctx.hyp_count = exp.obligations[k].hyp_count;
        ctx.verify(exp.obligations[k].goal, proof)
            .unwrap_or_else(|e| {
                panic!(
                    "cheriot obligation {k} failed: {}",
                    String::from_utf8_lossy(e.message())
                )
            });
    }
}

#[test]
fn loop_induct_proves_multi_var_loop_and_rejects_stale_hyp() {
    let mut sys = System::new();
    let valid = br#"
(theorem count-loop
  :hyps [(>= n 0) (= i 0)]
  :goal (= acc (* 2 n))
  :proof (loop-induct [(i 0 (+ i 1)) (acc 0 (+ acc 2))]
           (< i n)
           (and (>= i 0) (and (<= i n) (= acc (* 2 i))))
           (and-intro (const-eval) (and-intro (farkas [(0 1)] 1) (const-eval)))
           (and-elim-l 1 (and-elim-r 1 (and-elim-l 4 (and-elim-r 4
             (and-intro (farkas [(3 1)] 1)
               (and-intro (farkas [(2 1)] 1)
                 (eq-split (farkas [(6 :le 1)] 1) (farkas [(6 :ge 1)] 1))))))))
           (and-elim-l 1 (and-elim-r 1 (and-elim-l 4 (and-elim-r 4
             (eq-split (farkas [(5 2) (6 :le 1)] 1)
                       (farkas [(2 2) (6 :ge 1)] 1))))))))
"#;
    let stats = check_script(&mut sys, valid, false).unwrap_or_else(|e| {
        panic!(
            "valid loop-induct rejected: {}",
            String::from_utf8_lossy(e.message())
        )
    });
    assert_eq!(stats.checked, 1);

    let forged = br#"
(theorem stale-loop-var
  :hyps [(>= n 0) (= i 0)]
  :goal (= i 0)
  :proof (loop-induct [(i 0 (+ i 1))]
           (< i n)
           (>= i 0)
           (farkas [] 1)
           (farkas [(1 1)] 1)
           (assume 1)))
"#;
    assert!(
        check_script(&mut sys, forged, false).is_err(),
        "stale mutated-variable hypothesis must NOT leak across loop-induct!"
    );
}

#[test]
fn bv_lemma_and_disjunction_rules_prove_mask_shift_align_and_disjoint() {
    let mut sys = System::new();
    let script = br#"
(theorem ring-mask
  :hyps [(>= idx 0)]
  :goal (< (band idx 15) 16)
  :proof (bv-lemma and-mask idx 15 (assume 0) (farkas [(2 1)] 1)))

(theorem midpoint-in-bounds
  :hyps [(>= lo 0) (<= lo hi)]
  :goal (and (>= (+ lo (shr (- hi lo) 1)) lo)
             (<= (+ lo (shr (- hi lo) 1)) hi))
  :proof (bv-lemma shr-div (- hi lo) 1 (farkas [(1 1)] 1)
           (and-intro (farkas [(2 1)] 1)
                      (farkas [(1 1) (3 1)] 2))))

(theorem aligned-ptr-step
  :hyps [(= (band base 7) 0)]
  :goal (= (band (+ base (* idx 8)) 7) 0)
  :proof (bv-lemma aligned-step base idx 3 (assume 0) (assume 1)))

(theorem copy-disjoint-intro
  :hyps [(<= (+ dst n) src)]
  :goal (or (<= (+ dst n) src) (<= (+ src n) dst))
  :proof (or-intro-l (assume 0)))

(theorem copy-disjoint-elim
  :hyps [(or (<= (+ a 4) b) (<= (+ b 4) a))]
  :goal (!= a b)
  :proof (or-elim 0 (farkas [(1 1)] :ge 1) (farkas [(1 1)] :le 1)))
"#;
    let stats = check_script(&mut sys, script, false).unwrap_or_else(|e| {
        panic!(
            "bv-lemma/disjunction script rejected: {}",
            String::from_utf8_lossy(e.message())
        )
    });
    assert_eq!(stats.checked, 5);

    let forged = br#"
(theorem forged-shr
  :hyps []
  :goal (>= (shr x 1) 0)
  :proof (bv-lemma shr-div x 1 (farkas [] 1) (assume 0)))
"#;
    assert!(check_script(&mut sys, forged, false).is_err());
}

#[test]
fn rv64_cut_points_and_callee_contracts_verify_loop_and_non_leaf() {
    use cap_kernel::rv64::{CalleeContract, CutPoint, explore_function_ext, load_rv64_set};

    let mut sys = System::new();
    let mut set = Box::new(Set::new());
    load_rv64_set(&mut sys, &mut set).unwrap_or_else(|e| {
        panic!(
            "load_rv64_set failed: {}",
            String::from_utf8_lossy(e.message())
        )
    });

    let mut loop_code = Vec::new();
    loop_code.extend(encode_insn(&set, b"addi", &[11, 0, 0]));
    loop_code.extend(encode_insn(&set, b"bge", &[11, 10, 12]));
    loop_code.extend(encode_insn(&set, b"addi", &[11, 11, 1]));
    loop_code.extend(encode_insn(&set, b"jal", &[0, -8]));
    loop_code.extend(encode_insn(&set, b"addi", &[10, 11, 0]));
    loop_code.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));

    let mut ctx = Context::new();
    let n = ctx.exprs.var(b"n").unwrap();
    let acc = ctx.exprs.var(b"acc").unwrap();
    let mut p = 0;
    let pre_n = ctx.exprs.parse(b"(>= n 0)", &mut p).unwrap();
    p = 0;
    let inv = ctx
        .exprs
        .parse(b"(and (>= acc 0) (<= acc n))", &mut p)
        .unwrap();
    let mut cut = CutPoint::empty();
    cut.pc = 4;
    cut.regs[0] = (11, acc);
    cut.reg_count = 1;
    cut.inv = inv;

    let mut exp = Exploration::new();
    explore_function_ext(
        &set,
        TargetIsa::Rv64Imc,
        &loop_code,
        &mut ctx.exprs,
        &[n],
        &[],
        &[pre_n],
        &[cut],
        &[],
        n,
        &mut exp,
    )
    .unwrap_or_else(|e| {
        panic!(
            "cut-point loop exploration failed: {}",
            String::from_utf8_lossy(e.message())
        )
    });
    assert_eq!(exp.count, 3);
    assert!(exp.obligations[0].kind == ObligationKind::CutInvariant);
    assert!(exp.obligations[1].kind == ObligationKind::ReturnMatches);
    assert!(exp.obligations[2].kind == ObligationKind::CutInvariant);

    let loop_proofs: [&[u8]; 3] = [
        b"(and-elim-l 1 (and-elim-r 1 (and-intro (farkas [(3 1)] 1) (farkas [(2 1)] 1))))",
        b"(and-elim-l 1 (and-elim-r 1 (eq-split (farkas [(4 1)] 1) (farkas [(2 1)] 1))))",
        b"(and-intro (const-eval) (farkas [(0 1)] 1))",
    ];
    for (k, proof) in loop_proofs.iter().enumerate() {
        ctx.hyps = exp.obligations[k].hyps;
        ctx.hyp_count = exp.obligations[k].hyp_count;
        ctx.verify(exp.obligations[k].goal, proof)
            .unwrap_or_else(|e| {
                panic!(
                    "cut-point obligation {k} failed: {}",
                    String::from_utf8_lossy(e.message())
                )
            });
    }

    let mut call_code = Vec::new();
    call_code.extend(encode_insn(&set, b"addi", &[2, 2, -16]));
    call_code.extend(encode_insn(&set, b"sd", &[1, 2, 8]));
    call_code.extend(encode_insn(&set, b"addi", &[10, 10, 1]));
    call_code.extend(encode_insn(&set, b"jal", &[1, 0]));
    call_code.extend(encode_insn(&set, b"ld", &[1, 2, 8]));
    call_code.extend(encode_insn(&set, b"addi", &[2, 2, 16]));
    call_code.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));

    let mut ctx2 = Context::new();
    let x = ctx2.exprs.var(b"x").unwrap();
    let _arg0 = ctx2.exprs.var(b"arg0").unwrap();
    let call_ret = ctx2.exprs.var(b"r0").unwrap();
    p = 0;
    let pre_x = ctx2.exprs.parse(b"(>= x 0)", &mut p).unwrap();
    p = 0;
    let c_pre = ctx2.exprs.parse(b"(>= arg0 1)", &mut p).unwrap();
    p = 0;
    let c_post = ctx2.exprs.parse(b"(= r0 (* 2 arg0))", &mut p).unwrap();
    p = 0;
    let spec = ctx2.exprs.parse(b"(+ (* 2 x) 2)", &mut p).unwrap();

    let mut callee = CalleeContract::empty();
    callee.call_pc = 12;
    callee.pre[0] = c_pre;
    callee.pre_count = 1;
    callee.post[0] = c_post;
    callee.post_count = 1;
    callee.ret_var = call_ret;

    let mut exp2 = Exploration::new();
    explore_function_ext(
        &set,
        TargetIsa::Rv64Imc,
        &call_code,
        &mut ctx2.exprs,
        &[x],
        &[],
        &[pre_x],
        &[],
        &[callee],
        spec,
        &mut exp2,
    )
    .unwrap_or_else(|e| {
        panic!(
            "callee-contract exploration failed: {}",
            String::from_utf8_lossy(e.message())
        )
    });
    assert_eq!(exp2.count, 2);
    assert!(exp2.obligations[0].kind == ObligationKind::CalleePre);
    assert!(exp2.obligations[1].kind == ObligationKind::ReturnMatches);
    let call_proofs: [&[u8]; 2] = [
        b"(farkas [(0 1)] 1)",
        b"(eq-split (farkas [(1 :le 1)] 1) (farkas [(1 :ge 1)] 1))",
    ];
    for (k, proof) in call_proofs.iter().enumerate() {
        ctx2.hyps = exp2.obligations[k].hyps;
        ctx2.hyp_count = exp2.obligations[k].hyp_count;
        ctx2.verify(exp2.obligations[k].goal, proof)
            .unwrap_or_else(|e| {
                panic!(
                    "callee obligation {k} failed: {}",
                    String::from_utf8_lossy(e.message())
                )
            });
    }
}

#[test]
fn reject_variants_syntax_unknown_rule_bad_index_bad_goal_and_const_eval() {
    let mut sys = System::new();

    expect_err(check_script(&mut sys, b"(theorem t", false), Reject::Syntax);
    expect_err(
        check_script(&mut sys, b"(theorem t :hyps [] :goal (= x x))", false),
        Reject::Syntax,
    );
    expect_err(
        check_script(&mut sys, b"(bogus-form)", false),
        Reject::Syntax,
    );
    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [] :goal (= x x) :proof (refl)) trailing",
            false,
        ),
        Reject::Syntax,
    );

    let mut ctx = Context::new();
    let mut pos = 0;
    let eq_xx = ctx.exprs.parse(b"(= x x)", &mut pos).unwrap();
    assert!(ctx.verify(eq_xx, b"(refl) (refl)") == Err(Reject::Syntax));

    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [] :goal (= x x) :proof (magic-oracle))",
            false,
        ),
        Reject::UnknownRule,
    );
    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [(>= x 0)] :goal (>= x 0) :proof (bv-lemma bogus-kind x 1 (assume 0)))",
            false,
        ),
        Reject::UnknownRule,
    );

    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [(>= x 0)] :goal (>= x 0) :proof (assume 5))",
            false,
        ),
        Reject::BadIndex,
    );
    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [(>= x 0)] :goal (>= x 0) :proof (assume -1))",
            false,
        ),
        Reject::BadIndex,
    );
    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [(>= x 0)] :goal (>= x 0) :proof (and-elim-l 3 (assume 0)))",
            false,
        ),
        Reject::BadIndex,
    );
    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [(>= x 0)] :goal (>= x 0) :proof (farkas [(9 1)] 1))",
            false,
        ),
        Reject::BadIndex,
    );

    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [] :goal (= x y) :proof (refl))",
            false,
        ),
        Reject::BadGoal,
    );
    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [(>= x 0)] :goal (>= y 0) :proof (assume 0))",
            false,
        ),
        Reject::BadGoal,
    );
    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [] :goal (>= x 0) :proof (and-intro (refl) (refl)))",
            false,
        ),
        Reject::BadGoal,
    );
    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [] :goal (<= x y) :proof (eq-split (farkas [] 1) (farkas [] 1)))",
            false,
        ),
        Reject::BadGoal,
    );
    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [] :goal (>= x 0) :proof (or-intro-l (refl)))",
            false,
        ),
        Reject::BadGoal,
    );

    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [] :goal (= 1 2) :proof (const-eval))",
            false,
        ),
        Reject::ConstEvalFailed,
    );
    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [] :goal (= x x) :proof (const-eval))",
            false,
        ),
        Reject::ConstEvalFailed,
    );
}

#[test]
fn reject_variants_overflow_not_linear_depth_bad_weight_and_mutated_certs() {
    let mut sys = System::new();

    let overflow_script = br#"
(theorem overflow-farkas
  :hyps [(<= (* 2 x) 1)]
  :goal (<= x 0)
  :proof (farkas [(0 170141183460469231731687303715884105727)] 1))
"#;
    expect_err(
        check_script(&mut sys, overflow_script, false),
        Reject::Overflow,
    );

    let nonlinear_script = br#"
(theorem nonlinear
  :hyps [(<= (* x y) 1)]
  :goal (<= x 1)
  :proof (farkas [(0 1)] 1))
"#;
    expect_err(
        check_script(&mut sys, nonlinear_script, false),
        Reject::NotLinear,
    );

    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [(>= x 0)] :goal (>= x 0) :proof (farkas [(0 1)] -1))",
            false,
        ),
        Reject::BadWeight,
    );
    expect_err(
        check_script(
            &mut sys,
            b"(theorem t :hyps [(>= x 0)] :goal (>= x 0) :proof (farkas [(0 bogus)] 1))",
            false,
        ),
        Reject::BadWeight,
    );

    let mut deep = String::from("(theorem deep :hyps [(>= x 0)] :goal (>= x 0) :proof ");
    for _ in 0..70 {
        deep.push_str("(case-split true ");
    }
    deep.push_str("(assume 0)");
    for _ in 0..70 {
        deep.push_str(" (assume 0))");
    }
    deep.push(')');
    expect_err(
        check_script(&mut sys, deep.as_bytes(), false),
        Reject::DepthExceeded,
    );

    let wrong_eq_dir = br#"
(theorem mutated-dir
  :hyps [(>= x 0) (<= x 100) (= result (+ x 1))]
  :goal (>= result x)
  :proof (farkas [(2 :le 1)] 1))
"#;
    expect_err(
        check_script(&mut sys, wrong_eq_dir, false),
        Reject::NotContradiction,
    );
    let swapped_idx = br#"
(theorem mutated-idx
  :hyps [(>= x 0) (<= x 100) (= result (+ x 1))]
  :goal (>= result x)
  :proof (farkas [(0 1)] 1))
"#;
    expect_err(
        check_script(&mut sys, swapped_idx, false),
        Reject::NotContradiction,
    );
}

#[test]
fn unsigned_comparisons_require_non_negativity_and_reject_negative_or_unknown() {
    use cap_kernel::rv64::{explore_function, load_rv64_set};

    let mut sys = System::new();
    let mut set = Box::new(Set::new());
    unwrap_ok(load_rv64_set(&mut sys, &mut set));

    let mut bltu_code = Vec::new();
    bltu_code.extend(encode_insn(&set, b"bltu", &[10, 11, 12]));
    bltu_code.extend(encode_insn(&set, b"addi", &[10, 0, 0]));
    bltu_code.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));
    bltu_code.extend(encode_insn(&set, b"addi", &[10, 0, 1]));
    bltu_code.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));

    let mut ctx_ok = Context::new();
    let x = ctx_ok.exprs.var(b"x").unwrap();
    let y = ctx_ok.exprs.var(b"y").unwrap();
    let mut p = 0;
    let h_x = ctx_ok.exprs.parse(b"(>= x 0)", &mut p).unwrap();
    p = 0;
    let h_y = ctx_ok.exprs.parse(b"(>= y 0)", &mut p).unwrap();
    p = 0;
    let spec = ctx_ok.exprs.parse(b"(ite (< x y) 1 0)", &mut p).unwrap();
    let mut exp_ok = Exploration::new();
    unwrap_ok(explore_function(
        &set,
        &bltu_code,
        &mut ctx_ok.exprs,
        &[x, y],
        &[h_x, h_y],
        spec,
        &mut exp_ok,
    ));
    assert_eq!(exp_ok.count, 4);
    assert!(exp_ok.obligations[0].kind == ObligationKind::UnsignedNonNeg);
    assert!(exp_ok.obligations[1].kind == ObligationKind::UnsignedNonNeg);
    assert!(exp_ok.obligations[2].kind == ObligationKind::ReturnMatches);
    assert!(exp_ok.obligations[3].kind == ObligationKind::ReturnMatches);
    let ok_proofs: [&[u8]; 4] = [
        b"(assume 0)",
        b"(assume 1)",
        b"(ite-branch (< x y) (contra 2 3) (refl))",
        b"(ite-branch (< x y) (refl) (contra 2 3))",
    ];
    for (k, proof) in ok_proofs.iter().enumerate() {
        ctx_ok.hyps = exp_ok.obligations[k].hyps;
        ctx_ok.hyp_count = exp_ok.obligations[k].hyp_count;
        unwrap_ok(ctx_ok.verify(exp_ok.obligations[k].goal, proof));
    }

    let mut ctx_neg = Context::new();
    let x2 = ctx_neg.exprs.var(b"x").unwrap();
    let y2 = ctx_neg.exprs.var(b"y").unwrap();
    p = 0;
    let h_y2 = ctx_neg.exprs.parse(b"(>= y 0)", &mut p).unwrap();
    p = 0;
    let spec2 = ctx_neg.exprs.parse(b"(ite (< x y) 1 0)", &mut p).unwrap();
    let mut exp_neg = Exploration::new();
    unwrap_ok(explore_function(
        &set,
        &bltu_code,
        &mut ctx_neg.exprs,
        &[x2, y2],
        &[h_y2],
        spec2,
        &mut exp_neg,
    ));
    assert!(exp_neg.obligations[0].kind == ObligationKind::UnsignedNonNeg);
    ctx_neg.hyps = exp_neg.obligations[0].hyps;
    ctx_neg.hyp_count = exp_neg.obligations[0].hyp_count;
    assert!(
        ctx_neg.verify(exp_neg.obligations[0].goal, b"(farkas [] 1)")
            == Err(Reject::NotContradiction)
    );

    let mut sltu_code = Vec::new();
    sltu_code.extend(encode_insn(&set, b"sltu", &[11, 10, 11]));
    sltu_code.extend(encode_insn(&set, b"bne", &[11, 0, 12]));
    sltu_code.extend(encode_insn(&set, b"addi", &[10, 0, 0]));
    sltu_code.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));
    sltu_code.extend(encode_insn(&set, b"addi", &[10, 0, 1]));
    sltu_code.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));

    let mut ctx_s = Context::new();
    let xs = ctx_s.exprs.var(b"x").unwrap();
    let ys = ctx_s.exprs.var(b"y").unwrap();
    p = 0;
    let h_neg_x = ctx_s.exprs.parse(b"(< x 0)", &mut p).unwrap();
    p = 0;
    let h_pos_y = ctx_s.exprs.parse(b"(>= y 0)", &mut p).unwrap();
    p = 0;
    let spec_s = ctx_s.exprs.parse(b"(ite (< x y) 1 0)", &mut p).unwrap();
    let mut exp_s = Exploration::new();
    unwrap_ok(explore_function(
        &set,
        &sltu_code,
        &mut ctx_s.exprs,
        &[xs, ys],
        &[h_neg_x, h_pos_y],
        spec_s,
        &mut exp_s,
    ));
    assert!(exp_s.obligations[0].kind == ObligationKind::UnsignedNonNeg);
    ctx_s.hyps = exp_s.obligations[0].hyps;
    ctx_s.hyp_count = exp_s.obligations[0].hyp_count;
    assert!(
        ctx_s.verify(exp_s.obligations[0].goal, b"(farkas [(0 1)] 1)")
            == Err(Reject::NotContradiction)
    );

    let mut sltu_unk = Vec::new();
    sltu_unk.extend(encode_insn(&set, b"sltu", &[10, 10, 12]));
    sltu_unk.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));
    let mut ctx_u = Context::new();
    let xu = ctx_u.exprs.var(b"x").unwrap();
    let mut exp_u = Exploration::new();
    assert!(
        explore_function(
            &set,
            &sltu_unk,
            &mut ctx_u.exprs,
            &[xu],
            &[],
            xu,
            &mut exp_u
        ) == Err(Reject::Rv64Failed)
    );
}

#[test]
fn callee_contract_rejects_missing_ra_save_unknown_arg_ret_collision_and_bad_pre() {
    use cap_kernel::rv64::{CalleeContract, explore_function_ext, load_rv64_set};

    let mut sys = System::new();
    let mut set = Box::new(Set::new());
    unwrap_ok(load_rv64_set(&mut sys, &mut set));

    let mut no_ra_save = Vec::new();
    no_ra_save.extend(encode_insn(&set, b"addi", &[10, 10, 1]));
    no_ra_save.extend(encode_insn(&set, b"jal", &[1, 0]));
    no_ra_save.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));
    {
        let mut ctx = Context::new();
        let x = ctx.exprs.var(b"x").unwrap();
        let _arg0 = ctx.exprs.var(b"arg0").unwrap();
        let r0 = ctx.exprs.var(b"r0").unwrap();
        let mut p = 0;
        let pre_x = ctx.exprs.parse(b"(>= x 0)", &mut p).unwrap();
        p = 0;
        let c_pre = ctx.exprs.parse(b"(>= arg0 1)", &mut p).unwrap();
        p = 0;
        let c_post = ctx.exprs.parse(b"(= r0 (* 2 arg0))", &mut p).unwrap();
        p = 0;
        let spec = ctx.exprs.parse(b"(+ (* 2 x) 2)", &mut p).unwrap();
        let mut callee = CalleeContract::empty();
        callee.call_pc = 4;
        callee.pre[0] = c_pre;
        callee.pre_count = 1;
        callee.post[0] = c_post;
        callee.post_count = 1;
        callee.ret_var = r0;
        let mut exp = Exploration::new();
        assert!(
            explore_function_ext(
                &set,
                TargetIsa::Rv64Imc,
                &no_ra_save,
                &mut ctx.exprs,
                &[x],
                &[],
                &[pre_x],
                &[],
                &[callee],
                spec,
                &mut exp,
            ) == Err(Reject::Rv64Failed)
        );
    }

    let mut framed_call = Vec::new();
    framed_call.extend(encode_insn(&set, b"addi", &[2, 2, -16]));
    framed_call.extend(encode_insn(&set, b"sd", &[1, 2, 8]));
    framed_call.extend(encode_insn(&set, b"addi", &[10, 10, 1]));
    framed_call.extend(encode_insn(&set, b"jal", &[1, 0]));
    framed_call.extend(encode_insn(&set, b"ld", &[1, 2, 8]));
    framed_call.extend(encode_insn(&set, b"addi", &[2, 2, 16]));
    framed_call.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));

    {
        let mut ctx = Context::new();
        let x = ctx.exprs.var(b"x").unwrap();
        let _arg1 = ctx.exprs.var(b"arg1").unwrap();
        let r0 = ctx.exprs.var(b"r0").unwrap();
        let mut p = 0;
        let c_pre = ctx.exprs.parse(b"(>= arg1 0)", &mut p).unwrap();
        p = 0;
        let c_post = ctx.exprs.parse(b"(= r0 arg1)", &mut p).unwrap();
        let mut callee = CalleeContract::empty();
        callee.call_pc = 12;
        callee.pre[0] = c_pre;
        callee.pre_count = 1;
        callee.post[0] = c_post;
        callee.post_count = 1;
        callee.ret_var = r0;
        let mut exp = Exploration::new();
        assert!(
            explore_function_ext(
                &set,
                TargetIsa::Rv64Imc,
                &framed_call,
                &mut ctx.exprs,
                &[x],
                &[],
                &[],
                &[],
                &[callee],
                x,
                &mut exp,
            ) == Err(Reject::Rv64Failed)
        );
    }

    {
        let mut ctx = Context::new();
        let x = ctx.exprs.var(b"x").unwrap();
        let _arg0 = ctx.exprs.var(b"arg0").unwrap();
        let mut p = 0;
        let c_post = ctx.exprs.parse(b"(= x 42)", &mut p).unwrap();
        let mut callee = CalleeContract::empty();
        callee.call_pc = 12;
        callee.post[0] = c_post;
        callee.post_count = 1;
        callee.ret_var = x;
        let mut exp = Exploration::new();
        assert!(
            explore_function_ext(
                &set,
                TargetIsa::Rv64Imc,
                &framed_call,
                &mut ctx.exprs,
                &[x],
                &[],
                &[],
                &[],
                &[callee],
                x,
                &mut exp,
            ) == Err(Reject::Rv64Failed)
        );
    }

    {
        let mut ctx = Context::new();
        let x = ctx.exprs.var(b"x").unwrap();
        let _arg0 = ctx.exprs.var(b"arg0").unwrap();
        let r0 = ctx.exprs.var(b"r0").unwrap();
        let mut p = 0;
        let pre_x = ctx.exprs.parse(b"(>= x 0)", &mut p).unwrap();
        p = 0;
        let c_pre = ctx.exprs.parse(b"(>= arg0 10)", &mut p).unwrap();
        p = 0;
        let c_post = ctx.exprs.parse(b"(= r0 arg0)", &mut p).unwrap();
        let mut callee = CalleeContract::empty();
        callee.call_pc = 12;
        callee.pre[0] = c_pre;
        callee.pre_count = 1;
        callee.post[0] = c_post;
        callee.post_count = 1;
        callee.ret_var = r0;
        let mut exp = Exploration::new();
        unwrap_ok(explore_function_ext(
            &set,
            TargetIsa::Rv64Imc,
            &framed_call,
            &mut ctx.exprs,
            &[x],
            &[],
            &[pre_x],
            &[],
            &[callee],
            x,
            &mut exp,
        ));
        assert!(exp.obligations[0].kind == ObligationKind::CalleePre);
        ctx.hyps = exp.obligations[0].hyps;
        ctx.hyp_count = exp.obligations[0].hyp_count;
        assert!(
            ctx.verify(exp.obligations[0].goal, b"(farkas [(0 1)] 1)")
                == Err(Reject::NotContradiction)
        );
    }
}

#[test]
fn abi_callee_saved_sp_and_cut_point_violations_rejected() {
    use cap_kernel::rv64::{CutPoint, explore_function, explore_function_ext, load_rv64_set};

    let mut sys = System::new();
    let mut set = Box::new(Set::new());
    unwrap_ok(load_rv64_set(&mut sys, &mut set));

    let mut clobber_s0 = Vec::new();
    clobber_s0.extend(encode_insn(&set, b"addi", &[8, 0, 7]));
    clobber_s0.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));
    {
        let mut ctx = Context::new();
        let x = ctx.exprs.var(b"x").unwrap();
        let mut exp = Exploration::new();
        assert!(
            explore_function(&set, &clobber_s0, &mut ctx.exprs, &[x], &[], x, &mut exp)
                == Err(Reject::Rv64Failed)
        );
    }

    let mut bad_sp = Vec::new();
    bad_sp.extend(encode_insn(&set, b"addi", &[2, 2, -16]));
    bad_sp.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));
    {
        let mut ctx = Context::new();
        let x = ctx.exprs.var(b"x").unwrap();
        let mut exp = Exploration::new();
        assert!(
            explore_function(&set, &bad_sp, &mut ctx.exprs, &[x], &[], x, &mut exp)
                == Err(Reject::Rv64Failed)
        );
    }

    let mut cut_clobber_s0 = Vec::new();
    cut_clobber_s0.extend(encode_insn(&set, b"addi", &[8, 0, 99]));
    cut_clobber_s0.extend(encode_insn(&set, b"addi", &[11, 0, 0]));
    cut_clobber_s0.extend(encode_insn(&set, b"bge", &[11, 10, 12]));
    cut_clobber_s0.extend(encode_insn(&set, b"addi", &[11, 11, 1]));
    cut_clobber_s0.extend(encode_insn(&set, b"jal", &[0, -8]));
    cut_clobber_s0.extend(encode_insn(&set, b"addi", &[10, 11, 0]));
    cut_clobber_s0.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));
    {
        let mut ctx = Context::new();
        let n = ctx.exprs.var(b"n").unwrap();
        let acc = ctx.exprs.var(b"acc").unwrap();
        let mut p = 0;
        let pre_n = ctx.exprs.parse(b"(>= n 0)", &mut p).unwrap();
        p = 0;
        let inv = ctx
            .exprs
            .parse(b"(and (>= acc 0) (<= acc n))", &mut p)
            .unwrap();
        let mut cut = CutPoint::empty();
        cut.pc = 8;
        cut.regs[0] = (11, acc);
        cut.reg_count = 1;
        cut.inv = inv;
        let mut exp = Exploration::new();
        assert!(
            explore_function_ext(
                &set,
                TargetIsa::Rv64Imc,
                &cut_clobber_s0,
                &mut ctx.exprs,
                &[n],
                &[],
                &[pre_n],
                &[cut],
                &[],
                n,
                &mut exp,
            ) == Err(Reject::Rv64Failed)
        );
    }

    let mut cut_bad_sp = Vec::new();
    cut_bad_sp.extend(encode_insn(&set, b"addi", &[2, 2, -16]));
    cut_bad_sp.extend(encode_insn(&set, b"addi", &[11, 0, 0]));
    cut_bad_sp.extend(encode_insn(&set, b"bge", &[11, 10, 12]));
    cut_bad_sp.extend(encode_insn(&set, b"addi", &[11, 11, 1]));
    cut_bad_sp.extend(encode_insn(&set, b"jal", &[0, -8]));
    cut_bad_sp.extend(encode_insn(&set, b"addi", &[10, 11, 0]));
    cut_bad_sp.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));
    {
        let mut ctx = Context::new();
        let n = ctx.exprs.var(b"n").unwrap();
        let acc = ctx.exprs.var(b"acc").unwrap();
        let mut p = 0;
        let pre_n = ctx.exprs.parse(b"(>= n 0)", &mut p).unwrap();
        p = 0;
        let inv = ctx.exprs.parse(b"(>= acc 0)", &mut p).unwrap();
        let mut cut = CutPoint::empty();
        cut.pc = 8;
        cut.regs[0] = (11, acc);
        cut.reg_count = 1;
        cut.inv = inv;
        let mut exp = Exploration::new();
        assert!(
            explore_function_ext(
                &set,
                TargetIsa::Rv64Imc,
                &cut_bad_sp,
                &mut ctx.exprs,
                &[n],
                &[],
                &[pre_n],
                &[cut],
                &[],
                n,
                &mut exp,
            ) == Err(Reject::Rv64Failed)
        );
    }

    let mut bad_inv_loop = Vec::new();
    bad_inv_loop.extend(encode_insn(&set, b"addi", &[11, 0, -1]));
    bad_inv_loop.extend(encode_insn(&set, b"bge", &[11, 10, 12]));
    bad_inv_loop.extend(encode_insn(&set, b"addi", &[11, 11, 1]));
    bad_inv_loop.extend(encode_insn(&set, b"jal", &[0, -8]));
    bad_inv_loop.extend(encode_insn(&set, b"addi", &[10, 11, 0]));
    bad_inv_loop.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));
    {
        let mut ctx = Context::new();
        let n = ctx.exprs.var(b"n").unwrap();
        let acc = ctx.exprs.var(b"acc").unwrap();
        let mut p = 0;
        let pre_n = ctx.exprs.parse(b"(>= n 0)", &mut p).unwrap();
        p = 0;
        let inv = ctx.exprs.parse(b"(>= acc 0)", &mut p).unwrap();
        let mut cut = CutPoint::empty();
        cut.pc = 4;
        cut.regs[0] = (11, acc);
        cut.reg_count = 1;
        cut.inv = inv;
        let mut exp = Exploration::new();
        unwrap_ok(explore_function_ext(
            &set,
            TargetIsa::Rv64Imc,
            &bad_inv_loop,
            &mut ctx.exprs,
            &[n],
            &[],
            &[pre_n],
            &[cut],
            &[],
            n,
            &mut exp,
        ));
        let entry_ob = exp.obligations[2];
        assert!(entry_ob.kind == ObligationKind::CutInvariant);
        ctx.hyps = entry_ob.hyps;
        ctx.hyp_count = entry_ob.hyp_count;
        assert!(ctx.verify(entry_ob.goal, b"(const-eval)") == Err(Reject::ConstEvalFailed));
        assert!(ctx.verify(entry_ob.goal, b"(farkas [] 1)") == Err(Reject::NotContradiction));
    }
}

#[test]
fn reachable_ebreak_and_untagged_sealed_capability_rejected() {
    use cap_kernel::rv64::{explore_function, load_rv64_set};

    let mut sys = System::new();

    let mut rv_set = Box::new(Set::new());
    unwrap_ok(load_rv64_set(&mut sys, &mut rv_set));
    let mut trap_code = Vec::new();
    trap_code.extend(encode_insn(&rv_set, b"ebreak", &[]));
    trap_code.extend(encode_insn(&rv_set, b"jalr", &[0, 1, 0]));
    {
        let mut ctx = Context::new();
        let x = ctx.exprs.var(b"x").unwrap();
        let mut exp = Exploration::new();
        unwrap_ok(explore_function(
            &rv_set,
            &trap_code,
            &mut ctx.exprs,
            &[x],
            &[],
            x,
            &mut exp,
        ));
        assert_eq!(exp.count, 1);
        assert!(exp.obligations[0].kind == ObligationKind::TrapUnreachable);
        ctx.hyps = exp.obligations[0].hyps;
        ctx.hyp_count = exp.obligations[0].hyp_count;
        assert!(
            ctx.verify(exp.obligations[0].goal, b"(farkas [] 1)") == Err(Reject::NotContradiction)
        );
    }

    let mut ch_set = Box::new(Set::new());
    unwrap_ok(load_target_set(&mut sys, TargetIsa::Cheriot, &mut ch_set));
    let mut untagged_deref = Vec::new();
    untagged_deref.extend(encode_insn(&ch_set, b"ccleartag", &[10, 10]));
    untagged_deref.extend(encode_insn(&ch_set, b"lc", &[11, 10, 0]));
    untagged_deref.extend(encode_insn(&ch_set, b"cjalr", &[0, 1, 0]));
    {
        let mut ctx = Context::new();
        let b0 = ctx.exprs.var(b"b0").unwrap();
        let t0 = ctx.exprs.var(b"t0").unwrap();
        let perms = ctx.exprs.var(b"p0").unwrap();
        let cap_in = CapParam {
            reg: 10,
            base: b0,
            top: t0,
            addr: b0,
            perms,
        };
        let mut exp = Exploration::new();
        assert!(
            explore_function_isa(
                &ch_set,
                TargetIsa::Cheriot,
                &untagged_deref,
                &mut ctx.exprs,
                &[],
                &[cap_in],
                &[],
                b0,
                &mut exp,
            ) == Err(Reject::Rv64Failed)
        );
    }

    let mut rvy_set = Box::new(Set::new());
    unwrap_ok(load_target_set(&mut sys, TargetIsa::Rv64Imcy, &mut rvy_set));
    let mut sealed_narrow = Vec::new();
    sealed_narrow.extend(encode_insn(&rvy_set, b"yseale", &[10, 10]));
    sealed_narrow.extend(encode_insn(&rvy_set, b"ybndsw", &[10, 10, 11]));
    sealed_narrow.extend(encode_insn(&rvy_set, b"jalr", &[0, 1, 0]));
    {
        let mut ctx = Context::new();
        let b0 = ctx.exprs.var(b"b0").unwrap();
        let t0 = ctx.exprs.var(b"t0").unwrap();
        let len = ctx.exprs.var(b"len").unwrap();
        let perms = ctx.exprs.var(b"p0").unwrap();
        let p_dummy = ctx.exprs.var(b"cap_in").unwrap();
        let cap_in = CapParam {
            reg: 10,
            base: b0,
            top: t0,
            addr: b0,
            perms,
        };
        let mut exp = Exploration::new();
        assert!(
            explore_function_isa(
                &rvy_set,
                TargetIsa::Rv64Imcy,
                &sealed_narrow,
                &mut ctx.exprs,
                &[p_dummy, len],
                &[cap_in],
                &[],
                len,
                &mut exp,
            ) == Err(Reject::Rv64Failed)
        );
    }

    let mut sealed_deref = Vec::new();
    sealed_deref.extend(encode_insn(&rvy_set, b"yseale", &[10, 10]));
    sealed_deref.extend(encode_insn(&rvy_set, b"ly", &[11, 10, 0]));
    sealed_deref.extend(encode_insn(&rvy_set, b"jalr", &[0, 1, 0]));
    {
        let mut ctx = Context::new();
        let b0 = ctx.exprs.var(b"b0").unwrap();
        let t0 = ctx.exprs.var(b"t0").unwrap();
        let perms = ctx.exprs.var(b"p0").unwrap();
        let cap_in = CapParam {
            reg: 10,
            base: b0,
            top: t0,
            addr: b0,
            perms,
        };
        let mut exp = Exploration::new();
        assert!(
            explore_function_isa(
                &rvy_set,
                TargetIsa::Rv64Imcy,
                &sealed_deref,
                &mut ctx.exprs,
                &[],
                &[cap_in],
                &[],
                b0,
                &mut exp,
            ) == Err(Reject::Rv64Failed)
        );
    }
}

fn write_rv64_elf(path: &std::path::Path, sym_name: &[u8], code: &[u8]) {
    use cap_common::system::access::Access;
    use cap_common::window::output::Output;
    use cap_common_elf::binding::Binding;
    use cap_common_elf::flags::Flags;
    use cap_common_elf::header::Header;
    use cap_common_elf::section::Section;
    use cap_common_elf::section_type::SectionType;
    use cap_common_elf::strings::Strings;
    use cap_common_elf::symbol::Symbol;
    use cap_common_elf::writer::Writer;

    let mut sys = System::new();
    let temp = std::env::temp_dir();
    let temp_bytes = temp.to_string_lossy().as_bytes().to_vec();

    let mut strtab = Strings::new(&mut sys, &temp_bytes, 2).ok().unwrap();
    let sym_off = strtab.add(&mut sys, sym_name).ok().unwrap();
    let mut shstrtab = Strings::new(&mut sys, &temp_bytes, 2).ok().unwrap();
    let n_text = shstrtab.add(&mut sys, b".text").ok().unwrap();
    let n_symtab = shstrtab.add(&mut sys, b".symtab").ok().unwrap();
    let n_strtab = shstrtab.add(&mut sys, b".strtab").ok().unwrap();
    let n_shstrtab = shstrtab.add(&mut sys, b".shstrtab").ok().unwrap();

    let mut func_sym = Symbol::new(sym_off, Binding::Global, Symbol::FUNCTION, 1, 0);
    func_sym.size = code.len() as u64;
    let symbols = [Symbol::new(0, Binding::Local, 0, 0, 0), func_sym];
    let sym_size = Symbol::size(64) as u64;

    let mut hdr = Header::new(64, Header::RELOCATABLE);
    hdr.names = 4;
    let mut writer = Writer::new(&mut sys, &temp_bytes, 2, hdr).ok().unwrap();

    let s_text = Section::new(
        n_text,
        SectionType::Progbits,
        Flags::new(Flags::ALLOC | Flags::EXECUTE),
        code.len() as u64,
        4,
    );
    let _ = writer.section(&mut sys, &s_text).ok().unwrap();
    let mut s_symtab = Section::new(
        n_symtab,
        SectionType::Symtab,
        Flags::new(0),
        sym_size * symbols.len() as u64,
        8,
    );
    s_symtab.link = 3;
    s_symtab.info = 1;
    s_symtab.entry_size = sym_size;
    let _ = writer.section(&mut sys, &s_symtab).ok().unwrap();
    let s_strtab = Section::new(
        n_strtab,
        SectionType::Strtab,
        Flags::new(0),
        strtab.length(),
        1,
    );
    let _ = writer.section(&mut sys, &s_strtab).ok().unwrap();
    let s_shstrtab = Section::new(
        n_shstrtab,
        SectionType::Strtab,
        Flags::new(0),
        shstrtab.length(),
        1,
    );
    let _ = writer.section(&mut sys, &s_shstrtab).ok().unwrap();

    let path_bytes = path.to_string_lossy().as_bytes().to_vec();
    let fd = sys.open(&path_bytes, Access::Write).ok().unwrap();
    let mut out = Output::new(&mut sys, fd, 4).ok().unwrap();
    writer.header(&mut sys, &mut out).ok().unwrap();
    writer.start(&mut sys, &mut out, 1).ok().unwrap();
    writer.bytes(&mut sys, &mut out, code).ok().unwrap();
    writer.start(&mut sys, &mut out, 2).ok().unwrap();
    writer.symbols(&mut sys, &mut out, &symbols).ok().unwrap();
    writer.start(&mut sys, &mut out, 3).ok().unwrap();
    writer
        .strings(&mut sys, &mut out, &mut strtab)
        .ok()
        .unwrap();
    writer.start(&mut sys, &mut out, 4).ok().unwrap();
    writer
        .strings(&mut sys, &mut out, &mut shstrtab)
        .ok()
        .unwrap();
    writer.finish(&mut sys, &mut out).ok().unwrap();
    out.finish(&mut sys).ok().unwrap();
    sys.close(fd);
    strtab.finish(&mut sys);
    shstrtab.finish(&mut sys);
}

#[test]
fn script_level_rv64_refines_and_rv64_equiv_positive_and_negative() {
    let handle = std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(run_script_level_rv64_refines_and_equiv)
        .unwrap();
    handle.join().unwrap();
}

fn run_script_level_rv64_refines_and_equiv() {
    use cap_kernel::rv64::load_rv64_set;

    let mut sys = System::new();
    let mut set = Box::new(Set::new());
    unwrap_ok(load_rv64_set(&mut sys, &mut set));

    let mut code_before = Vec::new();
    code_before.extend(encode_insn(&set, b"addi", &[10, 10, 1]));
    code_before.extend(encode_insn(&set, b"addi", &[10, 10, 1]));
    code_before.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));

    let mut code_after_ok = Vec::new();
    code_after_ok.extend(encode_insn(&set, b"addi", &[10, 10, 2]));
    code_after_ok.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));

    let mut code_after_bad = Vec::new();
    code_after_bad.extend(encode_insn(&set, b"addi", &[10, 10, 3]));
    code_after_bad.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));

    let dir = std::env::temp_dir().join(format!("cap-kernel-elf-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p_before = dir.join("before.o");
    let p_after_ok = dir.join("after_ok.o");
    let p_after_bad = dir.join("after_bad.o");
    write_rv64_elf(&p_before, b"add2", &code_before);
    write_rv64_elf(&p_after_ok, b"add2", &code_after_ok);
    write_rv64_elf(&p_after_bad, b"add2", &code_after_bad);

    let s_before = p_before.to_string_lossy();
    let s_after_ok = p_after_ok.to_string_lossy();
    let s_after_bad = p_after_bad.to_string_lossy();

    let ok_refines = format!(
        "(rv64-refines :isa rv64imc :object \"{s_after_ok}\" :symbol add2 :params [x] :pre [] :spec (+ x 2) :proofs [(eq-split (farkas [] 1) (farkas [] 1))])"
    );
    let stats = expect_ok(check_script(&mut sys, ok_refines.as_bytes(), false));
    assert_eq!(stats.checked, 1);
    assert_eq!(stats.rv64_validated, 1);

    let bad_spec = format!(
        "(rv64-refines :isa rv64imc :object \"{s_after_ok}\" :symbol add2 :params [x] :pre [] :spec (+ x 3) :proofs [(eq-split (farkas [] 1) (farkas [] 1))])"
    );
    expect_err(
        check_script(&mut sys, bad_spec.as_bytes(), false),
        Reject::NotContradiction,
    );

    let bad_count = format!(
        "(rv64-refines :isa rv64imc :object \"{s_after_ok}\" :symbol add2 :params [x] :pre [] :spec (+ x 2) :proofs [])"
    );
    expect_err(
        check_script(&mut sys, bad_count.as_bytes(), false),
        Reject::Rv64Failed,
    );
    let bad_sym = format!(
        "(rv64-refines :isa rv64imc :object \"{s_after_ok}\" :symbol nope :params [x] :pre [] :spec (+ x 2) :proofs [(refl)])"
    );
    expect_err(
        check_script(&mut sys, bad_sym.as_bytes(), false),
        Reject::Rv64Failed,
    );

    let ok_equiv = format!(
        "(rv64-equiv :isa rv64imc :before \"{s_before}\" :after \"{s_after_ok}\" :symbol add2 :params [x] :pre [] :proofs [(eq-split (farkas [] 1) (farkas [] 1))])"
    );
    let stats_eq = expect_ok(check_script(&mut sys, ok_equiv.as_bytes(), false));
    assert_eq!(stats_eq.checked, 1);
    assert_eq!(stats_eq.rv64_validated, 1);

    let bad_equiv = format!(
        "(rv64-equiv :isa rv64imc :before \"{s_before}\" :after \"{s_after_bad}\" :symbol add2 :params [x] :pre [] :proofs [(eq-split (farkas [] 1) (farkas [] 1))])"
    );
    expect_err(
        check_script(&mut sys, bad_equiv.as_bytes(), false),
        Reject::NotContradiction,
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cap_memory_permissions_enforced_on_rvy_and_cheriot() {
    use cap_kernel::rv64::{
        PERM_CHERIOT_CAP, PERM_CHERIOT_LOAD, PERM_CHERIOT_STORE, PERM_RVY_CAP, PERM_RVY_READ,
        PERM_RVY_WRITE,
    };

    let mut sys = System::new();
    let mut rvy_set = Box::new(Set::new());
    unwrap_ok(load_target_set(&mut sys, TargetIsa::Rv64Imcy, &mut rvy_set));
    let mut ch_set = Box::new(Set::new());
    unwrap_ok(load_target_set(&mut sys, TargetIsa::Cheriot, &mut ch_set));

    let run_cap_mem = |set: &Set, isa: TargetIsa, code: &[u8], perms_val: Option<i128>| {
        let mut ctx = Context::new();
        let b0 = ctx.exprs.var(b"b0").unwrap();
        let t0 = ctx.exprs.var(b"t0").unwrap();
        let zero = ctx.exprs.int(0).unwrap();
        let perms = match perms_val {
            Some(p) => ctx.exprs.int(p).unwrap(),
            None => ctx.exprs.var(b"p0").unwrap(),
        };
        let mut pos = 0;
        let h0 = ctx.exprs.parse(b"(<= (+ b0 16) t0)", &mut pos).unwrap();
        let cap_in = CapParam {
            reg: 10,
            base: b0,
            top: t0,
            addr: b0,
            perms,
        };
        let mut exp = Exploration::new();
        explore_function_isa(
            set,
            isa,
            code,
            &mut ctx.exprs,
            &[],
            &[cap_in],
            &[h0],
            zero,
            &mut exp,
        )?;
        let proofs: [&[u8]; 3] = [b"(farkas [] 1)", b"(farkas [(0 1)] 1)", b"(refl)"];
        assert_eq!(exp.count, 3);
        assert!(exp.obligations[0].kind == ObligationKind::CapBounds);
        assert!(exp.obligations[1].kind == ObligationKind::CapBounds);
        assert!(exp.obligations[2].kind == ObligationKind::ReturnMatches);
        for (k, proof) in proofs.iter().enumerate() {
            ctx.hyps = exp.obligations[k].hyps;
            ctx.hyp_count = exp.obligations[k].hyp_count;
            ctx.verify(exp.obligations[k].goal, proof)?;
        }
        Ok(())
    };

    let mut rvy_ld = Vec::new();
    rvy_ld.extend(encode_insn(&rvy_set, b"ld", &[11, 10, 0]));
    rvy_ld.extend(encode_insn(&rvy_set, b"addi", &[10, 0, 0]));
    rvy_ld.extend(encode_insn(&rvy_set, b"jalr", &[0, 1, 0]));
    unwrap_ok(run_cap_mem(
        &rvy_set,
        TargetIsa::Rv64Imcy,
        &rvy_ld,
        Some(PERM_RVY_READ as i128),
    ));
    assert!(
        run_cap_mem(
            &rvy_set,
            TargetIsa::Rv64Imcy,
            &rvy_ld,
            Some(PERM_RVY_WRITE as i128),
        ) == Err(Reject::Rv64Failed)
    );
    assert!(run_cap_mem(&rvy_set, TargetIsa::Rv64Imcy, &rvy_ld, None) == Err(Reject::Rv64Failed));

    let mut rvy_sd = Vec::new();
    rvy_sd.extend(encode_insn(&rvy_set, b"sd", &[0, 10, 0]));
    rvy_sd.extend(encode_insn(&rvy_set, b"addi", &[10, 0, 0]));
    rvy_sd.extend(encode_insn(&rvy_set, b"jalr", &[0, 1, 0]));
    unwrap_ok(run_cap_mem(
        &rvy_set,
        TargetIsa::Rv64Imcy,
        &rvy_sd,
        Some(PERM_RVY_WRITE as i128),
    ));
    assert!(
        run_cap_mem(
            &rvy_set,
            TargetIsa::Rv64Imcy,
            &rvy_sd,
            Some(PERM_RVY_READ as i128),
        ) == Err(Reject::Rv64Failed)
    );

    let mut rvy_ly = Vec::new();
    rvy_ly.extend(encode_insn(&rvy_set, b"ly", &[11, 10, 0]));
    rvy_ly.extend(encode_insn(&rvy_set, b"addi", &[10, 0, 0]));
    rvy_ly.extend(encode_insn(&rvy_set, b"jalr", &[0, 1, 0]));
    unwrap_ok(run_cap_mem(
        &rvy_set,
        TargetIsa::Rv64Imcy,
        &rvy_ly,
        Some((PERM_RVY_READ | PERM_RVY_CAP) as i128),
    ));
    assert!(
        run_cap_mem(
            &rvy_set,
            TargetIsa::Rv64Imcy,
            &rvy_ly,
            Some(PERM_RVY_READ as i128),
        ) == Err(Reject::Rv64Failed)
    );

    let mut rvy_sy = Vec::new();
    rvy_sy.extend(encode_insn(&rvy_set, b"sy", &[10, 10, 0]));
    rvy_sy.extend(encode_insn(&rvy_set, b"addi", &[10, 0, 0]));
    rvy_sy.extend(encode_insn(&rvy_set, b"jalr", &[0, 1, 0]));
    unwrap_ok(run_cap_mem(
        &rvy_set,
        TargetIsa::Rv64Imcy,
        &rvy_sy,
        Some((PERM_RVY_WRITE | PERM_RVY_CAP) as i128),
    ));
    assert!(
        run_cap_mem(
            &rvy_set,
            TargetIsa::Rv64Imcy,
            &rvy_sy,
            Some(PERM_RVY_WRITE as i128),
        ) == Err(Reject::Rv64Failed)
    );
    let mut rvy_clear_then_sy = Vec::new();
    rvy_clear_then_sy.extend(encode_insn(
        &rvy_set,
        b"addi",
        &[11, 0, PERM_RVY_WRITE as i64],
    ));
    rvy_clear_then_sy.extend(encode_insn(&rvy_set, b"ypermc", &[10, 10, 11]));
    rvy_clear_then_sy.extend(encode_insn(&rvy_set, b"sy", &[10, 10, 0]));
    rvy_clear_then_sy.extend(encode_insn(&rvy_set, b"addi", &[10, 0, 0]));
    rvy_clear_then_sy.extend(encode_insn(&rvy_set, b"jalr", &[0, 1, 0]));
    assert!(
        run_cap_mem(
            &rvy_set,
            TargetIsa::Rv64Imcy,
            &rvy_clear_then_sy,
            Some((PERM_RVY_READ | PERM_RVY_WRITE | PERM_RVY_CAP) as i128),
        ) == Err(Reject::Rv64Failed)
    );

    let mut ch_lw = Vec::new();
    ch_lw.extend(encode_insn(&ch_set, b"lw", &[11, 10, 0]));
    ch_lw.extend(encode_insn(&ch_set, b"addi", &[10, 0, 0]));
    ch_lw.extend(encode_insn(&ch_set, b"cjalr", &[0, 1, 0]));
    unwrap_ok(run_cap_mem(
        &ch_set,
        TargetIsa::Cheriot,
        &ch_lw,
        Some(PERM_CHERIOT_LOAD as i128),
    ));
    assert!(
        run_cap_mem(
            &ch_set,
            TargetIsa::Cheriot,
            &ch_lw,
            Some(PERM_CHERIOT_STORE as i128),
        ) == Err(Reject::Rv64Failed)
    );

    let mut ch_sw = Vec::new();
    ch_sw.extend(encode_insn(&ch_set, b"sw", &[0, 10, 0]));
    ch_sw.extend(encode_insn(&ch_set, b"addi", &[10, 0, 0]));
    ch_sw.extend(encode_insn(&ch_set, b"cjalr", &[0, 1, 0]));
    unwrap_ok(run_cap_mem(
        &ch_set,
        TargetIsa::Cheriot,
        &ch_sw,
        Some(PERM_CHERIOT_STORE as i128),
    ));
    assert!(
        run_cap_mem(
            &ch_set,
            TargetIsa::Cheriot,
            &ch_sw,
            Some(PERM_CHERIOT_LOAD as i128),
        ) == Err(Reject::Rv64Failed)
    );

    let mut ch_lc = Vec::new();
    ch_lc.extend(encode_insn(&ch_set, b"lc", &[11, 10, 0]));
    ch_lc.extend(encode_insn(&ch_set, b"addi", &[10, 0, 0]));
    ch_lc.extend(encode_insn(&ch_set, b"cjalr", &[0, 1, 0]));
    unwrap_ok(run_cap_mem(
        &ch_set,
        TargetIsa::Cheriot,
        &ch_lc,
        Some((PERM_CHERIOT_LOAD | PERM_CHERIOT_CAP) as i128),
    ));
    assert!(
        run_cap_mem(
            &ch_set,
            TargetIsa::Cheriot,
            &ch_lc,
            Some(PERM_CHERIOT_LOAD as i128),
        ) == Err(Reject::Rv64Failed)
    );

    let mut ch_sc = Vec::new();
    ch_sc.extend(encode_insn(&ch_set, b"sc", &[10, 10, 0]));
    ch_sc.extend(encode_insn(&ch_set, b"addi", &[10, 0, 0]));
    ch_sc.extend(encode_insn(&ch_set, b"cjalr", &[0, 1, 0]));
    unwrap_ok(run_cap_mem(
        &ch_set,
        TargetIsa::Cheriot,
        &ch_sc,
        Some((PERM_CHERIOT_STORE | PERM_CHERIOT_CAP) as i128),
    ));
    assert!(
        run_cap_mem(
            &ch_set,
            TargetIsa::Cheriot,
            &ch_sc,
            Some(PERM_CHERIOT_STORE as i128),
        ) == Err(Reject::Rv64Failed)
    );

    let mut ch_and_then_lc = Vec::new();
    ch_and_then_lc.extend(encode_insn(
        &ch_set,
        b"addi",
        &[11, 0, PERM_CHERIOT_LOAD as i64],
    ));
    ch_and_then_lc.extend(encode_insn(&ch_set, b"candperm", &[10, 10, 11]));
    ch_and_then_lc.extend(encode_insn(&ch_set, b"lc", &[11, 10, 0]));
    ch_and_then_lc.extend(encode_insn(&ch_set, b"addi", &[10, 0, 0]));
    ch_and_then_lc.extend(encode_insn(&ch_set, b"cjalr", &[0, 1, 0]));
    assert!(
        run_cap_mem(
            &ch_set,
            TargetIsa::Cheriot,
            &ch_and_then_lc,
            Some((PERM_CHERIOT_LOAD | PERM_CHERIOT_STORE | PERM_CHERIOT_CAP) as i128),
        ) == Err(Reject::Rv64Failed)
    );
}

#[test]
fn narrow_extension_truncation_emits_range_obligations() {
    use cap_kernel::rv64::{explore_function, load_rv64_set};

    let mut sys = System::new();
    let mut set = Box::new(Set::new());
    unwrap_ok(load_rv64_set(&mut sys, &mut set));

    let make_spill_reload = |load_mnem: &[u8]| {
        let mut code = Vec::new();
        code.extend(encode_insn(&set, b"addi", &[2, 2, -16]));
        code.extend(encode_insn(&set, b"sd", &[10, 2, 0]));
        code.extend(encode_insn(&set, load_mnem, &[10, 2, 0]));
        code.extend(encode_insn(&set, b"addi", &[2, 2, 16]));
        code.extend(encode_insn(&set, b"jalr", &[0, 1, 0]));
        code
    };

    let cases: [(&[u8], &str, &str, &str); 5] = [
        (b"lbu", "(>= x 0)", "(<= x 255)", "(= x 300)"),
        (b"lb", "(>= x -128)", "(<= x 127)", "(= x 200)"),
        (b"lhu", "(>= x 0)", "(<= x 65535)", "(= x 70000)"),
        (b"lh", "(>= x -32768)", "(<= x 32767)", "(= x 40000)"),
        (b"lwu", "(>= x 0)", "(<= x 4294967295)", "(= x -1)"),
    ];

    for (mnem, lo_pre, hi_pre, oob_pre) in cases {
        let code = make_spill_reload(mnem);

        let mut ctx_ok = Context::new();
        let x = ctx_ok.exprs.var(b"x").unwrap();
        let mut p = 0;
        let h0 = ctx_ok.exprs.parse(lo_pre.as_bytes(), &mut p).unwrap();
        p = 0;
        let h1 = ctx_ok.exprs.parse(hi_pre.as_bytes(), &mut p).unwrap();
        let mut exp_ok = Exploration::new();
        unwrap_ok(explore_function(
            &set,
            &code,
            &mut ctx_ok.exprs,
            &[x],
            &[h0, h1],
            x,
            &mut exp_ok,
        ));
        assert_eq!(exp_ok.count, 3);
        assert!(exp_ok.obligations[0].kind == ObligationKind::NarrowRange);
        assert!(exp_ok.obligations[1].kind == ObligationKind::NarrowRange);
        assert!(exp_ok.obligations[2].kind == ObligationKind::ReturnMatches);
        let ok_proofs: [&[u8]; 3] = [b"(assume 0)", b"(assume 1)", b"(refl)"];
        for (k, proof) in ok_proofs.iter().enumerate() {
            ctx_ok.hyps = exp_ok.obligations[k].hyps;
            ctx_ok.hyp_count = exp_ok.obligations[k].hyp_count;
            unwrap_ok(ctx_ok.verify(exp_ok.obligations[k].goal, proof));
        }

        let mut ctx_bad = Context::new();
        let xb = ctx_bad.exprs.var(b"x").unwrap();
        p = 0;
        let h_oob = ctx_bad.exprs.parse(oob_pre.as_bytes(), &mut p).unwrap();
        let mut exp_bad = Exploration::new();
        unwrap_ok(explore_function(
            &set,
            &code,
            &mut ctx_bad.exprs,
            &[xb],
            &[h_oob],
            xb,
            &mut exp_bad,
        ));
        assert_eq!(exp_bad.count, 3);
        assert!(exp_bad.obligations[0].kind == ObligationKind::NarrowRange);
        assert!(exp_bad.obligations[1].kind == ObligationKind::NarrowRange);
        let mut any_rejected = false;
        for k in 0..2 {
            ctx_bad.hyps = exp_bad.obligations[k].hyps;
            ctx_bad.hyp_count = exp_bad.obligations[k].hyp_count;
            if ctx_bad
                .verify(exp_bad.obligations[k].goal, b"(farkas [(0 :le 1)] 1)")
                .is_err()
                && ctx_bad
                    .verify(exp_bad.obligations[k].goal, b"(farkas [(0 :ge 1)] 1)")
                    .is_err()
            {
                any_rejected = true;
            }
        }
        assert!(
            any_rejected,
            "out-of-range truncation for {} must fail NarrowRange",
            String::from_utf8_lossy(mnem)
        );
    }
}
