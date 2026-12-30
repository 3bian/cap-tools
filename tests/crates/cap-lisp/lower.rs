// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap_lisp, root};

pub fn target_of(isa: &str, flavour: &str) -> String {
    match flavour {
        "y" => format!("{isa}y"),
        "cheriot" => format!("{isa}_xcheriot"),
        "soft-y" | "soft-cheriot" => format!("{isa}-softcaps"),
        _ => isa.to_string(),
    }
}

fn lower(target: &str, source: &str) -> crate::Run {
    lower_with(&[target], source)
}

pub fn lower_with(target: &[&str], source: &str) -> crate::Run {
    let mut args = vec!["check", "--target"];
    args.extend_from_slice(target);
    let checked = cap_lisp(&args, source);
    assert_eq!(checked.status, 0, "{}", checked.stderr);
    args[0] = "lower";
    cap_lisp(&args, &checked.stdout)
}

fn function<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let start = format!("(function {name} ");
    let mut lines = text.lines().skip_while(|l| !l.starts_with(&start));
    let mut out = Vec::new();
    for line in lines.by_ref() {
        out.push(line);
        if line.starts_with("(end-function") {
            break;
        }
    }
    assert!(!out.is_empty(), "no function {name}");
    out
}

fn position(lines: &[&str], needle: &str) -> usize {
    lines
        .iter()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("no line with {needle:?} in {lines:#?}"))
}

fn has_li(lines: &[&str], value: &str) -> bool {
    let suffix = format!(" {value})");
    lines
        .iter()
        .any(|l| l.starts_with("(li ") && l.ends_with(&suffix))
}

fn has_addr(lines: &[&str], target: &str) -> bool {
    let suffix = format!(" {target})");
    lines
        .iter()
        .any(|l| l.starts_with("(addr ") && l.ends_with(&suffix))
}

fn golden(target: &str) -> String {
    let path = root().join(format!("tests/crates/cap-lisp/data/lower/{target}.lisp"));
    let source = std::fs::read_to_string(&path).unwrap();
    let r = lower(target, &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    crate::bless(&path.with_extension("lowered"), &r.stdout);
    let expected = std::fs::read_to_string(path.with_extension("lowered")).unwrap();
    assert_eq!(
        r.stdout,
        expected,
        "{} differs from its .lowered golden",
        path.display()
    );
    r.stdout
}

const TARGETS: [&str; 2] = ["rv64imac", "rv32imac"];

#[test]
fn every_golden_lowering_matches() {
    for target in TARGETS {
        let text = golden(target);
        assert!(text.starts_with("(ns scenarios {:stage :lowered})\n"));
    }
}

#[test]
fn plus_on_u8_checks_for_overflow_and_traps_t05() {
    for target in TARGETS {
        let text = golden(target);
        let f = function(&text, "overflow");
        let add = position(&f, "(add a2 a0 a1)");
        let check = position(&f, "(bne a0 zero .Loverflow.T05)");
        let ret = position(&f, "(return a2)");
        assert!(add < check && check < ret, "{f:#?}");
        let block = position(&f, "(label .Loverflow.T05)");
        assert_eq!(f[block + 1], "(addi t0 zero 5)");
        assert_eq!(f[block + 2], "(ebreak)");
    }
}

#[test]
fn add_wrap_keeps_the_low_bits_without_a_check() {
    for target in TARGETS {
        let text = golden(target);
        let f = function(&text, "wrapping");
        assert!(
            f.iter()
                .any(|l| l.starts_with("(andi ") && l.ends_with(" 255)")),
            "{f:#?}"
        );
        assert!(!f.iter().any(|l| l.contains(".T05")), "{f:#?}");
    }
}

#[test]
fn div_checks_the_divisor_before_dividing() {
    for target in TARGETS {
        let text = golden(target);
        let f = function(&text, "quotient");
        let zero = f
            .iter()
            .position(|l| l.starts_with("(beq ") && l.ends_with(" zero .Lquotient.T06)"))
            .unwrap_or_else(|| panic!("no T06 check in {f:#?}"));
        let div = f
            .iter()
            .position(|l| l.starts_with("(div"))
            .unwrap_or_else(|| panic!("no div in {f:#?}"));
        assert!(zero < div, "{f:#?}");
        assert!(f.contains(&"(addi t0 zero 6)"));
        let g = function(&text, "checked-quotient");
        assert!(has_li(&g, "-2147483648"), "{g:#?}");
        assert!(
            g.iter()
                .any(|l| l.starts_with("(beq ") && l.ends_with(" .Lchecked-quotient.T05)")),
            "{g:#?}"
        );
    }
}

#[test]
fn arguments_are_evaluated_left_to_right() {
    for target in TARGETS {
        let text = golden(target);
        let f = function(&text, "order");
        assert!(
            position(&f, "(call f ") < position(&f, "(call g "),
            "{f:#?}"
        );
        let s = function(&text, "spec-order");
        let g = position(&s, "(call g ");
        let h = position(&s, "(call h ");
        let consume = position(&s, "(call consume [(int s1) (int a1)]");
        assert!(g < h && h < consume, "{s:#?}");
    }
}

#[test]
fn unreachable_is_t07_and_a_float_out_of_range_is_t05() {
    for target in TARGETS {
        let text = golden(target);
        let f = function(&text, "nowhere");
        assert_eq!(f[2], "(jal zero .Lnowhere.T07)");
        assert!(f.contains(&"(addi t0 zero 7)"));
        let g = function(&text, "convert");
        assert!(g.contains(&"(addi t0 zero 5)"), "{g:#?}");
        assert!(!text.contains(".T10)"), "{target}");
        let checks = g
            .iter()
            .filter(|l| l.starts_with("(b") && l.ends_with(" .Lconvert.T05)"));
        assert_eq!(checks.count(), 2, "{g:#?}");
    }
}

#[test]
fn lower_reads_only_checked_lisp() {
    let r = cap_lisp(&["lower", "--target", "rv64imac"], "(ns m)\n");
    assert_eq!(r.codes(), ["E008"], "{}", r.stderr);
    assert_eq!(r.status, 1);
}

#[test]
fn a_value_holding_capabilities_is_copied_by_reference() {
    let source = "(ns m)\n(defn v [s (slice u8)] (slice u8) s)\n";
    let r = lower_with(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "v");
    assert!(
        f.contains(&"(param s 16 8 pair)") && f.contains(&"(result pair 16)"),
        "{f:#?}"
    );
    let r = lower_with(&["rv64imac-softcaps"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "v");
    assert!(f.contains(&"(result ref 32)"), "{f:#?}");
    assert!(
        f.iter()
            .any(|l| l.starts_with("(sd ") && l.contains("(mem ") && l.ends_with(" 24))")),
        "{f:#?}"
    );
    let r = lower_with(&["rv64imacy"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "v");
    assert!(
        f.contains(&"(param s 32 16 (flat (cap 0 16) (cap 16 16)))")
            && f.contains(&"(result (flat (cap 16) (cap 16)) 32)"),
        "{f:#?}"
    );
    assert!(
        f.iter()
            .any(|l| l.starts_with("(ly ") && l.contains("(mem ") && l.ends_with(" 0))"))
            && f.iter()
                .any(|l| l.starts_with("(ly ") && l.contains("(mem ") && l.ends_with(" 16))")),
        "{f:#?}"
    );
    assert!(
        !f.iter()
            .any(|l| l.starts_with("(ld ") || l.starts_with("(sd ")),
        "{f:#?}"
    );
}

#[test]
fn i128_on_rv32_is_kept_in_memory_and_worked_on_by_helpers() {
    let source = "(ns m)\n(defn v [x i128, y i128] i128 (add.trap x y))\n";
    let r = lower("rv32imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "v");
    assert!(
        f.iter()
            .any(|l| l.starts_with("(param result ") && l.ends_with(" int)")),
        "{f:#?}"
    );
    assert!(f.contains(&"(result ref 16)"), "{f:#?}");
    let call = position(&f, "(call __cap_add_trap_i128 [(int ");
    let check = position(&f, ".Lv.T05)");
    assert!(call < check, "{f:#?}");
    let r = lower("rv64imac", source);
    assert!(!r.stdout.contains("__cap_add_trap"), "{}", r.stdout);
}

#[test]
fn decimal_literals_are_rounded_to_nearest_even() {
    let source = "(ns m)\n(defn a [] f64 0.1)\n(defn b [] f32 0.1)\n(defn c [] f32 -0.0)\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let lines: Vec<&str> = r.stdout.lines().collect();
    assert!(has_li(&lines, "4591870180066957722"), "{}", r.stdout);
    assert!(has_li(&lines, "1036831949"), "{}", r.stdout);
    assert!(has_li(&lines, "-2147483648"), "{}", r.stdout);
    let r = lower("rv32imac", "(ns m)\n(defn a [] f64 0.1)\n");
    let a = function(&r.stdout, "a");
    let lo = a
        .iter()
        .position(|l| l.starts_with("(li ") && l.ends_with(" -1717986918)"))
        .unwrap_or_else(|| panic!("{}", r.stdout));
    assert!(
        a[lo + 1].starts_with("(li ") && a[lo + 1].ends_with(" 1069128089)"),
        "{}",
        r.stdout
    );
}

#[test]
fn a_decimal_too_large_for_its_float_is_e005() {
    let r = lower("rv64imac", "(ns m)\n(defn a [] f32 1e39)\n");
    assert_eq!(r.codes(), ["E005"], "{}", r.stderr);
    let r = lower("rv64imac", "(ns m)\n(defn a [] f64 1e39)\n");
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn fields_and_elements_are_read_at_their_offsets() {
    let source = "(ns m)\n(record p {:repr :c} [x u8, y u32])\n\
                  (defn y [v p] u32 (field v y))\n\
                  (defn e [a (array u16 4), i u32] u16 (index a i))\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let y = function(&r.stdout, "y");
    assert!(
        y.iter()
            .any(|l| l.starts_with("(lw ") && l.contains("(mem ") && l.ends_with(" 4))")),
        "{y:#?}"
    );
    let e = function(&r.stdout, "e");
    let check = position(&e, "(bgeu ");
    assert!(e[check].ends_with(".Le.T01)"), "{e:#?}");
    assert!(position(&e, "(slli ") > check, "{e:#?}");
}

#[test]
fn a_record_wider_than_two_registers_is_passed_by_reference() {
    let source = "(ns m)\n(record r {:repr :c} [a u64, b u64, c u64])\n\
                  (defn id [v r] r v)\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "id");
    assert_eq!(f[1], "(param result 0 0 int)", "{f:#?}");
    assert_eq!(f[2], "(param v 0 0 int)", "{f:#?}");
    assert!(f.contains(&"(slot v.2 24 8)"), "{f:#?}");
    assert!(f.contains(&"(return)"), "{f:#?}");
}

#[test]
fn globals_and_functions_are_reached_by_address() {
    let source = "(ns m)\n(def n u32 (the u32 5))\n(declare f [] u32)\n\
                  (defn g [] u32 (begin (set! n (the u32 6)) n))\n\
                  (defn h [] (fn [] u32) f)\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(global n {} 4 4 5)"), "{}", r.stdout);
    let g = function(&r.stdout, "g");
    assert!(has_addr(&g, "(global n)"), "{g:#?}");
    let h = function(&r.stdout, "h");
    assert!(has_addr(&h, "(function f)"), "{h:#?}");
}

#[test]
fn a_switch_on_a_register_pair_compares_both_halves() {
    let source = "(ns m)\n(defn s [x u64] u32 (switch x (case 4294967296 (return (the u32 2))) (default (return (the u32 3)))))\n";
    let r = lower("rv32imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "s");
    let high = position(&f, "(bne a1 ");
    let low = position(&f, "(beq a0 ");
    assert!(high < low, "{f:#?}");
}

#[test]
fn a_value_twice_xlen_wide_is_a_register_pair() {
    let source = "(ns m)\n(defn v [x i64, y i64] i64 (add.wrap x y))\n";
    let r = lower("rv32imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "v");
    assert!(f.contains(&"(param x 8 8 pair)"), "{f:#?}");
    assert!(
        f.iter()
            .any(|l| l.starts_with("(lw ") && l.ends_with(" (slot x 4))")),
        "{f:#?}"
    );
    assert!(f.contains(&"(add %1 a0 a2)"), "{f:#?}");
    assert!(f.contains(&"(sltu a2 %1 a0)"), "{f:#?}");
    assert!(f.contains(&"(return %1 %2)"), "{f:#?}");
    let r = lower("rv64imac", source);
    let f = function(&r.stdout, "v");
    assert!(f.iter().any(|l| l.starts_with("(add ")), "{}", r.stdout);
    assert!(!f.iter().any(|l| l.starts_with("(sltu ")), "{}", r.stdout);
}

#[test]
fn literals_compared_are_xlen_wide_numbers() {
    let source = "(ns m)\n(defn t [] bool (lt 300 5))\n";
    let r = lower("rv64imac", source);
    assert!(has_li(&function(&r.stdout, "t"), "300"), "{}", r.stdout);
}

#[test]
fn a_constant_is_written_where_it_is_used() {
    let source =
        "(ns m)\n(def ^:const limit u16 (the u16 300))\n(defn t [a u16] bool (lt a limit))\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(has_li(&function(&r.stdout, "t"), "300"), "{}", r.stdout);
    assert!(!r.stdout.contains("^:const"), "{}", r.stdout);
}

#[test]
fn checked_arithmetic_is_not_in_the_language() {
    for op in ["add.checked", "sub.checked", "mul.checked"] {
        let source = format!("(ns m)\n(defn t [a u8, b u8] u8 ({op} a b))\n");
        let r = cap_lisp(&["check", "--target", "rv64imac"], &source);
        assert_eq!(r.codes(), ["E003"], "{}", r.stderr);
    }
    let r = lower(
        "rv64imac",
        "(ns m)\n(defn t [a u8, b u8] u8 (add.sat a b))\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn the_removed_operators_name_the_new() {
    let ordering = "signed or unsigned as the operands' type is";
    let cases = [
        ("(lt.s a b)", "`lt.s` is now (lt a b)"),
        ("(lt.u a b)", "`lt.u` is now (lt a b)"),
        ("(le.s a b)", "`le.s` is now (le a b)"),
        ("(le.u a b)", "`le.u` is now (le a b)"),
        ("(gt.s a b)", "`gt.s` is now (gt a b)"),
        ("(gt.u a b)", "`gt.u` is now (gt a b)"),
        ("(ge.s a b)", "`ge.s` is now (ge a b)"),
        ("(ge.u a b)", "`ge.u` is now (ge a b)"),
        ("(cast.zext u16 a)", "`cast.zext` is now (cast T e)"),
        ("(cast.sext u16 a)", "`cast.sext` is now (cast T e)"),
        ("(cast.trunc u16 a)", "`cast.trunc` is now (cast T e)"),
        ("(+ a b)", "`+` is now (add.trap a b)"),
        ("(- a b)", "`-` is now (sub.trap a b)"),
        ("(* a b)", "`*` is now (mul.trap a b)"),
    ];
    for (form, now) in cases {
        let source = format!("(ns m)\n(defn t [a u8, b u8] unit (begin {form} unit))\n");
        let r = cap_lisp(&["check", "--target", "rv64imac"], &source);
        assert_eq!(r.codes(), ["E002"], "{form}: {}", r.stderr);
        assert!(r.stderr.contains(now), "{form}: {}", r.stderr);
        if form.starts_with("(l") || form.starts_with("(g") {
            assert!(r.stderr.contains(ordering), "{form}: {}", r.stderr);
        }
    }
    let source = "(ns m)\n(defn t [p (ptr (atom u32))] u32 (swap! p + 1))\n";
    let r = cap_lisp(&["check", "--target", "rv64imac"], source);
    assert_eq!(r.codes(), ["E002"], "{}", r.stderr);
    assert!(
        r.stderr.contains("`+` is now (add.trap a b)"),
        "{}",
        r.stderr
    );
}

#[test]
fn comparisons_take_their_signedness_from_the_type() {
    let source = "(ns m)\n\
        (defn s8 [x i8, y i8] bool (lt x y))\n\
        (defn u8 [x u8, y u8] bool (lt x y))\n\
        (defn u32 [x u32, y u32] bool (gt x y))\n\
        (defn c [x char32, y char32] bool (lt x y))\n\
        (defn ws [x i64, y i64] bool (ge x y))\n\
        (defn wu [x u64, y u64] bool (ge x y))\n\
        (defn qs [x i128, y i128] bool (le x y))\n\
        (defn qu [x u128, y u128] bool (le x y))\n\
        (defn f [x f32, y f32] bool (lt x y))\n\
        (defn lit [] bool (lt -1 1))\n";
    let r = lower("rv32imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = &r.stdout;
    assert!(function(out, "s8").contains(&"(slt a2 a0 a1)"), "{out}");
    assert!(function(out, "u8").contains(&"(sltu a1 a2 a0)"), "{out}");
    assert!(function(out, "u32").contains(&"(sltu a1 a0 a2)"), "{out}");
    assert!(function(out, "c").contains(&"(sltu a1 a2 a0)"), "{out}");
    assert!(function(out, "ws").contains(&"(slt a4 a1 a3)"), "{out}");
    assert!(function(out, "wu").contains(&"(sltu a4 a1 a3)"), "{out}");
    assert!(
        function(out, "qs")
            .iter()
            .any(|l| l.contains("__cap_cmp_i128")),
        "{out}"
    );
    assert!(
        function(out, "qu")
            .iter()
            .any(|l| l.contains("__cap_cmp_u128")),
        "{out}"
    );
    assert!(
        function(out, "f").iter().any(|l| l.contains("__ltsf2")),
        "{out}"
    );
    assert!(
        function(out, "lit").iter().any(|l| l.starts_with("(slt ")),
        "{out}"
    );
}

#[test]
fn one_cast_extends_by_the_source_sign_and_truncates() {
    let source = "(ns m)\n\
        (defn zx [x u32] u64 (cast u64 x))\n\
        (defn sx [x i32] u64 (cast u64 x))\n\
        (defn nr [x u64] u8 (cast u8 x))\n\
        (defn nw [x i64] u32 (cast u32 x))\n\
        (defn bs [x i8] u8 (cast u8 x))\n\
        (defn ws [x i8] u128 (cast u128 x))\n\
        (defn wz [x u32] i128 (cast i128 x))\n\
        (defn wn [x i128] i16 (cast i16 x))\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = &r.stdout;
    let zx = function(out, "zx");
    assert!(
        zx.iter()
            .any(|l| l.starts_with("(slli ") && l.ends_with(" 32)")),
        "{zx:#?}"
    );
    assert!(
        zx.iter()
            .any(|l| l.starts_with("(srli ") && l.ends_with(" 32)")),
        "{zx:#?}"
    );
    let sx = function(out, "sx");
    assert!(!sx.iter().any(|l| l.contains("srli")), "{sx:#?}");
    assert!(
        function(out, "nr")
            .iter()
            .any(|l| l.starts_with("(andi ") && l.ends_with(" 255)")),
        "{out}"
    );
    assert!(
        function(out, "nw")
            .iter()
            .any(|l| l.starts_with("(addiw ") && l.ends_with(" 0)")),
        "{out}"
    );
    assert!(
        function(out, "bs")
            .iter()
            .any(|l| l.starts_with("(andi ") && l.ends_with(" 255)")),
        "{out}"
    );
    let ws = function(out, "ws");
    assert!(ws.iter().any(|l| l.starts_with("(srai ")), "{ws:#?}");
    let wz = function(out, "wz");
    assert!(wz.iter().any(|l| l.ends_with(" zero 0)")), "{wz:#?}");
    assert!(
        wz.iter()
            .any(|l| l.starts_with("(slli ") && l.ends_with(" 32)")),
        "{wz:#?}"
    );
    let wn = function(out, "wn");
    assert!(wn.iter().any(|l| l.starts_with("(srai ")), "{wn:#?}");
    let r = lower("rv32imac", "(ns m)\n(defn q [x i8] u128 (cast u128 x))\n");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let q = function(&r.stdout, "q");
    assert!(
        q.iter()
            .any(|l| l.starts_with("(srai ") && l.ends_with(" 31)")),
        "{q:#?}"
    );
    for (form, codes) in [
        ("(cast i32 x)", vec![]),
        ("(cast f64 (the i32 1))", vec![]),
        ("(cast.trap u8 x)", vec![]),
        ("(cast.trap u8 (the i32 1))", vec![]),
        ("(cast.trap f64 x)", vec!["E005"]),
        ("(cast f32 (the (ptr u8) p))", vec!["E005"]),
    ] {
        let source = format!("(ns m)\n(defn t [x f32, p (ptr u8)] unit (begin {form} unit))\n");
        let r = cap_lisp(&["check", "--target", "rv64imac"], &source);
        assert_eq!(r.codes(), codes, "{form}: {}", r.stderr);
    }
    for (old, new) in [
        ("cast.i2f f64 (the i32 1)", "`cast`"),
        ("cast.f2i.sat i32 x", "`cast`"),
        ("cast.f2i.trap i32 x", "`cast.trap`"),
    ] {
        let source = format!("(ns m)\n(defn t [x f32] unit (begin ({old}) unit))\n");
        let r = cap_lisp(&["check", "--target", "rv64imac"], &source);
        assert!(
            r.codes().contains(&"E002".to_string()),
            "{old}: {}",
            r.stderr
        );
        assert!(
            r.stderr.contains(&format!("is written {new} now")),
            "{old}: {}",
            r.stderr
        );
    }
}

#[test]
fn casts_between_integers_and_floats_lower_on_each_quadrant() {
    let source = "(ns m)\n\
        (defn c-ii [x i32] i8 (cast i8 x))\n\
        (defn c-iit [x i32] i8 (cast.trap i8 x))\n\
        (defn c-uit [x u32] i32 (cast.trap i32 x))\n\
        (defn c-if [x i32] f64 (cast f64 x))\n\
        (defn c-fi [x f64] i32 (cast i32 x))\n\
        (defn c-fit [x f64] i32 (cast.trap i32 x))\n\
        (defn c-ff [x f64] f32 (cast f32 x))\n\
        (defn c-qt [x i128] u8 (cast.trap u8 x))\n";
    for target in ["rv64imac", "rv64imafdc", "rv32imac"] {
        let r = lower_with(&[target], source);
        assert_eq!(r.status, 0, "{target}: {}", r.stderr);
        let f = function(&r.stdout, "c-if");
        assert!(
            f.iter()
                .any(|l| l.contains("__floatsidf") || l.starts_with("(fcvt.d.w ")),
            "{target}: {f:#?}"
        );
        let f = function(&r.stdout, "c-fi");
        assert!(
            !f.iter().any(|l| l.contains(".T05") || l.contains(".T10")),
            "{target}: {f:#?}"
        );
        for name in ["c-iit", "c-uit", "c-fit", "c-qt"] {
            let f = function(&r.stdout, name);
            assert!(
                f.iter().any(|l| l.ends_with(".T05)")),
                "{target} {name}: {f:#?}"
            );
            assert!(
                !f.iter().any(|l| l.contains(".T10")),
                "{target} {name}: {f:#?}"
            );
        }
        let f = function(&r.stdout, "c-ii");
        assert!(!f.iter().any(|l| l.contains(".T05")), "{target}: {f:#?}");
    }
}

#[test]
fn a_local_name_over_64_bytes_is_r010() {
    let name = "n".repeat(64);
    let source = format!("(ns m)\n(defn g [{name} u8] u8 {name})\n");
    let r = cap_lisp(&["check", "--target", "rv64imac"], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let name = "n".repeat(65);
    let source = format!("(ns m)\n(defn g [{name} u8] u8 {name})\n");
    let r = cap_lisp(&["check", "--target", "rv64imac"], &source);
    assert_eq!(r.codes(), ["R010", "E003"], "{}", r.stderr);
}

#[test]
fn type_forms_with_layout_attributes_lower_cleanly() {
    let dir = root().join("tests/crates/cap-lisp/data/layout");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("checked") {
            continue;
        }
        let source = std::fs::read_to_string(path.with_extension("lisp")).unwrap();
        let flags: Vec<&str> = source
            .lines()
            .next()
            .unwrap()
            .trim_start_matches(";; ")
            .split_whitespace()
            .collect();
        let mut args = vec!["lower"];
        args.extend_from_slice(&flags);
        let checked = std::fs::read_to_string(&path).unwrap();
        let r = cap_lisp(&args, &checked);
        assert_eq!(r.status, 0, "{}: {}", path.display(), r.stderr);
        assert!(r.stderr.is_empty(), "{}: {}", path.display(), r.stderr);
    }
}

#[test]
fn mul_uses_m_when_present_and_a_helper_otherwise() {
    let source = "(ns m)\n(defn p [x i64, y i64] i64 (mul.wrap x y))\n";
    let r = lower("rv64imac", source);
    assert!(
        function(&r.stdout, "p")
            .iter()
            .any(|l| l.starts_with("(mul ")),
        "{}",
        r.stdout
    );
    let r = lower("rv64iac", source);
    assert!(
        function(&r.stdout, "p")
            .iter()
            .any(|l| l.starts_with("(call __muldi3 [(int ") && l.matches("(int ").count() == 3),
        "{}",
        r.stdout
    );
}

#[test]
fn every_slot_name_in_a_function_is_different() {
    let source = "(ns m)\n(defn f [x u32] u32 (let [x (the u32 (the u32 1)), x.2 (the u32 (the u32 2))] (add.wrap x x.2)))\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let slots: Vec<&str> = r
        .stdout
        .lines()
        .filter(|l| l.starts_with("(slot ") || l.starts_with("(param "))
        .map(|l| l.split(' ').nth(1).unwrap())
        .collect();
    let mut unique = slots.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), slots.len(), "{slots:?}");
}

#[test]
fn a_function_needing_too_many_slots_is_r010() {
    let mut body = String::new();
    for _ in 0..1100 {
        body.push_str("(set! x (add.wrap x (the i128 1))) ");
    }
    let source = format!("(ns m)\n(defn f [x i128] i128 (begin {body} x))\n");
    let r = lower("rv32imac", &source);
    assert_eq!(r.codes(), ["R010"], "{}", r.stderr);
}

#[test]
fn a_shift_amount_of_another_width_is_checked_whole() {
    let source = "(ns m)\n(defn s [x u32, y u64] u32 (shl.trap x y))\n";
    let r = lower("rv32imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "s");
    assert!(
        f.iter()
            .any(|l| l.starts_with("(bne ") && l.ends_with(" zero .Ls.T05)")),
        "{f:#?}"
    );
    let source = "(ns m)\n(defn s [x u64, y u8] u64 (shl.mask x y))\n";
    let r = lower("rv32imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn foreign_names_link_as_the_part_after_the_slash() {
    let source = "(ns m)\n\
        (extern c/index [s (ptr u8), c i32] (ptr u8))\n\
        (defn rust/T.m [p (ptr u8)] (ptr u8) (c/index p (the i32 98)))\n\
        (defn g [p (ptr u8)] (ptr u8) (rust/T.m p))\n\
        (def c/count u32 (the u32 5))\n\
        (defn n [] u32 c/count)\n\
        (defn h [a (array u8 4)] u8 (index a 1))\n";
    let facts = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("foreign-names.facts");
    let r = cap_lisp(
        &["--target", "rv64imac", "--facts", facts.to_str().unwrap()],
        source,
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = &r.stdout;
    for line in [
        "(auipc ra (%call_plt index))",
        "(label T.m)",
        "(.globl T.m)",
        "(auipc ra (%call_plt T.m))",
        "(label count)",
        "(auipc a0 (%pcrel_hi count))",
    ] {
        assert!(out.lines().any(|l| l == line), "{line}: {out}");
    }
    assert!(!out.contains('/'), "{out}");
    let lowered = lower("rv64imac", source);
    let h = function(&lowered.stdout, "h");
    assert!(
        h.iter()
            .any(|l| l.starts_with("(lbu ") && l.contains("(mem ") && l.ends_with(" 1))"))
            && !h.iter().any(|l| l.contains("(call ")),
        "{h:#?}"
    );
    let f = std::fs::read_to_string(&facts).unwrap();
    assert!(
        f.contains("(facts calls [0 \"rust/T.m\" \"c/index\""),
        "{f}"
    );
    assert!(f.contains("(facts calls [0 \"g\" \"rust/T.m\""), "{f}");
    assert!(f.contains("\"c/count\" global"), "{f}");
}

#[test]
fn slices_count_and_subslice_are_bounds_checked() {
    let source = "(ns m)\n\
        (defn c [s (lease read (slice u32))] usize (count s))\n\
        (defn sub [s (slice u32), a usize, b usize] (slice u32) (subslice s a b))\n\
        (defn at [s (lease read (slice u16)), k usize] u16 (index s k))\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let sub = function(&r.stdout, "sub");
    assert!(sub.contains(&"(bltu a2 a3 .Lsub.T01)"), "{sub:#?}");
    assert!(sub.contains(&"(bltu a3 a0 .Lsub.T01)"), "{sub:#?}");
    assert!(sub.contains(&"(slli a2 a0 2)"), "{sub:#?}");
    assert!(sub.contains(&"(sub a1 a3 a0)"), "{sub:#?}");
    let at = function(&r.stdout, "at");
    assert!(at.iter().any(|l| l.starts_with("(bgeu ")), "{at:#?}");
    assert!(at.iter().any(|l| l.starts_with("(lhu ")), "{at:#?}");
    let c = function(&r.stdout, "c");
    assert!(
        c.iter()
            .any(|l| l.starts_with("(ld ") && l.contains("(mem ") && l.ends_with(" 8))")),
        "{c:#?}"
    );
    for (form, code) in [
        ("(count x)", "E005"),
        ("(subslice x 1)", "E005"),
        ("(count)", "E002"),
        ("(subslice s)", "E002"),
        ("(subslice s 1 2 3)", "E002"),
    ] {
        let source = format!("(ns m)\n(defn t [x u32, s (slice u8)] unit (begin {form} unit))\n");
        let r = cap_lisp(&["check", "--target", "rv64imac"], &source);
        assert_eq!(r.codes(), [code], "{form}: {}", r.stderr);
    }
    let r = lower_with(&["rv64imac-softcaps"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("__cap_soft_narrow_round"), "{}", r.stdout);
}

#[test]
fn variants_results_tags_and_question_mark() {
    let source = "(ns m)\n\
        (variant Shape [Empty [], Circle [r u32], Rect [w u32, h u32]])\n\
        (defn area [s Shape] u32\n\
          (switch (tag s) (case :Empty 0) (case :Circle (field s Circle.r))\n\
            (case :Rect (mul.wrap (field s Rect.w) (field s Rect.h)))))\n\
        (defn mk [w u32] Shape (make Shape [:Rect {:w w, :h 2}]))\n\
        (defn is [s (lease read Shape)] bool (eq (tag (deref s)) :Rect))\n\
        (defn half [x u32] (result u32 u8)\n\
          (if (eq x 0) (make (result u32 u8) [:err 1]) (make (result u32 u8) [:ok (div x 2)])))\n\
        (defn q [x u32] (result u32 u8) (make (result u32 u8) [:ok (? (half x))]))\n\
        (defn o [x (option u32)] (option u32) (make (option u32) (? x)))\n\
        (defn t [s Shape] u32 (let [t (tag s)] (switch t (case :Rect 1) (default 0))))\n\
        (defn b [x u32] u32 (loop (switch x (case 1 (break)) (default 5))))\n\
        (defn d [x u8] u32 (switch x (case 1 (return 5))))\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let area = function(&r.stdout, "area");
    assert!(
        area.iter()
            .any(|l| l.starts_with("(bne ") && l.ends_with(".Larea.T11)")),
        "{area:#?}"
    );
    assert!(area.contains(&"(jal zero .Larea.T07)"), "{area:#?}");
    assert!(
        area.iter()
            .any(|l| l.starts_with("(return ") && *l != "(return)"),
        "{area:#?}"
    );
    let mk = function(&r.stdout, "mk");
    assert!(
        mk.iter()
            .any(|l| l.starts_with("(sb ") && l.contains("(mem ") && l.ends_with(" 0))")),
        "{mk:#?}"
    );
    let is = function(&r.stdout, "is");
    assert!(is.iter().any(|l| l.starts_with("(lbu ")), "{is:#?}");
    for name in ["q", "o"] {
        let f = function(&r.stdout, name);
        assert_eq!(
            f.iter().filter(|l| l.starts_with("(return")).count(),
            2,
            "{f:#?}"
        );
    }
    for (body, code) in [
        ("(eq (tag s) :Square)", "E005"),
        ("(eq (tag s) (tag t))", "E005"),
        ("(eq x :Rect)", "E005"),
        ("(tag x)", "E005"),
        ("(tag)", "E002"),
        ("(make Shape [:Rect {:w 1}])", "E005"),
        ("(make Shape [:Circle 1 2])", "E005"),
        ("(make Shape [:Square])", "E005"),
        ("(make Shape :Empty)", "E005"),
        ("(field s Circle.q)", "E005"),
        ("(switch x (case :Empty 0) (default 1))", "E005"),
        (
            "(the u32 (switch (tag s) (case :Empty 0) (case :Circle 1)))",
            "E005",
        ),
        ("(make (result u32 u8) [:ok (? o)])", "E005"),
        ("(make (result u32 u8) [:ok (? w)])", "E005"),
        ("(? x)", "E005"),
    ] {
        let source = format!(
            "(ns m)\n(variant Shape [Empty [], Circle [r u32], Rect [w u32, h u32]])\n\
             (variant Other [A []])\n\
             (defn f [s Shape, t Other, x u32, o (option u32), w (result u32 u16)] (result u32 u8)\n\
               (begin {body} (make (result u32 u8) [:ok 1])))\n"
        );
        let r = cap_lisp(&["check", "--target", "rv64imac"], &source);
        assert_eq!(r.codes(), [code], "{body}: {}", r.stderr);
    }
    let r = cap_lisp(
        &["check", "--target", "rv64imac"],
        "(ns m)\n(variant V [A [p (own u32)]])\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = cap_lisp(
        &["check", "--target", "rv64imac"],
        "(ns m)\n(variant V [A [x u32], B [y u64]])\n\
         (defn f [] u32 (let [^:mut v (the V (make V [:A 1]))]\n\
           (let [r (the (lease read u32) (borrow (field v A.x)))]\n\
             (set! v (make V [:B 2])) (deref r))))\n\
         (defn g [s (slice u32)] (slice u32)\n\
           (let [t (the (slice u32) (let [b (the (lease read (slice u32)) (borrow s))] (subslice b 1)))] t))\n",
    );
    assert_eq!(r.codes(), ["L003", "L005"], "{}", r.stderr);
}

#[test]
fn c_facing_forms() {
    let source = "(ns m)\n\
        (declare-record B)\n\
        (record A {:destructor c/drop_a} [b (ptr B), x u32])\n\
        (record B [a (ptr A), y u32])\n\
        (extern c/drop_a [a (ptr A)] unit)\n\
        (extern c/printf {:variadic true} [f (ptr u8)] i32)\n\
        (defn twice [x u32] u32 (mul.wrap x 2))\n\
        (defalias twice2 twice)\n\
        (defn nul [] (ptr u32) nil)\n\
        (defn isnul [p (ptr u32)] bool (eq p nil))\n\
        (defn widen [x f32] f64 (cast f64 x))\n\
        (defn narrow [x f64] f32 (cast f32 x))\n\
        (defn below [p (ptr u32), q (ptr u32)] bool (lt p q))\n\
        (defn at [p (ptr i32), i i32] i32 (index p i))\n\
        (defn apply [f (fn [u32] u32), x u32] u32 (f x))\n\
        (defn say [f (ptr u8), d f64] i32 (c/printf f (the i64 7) d))\n\
        (defn y [p (ptr A)] u32 (field (deref (field (deref p) b)) y))\n\
        (defn via [] u32 (twice2 4))\n\
        (defn drop_it [] unit (let [o (the (own A) (cap-alloc A))] (set! (field (deref o) x) 1)))\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(defalias twice2 twice)"), "{}", r.stdout);
    let widen = function(&r.stdout, "widen");
    assert!(
        widen.iter().any(|l| l.starts_with("(call __extendsfdf2 ")),
        "{widen:#?}"
    );
    let narrow = function(&r.stdout, "narrow");
    assert!(
        narrow.iter().any(|l| l.starts_with("(call __truncdfsf2 ")),
        "{narrow:#?}"
    );
    let below = function(&r.stdout, "below");
    assert!(below.iter().any(|l| l.starts_with("(sltu ")), "{below:#?}");
    let at = function(&r.stdout, "at");
    assert!(at.iter().any(|l| l.starts_with("(lw ")), "{at:#?}");
    let apply = function(&r.stdout, "apply");
    assert!(apply.iter().any(|l| l.starts_with("(call %")), "{apply:#?}");
    let say = function(&r.stdout, "say");
    assert!(
        say.iter()
            .any(|l| l.starts_with("(call printf [(int ") && l.matches("(int ").count() == 4),
        "{say:#?}"
    );
    let drop = function(&r.stdout, "drop_it");
    let destroy = position(&drop, "(call drop_a ");
    assert!(destroy < position(&drop, "(call __cap_free "), "{drop:#?}");
    let r = lower("rv64imafdc", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let widen = function(&r.stdout, "widen");
    assert!(
        widen.iter().any(|l| l.starts_with("(fcvt.d.s ")),
        "{widen:#?}"
    );
    let r = lower("rv32imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let say = function(&r.stdout, "say");
    assert!(say.iter().any(|l| l.contains(" 8 even)")), "{say:#?}");
}

#[test]
fn c_facing_forms_are_refused_where_wrong() {
    let codes = |source: &str| {
        crate::cap_lisp(
            &["check", "--target", "rv64imac"],
            &format!("(ns m)\n{source}\n"),
        )
        .codes()
    };
    assert_eq!(codes("(defn f [] u32 nil)"), vec!["E005"]);
    assert_eq!(
        codes(
            "(extern c/printf {:variadic true} [f (ptr u8)] i32)\n(defn g [f (ptr u8), x f32] i32 (c/printf f x))"
        ),
        vec!["E005"]
    );
    assert_eq!(codes("(defalias h g)"), vec!["E003"]);
    assert_eq!(
        codes("(defn g [f (fn [u32] u32)] u32 (f 1 2))"),
        vec!["E005"]
    );
    assert_eq!(
        codes(
            "(defn g [c bool] u32 (let [^:mut x (the u32 (uninit u32))] (tagbody (if c (go done) unit) (set! x 1) done) x))"
        ),
        vec!["L008"]
    );
}

#[test]
fn included_bytes_and_module_interfaces() {
    let data = root().join("tests/crates/cap-lisp/data/include");
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("include-bytes");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(data.join("table.bin"), dir.join("table.bin")).unwrap();
    let source = dir.join("use.lisp");
    std::fs::write(
        &source,
        "(ns m)\n\
         (import geo [Point dist :as d2 ORIGIN_X])\n\
         (def t (array u8 5) (include-bytes \"table.bin\"))\n\
         (defn f [p (ptr Point)] i32 (add.wrap (d2 p) ORIGIN_X))\n\
         (defn g [i u32] u8 (index t i))\n",
    )
    .unwrap();
    let interface = data.join("geo.lisp");
    let (s, i) = (source.to_str().unwrap(), interface.to_str().unwrap());
    let checked = crate::cap_lisp(&["check", "--interface", i, s], "");
    assert_eq!(checked.status, 0, "{}", checked.stderr);
    let table = dir.join("table.bin");
    assert!(
        checked
            .stdout
            .contains(&format!("(include-bytes \"{}\")", table.display())),
        "{}",
        checked.stdout
    );
    let r = crate::cap_lisp(&["lower", "--interface", i], &checked.stdout);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(global t {:read-only true} 5 1 bytes)\n(bytes [67 97 112 33 10])\n"),
        "{}",
        r.stdout
    );
    let f = function(&r.stdout, "f");
    assert!(f.iter().any(|l| l.starts_with("(call dist ")), "{f:#?}");
    assert!(has_li(&f, "7"), "{f:#?}");
    let e = crate::cap_lisp(&["emit"], &r.stdout);
    assert_eq!(e.status, 0, "{}", e.stderr);
    assert!(
        e.stdout
            .contains("(label t)\n(.size t 5)\n(.byte 67 97 112 33 10)\n"),
        "{}",
        e.stdout
    );
    let codes = |text: &str| {
        std::fs::write(&source, text).unwrap();
        crate::cap_lisp(&["check", "--interface", i, s], "").codes()
    };
    assert_eq!(
        codes("(ns m)\n(def t (array u8 1) (include-bytes \"none.bin\"))"),
        vec!["C006"]
    );
    assert_eq!(codes("(ns m)\n(import geo [Point nope])"), vec!["E003"]);
    assert_eq!(codes("(ns m)\n(import geo [dist])"), Vec::<String>::new());
    assert_eq!(
        codes("(ns m)\n(import geo [dist])\n(defn f [p (ptr Point)] i32 0)"),
        vec!["E004"]
    );
    assert_eq!(codes("(ns m)\n(import other [a b])"), Vec::<String>::new());
}

#[test]
fn constant_record_array_and_string_globals_are_data() {
    let source = "(ns m)\n\
         (declare f1 [x u32] u32)\n\
         (def counter u32 5)\n\
         (record V [a (fn [u32] u32), n u16, c (ptr u32), s (array u8 6)])\n\
         (def vt V (make V {:n (the u16 300), :a f1, :c (addr-of counter), :s \"hi\"}))\n\
         (def str (array u8 3) (make (array u8 3) 97 98 0))\n\
         (def pts (array u32 3) (make (array u32 3) [1 2 3]))\n\
         (def first (ptr u8) (addr-of (index str 0)))\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains(
            "(global vt {} 32 8 bytes)\n(address f1)\n(bytes [44 1 0 0 0 0 0 0])\n\
             (address counter)\n(bytes [104 105 0 0 0 0 0 0])\n"
        ),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains("(global str {} 3 1 bytes)\n(bytes [97 98 0])\n"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains(
            "(global pts {:read-only true} 12 4 bytes)\n(bytes [1 0 0 0 2 0 0 0 3 0 0 0])\n"
        ),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains("(global first {} 8 8 bytes)\n(address str)\n"),
        "{}",
        r.stdout
    );
    let e = crate::cap_lisp(&["emit"], &r.stdout);
    assert_eq!(e.status, 0, "{}", e.stderr);
    assert!(
        e.stdout
            .contains("(.size vt 32)\n(.dword f1)\n(.byte 44 1 0 0 0 0 0 0)\n(.dword counter)\n"),
        "{}",
        e.stdout
    );
    let r = lower("rv32imac", source);
    let e = crate::cap_lisp(&["emit", "--target", "rv32imac"], &r.stdout);
    assert!(
        e.stdout.contains("(.size vt 20)\n(.word f1)\n"),
        "{}",
        e.stdout
    );
    let r = lower(
        "rv64imac",
        "(ns m)\n(declare g [] u32)\n(record P [x u32])\n\
         (def p P (make P {:x (g)}))\n",
    );
    assert!(r.stderr.contains("error[F004]"), "{}", r.stderr);
    let r = lower_with(&["rv64imac-softcaps"], source);
    assert!(r.stderr.contains("error[F004]"), "{}", r.stderr);
}

#[test]
fn a_destructor_is_checked_at_the_first_drop() {
    let drop = "(defn drop_it [] unit (let [o (the (own A) (cap-alloc A))] (set! (field (deref o) x) 1)))\n";
    let ok = format!(
        "(ns m)\n(record A {{:destructor d}} [x u32])\n(declare d [a (ptr A)] unit)\n{drop}"
    );
    let r = lower("rv64imac", &ok);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(call d "), "{}", r.stdout);
    let late = format!(
        "(ns m)\n(record A {{:destructor d}} [x u32])\n{drop}(declare d [a (ptr A)] unit)\n"
    );
    let r = lower("rv64imac", &late);
    assert!(
        r.stderr.contains("error[E003]")
            && r.stderr
                .contains("is not declared before the record's first drop"),
        "{}",
        r.stderr
    );
    let wrong = [
        "(declare d [a (ptr u32)] unit)",
        "(declare d [a (ptr A)] u32)",
        "(declare d [a (ptr A), b u32] unit)",
    ];
    let mut i = 0;
    while i < wrong.len() {
        let s = format!(
            "(ns m)\n(record A {{:destructor d}} [x u32])\n{}\n{drop}{drop}",
            wrong[i]
        );
        let s = s.replacen("(defn drop_it ", "(defn drop2 ", 1);
        let r = lower("rv64imac", &s);
        assert_eq!(
            r.stderr.matches("error[E005]").count(),
            1,
            "{}: {}",
            wrong[i],
            r.stderr
        );
        assert!(
            r.stderr
                .contains("must take one (ptr A) or (lease write A) and return unit"),
            "{}",
            r.stderr
        );
        i += 1;
    }
}

#[test]
fn a_leased_subslice_is_passed_and_bound() {
    let source = "(ns m)\n\
         (declare g [a (lease read (slice u8)), b u32] u32)\n\
         (defn f [s (lease read (slice u8)), t u32] u32 (g (borrow (subslice s 1)) t))\n\
         (defn h [s (lease read (slice u8)), t u32] u32 (let [x (borrow (subslice s 1))] (g x t)))\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "f");
    assert!(
        f.iter()
            .any(|l| l.starts_with("(call g [(int ") && l.matches("(int ").count() == 3),
        "{f:#?}"
    );
    let h = function(&r.stdout, "h");
    assert!(
        h.iter()
            .any(|l| l.starts_with("(sd ") && l.contains("(mem ") && l.ends_with(" 0))")),
        "{h:#?}"
    );
    assert!(
        h.iter()
            .any(|l| l.starts_with("(call g [(int ") && l.matches("(int ").count() == 3),
        "{h:#?}"
    );
}

#[test]
fn interface_types_are_scoped_to_their_module() {
    let data = root().join("tests/crates/cap-lisp/data/scopes");
    let i: Vec<String> = ["window", "store", "lisp"]
        .iter()
        .flat_map(|m| {
            [
                "--interface".to_string(),
                data.join(format!("{m}.lisp")).to_str().unwrap().to_string(),
            ]
        })
        .collect();
    let run = |pass: &str, text: &str| {
        let mut args = vec![pass];
        args.extend(i.iter().map(|s| s.as_str()));
        crate::cap_lisp(&args, text)
    };
    let source = "(ns m)\n\
         (import c.lisp [Error :as LispError Kind parse Store])\n\
         (import c.store [Store :as S Kind :as SKind])\n\
         (defn f [p (ptr S), k Kind, j SKind] u64 (S.len p))\n\
         (defn g [p (ptr Store)] (result u32 LispError) (parse p))\n\
         (defn h [p (ptr Store)] usize (sizeof Store))\n";
    let checked = run("check", source);
    assert_eq!(checked.status, 0, "{}", checked.stderr);
    let lowered = run("lower", &checked.stdout);
    assert_eq!(lowered.status, 0, "{}", lowered.stderr);
    let f = function(&lowered.stdout, "f");
    assert!(
        f.iter().any(|l| l.starts_with("(call c.store__Store.len ")),
        "{f:#?}"
    );
    let h = function(&lowered.stdout, "h");
    assert!(
        h.contains(&"(li %2 40)") || h.iter().any(|l| l.contains(" 40)")),
        "{h:#?}"
    );
    let codes = |text: &str| run("check", text).codes();
    assert_eq!(
        codes("(ns m)\n(import c.lisp [Kind])\n(import c.store [Kind])"),
        vec!["E002"]
    );
    assert_eq!(
        codes(
            "(ns m)\n(import c.lisp [Kind])\n(import c.store [Kind :as K2])\n\
             (defn h [a Kind] K2 a)"
        ),
        vec!["E005"]
    );
    assert_eq!(codes("(ns m)\n(import c.lisp [Nope])"), vec!["E003"]);
    assert_eq!(
        codes("(ns m)\n(import c.lisp [parse])\n(defn k [w Window] u32 0)"),
        vec!["E004"]
    );
    assert_eq!(
        codes(
            "(ns m)\n(import c.lisp [Kind])\n\
             (defn q [k c.lisp.Kind, s (ptr c.store.Store)] Kind k)\n\
             (defn r [a (array u8 c.store.PAGE)] u8 (index a 5))"
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        codes("(ns m)\n(defn q [k c.store.Kind] c.lisp.Kind k)"),
        vec!["E005"]
    );
    assert_eq!(codes("(ns m)\n(defn q [k c.nope.Kind] u8 0)"), vec!["E004"]);
    assert_eq!(
        codes(
            "(ns m)\n(import c.store [Store :as c.store.Store])\n\
             (defn f [p (ptr c.store.Store)] u64 (c.store.Store.len p))\n\
             (defn g [p (ptr c.store.Store)] unit (rust/c.store.Store.flush p))"
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        codes(
            "(ns m)\n(import c.store [Store Store.len])\n\
             (defn f [p (ptr Store)] u64 (Store.len p))"
        ),
        Vec::<String>::new()
    );
    let alias = format!("c.store.{}", "a".repeat(250));
    let c = codes(&format!("(ns m)\n(import c.store [Store :as {alias}])"));
    assert!(!c.is_empty() && c.iter().all(|c| c == "E002"), "{c:?}");
    assert_eq!(
        codes(
            "(ns m)\n(import c.store [Store])\n\
             (defn g [p (ptr Store)] unit (rust/Store.flush p))"
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        codes("(ns m)\n(import c.lisp [Store])\n(defn z [s (ptr Store)] u64 (Store.len s))"),
        Vec::<String>::new()
    );
    assert_eq!(
        codes("(ns m)\n(import c.lisp [Store])\n(defn z [s Store] u64 (field s length))"),
        Vec::<String>::new()
    );
}

#[test]
fn repeat_and_named_lengths() {
    let source = "(ns m)\n\
         (def ^:const N usize (add.trap (shl.trap 1 5) 8))\n\
         (def g (array u16 3) (repeat 3 #u16 7))\n\
         (defn big [x u32] u32 (let [v (repeat N x)] (index v 39)))\n\
         (defn small [x u8] (array u8 3) (repeat 3 x))\n\
         (defn named [] u8 (let [b (make (array u8 N))] (index b 3)))\n\
         (defn folded [m (lease read (array (array u8 N) (mul.trap (shl.trap 1 1) (sub N 38))))] u8 \
         (index (index (deref m) 3) 39))\n";
    let r = crate::lower::lower_with(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(global g {:read-only true} 6 2 bytes)\n(bytes [7 0 7 0 7 0])\n"),
        "{}",
        r.stdout
    );
    let big = function(&r.stdout, "big").join("\n");
    assert!(
        big.contains(
            "(lw a1 (slot x 0))\n(addi a2 a0 0)\n(li a3 40)\n(label .Lbig.1)\n\
             (sw a1 (mem a2 0))\n(addi a2 a2 4)\n(addi a3 a3 -1)\n(bne a3 zero .Lbig.1)\n"
        ),
        "{big}"
    );
    let codes = |text: &str| crate::cap_lisp(&["check"], text).codes();
    assert_eq!(
        codes("(ns m)\n(defn h [n usize] u32 (index (repeat n #u32 0) 0))"),
        vec!["E005"]
    );
    assert_eq!(
        codes("(ns m)\n(defn f [] u32 (index (repeat 3 0) 0))"),
        vec!["E005"]
    );
    assert_eq!(
        codes(
            "(ns m)\n(def ^:const N usize 40)\n(defn f [N usize, x u8] u8 (index (repeat N x) 0))"
        ),
        vec!["E005"]
    );
}

#[test]
fn a_subslice_of_an_array_and_a_constant_slice_global() {
    let source = "(ns m)\n\
         (declare sum [s (lease read (slice u8))] u32)\n\
         (declare zero [s (lease write (slice u8))] unit)\n\
         (def TEXT (lease read (slice u8)) (borrow (subslice (byte-array [98 97 115]) 0)))\n\
         (defn a1 [] u32 (let [a (repeat 4 #u8 1)] (sum (borrow (subslice a 1)))))\n\
         (defn a2 [p (lease write (array u8 4))] unit (zero (borrow-mut (subslice p 0 2))))\n\
         (defn a3 [] u32 (sum TEXT))\n";
    let r = crate::lower::lower_with(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains(
            "(global TEXT.1 {:read-only true :private true} 3 1 bytes)\n(bytes [98 97 115])\n\
             (global TEXT.2 {:private true} 16 8 bytes)\n(address TEXT.1)\n(bytes [3 0 0 0 0 0 0 0])\n\
             (global TEXT {} 8 8 bytes)\n(address TEXT.2)\n"
        ),
        "{}",
        r.stdout
    );
    let a1 = function(&r.stdout, "a1");
    assert!(a1.iter().any(|l| l.starts_with("(call sum ")), "{a1:#?}");
    let codes = |text: &str| crate::cap_lisp(&["check"], text).codes();
    assert_eq!(
        codes(
            "(ns m)\n(declare zero [s (lease write (slice u8))] unit)\n\
             (defn b [] u32 (let [^:mut a (repeat 4 #u8 1)] (let [s (borrow-mut (subslice a 0))] \
             (begin (index a 0) (zero s) #u32 0))))"
        ),
        vec!["L003"]
    );
    assert_eq!(
        codes(
            "(ns m)\n(declare sum [s (lease read (slice u8))] u32)\n\
             (defn c [] u32 (let [a (repeat 4 #u8 1)] (sum (borrow a))))"
        ),
        vec!["E005"]
    );
}

#[test]
fn an_opaque_type_with_a_declared_size() {
    let source = "(ns m)\n\
         (deftype System (opaque System {:size 24, :align 8}))\n\
         (record A [system System, n u32])\n\
         (defn f [a (ptr A)] u32 (field (deref a) n))\n\
         (defn g [] usize (sizeof A))\n\
         (defn h [a (ptr A), b (ptr A)] unit (set! (deref b) (deref a)))\n";
    let r = crate::lower::lower_with(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "f");
    assert!(
        f.iter()
            .any(|l| l.starts_with("(lw ") && l.contains("(mem ") && l.ends_with(" 24))")),
        "{f:#?}"
    );
    let g = function(&r.stdout, "g");
    assert!(has_li(&g, "32"), "{g:#?}");
    let codes = |text: &str| crate::cap_lisp(&["check"], text).codes();
    assert_eq!(
        codes("(ns m)\n(deftype S (opaque S))\n(record A [s S])"),
        vec!["E006"]
    );
    for map in [
        "{:size 8}",
        "{:size 6, :align 4}",
        "{:size 8, :align 3}",
        "{:size 8, :align 8, :x 1}",
    ] {
        assert_eq!(
            codes(&format!("(ns m)\n(deftype S (opaque S {map}))")),
            vec!["E006"],
            "{map}"
        );
    }
    assert_eq!(
        codes(
            "(ns m)\n(def ^:const N usize 16)\n(deftype S (opaque S {:size N, :align 8}))\n\
             (defn f [s (ptr S)] u8 (field (deref s) x))"
        ),
        vec!["E005"]
    );
}

#[test]
fn a_lease_of_a_value_is_a_lease_of_a_temporary() {
    let source = "(ns m)\n\
         (defn larger [a (lease read i64), b (lease read i64)] i64 \
         (if (gt (deref a) (deref b)) (deref a) (deref b)))\n\
         (defn f [x i64] i64 (larger (borrow x) (borrow (the i64 7))))\n";
    let r = crate::lower::lower_with(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = function(&r.stdout, "f");
    assert!(f.iter().any(|l| l.starts_with("(slot tmp")), "{f:#?}");
    assert!(
        f.iter().any(|l| l.contains("(li ") && l.ends_with(" 7)")),
        "{f:#?}"
    );
    for flavour in ["soft-y", "y"] {
        let r = crate::cap_lisp(&["--target", &target_of("rv64imac", flavour)], source);
        assert_eq!(r.status, 0, "{flavour}: {}", r.stderr);
    }
}

#[test]
fn function_and_data_sections() {
    let source = "(ns m)\n(def a u32 7)\n(defn f [] u32 a)\n(defn g [] u32 (begin (set! a 1) a))\n";
    let plain = crate::cap_lisp(&["--target", "rv64imac"], source);
    assert_eq!(plain.status, 0, "{}", plain.stderr);
    let sections = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|l| l.starts_with("(.section"))
            .map(String::from)
            .collect()
    };
    assert_eq!(
        sections(&plain.stdout),
        [
            "(.section \".data\" {:flags \"aw\"})",
            "(.section \".text\" {:flags \"ax\"})"
        ]
    );
    let own = crate::cap_lisp(
        &[
            "--target",
            "rv64imac",
            "--function-sections",
            "--data-sections",
        ],
        source,
    );
    assert_eq!(own.status, 0, "{}", own.stderr);
    assert_eq!(
        sections(&own.stdout),
        [
            "(.section \".data.a\" {:flags \"aw\"})",
            "(.section \".text.f\" {:flags \"ax\"})",
            "(.section \".text.g\" {:flags \"ax\"})"
        ]
    );
    let rest = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|l| !l.starts_with("(.section"))
            .map(String::from)
            .collect()
    };
    assert_eq!(rest(&plain.stdout), rest(&own.stdout));
    let only = crate::cap_lisp(&["--target", "rv64imac", "--function-sections"], source);
    assert_eq!(
        sections(&only.stdout)[0],
        "(.section \".data\" {:flags \"aw\"})"
    );
}

#[test]
fn integer_limits_are_constants() {
    let source = "(ns m)\n\
         (def ^:const NONE u64 u64.MAX)\n(def ^:const LOW i32 i32.MIN)\n(def ^:const SEVEN u32 7)\n(def ^:const ALSO u32 SEVEN)\n\
         (defn a [] u64 NONE)\n(defn b [] i32 LOW)\n(defn c [] u32 u16.BITS)\n\
         (defn d [] usize usize.MAX)\n(defn e [] u32 ALSO)\n(defn f [] i8 i8.MAX)\n\
         (defn g [x (array u8 u8.BITS)] u8 (index x 0))\n";
    for (target, usize_max) in [("rv64imac", "-1"), ("rv32imac", "-1")] {
        let r = crate::lower::lower_with(&[target], source);
        assert_eq!(r.status, 0, "{target}: {}", r.stderr);
        for (name, value) in [
            ("a", "-1"),
            ("b", "-2147483648"),
            ("c", "16"),
            ("d", usize_max),
            ("e", "7"),
            ("f", "127"),
        ] {
            if target == "rv32imac" && name == "a" {
                continue;
            }
            let body = function(&r.stdout, name);
            assert!(has_li(&body, value), "{target} {name}: {body:#?}");
        }
    }
    let r = crate::cap_lisp(
        &["check", "--target", "rv64imac"],
        "(ns m)\n(def M (array u16 2) (repeat 2 u16.MAX))\n",
    );
    let l = crate::cap_lisp(&["lower", "--target", "rv64imac"], &r.stdout);
    assert!(
        l.stdout.contains("(bytes [255 255 255 255])"),
        "{}{}",
        l.stdout,
        l.stderr
    );
    let r = crate::cap_lisp(
        &["--target", "rv64imac"],
        "(ns m)\n(defn f [] i128 i128.MAX)\n(defn g [] i128 i128.MIN)\n(defn h [] u128 u128.MAX)\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = crate::cap_lisp(
        &["--target", "rv64imac"],
        "(ns m)\n(defn f [] u64 u64.LARGEST)\n",
    );
    assert_eq!(r.codes(), vec!["E003"], "{}", r.stderr);
}

#[test]
fn globals_larger_than_an_image() {
    let source = "(ns m)\n\
         (def ^{:mut true} Z (array u16 4096) (make (array u16 4096)))\n\
         (def ^{:mut true} P (array (array u8 4096) 4) (repeat 4 (make (array u8 4096))))\n\
         (def ^{:mut true} F (array bool 8192) (repeat 8192 false))\n\
         (def ^{:mut true} R (array u64 1024) (repeat 1024 (the u64 7)))\n";
    let r = crate::cap_lisp(&["check", "--target", "rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let l = crate::cap_lisp(&["lower", "--target", "rv64imac"], &r.stdout);
    assert_eq!(l.status, 0, "{}", l.stderr);
    let lines: Vec<&str> = l.stdout.lines().collect();
    for z in [
        "(global Z {:mut true} 8192 2 zero)",
        "(global P {:mut true} 16384 1 zero)",
        "(global F {:mut true} 8192 1 zero)",
        "(global R {:mut true} 8192 8 bytes)",
    ] {
        assert!(lines.contains(&z), "{z}: {lines:#?}");
    }
    let bytes: Vec<&&str> = lines.iter().filter(|l| l.starts_with("(bytes")).collect();
    assert_eq!(bytes.len(), 128);
    let line = format!("(bytes [{}])", ["7 0 0 0 0 0 0 0"; 8].join(" "));
    assert!(bytes.iter().all(|b| **b == line), "{:?}", bytes[0]);
    let r = crate::cap_lisp(
        &["--target", "rv64imac"],
        "(ns m)\n(def H (array u8 8192) (make (array u8 8192) 1))\n",
    );
    assert_eq!(r.codes(), Vec::<String>::new(), "{}", r.stderr);
    let r = crate::cap_lisp(
        &["--target", "rv64imac"],
        "(ns m)\n(def G (array u8 4) (make (array u8 4)))\n\
         (def H (array (ptr u8) 8193) (repeat 8193 (addr-of (index G 0))))\n",
    );
    assert_eq!(r.codes(), Vec::<String>::new(), "{}", r.stderr);
    let r = crate::cap_lisp(
        &["--target", "rv64imac"],
        "(ns m)\n(record Big [a (array u8 65536), b u8])\n\
         (def H Big (make Big {:a (make (array u8 65536) 1), :b 2}))\n",
    );
    assert_eq!(r.codes(), Vec::<String>::new(), "{}", r.stderr);
    let r = crate::cap_lisp(
        &["--target", "rv64imac"],
        "(ns m)\n(record BigBits [a (array u8 65536), b u8 {:bits 3}])\n\
         (def H BigBits (make BigBits {:a (make (array u8 65536) 1), :b 2}))\n",
    );
    assert_eq!(r.codes(), vec!["F004"], "{}", r.stderr);
}

#[test]
fn an_import_with_no_interface_says_so_when_lowered() {
    let r = crate::cap_lisp(
        &["--target", "rv64imac"],
        "(ns m)\n(import p.q [lock])\n(defn f [] unit (lock))\n",
    );
    assert_eq!(r.codes(), vec!["F004"], "{}", r.stderr);
    assert!(r.stderr.contains("interface was not given"), "{}", r.stderr);
}

#[test]
fn slices_on_capability_hardware() {
    let source = "(ns m)\n\
         (defn n [xs (lease read (slice u32))] usize (count xs))\n\
         (defn at [xs (lease read (slice u32)), i usize] u32 (index xs i))\n\
         (defn sum [xs (lease read (slice u32))] u32 (add.wrap (index xs 0) (index xs 1)))\n\
         (defn run [] u32 (let [^:mut a (the (array u32 8) (make (array u32 8)))] \
         (sum (borrow (subslice a 2 6)))))\n";
    for (flavour, target, cap, load, step, bounds, perm) in [
        ("y", "rv64imac", 16, "ly", "yadd", "ybndsrw", "ypermc"),
        (
            "cheriot",
            "rv32emc",
            8,
            "lc",
            "cincaddr",
            "csetbounds",
            "candperm",
        ),
    ] {
        let r = lower_with(&[&target_of(target, flavour)], source);
        assert_eq!(r.status, 0, "{flavour}: {}", r.stderr);
        let unit = if cap == 16 { "ld" } else { "lw" };
        let n = function(&r.stdout, "n");
        assert!(
            n.iter().any(|l| l.starts_with(&format!("({unit} "))
                && l.contains("(mem ")
                && l.ends_with(&format!(" {cap}))"))),
            "{flavour} count: {n:#?}"
        );
        let at = function(&r.stdout, "at");
        let ptr = at
            .iter()
            .position(|l| {
                l.starts_with(&format!("({load} ")) && l.contains("(mem ") && l.ends_with(" 0))")
            })
            .unwrap_or_else(|| panic!("{flavour} index: {at:#?}"));
        let check = position(&at, ".Lat.T01)");
        let stepped = position(&at, &format!("({step} "));
        assert!(ptr < check && check < stepped, "{flavour} index: {at:#?}");
        let run = function(&r.stdout, "run");
        let s = position(&run, &format!("({step} "));
        let b = position(&run, &format!("({bounds} "));
        assert!(s < b, "{flavour} subslice: {run:#?}");
        assert!(
            run.iter()
                .filter(|l| l.starts_with(&format!("({perm} ")))
                .count()
                == 3,
            "{flavour} read lease: {run:#?}"
        );
        assert!(
            run.iter()
                .any(|l| l.contains(&format!("(slot tmp.2 {} {cap})", 2 * cap))
                    || l.contains(&format!("(slot tmp {} {cap})", 2 * cap))),
            "{flavour} slice temporary: {run:#?}"
        );
    }
    let r = crate::cap_lisp(&["--target", "rv64imac-softcaps"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("__cap_soft_narrow_round"), "{}", r.stdout);
}

#[test]
fn addresses_in_globals_are_capabilities_on_capability_hardware() {
    let source = "(ns m)\n\
         (def BYTES (array u8 3) (make (array u8 3) 1 2 3))\n\
         (def ALL (lease read (slice u8)) (borrow (subslice BYTES 0)))\n\
         (def RAW (ptr u8) (addr-of (index BYTES 0)))\n";
    for (args, cap) in [
        (&["rv64imacy"][..], 16usize),
        (&["rv32emc_xcheriot"][..], 8),
    ] {
        let r = lower_with(args, source);
        assert_eq!(r.status, 0, "{args:?}: {}", r.stderr);
        let lines: Vec<&str> = r.stdout.lines().map(str::trim).collect();
        let slice = position(
            &lines,
            &format!("(global ALL.1 {{:private true}} {} {cap} bytes)", 2 * cap),
        );
        assert_eq!(lines[slice + 1], "(capability BYTES read-only)", "{args:?}");
        let mut length = vec!["0"; cap];
        length[0] = "3";
        assert_eq!(
            lines[slice + 2],
            format!("(bytes [{}])", length.join(" ")),
            "{args:?}"
        );
        let all = position(&lines, &format!("(global ALL {{}} {cap} {cap} bytes)"));
        assert_eq!(lines[all + 1], "(capability ALL.1 read-only)", "{args:?}");
        let raw = position(&lines, &format!("(global RAW {{}} {cap} {cap} bytes)"));
        assert_eq!(lines[raw + 1], "(capability BYTES)", "{args:?}");
        assert!(!r.stdout.contains("(address "), "{args:?}");
        let mut a = vec!["--target"];
        a.extend_from_slice(args);
        let asm = crate::cap_lisp(&a, source);
        assert_eq!(asm.status, 0, "{}", asm.stderr);
        for line in [
            "(.capability-ro BYTES)",
            "(.capability-ro ALL.1)",
            "(.capability BYTES)",
        ] {
            assert!(asm.stdout.contains(line), "{line}: {}", asm.stdout);
        }
        let part = "(ns m)\n\
             (def W (array u32 4) (make (array u32 4) 1 2 3 4))\n\
             (def MID (lease read (slice u32)) (borrow (subslice W 1 3)))\n";
        let r = lower_with(args, part);
        assert_eq!(r.status, 0, "{args:?}: {}", r.stderr);
        let lines: Vec<&str> = r.stdout.lines().map(str::trim).collect();
        let slice = position(&lines, "(global MID.1 ");
        assert_eq!(
            lines[slice + 1],
            "(capability MID.part.1 read-only)",
            "{args:?}"
        );
        assert!(lines[slice + 2].starts_with("(bytes [2 0 0 0"), "{args:?}");
        assert!(
            lines.contains(&"(part MID.part.1 W 4 8)"),
            "{args:?}: {}",
            r.stdout
        );
        let asm = crate::cap_lisp(&a, part);
        assert_eq!(asm.status, 0, "{}", asm.stderr);
        assert!(
            asm.stdout
                .contains("(.set MID.part.1 (+ W 4))\n(.size MID.part.1 8)\n"),
            "{}",
            asm.stdout
        );
        let big = "(ns m)\n\
             (def B (array u8 65536) (repeat 65536 #u8 0))\n\
             (def S (lease read (slice u8)) (borrow (subslice B 1 60001)))\n";
        let r = crate::cap_lisp(&a, big);
        assert_eq!(r.codes(), vec!["F004"], "{args:?}: {}", r.stderr);
        assert!(r.stderr.contains("would not be exact"), "{}", r.stderr);
    }
    let r = lower_with(&["rv64imac"], source);
    assert!(r.stdout.contains("(address BYTES)"), "{}", r.stdout);
    assert!(!r.stdout.contains("(capability "), "{}", r.stdout);
}

#[test]
fn globals_never_written_are_read_only() {
    let source = "(ns m)\n\
         (def ro (array u32 2) (make (array u32 2) 1 2))\n\
         (def set (array u32 2) (make (array u32 2) 3 4))\n\
         (def later u32 5)\n\
         (def taken u32 6)\n\
         (def ^{:mut true} marked u32 7)\n\
         (def holder (ptr u32) (addr-of taken))\n\
         (def zeros (uninit (array u8 8)) (uninit (array u8 8)))\n\
         (defn f [] u32 (begin (set! (index set 1) (index ro 0)) (set! later 1) later))\n";
    let r = lower_with(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let headers: Vec<&str> = r
        .stdout
        .lines()
        .filter(|l| l.starts_with("(global "))
        .collect();
    assert_eq!(
        headers,
        [
            "(global ro {:read-only true} 8 4 bytes)",
            "(global set {} 8 4 bytes)",
            "(global later {} 4 4 5)",
            "(global taken {} 4 4 6)",
            "(global marked {:mut true} 4 4 7)",
            "(global holder {} 8 8 bytes)",
            "(global zeros {} 8 1 zero)",
        ]
    );
    let asm = crate::cap_lisp(&["--target", "rv64imac", "--data-sections"], source);
    assert_eq!(asm.status, 0, "{}", asm.stderr);
    assert!(
        asm.stdout
            .contains("(.section \".rodata.ro\" {:flags \"a\"})\n(.align 2)\n"),
        "{}",
        asm.stdout
    );
    let asm = crate::cap_lisp(&["--target", "rv64imac"], source);
    let ro = asm.stdout.find("(label ro)").unwrap();
    let before = &asm.stdout[..ro];
    assert!(
        before.rfind("(.section \".rodata\"") > before.rfind("(.section \".data\""),
        "{}",
        asm.stdout
    );
    let c = "(ns m {:language :c})\n\
         (def ^{:private true} a i32 1)\n\
         (def b i32 2)\n\
         (defn read_a [] i32 a)\n";
    let r = lower_with(&["rv64imac"], c);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(global a {:private true :read-only true}"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("(global b {} "), "{}", r.stdout);
}

#[test]
fn an_imported_global_without_mut_is_not_written() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("frozen-globals");
    std::fs::create_dir_all(&dir).unwrap();
    let lib = dir.join("lib.lisp");
    std::fs::write(
        &lib,
        "(ns lib)\n(def FIXED u32 1)\n(def ^{:mut true} OPEN u32 2)\n\
         (def TABLE (array u32 2) (make (array u32 2) 1 2))\n",
    )
    .unwrap();
    let check = |name: &str, body: &str| {
        let source = dir.join(name);
        std::fs::write(
            &source,
            format!("(ns use)\n(import lib [FIXED OPEN TABLE])\n{body}"),
        )
        .unwrap();
        crate::cap_lisp(
            &[
                "check",
                "--interface",
                lib.to_str().unwrap(),
                source.to_str().unwrap(),
            ],
            "",
        )
    };
    for body in [
        "(defn a [] unit (set! FIXED 3))\n",
        "(defn d [] unit (set! (index TABLE 0) 9))\n",
        "(defn e [] (ptr u32) (addr-of FIXED))\n",
        "(defn g [] unit (let [r (borrow-mut TABLE)] unit))\n",
    ] {
        let r = check("bad.lisp", body);
        assert_eq!(r.codes(), vec!["E005"], "{body}: {}", r.stderr);
        assert!(
            r.stderr.contains("of module `lib` without {:mut true}"),
            "{body}: {}",
            r.stderr
        );
    }
    let r = check(
        "good.lisp",
        "(defn b [] unit (set! OPEN 3))\n\
         (defn c [] u32 (add.wrap FIXED (index TABLE 1)))\n\
         (defn f [FIXED u32] u32 (let [^:mut x FIXED] (begin (set! x 1) x)))\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn a_long_chain_of_interfaces_is_checked_without_crashing() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("interface-chain");
    std::fs::create_dir_all(&dir).unwrap();
    let run = |n: usize| {
        let mut args = vec!["check".to_string()];
        for k in 0..n {
            let text = if k + 1 < n {
                format!(
                    "(ns m{k})\n(import m{} [T{}])\n(record T{k} [x T{}])\n",
                    k + 1,
                    k + 1,
                    k + 1
                )
            } else {
                format!("(ns m{k})\n(record T{k} [x u32])\n")
            };
            let path = dir.join(format!("m{k}.lisp"));
            std::fs::write(&path, text).unwrap();
            args.push("--interface".into());
            args.push(path.to_str().unwrap().into());
        }
        let source = dir.join(format!("s{n}.lisp"));
        std::fs::write(
            &source,
            "(ns s)\n(import m0 [T0])\n(defn f [p (ptr T0)] unit unit)\n",
        )
        .unwrap();
        args.push(source.to_str().unwrap().into());
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        crate::cap_lisp(&a, "")
    };
    let r = run(20);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = run(40);
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert!(r.codes().contains(&"R010".to_string()), "{}", r.stderr);
    assert!(
        r.stderr.contains("more than 64 nested loads"),
        "{}",
        r.stderr
    );
}

#[test]
fn if_some_leases_the_payload_in_place() {
    let source = "(ns m)\n\
         (defn f [o (lease write (option u32))] unit \
         (if-some [v (borrow-mut (deref o))] (set! (deref v) (add.trap (deref v) 1))))\n\
         (defn g [o (lease read (option u32))] u32 (if-some [v (borrow (deref o))] (deref v) 0))\n";
    let r = lower_with(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    for name in ["f", "g"] {
        let body = function(&r.stdout, name);
        let flag = body
            .iter()
            .position(|l| l.starts_with("(lbu ") && l.contains("(mem ") && l.ends_with(" 0))"))
            .unwrap_or_else(|| panic!("plain {name}: {body:#?}"));
        let base = body[flag]
            .split("(mem ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap();
        assert!(
            body[flag..]
                .iter()
                .any(|l| l.starts_with("(addi ") && l.ends_with(&format!(" {base} 4)"))),
            "plain {name}: {body:#?}"
        );
    }
    let f = function(&r.stdout, "f");
    assert!(
        f.iter()
            .any(|l| l.starts_with("(sw ") && l.contains("(mem ")),
        "plain f writes through v: {f:#?}"
    );
    for (flavour, target, step, bounds, perm) in [
        ("y", "rv64imac", "yaddi", "ybndsrw", "ypermc"),
        (
            "cheriot",
            "rv32emc",
            "cincaddrimm",
            "csetbounds",
            "candperm",
        ),
    ] {
        let r = lower_with(&[&target_of(target, flavour)], source);
        assert_eq!(r.status, 0, "{flavour}: {}", r.stderr);
        for (name, read) in [("f", false), ("g", true)] {
            let body = function(&r.stdout, name);
            let s = body
                .iter()
                .position(|l| l.starts_with(&format!("({step} ")) && l.ends_with(" 4)"))
                .unwrap_or_else(|| panic!("{flavour} {name}: {body:#?}"));
            assert!(body[s + 1].starts_with("(li ") && body[s + 1].ends_with(" 4)"));
            assert!(body[s + 2].starts_with(&format!("({bounds} ")), "{body:#?}");
            assert_eq!(
                body.iter().any(|l| l.starts_with(&format!("({perm} "))),
                read,
                "{flavour} {name}: {body:#?}"
            );
        }
    }
    for (flavour, target) in [("soft-y", "rv64imac"), ("soft-cheriot", "rv32imac")] {
        let r = lower_with(&[&target_of(target, flavour)], source);
        assert_eq!(r.status, 0, "{flavour}: {}", r.stderr);
        for name in ["f", "g"] {
            let body = function(&r.stdout, name);
            assert!(
                body.iter()
                    .any(|l| l.starts_with("(call __cap_soft_narrow_round")),
                "{flavour} {name}: {body:#?}"
            );
        }
    }
}

#[test]
fn methods_and_functions_are_found_through_the_interfaces() {
    let data = root().join("tests/crates/cap-lisp/data/methods");
    let run = |pass: &str, modules: &[&str], text: &str| {
        let mut args = vec![pass.to_string()];
        for m in modules {
            args.push("--interface".to_string());
            args.push(data.join(format!("{m}.lisp")).to_str().unwrap().to_string());
        }
        let args: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        crate::cap_lisp(&args, text)
    };
    let source = "(ns m)\n\
         (import a [T :as S])\n\
         (import r [aid])\n\
         (defn f [t (lease read S)] u32 (add.wrap (S.get t) (aid 1)))\n";
    let checked = run("check", &["a", "b", "r"], source);
    assert_eq!(checked.status, 0, "{}", checked.stderr);
    let lowered = run("lower", &["a", "b", "r"], &checked.stdout);
    assert_eq!(lowered.status, 0, "{}", lowered.stderr);
    let f = function(&lowered.stdout, "f");
    assert!(f.iter().any(|l| l.starts_with("(call T.get ")), "{f:#?}");
    assert!(f.iter().any(|l| l.starts_with("(call helper ")), "{f:#?}");
    let r = run("check", &["a", "b", "c", "r"], source);
    assert_eq!(r.codes(), vec!["E002"], "{}", r.stderr);
    assert!(r.stderr.contains("of `b` and `c`"), "{}", r.stderr);
    let r = run("check", &["a", "d", "r"], source);
    assert_eq!(r.codes(), vec!["E003"], "{}", r.stderr);
    let r = run(
        "check",
        &["common", "flag"],
        "(ns u)\n(import a.common [C])\n(defn f [] u32 (field (index C 0) n))\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn aggregate_constants_are_read_only_data() {
    let interface = root().join("tests/crates/cap-lisp/data/constants/flag.lisp");
    let interface = interface.to_str().unwrap();
    let declaring = "(ns a.flag)\n\
         (record Flag [n u32, k u8])\n\
         (def ^:const C (array Flag 2) (make (array Flag 2) (make Flag {:n 30, :k 1}) (make Flag {:n 2, :k 9})))\n\
         (defn first [] u32 (field (index C 0) n))\n";
    let user = "(ns u)\n(import a.flag [C Flag])\n\
         (defn sum [r (lease read (array Flag 2))] u32 (field (index (deref r) 1) n))\n\
         (defn g [] u32 (sum (borrow C)))\n";
    for (target, flavour, perm) in [
        ("rv64imac", "none", ""),
        ("rv32imac", "none", ""),
        ("rv64imac", "y", "ypermc"),
        ("rv32emc", "cheriot", "candperm"),
        ("rv64imac", "soft-y", ""),
        ("rv32imac", "soft-cheriot", ""),
    ] {
        let r = lower_with(&[&target_of(target, flavour)], declaring);
        assert_eq!(r.status, 0, "{flavour}: {}", r.stderr);
        assert!(
            r.stdout
                .contains("(global a.flag__C {:read-only true} 16 4 bytes)")
                && r.stdout
                    .contains("(bytes [30 0 0 0 1 0 0 0 2 0 0 0 9 0 0 0])"),
            "{flavour}: {}",
            r.stdout
        );
        let r = lower_with(
            &[&target_of(target, flavour), "--interface", interface],
            user,
        );
        assert_eq!(r.status, 0, "{flavour}: {}", r.stderr);
        assert!(
            !r.stdout.contains("(global a.flag__C "),
            "{flavour}: {}",
            r.stdout
        );
        let g = function(&r.stdout, "g");
        assert!(
            g.iter().any(|l| l.contains("(global a.flag__C))")),
            "{flavour}: {g:#?}"
        );
        if !perm.is_empty() {
            assert!(
                g.iter().any(|l| l.starts_with(&format!("({perm} "))),
                "{flavour}: {g:#?}"
            );
        }
    }
}

#[test]
fn a_string_in_a_global_s_value_is_a_static_slice() {
    let with = |name: &str| {
        format!(
            "(ns t)\n\
             (record Flag [name (lease read (slice u8) :region static), id u8])\n\
             (def ^:const ALL (array Flag 1) (make (array Flag 1) (make Flag {{:id 1, :name {name}}})))\n\
             (defn f [] u8 (field (index ALL 0) id))\n"
        )
    };
    for target in [&["rv64imac"][..], &["rv64imacy"][..]] {
        let string = lower_with(target, &with("\"ab\""));
        assert_eq!(string.status, 0, "{target:?}: {}", string.stderr);
        let bytes = lower_with(target, &with("(borrow (subslice (byte-array [97 98]) 0))"));
        assert_eq!(bytes.status, 0, "{target:?}: {}", bytes.stderr);
        assert_eq!(string.stdout, bytes.stdout, "{target:?}");
        assert!(
            string.stdout.contains(
                "(global ALL.1 {:read-only true :private true} 2 1 bytes)\n(bytes [97 98])"
            )
        );
    }
}

#[test]
fn an_enum_s_case_is_a_constant_of_the_enum() {
    let source = "(ns m)\n\
        (enum K i8 [Small -3, Mid 5, Large 7])\n\
        (def ^:const DEFAULT K K.Mid)\n\
        (def g K K.Large)\n\
        (defn pick [k K] i32 (switch k (case K.Small (return 1)) (case K.Mid (return 2)) (default (return 3))))\n\
        (defn f [] K K.Small)\n\
        (defn h [] K DEFAULT)\n";
    for target in [
        &["rv64imac"][..],
        &["rv64imacy"],
        &["rv32emc_xcheriot"],
        &["rv64imac-softcaps"],
    ] {
        let r = lower_with(target, source);
        assert_eq!(r.status, 0, "{target:?}: {}", r.stderr);
        let pick = function(&r.stdout, "pick");
        assert!(has_li(&pick, "-3"), "{target:?}: {pick:#?}");
        assert!(has_li(&pick, "5"), "{target:?}: {pick:#?}");
        assert!(has_li(&function(&r.stdout, "f"), "-3"), "{target:?}");
        assert!(has_li(&function(&r.stdout, "h"), "5"), "{target:?}");
        assert!(r.stdout.contains("(bytes [7])"), "{target:?}: {}", r.stdout);
    }
    let r = cap_lisp(
        &["check"],
        "(ns m)\n(enum K u8 [A 0, B 1])\n(defn f [] K K.C)\n",
    );
    assert_eq!(r.codes(), ["E003"], "{}", r.stderr);
    assert!(
        r.stderr.contains("`K` has no case `C`; its cases are A, B"),
        "{}",
        r.stderr
    );
    let interface = root().join("tests/crates/cap-lisp/data/enums/kinds.lisp");
    let i = interface.to_str().unwrap();
    for (import, name) in [("[K]", "K"), ("[K :as Q]", "Q")] {
        let source = format!(
            "(ns m)\n(import kinds {import})\n\
             (defn f [k {name}] u32 (switch k (case {name}.Large (return 9)) (default (return 0))))\n\
             (defn g [] {name} {name}.Mid)\n"
        );
        let checked = cap_lisp(&["check", "--interface", i], &source);
        assert_eq!(checked.status, 0, "{import}: {}", checked.stderr);
        let r = cap_lisp(&["lower", "--interface", i], &checked.stdout);
        assert_eq!(r.status, 0, "{import}: {}", r.stderr);
        assert!(
            has_li(&function(&r.stdout, "f"), "7"),
            "{import}: {}",
            r.stdout
        );
        assert!(
            has_li(&function(&r.stdout, "g"), "5"),
            "{import}: {}",
            r.stdout
        );
        let bad = cap_lisp(
            &["check", "--interface", i],
            &format!("{source}(defn b [] {name} {name}.Nope)\n"),
        );
        assert_eq!(bad.codes(), ["E003"], "{import}: {}", bad.stderr);
    }
    let source = "(ns m)\n(import kinds [])\n(defn g [] u8 (cast u8 kinds.K.Large))\n";
    let checked = cap_lisp(&["check", "--interface", i], source);
    assert_eq!(checked.status, 0, "{}", checked.stderr);
    let r = cap_lisp(&["lower", "--interface", i], &checked.stdout);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(has_li(&function(&r.stdout, "g"), "7"), "{}", r.stdout);
    let interface = root().join("tests/crates/cap-lisp/data/enums/files.lisp");
    let i = interface.to_str().unwrap();
    let source = "(ns m)\n(import files [File])\n\
        (defn f [] u32 (field File.ERROR index))\n(defn g [] u32 File.LIMIT)\n";
    let checked = cap_lisp(&["check", "--interface", i], source);
    assert_eq!(checked.status, 0, "{}", checked.stderr);
    let r = cap_lisp(&["lower", "--interface", i], &checked.stdout);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        has_addr(&function(&r.stdout, "f"), "(global File.ERROR)"),
        "{}",
        r.stdout
    );
    assert!(has_li(&function(&r.stdout, "g"), "9"), "{}", r.stdout);
}

#[test]
fn a_module_alias_names_the_module_s_types_functions_and_values() {
    let data = root().join("tests/crates/cap-lisp/data/aliases");
    let geo = data.join("geo.lisp");
    let i = geo.to_str().unwrap();
    let run = |source: &str| {
        let checked = cap_lisp(&["check", "--interface", i], source);
        assert_eq!(checked.status, 0, "{source}: {}", checked.stderr);
        let r = cap_lisp(&["lower", "--interface", i], &checked.stdout);
        assert_eq!(r.status, 0, "{source}: {}", r.stderr);
        r.stdout
    };
    for module in ["g", "geo"] {
        let import = if module == "g" {
            "(import geo :as g [])"
        } else {
            "(import geo [])"
        };
        let out = run(&format!(
            "(ns m)\n{import}\n\
             (defn f [p (ptr {module}.P) a u32] u32 ({module}.twice a))\n\
             (defn k [] u32 {module}.K)\n\
             (defn v [] u32 {module}.G)\n\
             (defn o [] u32 (field {module}.ORIGIN x))\n"
        ));
        assert!(
            function(&out, "f")
                .iter()
                .any(|l| l.starts_with("(call twice ")),
            "{out}"
        );
        assert!(has_li(&function(&out, "k"), "4"), "{out}");
        assert!(has_addr(&function(&out, "v"), "(global G)"), "{out}");
        assert!(has_addr(&function(&out, "o"), "(global ORIGIN)"), "{out}");
    }
    let out = run("(ns m)\n(import geo [G :as H])\n(defn v [] u32 H)\n");
    assert!(has_addr(&function(&out, "v"), "(global G)"), "{out}");
    let codes = |source: &str| cap_lisp(&["check", "--interface", i], source).codes();
    assert_eq!(
        codes("(ns m)\n(import geo :as g [])\n(defn f [] u32 g.nope)\n"),
        ["E003"]
    );
    assert_eq!(codes("(ns m)\n(import geo :as geo [])\n"), ["E002"]);
    assert_eq!(codes("(ns m)\n(import geo :as )\n"), ["E002"]);
    let files = root().join("tests/crates/cap-lisp/data/enums/files.lisp");
    let re = data.join("re.lisp");
    let (f, r) = (files.to_str().unwrap(), re.to_str().unwrap());
    let source = "(ns m)\n(import re [File])\n\
        (defn f [] u32 (field File.ERROR index))\n(defn g [] u32 File.LIMIT)\n";
    let checked = cap_lisp(&["check", "--interface", f, "--interface", r], source);
    assert_eq!(checked.status, 0, "{}", checked.stderr);
    let out = cap_lisp(
        &["lower", "--interface", f, "--interface", r],
        &checked.stdout,
    );
    assert_eq!(out.status, 0, "{}", out.stderr);
    assert!(
        has_addr(&function(&out.stdout, "f"), "(global File.ERROR)"),
        "{}",
        out.stdout
    );
    assert!(has_li(&function(&out.stdout, "g"), "9"), "{}", out.stdout);
}

#[test]
fn a_name_too_long_to_keep_is_r010_never_cut() {
    let at_limit = |c: char| c.to_string().repeat(260);
    let (a, b) = (
        format!("{}a", "n".repeat(259)),
        format!("{}b", "n".repeat(259)),
    );
    let source = format!(
        "(ns m)\n(defn {a} [] u32 1)\n(defn {b} [] u32 2)\n(defn f [] u32 (add.wrap ({a}) ({b})))\n"
    );
    let r = lower_with(&["rv64imac"], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let e = cap_lisp(&["emit"], &r.stdout);
    assert_eq!(e.status, 0, "{}", e.stderr);
    assert!(
        e.stdout.contains(&format!("(label {a})")) && e.stdout.contains(&format!("(label {b})"))
    );
    let long = format!("{}x", at_limit('n'));
    let r = cap_lisp(
        &["check"],
        &format!("(ns m)\n(defn {long} [] u32 1)\n(defn g [] u32 2)\n"),
    );
    assert_eq!(r.codes(), ["R010"], "{}", r.stderr);
    assert!(
        r.stderr.contains("a name longer than 260 bytes"),
        "{}",
        r.stderr
    );
    let checked = cap_lisp(&["check"], "(ns m)\n(defn g [] u32 2)\n");
    let r = cap_lisp(
        &["lower"],
        &checked.stdout.replace("defn g ", &format!("defn {long} ")),
    );
    assert_eq!(r.codes(), ["R010"], "{}", r.stderr);
    let lowered = lower_with(&["rv64imac"], "(ns m)\n(defn g [] u32 2)\n").stdout;
    let r = cap_lisp(&["emit"], &lowered.replace(" g ", &format!(" {long} ")));
    assert!(r.codes().contains(&"R010".to_string()), "{}", r.stderr);
    let (f32, f33) = ("f".repeat(260), "f".repeat(261));
    for form in [
        format!("(record R [{f32} u32])"),
        format!("(union U [{f32} u32])"),
        format!("(enum E u8 [{f32} 0])"),
        format!("(variant V [{f32} [], B [{f32} u32]])"),
    ] {
        let r = cap_lisp(&["check"], &format!("(ns m)\n{form}\n"));
        assert_eq!(r.status, 0, "{form}: {}", r.stderr);
        let form = form.replace(&f32, &f33);
        let r = cap_lisp(&["check"], &format!("(ns m)\n{form}\n"));
        let codes = r.codes();
        assert!(
            !codes.is_empty() && codes.iter().all(|c| c == "R010"),
            "{form}: {}",
            r.stderr
        );
        assert!(
            r.stderr.contains("longer than 260 bytes"),
            "{form}: {}",
            r.stderr
        );
    }
    let (fa, fb) = (
        format!("{}a", "f".repeat(40)),
        format!("{}b", "f".repeat(40)),
    );
    let source = format!(
        "(ns m)\n(record R [{fa} u32, {fb} u64])\n\
         (defn g [r (ptr R)] u64 (add.wrap (cast u64 (field (deref r) {fa})) (field (deref r) {fb})))\n"
    );
    let r = lower_with(&["rv64imac"], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let g = function(&r.stdout, "g").join("\n");
    assert!(g.contains(" 0)") && g.contains(" 8)"), "{g}");
}

fn checked_with_n(label: &str, source: &str, n: &str) -> crate::Run {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(label);
    std::fs::create_dir_all(&dir).unwrap();
    let (m_file, n_file) = (dir.join("m.lisp"), dir.join("n.cpi"));
    std::fs::write(&m_file, source).unwrap();
    std::fs::write(&n_file, n).unwrap();
    cap_lisp(
        &[
            "check",
            m_file.to_str().unwrap(),
            "--interface",
            n_file.to_str().unwrap(),
        ],
        "",
    )
}

#[test]
fn an_interface_may_import_back_from_the_module_checked() {
    let m = "(ns m {:edition 2024})\n\
         (record L [x u8])\n\
         (defn f [a (lease read n.H)] u8 (field (field (deref a) l) x))\n";
    let n = "(ns n {:edition 2024})\n\
         (record H [l L])\n\
         (import m [L])\n";
    let checked = checked_with_n("cycle-import", m, n);
    assert_eq!(checked.status, 0, "{}", checked.stderr);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cycle-import");
    let n_file = dir.join("n.cpi");
    let lowered = cap_lisp(
        &["lower", "--interface", n_file.to_str().unwrap()],
        &checked.stdout,
    );
    assert_eq!(lowered.status, 0, "{}", lowered.stderr);
    assert!(lowered.stdout.contains("(lbu "), "{}", lowered.stdout);
    let emitted = cap_lisp(&["emit", "--target", "rv64imac"], &lowered.stdout);
    assert_eq!(emitted.status, 0, "{}", emitted.stderr);

    let qualified = "(ns n {:edition 2024})\n\
         (record H [l m.L])\n";
    let r = checked_with_n("cycle-qualified", m, qualified);
    assert_eq!(r.status, 0, "{}", r.stderr);

    let m_layout = "(ns m {:edition 2024})\n\
         (record L [x u8, y u64])\n\
         (def ^:const S usize (sizeof n.H))\n\
         (record Z [z (array u8 S)])\n\
         (defn g [z (lease read Z)] u8 (index (the (array u8 LENGTH) (field z z)) 0))\n\
         (defn h [a (lease read n.H)] u64 (field (the L (field (deref a) l)) y))\n";
    let n_layout = "(ns n {:edition 2024})\n\
         (record H [b u8, l L])\n\
         (import m [L])\n";
    let r = checked_with_n("cycle-layout", &m_layout.replace("LENGTH", "24"), n_layout);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = checked_with_n("cycle-layout", &m_layout.replace("LENGTH", "23"), n_layout);
    assert_eq!(r.codes(), ["E005"], "{}", r.stderr);
}

#[test]
fn an_interface_may_not_import_back_what_the_module_does_not_make_public() {
    let private = "(ns m {:edition 2024})\n\
         (record L {:private true} [x u8])\n\
         (defn f [a (lease read n.H)] u8 (field (field (deref a) l) x))\n";
    let public = private.replace("(record L {:private true} [", "(record L [");
    for (label, m, n) in [
        (
            "cycle-private",
            private.to_string(),
            "(ns n {:edition 2024})\n(record H [l L])\n(import m [L])\n",
        ),
        (
            "cycle-private-qualified",
            private.to_string(),
            "(ns n {:edition 2024})\n(record H [l m.L])\n",
        ),
        (
            "cycle-missing",
            public,
            "(ns n {:edition 2024})\n(record H [l K])\n(import m [K])\n",
        ),
    ] {
        let r = checked_with_n(label, &m, n);
        assert_ne!(r.status, 0, "{label}");
        assert_eq!(r.codes()[0], "E004", "{label}: {}", r.stderr);
    }
    let r = checked_with_n(
        "cycle-own-qualified",
        "(ns m {:edition 2024})\n(record L {:private true} [x u8])\n(defn f [a (lease read m.L)] u8 (field (deref a) x))\n",
        "(ns n {:edition 2024})\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn string_literals_are_str_in_read_only_globals() {
    let source = "(ns m)\n(defn greeting [] (str :region static) \"hi\")\n(defn size [] usize (count (bytes (greeting))))\n";
    for target in [["rv64imac"], ["rv64imacy"]] {
        let r = lower_with(&target, source);
        assert_eq!(r.status, 0, "{}", r.stderr);
        assert!(r.stdout.contains("greeting.str.1"), "{}", r.stdout);
        assert!(r.stdout.contains(":read-only true"), "{}", r.stdout);
    }
}

#[test]
fn owners_in_variants_are_released_and_unions_hold_none() {
    let source = "(ns m)\n(variant held [some-box [b (own u32)], nothing []])\n(defn f [o (own u32)] unit (let [v (the held (make held [:some-box {:b o}]))] unit) unit)\n";
    let r = lower_with(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "f").join("\n");
    assert!(body.contains("__cap_free"), "{body}");
    let r = lower_with(
        &["rv64imac"],
        "(ns m)\n(defn f [o (own u32)] (result (own u32) u8) (make (result (own u32) u8) [:ok o]))\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    for (member, code) in [
        ("(own u32)", "E005"),
        ("(lease read u32)", "E005"),
        ("(cap u8)", "E005"),
        ("(tuple u32 (own u32))", "E005"),
        ("(ptr u32)", ""),
        ("u64", ""),
    ] {
        let source = format!("(ns m)\n(union u [a {member}, n u32])\n");
        let r = cap_lisp(&["check", "--target", "rv64imacy"], &source);
        let want: Vec<&str> = if code.is_empty() { vec![] } else { vec![code] };
        assert_eq!(r.codes(), want, "{member}: {}", r.stderr);
    }
}

#[test]
fn foreign_globals_and_pointer_order() {
    let source = "(ns m)\n(def ^:extern c/errno i32)\n(defn e [] i32 c/errno)\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.lines().any(|l| l.starts_with("(global errno ")),
        "{}",
        r.stdout
    );
    let e = function(&r.stdout, "e");
    assert!(e.iter().any(|l| l.contains("(global errno)")), "{e:#?}");
    for source in [
        "(ns m)\n(def ^:extern c/errno i32 0)\n",
        "(ns m)\n(def errno i32)\n",
    ] {
        let r = cap_lisp(&["check", "--target", "rv64imac"], source);
        assert_eq!(r.codes(), ["E002"], "{source}: {}", r.stderr);
    }
    let r = cap_lisp(
        &["check", "--target", "rv64imac"],
        "(ns m)\n(defn f [] bool (let [x (the u32 1), y (the u32 2)] (lt (borrow x) (borrow y))))\n",
    );
    assert_eq!(r.codes(), ["E005"], "{}", r.stderr);
    let source = "(ns m)\n\
        (defn below [p (ptr u32), q (ptr u32)] bool (lt p q))\n\
        (defn under [p (lease read u32), q (lease read u32)] bool (ge p q))\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let below = function(&r.stdout, "below");
    assert!(below.iter().any(|l| l.starts_with("(sltu ")), "{below:#?}");
    assert!(!below.iter().any(|l| l.contains(".T01")), "{below:#?}");
    for target in ["rv64imacy", "rv64imac-softcaps"] {
        let r = lower(target, source);
        assert_eq!(r.status, 0, "{target}: {}", r.stderr);
        for name in ["below", "under"] {
            let f = function(&r.stdout, name);
            assert!(
                f.iter()
                    .any(|l| l.starts_with("(bne ") && l.ends_with(".T01)")),
                "{target} {name}: {f:#?}"
            );
        }
    }
    let r = lower("rv64imacy", source);
    let below = function(&r.stdout, "below");
    assert!(
        below.iter().any(|l| l.starts_with("(ybaser ")),
        "{below:#?}"
    );
}

#[test]
fn proposed_answers_in_cap_lisp() {
    let source = "(ns m)\n\
        (defn e [a (lease read (array u32 4))] (lease read u32) (borrow (index (deref a) 2)))\n";
    let r = lower("rv64imacy", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let e = function(&r.stdout, "e");
    assert!(e.iter().any(|l| l.starts_with("(ybndsrw ")), "{e:#?}");
    let r = cap_lisp(
        &["check", "--target", "rv64imac"],
        "(ns m)\n(record w [0 u32, 1 u8])\n(defn f [x w] u8 (field x 1))\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = cap_lisp(
        &["check", "--target", "rv64imac"],
        "(ns m)\n(record w [_0 u32])\n",
    );
    assert_eq!(r.codes(), ["E002"], "{}", r.stderr);
    let explain = std::fs::read_to_string(root().join("tables/explain/T.lisp")).unwrap();
    assert!(explain.contains("lengths differ"));
}

#[test]
fn a_record_with_a_destructor_is_a_by_value_owner() {
    let source = "(ns m)\n(record G {:destructor d} [x u32])\n(declare d [g (ptr G)] unit)\n\
        (declare mk [] G)\n\
        (defn keep [] unit (let [g (the G (mk))] (set! (field g x) 1)))\n\
        (defn give [] G (let [g (the G (mk))] (move g)))\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(call d "), "{}", r.stdout);
    assert!(!r.stdout.contains("__cap_free"), "{}", r.stdout);
    let keep = function(&r.stdout, "keep");
    assert!(
        keep.iter()
            .any(|l| l.starts_with("(beq ") && l.contains(" zero .Lkeep.")),
        "drop flag guard in keep: {keep:#?}"
    );
    let give = function(&r.stdout, "give");
    let clear = give
        .iter()
        .position(|l| l.starts_with("(andi ") && l.ends_with(" zero 255)"))
        .unwrap_or_else(|| panic!("move clears drop flag in give: {give:#?}"));
    let guard = give
        .iter()
        .position(|l| l.starts_with("(beq ") && l.contains(" zero .Lgive."))
        .unwrap_or_else(|| panic!("drop flag guard in give: {give:#?}"));
    assert!(clear < guard, "{give:#?}");
}

#[test]
fn a_rust_drop_types_destructor_runs_at_scope_end() {
    let source = "(ns m)\n(record Guard {:destructor Guard.drop} [n u64])\n\
        (defn Guard.drop [self (lease write Guard)] unit (set! (field self n) 0))\n\
        (defn run [] u64 (let [g (make Guard {:n 3})] (field g n)))\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(call Guard.drop "), "{}", r.stdout);
    assert!(!r.stdout.contains("__cap_free"), "{}", r.stdout);
}

#[test]
fn a_by_value_owner_moves_only_out_of_a_local() {
    let source = "(ns m)\n(record G {:destructor d} [x u32])\n(declare d [g (ptr G)] unit)\n\
        (record H [g G])\n(declare mk [] H)\n\
        (defn take [] G (let [h (the H (mk))] (move (field h g))))\n";
    let r = lower("rv64imac", source);
    assert!(
        r.stderr.contains("error[E005]") && r.stderr.contains("moves only out of a local"),
        "{}",
        r.stderr
    );
}

#[test]
fn block_scope_using_is_dropped() {
    let source = "(ns m {:language :c++})\n(defn f [] i32 (using a.b.g) (using-namespace a.b) (namespace-alias x a.b) 1)\n";
    let r = lower("rv64imac", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(!r.stdout.contains("using"), "{}", r.stdout);
}

#[test]
fn softcaps_slices_and_float_vectors_lower() {
    let slice_src = "(ns m)\n\
        (defn sum2 [s (lease read (slice u32))] u32\n\
          (add.wrap (index s 0) (index (subslice s 1 2) 0)))\n\
        (defn len [s (lease read (slice u32))] usize (count s))\n";
    for target in ["rv64imac-softcaps", "rv32imc-softcaps"] {
        let r = lower_with(&[target], slice_src);
        assert_eq!(r.status, 0, "{target}: {}", r.stderr);
        assert!(
            !r.stderr.contains("F004"),
            "{target} refused softcaps slice: {}",
            r.stderr
        );
    }

    let vec_src = "(ns m)\n\
        (defn vadd4 [a (vec f32 4), b (vec f32 4)] (vec f32 4) (fadd a b))\n\
        (defn vmul2 [a (vec f64 2), b (vec f64 2)] (vec f64 2) (fmul a b))\n";
    let r_scalar = lower("rv64gc", vec_src);
    assert_eq!(r_scalar.status, 0, "rv64gc: {}", r_scalar.stderr);
    let r_rvv = lower("rv64gcv", vec_src);
    assert_eq!(r_rvv.status, 0, "rv64gcv: {}", r_rvv.stderr);
    assert!(
        r_rvv.stdout.contains("vfadd.vv") && r_rvv.stdout.contains("vfmul.vv"),
        "{}",
        r_rvv.stdout
    );
}

#[test]
fn extended_float_fenv_atomic_order_and_capabilities_lower() {
    let fenv_src = "(ns m)\n\
        (defn round [] u32 (fe-get-round))\n\
        (defn setr [m u32] unit (fe-set-round m))\n";
    let r = lower("rv64gc", fenv_src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("csrrs") && r.stdout.contains("frm"),
        "{}",
        r.stdout
    );

    let atomic_src = "(ns m)\n\
        (defn load_acq [p (ptr u32)] u32 (atomic-load ^{:order :acquire} p))\n\
        (defn store_rel [p (ptr u32), v u32] unit (atomic-store ^{:order :release} p v))\n\
        (defn load_rlx [p (ptr u32)] u32 (atomic-load ^{:order :relaxed} p))\n";
    let r = lower("rv64imac", atomic_src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let acq = function(&r.stdout, "load_acq");
    assert!(acq.iter().any(|l| l.contains("fence r rw")), "{acq:#?}");
    let rel = function(&r.stdout, "store_rel");
    assert!(rel.iter().any(|l| l.contains("fence rw w")), "{rel:#?}");
    let rlx = function(&r.stdout, "load_rlx");
    assert!(!rlx.iter().any(|l| l.contains("fence")), "{rlx:#?}");

    let cap_cheriot = "(ns m)\n\
        (defn is_g [p (cap u8)] bool (cap-global? p))\n\
        (defn is_sl [p (cap u8)] bool (cap-store-local? p))\n";
    let r = lower("rv32emc_xcheriot", cap_cheriot);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("cgetperm"), "{}", r.stdout);

    let cap_rvy = "(ns m)\n\
        (defn get_m [p (cap u8)] usize (cap-mode p))\n\
        (defn get_h [p (cap u8)] usize (cap-high-bits p))\n";
    let r = lower("rv64imacy", cap_rvy);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("ymoder") && r.stdout.contains("yhir"),
        "{}",
        r.stdout
    );
}

#[test]
fn static_stack_bounds_elision_preserves_escaping_dynamic_and_uninit_locals() {
    let src = "(ns m)\n\
        (record Pair [a u32 b u32])\n\
        (declare sink [p (ptr u32)] u32)\n\
        (defn elided_struct [x u32] u32\n\
          (let [p (make Pair {:a x :b 7})]\n\
            (add.wrap (field p a) (field p b))))\n\
        (defn escaping_local [x u32] u32\n\
          (let [^:mut v x]\n\
            (sink (addr-of v))))\n\
        (defn dynamic_index_local [i usize] u32\n\
          (let [a (make (array u32 4) 1 2 3 4)]\n\
            (index a i)))\n\
        (defn subobject_field_addr [x u32] u32\n\
          (let [^:mut p (make Pair {:a x :b 9})]\n\
            (sink (addr-of (field p b)))))\n\
        (defn uninit_conditional_local [c bool] u32\n\
          (let [^:mut p (the Pair (uninit Pair))]\n\
            (if c (set! (field p a) 5) (set! (field p a) 6))\n\
            (field p a)))\n";
    for (target, bound_op) in [("rv64imacy", "ybnds"), ("rv32emc_xcheriot", "csetbounds")] {
        let r = lower(target, src);
        assert_eq!(r.status, 0, "{target}: {}", r.stderr);
        let elided = function(&r.stdout, "elided_struct");
        assert!(
            !elided.iter().any(|l| l.contains(bound_op)),
            "{target} failed to elide bounds on non-escaping entry-init struct:\n{elided:#?}"
        );
        for kept in [
            "escaping_local",
            "dynamic_index_local",
            "subobject_field_addr",
            "uninit_conditional_local",
        ] {
            let lines = function(&r.stdout, kept);
            let promoted_no_slot =
                kept == "uninit_conditional_local" && !lines.iter().any(|l| l.starts_with("(slot "));
            assert!(
                promoted_no_slot || lines.iter().any(|l| l.contains(bound_op)),
                "{target} unsafely elided bounds in {kept}:\n{lines:#?}"
            );
        }
    }
}

#[test]
fn cpp_const_pointer_globals_stay_writable_for_cap_relocs_while_scalars_stay_rodata() {
    let src = "\
(ns m)\n\
(def ^{:static true, :private true, :cpp/const [0]} str.1 (array u8 4) (make (array u8 4) 104 105 0 0))\n\
(def ^{:cpp/const [0]} scalar_const u32 42)\n\
(def ^{:cpp/const [0]} ptr_table (array (ptr u8) 1) (make (array (ptr u8) 1) (addr-of (index str.1 0))))\n\
(defn helper [] i32 7)\n\
(def ^{:cpp/const [0]} fn_const (fn [] i32) helper)\n";
    for target in ["rv64imacy", "rv32emc_xcheriot"] {
        let r = lower(target, src);
        assert_eq!(r.status, 0, "{target}: {}", r.stderr);
        let str_line = r
            .stdout
            .lines()
            .find(|l| l.starts_with("(global str.1 "))
            .unwrap_or("");
        assert!(
            str_line.contains(":read-only true"),
            "{target}: string literal must stay read-only:\n{}",
            r.stdout
        );
        let scalar_line = r
            .stdout
            .lines()
            .find(|l| l.starts_with("(global scalar_const "))
            .unwrap_or("");
        assert!(
            scalar_line.contains(":read-only true"),
            "{target}: scalar :cpp/const global must stay read-only:\n{}",
            r.stdout
        );
        let ptr_line = r
            .stdout
            .lines()
            .find(|l| l.starts_with("(global ptr_table "))
            .unwrap_or("");
        let fn_line = r
            .stdout
            .lines()
            .find(|l| l.starts_with("(global fn_const "))
            .unwrap_or("");
        if target == "rv64imacy" {
            assert!(
                !ptr_line.contains(":read-only true"),
                "{target}: pointer-bearing :cpp/const global must NOT be read-only (:rodata-cap-relocs :forbidden):\n{}",
                r.stdout
            );
            assert!(
                !fn_line.contains(":read-only true"),
                "{target}: function-pointer :cpp/const global must NOT be read-only (:rodata-cap-relocs :forbidden):\n{}",
                r.stdout
            );
        } else {
            assert!(
                ptr_line.contains(":read-only true"),
                "{target}: pointer-bearing :cpp/const global must be read-only (:rodata-cap-relocs :loader):\n{}",
                r.stdout
            );
            assert!(
                fn_line.contains(":read-only true"),
                "{target}: function-pointer :cpp/const global must be read-only (:rodata-cap-relocs :loader):\n{}",
                r.stdout
            );
        }
    }
}

#[test]
fn empty_destructor_omits_drop_flag_and_call() {
    let source = "(ns m {:language :c++})\n\
        (record Guard {:repr :c, :destructor Guard.dtor} [])\n\
        (declare Guard.dtor [this (ptr Guard)] unit)\n\
        (defn Guard.dtor {:private true} [this (ptr Guard)] unit (begin))\n\
        (defn run [] i32 (let [^:mut g (the Guard (uninit Guard))] 42))\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "run");
    assert!(
        !body.iter().any(|l| l.contains("Guard.dtor")),
        "empty destructor must not emit a call: {body:#?}"
    );
    assert!(
        !body.iter().any(|l| l.starts_with("(beq ")),
        "empty destructor must not emit a drop-flag guard: {body:#?}"
    );
}

#[test]
fn cpp_leaf_always_inline_defined_after_caller_is_inlined() {
    let source = "(ns m {:language :c++})\n\
        (declare helper [p (ptr u32)] unit)\n\
        (defn caller [p (ptr u32)] unit (helper p))\n\
        (defn helper {:cpp/in-class true, :inline :always} [p (ptr u32)] unit (set! (deref p) (the u32 0)))\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "caller");
    assert!(
        !body.iter().any(|l| l.contains("(call helper")),
        "C++ leaf :inline :always defined after caller must be inlined: {body:#?}"
    );
}

#[test]
fn let_scalar_slot_reuses_popped_initializer_temp_space() {
    let source = "(ns m {:language :c++})\n\
        (record Big [a u32, b u32, c u32, d u32])\n\
        (declare take_big [p (lease read Big)] u32)\n\
        (declare use_ptr [p (ptr u32)] u32)\n\
        (defn run [] u32\n\
          (let [^:mut x (let [tmp (make Big {:a 1, :b 2, :c 3, :d 4})] (take_big (borrow tmp)))]\n\
            (use_ptr (addr-of x))))\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "run");
    let slot_x = body
        .iter()
        .position(|l| l.starts_with("(slot x"))
        .expect("expected slot for x");
    let pop_pos = body
        .iter()
        .position(|l| *l == "(scope-pop)")
        .expect("expected scope-pop for initializer");
    assert!(
        pop_pos < slot_x,
        "scalar let slot x must be emitted after initializer scope-pop so it reuses temp stack space: {body:#?}"
    );
}

#[test]
fn pre_inline_chained_constexpr_defined_after_caller() {
    let source = "(ns m {:language :c++})\n\
        (declare cxx/_Z4log2ILj4EEjv [] usize)\n\
        (defn caller [x usize] usize (shr.mask x (cxx/_Z4log2ILj4EEjv)))\n\
        (declare cxx/_Z4log2ILj2EEjv [] usize)\n\
        (defn cxx/_Z4log2ILj4EEjv {:cpp/template true, :const true} [] usize\n\
          (return (add.wrap (the usize 1) (cxx/_Z4log2ILj2EEjv))))\n\
        (declare cxx/_Z4log2ILj1EEjv [] usize)\n\
        (defn cxx/_Z4log2ILj2EEjv {:cpp/template true, :const true} [] usize\n\
          (return (add.wrap (the usize 1) (cxx/_Z4log2ILj1EEjv))))\n\
        (defn cxx/_Z4log2ILj1EEjv {:cpp/template true, :const true} [] usize\n\
          (return (the usize 0)))\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "caller");
    assert!(
        !body.iter().any(|l| l.contains("(call _Z4log2")),
        "chained constexpr templates defined after caller must be pre-inlined: {body:#?}"
    );
}

#[test]
fn nrvo_elides_cpp_constructor_deref_addr_of_temp_slot() {
    let source = "(ns m {:language :c++})\n\
        (record Cap {:repr :c} [p (ptr u8)])\n\
        (declare Cap.init [this (ptr Cap) {:initializes true}, p (ptr u8)] unit)\n\
        (declare use_cap [c (ptr Cap)] unit)\n\
        (defn run [p (ptr u8)] unit\n\
          (let [^:mut dst (the Cap (begin\n\
            (let [^:mut __cap_tmp.1 (the Cap (uninit Cap))]\n\
              (deref (begin (Cap.init (addr-of __cap_tmp.1) p) (addr-of __cap_tmp.1))))))]\n\
            (use_cap (addr-of dst))))\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "run");
    assert!(
        !body.iter().any(|l| l.starts_with("(slot __cap_tmp.1")),
        "NRVO must construct directly into dst without allocating __cap_tmp.1: {body:#?}"
    );
}

#[test]
fn pre_inline_chained_member_ctor_calling_undeclared_always_inline_clear() {
    let source = "(ns m {:language :c++})\n\
        (record Hdr {:repr :c} [val u32, flag bool])\n\
        (declare cxx/_ZN3HdrC1Eb [this (ptr Hdr), f bool] unit)\n\
        (defn make_hdr [p (ptr Hdr)] unit\n\
          (cxx/_ZN3HdrC1Eb p true))\n\
        (declare cxx/_ZN3Hdr5clearEv [this (ptr Hdr)] unit)\n\
        (defn cxx/_ZN3HdrC1Eb {:cpp/in-class true} [this (ptr Hdr), f bool] unit\n\
          (begin (cxx/_ZN3Hdr5clearEv this) (set! (field (deref this) flag) f)))\n\
        (defn cxx/_ZN3Hdr5clearEv {:cpp/in-class true, :inline :always} [this (ptr Hdr)] unit\n\
          (set! (field (deref this) val) (the u32 0)))\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "make_hdr");
    assert!(
        !body.iter().any(|l| l.contains("(call _ZN3Hdr")),
        "Hdr(bool) calling forward-defined always_inline clear() must be pre-inlined into make_hdr: {body:#?}"
    );
}

#[test]
fn unsigned_bit_mask_shift_and_const_call_shift_avoid_extra_spills() {
    let source = "(ns m {:language :c++})\n\
        (declare cxx/_Z4log2ILj8EEjv [] usize)\n\
        (defn mask_and_shift [x u32] u32\n\
          (let [s (and (shr.trap x (cxx/_Z4log2ILj8EEjv)) (the u32 31))]\n\
            (shl.trap (and (the u32 1) (shr.trap (not (the u32 0)) s)) s)))\n\
        (defn cxx/_Z4log2ILj8EEjv {:cpp/template true, :const true} [] usize\n\
          (return (the usize 3)))\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "mask_and_shift");
    assert!(
        body.iter().any(|l| l.starts_with("(srli ") && l.ends_with(" 3)")),
        "expected const nullary shift amount to fold into srli 3: {body:#?}"
    );
    assert!(
        !body.iter().any(|l| l.starts_with("(xori ")),
        "expected unsigned 1u << s mask pattern to skip redundant ~0 >> s: {body:#?}"
    );
}

#[test]
fn cheriot_void_tail_call_frees_frame_before_jump() {
    let source = "(ns m {:compartment \"alloc\"})\n\
        (declare small [p (ptr u8), s usize] unit)\n\
        (declare large [p (ptr u8), s usize] unit)\n\
        (defn dispatch [p (ptr u8), s usize] unit\n\
          (if (lt s (the usize 64)) (small p s) (large p s)))\n";
    let r = crate::cap_lisp(&["--target", "rv32emc_xcheriot"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(cjal zero small)") && r.stdout.contains("(cjal zero large)"),
        "expected CHERIoT same-compartment void tail calls to emit cjal zero:\n{}",
        r.stdout
    );
}

#[test]
fn pre_inline_let_uninit_proxy_and_skip_undeclared_nonvoid() {
    let source = "(ns m {:language :c++})\n\
        (record Proxy {:repr :c} [p (ptr u32)])\n\
        (declare cxx/_ZN3Box5proxyEv [this (ptr u32)] Proxy)\n\
        (defn cxx/_ZN3Box6helperEv {:cpp/in-class true, :inline :always} [this (ptr u32)] Proxy\n\
          (return (cxx/_ZN3Box5proxyEv this)))\n\
        (defn use_proxy {:inline :always} [p (ptr u32)] Proxy\n\
          (return (cxx/_ZN3Box6helperEv p)))\n\
        (declare cxx/_ZN5ProxyC1EPj [this (ptr Proxy) {:initializes true}, p (ptr u32)] unit)\n\
        (defn cxx/_ZN3Box5proxyEv {:cpp/in-class true} [this (ptr u32)] Proxy\n\
          (return (begin\n\
            (let [^:mut tmp (the Proxy (uninit Proxy))]\n\
              (cxx/_ZN5ProxyC1EPj (addr-of tmp) this)\n\
              (move tmp)))))\n\
        (defn cxx/_ZN5ProxyC1EPj {:cpp/in-class true} [this (ptr Proxy) {:initializes true}, p (ptr u32)] unit\n\
          (set! (field (deref this) p) p))\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "use_proxy");
    assert!(
        !body.iter().any(|l| l.contains("(call _ZN3Box5proxyEv")),
        "expected let+uninit proxy getter to pre-inline into use_proxy: {body:#?}"
    );

    let fwd_nonvoid = "(ns m {:language :c++})\n\
        (record Arr {:repr :c} [elems (array u8 10)])\n\
        (declare cxx/_ZN3Arr3endEv [this (ptr Arr)] (ptr u8))\n\
        (defn caller [a (ptr Arr)] (ptr u8)\n\
          (return (cxx/_ZN3Arr3endEv a)))\n\
        (declare cxx/_ZN3Arr4dataEv [this (ptr Arr)] (ptr u8))\n\
        (defn cxx/_ZN3Arr3endEv {:cpp/in-class true} [this (ptr Arr)] (ptr u8)\n\
          (return (addr-of (index (cxx/_ZN3Arr4dataEv this) (the u32 10)))))\n\
        (defn cxx/_ZN3Arr4dataEv {:cpp/in-class true} [this (ptr Arr)] (ptr u8)\n\
          (return (addr-of (index (field (deref this) elems) 0))))\n";
    let r2 = lower("rv32emc_xcheriot", fwd_nonvoid);
    assert_eq!(r2.status, 0, "{}", r2.stderr);

    let always_let = "(ns m {:language :c++})\n\
        (record Wrap {:repr :c} [p (ptr u32)])\n\
        (declare cxx/_ZN3Box4bodyEv [this (ptr u32)] Wrap)\n\
        (defn outer [p (ptr u32)] Wrap\n\
          (return (cxx/_ZN3Box4bodyEv p)))\n\
        (declare cxx/_ZN3Box3getEv [this (ptr u32)] (ptr u32))\n\
        (defn cxx/_ZN3Box4bodyEv {:cpp/in-class true, :inline :always} [this (ptr u32)] Wrap\n\
          (return (begin\n\
            (let [^:mut tmp (the Wrap (uninit Wrap))]\n\
              (set! (field tmp p) (cxx/_ZN3Box3getEv this))\n\
              (move tmp)))))\n\
        (defn cxx/_ZN3Box3getEv {:cpp/in-class true} [this (ptr u32)] (ptr u32)\n\
          (return this))\n";
    let r3 = lower("rv32emc_xcheriot", always_let);
    assert_eq!(r3.status, 0, "{}", r3.stderr);
    let body3 = function(&r3.stdout, "outer");
    assert!(
        !body3.iter().any(|l| l.contains("(call _ZN3Box4bodyEv")),
        "expected :inline :always let+uninit body calling undeclared getter to pre-inline into outer: {body3:#?}"
    );
}

#[test]
fn write_lease_return_does_not_alias_read_lease_param_in_shared_region() {
    let source = "(ns m {:language :c++})\n\
        (record Box {:repr :c} [v u32])\n\
        (declare assign [dst (lease write Box :region r0), src (lease read Box :region r0)] (lease write Box :region r0))\n\
        (defn run [dst (lease write Box)] unit\n\
          (let [^:mut tmp (the Box (make Box {:v (the u32 7)}))]\n\
            (deref (assign dst (borrow tmp))))\n\
          unit)\n";
    let r = cap_lisp(&["check", "--target", "rv32emc_xcheriot"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn cheriot_rematerializes_spilled_slot_address_without_stack_spill() {
    let lowered = "(ns remat {:stage :lowered})\n\
        (declare sink [a (ptr u8) b (ptr u8) c (ptr u8)] unit)\n\
        (declare side [] unit)\n\
        (function f {})\n\
        (result none 0)\n\
        (slot x 8 8)\n\
        (addr %c1 (slot x 0))\n\
        (call side [] [])\n\
        (call sink [(cap %c1) (cap %c1) (cap %c1)] [])\n\
        (return)\n\
        (end-function f)\n";
    let r = cap_lisp(&["emit", "--target", "rv32emc_xcheriot"], lowered);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(cincaddrimm sp sp -16)"),
        "expected 16B frame (8B ra + 8B slot x, 0B cap spill) when %c1 is rematerialized:\n{}",
        r.stdout
    );
    assert!(
        !r.stdout.contains("(sc a0 (mem sp 16))"),
        "spilled slot address %c1 should not be stored to a cap spill slot:\n{}",
        r.stdout
    );
}

#[test]
fn cap_ref_let_inside_begin_keeps_slot_alive_for_enclosing_call() {
    let source = "(ns m {:language :c++})\n\
        (record Lam {:repr :c} [p (ptr u8)])\n\
        (record Wrap {:repr :c, :regions [a]} [v (ptr u8), f (lease write Lam :region a)])\n\
        (declare init_wrap [w (ptr Wrap) {:initializes true}, l (lease write Lam)] unit)\n\
        (declare use_wrap [w Wrap] i32)\n\
        (defn f [s (ptr u8)] i32\n\
          (let [^:mut __cap_tmp.1 (the Wrap (uninit Wrap))]\n\
            (return (use_wrap (deref (begin\n\
              (let [^:mut __cap_ref.1 (make Lam {:p s})]\n\
                (init_wrap (addr-of __cap_tmp.1) (borrow-mut __cap_ref.1)))\n\
              (addr-of __cap_tmp.1)))))))\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "f");
    let init_call = position(&body, "(call init_wrap ");
    let use_call = position(&body, "(call use_wrap ");
    assert!(
        !body[init_call..use_call].contains(&"(scope-pop)"),
        "__cap_ref.1 slot must not be popped between init_wrap and enclosing call use_wrap: {body:#?}"
    );
}

#[test]
fn cap_value_ctor_proxy_pre_inlines_before_definition() {
    let source = "(ns m {:language :c++})\n\
        (record CHERI.Capability<cLb0E> {:repr :c} [ptr (ptr u8)])\n\
        (record CHERI.Capability<cLb0E>.AddressProxy {:repr :c} [cap (ptr CHERI.Capability<cLb0E>)])\n\
        (declare cxx/_ZN5CHERI10CapabilityIcLb0EE7addressEv [this (ptr CHERI.Capability<cLb0E>)] CHERI.Capability<cLb0E>.AddressProxy)\n\
        (defn caller [p (ptr u8)] (ptr CHERI.Capability<cLb0E>)\n\
          (let [^:mut c (make CHERI.Capability<cLb0E> {:ptr p})]\n\
            (let [^:mut px (cxx/_ZN5CHERI10CapabilityIcLb0EE7addressEv (addr-of c))]\n\
              (return (field px cap)))))\n\
        (defn cxx/_ZN5CHERI10CapabilityIcLb0EE12AddressProxyC1ERS1_ {:cpp/in-class true} [this (ptr CHERI.Capability<cLb0E>.AddressProxy) {:initializes true}, c (lease write CHERI.Capability<cLb0E>)] unit\n\
          (set! (field (deref this) cap) (addr-of (deref c))))\n\
        (defn cxx/_ZN5CHERI10CapabilityIcLb0EE7addressEv {:cpp/in-class true} [this (ptr CHERI.Capability<cLb0E>)] CHERI.Capability<cLb0E>.AddressProxy\n\
          (return (begin\n\
            (let [^:mut __cap_tmp.1 (the CHERI.Capability<cLb0E>.AddressProxy (uninit CHERI.Capability<cLb0E>.AddressProxy))]\n\
              (cxx/_ZN5CHERI10CapabilityIcLb0EE12AddressProxyC1ERS1_ (addr-of __cap_tmp.1) (borrow-mut (deref this)))\n\
              (move __cap_tmp.1)))))\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "caller");
    assert!(
        !body
            .iter()
            .any(|l| l.contains("(call _ZN5CHERI10CapabilityIcLb0EE7addressEv")),
        "expected Capability::address() proxy ctor to pre-inline into caller: {body:#?}"
    );
}

#[test]
fn cpp_constexpr_single_arg_function_auto_inlines() {
    let source = "(ns m {:language :c++})\n\
        (defn cxx/_ZN5utils13bytes_to_bitsEj {:cpp/name \"utils.bytes_to_bits\", :const true} [in usize] usize\n\
          (return (mul.wrap in (the usize 8))))\n\
        (defn caller [n usize] usize\n\
          (return (cxx/_ZN5utils13bytes_to_bitsEj n)))\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "caller");
    assert!(
        !body
            .iter()
            .any(|l| l.contains("(call _ZN5utils13bytes_to_bitsEj")),
        "expected C++ constexpr bytes_to_bits to auto-inline into caller: {body:#?}"
    );
}

#[test]
fn cheriot_aliases_single_def_spilled_cap_cmove_without_extra_spill() {
    let lowered = "(ns alias {:stage :lowered})\n\
        (declare mk [] (ptr u8))\n\
        (declare sink [a (ptr u8) b (ptr u8)] unit)\n\
        (function f {})\n\
        (result none 0)\n\
        (call mk [] [(cap %c1)])\n\
        (cmove %c2 %c1)\n\
        (call sink [(cap %c1) (cap %c2)] [])\n\
        (return)\n\
        (end-function f)\n";
    let r = cap_lisp(&["emit", "--target", "rv32emc_xcheriot"], lowered);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(cincaddrimm sp sp -16)"),
        "expected 16B frame (8B ra + 8B shared cap spill, 0B duplicate spill) when %c2 aliases %c1:\n{}",
        r.stdout
    );
    assert!(
        !r.stdout.contains("(mem sp 16)"),
        "aliased %c2 should reuse %c1 spill slot at sp+8 instead of sp+16:\n{}",
        r.stdout
    );
}

#[test]
fn cheriot_propagates_single_def_cap_and_int_copies_before_regalloc() {
    let source = "(ns m {:language :c++})\n\
        (declare mk [] (ptr u8))\n\
        (declare sink [a (ptr u8), b (ptr u8)] unit)\n\
        (defn f [] unit\n\
          (let [^:mut p (mk)]\n\
            (let [^:mut q p]\n\
              (sink p q)))\n\
          unit)\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "f");
    assert!(
        !body.iter().any(|l| l.contains("%c2")),
        "copy q = p should propagate to a single capability virtual register:\n{body:#?}"
    );
}

#[test]
fn cheriot_folds_nonescaping_cap_slot_addrs_and_promotes_to_vreg() {
    let source = "(ns m {:language :c++})\n\
        (record CapWrap {:repr :c} [p (ptr u8)])\n\
        (declare mk [] (ptr u8))\n\
        (declare sink [a (ptr u8)] unit)\n\
        (defn f [] unit\n\
          (let [^:mut w (make CapWrap {:p (mk)})]\n\
            (sink (field w p)))\n\
          unit)\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let body = function(&r.stdout, "f");
    assert!(
        !body.iter().any(|l| l.starts_with("(slot w ")),
        "non-escaping 8B capability wrapper slot w should fold & promote to vreg:\n{body:#?}"
    );
}

#[test]
fn cheriot_packs_nonoverlapping_stack_slots_by_live_range() {
    let lowered = "(ns pack {:stage :lowered})\n\
        (declare sink [p (ptr u8)] unit)\n\
        (function f {})\n\
        (result none 0)\n\
        (slot a 16 8)\n\
        (slot b 16 8)\n\
        (lc a0 (slot a 0))\n\
        (sc a0 (slot a 8))\n\
        (lc a0 (slot b 0))\n\
        (sc a0 (slot b 8))\n\
        (return)\n\
        (end-function f)\n";
    let r = cap_lisp(&["emit", "--target", "rv32emc_xcheriot"], lowered);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(cincaddrimm sp sp -16)"),
        "two non-overlapping 16B slots a and b should color to the same 16B frame:\n{}",
        r.stdout
    );
}

#[test]
fn cheriot_cse_pure_capability_is_valid_but_not_is_valid_temporal() {
    let source = "(ns m {:language :c++})\n\
        (record CHERI.Capability<PvLb0E> {:repr :c} [ptr (ptr u8)])\n\
        (declare side [p (ptr u8)] unit)\n\
        (defn cxx/_ZN5CHERI10CapabilityIPvLb0EEC1ES1_ {:cpp/in-class true} [this (lease write CHERI.Capability<PvLb0E>) {:initializes true}, p (ptr u8)] unit\n\
          (set! (field (deref this) ptr) p))\n\
        (defn cxx/_ZNK5CHERI10CapabilityIPvLb0EE8is_validEv {:cpp/in-class true} [this (ptr CHERI.Capability<PvLb0E>)] bool\n\
          (return (cap-valid? (field (deref this) ptr))))\n\
        (defn cxx/_ZNK5CHERI10CapabilityIPvLb0EE17is_valid_temporalEv {:cpp/in-class true} [this (ptr CHERI.Capability<PvLb0E>)] bool\n\
          (return (cap-valid? (field (deref this) ptr))))\n\
        (defn check_pure [p (ptr u8)] bool\n\
          (let [^:mut child p]\n\
            (let [^:mut t1 (let [^:mut __cap_tmp.1 (the CHERI.Capability<PvLb0E> (uninit CHERI.Capability<PvLb0E>))]\n\
              (cxx/_ZNK5CHERI10CapabilityIPvLb0EE8is_validEv (begin (cxx/_ZN5CHERI10CapabilityIPvLb0EEC1ES1_ (borrow-mut __cap_tmp.1) child) (addr-of __cap_tmp.1))))]\n\
              (side child)\n\
              (let [^:mut t2 (let [^:mut __cap_tmp.2 (the CHERI.Capability<PvLb0E> (uninit CHERI.Capability<PvLb0E>))]\n\
                (cxx/_ZNK5CHERI10CapabilityIPvLb0EE8is_validEv (begin (cxx/_ZN5CHERI10CapabilityIPvLb0EEC1ES1_ (borrow-mut __cap_tmp.2) child) (addr-of __cap_tmp.2))))]\n\
                (return (and t1 t2))))))\n\
        (defn check_temporal [p (ptr u8)] bool\n\
          (let [^:mut child p]\n\
            (let [^:mut t1 (let [^:mut __cap_tmp.3 (the CHERI.Capability<PvLb0E> (uninit CHERI.Capability<PvLb0E>))]\n\
              (cxx/_ZNK5CHERI10CapabilityIPvLb0EE17is_valid_temporalEv (begin (cxx/_ZN5CHERI10CapabilityIPvLb0EEC1ES1_ (borrow-mut __cap_tmp.3) child) (addr-of __cap_tmp.3))))]\n\
              (side child)\n\
              (let [^:mut t2 (let [^:mut __cap_tmp.4 (the CHERI.Capability<PvLb0E> (uninit CHERI.Capability<PvLb0E>))]\n\
                (cxx/_ZNK5CHERI10CapabilityIPvLb0EE17is_valid_temporalEv (begin (cxx/_ZN5CHERI10CapabilityIPvLb0EEC1ES1_ (borrow-mut __cap_tmp.4) child) (addr-of __cap_tmp.4))))]\n\
                (return (and t1 t2))))))\n";
    let r = lower("rv32emc_xcheriot", source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let pure = function(&r.stdout, "check_pure");
    let pure_tags = pure.iter().filter(|l| l.starts_with("(cgettag ")).count();
    assert_eq!(
        pure_tags, 1,
        "pure Capability::is_valid() on unmodified local should CSE to 1 cgettag:\n{pure:#?}"
    );
    let temp = function(&r.stdout, "check_temporal");
    let temp_tags = temp.iter().filter(|l| l.starts_with("(cgettag ")).count();
    assert_eq!(
        temp_tags, 2,
        "Capability::is_valid_temporal() must NOT be CSE'd:\n{temp:#?}"
    );
}

#[test]
fn static_inline_void_inlines_into_init_caller_and_drops_out_of_line_section() {
    let source = "(ns linux_init {:language :c})\n\
        (def ^:mut initcall_debug i32 0)\n\
        (def ^:mut initcall_calltime i64 0)\n\
        (declare trace_initcall_start_cb {:section \".init.text\"} [t (ptr i64), f i64] unit)\n\
        (defn do_trace_initcall_start {:private true} [f i64] unit\n\
          (if (eq initcall_debug 0) (return))\n\
          (trace_initcall_start_cb (addr-of initcall_calltime) f))\n\
        (defn do_trace_initcall_level {:private true, :inline :hint} [lvl i64] unit\n\
          (if (eq initcall_debug 0) (return))\n\
          (trace_initcall_start_cb (addr-of initcall_calltime) lvl))\n\
        (defn do_one_initcall {:section \".init.text\"} [f i64] i32\n\
          (do_trace_initcall_start f)\n\
          (do_trace_initcall_level f)\n\
          (return 0))\n";
    let lowered = lower("rv64imac", source);
    assert_eq!(lowered.status, 0, "{}", lowered.stderr);
    let caller = function(&lowered.stdout, "do_one_initcall");
    assert!(
        caller
            .iter()
            .any(|l| l.contains("trace_initcall_start_cb")),
        "do_trace_initcall_start must be inlined into do_one_initcall:\n{caller:#?}"
    );
    assert!(
        !caller.iter().any(|l| l.contains("do_trace_initcall_start")
            || l.contains("do_trace_initcall_level")),
        "do_one_initcall must not keep an out-of-line call to do_trace_initcall_*:\n{caller:#?}"
    );
    let emitted = cap_lisp(
        &[
            "emit",
            "--target",
            "rv64imac",
            "--function-sections",
        ],
        &lowered.stdout,
    );
    assert_eq!(emitted.status, 0, "{}", emitted.stderr);
    assert!(
        !emitted.stdout.contains("do_trace_initcall_start")
            && !emitted.stdout.contains("do_trace_initcall_level"),
        "dead-stripped static inline void helpers must not emit out-of-line .text sections:\n{}",
        emitted.stdout
    );
    assert!(
        emitted.stdout.contains("do_one_initcall")
            && emitted.stdout.contains("trace_initcall_start_cb"),
        "caller in .init.text must directly reference trace_initcall_start_cb:\n{}",
        emitted.stdout
    );
}
