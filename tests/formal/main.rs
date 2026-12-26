// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[path = "../helpers/helpers.rs"]
mod helpers;

#[test]
fn formal_cap_kernel_rejects_planted_axioms_and_unsound_proofs() {
    let dir = helpers::TempDir::new("formal-kernel");
    let axiom_cert = dir.write(
        "bad_axiom.proof.lisp",
        "(proof {:module \"bad\"} (axiom false_claim false))\n",
    );
    let (status, _, _) = helpers::run_bin("cap-kernel", &[axiom_cert.to_str().unwrap()])
        .expect("cap-kernel must be built");
    assert_ne!(
        status, 0,
        "cap-kernel MUST reject planted (axiom ...) fail-closed"
    );

    let forged_cert = dir.write(
        "forged.proof.lisp",
        "(proof {:module \"forged\"}\n\
           (theorem bogus {:target \"rv64imac\"}\n\
             (goal (eq #u64 0 #u64 1))\n\
             (step 1 (trivial))))\n",
    );
    let (status2, _, _) = helpers::run_bin("cap-kernel", &[forged_cert.to_str().unwrap()])
        .expect("cap-kernel must be built");
    assert_ne!(
        status2, 0,
        "cap-kernel MUST reject forged unsound proof step"
    );
}

#[test]
fn formal_cap_prove_rejects_vacuous_precondition() {
    let dir = helpers::TempDir::new("formal-vacuous");
    let vacuous = dir.write(
        "vacuous.lisp",
        "(ns vac {:stage :checked})\n\
         (defn impossible {:total true, :pre [(< x 5) (> x 10)], :post [(= result 0)]} [x i32] i32\n\
           99)\n",
    );
    let (status, stdout, stderr) =
        helpers::run_bin("cap-prove", &["prove", vacuous.to_str().unwrap()])
            .expect("cap-prove must be built");
    assert_eq!(
        status, 1,
        "cap-prove MUST reject vacuous :pre with proof error (exit 1); stdout={stdout} stderr={stderr}"
    );
    assert!(
        stderr.contains("vacuous") || stdout.contains("vacuous") || stderr.contains("V006"),
        "expected vacuous precondition diagnostic, got stdout={stdout} stderr={stderr}"
    );
}
