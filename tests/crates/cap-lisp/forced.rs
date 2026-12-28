// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cap_lisp;

fn compiled(source: &str) -> String {
    let r = cap_lisp(&["--target", "rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    r.stdout
}

fn lowered_function(source: &str, name: &str) -> Vec<String> {
    let r = crate::lower::lower_with(&["rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let start = format!("(function {name} ");
    let end = format!("(end-function {name})");
    let mut inside = false;
    let mut lines = Vec::new();
    for l in r.stdout.lines() {
        if l.starts_with(&start) {
            inside = true;
        }
        if inside {
            lines.push(l.to_string());
        }
        if l == end {
            inside = false;
        }
    }
    lines
}

#[test]
fn a_branch_on_a_constant_is_removed() {
    let text = compiled(
        "(ns m)\n(declare call-undefined [] unit)\n\
         (defn f [] unit (if false (call-undefined) unit))\n",
    );
    assert!(!text.contains("call-undefined"), "{text}");
    let text = compiled(
        "(ns m)\n(declare kept [] u32)\n(declare dropped [] u32)\n\
         (defn f [] u32 (if true (kept) (dropped)))\n\
         (defn g [] u32 (if (the bool false) (dropped) (kept)))\n",
    );
    assert!(text.contains("kept") && !text.contains("dropped"), "{text}");
}

#[test]
fn inline_always_is_obeyed() {
    let source = "(ns m)\n(def counter i32 (the i32 100))\n\
         (defn g {:inline :always} [x i32] i32 (add.wrap x (the i32 1)))\n\
         (defn k {:inline :always} [x i32] i32\n\
           (begin (if (lt x (the i32 0)) (return (the i32 -7)) unit) (add.wrap (g x) counter)))\n\
         (defn h [counter i32] i32 (add.wrap (k counter) (g (the i32 4))))\n";
    let h = lowered_function(source, "h");
    assert!(!h.iter().any(|l| l.starts_with("(call ")), "{h:#?}");
    assert_eq!(
        h.iter()
            .filter(|l| l.starts_with("(addw ") || l.starts_with("(addiw "))
            .count(),
        4,
        "{h:#?}"
    );
    assert!(
        h.contains(&"(addr a1 (global counter))".to_string()),
        "{h:#?}"
    );
    assert_eq!(
        h.iter().filter(|l| l.starts_with("(return ")).count(),
        1,
        "{h:#?}"
    );
    let text = compiled(source);
    assert!(
        text.contains("(label h)") && !text.contains("(label g)") && !text.contains("(label k)"),
        "{text}"
    );
    assert!(
        !text.contains("(%call_plt g)") && !text.contains("(%call_plt k)"),
        "{text}"
    );
}

#[test]
fn an_inline_always_call_that_cannot_be_inlined_is_e009() {
    let source = "(ns m)\n(declare down {:inline :always} [n u32] u32)\n\
         (defn down {:inline :always} [n u32] u32\n\
           (if (eq n (the u32 0)) (the u32 0) (down (sub.wrap n (the u32 1)))))\n\
         (defn top [n u32] u32 (down n))\n";
    let r = crate::lower::lower_with(&["rv64imac"], source);
    assert_eq!(r.status, 1);
    assert_eq!(r.codes(), ["E009", "E009"], "{}", r.stderr);
    assert!(r.stderr.contains("calls itself"), "{}", r.stderr);
    assert!(
        r.stderr.contains("more than 16 deep") && r.stderr.contains("(down n)"),
        "{}",
        r.stderr
    );
    let source = "(ns m)\n(declare g {:inline :always} [x u32] u32)\n\
         (defn f [y u32] u32 (g y))\n\
         (defn g {:inline :always} [x u32] u32 (add.wrap x (the u32 1)))\n\
         (defn h [y u32] u32 (g y))\n";
    let r = crate::lower::lower_with(&["rv64imac"], source);
    assert_eq!(r.codes(), ["E009"], "{}", r.stderr);
    assert!(
        r.stderr.contains("its body comes after this call") && r.stderr.contains("(g y)"),
        "{}",
        r.stderr
    );
    assert!(r.stderr.contains(":3:"), "{}", r.stderr);
}

#[test]
fn each_pass_refuses_another_stage() {
    let source = "(ns m)\n(defn f [] unit unit)\n";
    let assembly = compiled(source);
    let r = cap_lisp(&["check"], &assembly);
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert_eq!(r.codes(), ["E008"]);
    assert!(r.stderr.contains("this is assembly LISP"), "{}", r.stderr);
    let r = cap_lisp(&["lower", "--target", "rv64imac"], &assembly);
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert_eq!(r.codes(), ["E008"]);
    let r = cap_lisp(&["emit", "--target", "rv64imac"], source);
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert_eq!(r.codes(), ["E008"]);
}

#[test]
fn private_recursive_and_mutual_functions_do_not_explode_auto_inline() {
    let fib_src = "(ns m)\n\
         (declare fib {:private true} [n u32] u32)\n\
         (defn fib {:private true} [n u32] u32\n\
           (if (lt n (the u32 2)) n\n\
             (add.trap (fib (sub.trap n (the u32 1))) (fib (sub.trap n (the u32 2))))))\n\
         (defn main [] i32 (cast i32 (fib (the u32 10))))\n";
    let r = crate::lower::lower_with(&["rv64imac"], fib_src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.len() < 16_384,
        "lowered output blew up: {} bytes",
        r.stdout.len()
    );
    assert!(r.stdout.contains("(call fib "), "{}", r.stdout);

    let mutual_src = "(ns m)\n\
         (declare even {:private true} [n u32] u32)\n\
         (declare odd {:private true} [n u32] u32)\n\
         (defn even {:private true} [n u32] u32\n\
           (if (eq n (the u32 0)) (the u32 1) (odd (sub.trap n (the u32 1)))))\n\
         (defn odd {:private true} [n u32] u32\n\
           (if (eq n (the u32 0)) (the u32 0) (even (sub.trap n (the u32 1)))))\n\
         (defn main [] i32 (cast i32 (even (the u32 6))))\n";
    let r = crate::lower::lower_with(&["rv64imac"], mutual_src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.len() < 16_384,
        "lowered output blew up: {} bytes",
        r.stdout.len()
    );
}
