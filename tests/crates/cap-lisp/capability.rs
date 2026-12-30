// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap_lisp, root};
use cap_lisp::emit::capabilities::cheriot_round_trip;

const SOFT: &[&str] = &["--target", "rv64imac-softcaps"];
const SOFT_CHERIOT: &[&str] = &["--target", "rv32imac-softcaps"];
const NONE: &[&str] = &["--target", "rv64imac"];
const SOFT_HYBRID: &[&str] = &["--target", "rv64imac-softcaps-hybrid"];
const RVY: &[&str] = &["--target", "rv64imacy"];
const CHERIOT: &[&str] = &["--target", "rv32emc_xcheriot"];

fn check(target: &[&str], functions: &str) -> crate::Run {
    let mut args = vec!["check"];
    args.extend_from_slice(target);
    cap_lisp(
        &args,
        &format!(
            "(ns m)\n(record item [v u32, link (ptr item) {{:no-subobject-bounds true}}, w u32])\n{functions}\n"
        ),
    )
}

fn accepted(target: &[&str], functions: &str) {
    let r = check(target, functions);
    assert_eq!(r.status, 0, "{target:?} {functions}\n{}", r.stderr);
}

fn rejected(target: &[&str], functions: &str, code: &str) {
    let r = check(target, functions);
    assert_eq!(
        r.codes(),
        vec![code],
        "{target:?} {functions}\n{}",
        r.stderr
    );
}

#[test]
fn every_mnemonic_in_the_table_is_an_instruction() {
    let tables = root().join("tables");
    let ops = std::fs::read_to_string(tables.join("capability/operations.lisp")).unwrap();
    let rvy = std::fs::read_to_string(tables.join("rvy.lisp")).unwrap();
    let cheriot = std::fs::read_to_string(tables.join("cheriot.lisp")).unwrap();
    let words = [
        "integer",
        "computed",
        "address",
        "descriptor",
        "helper",
        "checked",
    ];
    let mut seen = 0;
    let mut forms = Vec::new();
    let mut current = String::new();
    for line in ops.lines() {
        if line.starts_with("(operation ") {
            if !current.is_empty() {
                forms.push(current);
            }
            current = line.to_string();
        } else if !current.is_empty() && (line.starts_with(' ') || line.starts_with('\t')) {
            current.push(' ');
            current.push_str(line.trim());
        } else if !current.is_empty() {
            forms.push(current);
            current = String::new();
        }
    }
    if !current.is_empty() {
        forms.push(current);
    }
    for line in forms {
        for (key, table) in [(":rvy ", &rvy), (":cheriot ", &cheriot)] {
            let entry = &line[line.find(key).unwrap() + key.len()..];
            let entry = &entry[..entry.find([',', '}']).unwrap()];
            let entry = entry.trim_start_matches('[').trim_end_matches(']');
            for m in entry.split_whitespace().filter(|m| !words.contains(m)) {
                assert!(table.contains(&format!("(insn {m} ")), "{m} in {line}");
                seen += 1;
            }
        }
    }
    assert!(seen > 40, "{seen}");
}

#[test]
fn each_realisation_lacks_what_its_hardware_lacks() {
    let build = "(defn f [c (cap u8), d (cap u8)] (cap u8) (cap-build c d))";
    let seal = "(defn f [c (cap u8), k (cap u8)] (sealed u8) (cap-seal c k))";
    let entry = "(defn f [c (cap u8)] (sealed u8) (cap-seal-entry c))";
    rejected(CHERIOT, build, "F004");
    accepted(RVY, build);
    rejected(RVY, seal, "F004");
    accepted(CHERIOT, seal);
    rejected(CHERIOT, entry, "F004");
    accepted(RVY, entry);
    rejected(SOFT, build, "F004");
    rejected(SOFT, seal, "F004");
    accepted(SOFT, entry);
    rejected(SOFT_CHERIOT, build, "F004");
    accepted(SOFT_CHERIOT, seal);
    rejected(SOFT_CHERIOT, entry, "F004");
    let r = check(SOFT_CHERIOT, build);
    assert!(
        r.stderr
            .contains("CHERIoT in software (-softcaps: compiler checks)"),
        "{}",
        r.stderr
    );
    let r = check(CHERIOT, build);
    assert!(
        r.stderr.contains("CHERIoT has no such operation"),
        "{}",
        r.stderr
    );
    let r = check(SOFT, seal);
    assert!(
        !r.stderr.contains("CHERI"),
        "soft is not CHERI: {}",
        r.stderr
    );
}

#[test]
fn permissions_a_realisation_cannot_hold_are_f003() {
    let restrict = |p: &str| format!("(defn f [c (cap u8)] (cap u8) (cap-restrict c ({p})))");
    for t in [SOFT, SOFT_CHERIOT, RVY, CHERIOT] {
        accepted(t, &restrict("load"));
        accepted(t, &restrict("load store load-cap store-cap load-mutable"));
    }
    rejected(RVY, &restrict("load store-cap"), "F003");
    rejected(CHERIOT, &restrict("load store-cap"), "F003");
    rejected(SOFT, &restrict("load store-cap"), "F003");
    rejected(SOFT, &restrict("load load-mutable"), "F003");
    rejected(SOFT_CHERIOT, &restrict("load load-cap store-local"), "F003");
    accepted(SOFT_CHERIOT, &restrict("seal unseal user0"));
    rejected(RVY, &restrict("load load-mutable"), "F003");
    rejected(RVY, &restrict("system"), "F003");
    accepted(RVY, &restrict("execute system load"));
    rejected(CHERIOT, &restrict("load load-cap store-local"), "F003");
    accepted(
        CHERIOT,
        &restrict("global load store load-cap store-cap store-local"),
    );
    rejected(RVY, &restrict("global load"), "F003");
    rejected(SOFT, &restrict("seal"), "F003");
    accepted(CHERIOT, &restrict("seal unseal user0"));
    rejected(
        CHERIOT,
        "(defn f [c (cap u8 :permissions (store-cap))] bool (cap-valid? c))",
        "F003",
    );
    rejected(SOFT, &restrict("frob"), "E005");
}

#[test]
fn cheriot_compression_keeps_each_format_whole() {
    let mut kept = 0;
    for bits in 0u64..4096 {
        let back = cheriot_round_trip(bits);
        assert_eq!(cheriot_round_trip(back), back, "{bits:#x}");
        assert_eq!(back & !bits, 0, "{bits:#x} gains {back:#x}");
        if back == bits {
            kept += 1;
        }
    }
    assert_eq!(kept, 64);
}

#[test]
fn operations_are_typed() {
    for t in [SOFT, RVY, CHERIOT] {
        accepted(
            t,
            "(defn f [c (cap u8), n usize] ptraddr (cap-address (cap-narrow (cap-add c 4) n)))",
        );
        accepted(
            t,
            "(defn f [c (cap u8)] bool (cap-valid? (cap-with-address c (cap-base c))))",
        );
        accepted(t, "(defn f [p (cap (cap u8))] (cap u8) (cap-load p))");
        accepted(
            t,
            "(defn f [p (cap (cap u8)), c (cap u8)] unit (cap-store p c))",
        );
        rejected(t, "(defn f [x u32] ptraddr (cap-address x))", "E005");
        rejected(t, "(defn f [c (cap u8)] ptraddr (cap-address c c))", "E005");
        rejected(t, "(defn f [p (cap u32)] u32 (cap-load p))", "E005");
    }
    accepted(
        CHERIOT,
        "(defn f [s (sealed u8), k (cap u8)] (cap u8) (cap-unseal s k))",
    );
    rejected(
        CHERIOT,
        "(defn f [s (cap u8), k (cap u8)] (cap u8) (cap-unseal s k))",
        "E005",
    );
}

#[test]
fn pointers_rebuilt_from_integers_are_refused_on_cheri() {
    let xor = "(defn f [a ptraddr, b ptraddr] (ptr item) (cast.bits (ptr item) (xor a b)))";
    rejected(RVY, xor, "E005");
    rejected(CHERIOT, xor, "E005");
    accepted(SOFT_HYBRID, xor);
    rejected(SOFT, xor, "E005");
    let to_cap = "(defn f [a ptraddr, b ptraddr] (cap item) (cast.bits (cap item) (xor a b)))";
    rejected(SOFT, to_cap, "E005");
    rejected(SOFT_CHERIOT, to_cap, "E005");
    for t in [SOFT, RVY, CHERIOT] {
        accepted(t, "(defn f [a uintcap, b usize] uintcap (xor a b))");
        accepted(
            t,
            "(defn f [a uintcap] (ptr item) (cast.bits (ptr item) (and a -8)))",
        );
    }
    rejected(
        RVY,
        "(defn f [a usize, b uintcap] uintcap (xor a b))",
        "E005",
    );
}

#[test]
fn deriving_from_a_root_is_unsafe_and_privileged() {
    for t in [SOFT, RVY, CHERIOT] {
        accepted(
            t,
            "(defn f [r (cap u8)] (cap u8) (unsafe {:safety \"boot\"} (cap-derive r 0x1000 64 :privileged)))",
        );
        rejected(
            t,
            "(defn f [r (cap u8)] (cap u8) (unsafe {:safety \"boot\"} (cap-derive r 0x1000 64)))",
            "E002",
        );
        rejected(
            t,
            "(defn f [r (cap u8)] (cap u8) (cap-derive r 0x1000 64 :privileged))",
            "E002",
        );
    }
}

#[test]
fn container_of_needs_a_field_without_subobject_bounds() {
    for t in [SOFT, RVY, CHERIOT] {
        accepted(
            t,
            "(defn f [p (ptr (ptr item))] (ptr item) (container-of p item link))",
        );
        rejected(
            t,
            "(defn f [p (ptr u32)] (ptr item) (container-of p item w))",
            "E005",
        );
        rejected(
            t,
            "(defn f [p (ptr u32)] (ptr item) (container-of p item nope))",
            "E005",
        );
    }
}

#[test]
fn spare_low_bits_are_read() {
    for t in [SOFT, RVY, CHERIOT] {
        accepted(t, "(defn f [r (cap u64)] usize (cap-low-bits r))");
    }
}

#[test]
fn trap_texts_describe_each_realisation() {
    let text = std::fs::read_to_string(root().join("tables/explain/T.lisp")).unwrap();
    let t02 = &text[text.find("(explain T02").unwrap()..];
    let t02 = &t02[..t02.find("\n(explain").unwrap()];
    for word in [
        "CHERIoT",
        "revocation on load",
        "RV64Y",
        "operating system",
        "soft",
        "undefined",
        "lease check",
    ] {
        assert!(t02.contains(word), "T02 lacks {word}: {t02}");
    }
    let t01 = &text[text.find("(explain T01").unwrap()..];
    let t01 = &t01[..t01.find("\n(explain").unwrap()];
    assert!(t01.contains("not CHERI"), "{t01}");
}

fn scenarios(target: &[&str], flavour: &str) -> String {
    let path = root().join("tests/crates/cap-lisp/data/capability/scenarios.lisp");
    let source = std::fs::read_to_string(&path).unwrap();
    let r = crate::lower::lower_with(&target[1..], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let golden = path.with_file_name(format!("scenarios.{flavour}.lowered"));
    crate::bless(&golden, &r.stdout);
    let expected = std::fs::read_to_string(&golden).unwrap();
    assert_eq!(r.stdout, expected, "{} differs", golden.display());
    r.stdout
}

fn body<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let start = format!("(function {name} ");
    let mut out = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if line.starts_with(&start) {
            inside = true;
        }
        if inside {
            out.push(line);
            if line.starts_with("(end-function") {
                break;
            }
        }
    }
    out
}

#[test]
fn each_scenario_lowers_on_each_flavour() {
    let rvy = scenarios(RVY, "rvy");
    let cheriot = scenarios(CHERIOT, "cheriot");
    let soft = scenarios(SOFT, "soft-y");
    scenarios(SOFT_CHERIOT, "soft-cheriot");
    let hybrid = scenarios(SOFT_HYBRID, "soft-y-hybrid");
    let p = body(&soft, "pointer");
    assert!(
        p.contains(&"(result pair 16)") && p.contains(&"(li a3 1)"),
        "{p:#?}"
    );
    assert!(
        p.contains(&"(call __cap_soft_root [(int %1) (int a1) (int a2) (int a3)] (int %2))"),
        "{p:#?}"
    );
    assert!(body(&hybrid, "pointer").contains(&"(result int 8)"));
    assert!(body(&soft, "big").contains(&"(li a1 1000448)"));
    assert!(body(&hybrid, "big").contains(&"(call fill [(int a0)] [])"));
    assert!(body(&rvy, "widen").contains(&"(ybndsw a0 a1 a2)"));
    assert!(
        body(&cheriot, "widen")
            .iter()
            .any(|l| l.starts_with("(csetboundsexact ")),
        "{:#?}",
        body(&cheriot, "widen")
    );
    let w = body(&soft, "widen");
    assert!(
        w.contains(&"(call __cap_soft_mask [(int %3)] (int a0))"),
        "{w:#?}"
    );
    assert!(w.contains(&"(bne a2 zero .Lwiden.T08)"), "{w:#?}");
    assert!(w.contains(&"(call __cap_soft_narrow [(pair %1 %2) (int %3)] (pair %1 %2))"));
    assert!(w.contains(&"(beq %2 zero .Lwiden.T02)"), "{w:#?}");
    let p = body(&soft, "pick");
    for line in [
        "(blt a0 zero .Lpick.T04)",
        "(bltu a2 a3 .Lpick.T01)",
        "(bltu a3 a4 .Lpick.T01)",
        "(li a1 262144)",
        "(bne a3 a1 .Lpick.T03)",
    ] {
        assert!(p.contains(&line), "{line} {p:#?}");
    }
    assert!(body(&rvy, "keep-load").contains(&"(li a1 -262145)"));
    assert!(
        body(&cheriot, "keep-load")
            .iter()
            .any(|l| l.starts_with("(li ") && l.ends_with(" 32)")),
        "{:#?}",
        body(&cheriot, "keep-load")
    );
    let b = body(&cheriot, "big");
    assert!(b.contains(&"(slot a 1001472 2048)"), "{b:#?}");
    assert!(body(&soft, "big").contains(&"(slot a 1000448 1024)"));
    let soft_cheriot = std::fs::read_to_string(
        root().join("tests/crates/cap-lisp/data/capability/scenarios.soft-cheriot.lowered"),
    )
    .unwrap();
    assert!(body(&soft_cheriot, "big").contains(&"(slot a 1001472 2048)"));
    assert!(b.contains(&"(csetboundsexact a2 a0 a1)"));
    assert!(!b.iter().any(|l| l.contains("T08")));
    assert!(body(&rvy, "big").contains(&"(slot a 1000448 1024)"));
    let c = body(&cheriot, "copy-nodes");
    assert_eq!(c.iter().filter(|l| l.starts_with("(sc ")).count(), 4);
    assert_eq!(
        body(&rvy, "copy-nodes")
            .iter()
            .filter(|l| l.starts_with("(sy "))
            .count(),
        4
    );
    assert!(body(&rvy, "same?").contains(&"(mv a1 a0)"));
    assert!(body(&rvy, "exact?").contains(&"(yeq a2 a0 a1)"));
    assert!(
        body(&cheriot, "exact?")
            .iter()
            .any(|l| l.starts_with("(cseqx ")),
        "{:#?}",
        body(&cheriot, "exact?")
    );
    let soft_same = body(&soft, "same?");
    let xors: Vec<&&str> = soft_same
        .iter()
        .filter(|l| l.starts_with("(xor "))
        .collect();
    assert_eq!(xors, vec![&"(xor a2 a0 a1)"], "{soft_same:#?}");
    assert!(body(&rvy, "pointer").contains(&"(yseale a1 a0)"));
    assert!(body(&cheriot, "pointer").contains(&"(addr a0 (entry target))"));
}

#[test]
fn cheriot_attributes_are_checked_and_kept() {
    let source = "(defn e {:compartment \"net\", :entry true, :interrupts :disabled, :min-stack 256} [] unit unit)";
    accepted(CHERIOT, source);
    rejected(RVY, "(defn e {:entry true} [] unit unit)", "F004");
    rejected(SOFT, "(defn e {:libcall true} [] unit unit)", "F004");
    rejected(
        CHERIOT,
        "(defn e {:interrupts :sometimes} [] unit unit)",
        "E002",
    );
    rejected(CHERIOT, "(defn e {:compartment :net} [] unit unit)", "E002");
    let r = crate::lower::lower_with(&CHERIOT[1..], &format!("(ns m)\n{source}\n"));
    assert!(
        r.stdout.contains(
            "(function e {:compartment \"net\" :entry true :interrupts :disabled :min-stack 256})"
        ),
        "{}",
        r.stdout
    );
}

#[test]
fn devices_and_allocation_lower() {
    let source = "(ns m)\n(mmio-import uart (ptr u32) {:address 0x10000000})\n(defn r [] u32 (deref uart))\n(defn a [] (own u32) (cap-alloc u32))\n(defn f [o (own u32)] unit (cap-free (move o)))\n";
    let r = crate::lower::lower_with(&CHERIOT[1..], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(addr a0 (mmio uart))"), "{}", r.stdout);
    assert!(
        r.stdout
            .contains("(call __cap_alloc [(int a0) (int a1)] (cap a2))")
    );
    let f = body(&r.stdout, "f");
    assert!(
        f.iter().any(|l| l.starts_with("(lc ") && l.contains("(slot o 0))"))
            || f.contains(&"(lc a1 (mem a0 0))"),
        "{f:#?}"
    );
    assert!(
        f.iter().any(|l| l.starts_with("(sw ") && l.contains("(slot o 0))"))
            || f.contains(&"(sw a2 (mem a0 0))"),
        "{f:#?}"
    );
    assert!(
        f.iter().any(|l| l.starts_with("(call __cap_free [(cap ")),
        "{f:#?}"
    );
    let r = crate::lower::lower_with(&SOFT[1..], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(call __cap_alloc [(int a0) (int a1)] (pair %1 %2))"),
        "{}",
        r.stdout
    );
}

#[test]
fn a_lease_on_a_field_is_narrowed_and_a_read_lease_cannot_store() {
    let source = "(ns m)\n(record item [v u32, link (ptr item) {:no-subobject-bounds true}, w u32])\n(declare look [r (lease read u32)] unit)\n(declare look-p [r (lease read (ptr item))] unit)\n(declare poke [r (lease write u32)] unit)\n(defn b1 [x item] unit (look (borrow (field x w))))\n(defn b2 [x item] unit (look-p (borrow (field x link))))\n(defn b3 [] unit (let [^:mut n (the u32 1)] (poke (borrow-mut n))))\n";
    let rvy = crate::lower::lower_with(&RVY[1..], source);
    assert_eq!(rvy.status, 0, "{}", rvy.stderr);
    let b1 = body(&rvy.stdout, "b1");
    assert!(b1.contains(&"(ybndsrw a2 a0 a1)"), "{b1:#?}");
    assert!(b1.contains(&"(ypermc a1 a2 a0)"), "{b1:#?}");
    let b2 = body(&rvy.stdout, "b2");
    assert!(!b2.iter().any(|l| l.starts_with("(ybndsrw")), "{b2:#?}");
    assert!(
        !body(&rvy.stdout, "b3")
            .iter()
            .any(|l| l.starts_with("(ypermc"))
    );
    let cheriot = crate::lower::lower_with(&CHERIOT[1..], source);
    assert_eq!(cheriot.status, 0, "{}", cheriot.stderr);
    assert!(body(&cheriot.stdout, "b1").contains(&"(li a0 4091)"));
    let soft = crate::lower::lower_with(&SOFT_HYBRID[1..], source);
    assert_eq!(soft.status, 0, "{}", soft.stderr);
    assert!(
        body(&soft.stdout, "b1").contains(&"(li a0 4)"),
        "{}",
        soft.stdout
    );
    assert!(
        body(&soft.stdout, "b2").contains(&"(li a1 24)"),
        "{}",
        soft.stdout
    );
    assert!(body(&soft.stdout, "b1").contains(&"(li a0 262178)"));
    assert!(
        body(&soft.stdout, "b3")
            .iter()
            .any(|l| l.ends_with(" 262179)"))
    );
}

#[test]
fn memory_forms_keep_every_byte() {
    let source = "(ns m)\n(declare big40 [a (array u32 40)] unit)\n(defn h [] unit (big40 (uninit (array u32 40))))\n(defn a [n usize] (own u32) (cap-alloc u32 n))\n(defn c7 [d (lease write (array u32 2)), s (lease read (array u32 2))] unit (copy-bytes d s 7))\n";
    let r = crate::lower::lower_with(&["rv64iac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        body(&r.stdout, "h")
            .iter()
            .any(|l| l.starts_with("(call big40 [(int "))
    );
    assert!(
        body(&r.stdout, "a")
            .iter()
            .any(|l| l.starts_with("(call __cap_mul_trap_u64 "))
    );
    let c = body(&r.stdout, "c7");
    assert_eq!(
        c.iter().filter(|l| l.starts_with("(sb ")).count(),
        7,
        "{c:#?}"
    );
}

fn owners(target: &[&str], flavour: &str) -> String {
    let path = root().join("tests/crates/cap-lisp/data/capability/owners.lisp");
    let source = std::fs::read_to_string(&path).unwrap();
    let r = crate::lower::lower_with(&target[1..], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let golden = path.with_file_name(format!("owners.{flavour}.lowered"));
    crate::bless(&golden, &r.stdout);
    let expected = std::fs::read_to_string(&golden).unwrap();
    assert_eq!(r.stdout, expected, "{} differs", golden.display());
    r.stdout
}

fn frees(lines: &[&str]) -> usize {
    lines
        .iter()
        .filter(|l| l.starts_with("(call __cap_free "))
        .count()
}

#[test]
fn owners_are_released_at_the_end_of_their_scope() {
    for (target, flavour) in [
        (SOFT, "soft-y"),
        (SOFT_CHERIOT, "soft-cheriot"),
        (RVY, "rvy"),
        (CHERIOT, "cheriot"),
        (NONE, "none"),
    ] {
        let text = owners(target, flavour);
        assert_eq!(frees(&body(&text, "let-end")), 1, "{flavour}");
        assert_eq!(frees(&body(&text, "param")), 1, "{flavour}");
        assert_eq!(frees(&body(&text, "moved")), 1, "{flavour}");
        assert_eq!(frees(&body(&text, "freed")), 2, "{flavour}");
        assert_eq!(frees(&body(&text, "early")), 2, "{flavour}");
        assert_eq!(frees(&body(&text, "looping")), 2, "{flavour}");
        assert_eq!(frees(&body(&text, "jumping")), 1, "{flavour}");
        assert_eq!(frees(&body(&text, "assign")), 2, "{flavour}");
        assert_eq!(frees(&body(&text, "fields")), 2, "{flavour}");
        let many = body(&text, "many");
        assert_eq!(frees(&many), 1, "{flavour}");
        assert!(
            many.iter().any(|l| l.starts_with("(bne ")),
            "{flavour} {many:#?}"
        );
        let tagged = body(&text, "tagged");
        assert_eq!(frees(&tagged), 2, "{flavour}");
        assert!(tagged.iter().any(|l| l.starts_with("(lbu ")), "{flavour}");
        assert_eq!(frees(&body(&text, "fresh")), 1, "{flavour}");
        assert_eq!(frees(&body(&text, "leak")), 1, "{flavour}");
        assert_eq!(frees(&body(&text, "dropped")), 1, "{flavour}");
        assert_eq!(frees(&body(&text, "global")), 1, "{flavour}");
        let through = body(&text, "through");
        let free = through
            .iter()
            .position(|l| l.starts_with("(call __cap_free "))
            .unwrap();
        assert!(
            through[free..]
                .iter()
                .any(|l| ["(sd ", "(sw ", "(sy ", "(sc "]
                    .iter()
                    .any(|s| l.starts_with(s))),
            "{flavour} {through:#?}"
        );
        let m = body(&text, "moved");
        let skip = m.iter().position(|l| l.starts_with("(beq ")).unwrap();
        let free = m
            .iter()
            .position(|l| l.starts_with("(call __cap_free "))
            .unwrap();
        assert!(skip < free, "{flavour} {m:#?}");
    }
    let soft = owners(SOFT, "soft-y");
    let m = body(&soft, "moved");
    let read = m.iter().position(|l| *l == "(ld %1 (mem a0 0))").unwrap();
    let zeroed = m.iter().position(|l| *l == "(sd a1 (mem a0 0))").unwrap();
    assert!(read < zeroed, "{m:#?}");
    let t = body(&soft, "through");
    let check = t
        .iter()
        .position(|l| l.starts_with("(beq %1 zero .Lthrough.T02)"))
        .unwrap();
    let free = t
        .iter()
        .position(|l| l.starts_with("(call __cap_free "))
        .unwrap();
    assert!(check < free, "{t:#?}");
    let rvy = owners(RVY, "rvy");
    let e = body(&rvy, "early");
    let b = e.iter().position(|l| *l == "(addr a0 (slot b 0))").unwrap();
    let a = e.iter().position(|l| *l == "(addr a0 (slot a 0))").unwrap();
    assert!(b < a, "{e:#?}");
}

#[test]
fn implicit_owner_moves_are_written_out() {
    let source = "(ns m)\n(record two [p (own u32), q u32])\n(declare take [o (own u32)] unit)\n(defn a [o (own u32)] unit (take o))\n(defn b [o (own u32)] unit (cap-free (move o)))\n(defn c [r two] u32 (begin (take (field r p)) 0))\n(defn d [o (own u32)] u32 (deref o))\n";
    let r = cap_lisp(&["check", "--target", "rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(take (move o))"), "{}", r.stdout);
    assert!(r.stdout.contains("(cap-free (move o))") && !r.stdout.contains("(move (move"));
    assert!(
        r.stdout.contains("(take (move (field r p)))"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("(deref o)"), "{}", r.stdout);
}

#[test]
fn without_a_flavour_capability_types_are_plain_pointers() {
    for op in [
        "(cap-narrow c 4)",
        "(cap-narrow-round c 4)",
        "(cap-restrict c (load))",
        "(cap-length c)",
        "(cap-base c)",
        "(cap-top c)",
        "(cap-perms c)",
        "(cap-valid? c)",
        "(cap-type c)",
        "(cap-seal-entry c)",
    ] {
        let source = format!("(defn f [c (cap u32)] unit (forget {op}))");
        let r = check(NONE, &source);
        assert_eq!(r.codes(), ["F004"], "{op}: {}", r.stderr);
        assert!(
            r.stderr.contains("plain pointers (capabilities erased)"),
            "{}",
            r.stderr
        );
    }
    let source = "(ns m)\n(record item [v u32, w u32])\n(declare look [r (lease read u32)] unit)\n(defn a [c (cap u32)] ptraddr (cap-address c))\n(defn b [x item] unit (look (borrow (field x w))))\n(defn d [r (lease read u32)] u32 (deref r))\n";
    let r = crate::lower::lower_with(&NONE[1..], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let a = body(&r.stdout, "a");
    assert!(
        a.contains(&"(param c 0 0 int)") && a.contains(&"(result int 8)"),
        "{a:#?}"
    );
    let b = body(&r.stdout, "b");
    assert!(
        b.contains(&"(addi a1 a0 4)") && b.contains(&"(call look [(int a1)] [])"),
        "{b:#?}"
    );
    let d = body(&r.stdout, "d");
    assert!(!d.iter().any(|l| l.contains(".T0")), "{d:#?}");
}

#[test]
fn a_sealed_capability_is_not_an_access() {
    let deref = "(defn f [s (sealed u32)] u32 (deref s))";
    for t in [SOFT, SOFT_CHERIOT, RVY, CHERIOT] {
        let r = check(t, deref);
        assert_eq!(r.codes(), ["E005"], "{t:?} {}", r.stderr);
        assert!(
            r.stderr.contains("unseal it with cap-unseal first"),
            "{}",
            r.stderr
        );
    }
    let source = "(ns m)\n(defn f [s (sealed (cap u32))] (cap u32) (cap-load s))\n";
    let r = crate::lower::lower_with(&SOFT_CHERIOT[1..], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = body(&r.stdout, "f");
    assert!(f.contains(&"(blt a1 zero .Lf.T04)"), "{f:#?}");
    assert!(
        f.iter()
            .any(|l| l.starts_with("(call __cap_soft_load_filter [(pair ")),
        "{f:#?}"
    );
}

#[test]
fn emulated_capabilities_are_filtered_on_load_and_store() {
    let source = "(ns m)\n(record holder {:repr :c} [c (cap u32), n u32])\n(defn get [l (lease read holder)] holder (deref l))\n(defn put [l (lease write (cap u32)), v (cap u32)] unit (set! (deref l) v))\n";
    for target in [SOFT, SOFT_CHERIOT] {
        let r = crate::lower::lower_with(&target[1..], source);
        assert_eq!(r.status, 0, "{}", r.stderr);
        let get = body(&r.stdout, "get");
        assert!(
            get.iter()
                .any(|l| l.starts_with("(call __cap_soft_load_filter_at [(int ")),
            "{get:#?}"
        );
        let put = body(&r.stdout, "put");
        assert!(
            put.iter()
                .any(|l| l.starts_with("(call __cap_soft_store_filter [(pair ")),
            "{put:#?}"
        );
    }
}

#[test]
fn alloca_with_variadic_call_reserves_outgoing_stack_below_alloca() {
    let source = "(ns m)\n\
        (extern vfn {:abi :c, :variadic true} [fmt (ptr u8)] unit)\n\
        (defn f [fmt (ptr u8), n usize] unit\n\
          (let [buf (alloca u8 n)]\n\
            (vfn fmt buf)))\n";
    let lower = crate::lower::lower_with(&["rv64imacy"], source);
    assert_eq!(lower.status, 0, "{}", lower.stderr);
    let emitted = cap_lisp(&["emit", "--target", "rv64imacy"], &lower.stdout);
    assert_eq!(emitted.status, 0, "{}", emitted.stderr);
    let lines: Vec<&str> = emitted.stdout.lines().map(str::trim).collect();
    let sub_pos = lines
        .iter()
        .position(|l| l.starts_with("(yaddi sp sp -16)"))
        .expect(&emitted.stdout);
    let store_pos = lines[sub_pos..]
        .iter()
        .position(|l| l.contains("(mem sp 0)"))
        .expect(&emitted.stdout)
        + sub_pos;
    let restore_pos = lines[store_pos..]
        .iter()
        .position(|l| l.starts_with("(yaddi sp sp 16)"))
        .expect(&emitted.stdout)
        + store_pos;
    assert!(sub_pos < store_pos && store_pos < restore_pos, "{}", emitted.stdout);
}

#[test]
fn addr_of_slice_index_allows_one_past_end_while_deref_traps() {
    let source = "(ns m)\n\
        (defn end-ptr [s (slice u32), n usize] (ptr u32)\n\
          (addr-of (index s n)))\n\
        (defn elem-val [s (slice u32), n usize] u32\n\
          (index s n))\n";
    let lower = crate::lower::lower_with(&["rv64imacy"], source);
    assert_eq!(lower.status, 0, "{}", lower.stderr);
    let end_fn = body(&lower.stdout, "end-ptr");
    assert!(
        end_fn.iter().any(|l| l.starts_with("(bltu ")),
        "expected bltu (idx <= len) for (addr-of (index s n)):\n{end_fn:#?}"
    );
    assert!(
        !end_fn.iter().any(|l| l.starts_with("(bgeu ")),
        "addr-of slice index must not trap at idx == len:\n{end_fn:#?}"
    );
    let elem_fn = body(&lower.stdout, "elem-val");
    assert!(
        elem_fn.iter().any(|l| l.starts_with("(bgeu ")),
        "expected bgeu (idx < len) for slice element dereference:\n{elem_fn:#?}"
    );
}
