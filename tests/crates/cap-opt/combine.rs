// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::Path;

use crate::{bin, fired, opt, root, run, scratch, tools};

const HEADER: &str = "(.section \".text\" {:flags \"ax\"})\n(.globl f)\n(label f)\n";
const RETURN: &str = "(jalr zero ra 0)\n";

struct Row {
    name: String,
    requires: Vec<String>,
    matched: Vec<String>,
    dead: Vec<String>,
    emit: String,
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let s = text.find(start)? + start.len();
    let e = text[s..].find(end)? + s;
    Some(&text[s..e])
}

fn rows() -> Vec<Row> {
    let mut rows = Vec::new();
    let dir = root().join("tables/combine");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for chunk in text.split("\n(combine-rule ").skip(1) {
            let name = chunk.split_whitespace().next().unwrap().to_string();
            let requires = between(chunk, ":requires ", ",")
                .map(|r| {
                    r.replace(['(', ')'], " ")
                        .split_whitespace()
                        .filter(|w| *w != "and")
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let matched = between(chunk, ":match [", "]")
                .unwrap()
                .split(") (")
                .map(|i| format!("({})", i.trim_matches(['(', ')'])))
                .collect();
            let dead = between(chunk, ":dead ", ",")
                .unwrap_or("")
                .split_whitespace()
                .map(str::to_string)
                .collect();
            let emit = between(chunk, ":emit ", "})").unwrap().to_string();
            rows.push(Row {
                name,
                requires,
                matched,
                dead,
                emit,
            });
        }
    }
    assert!(!rows.is_empty(), "no combine rows in {}", dir.display());
    rows
}

fn registers(row: &Row, text: &str) -> String {
    let mut vars: Vec<String> = Vec::new();
    for i in &row.matched {
        for w in i.trim_matches(['(', ')']).split_whitespace() {
            if w.starts_with('?') && !vars.contains(&w.to_string()) {
                vars.push(w.to_string());
            }
        }
    }
    let mut out = text.to_string();
    let (mut dead, mut live) = (0, 0);
    vars.sort_by_key(|v| std::cmp::Reverse(v.len()));
    for v in &vars {
        let r = if row.dead.contains(v) {
            dead += 1;
            format!("t{}", dead - 1)
        } else {
            live += 1;
            format!("a{}", live - 1)
        };
        out = out.replace(v.as_str(), &r);
    }
    out
}

fn target(features: &[String]) -> String {
    let rv64 = features.iter().any(|f| f == "rv64");
    let mut t = String::from(if rv64 { "rv64imac" } else { "rv32imac" });
    if !features.iter().any(|f| f == "rv64" || f == "rv32") && !rv64 {
        t = String::from("rv64imac");
    }
    for f in features {
        if f != "rv64" && f != "rv32" {
            t.push('_');
            t.push_str(f);
        }
    }
    t
}

fn program(row: &Row, extra: &str) -> String {
    let body: String = row.matched.iter().map(|i| format!("{i}\n")).collect();
    format!("{HEADER}{}{extra}{RETURN}", registers(row, &body))
}

fn assembles(dir: &Path, target: &str, text: &str) {
    tools();
    let r = run(
        &bin("cap-as"),
        dir,
        &["--target", target, "-o", "x.o"],
        text,
    );
    assert_eq!(r.status, 0, "{target}\n{text}\n{}", r.stderr);
}

#[test]
fn every_row_fires_with_its_features() {
    for row in rows() {
        let dir = scratch(&format!("fire-{}", row.name));
        let t = target(&row.requires);
        let input = program(&row, "");
        let r = opt(&dir, &["-v", "--target", &t], &input);
        assert_eq!(r.status, 0, "{}", r.stderr);
        let expected = format!("{HEADER}{}\n{RETURN}", registers(&row, &row.emit));
        assert_eq!(r.stdout, expected, "row {} on {t}", row.name);
        assert_eq!(fired(&r), 1, "row {}", row.name);
        assembles(&dir, &t, &r.stdout);
    }
}

#[test]
fn every_row_falls_back_without_a_feature() {
    for row in rows() {
        let dir = scratch(&format!("fallback-{}", row.name));
        let input = program(&row, "");
        for missing in 0..row.requires.len() {
            let mut features = row.requires.clone();
            let gone = features.remove(missing);
            if gone == "rv64" {
                features.push(String::from("rv32"));
            }
            let t = target(&features);
            let r = opt(&dir, &["-v", "--target", &t], &input);
            assert_eq!(r.status, 0, "{}", r.stderr);
            assert_eq!(r.stdout, input, "row {} without {gone}", row.name);
            assert_eq!(fired(&r), 0);
        }
    }
}

#[test]
fn every_row_falls_back_when_its_register_is_read_later() {
    for row in rows() {
        let dir = scratch(&format!("live-{}", row.name));
        let t = target(&row.requires);
        for extra in [
            "(add a5 t0 a5)\n",
            "(beq a5 zero .Lx)\n(addi a5 a5 1)\n(label .Lx)\n(sd t0 (mem sp 0))\n",
            "(addi t1 a5 1)\n",
        ] {
            let input = program(&row, extra);
            let r = opt(&dir, &["-v", "--target", &t], &input);
            assert_eq!(r.status, 0, "{}", r.stderr);
            if extra.starts_with("(addi t1") && row.dead.len() == 1 {
                assert_eq!(fired(&r), 1, "row {}", row.name);
            } else {
                assert_eq!(r.stdout, input, "row {} with {extra}", row.name);
            }
        }
    }
}

#[test]
fn sh1add_with_and_without_zba() {
    let dir = scratch("sh1add");
    let input = format!("{HEADER}(slli t2 a1 1)\n(add a0 t2 a2)\n{RETURN}");
    let r = opt(&dir, &["--target", "rv64imac_zba"], &input);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(r.stdout, format!("{HEADER}(sh1add a0 a1 a2)\n{RETURN}"));
    let r = opt(&dir, &["--target", "rv64imac"], &input);
    assert_eq!(r.stdout, input);
    let aliased = format!("{HEADER}(slli x7 a1 1)\n(add a0 t2 a2)\n(addi t2 zero 0)\n{RETURN}");
    let r = opt(&dir, &["--target", "rv64imac_zba"], &aliased);
    assert_eq!(
        r.stdout,
        format!("{HEADER}(sh1add a0 a1 a2)\n(addi t2 zero 0)\n{RETURN}")
    );
}

#[test]
fn rows_need_their_exact_shape() {
    let dir = scratch("shape");
    let cases = [
        "(slli t2 a1 4)\n(add a0 t2 a2)\n",
        "(slli t2 a1 1)\n(label .L1)\n(add a0 t2 a2)\n",
        "(slli t2 a1 1)\n(add a0 t2 t2)\n",
        "(slli zero a1 1)\n(add a0 zero a2)\n",
        "(slli s1 a1 1)\n(add a0 s1 a2)\n",
        "(slli a0 a1 1)\n(add a1 a0 a2)\n",
    ];
    for c in cases {
        let input = format!("{HEADER}{c}{RETURN}");
        let r = opt(&dir, &["--target", "rv64imac_zba"], &input);
        assert_eq!(r.status, 0, "{}", r.stderr);
        assert_eq!(r.stdout, input, "{c}");
    }
    let input = format!("{HEADER}(slli t2 a1 1)\n(add t2 t2 a2)\n(sd t2 (mem sp 0))\n{RETURN}");
    let r = opt(&dir, &["--target", "rv64imac_zba"], &input);
    assert_eq!(
        r.stdout,
        format!("{HEADER}(sh1add t2 a1 a2)\n(sd t2 (mem sp 0))\n{RETURN}")
    );
}

#[test]
fn preserves_traps_fences_atomics_and_capability_bounds() {
    let cases = [
        "(slli t0 a1 1)\n(add a0 t0 a2)\n(ebreak)\n",
        "(slli t0 a1 1)\n(add a0 t0 a2)\n(fence rw rw)\n",
        "(slli t0 a1 1)\n(add a0 t0 a2)\n(amoswap.w a3 t0 (mem a4 0))\n",
        "(slli t0 a1 1)\n(add a0 t0 a2)\n(ybndsw c10 c10 t0)\n",
    ];
    for c in cases {
        let dir = scratch("obs-asm");
        let input = format!("{HEADER}{c}{RETURN}");
        let r = opt(&dir, &["-v", "--target", "rv64imac_zba"], &input);
        assert_eq!(r.status, 0, "{}", r.stderr);
        assert_eq!(r.stdout, input, "must preserve {c}");
        assert_eq!(fired(&r), 0, "must not fire across {c}");
    }
}

#[test]
fn preserves_capability_provenance_clen_copies_and_bans_load_widening() {
    // OPTC-005 / CAP-005: cap-opt must never split CLEN-wide ly/sy capability copies
    // into scalar ld/sd, never widen narrow lb/lh loads past capability bounds, and
    // never synthesize integer-capability coercions.
    let cases = [
        // CLEN-wide RV64Y capability copy must remain ly + sy (never split to ld/sd)
        "(ly a2 (mem a0 0))\n(sy a2 (mem a1 0))\n",
        // Adjacent narrow byte loads must not be widened across potential capability bounds
        "(lb t0 (mem a0 0))\n(lb t1 (mem a0 1))\n(add a0 t0 t1)\n",
        // Capability-deriving address update via yaddi must not fold into scalar integer add
        "(yaddi a0 a1 16)\n(ybndsw a0 a0 a2)\n",
    ];
    for c in cases {
        let dir = scratch("cap-prov-opt");
        let input = format!("{HEADER}{c}{RETURN}");
        let r = opt(&dir, &["-v", "--target", "rv64imacy_zba"], &input);
        assert_eq!(r.status, 0, "{}", r.stderr);
        assert_eq!(
            r.stdout, input,
            "OPTC-005: must preserve capability sequence {c}"
        );
        assert!(
            !r.stdout.contains("(ld ") && !r.stdout.contains("(sd "),
            "OPTC-005: must not downgrade capability copy to scalar ld/sd:\n{}",
            r.stdout
        );
    }
}

#[test]
fn cheriot_peepholes_fold_moves_immediates_branches_and_jumps() {
    let dir = scratch("cheriot-peephole");
    let input = "(.section \".compartment_entries\" {:flags \"ax\"})\n\
        (label strlen)\n\
        (cmove a1 a0)\n\
        (cmove a2 a1)\n\
        (label .L1)\n\
        (cmove a1 a2)\n\
        (lbu a3 (mem a1 0))\n\
        (addi a1 zero 0)\n\
        (xor a4 a3 a1)\n\
        (sltu a1 zero a4)\n\
        (beq a1 zero .L2)\n\
        (cmove a1 a2)\n\
        (addi a3 zero 1)\n\
        (cincaddr a4 a1 a3)\n\
        (cmove a2 a4)\n\
        (cjal zero .L1)\n\
        (label .L2)\n\
        (cgetaddr a1 a2)\n\
        (cgetaddr a2 a0)\n\
        (sub a0 a1 a2)\n\
        (cjal zero .Lret)\n\
        (label .Lret)\n\
        (cjalr zero ra 0)\n";
    let r = opt(
        &dir,
        &["-v", "--target", "rv32emc_xcheriot", "--abi", "ilp32e"],
        input,
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains(
            "(lbu a3 (mem a2 0))\n(beq a3 zero .L2)\n(cincaddrimm a2 a2 1)\n(cjal zero .L1)\n"
        ),
        "expected tightened CHERIoT strlen loop:\n{}",
        r.stdout
    );
    assert!(
        !r.stdout.contains("(cjal zero .Lret)"),
        "expected cjal zero .Lret before .Lret to be eliminated:\n{}",
        r.stdout
    );
}

#[test]
fn peephole_preserves_live_registers_across_branch_targets_ecall_and_tag_clear() {
    let dir = scratch("peephole-soundness");
    // 1. (addi a5 zero 0) before ecall must survive even if a5 is read once before and overwritten after.
    let ecall_input = "(.section \".text\" {:flags \"ax\"})\n\
        (label sys_mmap)\n\
        (addi a5 zero 0)\n\
        (add t0 t1 a5)\n\
        (ecall)\n\
        (addi a5 zero 1)\n\
        (ret)\n";
    let r1 = opt(&dir, &["--target", "rv64imac"], ecall_input);
    assert_eq!(r1.status, 0, "{}", r1.stderr);
    assert!(
        r1.stdout.contains("(addi a5 zero 0)"),
        "must not delete (addi a5 zero 0) live into ecall:\n{}",
        r1.stdout
    );

    // 2. Register live at a branch target must not be deleted even when overwritten on fallthrough.
    let branch_input = "(.section \".text\" {:flags \"ax\"})\n\
        (label branch_live)\n\
        (addi a0 zero 0)\n\
        (beq a1 zero .Lret)\n\
        (addi a0 zero 1)\n\
        (label .Lret)\n\
        (ret)\n";
    let r2 = opt(&dir, &["--target", "rv64imac"], branch_input);
    assert_eq!(r2.status, 0, "{}", r2.stderr);
    assert!(
        r2.stdout.contains("(addi a0 zero 0)"),
        "must not delete a0=0 live at branch target .Lret:\n{}",
        r2.stdout
    );

    // 3. (addi r r 0) and (mv r r) clear CHERI tags and must never be eliminated as self-moves.
    let tag_input = "(.section \".text\" {:flags \"ax\"})\n\
        (label clear_tag)\n\
        (addi a0 a0 0)\n\
        (mv a1 a1)\n\
        (yret)\n";
    let r3 = opt(
        &dir,
        &["--target", "rv64imafdcy_zicsr_zifencei", "--abi", "lp64d"],
        tag_input,
    );
    assert_eq!(r3.status, 0, "{}", r3.stderr);
    assert!(
        r3.stdout.contains("(addi a0 a0 0)") && r3.stdout.contains("(mv a1 a1)"),
        "must not delete tag-clearing addi/mv self-moves on CHERI:\n{}",
        r3.stdout
    );
}
