// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_infer::contract::{Contract, WIDTH};
use cap_infer::safety::{Checks, EnforcedBy, Enforcement, KindCheck, Safety};
use cap_infer::types::Types;
use cap_infer::verdict::Verdict;
use cap_query::query::Query;

use crate::{infer_target, module, scratch_dir, write};

const UNPROVEN_BOTH: &str = "(declare ext_cb [p (ptr u8)] unit)
(defn f [buf (ptr u8), i usize] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (ext_cb p)
    (c/free p)
    (index buf i)))
";

#[test]
fn target_enforcement_metadata_matches_architecture() {
    let rv64 = infer_target("tgt-rv64", &module(UNPROVEN_BOTH), "rv64imac", &[]);
    assert_eq!(rv64.status, 0, "{}", rv64.report);
    let sp = rv64.lines("W036");
    let tp = rv64.lines("W035");
    assert!(!sp.is_empty(), "{}", rv64.report);
    assert!(!tp.is_empty(), "{}", rv64.report);
    assert!(sp[0].contains(":enforced-by :none"), "{}", sp[0]);
    assert!(tp[0].contains(":enforced-by :none"), "{}", tp[0]);
    assert!(rv64.facts.contains("spatial none])"), "{}", rv64.facts);
    assert!(rv64.facts.contains("temporal none])"), "{}", rv64.facts);

    let rvy = infer_target("tgt-rvy", &module(UNPROVEN_BOTH), "rv64imacy", &[]);
    assert_eq!(rvy.status, 0, "{}", rvy.report);
    assert!(
        rvy.lines("W036")[0].contains(":enforced-by :hardware-y"),
        "{}",
        rvy.report
    );
    assert!(
        rvy.lines("W035")[0].contains(":enforced-by :none"),
        "{}",
        rvy.report
    );
    assert!(rvy.facts.contains("spatial hardware-y])"), "{}", rvy.facts);
    assert!(rvy.facts.contains("temporal none])"), "{}", rvy.facts);

    let rvy_h = infer_target(
        "tgt-rvy-hybrid",
        &module(UNPROVEN_BOTH),
        "rv64imacy-hybrid",
        &[],
    );
    assert_eq!(rvy_h.status, 0, "{}", rvy_h.report);
    assert!(
        rvy_h.lines("W036")[0].contains(":enforced-by :hardware-y"),
        "{}",
        rvy_h.report
    );
    assert!(
        rvy_h.lines("W035")[0].contains(":enforced-by :none"),
        "{}",
        rvy_h.report
    );

    let cheriot = infer_target(
        "tgt-cheriot",
        &module(UNPROVEN_BOTH),
        "rv32emc_xcheriot",
        &[],
    );
    assert_eq!(cheriot.status, 0, "{}", cheriot.report);
    assert!(
        cheriot.lines("W036")[0].contains(":enforced-by :hardware-cheriot"),
        "{}",
        cheriot.report
    );
    assert!(
        cheriot.lines("W035")[0].contains(":enforced-by :hardware-cheriot"),
        "{}",
        cheriot.report
    );
    assert!(
        cheriot.facts.contains("spatial hardware-cheriot])"),
        "{}",
        cheriot.facts
    );
    assert!(
        cheriot.facts.contains("temporal hardware-cheriot])"),
        "{}",
        cheriot.facts
    );

    let soft_y = infer_target(
        "tgt-soft-y",
        &module(UNPROVEN_BOTH),
        "rv64imac-softcaps",
        &[],
    );
    assert_eq!(soft_y.status, 0, "{}", soft_y.report);
    assert!(
        soft_y.lines("W036")[0].contains(":enforced-by :soft-y"),
        "{}",
        soft_y.report
    );
    assert!(
        soft_y.lines("W035")[0].contains(":enforced-by :none"),
        "{}",
        soft_y.report
    );

    let soft_c = infer_target(
        "tgt-soft-cheriot",
        &module(UNPROVEN_BOTH),
        "rv32imc-softcaps",
        &[],
    );
    assert_eq!(soft_c.status, 0, "{}", soft_c.report);
    assert!(
        soft_c.lines("W036")[0].contains(":enforced-by :soft-cheriot"),
        "{}",
        soft_c.report
    );
    assert!(
        soft_c.lines("W035")[0].contains(":enforced-by :soft-cheriot"),
        "{}",
        soft_c.report
    );
}

#[test]
fn strict_safety_fails_on_cheri_unless_ignored() {
    let src = module("(defn f [buf (ptr u8), i usize] u8 (index buf i))\n");
    let warn = infer_target("tgt-warn", &src, "rv64imacy", &[]);
    assert_eq!(warn.status, 0, "{}", warn.report);
    assert_eq!(warn.count("W036"), 1, "{}", warn.report);
    assert!(
        warn.output.contains("(unsafe {:ignore :spatial"),
        "{}",
        warn.output
    );

    for target in ["rv64imac", "rv64imacy", "rv32emc_xcheriot"] {
        let strict = infer_target(
            &format!("tgt-strict-{target}"),
            &src,
            target,
            &["--strict-safety"],
        );
        assert_eq!(strict.status, 1, "{target}: {}", strict.report);
        assert_eq!(strict.count("X004"), 1, "{target}: {}", strict.report);
        assert!(strict.lines("X004")[0].contains(":level :error"));
        assert!(
            !strict.output.contains("(unsafe "),
            "{target}: {}",
            strict.output
        );

        let ignored = infer_target(
            &format!("tgt-strict-ign-{target}"),
            &src,
            target,
            &["--strict-safety", "--ignore-spatial"],
        );
        assert_eq!(ignored.status, 0, "{target}: {}", ignored.report);
        assert_eq!(ignored.count("X004"), 1, "{target}: {}", ignored.report);
        assert!(ignored.lines("X004")[0].contains(":level :warning"));
        assert!(ignored.output.contains("(unsafe {:ignore :spatial"));
    }
}

#[test]
fn violations_always_error_even_in_default_warning_mode() {
    let uaf = module(
        "(defn f [] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (c/free p)
    (index p 0)))
",
    );
    let oob = module(
        "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (set! (index p 4) (the u8 0))
    (c/free p)))
",
    );
    for target in ["rv64imac", "rv64imacy", "rv32emc_xcheriot"] {
        let r1 = infer_target(&format!("tgt-uaf-{target}"), &uaf, target, &[]);
        assert_eq!(r1.status, 1, "{target}: {}", r1.report);
        assert_eq!(r1.count("X001"), 1, "{target}: {}", r1.report);
        let r2 = infer_target(&format!("tgt-oob-{target}"), &oob, target, &[]);
        assert_eq!(r2.status, 1, "{target}: {}", r2.report);
        assert_eq!(r2.count("X002"), 1, "{target}: {}", r2.report);
    }
}

const HAND_BUILT_CONTAINER: &str = "(record vec [data (ptr u8), len usize])
(record owned_vec [data (ptr u8) {:owned true}, len usize])
(defn read_vec [v (ptr vec) {:counted-by 1}, i usize] u8
  (if (lt i (field (deref v) len))
    (index (field (deref v) data) i)
    (the u8 0)))
(defn read_owned_vec [v (ptr owned_vec) {:counted-by 1}, i usize] u8
  (if (lt i (field (deref v) len))
    (index (field (deref v) data) i)
    (the u8 0)))
(defn read_proven [p (ptr u8) {:counted-by 1}] u8
  (deref p))
";

fn query_facts(label: &str, facts_text: &str, statements: &str) -> String {
    let dir = scratch_dir(label);
    let facts_path = write(&dir, "in.facts", facts_text);
    let out_path = dir.join("query.out");
    let dir_s = dir.to_str().unwrap().to_string();
    let facts_s = facts_path.to_str().unwrap().to_string();
    let out_s = out_path.to_str().unwrap().to_string();
    let stmts = statements.to_string();
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            let mut system = System::new();
            let mut query = Query::new(&mut system, dir_s.as_bytes()).ok().unwrap();
            query
                .facts
                .read(&mut system, facts_s.as_bytes())
                .ok()
                .unwrap();
            let file = system.open(out_s.as_bytes(), Access::Write).ok().unwrap();
            let mut out = Output::new(&mut system, file, 2).ok().unwrap();
            if let Err(p) = query.run(&mut system, stmts.as_bytes(), &mut out) {
                panic!(
                    "query failed ({}): {}",
                    stmts,
                    String::from_utf8_lossy(&p.text[..p.length])
                );
            }
            out.finish(&mut system).ok().unwrap();
            system.close(file);
            query.finish(&mut system);
        })
        .unwrap()
        .join()
        .unwrap();
    std::fs::read_to_string(&out_path).unwrap()
}

#[test]
fn hand_built_container_separates_hardware_and_softcaps_across_targets() {
    let src = module(HAND_BUILT_CONTAINER);

    let rv64 = infer_target("hbc-rv64", &src, "rv64imac", &[]);
    assert_eq!(rv64.status, 0, "{}", rv64.report);
    assert_eq!(rv64.functions, 3);
    assert_eq!(rv64.proven, 1);
    assert_eq!(rv64.capability, 0);
    assert_eq!(rv64.soft_capability, 0);
    assert_eq!(rv64.temporal_unproven, 1);
    assert_eq!(rv64.spatial_unproven, 2);
    assert_eq!(rv64.count("W020"), 2, "{}", rv64.report);
    assert_eq!(rv64.count("W022"), 1, "{}", rv64.report);
    let summary = rv64.report.lines().last().unwrap();
    assert_eq!(
        summary,
        "(summary {:functions 3, :proven 1, :temporal-unproven 1, :spatial-unproven 2, :violations 0})"
    );
    assert!(
        rv64.facts
            .contains("\"read_vec\" temporal unproven hand-built-container])"),
        "{}",
        rv64.facts
    );
    assert!(
        rv64.facts
            .contains("\"read_vec\" spatial unproven hand-built-container])"),
        "{}",
        rv64.facts
    );
    assert!(
        rv64.facts.contains("\"read_vec\" temporal none])"),
        "{}",
        rv64.facts
    );
    assert!(
        rv64.facts.contains("\"read_vec\" spatial none])"),
        "{}",
        rv64.facts
    );
    assert!(
        rv64.facts
            .contains("\"read_owned_vec\" spatial unproven hand-built-container])"),
        "{}",
        rv64.facts
    );
    assert!(
        rv64.facts.contains("\"read_owned_vec\" spatial none])"),
        "{}",
        rv64.facts
    );

    let rvy = infer_target("hbc-rvy", &src, "rv64imacy", &[]);
    assert_eq!(rvy.status, 0, "{}", rvy.report);
    assert_eq!(rvy.functions, 3);
    assert_eq!(rvy.proven, 1);
    assert_eq!(rvy.capability, 1);
    assert_eq!(rvy.soft_capability, 0);
    assert_eq!(rvy.temporal_unproven, 1);
    assert_eq!(rvy.spatial_unproven, 0);
    assert_eq!(rvy.count("W020"), 0, "{}", rvy.report);
    assert_eq!(rvy.count("W022"), 1, "{}", rvy.report);
    let summary = rvy.report.lines().last().unwrap();
    assert_eq!(
        summary,
        "(summary {:functions 3, :proven 1, :capability 1, :temporal-unproven 1, :spatial-unproven 0, :violations 0})"
    );
    assert!(
        rvy.facts
            .contains("\"read_vec\" temporal unproven hand-built-container])"),
        "{}",
        rvy.facts
    );
    assert!(
        rvy.facts.contains("\"read_vec\" spatial capability none])"),
        "{}",
        rvy.facts
    );
    assert!(
        rvy.facts.contains("\"read_vec\" temporal none])"),
        "{}",
        rvy.facts
    );
    assert!(
        rvy.facts.contains("\"read_vec\" spatial hardware-y])"),
        "{}",
        rvy.facts
    );
    assert!(
        rvy.facts
            .contains("\"read_owned_vec\" spatial capability none])"),
        "{}",
        rvy.facts
    );
    assert!(
        rvy.facts
            .contains("\"read_owned_vec\" spatial hardware-y])"),
        "{}",
        rvy.facts
    );

    let cheriot = infer_target("hbc-cheriot", &src, "rv32emc_xcheriot", &[]);
    assert_eq!(cheriot.status, 0, "{}", cheriot.report);
    assert_eq!(cheriot.functions, 3);
    assert_eq!(cheriot.proven, 1);
    assert_eq!(cheriot.capability, 2);
    assert_eq!(cheriot.soft_capability, 0);
    assert_eq!(cheriot.temporal_unproven, 0);
    assert_eq!(cheriot.spatial_unproven, 0);
    assert_eq!(cheriot.count("W020"), 0, "{}", cheriot.report);
    assert_eq!(cheriot.count("W022"), 0, "{}", cheriot.report);
    let summary = cheriot.report.lines().last().unwrap();
    assert_eq!(
        summary,
        "(summary {:functions 3, :proven 1, :capability 2, :temporal-unproven 0, :spatial-unproven 0, :violations 0})"
    );
    assert!(
        cheriot
            .facts
            .contains("\"read_vec\" temporal capability none])"),
        "{}",
        cheriot.facts
    );
    assert!(
        cheriot
            .facts
            .contains("\"read_vec\" spatial capability none])"),
        "{}",
        cheriot.facts
    );
    assert!(
        cheriot
            .facts
            .contains("\"read_vec\" temporal hardware-cheriot])"),
        "{}",
        cheriot.facts
    );
    assert!(
        cheriot
            .facts
            .contains("\"read_vec\" spatial hardware-cheriot])"),
        "{}",
        cheriot.facts
    );
    assert!(
        !cheriot.facts.contains("soft-capability"),
        "{}",
        cheriot.facts
    );

    let soft_y = infer_target("hbc-soft-y", &src, "rv64imac-softcaps", &[]);
    assert_eq!(soft_y.status, 0, "{}", soft_y.report);
    assert_eq!(soft_y.functions, 3);
    assert_eq!(soft_y.proven, 1);
    assert_eq!(soft_y.capability, 0);
    assert_eq!(soft_y.soft_capability, 1);
    assert_eq!(soft_y.temporal_unproven, 1);
    assert_eq!(soft_y.spatial_unproven, 0);
    assert_eq!(soft_y.count("W020"), 0, "{}", soft_y.report);
    assert_eq!(soft_y.count("W022"), 1, "{}", soft_y.report);
    let summary = soft_y.report.lines().last().unwrap();
    assert_eq!(
        summary,
        "(summary {:functions 3, :proven 1, :soft-capability 1, :temporal-unproven 1, :spatial-unproven 0, :violations 0})"
    );
    assert!(
        soft_y
            .facts
            .contains("\"read_vec\" temporal unproven hand-built-container])"),
        "{}",
        soft_y.facts
    );
    assert!(
        soft_y
            .facts
            .contains("\"read_vec\" spatial soft-capability none])"),
        "{}",
        soft_y.facts
    );
    assert!(
        soft_y.facts.contains("\"read_vec\" temporal none])"),
        "{}",
        soft_y.facts
    );
    assert!(
        soft_y.facts.contains("\"read_vec\" spatial soft-y])"),
        "{}",
        soft_y.facts
    );
    assert!(
        soft_y
            .facts
            .contains("\"read_owned_vec\" spatial soft-capability none])"),
        "{}",
        soft_y.facts
    );
    assert!(
        soft_y.facts.contains("\"read_owned_vec\" spatial soft-y])"),
        "{}",
        soft_y.facts
    );
    assert!(
        !soft_y.facts.contains("hardware-"),
        "soft-y must never emit hardware enforcement: {}",
        soft_y.facts
    );

    let soft_c = infer_target("hbc-soft-cheriot", &src, "rv32imc-softcaps", &[]);
    assert_eq!(soft_c.status, 0, "{}", soft_c.report);
    assert_eq!(soft_c.functions, 3);
    assert_eq!(soft_c.proven, 1);
    assert_eq!(soft_c.capability, 0);
    assert_eq!(soft_c.soft_capability, 2);
    assert_eq!(soft_c.temporal_unproven, 0);
    assert_eq!(soft_c.spatial_unproven, 0);
    assert_eq!(soft_c.count("W020"), 0, "{}", soft_c.report);
    assert_eq!(soft_c.count("W022"), 0, "{}", soft_c.report);
    let summary = soft_c.report.lines().last().unwrap();
    assert_eq!(
        summary,
        "(summary {:functions 3, :proven 1, :soft-capability 2, :temporal-unproven 0, :spatial-unproven 0, :violations 0})"
    );
    assert!(
        soft_c
            .facts
            .contains("\"read_vec\" temporal soft-capability none])"),
        "{}",
        soft_c.facts
    );
    assert!(
        soft_c
            .facts
            .contains("\"read_vec\" spatial soft-capability none])"),
        "{}",
        soft_c.facts
    );
    assert!(
        soft_c
            .facts
            .contains("\"read_vec\" temporal soft-cheriot])"),
        "{}",
        soft_c.facts
    );
    assert!(
        soft_c.facts.contains("\"read_vec\" spatial soft-cheriot])"),
        "{}",
        soft_c.facts
    );
    assert!(
        !soft_c.facts.contains(" capability "),
        "soft-cheriot must never report hardware capability verdict: {}",
        soft_c.facts
    );
    assert!(
        !soft_c.facts.contains("hardware-"),
        "soft-cheriot must never emit hardware enforcement: {}",
        soft_c.facts
    );
}

#[test]
fn contracts_and_checks_distinguish_hardware_and_soft_capability() {
    let src = module(HAND_BUILT_CONTAINER);
    let dir = scratch_dir("hbc-sigs");

    let emit = |name: &str, target: &str| -> String {
        let sig = dir.join(format!("{name}.sig"));
        let sig_s = sig.to_str().unwrap().to_string();
        let r = infer_target(
            &format!("hbc-sig-{name}"),
            &src,
            target,
            &["--emit-signatures", &sig_s],
        );
        assert_eq!(r.status, 0, "{target}: {}", r.report);
        r.signatures
    };

    let sig_rv64 = emit("rv64", "rv64imac");
    assert!(
        sig_rv64.contains("(extern read_vec ") && sig_rv64.contains(":verdict :unproven"),
        "{sig_rv64}"
    );
    assert!(!sig_rv64.contains(":verdict :capability"), "{sig_rv64}");
    assert!(
        !sig_rv64.contains(":verdict :soft-capability"),
        "{sig_rv64}"
    );

    let sig_rvy = emit("rvy", "rv64imacy");
    let rvy_lines: Vec<&str> = sig_rvy.lines().collect();
    assert!(
        rvy_lines
            .iter()
            .any(|l| l.starts_with("(extern read_vec ") && l.contains(":verdict :unproven")),
        "{sig_rvy}"
    );
    assert!(
        rvy_lines
            .iter()
            .any(|l| l.starts_with("(extern read_owned_vec ") && l.contains(":verdict :capability")),
        "{sig_rvy}"
    );

    let sig_cheriot = emit("cheriot", "rv32emc_xcheriot");
    let ch_lines: Vec<&str> = sig_cheriot.lines().collect();
    assert!(
        ch_lines
            .iter()
            .any(|l| l.starts_with("(extern read_vec ") && l.contains(":verdict :capability")),
        "{sig_cheriot}"
    );
    assert!(
        ch_lines
            .iter()
            .any(|l| l.starts_with("(extern read_owned_vec ") && l.contains(":verdict :capability")),
        "{sig_cheriot}"
    );
    assert!(
        !sig_cheriot.contains(":verdict :soft-capability"),
        "{sig_cheriot}"
    );

    let sig_soft_y = emit("soft-y", "rv64imac-softcaps");
    let sy_lines: Vec<&str> = sig_soft_y.lines().collect();
    assert!(
        sy_lines
            .iter()
            .any(|l| l.starts_with("(extern read_vec ") && l.contains(":verdict :unproven")),
        "{sig_soft_y}"
    );
    assert!(
        sy_lines.iter().any(|l| {
            l.starts_with("(extern read_owned_vec ") && l.contains(":verdict :soft-capability")
        }),
        "{sig_soft_y}"
    );
    assert!(!sig_soft_y.contains(":verdict :capability"), "{sig_soft_y}");

    let sig_soft_c = emit("soft-cheriot", "rv32imc-softcaps");
    let sc_lines: Vec<&str> = sig_soft_c.lines().collect();
    assert!(
        sc_lines
            .iter()
            .any(|l| l.starts_with("(extern read_vec ") && l.contains(":verdict :soft-capability")),
        "{sig_soft_c}"
    );
    assert!(
        sc_lines.iter().any(|l| {
            l.starts_with("(extern read_owned_vec ") && l.contains(":verdict :soft-capability")
        }),
        "{sig_soft_c}"
    );
    assert!(!sig_soft_c.contains(":verdict :capability"), "{sig_soft_c}");

    let parse_verdict = |line: &str| -> Verdict {
        let p = write(&dir, "one.sig", line);
        let dir_s = dir.to_str().unwrap().to_string();
        let p_s = p.to_str().unwrap().to_string();
        std::thread::Builder::new()
            .stack_size(8 << 20)
            .spawn(move || {
                let mut system = System::new();
                let file = system.open(p_s.as_bytes(), Access::Read).ok().unwrap();
                let input = Input::new(&mut system, file, None, 2).ok().unwrap();
                let mut reader = Reader::new(input, 0, Limits::new());
                let mut nodes = Nodes::new(&mut system, dir_s.as_bytes(), 2).ok().unwrap();
                let mut types = Types::new(&mut system, dir_s.as_bytes(), 8).ok().unwrap();
                assert!(reader.run(&mut system, &mut nodes).ok().unwrap());
                let c = Contract::parse(&mut system, &mut nodes, &mut types, 0)
                    .ok()
                    .unwrap()
                    .unwrap();
                let mut buf = [0u8; WIDTH];
                c.encode(&mut buf);
                let decoded = Contract::decode(&buf);
                assert!(decoded.verdict == c.verdict);
                types.finish(&mut system);
                nodes.finish(&mut system);
                reader.input.finish();
                system.close(file);
                decoded.verdict
            })
            .unwrap()
            .join()
            .unwrap()
    };

    assert!(
        parse_verdict("(extern f {:abi :c, :retains :none, :verdict :capability} [x i32] i32)\n")
            == Verdict::Capability
    );
    assert!(
        parse_verdict(
            "(extern f {:abi :c, :retains :none, :verdict :soft-capability} [x i32] i32)\n"
        ) == Verdict::SoftCapability
    );
    assert!(
        parse_verdict("(extern f {:abi :c, :retains :none, :verdict :unproven} [x i32] i32)\n")
            == Verdict::Unproven
    );

    let order = [
        Verdict::Proven,
        Verdict::Capability,
        Verdict::SoftCapability,
        Verdict::Unproven,
        Verdict::Violation,
    ];
    for i in 0..order.len() {
        assert!(Verdict::from_code(order[i].code()) == order[i]);
        for j in i..order.len() {
            assert!(order[i].worst(order[j]) == order[j]);
            assert!(order[j].worst(order[i]) == order[j]);
        }
    }

    let soft_y_e = Enforcement::from_checks(Checks {
        bounds: KindCheck::Software,
        lifetime: KindCheck::None,
    });
    assert!(soft_y_e.of(Safety::Spatial) == EnforcedBy::SoftY);
    assert!(soft_y_e.of(Safety::Temporal) == EnforcedBy::None);

    let soft_c_e = Enforcement::from_checks(Checks {
        bounds: KindCheck::Software,
        lifetime: KindCheck::Software,
    });
    assert!(soft_c_e.of(Safety::Spatial) == EnforcedBy::SoftCheriot);
    assert!(soft_c_e.of(Safety::Temporal) == EnforcedBy::SoftCheriot);

    let hw_y_e = Enforcement::from_checks(Checks {
        bounds: KindCheck::Hardware,
        lifetime: KindCheck::None,
    });
    assert!(hw_y_e.of(Safety::Spatial) == EnforcedBy::HardwareY);
    assert!(hw_y_e.of(Safety::Temporal) == EnforcedBy::None);

    let hw_c_e = Enforcement::from_checks(Checks {
        bounds: KindCheck::Hardware,
        lifetime: KindCheck::Hardware,
    });
    assert!(hw_c_e.of(Safety::Spatial) == EnforcedBy::HardwareCheriot);
    assert!(hw_c_e.of(Safety::Temporal) == EnforcedBy::HardwareCheriot);
}

#[test]
fn cap_query_distinguishes_proven_hardware_capability_and_soft_capability() {
    let src = module(HAND_BUILT_CONTAINER);
    let cheriot = infer_target("q-cheriot", &src, "rv32emc_xcheriot", &[]);
    let soft_c = infer_target("q-soft-cheriot", &src, "rv32imc-softcaps", &[]);

    let hw_caps = query_facts(
        "q-hw-caps",
        &cheriot.facts,
        "(select [function kind verdict enforced_by] {:from verdict, :join enforced_by, :where (eq verdict capability), :order-by function})",
    );
    assert!(
        hw_caps.contains("\"read_vec\" spatial capability hardware-cheriot")
            && hw_caps.contains("\"read_vec\" temporal capability hardware-cheriot")
            && hw_caps.contains("\"read_owned_vec\" spatial capability hardware-cheriot"),
        "{hw_caps}"
    );

    let hw_soft = query_facts(
        "q-hw-soft",
        &cheriot.facts,
        "(select [function kind verdict] {:from verdict, :where (eq verdict soft-capability)})",
    );
    assert!(
        !hw_soft.contains("\"read_vec\"") && !hw_soft.contains("\"read_owned_vec\""),
        "hardware CHERIoT must have zero soft-capability rows: {hw_soft}"
    );

    let sc_soft = query_facts(
        "q-sc-soft",
        &soft_c.facts,
        "(select [function kind verdict enforced_by] {:from verdict, :join enforced_by, :where (eq verdict soft-capability), :order-by function})",
    );
    assert!(
        sc_soft.contains("\"read_vec\" spatial soft-capability soft-cheriot")
            && sc_soft.contains("\"read_vec\" temporal soft-capability soft-cheriot")
            && sc_soft.contains("\"read_owned_vec\" spatial soft-capability soft-cheriot"),
        "{sc_soft}"
    );

    let sc_hw = query_facts(
        "q-sc-hw",
        &soft_c.facts,
        "(select [function kind verdict] {:from verdict, :where (eq verdict capability)})",
    );
    assert!(
        !sc_hw.contains("\"read_vec\"") && !sc_hw.contains("\"read_owned_vec\""),
        "soft-cheriot must have zero hardware capability rows: {sc_hw}"
    );

    let sc_proven = query_facts(
        "q-sc-proven",
        &soft_c.facts,
        "(select [function kind verdict] {:from verdict, :where (eq verdict proven), :order-by function})",
    );
    assert!(
        sc_proven.contains("\"read_proven\" spatial proven")
            && sc_proven.contains("\"read_proven\" temporal proven")
            && sc_proven.contains("\"read_owned_vec\" temporal proven"),
        "{sc_proven}"
    );
}
