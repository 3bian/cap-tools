// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{bin, fired, opt, run, scratch, tools};

const HEADER: &str = "(.section \".text\" {:flags \"ax\"})\n(label f)\n";

fn tidy(label: &str, body: &str) -> (String, u64) {
    let dir = scratch(label);
    let input = format!("{HEADER}{body}");
    let r = opt(&dir, &["-v"], &input);
    assert_eq!(r.status, 0, "{}", r.stderr);
    tools();
    let a = run(&bin("cap-as"), &dir, &["-o", "x.o"], &r.stdout);
    assert_eq!(a.status, 0, "{}\n{}", r.stdout, a.stderr);
    (
        r.stdout.strip_prefix(HEADER).unwrap().to_string(),
        fired(&r),
    )
}

#[test]
fn jump_to_the_next_label_goes() {
    let (out, n) = tidy(
        "jump-next",
        "(addi a0 zero 1)\n(jal zero .Lf.ret)\n(label .Lf.ret)\n(jalr zero ra 0)\n",
    );
    assert_eq!(out, "(addi a0 zero 1)\n(label .Lf.ret)\n(jalr zero ra 0)\n");
    assert_eq!(n, 1);
    let (out, _) = tidy(
        "jump-next-j",
        "(j .L2)\n(label .L1)\n(label .L2)\n(jalr zero ra 0)\n",
    );
    assert_eq!(out, "(label .L1)\n(label .L2)\n(jalr zero ra 0)\n");
}

#[test]
fn branch_to_the_next_label_goes() {
    let (out, n) = tidy(
        "branch-next",
        "(beq a0 a1 .L1)\n(label .L1)\n(jalr zero ra 0)\n",
    );
    assert_eq!(out, "(label .L1)\n(jalr zero ra 0)\n");
    assert_eq!(n, 1);
}

#[test]
fn branch_over_a_jump_is_inverted() {
    let (out, n) = tidy(
        "branch-over",
        "(label .L2)\n(addi a0 a0 1)\n(blt a0 a1 .L1)\n(jal zero .L2)\n(label .L1)\n(jalr zero ra 0)\n",
    );
    assert_eq!(
        out,
        "(label .L2)\n(addi a0 a0 1)\n(bge a0 a1 .L2)\n(label .L1)\n(jalr zero ra 0)\n"
    );
    assert_eq!(n, 1);
}

#[test]
fn branch_over_a_jump_out_of_reach_stays() {
    let filler: String = "(addi a0 a0 1)\n".repeat(1100);
    let body = format!(
        "(beq a0 a1 .L1)\n(jal zero .Lfar)\n(label .L1)\n{filler}(label .Lfar)\n(jalr zero ra 0)\n"
    );
    let (out, n) = tidy("branch-far", &body);
    assert_eq!(out, body);
    assert_eq!(n, 0);
    let body =
        "(beq a0 a1 .L1)\n(jal zero .L2)\n(label .L1)\n(.align 4)\n(label .L2)\n(jalr zero ra 0)\n";
    let (out, n) = tidy("branch-directive", body);
    assert_eq!(out, body);
    assert_eq!(n, 0);
}

#[test]
fn code_after_a_jump_stays() {
    let body = "(label vector)\n(jal zero h0)\n(jal zero h1)\n(jal zero h2)\n(label h0)\n(label h1)\n(label h2)\n(jalr zero ra 0)\n(addi a0 a0 4)\n";
    let (out, n) = tidy("vector", body);
    assert_eq!(out, body.replace("(jal zero h2)\n", ""));
    assert_eq!(n, 1);
}

#[test]
fn calls_and_conditional_branches_are_not_jumps() {
    let body = "(jal ra g)\n(addi a0 a0 1)\n(bne a0 zero .L1)\n(addi a0 a0 2)\n(label .L1)\n(jalr zero ra 0)\n";
    let (out, n) = tidy("calls", body);
    assert_eq!(out, body);
    assert_eq!(n, 0);
}

#[test]
fn long_mangled_cpp_labels_never_collide() {
    let pfx = ".L_ZNK6loader16__cap_lambda_366clINSt3__117integral_constantI16loader.Root.TypeL16loader.Root.Type3EEEEEvT_";
    let body = format!(
        "(jal zero {pfx}.ret)\n(label {pfx}.T05)\n(addi t0 zero 5)\n(ebreak)\n(label {pfx}.ret)\n(jalr zero ra 0)\n"
    );
    let (out, n) = tidy("long-labels", &body);
    assert_eq!(out, body, "jump over trap with >64-byte label must stay");
    assert_eq!(n, 0);
}
