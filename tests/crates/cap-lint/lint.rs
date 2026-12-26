// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::Path;

use crate::{cap, scratch, text};

fn codes(dir: &Path, body: &str, flags: &[&str]) -> (Vec<String>, i32) {
    std::fs::write(
        dir.join("t.lisp"),
        format!("(ns a {{:language :c}})\n{body}\n"),
    )
    .unwrap();
    let mut args = vec!["lint", "--message-format", "lisp"];
    args.extend_from_slice(flags);
    args.push("t.lisp");
    let r = cap(dir, &args);
    let mut found = Vec::new();
    for line in text(&r.stderr).lines() {
        if let Some(at) = line.find(":code ") {
            let code: String = line[at + 6..].chars().take(4).collect();
            let level = line
                .split(":level :")
                .nth(1)
                .and_then(|l| l.split(',').next())
                .unwrap_or("");
            found.push(format!("{code} {level}"));
        }
    }
    (found, r.status.code().unwrap_or(-1))
}

fn has(found: &[String], code: &str) -> bool {
    found.iter().any(|f| f.starts_with(code))
}

const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "W001",
        "",
        "(defn f [x i32, z i32] i32 (let [y (the i32 1)] x))",
        "(defn f [x i32, _z i32] i32 (let [y (the i32 1)] (add.trap x y)))",
    ),
    (
        "W002",
        "",
        "(defn h {:private true} [] i32 (the i32 2))",
        "(defn h {:private true} [] i32 (the i32 2))\n(defn f [] i32 (h))",
    ),
    (
        "W002",
        "",
        "(defn h {:private true, :inline :never} [x i32] i32 x)",
        "(defn h {:private true} [x i32] i32 x)\n(def fp (fn [i32] i32) (addr-of h))",
    ),
    (
        "W002",
        "",
        "(defn _h {:private true} [] i32 (the i32 2))\n(defn h {:private true} [] i32 (the i32 2))",
        "(defn h {:returns :static} [] i32 (the i32 2))",
    ),
    (
        "W003",
        "",
        "(import m [one two])\n(defn f [] i32 (one))",
        "(import m [one two])\n(defn f [] i32 (add.trap (one) (two)))",
    ),
    (
        "W005",
        "shadowed-var=warning",
        "(def g i32 (the i32 1))\n(defn f [x i32] i32 (let [g x] g))",
        "(def g i32 (the i32 1))\n(defn f [x i32] i32 (let [h x] h))",
    ),
    (
        "W006",
        "",
        "(defn f [x i32] i32 (let [y x] (let [z y] z)))",
        "(defn f [x i32] i32 (let [y x] (let [z y] z) y))",
    ),
    (
        "W007",
        "",
        "(defn f [x i32] i32 (if (eq x x) (begin (return x)) x))",
        "(defn f [x i32] i32 (if (eq x x) (begin (return x) x) x))",
    ),
    (
        "W007",
        "",
        "(defn f [x i32] i32 (begin (return x) x))",
        "(defn f [x i32] i32 (return x))",
    ),
    (
        "W008",
        "",
        "(defn f [x i32] i32 (if (eq x x) (return x)) x)",
        "(defn f [x i32] i32 (if (eq x x) (return x) unit) x)",
    ),
    (
        "W011",
        "",
        "(defn f [x i32] i32 (loop (break)) x)",
        "(defn f [x i32] i32 (loop (if (eq x x) (continue) unit) (break)) x)",
    ),
    (
        "W011",
        "",
        "(defn f [x i32] i32 (loop (return x)))",
        "(defn f [x i32] i32 (loop (if (eq x x) (break) unit)) x)",
    ),
    (
        "W012",
        "",
        "(defn f [] i32 (defn g [] i32 (the i32 1)) (the i32 0))",
        "(cond-expand (rv64 (defn g [] i32 (the i32 1))) (else (defn g [] i32 (the i32 2))))",
    ),
    (
        "W013",
        "",
        "(defn f [x i32] i32 \"doc\" x)",
        "(defn f {:doc \"doc\"} [x i32] i32 x)",
    ),
    (
        "W014",
        "",
        "(defn f [x i32] i32 (cast i32 x))",
        "(defn f [x i32] i64 (cast i64 x))",
    ),
    (
        "W015",
        "",
        "(defn f [x i32] i32 (let ((y x)) y))",
        "(def q (ptr u8) (cast (ptr u8) (the usize 0)))\n(defn f [y (ptr i32)] i32 (the i32 1))",
    ),
];

#[test]
fn every_rule_fires_and_stays_quiet() {
    let dir = scratch("lint-rules");
    for (code, flag, firing, quiet) in CASES {
        let flags: Vec<&str> = if flag.is_empty() {
            vec![]
        } else {
            vec!["--lint", flag]
        };
        let (found, _) = codes(&dir, firing, &flags);
        assert!(has(&found, code), "{code} on {firing}: {found:?}");
        let (found, _) = codes(&dir, quiet, &flags);
        assert!(!has(&found, code), "{code} quiet on {quiet}: {found:?}");
    }
}

#[test]
fn levels_come_from_tables_flags_and_attributes() {
    let dir = scratch("lint-levels");
    let unused = "(defn f [x i32] i32 (let [y (the i32 1)] x))";
    let (found, status) = codes(&dir, unused, &[]);
    assert_eq!(found, vec!["W001 warning"]);
    assert_eq!(status, 0);
    let (found, status) = codes(&dir, unused, &["--lint", "unused-binding=error"]);
    assert_eq!(found, vec!["W001 error"]);
    assert_eq!(status, 1);
    let (found, _) = codes(&dir, unused, &["--lint", "unused-binding=info"]);
    assert_eq!(found, vec!["W001 note"]);
    let (found, _) = codes(&dir, unused, &["--lint", "unused-binding=off"]);
    assert!(found.is_empty(), "{found:?}");
    let shadow = "(def g i32 (the i32 1))\n(defn f [x i32] i32 (let [g x] g))";
    let (found, _) = codes(&dir, shadow, &[]);
    assert!(found.is_empty(), "{found:?}");
    let two = "(defn f {:lint {:unused-binding :off}} [x i32] i32 (let [y (the i32 1)] x))\n\
               (defn g [x i32] i32 (let [y (the i32 1)] x))";
    let (found, _) = codes(&dir, two, &[]);
    assert_eq!(found, vec!["W001 warning"]);
    let (found, _) = codes(&dir, two, &["--lint", "unused-binding=error"]);
    assert_eq!(found, vec!["W001 error"]);
    let module = "(defn f [x i32] i32 (let [y (the i32 1)] x))";
    std::fs::write(
        dir.join("m.lisp"),
        format!(
            "(ns a {{:language :c, :lint {{unused-binding :error}}}})\n{module}\n\
             (defn g {{:lint {{unused-binding :info}}}} [x i32] i32 (let [y (the i32 1)] x))\n"
        ),
    )
    .unwrap();
    let r = cap(&dir, &["lint", "--message-format", "lisp", "m.lisp"]);
    let err = text(&r.stderr);
    assert!(err.contains(":level :error, :code W001"), "{err}");
    assert!(err.contains(":level :note, :code W001"), "{err}");
    assert_eq!(r.status.code(), Some(1));
    let (found, _) = codes(
        &dir,
        "(def g i32 (the i32 1))\n\
         (defn f {:lint {shadowed-var :warning}} [x i32] i32 (let [g x] g))",
        &[],
    );
    assert_eq!(found, vec!["W005 warning"]);
}

#[test]
fn too_many_findings_is_r010() {
    let dir = scratch("lint-limit");
    let mut body = String::from("(defn f [x i32] i32\n");
    for _ in 0..520 {
        body.push_str("  (if (eq x x) (return x))\n");
    }
    body.push_str("  x)");
    let mut flags = Vec::new();
    for rule in [
        "unused-binding",
        "unused-private-var",
        "unused-import",
        "redundant-let",
        "redundant-do",
        "loop-without-recur",
        "inline-def",
        "misplaced-docstring",
        "redundant-call",
        "old-shape",
    ] {
        flags.push("--lint".to_string());
        flags.push(format!("{rule}=off"));
    }
    let refs: Vec<&str> = flags.iter().map(|s| s.as_str()).collect();
    let (found, status) = codes(&dir, &body, &refs);
    assert!(has(&found, "R010"), "{:?}", &found[found.len() - 2..]);
    assert_eq!(found.iter().filter(|f| f.starts_with("W008")).count(), 512);
    assert_eq!(status, 1);
}

#[test]
fn bad_lint_flags_are_usage_errors() {
    let dir = scratch("lint-usage");
    std::fs::write(dir.join("t.lisp"), "(ns a {:language :c})\n").unwrap();
    for flag in [
        "bogus=off",
        "unused-binding",
        "unused-binding=loud",
        "invalid-arity=off",
    ] {
        let r = cap(&dir, &["lint", "--lint", flag, "t.lisp"]);
        assert_eq!(r.status.code(), Some(2), "{flag}");
        assert!(text(&r.stderr).contains("C002"), "{flag}");
    }
    std::fs::write(dir.join("t.c"), "int x;\n").unwrap();
    let r = cap(&dir, &["lint", "t.c"]);
    assert_eq!(r.status.code(), Some(2));
    let r = cap(&dir, &["lint", "--rust", "t.lisp"]);
    assert_eq!(r.status.code(), Some(2));
}

#[test]
fn checks_errors_pass_through_with_their_codes() {
    let dir = scratch("lint-check");
    for (body, code) in [
        ("(defn f [x i32] i32 (identity x))", "E003"),
        (
            "(defn g [a i32, b i32] i32 a)\n(defn f [x i32] i32 (g x))",
            "E005",
        ),
        ("(defn f [x i32] i64 x)", "E005"),
    ] {
        let (found, status) = codes(&dir, body, &[]);
        assert!(has(&found, code), "{body}: {found:?}");
        assert_eq!(status, 1, "{body}");
    }
    for code in ["W004", "W009", "W010"] {
        let r = cap(&dir, &["explain", code]);
        assert_eq!(r.status.code(), Some(0));
        assert!(text(&r.stdout).contains("never reported"), "{code}");
    }
    for n in 1..=16 {
        let r = cap(&dir, &["explain", &format!("W{n:03}")]);
        assert_eq!(r.status.code(), Some(0), "W{n:03}");
    }
}

#[test]
fn old_shapes_are_fixed_to_new_ones() {
    let dir = scratch("lint-old-shape");
    let old = "(ns a {:language :c})\n\
               (defn f [x i32] i32 (let ((y x) (z i32 x)) (add.trap y z)))\n\
               (record R () [a i32])\n\
               (def q ((:section \".data\")) i32 (the i32 0))\n\
               (declare h () ((p i32) (q i32)) i32)\n";
    std::fs::write(dir.join("o.lisp"), old).unwrap();
    let r = cap(&dir, &["lint", "--message-format", "lisp", "o.lisp"]);
    let err = text(&r.stderr);
    assert_eq!(err.matches(":code W015").count(), 4, "{err}");
    std::fs::write(dir.join("d.lisp"), &r.stderr).unwrap();
    let r = cap(&dir, &["query", "--source", "o.lisp", "--fix", "d.lisp"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let new = std::fs::read_to_string(dir.join("o.lisp")).unwrap();
    assert_eq!(
        new,
        "(ns a {:language :c})\n\
         (defn f [x i32] i32 (let [y x, z (the i32 x)] (add.trap y z)))\n\
         (record R [a i32])\n\
         (def q {:section \".data\"} i32 (the i32 0))\n\
         (declare h [p i32, q i32] i32)\n"
    );
    let r = cap(&dir, &["lint", "o.lisp"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
}

fn rust_findings(dir: &Path, file: &str) -> Vec<(usize, String)> {
    let r = cap(dir, &["lint", "--rust", "--message-format", "lisp", file]);
    let mut out = Vec::new();
    for line in text(&r.stderr).lines() {
        if !line.contains(":code W016") {
            continue;
        }
        let message = line
            .split(":message \"base-rust: a construct outside base Rust: ")
            .nth(1)
            .and_then(|m| m.split("\", :file").next())
            .unwrap()
            .replace("\\\"", "\"");
        let row: usize = line
            .split(":row ")
            .nth(1)
            .and_then(|r| r.split(',').next())
            .unwrap()
            .parse()
            .unwrap();
        out.push((row, message));
    }
    out
}

fn workspace(source: &str) -> Vec<(usize, String)> {
    crate::checks::base_rust_problems(&crate::scan::tokens(source))
}

const RUST: &[&str] = &[
    "fn f() { let v: Vec<u8> = Vec::new(); }",
    "fn f() -> String { todo() }",
    "fn f<T>(x: T) -> T { x }",
    "struct S<T> { x: T }",
    "fn f() { let x = parse::<u8>(); }",
    "trait T {}",
    "fn f(x: &dyn T) {}",
    "fn f(x: impl T) {}",
    "fn f() -> impl T { x }",
    "impl T for S {}",
    "fn f() { for i in 0..3 {} }",
    "fn f() { let g = |x| x + 1; }",
    "fn f() { call(|| 1); }",
    "fn f() { let g = move || 1; }",
    "fn f() { println!(\"x\"); }",
    "macro_rules! m { () => {} }",
    "#[derive(Debug, Clone, Hash)] struct S;",
    "fn f(a: &[u8]) { a.iter(); a.chunks(2).zip(b.rev()); }",
    "async fn f() {}",
    "fn f() { let b: Box<u8> = make(); }",
    "fn f() where u8: Sized {}",
    "fn f() -> Option<Result<u8, u8>> { None }",
    "struct R<'a, 'b> { x: &'a [u8], y: &'b u8 }",
    "fn f(a: bool, b: bool) -> bool { a || b }",
    "fn f(mut x: u8) { x |= 1; x = x | 2; }",
    "fn f(x: u8) -> u8 { match x { 0 => 1, _ => 2 } }",
    "fn f(x: u8) -> bool { x == 1 || x != 2 || x <= 3 || x >= 4 }",
    "static T: &[u8] = include_bytes!(\"t.lisp\");",
    "fn f() -> u8 { let s = \"Vec<u8> |x| x.iter()\"; let c = '|'; let r = r#\"for\"#; 0 }",
    "// Vec<u8> in a comment\n/* for /* nested */ trait */ fn f() {}",
    "fn f() { let a = 1.5; let b = b'x'; let c = '\\n'; let l = 'x'; }",
    "fn f<'a>(x: &'a u8) -> &'a u8 { x }",
    "fn f(x: u8) { let y = x as u16; let z = if x > 0 { 1 } else { 2 }; }",
    "fn f() { let r#for = 1; }",
    "fn f() { g(|a, b| a + b, 1); }",
    "fn f() { g(1, |a| a); h(x, || 2); }",
    "fn f() -> u8 { return |x| x; }",
    "/* a\n block\n comment */ fn f() -> Vec<u8> { v() }",
    "fn f() { let s = \"two\nlines\"; let v: Vec<u8> = w(); }",
    "fn f() { let s = r#\"raw\n\"still\"\n\"#; let b = br\"x\ny\"; let v: Box<u8> = w(); }",
    "fn f() { let s = \"a\\\nb\"; let v = x.iter(); }",
    "fn f() {\n    let a = Vec::<u8>::new();\n\n    let b: HashMap<u8, Vec<u8>> = m();\n}",
];

#[test]
fn base_rust_agrees_with_the_workspace_lint() {
    let dir = scratch("lint-rust");
    for (k, source) in RUST.iter().enumerate() {
        let name = format!("s{k}.rs");
        std::fs::write(dir.join(&name), source).unwrap();
        let mine = rust_findings(&dir, &name);
        assert_eq!(mine, workspace(source), "{source}");
    }
    let all: String = RUST.join("\n");
    std::fs::write(dir.join("all.rs"), &all).unwrap();
    assert_eq!(rust_findings(&dir, "all.rs"), workspace(&all));
}

#[test]
fn base_rust_agrees_on_the_tree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = scratch("lint-tree");
    let mut files = Vec::new();
    for p in crate::checks::packages(&root) {
        files.extend(crate::checks::files(
            &root.join("crates").join(&p).join("src"),
            ".rs",
        ));
    }
    let mut args = vec![
        "lint".to_string(),
        "--rust".to_string(),
        "--message-format".to_string(),
        "lisp".to_string(),
    ];
    for f in &files {
        args.push(f.to_string_lossy().into_owned());
    }
    let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let r = cap(&dir, &refs);
    let mine = text(&r.stderr).matches(":code W016").count();
    let theirs = crate::checks::base_rust(&root).len();
    assert_eq!(mine, theirs, "{}", text(&r.stderr));
    assert_eq!(r.status.code(), Some(if theirs == 0 { 0 } else { 1 }));
    let shim = dir.join("crates/cap-common/src/system");
    std::fs::create_dir_all(&shim).unwrap();
    std::fs::write(shim.join("x.rs"), "fn f() -> Vec<u8> { v() }\n").unwrap();
    std::fs::write(dir.join("x.rs"), "fn f() -> Vec<u8> { v() }\n").unwrap();
    let r = cap(
        &dir,
        &["lint", "--rust", "crates/cap-common/src/system/x.rs"],
    );
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let r = cap(&dir, &["lint", "--rust", "x.rs"]);
    assert_eq!(r.status.code(), Some(1));
    assert!(text(&r.stderr).contains("error[W016]"));
    let r = cap(&dir, &["lint", "--rust", "--lint", "base-rust=off", "x.rs"]);
    assert_eq!(r.status.code(), Some(0));
}
