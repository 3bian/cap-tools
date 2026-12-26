// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{rustc, scratch_dir, write};

fn fails(source: &str, extra: &[&str]) -> String {
    let dir = scratch_dir("errors");
    let path = write(&dir, "bad.rs", source);
    let mut args = vec!["parse", path.as_str()];
    args.extend_from_slice(extra);
    let r = rustc(&dir, &args, "");
    assert_eq!(r.status, 1, "{source:?} should fail:\n{}", r.stdout);
    r.stderr
}

#[test]
fn syntax_error_is_x006() {
    let e = fails("fn f() {\n    let x = ;\n}\n", &[]);
    assert!(e.contains("error[X006]"), "{e}");
    assert!(e.contains("expected an expression, found `;`"), "{e}");
    assert!(e.contains("bad.rs:2:13"), "{e}");
    assert!(e.contains("    let x = ;"), "the line is quoted: {e}");
    assert_eq!(e.matches("[X006]").count(), 1, "{e}");
    for (source, message) in [
        ("fn f() { \"open }", "end of input inside a string"),
        ("fn f() { 3q }", "bad number suffix"),
        ("fn f() { '' }", "empty or unclosed character literal"),
        ("/* open", "end of input inside a block comment"),
        ("fn f() { \"\\q\" }", "unknown escape"),
        ("fn f() { a < b < c; }", "expected"),
    ] {
        let e = fails(source, &[]);
        assert!(
            e.contains("[X006]") && e.contains(message),
            "{source:?}: wanted {message:?}, got {e}"
        );
    }
}

#[test]
fn x006_as_lisp_data() {
    let e = fails("fn f() { let }", &["--message-format", "lisp"]);
    assert!(e.contains(":code X006"), "{e}");
    assert!(e.contains(":row 1"), "{e}");
}

#[test]
fn a_block_s_statements_are_bounded_with_room_on_the_stack() {
    let e = fails(&format!("fn f(x: u32) {{ {}}}", "x; ".repeat(3000)), &[]);
    assert!(e.contains("[R010]"), "{e}");
    let dir = scratch_dir("errors");
    let path = write(
        &dir,
        "many.rs",
        &format!("fn f(x: u32) {{ {}}}", "x; ".repeat(2000)),
    );
    let r = rustc(&dir, &["parse", path.as_str()], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn nesting_past_the_limit_is_r010() {
    let deep = format!("fn f() {{ {}1{} }}", "(".repeat(300), ")".repeat(300));
    let e = fails(&deep, &[]);
    assert!(e.contains("[R010]"), "{e}");
    let e = fails(&format!("fn f(x: bool) {{ {}x; }}", "!".repeat(300)), &[]);
    assert!(e.contains("[R010]"), "{e}");
    let e = fails(&format!("fn f() {{ g({}1); }}", "1, ".repeat(5000)), &[]);
    assert!(e.contains("[R010]"), "{e}");
    let e = fails(&format!("fn f(x: u32) {{ {}}}", "x; ".repeat(5000)), &[]);
    assert!(e.contains("[R010]"), "{e}");
    let fine = format!("fn f() {{ {}1{} }}", "(".repeat(100), ")".repeat(100));
    let dir = scratch_dir("nesting");
    let path = write(&dir, "ok.rs", &fine);
    assert_eq!(rustc(&dir, &["parse", &path], "").status, 0);
}

#[test]
fn bad_command_lines_exit_2() {
    let dir = scratch_dir("usage");
    for args in [vec!["--edition", "2018"], vec!["a.rs", "b.rs"]] {
        let r = rustc(&dir, &args, "");
        assert_eq!(r.status, 2, "{args:?}: {}", r.stderr);
        assert!(r.stderr.contains("[C002]"), "{args:?}: {}", r.stderr);
    }
    let r = rustc(&dir, &["missing.rs"], "");
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("[C006]"), "{}", r.stderr);
}

#[test]
fn rust_2024_constructs_are_accepted_by_parser() {
    let dir = scratch_dir("rust2024-ok");
    for source in [
        "trait T {}\n",
        "pub trait Shape { fn area(&self) -> u32; }\n",
        "struct S;\nimpl Clone for S {}\n",
        "fn f<const N: usize>() {}\n",
        "fn f() where u32: Copy {}\n",
        "fn f() { let c = |x: u32| x + 1; }\n",
        "fn f() { let c = || 1; }\n",
        "fn f() { let c = move |x: u32| x; }\n",
        "fn f() { println!(\"hi\"); }\n",
        "fn f() { let v = vec![1, 2]; }\n",
        "macro_rules! m { () => {} }\n",
        "async fn f() {}\n",
        "fn f() { let x = async { 1 }; }\n",
        "fn f(x: u32) { x.await; }\n",
        "fn f() { for i in 0..3 {} }\n",
        "fn f(s: &[u8]) { s.iter(); }\n",
        "fn f(x: &dyn T) {}\n",
        "fn f() -> impl Copy { 1 }\n",
        "use std::rc::Rc;\n",
        "fn f(x: Arc<u32>) {}\n",
        "fn f(x: Box<u32>) {}\n",
        "fn f(x: Vec<u8>) {}\n",
        "fn f(x: String) {}\n",
        "fn f() { std::panic::catch_unwind(g); }\n",
        "#[derive(Debug)]\nstruct S;\n",
        "#[serde]\nstruct S;\n",
        "union U { a: u32 }\n",
        "fn f() -> f64 { 1.5 }\n",
        "fn f() -> &'static str { r\"raw\" }\n",
    ] {
        let path = write(&dir, "ok.rs", source);
        let r = rustc(&dir, &["parse", &path], "");
        assert_eq!(r.status, 0, "{source:?} should parse:\n{}", r.stderr);
    }
    let e = fails("#[derive(Debug)]\nstruct S;\nfn f() { let x = ; }\n", &[]);
    assert!(e.contains("[X006]") && !e.contains("[X005]"), "{e}");
    let dir = scratch_dir("subset-ok");
    let path = write(
        &dir,
        "ok.rs",
        "#[derive(Clone, Copy, PartialEq, Eq)]\n#[repr(C)]\n#[allow(dead_code)]\n\
         pub struct V<'a> { b: &'a [u8], o: Option<u32>, r: Result<u32, u8> }\n\
         static B: &[u8] = include_bytes!(\"ok.rs\");\n\
         #[inline]\nfn f(v: V<'_>) -> u32 { match v.o { Some(x) => x, None => 0 } }\n",
    );
    let r = rustc(&dir, &["parse", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
}
