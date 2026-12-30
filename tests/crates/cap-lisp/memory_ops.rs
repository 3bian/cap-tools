// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap_lisp, root};

fn data(name: &str) -> std::path::PathBuf {
    root()
        .join("tests/crates/cap-lisp/data/memory_ops")
        .join(name)
}

fn check(target: &[&str], source: &str) -> crate::Run {
    let mut args = vec!["check", "--target"];
    args.extend_from_slice(target);
    cap_lisp(&args, source)
}

fn lowered(target: &[&str], source: &str) -> crate::Run {
    let checked = check(target, source);
    if checked.status != 0 {
        return checked;
    }
    let mut args = vec!["lower", "--target"];
    args.extend_from_slice(target);
    cap_lisp(&args, &checked.stdout)
}

fn emitted(target: &[&str], lowered: &str) -> String {
    let mut args = vec!["emit", "--target"];
    args.extend_from_slice(target);
    let r = cap_lisp(&args, lowered);
    assert_eq!(r.status, 0, "{}", r.stderr);
    r.stdout
}

fn function<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let start = format!("(function {name} ");
    let end = format!("(end-function {name})");
    let mut out = Vec::new();
    for line in text.lines().skip_while(|l| !l.starts_with(&start)) {
        out.push(line);
        if line == end {
            break;
        }
    }
    assert!(!out.is_empty(), "no function {name}");
    out
}

fn heads(text: &str, name: &str) -> Vec<String> {
    function(text, name)
        .iter()
        .filter(|l| !l.contains("(slot ") && !l.starts_with("(param") && !l.starts_with("(result"))
        .map(|l| {
            l.split(' ')
                .next()
                .unwrap()
                .trim_start_matches('(')
                .to_string()
        })
        .collect()
}

fn has_run(heads: &[String], run: &[&str]) -> bool {
    heads
        .windows(run.len())
        .any(|w| w.iter().zip(run).all(|(a, b)| a == b))
}

const GOLDENS: [(&str, &str, &[&str], bool); 5] = [
    ("ops", "rv64imac", &["rv64imac"], true),
    ("ops", "rv32imac", &["rv32imac"], false),
    ("ops", "rv64imacy", &["rv64imacy"], true),
    ("small", "rv64imac", &["rv64imac"], true),
    ("small", "rv32imac", &["rv32imac"], false),
];

#[test]
fn every_form_lowers_as_its_golden() {
    for (file, name, target, emit) in GOLDENS {
        let source = std::fs::read_to_string(data(&format!("{file}.lisp"))).unwrap();
        let r = lowered(target, &source);
        assert_eq!(r.status, 0, "{file} {name}: {}", r.stderr);
        let path = data(&format!("{file}.{name}.lowered"));
        crate::bless(&path, &r.stdout);
        let expected = std::fs::read_to_string(&path).unwrap();
        assert_eq!(r.stdout, expected, "{} differs", path.display());
        if emit {
            let e = emitted(target, &r.stdout);
            let path = data(&format!("{file}.{name}.emitted"));
            crate::bless(&path, &e);
            let expected = std::fs::read_to_string(&path).unwrap();
            assert_eq!(e, expected, "{} differs", path.display());
        }
    }
}

#[test]
fn atoms_are_fenced_sequentially_consistent() {
    let source = std::fs::read_to_string(data("ops.lisp")).unwrap();
    let r = lowered(&["rv64imac"], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let text = &r.stdout;
    assert!(has_run(&heads(text, "a-load"), &["fence", "lw", "fence"]));
    assert!(function(text, "a-load").contains(&"(fence r rw)"));
    assert!(has_run(&heads(text, "a-store"), &["fence", "sw", "fence"]));
    assert!(function(text, "a-store").contains(&"(fence rw w)"));
    assert!(!heads(text, "a-swap").contains(&"fence".to_string()));
    assert!(has_run(
        &heads(text, "a-cas"),
        &["cmpxchg.w", "xor", "sltiu"]
    ));
    assert!(!heads(text, "a-cas").contains(&"fence".to_string()));
    assert!(heads(text, "a-cas-usize").contains(&"cmpxchg.d".to_string()));
    let swap = function(text, "a-swap");
    let line = swap.iter().find(|l| l.starts_with("(amoswap.w")).unwrap();
    assert_eq!(*line, "(amoswap.w a2 a1 (mem a0 0) 1 1)", "{swap:#?}");
    assert!(heads(text, "a-local").contains(&"fence".to_string()));
    let twice = function(text, "v-twice");
    assert_eq!(twice.iter().filter(|l| l.starts_with("(lw ")).count(), 2);
    assert!(!twice.iter().any(|l| l.starts_with("(fence")));
}

#[test]
fn swap_is_a_retry_loop_around_a_compare_and_set() {
    let source = std::fs::read_to_string(data("ops.lisp")).unwrap();
    let r = lowered(&["rv64imac"], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "a-twice");
    let top = f.iter().position(|l| l.starts_with("(label ")).unwrap();
    let label = f[top].trim_start_matches("(label ").trim_end_matches(')');
    let load = top + f[top..].iter().position(|l| l.starts_with("(lw ")).unwrap();
    let op = f
        .iter()
        .position(|l| l.starts_with("(call twice "))
        .unwrap();
    let cas = f.iter().position(|l| l.starts_with("(cmpxchg.w ")).unwrap();
    let back = f
        .iter()
        .position(|l| l.starts_with("(bne ") && l.ends_with(&format!(" {label})")))
        .unwrap();
    assert!(
        top < load && load < op && op < cas && cas < back,
        "a-twice: {f:#?}"
    );
    for name in ["a-bump", "a-bump-vals", "a-field"] {
        let f = function(&r.stdout, name);
        let amo = f.iter().position(|l| l.starts_with("(amoadd.w ")).unwrap();
        let add = f.iter().position(|l| l.starts_with("(addw ")).unwrap();
        assert!(amo < add, "{name}: {f:#?}");
    }
    let f = function(&r.stdout, "a-bump-vals");
    assert!(f.contains(&"(sw a1 (mem a2 0))"), "{f:#?}");
    assert!(f.contains(&"(sw a0 (mem a2 4))"), "{f:#?}");
}

#[test]
fn compare_and_set_is_an_lr_sc_loop_on_registers_only() {
    for (file, name, target, emit) in GOLDENS {
        if !emit {
            continue;
        }
        let text = std::fs::read_to_string(data(&format!("{file}.{name}.lowered"))).unwrap();
        let e = emitted(target, &text);
        let lines: Vec<&str> = e.lines().collect();
        let mut loops = 0;
        let mut masked = 0;
        for (i, l) in lines.iter().enumerate() {
            if !l.starts_with("(lr.") {
                continue;
            }
            loops += 1;
            let sc = i + lines[i..]
                .iter()
                .position(|l| l.starts_with("(sc."))
                .unwrap();
            assert!(
                lines[i - 1].starts_with("(label .L.cas."),
                "{}",
                lines[i - 1]
            );
            assert!(
                lines[sc + 1].starts_with("(bne a3 zero .L.cas."),
                "{}",
                lines[sc + 1]
            );
            assert!(lines[i].ends_with(" a5 (mem t1 0) 1 1)"), "{}", lines[i]);
            let width = &lines[i][3..5];
            if sc == i + 2 {
                assert!(lines[i + 1].starts_with("(bne a5 t2 "), "{}", lines[i + 1]);
                assert_eq!(lines[sc], format!("(sc{width} a3 a4 (mem t1 0) 0 1)"));
            } else {
                masked += 1;
                assert_eq!(
                    lines[i + 1..sc],
                    [
                        "(and a2 a5 t0)",
                        lines[i + 2],
                        "(xor a2 a5 a4)",
                        "(and a2 a2 t0)",
                        "(xor a2 a5 a2)"
                    ],
                    "{file} {name}"
                );
                assert!(lines[i + 2].starts_with("(bne a2 t2 .L.cas."));
                assert_eq!(lines[sc], "(sc.w a3 a2 (mem t1 0) 0 1)");
                assert_eq!(width, ".w");
            }
        }
        let (want, want_masked) = if file == "ops" { (3, 0) } else { (4, 4) };
        assert_eq!((loops, masked), (want, want_masked), "{file} {name}");
    }
}

#[test]
fn small_atoms_shift_into_their_word() {
    let source = std::fs::read_to_string(data("small.lisp")).unwrap();
    let r = lowered(&["rv64imac"], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(has_run(
        &heads(&r.stdout, "a-load-8"),
        &["fence", "lbu", "fence"]
    ));
    assert!(has_run(
        &heads(&r.stdout, "a-store-8"),
        &["fence", "sb", "fence"]
    ));
    let f = function(&r.stdout, "a-cas-i16");
    for line in [
        "(andi a2 a1 3)",
        "(slli s2 a2 3)",
        "(andi %1 a1 -4)",
        "(li a1 65535)",
    ] {
        assert!(f.contains(&line), "{line}: {f:#?}");
    }
    assert!(
        f.contains(&"(slli a1 a0 48)") && f.contains(&"(srai a0 a1 48)"),
        "{f:#?}"
    );
}

#[test]
fn rmw_atoms_need_a() {
    let ok = "(ns m)\n(def a (atom u32) 0)\n(defn f [v u32] u32 (reset! a v) (deref a))\n";
    for target in [&["rv64imc"][..], &["rv32imc"]] {
        let r = lowered(target, ok);
        assert_eq!(r.status, 0, "{target:?}: {}", r.stderr);
        assert!(r.stdout.contains("(fence rw rw)"), "{}", r.stdout);
        for (form, needs) in [
            (
                "(reset-vals! a v)",
                "reset-vals! without the A extension (or Zaamo)",
            ),
            (
                "(compare-and-set! a v 1)",
                "without the A extension (or Zalrsc)",
            ),
            (
                "(swap! a add.wrap v)",
                "without the A extension (or Zalrsc)",
            ),
        ] {
            let source =
                format!("(ns m)\n(def a (atom u32) 0)\n(defn f [v u32] unit {form} unit)\n");
            let r = lowered(target, &source);
            assert_eq!(r.codes(), ["F004"], "{target:?} {form}: {}", r.stderr);
            assert!(r.stderr.contains(needs), "{}", r.stderr);
        }
    }
    let source = |form: &str, t: &str| {
        format!("(ns m)\n(def a (atom {t}) 0)\n(defn f [v {t}] unit {form} unit)\n")
    };
    let r = lowered(&["rv64imc_zaamo"], &source("(reset-vals! a v)", "u32"));
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = lowered(&["rv64imc_zaamo"], &source("(reset-vals! a v)", "u8"));
    assert_eq!(r.codes(), ["F004"], "{}", r.stderr);
    let r = lowered(
        &["rv64imc_zalrsc"],
        &source("(compare-and-set! a v v)", "u32"),
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = lowered(&["rv64imc_zalrsc"], &source("(reset-vals! a v)", "u8"));
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn atoms_this_target_cannot_do_are_f004() {
    let cases: [(&[&str], &str, &str); 2] = [
        (
            &["rv64imcy"],
            "[p (ptr (atom (ptr u8))), q (ptr u8)] (ptr u8) (field (compare-and-set-vals! p q q) 1)",
            "without the A extension",
        ),
        (
            &["rv32imac"],
            "[p (ptr (volatile u64))] u64 (vswap! p add.wrap 1)",
            "a vswap! of a value wider than XLEN",
        ),
    ];
    for (target, rest, why) in cases {
        let source = format!("(ns m)\n(defn f {rest})\n");
        let r = lowered(target, &source);
        assert_eq!(r.codes(), ["F004"], "{rest}: {}", r.stderr);
        assert!(r.stderr.contains(why), "{}", r.stderr);
    }
    let r = lowered(
        &["rv64imac"],
        "(ns m)\n(defn f [p (ptr (volatile (tuple u16 u8 u8)))] unit (deref (deref p)) unit)\n",
    );
    assert_eq!(r.codes(), ["F004"], "{}", r.stderr);
    assert!(
        r.stderr.contains("not one or two registers"),
        "{}",
        r.stderr
    );
    for (target, rest) in [
        (
            ["rv64imac"],
            "[p (ptr (atom (ptr u8)))] (ptr u8) (deref (deref p))",
        ),
        (
            ["rv32imac"],
            "[p (ptr (volatile u64))] u64 (vreset! p 1) (deref (deref p))",
        ),
    ] {
        let source = format!("(ns m)\n(defn f {rest})\n");
        let r = lowered(&target, &source);
        assert_eq!(r.status, 0, "{}", r.stderr);
    }
}

#[test]
fn capability_atoms_on_rvy_with_a_are_capability_width() {
    for (target, form, op) in [
        ("rv64imacy", "(deref (deref p))", None),
        ("rv64imacy", "(reset-vals! p q)", Some("(amoswap.y ")),
        (
            "rv64imacy",
            "(field (compare-and-set-vals! p q q) 1)",
            Some("(cmpxchg.y "),
        ),
        ("rv32emac_xcheriot", "(deref (deref p))", None),
        (
            "rv32emac_xcheriot",
            "(reset-vals! p q)",
            Some("(camoswap.c "),
        ),
        (
            "rv32emac_xcheriot",
            "(field (compare-and-set-vals! p q q) 1)",
            Some("(cmpxchg.c "),
        ),
    ] {
        let source =
            format!("(ns m)\n(defn f [p (ptr (atom (ptr u8))), q (ptr u8)] (ptr u8) {form})\n");
        let r = lowered(&[target], &source);
        assert_eq!(r.status, 0, "{form}: {}", r.stderr);
        let f = function(&r.stdout, "f");
        if let Some(op) = op {
            assert_eq!(
                f.iter().filter(|l| l.starts_with(op)).count(),
                1,
                "{form}: {f:#?}"
            );
        }
    }
}

#[test]
fn compare_and_set_vals_is_one_operation_on_every_flavour() {
    for (target, t, op) in [
        ("rv64imac", "u64", "(cmpxchg.d "),
        ("rv64imac", "u32", "(cmpxchg.w "),
        ("rv32imac", "u32", "(cmpxchg.w "),
        ("rv64imacy", "u32", "(cmpxchg.w "),
        ("rv64imac-softcaps", "u32", "(cmpxchg.w "),
        ("rv32emac_xcheriot", "u32", "(cmpxchg.w "),
        ("rv32imac", "u8", "(cmpxchg.m "),
    ] {
        let source = format!(
            "(ns m)\n(defn f [p (ptr (atom {t})), e {t}, n {t}] {t} \
             (let [r (compare-and-set-vals! p e n)] (if (field r 0) e (field r 1))))\n"
        );
        let r = lowered(&[target], &source);
        assert_eq!(r.status, 0, "{target} {t}: {}", r.stderr);
        let f = function(&r.stdout, "f");
        assert_eq!(
            f.iter().filter(|l| l.starts_with(op)).count(),
            1,
            "{target} {t}: {f:#?}"
        );
        let h = heads(&r.stdout, "f");
        assert!(has_run(&h, &["xor", "sltiu"]), "{target} {t}: {f:#?}");
        let at = f.iter().position(|l| l.starts_with(op)).unwrap();
        let mem = &f[at][f[at].find("(mem ").unwrap()..];
        let mem = &mem[..=mem.find(')').unwrap()];
        assert!(
            !f[..at].iter().any(|l| l.contains(mem)),
            "{target} {t}: {f:#?}"
        );
    }
    let bad = check(
        &["rv64imac"],
        "(ns m)\n(defn f [p (ptr (atom u32)), e u32] bool (compare-and-set-vals! p e))\n",
    );
    assert_ne!(bad.status, 0);
    assert!(
        bad.stderr
            .contains("(compare-and-set-vals! ATOM EXPECTED NEW)"),
        "{}",
        bad.stderr
    );
    let typed = check(
        &["rv64imac"],
        "(ns m)\n(defn f [p (ptr (atom u32)), e u32] (tuple bool u32) (compare-and-set-vals! p e e))\n",
    );
    assert_eq!(typed.status, 0, "{}", typed.stderr);
}

#[test]
fn a_c_plain_atomic_access_is_a_generic_library_call() {
    let t = ["rv32emc_xcheriot"];
    for (ty, form, call) in [
        ("i32", "(deref (deref p))", "(call __atomic_load "),
        ("i64", "(deref (deref p))", "(call __atomic_load "),
        ("i32", "(reset! (deref p) v)", "(call __atomic_store "),
        ("u8", "(deref (deref p))", "(call __atomic_load_1 "),
    ] {
        let source = format!(
            "(ns m)\n(defn f [p (ptr (atom {ty})), v {ty}] {ty} \
             (let [r ^{{:atom/call :generic}} {form}] r))\n"
        );
        let r = lowered(&t, &source);
        assert_eq!(r.status, 0, "{ty} {form}: {}", r.stderr);
        let f = function(&r.stdout, "f");
        assert!(f.iter().any(|l| l.starts_with(call)), "{ty} {form}: {f:#?}");
    }
    let r = lowered(
        &t,
        "(ns m)\n(defn f [p (ptr (atom i32))] i32 (deref (deref p)))\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "f");
    assert!(
        f.iter().any(|l| l.starts_with("(call __atomic_load_4 ")),
        "{f:#?}"
    );
}

#[test]
fn cheriot_without_a_atoms_are_library_calls() {
    let t = ["rv32emc_xcheriot"];
    for (ty, rest, call) in [
        (
            "i8",
            "i8 (deref (deref p))",
            "(call __atomic_load_1 ",
        ),
        ("u16", "u16 (reset! p v)", "(call __atomic_store_2 "),
        ("u32", "u32 (reset-vals! p v)", "(call __atomic_exchange_4 "),
        (
            "u32",
            "bool (compare-and-set! p v v)",
            "(call __atomic_compare_exchange_4 ",
        ),
        (
            "u64",
            "bool (compare-and-set! p v v)",
            "(call __atomic_compare_exchange_8 ",
        ),
        (
            "u32",
            "u32 (swap! p add.wrap v)",
            "(call __atomic_fetch_add_4 ",
        ),
        (
            "u8",
            "(tuple u8 u8) (swap-vals! p xor v)",
            "(call __atomic_fetch_xor_1 ",
        ),
        (
            "(ptr u8)",
            "(ptr u8) (deref (deref p))",
            "(call __atomic_load_cap ",
        ),
        (
            "(ptr u8)",
            "(ptr u8) (reset-vals! p v)",
            "(call __atomic_exchange_cap ",
        ),
    ] {
        let source = format!("(ns m)\n(defn f [p (ptr (atom {ty})), v {ty}] {rest})\n");
        let r = lowered(&t, &source);
        assert_eq!(r.status, 0, "{rest}: {}", r.stderr);
        let f = function(&r.stdout, "f");
        assert!(f.iter().any(|l| l.starts_with(call)), "{rest}: {f:#?}");
        assert!(
            f.iter().any(|l| *l == "(li %1 5)" || l.ends_with(" 5)")),
            "{rest}: {f:#?}"
        );
        assert!(
            !f.iter()
                .any(|l| l.starts_with("(fence") || l.starts_with("(cmpxchg")),
            "{rest}: {f:#?}"
        );
    }
    let r = lowered(
        &t,
        "(ns m)\n(defn f [p (ptr (atom i8))] i8 (deref (deref p)))\n",
    );
    let h = heads(&r.stdout, "f");
    assert!(has_run(&h, &["call", "slli", "srai"]), "{h:?}");
    let r = lowered(
        &t,
        "(ns m)\n(defn f [p (ptr (atom u32)), e u32, n u32] (tuple bool u32) \
         (compare-and-set-vals! p e n))\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "f");
    let sw_pos = f
        .iter()
        .position(|l| l.starts_with("(sw "))
        .expect("expected sw before __atomic_compare_exchange_4");
    let call_pos = f
        .iter()
        .position(|l| l.starts_with("(call __atomic_compare_exchange_4 "))
        .expect("expected __atomic_compare_exchange_4 call");
    let lw_pos = f
        .iter()
        .rposition(|l| l.starts_with("(lw "))
        .expect("expected lw after __atomic_compare_exchange_4");
    assert!(sw_pos < call_pos && call_pos < lw_pos, "{f:#?}");
    let r = lowered(
        &t,
        "(ns m)\n(defn g [a u32, b u32] u32 (add.wrap a b))\n\
         (defn f [p (ptr (atom u32)), v u32] u32 (swap! p g v))\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "f");
    for call in [
        "(call __atomic_load_4 ",
        "(call g ",
        "(call __atomic_compare_exchange_4 ",
    ] {
        assert!(f.iter().any(|l| l.starts_with(call)), "{call}: {f:#?}");
    }
    assert!(f.iter().any(|l| l.starts_with("(beq ")), "{f:#?}");
    let r = lowered(
        &t,
        "(ns m)\n(defn f [p (ptr (atom u32))] u32 (deref (deref p)))\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let e = emitted(&t, &r.stdout);
    assert!(
        e.contains("(label __library_import_libcalls___atomic_load_4)")
            && e.contains("(.word (+ __library_export_libcalls___atomic_load_4 1))"),
        "{e}"
    );
    assert!(!e.contains("(call __atomic_load_4)"), "{e}");
    let r = lowered(
        &["rv32emac_xcheriot"],
        "(ns m)\n(defn f [p (ptr (atom u32)), v u32] u32 (swap! p add.wrap v))\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(!r.stdout.contains("__atomic_"), "{}", r.stdout);
}

#[test]
fn soft_capabilities_are_checked_before_an_atom_rmw() {
    for (form, op) in [
        ("(reset-vals! p v)", "(amoswap.w "),
        ("(compare-and-set! p v v)", "(cmpxchg.m "),
    ] {
        let t = if op == "(amoswap.w " { "u32" } else { "u8" };
        let source = format!("(ns m)\n(defn f [p (ptr (atom {t})), v {t}] unit {form} unit)\n");
        let r = lowered(&["rv64imac-softcaps"], &source);
        assert_eq!(r.status, 0, "{}", r.stderr);
        let f = function(&r.stdout, "f");
        let swap = f.iter().position(|l| l.starts_with(op)).unwrap();
        for trap in ["T01", "T02", "T03"] {
            let at = f
                .iter()
                .position(|l| l.contains(&format!(".Lf.{trap}")))
                .unwrap();
            assert!(at < swap, "{trap}: {f:#?}");
        }
    }
}

#[test]
fn the_old_forms_name_the_new() {
    for (form, now) in [
        (
            "(atomic-swap p 1)",
            "`atomic-swap` is now (reset-vals! a v)",
        ),
        (
            "(atomic-compare-exchange p 1 2)",
            "`atomic-compare-exchange` is now (compare-and-set! a old new)",
        ),
        ("(volatile-load p)", "`volatile-load` is now (deref v)"),
        (
            "(volatile-store p 1)",
            "`volatile-store` is now (vreset! v x)",
        ),
    ] {
        let source = format!("(ns m)\n(defn f [p (ptr u32)] unit {form} unit)\n");
        let r = check(&["rv64imac"], &source);
        assert_eq!(r.codes(), ["E002"], "{form}: {}", r.stderr);
        assert!(r.stderr.contains(now), "{form}: {}", r.stderr);
    }
}

#[test]
fn atom_types_are_checked() {
    for (target, ty, code) in [
        ("rv64imac", "(atom u64)", ""),
        ("rv64imac", "(atom (ptr u8))", ""),
        ("rv64imac", "(atom bool)", ""),
        ("rv64imac", "(volatile (tuple u16 u16))", ""),
        ("rv32imac", "(atom u64)", "E004"),
        ("rv32emc_xcheriot", "(atom u64)", ""),
        ("rv32emac_xcheriot", "(atom u64)", "E004"),
        ("rv64imac", "(atom f32)", "E004"),
        ("rv64imac", "(atom (tuple u8 u8))", "E004"),
        ("rv64imac", "(atom u128)", "E004"),
        ("rv64imac", "(atom (atom u8))", "E004"),
        ("rv64imac", "(volatile (array u8 16))", "E004"),
        ("rv64imac", "(volatile (atom u8))", "E004"),
        ("rv64imac", "(volatile (lease read u8))", "E004"),
        ("rv64imac", "(atom)", "E004"),
    ] {
        let source = format!("(ns m)\n(defn f [p (ptr {ty})] unit unit)\n");
        let r = check(&[target], &source);
        let want: Vec<&str> = if code.is_empty() { vec![] } else { vec![code] };
        assert_eq!(r.codes(), want, "{target} {ty}: {}", r.stderr);
    }
    let source = "(ns m)\n(defn f [] usize (add.wrap (sizeof (atom u16)) (alignof (atom u64))))\n";
    let r = lowered(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn an_atom_place_is_used_only_by_its_forms() {
    let prelude = "(ns m)\n(record r [n (atom u32)])\n(def a (atom u32) 0)\n(def v (volatile u32) 0)\n(def b (atom bool) false)\n";
    let ok = [
        "(deref a)",
        "(reset! a 1) unit",
        "(reset! (addr-of a) 1) unit",
        "(let [p (the (ptr (atom u32)) (addr-of a))] (reset! (deref p) 2) (deref (deref p)))",
        "(let [x (the r (make r {:n 3}))] (swap! (field x n) add.wrap 1))",
        "(let [xs (the (array (atom u32) 2) (make (array (atom u32) 2) 1 2))] (deref (index xs 1)))",
        "(let [x (the (atom u32) 7)] (compare-and-set! x 7 8) (deref x))",
        "(vreset! v 1) (vswap! v add.wrap 1) (deref v)",
        "(swap! a shl.mask 1)",
        "(swap! a not)",
    ];
    for body in ok {
        let source = format!("{prelude}(defn f [] u32 {body})\n");
        let r = lowered(&["rv64imac"], &source);
        assert_eq!(r.status, 0, "{body}: {}", r.stderr);
    }
    let bad = [
        ("(set! a 1) 0", "an atom is read only with (deref a)"),
        ("(add.wrap a 1)", "an atom is read only with (deref a)"),
        (
            "(let [b (the (atom u32) a)] 0)",
            "an atom is read only with (deref a)",
        ),
        ("(set! v 1) 0", "a volatile is read only with (deref v)"),
        ("(set! (deref a) 1) 0", "is its value, not a place"),
        ("(deref (addr-of (deref a)))", "is its value, not a place"),
        ("(reset! v 1)", "`reset!` needs an atom"),
        ("(vreset! a 1)", "`vreset!` needs a volatile"),
        ("(reset! 3 1)", "`reset!` needs an atom"),
        ("(reset! a 1 2)", "the shape is (reset! ATOM VALUE)"),
        ("(swap! a)", "the shape is (swap! ATOM F X...)"),
        (
            "(compare-and-set! a 1)",
            "the shape is (compare-and-set! ATOM OLD NEW)",
        ),
        ("(reset! a (the u64 1))", "expected u32, found u64"),
        (
            "(swap! a eq 1) 0",
            "takes a function or an arithmetic operator",
        ),
        (
            "(swap! a nothing 1) 0",
            "takes a function or an arithmetic operator",
        ),
        ("(swap! a g)", "`g` takes 2 arguments"),
        (
            "(swap! a h 1)",
            "`h`'s first parameter is not of the atom's type",
        ),
        ("(swap! a add.wrap (the u8 1))", "expected u32, found u8"),
    ];
    for (body, text) in bad {
        let source = format!(
            "{prelude}(defn g [x u32, y u32] u32 x)\n(defn h [x u16, y u32] u32 y)\n(defn f [] u32 {body})\n"
        );
        let r = check(&["rv64imac"], &source);
        assert!(
            r.codes().contains(&"E005".to_string()) || r.codes().contains(&"E002".to_string()),
            "{body}: {}",
            r.stderr
        );
        assert!(r.stderr.contains(text), "{body}: {}", r.stderr);
    }
}

#[test]
fn a_label_never_leaves_its_function() {
    let ok = "(ns m)\n(defn f [i usize] unit (tagbody (let [t (the (array label 2) (make (array label 2) (label-address a) (label-address b))), u (the label (index t 0))] (go-indirect (index t i))) a b) unit)\n";
    let r = check(&["rv64imac"], ok);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let escapes = [
        "(defn f [l label] unit unit)",
        "(defn f [] label (tagbody (return (label-address a)) a))",
        "(def g (array label 1) 0)",
        "(record r [l label])",
        "(defn f [p (ptr label)] unit unit)",
        "(defn f [p (fn [label] unit)] unit unit)",
        "(defn f [] unit (tagbody (cast.bits usize (label-address a)) a) unit)",
        "(defn f [] unit (tagbody (let [l (the label (label-address a))] (addr-of l)) a) unit)",
    ];
    for form in escapes {
        let source = format!("(ns m)\n{form}\n");
        let r = check(&["rv64imac"], &source);
        assert!(
            r.codes().contains(&"E005".to_string()),
            "{form}: {}",
            r.stderr
        );
        assert!(
            r.stderr.contains("a label value never leaves its function"),
            "{form}: {}",
            r.stderr
        );
    }
}

#[test]
fn go_indirect_is_checked() {
    let cases = [
        ("(go-indirect 3)", "E005", "expected label"),
        (
            "(tagbody (go-indirect 3 a) a)",
            "E002",
            "the shape is (go-indirect LABEL)",
        ),
        (
            "(go-indirect (label-address a))",
            "E005",
            "is not a tag of a tagbody around",
        ),
        (
            "(tagbody (go-indirect (label-address z)) a)",
            "E005",
            "`z` is not a tag of a tagbody around",
        ),
        (
            "(tagbody a (tagbody (go-indirect (label-address a)) b))",
            "E005",
            "directly inside the tagbody holding every tag",
        ),
        ("(label-address)", "E002", "(label-address TAG)"),
    ];
    for (body, code, text) in cases {
        let source = format!("(ns m)\n(defn f [] unit {body} unit)\n");
        let r = check(&["rv64imac"], &source);
        assert!(
            r.codes().contains(&code.to_string()),
            "{body}: {}",
            r.stderr
        );
        assert!(r.stderr.contains(text), "{body}: {}", r.stderr);
    }
}

#[test]
fn offsetof_and_asm_are_typed() {
    let cases = [
        ("usize (offsetof pair z)", "E005", "`pair` has no field `z`"),
        ("usize (offsetof pair c)", "E005", "bit-field"),
        ("usize (offsetof u32 a)", "E005", "record, union or tuple"),
        ("usize (offsetof pair)", "E002", "(offsetof TYPE FIELD)"),
        ("usize (offsetof nothing a)", "E004", ""),
        ("unit (asm [] 3)", "E002", "an asm form"),
        ("unit (asm {} [] 3)", "E002", "an asm form"),
        ("unit (asm ())", "E002", "(asm {attrs} [operands] form...)"),
        (
            "unit (asm () () (nop))",
            "E002",
            "(asm {attrs} [operands] form...)",
        ),
    ];
    for (rest, code, text) in cases {
        let source =
            format!("(ns m)\n(record pair [a u32, c u8 {{:bits 3}}])\n(defn f [] {rest})\n");
        let r = check(&["rv64imac"], &source);
        assert_eq!(r.codes(), [code], "{rest}: {}", r.stderr);
        assert!(r.stderr.contains(text), "{rest}: {}", r.stderr);
    }
}

#[test]
fn leases_see_atoms_as_cells_and_volatiles_as_memory() {
    for (ty, form, codes) in [
        ("(volatile u32)", "(vreset! r 1)", vec!["L003"]),
        ("(volatile u32)", "(vswap! r add.wrap 1)", vec!["L003"]),
        ("(atom u32)", "(reset! r 1)", vec![]),
        ("(atom u32)", "(swap! r add.wrap 1)", vec![]),
        ("(atom u32)", "(compare-and-set! r 1 2)", vec![]),
    ] {
        let source = format!("(ns m)\n(defn f [r (lease read {ty})] unit {form} unit)\n");
        let r = check(&["rv64imac"], &source);
        assert_eq!(r.codes(), codes, "{form}: {}", r.stderr);
    }
    let read = |tags: &str| {
        let source = format!(
            "(ns m)\n(defn f [i usize] u32 (let [^:mut x (the u32 (uninit u32))] (tagbody (let [t (the (array label 2) (make (array label 2) {tags}))] (go-indirect (index t i))) a (set! x 1) b) x))\n"
        );
        check(&["rv64imac"], &source).codes()
    };
    assert_eq!(read("(label-address a) (label-address b)"), ["L008"]);
    assert!(read("(label-address a) (label-address a)").is_empty());
}

#[test]
fn go_indirect_jumps_through_a_register() {
    let source = std::fs::read_to_string(data("ops.lisp")).unwrap();
    let r = lowered(&["rv64imac"], &source);
    let f = function(&r.stdout, "go-3");
    for (i, tag) in [(1, "one"), (2, "two"), (3, "three")] {
        let _ = tag;
        assert!(
            f.iter()
                .any(|l| l.starts_with("(addr %") && l.ends_with(&format!("(label .Lgo-3.{i}))"))),
            "{f:#?}"
        );
    }
    assert!(f.iter().any(|l| l.starts_with("(jalr zero %")), "{f:#?}");
    let r = lowered(&["rv64imacy"], &source);
    let f = function(&r.stdout, "go-3");
    let jump = f.iter().find(|l| l.starts_with("(jalr zero ")).unwrap();
    assert!(jump.starts_with("(jalr zero %c"), "{f:#?}");
    assert!(
        f.iter()
            .any(|l| l.starts_with("(addr %c") && l.contains("(label .Lgo-3."))
    );
}

#[test]
fn swap_functions_are_facts() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("memory-ops-facts");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.facts");
    let source = std::fs::read_to_string(data("ops.lisp")).unwrap();
    let r = cap_lisp(&["check", "--facts", path.to_str().unwrap()], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let facts = std::fs::read_to_string(&path).unwrap();
    let rows: Vec<&str> = facts.lines().filter(|l| l.contains("twice")).collect();
    assert!(
        rows.iter().any(|l| l.starts_with("(facts calls ")),
        "{rows:#?}"
    );
    assert!(
        rows.iter().any(|l| l.starts_with("(facts ref ")),
        "{rows:#?}"
    );
}

#[test]
fn asm_forms_are_copied_and_operands_refused() {
    let source = std::fs::read_to_string(data("ops.lisp")).unwrap();
    let r = lowered(&["rv64imac"], &source);
    let f = function(&r.stdout, "asm-forms");
    assert_eq!(f[3..5], ["(asm-text {} \"nop\")", "(addi t0 t0 0)"]);
    let e = emitted(&["rv64imac"], &r.stdout);
    assert!(
        e.contains("\n(asm-text {} \"nop\")\n(addi t0 t0 0)\n"),
        "{e}"
    );
    let text = r#""addi a0, a0, 1 # \"q\"\n nop""#;
    let source = format!("(ns m)\n(asm-text {text})\n(defn f [] unit (asm [] {text}))\n");
    let r = lowered(&["rv64imac"], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let e = emitted(&["rv64imac"], &r.stdout);
    let copies: Vec<&str> = e.lines().filter(|l| l.starts_with("(asm-text ")).collect();
    assert_eq!(copies.len(), 2, "{e}");
    assert_eq!(copies[0], copies[1]);
    assert_eq!(copies[0], format!("(asm-text {{}} {text})"));
    let long = "n".repeat(13000);
    let source = format!("(ns m)\n(defn f [] unit (asm [] \"{long}\"))\n");
    let r = lowered(&["rv64imac"], &source);
    assert_eq!(r.codes(), ["F004"], "{}", r.stderr);
    let source =
        "(ns m)\n(defn f [x u32] unit (asm {:volatile true} [(in a0 x)] (addi a0 a0 1)))\n";
    let r = lowered(&["rv64imac"], source);
    assert_eq!(r.codes(), ["F004"], "{}", r.stderr);
    assert!(r.stderr.contains("asm constraint"), "{}", r.stderr);
    let source = "(ns m {:language :c})\n(defn f [] u64 (tagbody \
         (asm {:goto [out]} [] \"j %l0\") (return (the u64 0)) out (return (the u64 9))) \
         (unreachable))\n";
    let r = lowered(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(!r.stdout.contains("%l0"), "{}", r.stdout);
    assert!(r.stdout.contains("(asm-text "), "{}", r.stdout);
    let source = "(ns m)\n(defn f [] unit (asm {:goto []} [] \"nop\"))\n";
    let r = lowered(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn small_atoms_on_capability_targets_have_a_word_of_their_own() {
    for (target, rest) in [
        (
            ["rv64imacy"],
            "[p (ptr (atom u8)), v u8] u8 (reset-vals! p v)",
        ),
        (
            ["rv32emac_xcheriot"],
            "[p (ptr (atom u16)), v u16] bool (compare-and-set! p v v)",
        ),
    ] {
        let source = format!("(ns m)\n(defn f {rest})\n");
        let r = lowered(&target, &source);
        assert_eq!(r.status, 0, "{rest}: {}", r.stderr);
    }
    let size = "(ns m)\n(defn f [] usize (add.wrap (sizeof (atom u8)) (alignof (atom u16))))\n";
    let r = lowered(&["rv64imacy"], size);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let plain = lowered(&["rv64imac"], size);
    assert_eq!(plain.status, 0, "{}", plain.stderr);
    assert_ne!(function(&r.stdout, "f"), function(&plain.stdout, "f"));
}

#[test]
fn atoms_are_never_passed_or_copied_whole() {
    let prelude = "(ns m)\n(record r [n (atom u32), k u32])\n(record w [v (volatile u8)])\n";
    for (rest, code) in [
        ("(defn f [a (atom u32)] unit unit)", "E005"),
        ("(defn f [] (atom u32) (the (atom u32) 1))", "E005"),
        ("(defn f [x r] unit unit)", "E005"),
        ("(defn f [x w] unit unit)", "E005"),
        ("(defn f [x (array (atom u8) 2)] unit unit)", "E005"),
        (
            "(defn f [a (lease read (atom u32))] u32 (deref (deref a)))",
            "",
        ),
        ("(defn f [x (lease read r)] u32 (field (deref x) k))", ""),
        (
            "(defn f [x (ptr r)] unit (reset! (field (deref x) n) 1) unit)",
            "",
        ),
        ("(defn f [v (volatile u8)] unit unit)", ""),
        (
            "(defn f [] u32 (let [x (the r (make r {:n 1, :k 2}))] (let [y x] (field y k))))",
            "E005",
        ),
        (
            "(defn f [] u32 (let [x (the r (make r {:n 1, :k 2}))] (field x k)))",
            "",
        ),
        (
            "(defn f [] unit (let [^:mut x (the r (make r {:n 1, :k 2}))] (set! x (make r {:n 3, :k 4}))) unit)",
            "E005",
        ),
        (
            "(defn f [] u32 (let [x (the r (make r {:n 1, :k 2})), p (the (lease read r) (borrow x))] (field (deref p) k)))",
            "",
        ),
    ] {
        let source = format!("{prelude}{rest}\n");
        let r = check(&["rv64imac"], &source);
        let codes = r.codes();
        if code.is_empty() {
            assert!(codes.is_empty(), "{rest}: {}", r.stderr);
        } else {
            assert!(
                !codes.is_empty() && codes.iter().all(|c| *c == code),
                "{rest}: {codes:?}\n{}",
                r.stderr
            );
        }
    }
}

#[test]
fn seq_cst_atoms_take_clangs_aq_rl_bits_and_amos() {
    for (target, ty, rest, line) in [
        ("rv32imac", "u32", "u32 (reset-vals! p v)", "(amoswap.w "),
        (
            "rv32imac",
            "u32",
            "u32 (field (swap-vals! p add.wrap v) 0)",
            "(amoadd.w ",
        ),
        ("rv64imac", "u64", "u64 (swap! p and v)", "(amoand.d "),
        (
            "rv64imac",
            "u32",
            "(tuple u32 u32) (swap-vals! p sub.wrap v)",
            "(amoadd.w ",
        ),
        (
            "rv32emac_xcheriot",
            "u32",
            "u32 (swap! p or v)",
            "(amoor.w ",
        ),
        (
            "rv32emac_xcheriot",
            "(ptr u8)",
            "(ptr u8) (reset-vals! p v)",
            "(camoswap.c ",
        ),
    ] {
        let source = format!("(ns m)\n(defn f [p (ptr (atom {ty})), v {ty}] {rest})\n");
        let r = lowered(&[target], &source);
        assert_eq!(r.status, 0, "{rest}: {}", r.stderr);
        let f = function(&r.stdout, "f");
        let amo = f.iter().find(|l| l.starts_with(line));
        assert!(amo.is_some_and(|l| l.ends_with(" 1 1)")), "{rest}: {f:#?}");
        assert!(!f.iter().any(|l| l.starts_with("(fence")), "{rest}: {f:#?}");
    }
    for (target, ty, lr, sc) in [
        (
            "rv64imac",
            "u32",
            "(lr.w a5 (mem t1 0) 1 1)",
            "(sc.w a3 a4 (mem t1 0) 0 1)",
        ),
        (
            "rv32emac_xcheriot",
            "(ptr u8)",
            "(clr.c a5 (mem t1 0) 1 1)",
            "(csc.c a3 a4 (mem t1 0) 1 1)",
        ),
    ] {
        let source = format!(
            "(ns m)\n(defn f [p (ptr (atom {ty})), v {ty}] bool (compare-and-set! p v v))\n"
        );
        let r = lowered(&[target], &source);
        assert_eq!(r.status, 0, "{}", r.stderr);
        let e = emitted(&[target], &r.stdout);
        let lines: Vec<&str> = e.lines().collect();
        assert!(lines.contains(&lr) && lines.contains(&sc), "{target}: {e}");
        assert!(
            !lines.iter().any(|l| l.starts_with("(fence")),
            "{target}: {e}"
        );
    }
}

#[test]
fn form_metadata_keys_follow_the_binding_rule() {
    let kept = check(
        &["rv32emc_xcheriot"],
        "(ns m)\n(defn f [p (ptr (atom i32))] i32 ^{:atom/call :generic, :c/x 1} (deref (deref p)))\n",
    );
    assert_eq!(kept.status, 0, "{}", kept.stderr);
    assert!(
        kept.stdout
            .contains("^{:atom/call :generic, :c/x 1} (deref (deref p))"),
        "{}",
        kept.stdout
    );
    for bad in ["{:mut true}", "{:plain true}", "{\"k\" 1}"] {
        let r = check(
            &["rv32emc_xcheriot"],
            &format!("(ns m)\n(defn f [p (ptr (atom i32))] i32 ^{bad} (deref (deref p)))\n"),
        );
        assert_ne!(r.status, 0, "{bad}");
        assert!(r.stderr.contains("E002"), "{bad}: {}", r.stderr);
    }
    let r = lowered(
        &["rv32emc_xcheriot"],
        "(ns m)\n(defn g {:inline :always} [p (ptr (atom i32))] i32 ^{:atom/call :generic} (deref (deref p)))\n\
         (defn f [p (ptr (atom i32))] i32 (add.wrap (g p) (the i32 1)))\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "f");
    assert!(
        f.iter().any(|l| l.starts_with("(call __atomic_load ")),
        "{f:#?}"
    );
}

#[test]
fn asm_goto_lowers_on_every_flavour_checks_leases_and_rejects_defects() {
    let source = "(ns m {:language :c})\n\
         (defn f [x u32] u32 (tagbody \
           (asm {:goto [out]} [(in \"r\" x)] \"beqz %0, %l1\") \
           (return (the u32 1)) \
           out \
           (return (the u32 42))) \
           (unreachable))\n";
    for target in ["rv32imac", "rv64imac", "rv64imacy", "rv32emac_xcheriot"] {
        let r = lowered(&[target], source);
        assert_eq!(r.status, 0, "{target}: {}", r.stderr);
        assert!(!r.stdout.contains("%l1"), "{target}: {}", r.stdout);
        let e = emitted(&[target], &r.stdout);
        assert!(e.contains("beqz "), "{target}: {e}");
    }
    let bad_lease = "(ns m {:language :c})\n\
         (defn f [x u32] u32 (let [^:mut y (uninit u32)] (tagbody \
           (asm {:goto [out]} [(in \"r\" x)] \"beqz %0, %l1\") \
           (set! y (the u32 7)) \
           out \
           (return y)) (unreachable)))\n";
    let lc = check(&["rv64imac"], bad_lease);
    assert_eq!(lc.codes(), ["L008"], "{}", lc.stderr);
    let bad_idx = "(ns m {:language :c})\n\
         (defn f [] u32 (tagbody \
           (asm {:goto [out]} [] \"j %l9\") \
           out (return (the u32 0))) (unreachable))\n";
    let bi = lowered(&["rv64imac"], bad_idx);
    assert_eq!(bi.codes(), ["F004"], "{}", bi.stderr);
}

#[test]
fn variadic_lp64_saves_register_args_and_weak_defalias_emits_weak() {
    let source = "(ns m {:language :c})\n\
         (defn f {:variadic true} [fmt (ptr u8)] u64 \
           (let [^:mut ap (the (ptr u8) nil)] \
             (va-start ap fmt) \
             (va-arg u64 ap)))\n\
         (defalias w {:weak true} f)\n";
    let r = lowered(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(va-start-ptr "), "{}", r.stdout);
    let e = emitted(&["rv64imac"], &r.stdout);
    assert!(e.contains("(sd a1 "), "{e}");
    assert!(e.contains("(sd a7 "), "{e}");
    assert!(e.contains("(.weak w)"), "{e}");
    assert!(!e.contains("(.globl w)"), "{e}");
}

#[test]
fn private_variadic_function_is_never_inlined() {
    let source = "(ns m {:language :c})\n\
         (extern c/sink {:abi :c} [fmt (ptr u8), ap (va-list)] unit)\n\
         (defn msg {:private true, :variadic true} [fmt (ptr u8)] unit\n\
           (let [^:mut ap (the (va-list) (uninit (va-list)))]\n\
             (va-start ap fmt)\n\
             (c/sink fmt ap)\n\
             (va-end ap)))\n\
         (defn caller [fmt (ptr u8), a (ptr u8), b (ptr u8)] unit\n\
           (msg fmt a b))\n";
    let r = lowered(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(function msg ") && r.stdout.contains("(call msg "),
        "private :variadic function must never be inlined into caller:\n{}",
        r.stdout
    );
}

#[test]
fn rv64y_capability_asm_c_constraint_and_yeq_atomics() {
    let asm_src = "(ns m {:language :c})\n\
         (defn move_cap [p (ptr u8)] (ptr u8)\n\
           (let [^:mut out (the (ptr u8) (uninit (ptr u8)))]\n\
             (unsafe {:ignore [:spatial :temporal], :safety \"asm\"}\n\
               (asm {:volatile true} [(out \"=C\" out), (in \"C\" p)] \"ymv %0, %1\"))\n\
             (unsafe {:ignore [:spatial :temporal], :safety \"asm\"}\n\
               (asm {:volatile true} [(out \"+C\" out)] \"yaddi %0, %0, 8\"))\n\
             (return out)))\n";
    let r = lowered(&["rv64imafdc_y"], asm_src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let e = emitted(&["rv64imafdc_y"], &r.stdout);
    assert!(e.contains("(asm-text {} \"ymv ca0, ca1\")"), "{e}");
    assert!(e.contains("(asm-text {} \"yaddi ca0, ca0, 8\")"), "{e}");

    let bad_c = "(ns m {:language :c})\n\
         (defn bad [x u64] unit\n\
           (asm {:volatile true} [(in \"C\" x)] \"ymv ca0, %0\"))\n";
    let lr = lowered(&["rv64imafdc_y"], bad_c);
    assert_eq!(lr.status, 0, "{}", lr.stderr);
    let er = cap_lisp(&["emit", "--target", "rv64imafdc_y"], &lr.stdout);
    assert_eq!(er.codes(), ["F004"], "{}", er.stderr);

    let cas_src = "(ns m)\n\
         (defn cas [p (ptr (atom (ptr u8))), exp (ptr u8), des (ptr u8)] bool\n\
           (compare-and-set! p exp des))\n";
    let cl = lowered(&["rv64imafdc_y"], cas_src);
    assert_eq!(cl.status, 0, "{}", cl.stderr);
    assert!(cl.stdout.contains("(cmpxchg.y "), "{}", cl.stdout);
    assert!(cl.stdout.contains("(yeq "), "{}", cl.stdout);
    let ce = emitted(&["rv64imafdc_y"], &cl.stdout);
    assert!(ce.contains("(lr.y "), "{ce}");
    assert!(ce.contains("(yeq "), "{ce}");
    assert!(ce.contains("(sc.y "), "{ce}");
}

#[test]
fn hosted_cpp_exceptions_and_rtti_lower_to_itanium_abi() {
    let source = r#"(ns m {:language :c++})
(rtti-info cxx/_ZTI4Base {:type Base, :name "Base"})
(rtti-info cxx/_ZTI7Derived {:type Derived, :name "Derived", :bases [Base]})
(record Base {:repr :c} [x i32])
(record Derived {:repr :c, :base Base} [__base Base])
(defn risky [x i32] i32
  (if (lt x (the i32 0)) (throw x))
  (return x))
(defn handler [b (ptr Base), x i32] i32
  (let [ti (typeid Base)
        d (cast.dynamic (ptr Derived) b)]
    (try
      (return (add.trap (risky x) (if (ne d nil) (the i32 1) (the i32 0))))
      (catch [e i32]
        (if (eq e (the i32 -1)) (rethrow))
        (return e))
      (catch-all
        (return (if (ne ti nil) (the i32 -2) (the i32 -3)))))))
"#;
    let r = lowered(&["rv64imafdc_y"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    for sym in [
        "__cxa_allocate_exception",
        "__cxa_throw",
        "__cxa_rethrow",
        "__cxa_begin_catch",
        "__cxa_end_catch",
        "__gxx_personality_v0",
        "__dynamic_cast",
        "_ZTI4Base",
        "_ZTS4Base",
        "_ZTI7Derived",
        "_ZTS7Derived",
        ".gcc_except_table_entry",
    ] {
        assert!(r.stdout.contains(sym), "missing `{sym}` in:\n{}", r.stdout);
    }
    let e = emitted(&["rv64imafdc_y"], &r.stdout);
    assert!(e.contains("(.section \".gcc_except_table\""), "{e}");
    assert!(
        e.contains("(.cfi_personality 27 __gxx_personality_v0)"),
        "{e}"
    );
}

#[test]
fn rv64y_volatile_caps_large_repeat_const_reloc_and_global_decimal() {
    let source = r#"(ns rv64y-phase2)
(record Mtx {:repr :c} [lock (volatile uintcap), slot (volatile (ptr u8))])
(record Big [buf (array u8 2100)])
(record WithFloat {:repr :c} [x i32, d f64])
(record Entry [p (ptr u8)])
(def MSG u8 #u8 104)
(def ^:const TABLE Entry (make Entry {:p (addr-of MSG)}))
(def FLOAT_GLOBAL WithFloat (make WithFloat {:x 7, :d 2.5}))
(defn touch_volatile [m (ptr Mtx), v (ptr u8)] uintcap
  (unsafe {:safety "volatile capability test"}
    (vreset! (field (deref m) slot) v)
    (deref (field (deref m) lock))))
(defn take_mut_slice [s (lease write (slice u8))] usize
  (count (deref s)))
(defn fill_mut_subslice [] usize
  (let [^:mut buf (the (array u8 64) (repeat 64 #u8 0))]
    (take_mut_slice (borrow-mut (subslice buf 0)))))
(defn make_big_array [] u8
  (let [a (repeat 20 (make Big {:buf (repeat 2100 #u8 0)}))]
    (index (field (index a 0) buf) 0)))
(defn eq_big_array [a (lease read (array u8 24)), b (lease read (array u8 24))] bool
  (eq (deref a) (deref b)))
(defn eq_byte_slices [a (slice u8), b (slice u8)] bool
  (eq a b))
"#;
    let r = lowered(&["rv64imafdc_y"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("(global TABLE {:read-only true}"),
        "const table with capability relocs must NOT be placed in read-only .rodata:\n{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(yadd "),
        "large array repeat (>2047 B element) on RV64Y must step pointer with yadd:\n{}",
        r.stdout
    );
    let fill_start = r
        .stdout
        .find("(function fill_mut_subslice")
        .or_else(|| r.stdout.find("fill_mut_subslice"))
        .unwrap_or_else(|| panic!("missing fill_mut_subslice in:\n{}", r.stdout));
    let fill_body = &r.stdout[fill_start
        ..r.stdout[fill_start + 1..]
            .find("\n(function ")
            .map_or(r.stdout.len(), |i| fill_start + 1 + i)];
    assert!(
        !fill_body.contains("(ypermc "),
        "borrow-mut of subslice must preserve hardware write permission (no ypermc):\n{fill_body}"
    );
    let eq_arr_start = r
        .stdout
        .find("(function eq_big_array")
        .unwrap_or_else(|| panic!("missing eq_big_array in:\n{}", r.stdout));
    let eq_arr_body = &r.stdout[eq_arr_start
        ..r.stdout[eq_arr_start + 1..]
            .find("\n(function ")
            .map_or(r.stdout.len(), |i| eq_arr_start + 1 + i)];
    assert!(
        eq_arr_body.contains("(yaddi ") && eq_arr_body.contains("(ymv "),
        "aggregate array equality on RV64Y must step capability pointers with yaddi/ymv:\n{eq_arr_body}"
    );
    assert!(
        !eq_arr_body.contains("(addi c"),
        "aggregate array equality on RV64Y must not emit scalar addi on capability registers:\n{eq_arr_body}"
    );
    let eq_sl_start = r
        .stdout
        .find("(function eq_byte_slices")
        .unwrap_or_else(|| panic!("missing eq_byte_slices in:\n{}", r.stdout));
    let eq_sl_body = &r.stdout[eq_sl_start
        ..r.stdout[eq_sl_start + 1..]
            .find("\n(function ")
            .map_or(r.stdout.len(), |i| eq_sl_start + 1 + i)];
    assert!(
        eq_sl_body.contains("(ly ") && eq_sl_body.contains("(yaddi ") && eq_sl_body.contains("(ymv "),
        "slice equality on RV64Y must load capability data pointers with ly and step with yaddi/ymv:\n{eq_sl_body}"
    );
    let e = emitted(&["rv64imafdc_y"], &r.stdout);
    assert!(e.contains("(ly "), "{e}");
    assert!(e.contains("(sy "), "{e}");
}
