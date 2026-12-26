// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::root;

fn golden(target: &str) -> String {
    let path = root().join("tests/crates/cap-lisp/data/select/selection.lisp");
    let source = std::fs::read_to_string(&path).unwrap();
    let r = crate::lower::lower_with(&[target], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let golden = path.with_file_name(format!("selection.{target}.lowered"));
    crate::bless(&golden, &r.stdout);
    let expected = std::fs::read_to_string(&golden).unwrap();
    assert_eq!(r.stdout, expected, "{} differs", golden.display());
    r.stdout
}

fn mnemonics(text: &str) -> Vec<String> {
    const FORMS: [&str; 11] = [
        "module",
        "function",
        "end-function",
        "param",
        "result",
        "slot",
        "label",
        "addr",
        "call",
        "return",
        "declare",
    ];
    text.lines()
        .filter_map(|l| l.strip_prefix('('))
        .map(|l| l.split([' ', ')']).next().unwrap().to_string())
        .filter(|m| !FORMS.contains(&m.as_str()))
        .collect()
}

#[test]
fn andn_is_selected_only_with_zbb() {
    assert!(golden("rv64imac_zbb").contains("(andn a1 a2 a0)"));
    let plain = golden("rv64imac");
    assert!(!mnemonics(&plain).contains(&"andn".to_string()));
    assert!(plain.contains("(xori a1 a0 -1)\n(and a0 a2 a1)"));
}

#[test]
fn a_vector_without_v_is_a_scalar_loop_and_with_v_has_vsetvli() {
    for target in ["rv64imac", "rv64imac_zbb"] {
        let text = golden(target);
        assert!(text.contains("(addw s3 s1 s2)"), "{target}");
        assert!(
            !mnemonics(&text).iter().any(|m| m.starts_with('v')),
            "{target}"
        );
    }
    let v = golden("rv64gcv");
    let lines: Vec<&str> = v.lines().collect();
    let set = lines
        .iter()
        .position(|l| l.starts_with("(vsetvli "))
        .unwrap();
    let add = lines
        .iter()
        .position(|l| l.starts_with("(vadd.vv "))
        .unwrap();
    assert!(set < add);
    assert_eq!(lines[set], "(vsetvli a4 s1 e32 m1 ta ma)");
    assert!(lines[set + 1].starts_with("(vle32.v "));
    assert!(lines[add + 1].starts_with("(vse32.v "));
    let table = std::fs::read_to_string(root().join("tables/vector/integer.lisp")).unwrap();
    assert!(
        table
            .lines()
            .filter(|l| !l.starts_with(";;"))
            .all(|l| !l.contains("vsetvli"))
    );
}

#[test]
fn kernel_flags_leave_no_float_or_vector_instruction() {
    let text = golden("rv64imac");
    for m in mnemonics(&text) {
        assert!(
            !(m.starts_with('v') || (m.starts_with('f') && m != "fence")),
            "{m} on rv64imac"
        );
    }
    assert!(text.contains("(call __adddf3 [(int a2) (int a3)] (int a0))"));
}

#[test]
fn vector_operations_without_a_row_are_f004() {
    for (ty, body, text) in [
        (
            "(vec i32 8)",
            "(add.trap a b)",
            "a vector operation other than .wrap",
        ),
        (
            "(vec u8 8)",
            "(add.wrap a b)",
            "no vector row for `add` on u8",
        ),
    ] {
        let source = format!("(ns m)\n(defn v [a {ty}, b {ty}] {ty} {body})\n");
        let checked = crate::cap_lisp(&["check", "--target", "rv64imac"], &source);
        assert_eq!(checked.status, 0, "{}", checked.stderr);
        let r = crate::cap_lisp(&["lower", "--target", "rv64imac"], &checked.stdout);
        assert_eq!(r.codes(), ["F004"], "{body}: {}", r.stderr);
        assert!(r.stderr.contains(text), "{}", r.stderr);
    }
}

fn scalable(target: &str) -> String {
    let path = root().join("tests/crates/cap-lisp/data/select/scalable.lisp");
    let source = std::fs::read_to_string(&path).unwrap();
    let flags: Vec<&str> = target.split(' ').collect();
    let r = crate::lower::lower_with(&flags, &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let name = target.replace(' ', "_");
    let golden = path.with_file_name(format!("scalable.{name}.lowered"));
    crate::bless(&golden, &r.stdout);
    let expected = std::fs::read_to_string(&golden).unwrap();
    assert_eq!(r.stdout, expected, "{} differs", golden.display());
    r.stdout
}

fn lines_of<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let start = format!("(function {name} ");
    let mut out: Vec<&str> = Vec::new();
    for line in text.lines().skip_while(|l| !l.starts_with(&start)) {
        out.push(line);
        if line.starts_with("(end-function") {
            break;
        }
    }
    assert!(!out.is_empty(), "no function {name}");
    out
}

#[test]
fn scalable_vectors_are_reached_through_slices() {
    let plain = scalable("rv64imac");
    assert!(!mnemonics(&plain).iter().any(|m| m.starts_with('v')));
    let add = lines_of(&plain, "vector-add");
    assert_eq!(
        add.iter()
            .filter(|l| l.starts_with("(bne ") && l.ends_with(".Lvector-add.T01)"))
            .count(),
        2
    );
    assert!(add.contains(&"(bgeu a2 a3 .Lvector-add.2)"));
    assert!(add.contains(&"(addw s3 t0 s2)"));
    assert!(add.contains(&"(return %1 %2)"));
    assert!(lines_of(&plain, "vector-not").contains(&"(xori s1 t0 -1)"));
    let v = scalable("rv64gcv");
    let add = lines_of(&v, "vector-add");
    let set = add.iter().position(|l| l.starts_with("(vsetvli ")).unwrap();
    assert_eq!(add[set], "(vsetvli a3 a1 e32 m1 ta ma)");
    assert!(add[set + 1..].iter().any(|l| l.starts_with("(vadd.vv ")));
    assert!(
        lines_of(&v, "vector-not")
            .iter()
            .any(|l| l.starts_with("(vnot.v "))
    );
    assert!(lines_of(&v, "vector-add64").contains(&"(vsetvli a3 a1 e64 m1 ta ma)"));
    let soft = scalable("rv64imac-softcaps");
    let not = lines_of(&soft, "vector-not");
    assert!(not.contains(&"(beq t0 zero .Lvector-not.1)"));
    assert!(not.contains(&"(bne s3 t0 .Lvector-not.T05)"));
    assert_eq!(
        not.iter()
            .filter(|l| l.starts_with("(beq ") && l.ends_with(".Lvector-not.T02)"))
            .count(),
        2
    );
    let checks = not
        .iter()
        .rposition(|l| l.starts_with("(bne ") && l.ends_with(".Lvector-not.T03)"))
        .unwrap();
    let top = not.iter().position(|l| l.starts_with("(bgeu ")).unwrap();
    assert!(checks < top);
    let y = scalable("rv64imacy");
    assert!(!mnemonics(&y).iter().any(|m| m.starts_with('v')));
    let add = lines_of(&y, "vector-add");
    assert!(add.contains(&"(yadd s2 a4 t0)") && add.contains(&"(lw t0 (mem s2 0))"));
}

#[test]
fn a_scalable_operation_takes_slices_and_its_destination() {
    let wrong = "(ns m)\n\
        (defn f [d (slice (vec i32 scalable)), a (slice (vec i32 scalable))]\n\
        (slice (vec i32 scalable)) (add.wrap d a))\n";
    let r = crate::cap_lisp(&["check", "--target", "rv64imac"], wrong);
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("error[E002]"), "{}", r.stderr);
    assert!(
        r.stderr
            .contains("the destination slice, then two operands")
    );
    let plain = "(ns m)\n\
        (defn f [d (slice i32), a (slice i32), b (slice i32)] (slice i32) (add.wrap d a b))\n";
    let r = crate::cap_lisp(&["check", "--target", "rv64imac"], plain);
    assert!(
        r.stderr.contains("`add` needs numbers, not (slice i32)"),
        "{}",
        r.stderr
    );
}
