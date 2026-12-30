// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::printer::Printer;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::output::Output;

use crate::{cap_lisp, root};

fn emitted(target: &[&str], source: &str) -> String {
    let lowered = crate::lower::lower_with(target, source);
    assert_eq!(lowered.status, 0, "{}", lowered.stderr);
    let mut args = vec!["emit", "--target"];
    args.extend_from_slice(target);
    let r = cap_lisp(&args, &lowered.stdout);
    assert_eq!(r.status, 0, "{}", r.stderr);
    r.stdout
}

fn golden(lowered: &str, target: &[&str], name: &str) -> String {
    let input = std::fs::read_to_string(root().join(lowered)).unwrap();
    let mut args = vec!["emit", "--target"];
    args.extend_from_slice(target);
    let r = cap_lisp(&args, &input);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let path = root().join("tests/crates/cap-lisp/data/emit").join(name);
    crate::bless(&path, &r.stdout);
    let expected = std::fs::read_to_string(&path).unwrap();
    assert_eq!(r.stdout, expected, "{} differs", path.display());
    r.stdout
}

struct Golden {
    text: String,
    tables: &'static [&'static str],
    slots: bool,
}

const RV64: &[&str] = &["riscv/rv_i", "riscv/rv_m", "riscv/rv64_i", "riscv/rv64_m"];
const RV32: &[&str] = &["riscv/rv_i", "riscv/rv_m", "riscv/rv32_i"];
const RV64V: &[&str] = &[
    "riscv/rv_i",
    "riscv/rv_m",
    "riscv/rv64_i",
    "riscv/rv64_m",
    "riscv/rv_v",
];
const RV64FD: &[&str] = &[
    "riscv/rv_i",
    "riscv/rv_m",
    "riscv/rv64_i",
    "riscv/rv64_m",
    "riscv/rv_f",
    "riscv/rv_d",
    "riscv/rv64_f",
    "riscv/rv64_d",
];
const RV32FD: &[&str] = &[
    "riscv/rv_i",
    "riscv/rv_m",
    "riscv/rv32_i",
    "riscv/rv_f",
    "riscv/rv_d",
];
const RVY: &[&str] = &[
    "riscv/rv_i",
    "riscv/rv_m",
    "riscv/rv64_i",
    "riscv/rv64_m",
    "rvy",
];
const CHERIOT: &[&str] = &["riscv/rv_i", "riscv/rv_m", "riscv/rv32_i", "cheriot"];

fn goldens() -> Vec<Golden> {
    let g = |lowered: &str, target: &[&str], name: &str, tables, slots| Golden {
        text: golden(lowered, target, name),
        tables,
        slots,
    };
    vec![
        g(
            "tests/crates/cap-lisp/data/lower/rv64imac.lowered",
            &["rv64imac"],
            "rv64imac.emitted",
            RV64,
            false,
        ),
        g(
            "tests/crates/cap-lisp/data/lower/rv32imac.lowered",
            &["rv32imac"],
            "rv32imac.emitted",
            RV32,
            false,
        ),
        g(
            "tests/crates/cap-lisp/data/select/scalable.rv64gcv.lowered",
            &["rv64gcv"],
            "scalable.rv64gcv.emitted",
            RV64V,
            false,
        ),
        g(
            "tests/crates/cap-lisp/data/capability/scenarios.rvy.lowered",
            &["rv64imacy"],
            "scenarios.rvy.emitted",
            RVY,
            false,
        ),
        g(
            "tests/crates/cap-lisp/data/capability/scenarios.cheriot.lowered",
            &["rv32emc_xcheriot"],
            "scenarios.cheriot.emitted",
            CHERIOT,
            true,
        ),
        g(
            "tests/crates/cap-lisp/data/float/float.rv64imafdc.lowered",
            &["rv64imafdc"],
            "float.rv64imafdc.emitted",
            RV64FD,
            false,
        ),
        g(
            "tests/crates/cap-lisp/data/float/float.rv32imafdc.lowered",
            &["rv32imafdc"],
            "float.rv32imafdc.emitted",
            RV32FD,
            false,
        ),
        g(
            "tests/crates/cap-lisp/data/float/float.rv64imafc.lowered",
            &["rv64imafc"],
            "float.rv64imafc.emitted",
            RV64FD,
            false,
        ),
        g(
            "tests/crates/cap-lisp/data/capability/owners.cheriot.lowered",
            &["rv32emc_xcheriot"],
            "owners.cheriot.emitted",
            CHERIOT,
            true,
        ),
    ]
}

fn rows(tables: &[&str], slots: bool) -> std::collections::HashSet<String> {
    let mut names = std::collections::HashSet::new();
    let mut taken = Vec::new();
    for t in tables {
        let path = root().join("tables").join(format!("{t}.lisp"));
        for line in std::fs::read_to_string(&path).unwrap().lines() {
            for head in ["(insn ", "(alias "] {
                if let Some(rest) = line.strip_prefix(head) {
                    names.insert(rest.split(' ').next().unwrap().to_string());
                }
            }
            if let Some(at) = line.find(":slot ") {
                let rest = &line[at + 6..];
                let end = rest.find([')', '}', ',', ' ']).unwrap_or(rest.len());
                taken.push(rest[..end].to_string());
            }
        }
    }
    if slots {
        for t in taken {
            names.remove(&t);
        }
    }
    names
}

fn function<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let start = format!("(label {name})");
    let end = format!("(.size {name} ");
    let mut out = Vec::new();
    for line in text.lines().skip_while(|l| *l != start) {
        out.push(line);
        if line.starts_with(&end) {
            break;
        }
    }
    assert!(!out.is_empty(), "no function {name}");
    out
}

#[test]
fn add3_takes_a0_to_a2_and_returns_in_a0() {
    let text = emitted(
        &["rv64imac", "--abi", "lp64"],
        "(ns m)\n(defn add3 [a i64, b i64, c i64] i64 (add.wrap (add.wrap a b) c))\n",
    );
    let f = function(&text, "add3");
    assert_eq!(f[0], "(label add3)");
    assert!(!f.iter().any(|l| l.contains("sp")), "{f:#?}");
    assert_eq!(
        &f[1..7],
        [
            "(addi a3 a0 0)",
            "(addi a0 a1 0)",
            "(add a1 a3 a0)",
            "(addi a0 a2 0)",
            "(add a2 a1 a0)",
            "(addi a0 a2 0)",
        ],
        "{f:#?}"
    );
    assert_eq!(
        &f[f.len() - 3..],
        [
            "(label .Ladd3.ret)",
            "(jalr zero ra 0)",
            "(.size add3 (- (here) add3))"
        ]
    );
}

#[test]
fn each_local_has_its_own_slot() {
    let text = emitted(
        &["rv64imac"],
        "(ns m)\n(declare use3 [a (ptr u64), b (ptr u64), c (ptr u64)] u64)\n\
         (defn f [n u64] u64\n  (let [x (the u64 n), y (the u64 (add.wrap n 1)), z (the u64 (add.wrap n 2))]\n    (use3 (addr-of x) (addr-of y) (addr-of z))))\n",
    );
    let mut offsets: Vec<&str> = function(&text, "f")
        .into_iter()
        .filter(|l| l.starts_with("(sd ") && !l.starts_with("(sd ra ") && l.contains("(mem sp "))
        .map(|l| l.split("(mem sp ").nth(1).unwrap())
        .collect();
    offsets.sort();
    offsets.dedup();
    assert_eq!(offsets.len(), 3, "{text}");
}

#[test]
fn a_register_named_in_the_input_is_kept() {
    let lowered = "(ns m {:stage :lowered})\n(function f {})\n(result int 8)\n(li s1 7)\n(add %1 s1 s1)\n(return %1)\n(end-function f)\n";
    let r = cap_lisp(&["emit", "--target", "rv64imac"], lowered);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "f");
    assert!(f.contains(&"(addi s1 zero 7)"), "{f:#?}");
    assert!(f.contains(&"(add a5 s1 s1)"), "{f:#?}");
}

#[test]
fn constants_and_far_slots_are_expanded() {
    let lowered = "(ns m {:stage :lowered})\n(function f {})\n(result int 8)\n(slot big 5000 8)\n(li %1 305419896)\n(li %2 -1)\n(li %3 81985529216486895)\n(sd %1 (slot big 4096))\n(addr %4 (slot big 0))\n(return %1)\n(end-function f)\n";
    let r = cap_lisp(&["emit", "--target", "rv64imac"], lowered);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "f");
    assert!(
        f.windows(2)
            .any(|w| w == ["(lui a5 74565)", "(addiw a5 a5 1656)"]),
        "{f:#?}"
    );
    assert!(f.contains(&"(addi a5 zero -1)"));
    assert!(f.iter().any(|l| l.starts_with("(slli a5 a5 ")));
    assert!(
        f[1].starts_with("(lui t1 ") && f.contains(&"(add sp sp t1)"),
        "{f:#?}"
    );
    assert!(
        f.contains(&"(add t2 sp t2)") && f.contains(&"(sd t1 (mem t2 0))"),
        "{f:#?}"
    );
    let r = cap_lisp(&["emit", "--target", "rv32imac"], lowered);
    let f = function(&r.stdout, "f");
    assert!(
        f.windows(2)
            .any(|w| w == ["(lui a5 74565)", "(addi a5 a5 1656)"]),
        "{f:#?}"
    );
}

#[test]
fn no_pseudo_instruction_remains() {
    for golden in goldens() {
        let rows = rows(golden.tables, golden.slots);
        for line in golden.text.lines() {
            let head = line[1..].split([' ', ')']).next().unwrap();
            assert!(!["li", "la", "call"].contains(&head), "{line}");
            if head != "label" && !head.starts_with('.') {
                assert!(
                    rows.contains(head),
                    "`{head}` is no row of this target: {line}"
                );
            }
            for word in line.split([' ', '(', ')']) {
                assert!(
                    !word.starts_with('%')
                        || [
                            "%pcrel_hi",
                            "%pcrel_lo",
                            "%call_plt",
                            "%got_pcrel_hi",
                            "%cheriot_compartment_hi",
                            "%cheriot_compartment_lo_i",
                        ]
                        .contains(&word),
                    "a virtual register is left: {line}"
                );
            }
        }
    }
}

#[test]
fn pointer_mode_is_written_only_for_rvy() {
    let source = "(ns m)\n(defn f [c (cap u8)] (cap u8) (cap-restrict c (load)))\n";
    let purecap = emitted(&["rv64imacy"], source);
    assert!(purecap.starts_with("(.pointer-mode cap)\n"), "{purecap}");
    let hybrid = emitted(&["rv64imac_zyhybrid_y-hybrid"], source);
    assert!(hybrid.starts_with("(.pointer-mode int)\n"), "{hybrid}");
    for target in [&["rv32emc_xcheriot"][..], &["rv64imac-softcaps"][..]] {
        let text = emitted(target, source);
        assert!(!text.contains(".pointer-mode"), "{target:?}: {text}");
    }
    let plain = emitted(&["rv64imac"], "(ns m)\n(defn f [a u8] u8 a)\n");
    assert!(!plain.contains(".pointer-mode"), "{plain}");
}

#[test]
fn purecap_frames_are_capabilities() {
    let source = "(ns m)\n(declare g [c (cap u8)] (cap u8))\n(defn f [c (cap u8)] (cap u8) (g (cap-restrict c (load))))\n";
    let rvy = emitted(&["rv64imacy"], source);
    let f = function(&rvy, "f");
    assert_eq!(
        f[1..4],
        [
            "(yaddi sp sp -32)",
            "(sy ra (mem sp 0))",
            "(sy a0 (mem sp 16))"
        ]
    );
    assert!(
        f.contains(&"(ly ra (mem sp 0))") && f.contains(&"(jalr zero ra 0)"),
        "{f:#?}"
    );
    let cheriot = emitted(&["rv32emc_xcheriot"], source);
    let f = function(&cheriot, "f");
    assert!(f[1].starts_with("(cincaddrimm sp sp -"), "{f:#?}");
    assert_eq!(f[2], "(sc ra (mem sp 0))", "{f:#?}");
    assert!(
        f.contains(&"(lc ra (mem sp 0))") && f.contains(&"(cjalr zero ra 0)"),
        "{f:#?}"
    );
    let hybrid = emitted(&["rv64imac_zyhybrid_y-hybrid"], source);
    let f = function(&hybrid, "f");
    assert_eq!(
        f[1..4],
        [
            "(addi sp sp -32)",
            "(sd ra (mem sp 0))",
            "(sy a0 (mem sp 16))"
        ]
    );
}

#[test]
fn purecap_psabi_aggregates_pass_in_capability_registers() {
    let source = "\
(ns m)
(record pair-cap {:repr :c} [a (cap u32), b (cap u32)])
(record triple-cap {:repr :c} [a (cap u32), b (cap u32), c (cap u32)])
(declare take-pair [p pair-cap] pair-cap)
(defn fwd-pair [p pair-cap] pair-cap (take-pair p))
(defn get-second [p pair-cap] (cap u32) (field p b))
(defn get-third [t triple-cap] (cap u32) (field t c))
";
    let rvy = emitted(&["rv64imacy"], source);
    let fwd = function(&rvy, "fwd-pair");
    assert!(
        fwd.iter().any(|l| l.starts_with("(sy a0 "))
            && fwd.iter().any(|l| l.starts_with("(sy a1 ")),
        "RVY pair-cap must arrive in capability registers a0 and a1:\n{fwd:#?}"
    );
    assert!(
        fwd.iter().any(|l| l.starts_with("(ly a0 "))
            && fwd.iter().any(|l| l.starts_with("(ly a1 ")),
        "RVY pair-cap must pass/return in capability registers a0 and a1:\n{fwd:#?}"
    );
    let second = function(&rvy, "get-second");
    assert!(
        second.iter().any(|l| l.starts_with("(sy a1 "))
            && second
                .iter()
                .any(|l| l.starts_with("(ly ") && l.ends_with(" 16))")),
        "RVY get-second must read second cap chunk via ly:\n{second:#?}"
    );
    let third = function(&rvy, "get-third");
    assert!(
        third.iter().any(|l| l.contains(" 32))"))
            && !third.iter().any(|l| l.starts_with("(sy a1 ")),
        "RVY triple-cap (> 2*CAP) must pass by reference in a0:\n{third:#?}"
    );

    let cheriot = emitted(&["rv32emc_xcheriot"], source);
    let fwd_c = function(&cheriot, "fwd-pair");
    assert!(
        fwd_c.iter().any(|l| l.starts_with("(sc a0 "))
            && fwd_c.iter().any(|l| l.starts_with("(sc a1 ")),
        "CHERIoT pair-cap must arrive in capability registers a0 and a1:\n{fwd_c:#?}"
    );
    assert!(
        (fwd_c.iter().any(|l| l.starts_with("(lc a0 "))
            && fwd_c.iter().any(|l| l.starts_with("(lc a1 ")))
            || (fwd_c.iter().any(|l| l.starts_with("(cmove a0 "))
                && fwd_c.iter().any(|l| l.starts_with("(cmove a1 "))),
        "CHERIoT pair-cap must pass/return in capability registers a0 and a1:\n{fwd_c:#?}"
    );
    let third_c = function(&cheriot, "get-third");
    assert!(
        third_c.iter().any(|l| l.contains("(mem a0 16))"))
            && !third_c.iter().any(|l| l.contains("(mem a1 ")),
        "CHERIoT triple-cap (> 2*CAP) must pass by reference in a0:\n{third_c:#?}"
    );
}

fn printed(text: &str) -> Vec<u8> {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("emit-round-trip");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("input.lisp");
    std::fs::write(&path, text).unwrap();
    let out_path = dir.join("printed.lisp");
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let directory = dir.to_str().unwrap().as_bytes().to_vec();
    let window = Input::new(&mut system, file, None, 16).ok().unwrap();
    let mut reader = Reader::new(window, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, &directory, 16).ok().unwrap();
    let out_file = system
        .open(out_path.to_str().unwrap().as_bytes(), Access::Write)
        .ok()
        .unwrap();
    let mut output = Output::new(&mut system, out_file, 16).ok().unwrap();
    let mut printer = Printer::new();
    while reader.run(&mut system, &mut nodes).ok().unwrap() {
        printer
            .datum(&mut system, &mut nodes, 0, &mut output)
            .ok()
            .unwrap();
        output.write(&mut system, b"\n").ok().unwrap();
    }
    output.finish(&mut system).ok().unwrap();
    nodes.finish(&mut system);
    std::fs::read(&out_path).unwrap()
}

#[test]
fn printing_reads_back_the_same_bytes() {
    for golden in goldens() {
        assert_eq!(
            String::from_utf8(printed(&golden.text)).unwrap(),
            golden.text
        );
    }
}

#[test]
fn loc_forms_become_loc_directives() {
    let text = emitted(
        &["rv64imac"],
        "(ns m)\n(loc \"a.c\" 1 1)\n(defn f [a i64] i64\n  (loc \"a.c\" 2 3)\n  (add.wrap a 1))\n",
    );
    assert!(text.starts_with("(.loc \"a.c\" 1 1)\n"), "{text}");
    let f = function(&text, "f");
    let at = f.iter().position(|l| *l == "(.loc \"a.c\" 2 3)").unwrap();
    assert!(at > 0 && f[at + 1..].contains(&"(addi a0 a1 1)"), "{f:#?}");
}

#[test]
fn emit_reads_only_lowered_lisp() {
    let r = cap_lisp(
        &["emit", "--target", "rv64imac"],
        "(ns m)\n(defn f [] unit unit)\n",
    );
    assert_eq!(r.status, 1);
    assert_eq!(r.codes(), ["E008"]);
}

#[test]
fn globals_are_data_or_bss() {
    let text = emitted(
        &["rv64imac"],
        "(ns m)\n(def frames u32 (the u32 258))\n(def empty u64 (the u64 0))\n\
         (defn f [] unit (set! frames 1))\n",
    );
    let lines: Vec<&str> = text.lines().collect();
    let data = lines.iter().position(|l| *l == "(label frames)").unwrap();
    assert_eq!(lines[data + 1], "(.byte 2 1 0 0)");
    assert!(lines[..data].contains(&"(.section \".data\" {:flags \"aw\"})"));
}

#[test]
fn names_are_public_unless_private() {
    let source = "(ns m)\n(def ^:private hidden u32 7)\n(def shown u32 8)\n\
         (def ^{:rust/pub :crate} inner u32 9)\n\
         (defn helper {:private true} [] u32 1)\n\
         (defn f [] u32 (add.wrap (helper) (add.wrap hidden (add.wrap shown inner))))\n";
    let text = emitted(&["rv64imac"], source);
    assert!(!text.contains("(.globl hidden)"), "{text}");
    assert!(!text.contains("(.globl helper)"), "{text}");
    assert!(text.contains("(.globl shown)"), "{text}");
    assert!(text.contains("(.globl inner)"), "{text}");
    assert!(text.contains("(.globl f)"), "{text}");
    let c = emitted(
        &["rv64imac"],
        "(ns m {:language :c})\n(def seen i32 1)\n\
         (def ^{:private true} kept i32 2)\n\
         (def ^{:static true, :private true} f.count i32 0)\n\
         (defn g {:private true} [] i32 (add.wrap kept f.count))\n\
         (defn f [] i32 (add.wrap seen (g)))\n",
    );
    assert!(c.contains("(.globl seen)"), "{c}");
    assert!(c.contains("(.globl f)"), "{c}");
    assert!(!c.contains("(.globl kept)"), "{c}");
    assert!(!c.contains("(.globl f.count)"), "{c}");
    assert!(!c.contains("(.globl g)"), "{c}");
}

#[test]
fn pub_is_refused_with_the_new_rule() {
    for text in [
        "(ns m)\n(defn f {:pub true} [] u32 1)\n",
        "(ns m)\n(def ^{:pub true} g u32 1)\n",
        "(ns m)\n(record R [x u32 {:pub true}])\n",
    ] {
        let r = cap_lisp(&["check"], text);
        assert_eq!(r.codes(), ["E002"], "{text}: {}", r.stderr);
        assert!(
            r.stderr.contains("names are public unless {:private true}"),
            "{}",
            r.stderr
        );
    }
}

#[test]
fn no_pass_name_runs_check_lower_and_emit() {
    let source = "(ns m)\n(defn add3 [a i64, b i64, c i64] i64 (add.wrap (add.wrap a b) c))\n";
    let all = cap_lisp(&["--target", "rv64imac"], source);
    assert_eq!(all.status, 0, "{}", all.stderr);
    assert_eq!(all.stdout, emitted(&["rv64imac"], source));
}

fn float_lowered(target: &str) -> String {
    let source =
        std::fs::read_to_string(root().join("tests/crates/cap-lisp/data/float/float.lisp"))
            .unwrap();
    let r = crate::lower::lower_with(&[target], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let path = root().join(format!(
        "tests/crates/cap-lisp/data/float/float.{target}.lowered"
    ));
    crate::bless(&path, &r.stdout);
    assert_eq!(
        r.stdout,
        std::fs::read_to_string(&path).unwrap(),
        "{} differs",
        path.display()
    );
    r.stdout
}

#[test]
fn hard_float_abis_use_float_registers_and_rows() {
    let lowered = float_lowered("rv64imafdc");
    assert!(lowered.contains("(fadd.d ft0 ft0 ft1 0)"), "{lowered}");
    assert!(
        !lowered.contains("__adddf3") && !lowered.contains("__ltsf2"),
        "{lowered}"
    );
    assert!(lowered.contains("(param x 8 8 float)\n(param y 8 8 float)\n(result float 8)"));
    assert!(lowered.contains("(call __fixsfti [(float 4 %"), "{lowered}");
    assert!(
        lowered.contains("(param s 16 8 (flat (float 0 8) (float 8 8)))"),
        "{lowered}"
    );
    assert!(
        lowered.contains("(result (flat (float 4) (int 4)) 8)"),
        "{lowered}"
    );
    assert!(lowered.contains("(call take_fi [(int %"), "{lowered}");
    let text = std::fs::read_to_string(
        root().join("tests/crates/cap-lisp/data/emit/float.rv64imafdc.emitted"),
    )
    .unwrap();
    let f = function(&text, "fadd2");
    assert_eq!(
        f[2..4],
        ["(fsd fa0 (mem sp 0))", "(fsd fa1 (mem sp 8))"],
        "{f:#?}"
    );
    assert!(
        f.iter().any(|l| l.starts_with("(fld fa0 (mem sp ")),
        "{f:#?}"
    );
    let f = function(&text, "call_fi");
    assert!(
        f.iter().any(|l| l.starts_with("(flw fa0 ")) && f.contains(&"(fmv.x.w a5 fa0)"),
        "{f:#?}"
    );
    let lowered = float_lowered("rv32imafdc");
    assert!(lowered.contains("(fld ft0 (mem a4 0))"), "{lowered}");
    let lowered = float_lowered("rv64imafc");
    assert!(
        lowered.contains("(call __adddf3 [(int a2) (int a3)] (int a0))"),
        "{lowered}"
    );
    assert!(lowered.contains("(param x 4 4 float)"), "{lowered}");
}

#[test]
fn soft_float_abis_are_unchanged() {
    let source = "(ns m)\n(defn f [x f64, y f64] f64 (add.wrap x y))\n";
    let r = crate::lower::lower_with(&["rv64imafdc", "--abi", "lp64"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(param x 0 0 int)")
            && r.stdout.contains("(result int 8)")
            && r.stdout.contains("(fadd.d ft0 ft0 ft1 0)"),
        "{}",
        r.stdout
    );
}

#[test]
fn linkage_attributes_and_aliases_are_emitted() {
    let s = emitted(
        &["rv64imac"],
        "(ns m)\n\
         (defn f {:private true} [] u32 5)\n\
         (defn w {:weak true, :section \".text.w\", :align 64} [] u32 6)\n\
         (defn n {:naked true} [] unit (asm [] (ret)))\n\
         (def ^{:private true} v u32 3)\n\
         (defalias h f)\n\
         (defn apply [g (fn [u32] u32), x u32] u32 (g x))\n",
    );
    assert!(
        !s.contains("(.globl f)") && !s.contains("(.globl v)"),
        "{s}"
    );
    assert!(
        s.contains("(.weak w)") && s.contains("(.section \".text.w\""),
        "{s}"
    );
    assert!(s.contains("(.align 6)\n(label w)"), "{s}");
    let n = function(&s, "n");
    assert!(!n.iter().any(|l| l.contains("sp")), "{n:#?}");
    assert!(s.contains("(.globl h)") && s.contains("(.set h f)"), "{s}");
    assert!(s.contains("(jalr ra t0 0)"), "{s}");
}

#[test]
fn unreferenced_private_section_function_is_dead_stripped() {
    let s = emitted(
        &["rv64imac"],
        "(ns m)\n\
         (def ^{:extern true} missing_sym u32)\n\
         (defn dead_init {:private true, :section \".init.text\"} [] u32 missing_sym)\n\
         (defn used_init {:private true, :used true, :section \".init.text\"} [] u32 7)\n\
         (defn pub_init {:section \".init.text\"} [] u32 9)\n\
         (defn entry [] u32 1)\n",
    );
    assert!(!s.contains("(label dead_init)"), "{s}");
    assert!(!s.contains("missing_sym"), "{s}");
    assert!(s.contains("(label used_init)"), "{s}");
    assert!(s.contains("(label pub_init)"), "{s}");
    assert!(s.contains("(label entry)"), "{s}");
}

#[test]
fn far_branches_jump_over_a_jal() {
    let mut body = String::new();
    let mut i = 0;
    while i < 700 {
        body.push_str(&format!("(set! x (add.trap x (the i32 {})))", i % 7 + 1));
        i += 1;
    }
    let source = format!(
        "(ns m)\n(defn long [y i32] i32 (let [^:mut x y] {body} x))\n\
         (defn short [y i32] i32 (add.trap y 1))\n"
    );
    let s = emitted(&["rv64imac"], &source);
    let long = function(&s, "long");
    let far = long
        .iter()
        .position(|l| l.starts_with("(jal zero .Llong.T"))
        .expect("a far jump");
    assert!(
        long[far - 1].ends_with(" .L.far.1)"),
        "{:?}",
        &long[far - 1..far + 2]
    );
    assert_eq!(long[far + 1], "(label .L.far.1)");
    let short = function(&s, "short");
    assert!(!short.iter().any(|l| l.contains(".L.far.")), "{short:#?}");
    assert!(short.iter().any(|l| l.contains(" .Lshort.T")), "{short:#?}");
}

#[test]
fn the_most_negative_integers_are_emitted() {
    let s = emitted(
        &["rv64imac"],
        "(ns m)\n(defn f [] i128 -170141183460469231731687303715884105728)\n\
         (defn g [] i64 -9223372036854775808)\n",
    );
    let g = function(&s, "g");
    let at = g
        .iter()
        .position(|l| *l == "(addi a0 zero -1)" || *l == "(addi a5 zero -1)")
        .unwrap_or_else(|| panic!("-1: {g:#?}"));
    assert!(
        g[at + 1] == "(slli a0 a0 63)" || g[at + 1] == "(slli a5 a5 63)",
        "{g:#?}"
    );
}

#[test]
fn cheriot_globals_and_exports_follow_its_abi() {
    let source = "(ns m)\n(def counter u32 (the u32 0))\n(defn bump {:compartment \"net\", :entry true, :interrupts :disabled} [] u32 (begin (set! counter (add.wrap counter 1)) counter))";
    let text = emitted(&["rv32emc_xcheriot"], source);
    assert!(text.contains("(auicgp "), "{text}");
    assert!(text.contains("%cheriot_compartment_hi counter"), "{text}");
    assert!(text.contains("%cheriot_compartment_lo_i"), "{text}");
    assert!(!text.contains("%got_pcrel_hi"), "{text}");
    assert!(text.contains("(label __export_net_bump)"), "{text}");
    assert!(
        text.contains("(.half (- bump __compartment_pcc_start))"),
        "{text}"
    );
    assert!(text.contains("(.byte 16)"), "{text}");
}

#[test]
fn cheriot_entries_take_stack_arguments_through_ct0() {
    let source = "(ns m)\n(defn wide {:compartment \"net\", :entry true} [a u32, b u32, c u32, d u32, e u32, f u32, g u32, h u32] u32 (add.wrap g h))\n\
                  (defn caller {:compartment \"net\"} [] u32 (wide 1 2 3 4 5 6 7 8))";
    let text = emitted(&["rv32emc_xcheriot"], source);
    let wide = function(&text, "wide");
    assert!(
        wide.contains(&"(lw t2 (mem t0 0))"),
        "g through ct0: {wide:#?}"
    );
    assert!(
        wide.contains(&"(lw t2 (mem t0 4))"),
        "h through ct0: {wide:#?}"
    );
    assert!(!text.contains("not emitted"), "{text}");
    assert!(text.contains("(label __export_net_wide)"), "{text}");
    assert!(
        text.contains("(.byte 15)"),
        "flags: six registers and c5 (7) | INTERRUPTS_ENABLED (8): {text}"
    );
    let caller = function(&text, "caller");
    let bound = caller
        .iter()
        .position(|l| *l == "(csetboundsimm t0 sp 8)")
        .unwrap_or_else(|| panic!("ct0 bounded to 8 bytes: {caller:#?}"));
    let call = caller
        .iter()
        .position(|l| *l == "(cjal ra wide)" || l.contains("%call_plt wide"))
        .expect("a direct call within the compartment");
    assert!(bound < call, "{caller:#?}");
}

fn emit_cheriot(lowered: &str) -> crate::Run {
    let with_ns = if lowered.starts_with("(ns ") {
        lowered.to_string()
    } else {
        format!("(ns m {{:stage :lowered}})\n{lowered}")
    };
    cap_lisp(&["emit", "--target", "rv32emc_xcheriot"], &with_ns)
}

#[test]
fn cheriot_large_stack_arguments_are_bounded_exactly() {
    let args = vec!["(int %1)"; 1031].join(" ");
    let lowered = format!(
        "(declare big {{:compartment \"store\" :entry true}} [] unit)\n\
         (function caller {{:compartment \"net\"}})\n\
         (result none 0)\n\
         (li %1 7)\n\
         (call big [{args}] [])\n\
         (return)\n\
         (end-function caller)\n"
    );
    let r = emit_cheriot(&lowered);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let caller = function(&r.stdout, "caller");
    let bound = caller
        .iter()
        .position(|l| *l == "(csetboundsexact t0 sp t1)")
        .unwrap_or_else(|| panic!("an exact bound: {caller:#?}"));
    assert!(
        !caller.iter().any(|l| l.starts_with("(csetboundsimm t0")),
        "{caller:#?}"
    );
    let switch = caller
        .iter()
        .position(|l| *l == "(cjalr ra t2 0)")
        .expect("through the switcher");
    assert!(bound < switch, "{caller:#?}");
    assert!(
        r.stdout.contains("(label __import_store_big)"),
        "{}",
        r.stdout
    );
}

#[test]
fn cheriot_entry_addresses_are_refused() {
    let r = emit_cheriot(
        "(declare e {:compartment \"store\" :entry true} [] unit)\n\
         (function f {:compartment \"net\"})\n\
         (result none 0)\n\
         (addr %1 (function e))\n\
         (return)\n\
         (end-function f)\n",
    );
    assert_ne!(r.status, 0, "{}", r.stdout);
    assert!(r.stderr.contains("F005"), "{}", r.stderr);
}

#[test]
fn cheriot_import_globals_load_their_entries() {
    let source = "(ns m)\n(def ^{:extern true, :mmio \"uart\", :permissions \"R\", :subobject-bounds false} c/dev i8)\n\
                  (def ^{:extern true, :shared-object \"epoch\", :permissions \"RWg\"} c/epo i8)\n\
                  (defn f {:compartment \"c\"} [] (ptr i8) (addr-of c/dev))\n\
                  (defn g {:compartment \"c\"} [] (ptr i8) (addr-of c/epo))";
    let text = emitted(&["rv32emc_xcheriot"], source);
    assert!(text.contains("__import_mem_uart_1_0_0_0_0"), "{text}");
    assert!(text.contains("2147483648"), "R alone is bit 31: {text}");
    assert!(
        text.contains("__import_cheriot_shared_object_epoch_1_1_0_0_1"),
        "{text}"
    );
    assert!(text.contains("__cheriot_shared_object_epoch_end"), "{text}");
    assert!(text.contains("3355443200"), "{text}");
    assert!(!text.contains("not emitted"), "{text}");
}

#[test]
fn cheriot_import_keys_are_checked() {
    let bad = crate::cap_lisp(
        &["check", "--target", "rv32emc_xcheriot"],
        "(ns m)\n(def ^{:extern true, :mmio \"uart\", :permissions \"WR\"} c/dev i8)\n",
    );
    assert_ne!(bad.status, 0);
    assert!(bad.stderr.contains("E002"), "{}", bad.stderr);
    let bad = crate::cap_lisp(
        &["check", "--target", "rv32emc_xcheriot"],
        "(ns m)\n(def ^{:mmio \"uart\"} dev i8 (the i8 0))\n",
    );
    assert_ne!(bad.status, 0);
    assert!(bad.stderr.contains("E002"), "{}", bad.stderr);
}

#[test]
fn extended_asm_binds_its_operands() {
    let source = "(ns m)\n(defn f [x u32] u32 (let [^:mut r (the u32 0)] (asm {:volatile true} [(out \"=r\" r) (in \"r\" x) (in \"i\" 4)] \"addi %0, %1, %2\") r))";
    let text = emitted(&["rv32ima"], source);
    assert!(text.contains("addi a0, a1, 4"), "{text}");
    assert!(!text.contains("not emitted"), "{text}");
}

#[test]
fn extended_asm_capability_operands_on_cheriot() {
    let source = "(ns m)\n(defn g {:compartment \"c\"} [p (ptr u8)] (ptr u8) (let [^:mut q (the (ptr u8) p)] (asm [(out \"=C\" q) (in \"C\" p)] \"cmove %0, %1\") q))";
    let text = emitted(&["rv32emc_xcheriot"], source);
    assert!(text.contains("cmove ca0, ca1"), "{text}");
    assert!(!text.contains("not emitted"), "{text}");
}

#[test]
fn extended_asm_names_and_clobbers() {
    let source = "(ns m)\n(defn h [x u32] u32 (let [^:mut r (the u32 0)] (asm [(out res \"=r\" r) (in val \"r\" x) (clobber \"a0\")] \"mv %[res], %[val]\") r))";
    let text = emitted(&["rv32ima"], source);
    assert!(text.contains("mv a1, a2"), "{text}");
}

#[test]
fn cheriot_callbacks_go_through_the_switcher() {
    let source = "(ns m {:compartment \"pool\"})\n\
        (defn work {:callback true} [p (ptr u8)] unit unit)\n\
        (defn run [cb (fn {:callback true} [(ptr u8)] unit), p (ptr u8)] unit (cb p))\n\
        (defn get [] (fn {:callback true} [(ptr u8)] unit) work)\n";
    let text = emitted(&["rv32emc_xcheriot"], source);
    assert!(text.contains("__export_pool_work"), "{text}");
    assert!(text.contains("__import_pool_work"), "{text}");
    assert!(text.contains(".compartment_switcher"), "{text}");
    assert!(text.contains("cjalr"), "{text}");
    assert!(!text.contains("not emitted"), "{text}");
}

#[test]
fn cpp_globals_are_external() {
    let text = emitted(
        &["rv64imac"],
        "(ns m {:language :c++})\n(def counter i32 0)\n(def ^{:private true} hidden i32 0)\n",
    );
    assert!(
        text.contains(".globl counter")
            || text.contains(".globl\tcounter")
            || text.contains("(.globl counter)"),
        "{text}"
    );
    assert!(!text.contains("globl hidden"), "{text}");
}

#[test]
fn cheriot_extern_array_bounds_keep_compartment_bounds_when_unsized() {
    let source = "(ns m {:compartment \"net\"})\n\
        (def ^:extern c/sized (array u8 64))\n\
        (def ^:extern c/large (array u8 8192))\n\
        (def ^:extern c/unsized (array u8 0))\n\
        (defn get_sized [] (ptr u8) (addr-of (index c/sized 0)))\n\
        (defn get_large [] (ptr u8) (addr-of (index c/large 0)))\n\
        (defn get_unsized [] (ptr u8) (addr-of (index c/unsized 0)))\n";
    let text = emitted(&["rv32emc_xcheriot"], source);
    assert!(!text.contains("not emitted"), "{text}");
    assert!(
        !text.contains("%cheriot_compartment_size"),
        "cap-lisp must not emit %cheriot_compartment_size for unsized externs:\n{text}"
    );

    let body = |name: &str| -> &str {
        let start = text
            .find(&format!("(label {name})"))
            .unwrap_or_else(|| panic!("no label {name} in:\n{text}"));
        let rest = &text[start..];
        let end = rest.find(&format!("(.size {name}")).unwrap_or(rest.len());
        &rest[..end]
    };

    let sized = body("get_sized");
    assert!(sized.contains("%cheriot_compartment_hi sized"), "{sized}");
    assert!(sized.contains("(csetboundsimm "), "{sized}");
    assert!(sized.contains(" 64)"), "{sized}");

    let large = body("get_large");
    assert!(large.contains("%cheriot_compartment_hi large"), "{large}");
    assert!(large.contains("(csetboundsexact "), "{large}");
    assert!(!large.contains("(csetboundsimm "), "{large}");

    let unsized_body = body("get_unsized");
    assert!(
        unsized_body.contains("%cheriot_compartment_hi unsized"),
        "{unsized_body}"
    );
    assert!(
        !unsized_body.contains("csetboundsimm") && !unsized_body.contains("csetbounds"),
        "unsized extern array should keep compartment cgp/pcc bounds:\n{unsized_body}"
    );
}

#[test]
fn large_stack_and_global_representable_overalignment_and_prologue_hygiene() {
    let ch_src = "(ns m)\n\
        (declare sink [p (lease write u8), x i32] i32)\n\
        (def g9000 (array u8 9000) (make (array u8 9000)))\n\
        (defn get_g [] (ptr (array u8 9000)) (addr-of g9000))\n\
        (defn big6 [p0 i32, p1 i32, p2 i32, p3 i32, p4 i32, p5 i32] i32\n\
          (let [^:mut buf (make (array u8 2000000))]\n\
            (sink (borrow-mut (index buf 0)) p5)))\n";
    let ch_asm = emitted(&["rv32emc_xcheriot"], ch_src);
    assert!(!ch_asm.contains("not emitted"), "{ch_asm}");
    assert!(ch_asm.contains("(.align 5)"), "{ch_asm}");
    assert!(ch_asm.contains("(.size g9000 9024)"), "{ch_asm}");
    let ch_big6 = function(&ch_asm, "big6");
    let set_sp = ch_big6
        .iter()
        .position(|l| *l == "(csetaddr sp sp t1)")
        .unwrap_or_else(|| panic!("expected realigned sp in CHERIoT big6:\n{ch_big6:#?}"));
    let prologue = &ch_big6[..set_sp];
    assert!(
        prologue.iter().any(|l| l.starts_with("(srli t1 t1 "))
            && prologue.iter().any(|l| l.starts_with("(slli t1 t1 ")),
        "expected shift-based sp realignment in prologue:\n{prologue:#?}"
    );
    assert!(
        !prologue.iter().any(|l| l.contains(" a5 ")),
        "prologue must not clobber argument register a5:\n{prologue:#?}"
    );
    assert!(
        ch_big6.iter().any(|l| l.starts_with("(csetboundsexact ")),
        "{ch_big6:#?}"
    );

    let y_src = "(ns m)\n\
        (declare sink [p (lease write u8), x i32] i32)\n\
        (def g20k (array u8 20000) (make (array u8 20000)))\n\
        (defn big6_y [p0 i32, p1 i32, p2 i32, p3 i32, p4 i32, p5 i32] i32\n\
          (let [^:mut buf (make (array u8 5000000))]\n\
            (sink (borrow-mut (index buf 0)) p5)))\n";
    let y_asm = emitted(&["rv64imacy"], y_src);
    assert!(!y_asm.contains("not emitted"), "{y_asm}");
    assert!(y_asm.contains("(.align 5)"), "{y_asm}");
    assert!(y_asm.contains("(.size g20k 20000)"), "{y_asm}");
    let y_big6 = function(&y_asm, "big6_y");
    let set_sp_y = y_big6
        .iter()
        .position(|l| *l == "(yaddrw sp sp t1)")
        .unwrap_or_else(|| panic!("expected realigned sp in RV64Y big6_y:\n{y_big6:#?}"));
    let prologue_y = &y_big6[..set_sp_y];
    assert!(
        !prologue_y.iter().any(|l| l.contains(" a5 ")),
        "RV64Y prologue must not clobber argument register a5:\n{prologue_y:#?}"
    );
    assert!(
        y_big6.iter().any(|l| l.starts_with("(ybndsw ")),
        "{y_big6:#?}"
    );
}

#[test]
fn copy_bytes_strips_tags_on_softcaps_and_hardware() {
    let source = "(ns m)\n\
        (record holder [p (ptr u32)])\n\
        (defn cb [d (lease write holder), s (lease read holder)] unit\n\
          (unsafe {:ignore :spatial, :safety \"strip tags\"} (copy-bytes d s)))\n\
        (defn cc [d (lease write holder), s (lease read holder)] unit\n\
          (copy-caps d s))\n";

    for (target, store_op, desc_off) in [
        ("rv64imac-softcaps", "sd", 8),
        ("rv32imac-softcaps", "sw", 4),
    ] {
        let checked = crate::cap_lisp(&["check", "--target", target], source);
        assert_eq!(checked.status, 0, "{target}: {}", checked.stderr);
        let lowered = crate::cap_lisp(&["lower", "--target", target], &checked.stdout);
        assert_eq!(lowered.status, 0, "{target}: {}", lowered.stderr);
        let cb_start = lowered.stdout.find("(function cb ").unwrap();
        let cb_end = lowered.stdout[cb_start..]
            .find("(end-function cb)")
            .unwrap();
        let cb = &lowered.stdout[cb_start..cb_start + cb_end];
        assert!(
            cb.contains("(li ")
                && cb.contains(&format!("({store_op} "))
                && cb.contains(&format!(" {desc_off})")),
            "{target}: copy-bytes must zero descriptor word at +{desc_off}:\n{cb}"
        );
        let cc_start = lowered.stdout.find("(function cc ").unwrap();
        let cc_end = lowered.stdout[cc_start..]
            .find("(end-function cc)")
            .unwrap();
        let cc = &lowered.stdout[cc_start..cc_start + cc_end];
        assert!(
            cc.contains("__cap_soft_load_filter_at") && cc.contains("__cap_soft_store_filter_at"),
            "{target}: copy-caps must filter capability tags:\n{cc}"
        );
    }

    let ch = emitted(&["rv32emc_xcheriot"], source);
    let ch_cb = function(&ch, "cb");
    let ch_cc = function(&ch, "cc");
    assert!(!ch_cb.iter().any(|l| l.starts_with("(sc ")), "{ch_cb:#?}");
    assert!(ch_cb.iter().any(|l| l.starts_with("(sw ")), "{ch_cb:#?}");
    assert!(ch_cc.iter().any(|l| l.starts_with("(sc ")), "{ch_cc:#?}");

    let y = emitted(&["rv64imacy"], source);
    let y_cb = function(&y, "cb");
    let y_cc = function(&y, "cc");
    assert!(
        !y_cb
            .iter()
            .any(|l| l.starts_with("(sy ") && !l.contains("sp")),
        "{y_cb:#?}"
    );
    assert!(y_cb.iter().any(|l| l.starts_with("(sd ")), "{y_cb:#?}");
    assert!(
        y_cc.iter()
            .any(|l| l.starts_with("(sy ") && !l.contains("sp")),
        "{y_cc:#?}"
    );
}

#[test]
fn uintcap_provenance_and_stack_constant_args() {
    let ch_src = "(ns m)\n\
        (declare sink7 [a uintcap, b uintcap, c uintcap, d uintcap, e uintcap, f uintcap, g uintcap] i32)\n\
        (defn add_left [p (ptr i32)] uintcap (add.wrap (the uintcap 4) (cast uintcap p)))\n\
        (defn call7 [p (ptr i32)] i32\n\
          (let [u (cast uintcap p)] (sink7 u u u u u u (the uintcap 4))))\n";
    let ch_asm = emitted(&["rv32emc_xcheriot"], ch_src);
    assert!(!ch_asm.contains("not emitted"), "{ch_asm}");
    let ch_add = function(&ch_asm, "add_left");
    assert!(
        ch_add
            .iter()
            .any(|l| l.starts_with("(csetaddr ") && !l.contains(" zero ")),
        "add_left must reconstruct result on p's provenance:\n{ch_add:#?}"
    );
    let ch_call7 = function(&ch_asm, "call7");
    assert!(
        ch_call7
            .iter()
            .any(|l| l.starts_with("(sc ") && l.ends_with("(mem sp 0))")),
        "7th uintcap constant arg must be stored with `sc` at (mem sp 0):\n{ch_call7:#?}"
    );
    assert!(
        !ch_call7
            .iter()
            .any(|l| l.starts_with("(sw ") && l.ends_with("(mem sp 0))")),
        "7th uintcap constant arg must NOT be stored with 4-byte `sw`:\n{ch_call7:#?}"
    );

    let y_src = "(ns m)\n\
        (declare sink9 [a uintcap, b uintcap, c uintcap, d uintcap, e uintcap, f uintcap, g uintcap, h uintcap, i uintcap] i32)\n\
        (defn add_left [p (ptr i32)] uintcap (add.wrap (the uintcap 4) (cast uintcap p)))\n\
        (defn call9 [p (ptr i32)] i32\n\
          (let [u (cast uintcap p)] (sink9 u u u u u u u u (the uintcap 4))))\n";
    let y_asm = emitted(&["rv64imacy"], y_src);
    assert!(!y_asm.contains("not emitted"), "{y_asm}");
    let y_add = function(&y_asm, "add_left");
    assert!(
        y_add
            .iter()
            .any(|l| l.starts_with("(yaddrw ") && !l.contains(" zero ")),
        "RV64Y add_left must reconstruct result on p's provenance:\n{y_add:#?}"
    );
    let y_call9 = function(&y_asm, "call9");
    assert!(
        y_call9
            .iter()
            .any(|l| l.starts_with("(sy ") && l.ends_with("(mem sp 0))")),
        "9th uintcap constant arg on RV64Y must be stored with `sy` at (mem sp 0):\n{y_call9:#?}"
    );
}

#[test]
fn fam_global_and_borrow_do_not_truncate_bounds() {
    let source = "(ns m)\n\
        (record pkt {:repr :c} [len i32, data (fam u8)])\n\
        (def g pkt (make pkt {:len 4}))\n\
        (defn get_g [] (ptr pkt) (addr-of g))\n\
        (defn get_fam [p (lease read pkt)] (lease read (fam u8)) (borrow (field (deref p) data)))\n";
    let ch = emitted(&["rv32emc_xcheriot"], source);
    assert!(!ch.contains("not emitted"), "{ch}");
    let ch_g = function(&ch, "get_g");
    assert!(
        !ch_g.iter().any(|l| l.contains("csetbounds")),
        "global with FAM must not be narrowed to header-only sizeof:\n{ch_g:#?}"
    );
    let ch_f = function(&ch, "get_fam");
    assert!(
        !ch_f.iter().any(|l| l.contains("csetbounds")),
        "borrow of FAM field must not be narrowed to 0 bytes:\n{ch_f:#?}"
    );

    let y = emitted(&["rv64imacy"], source);
    assert!(!y.contains("not emitted"), "{y}");
    let y_g = function(&y, "get_g");
    assert!(
        !y_g.iter().any(|l| l.contains("ybnds")),
        "RV64Y global with FAM must not be narrowed to header-only sizeof:\n{y_g:#?}"
    );
    let y_f = function(&y, "get_fam");
    assert!(
        !y_f.iter().any(|l| l.contains("ybnds")),
        "RV64Y borrow of FAM field must not be narrowed to 0 bytes:\n{y_f:#?}"
    );
}

#[test]
fn purecap_va_list_uses_capability_and_preserves_cap_arg_tags() {
    let source = "(ns m)\n\
        (defn sum_va {:variadic true} [n i32] i32\n\
          (let [^:mut ap (the (va-list) (uninit (va-list)))]\n\
            (va-start ap n)\n\
            (let [a (va-arg i32 ap)\n\
                  p (va-arg (ptr i32) ap)]\n\
              (va-end ap)\n\
              (add.wrap a (unsafe {:ignore :spatial, :safety \"test\"} (deref p))))))\n\
        (defn call_va [p (ptr i32)] i32 (sum_va (the i32 2) (the i32 42) p))\n";
    let ch = emitted(&["rv32emc_xcheriot"], source);
    assert!(!ch.contains("not emitted"), "{ch}");
    let ch_sum = function(&ch, "sum_va");
    assert!(
        ch_sum.iter().any(|l| l.starts_with("(csetaddr ")),
        "{ch_sum:#?}"
    );
    assert!(ch_sum.iter().any(|l| l.starts_with("(lc ")), "{ch_sum:#?}");
    let ch_call = function(&ch, "call_va");
    assert!(
        ch_call
            .iter()
            .any(|l| l.starts_with("(sc ") && l.ends_with("(mem sp 8))")),
        "{ch_call:#?}"
    );

    let y = emitted(&["rv64imacy"], source);
    assert!(!y.contains("not emitted"), "{y}");
    let y_sum = function(&y, "sum_va");
    assert!(
        y_sum.iter().any(|l| l.starts_with("(yaddrw ")),
        "{y_sum:#?}"
    );
    assert!(y_sum.iter().any(|l| l.starts_with("(ly ")), "{y_sum:#?}");
    let y_call = function(&y, "call_va");
    assert!(
        y_call
            .iter()
            .any(|l| l.starts_with("(sy ") && l.ends_with("(mem sp 16))")),
        "{y_call:#?}"
    );
}

#[test]
fn public_always_inline_and_address_taken_private_inline_are_emitted() {
    let source = "(ns m {:language :c})\n\
        (defn keep_public {:inline :always} [x i32] i32 (add.wrap x (the i32 1)))\n\
        (defn helper {:private true, :inline :always} [x i32] i32 (add.wrap x (the i32 2)))\n\
        (defn take_helper [] (ptr (fn [i32] i32)) helper)\n";
    let out = emitted(&["rv64imac"], source);
    assert!(!out.contains("not emitted"), "{out}");
    assert!(
        !function(&out, "keep_public").is_empty(),
        "expected non-private :inline :always function to be emitted:\n{out}"
    );
    assert!(
        !function(&out, "helper").is_empty(),
        "expected address-taken private :inline :always function inside attr-less defn to be emitted:\n{out}"
    );
}

#[test]
fn constant_let_and_flat_tagbody_bool_prune_dead_branches() {
    let source = "(ns m)\n\
        (extern dead_let [x i32] i32)\n\
        (extern dead_flag [x i32] i32)\n\
        (defn test_let [] i32\n\
          (if (let [c (the i32 0)] (ne c (the i32 0)))\n\
            (dead_let (the i32 1))\n\
            (the i32 7)))\n\
        (defn test_tagbody [] i32\n\
          (let [^:mut flag (the bool (uninit bool))]\n\
            (tagbody\n\
              (set! flag false)\n\
              (if flag (return (dead_flag (the i32 2))) (return (the i32 9))))))\n";
    let out = emitted(&["rv64imac"], source);
    assert!(!out.contains("not emitted"), "{out}");
    assert!(
        !out.contains("dead_let"),
        "expected dead branch behind constant let to be pruned:\n{out}"
    );
    assert!(
        !out.contains("dead_flag"),
        "expected dead branch behind constant tagbody bool to be pruned:\n{out}"
    );
    let global_guard = "(ns m)\n\
        (def ^{:private true} guard i32 (the i32 0))\n\
        (extern init_once [] unit)\n\
        (defn check_guard [] i32\n\
          (if (eq guard (the i32 0)) (begin (set! guard (the i32 1)) (init_once)))\n\
          guard)\n";
    let g_out = emitted(&["rv64imac"], global_guard);
    assert!(!g_out.contains("not emitted"), "{g_out}");
    assert!(
        g_out.contains("init_once"),
        "mutable global guard must NOT be folded away as a constant local:\n{g_out}"
    );
}

#[test]
fn addr_of_one_past_end_array_element_does_not_trap() {
    let source = "(ns m)\n\
        (def arr (array i32 2) (make (array i32 2) (the i32 10) (the i32 20)))\n\
        (defn end_const [] (ptr i32) (addr-of (index arr (the usize 2))))\n\
        (defn end_dyn [i usize] (ptr i32) (addr-of (index arr i)))\n\
        (defn load_dyn [i usize] i32 (index arr i))\n";
    let out = emitted(&["rv64imac"], source);
    assert!(!out.contains("not emitted"), "{out}");
    let ec = function(&out, "end_const");
    assert!(
        !ec.iter().any(|l| l.contains("trap.1")),
        "expected constant one-past-end addr-of not to trap:\n{ec:#?}"
    );
    let ed = function(&out, "end_dyn");
    assert!(
        ed.iter().any(|l| l.starts_with("(bltu ")),
        "expected dynamic addr-of index to allow one-past-end via bltu:\n{ed:#?}"
    );
    let ld = function(&out, "load_dyn");
    assert!(
        ld.iter().any(|l| l.starts_with("(bgeu ")),
        "expected dynamic array load to reject one-past-end via bgeu:\n{ld:#?}"
    );
}

#[test]
fn cheriot_private_helper_before_libcall_uses_libcall_import_for_udivdi3() {
    let source = "(ns m)\n\
        (defn helper {:private true, :inline :never} [a u64, b u64] u64 (div.trap a b))\n\
        (defn entry {:compartment \"libcalls\", :libcall true} [a u64, b u64] u64 (helper a b))\n";
    let out = emitted(&["rv32emc_xcheriot"], source);
    assert!(!out.contains("not emitted"), "{out}");
    let h = function(&out, "helper");
    assert!(
        h.iter()
            .any(|l| l.contains("__library_import_libcalls___udivdi3")),
        "expected private helper before libcall entry to call __udivdi3 via libcall import:\n{h:#?}"
    );
    assert!(
        !h.iter().any(|l| l.contains("%call_plt __udivdi3")),
        "private helper in CHERIoT library must not emit direct %call_plt __udivdi3:\n{h:#?}"
    );
}

#[test]
fn f128_large_exponent_literals_emit_in_code_and_globals() {
    let source = "(ns m)\n\
        (def g_big f128 1.0e+4900)\n\
        (def g_small f128 1.0e-4900)\n\
        (defn ret_big [] f128 (the f128 1.0e+4900))\n";
    let out = emitted(&["rv64imafdcy_zicsr_zifencei"], source);
    assert!(!out.contains("not emitted"), "{out}");
    assert!(out.contains("(label g_big)"), "{out}");
    assert!(out.contains("(label g_small)"), "{out}");
    assert!(out.contains("(label ret_big)"), "{out}");
}

#[test]
fn large_record_global_with_nested_const_emits_cleanly() {
    let source = "(ns m)\n\
        (record Inner [buf (array u8 24576), len u64])\n\
        (record Outer [a Inner, b Inner, c Inner, tag u16])\n\
        (def ^:const INNER_ZERO Inner (make Inner {:buf (make (array u8 24576)), :len 0}))\n\
        (def ^:const OUTER_NONZERO Outer (make Outer {:a INNER_ZERO, :b INNER_ZERO, :c INNER_ZERO, :tag 65535}))\n\
        (def ^:const OUTER_ZERO Outer (make Outer {:a INNER_ZERO, :b INNER_ZERO, :c INNER_ZERO, :tag 0}))\n";
    let out = emitted(&["rv64imafdcy_zicsr_zifencei"], source);
    assert!(!out.contains("not emitted"), "{out}");
    assert!(out.contains("(label OUTER_NONZERO)"), "{out}");
    assert!(out.contains("(label OUTER_ZERO)"), "{out}");
}
