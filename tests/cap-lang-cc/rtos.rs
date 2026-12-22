// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{Run, cc};
use std::path::{Path, PathBuf};

fn headers(test: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("rtos-{test}"));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    dir
}

fn import_with(dir: &Path, source: &str) -> Run {
    cc(&["-I", dir.to_str().unwrap(), "import"], source)
}

#[test]
fn header_statics_nothing_reaches_are_not_written() {
    let dir = headers(
        "reach",
        &[(
            "h.h",
            "static inline int leaf(int x) { return x * 2; }\n\
             static inline int mid(int x) { return leaf(x) + 1; }\n\
             static inline int unused(int *p) { return p[9]; }\n\
             static inline int chain(int *p) { return unused(p); }\n\
             static inline int byptr(int x) { return x; }\n",
        )],
    );
    let r = import_with(
        &dir,
        "#include \"h.h\"\nint (*fp)(int) = byptr;\nint f(int x) { return mid(x); }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains(";; not reached, not written: (defn unused ..)"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains(";; not reached, not written: (defn chain ..)"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(defn leaf {:private true}"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(defn mid {:private true}"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(defn byptr {:private true}"),
        "{}",
        r.stdout
    );
    let r = import_with(
        &dir,
        "#include \"h.h\"\nint f(int *p) { return chain(p); }\n",
    );
    assert!(r.stderr.contains("warning[W036]"), "{}", r.stderr);
}

#[test]
fn a_headers_function_takes_its_bounds_from_defined_lisp() {
    let good = "typedef unsigned rep_t;\nstatic inline void wideMultiply(rep_t a, rep_t b, rep_t *hi, rep_t *lo) { unsigned long long p = (unsigned long long)a * b; *hi = (rep_t)(p >> 32); *lo = (rep_t)p; }\n";
    let bad = "typedef unsigned rep_t;\nstatic inline void wideMultiply(rep_t a, rep_t b, rep_t *hi, rep_t *lo) { hi[1] = a; *lo = b; }\n";
    let dir = headers("defined", &[("good.h", good), ("bad.h", bad)]);
    let call = "unsigned f(unsigned a) { rep_t h, l; wideMultiply(a, a, &h, &l); return h ^ l; }\n";
    let r = import_with(&dir, &format!("#include \"good.h\"\n{call}"));
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("hi (lease write rep_t) {:initializes true, :counted-by 1}"),
        "{}",
        r.stdout
    );
    let r = import_with(&dir, &format!("#include \"bad.h\"\n{call}"));
    assert!(r.stderr.contains("error[X002]"), "{}", r.stderr);
    let r = import_with(
        &dir,
        "#include \"good.h\"\nunsigned f(unsigned a, rep_t *p) { rep_t l; wideMultiply(a, a, p, &l); return l; }\n",
    );
    assert!(r.stderr.contains("warning[W036]"), "{}", r.stderr);
    let r = cc(&["import"], &bad.replace("hi[1] = a;", "*hi = a;"));
    assert!(!r.stdout.contains(":counted-by 1"), "{}", r.stdout);
}

#[test]
fn a_headers_uncovered_global_is_left_out() {
    let dir = headers(
        "global",
        &[(
            "g.h",
            "struct S;\nextern struct S buf;\nextern char arr[];\nstruct S bad;\nextern int ok;\n",
        )],
    );
    let r = import_with(&dir, "#include \"g.h\"\nint f(void) { return ok; }\n");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains(";; left out, not covered: (def bad ..)"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(def ^{:extern true} c/buf S)"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains("(def ^{:extern true} c/arr (array char 0))"),
        "{}",
        r.stdout
    );
    assert!(r.stderr.contains("warning[W017]"), "{}", r.stderr);
    let r = import_with(&dir, "#include \"g.h\"\nvoid *f(void) { return &bad; }\n");
    assert!(
        r.stderr
            .contains("a use of `bad`, a header's declaration left out"),
        "{}",
        r.stderr
    );
}

#[test]
fn a_foreign_global_is_written_once() {
    let r = cc(
        &["import"],
        "extern int e;\nextern int e;\nint f(void) { return e; }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        r.stdout.matches("(def ^{:extern true} c/e i32)").count(),
        1,
        "{}",
        r.stdout
    );
    let r = cc(
        &["import"],
        "int e = 3;\nextern int e;\nint f(void) { return e; }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(!r.stdout.contains(":extern true"), "{}", r.stdout);
}

#[test]
fn conversion_functions_are_named_as_clang_names_them() {
    let r = cc(
        &["--language", "c++"],
        "struct B { int b; };\nstruct T { operator B (); operator B * (); operator int(); };\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    for name in ["cxx/_ZN1Tcv1BEv", "cxx/_ZN1TcvP1BEv", "cxx/_ZN1TcviEv"] {
        assert!(r.stdout.contains(name), "no {name} in\n{}", r.stdout);
    }
    let r = cc(
        &["--language", "c++", "import"],
        "template <class U> struct S { int f(); };\ntemplate <> int S<int>::f() { return 1; }\nint g() { S<int> s; return s.f(); }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("cxx/_ZN1SIiE1fEv"), "{}", r.stdout);
}

#[test]
fn used_alias_targets_and_aggregate_values_are_reached() {
    let dir = headers(
        "roots",
        &[(
            "h.h",
            "static __attribute__((used)) int keep(int x) { return x; }\n\
             static int target(int x) { return x; }\n\
             static int agg(int x) { return x + 2; }\n\
             static int none(int x) { return x; }\n",
        )],
    );
    let r = import_with(
        &dir,
        "#include \"h.h\"\nint al(int) __attribute__((alias(\"target\")));\n\
         struct ops { int (*f)(int); int n; };\nstruct ops o = { agg, 1 };\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    for name in ["keep", "target", "agg"] {
        assert!(
            r.stdout.contains(&format!("(defn {name} ")),
            "no {name} in\n{}",
            r.stdout
        );
    }
    assert!(
        r.stdout
            .contains(";; not reached, not written: (defn none ..)"),
        "{}",
        r.stdout
    );
}
