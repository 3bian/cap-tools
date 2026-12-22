// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn import(args: &[&str], source: &str) -> String {
    let mut a = vec!["--language", "c++"];
    a.extend_from_slice(args);
    a.push("import");
    let r = cc(&a, source);
    assert!(r.stdout.starts_with("(ns "), "{source}\n{}", r.stderr);
    r.stdout
}

fn exported(args: &[&str], lisp: &str) -> String {
    let mut a: Vec<&str> = args.to_vec();
    a.push("export");
    let r = cc(&a, lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    r.stdout
}

fn round_trips(args: &[&str], source: &str) -> String {
    let first = import(args, source);
    let out = exported(args, &first);
    let second = import(args, &out);
    assert_eq!(
        crate::export::normal(&second),
        crate::export::normal(&first),
        "{out}"
    );
    out
}

fn has(text: &str, want: &str) {
    assert!(text.contains(want), "missing {want:?} in\n{text}");
}

const CHERIOT: [&str; 3] = ["--target", "rv32emc_xcheriot", "-fshort-wchar"];

#[test]
fn the_predefines_are_the_oracles() {
    let r = cc(
        &[
            "--language",
            "c++",
            "--target",
            "rv32emc_xcheriot",
            "-E",
            "-dM",
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    has(&r.stdout, "#define __CHERIOT__ 20260806");
    has(&r.stdout, "#define __INTPTR_TYPE__ __intcap");
}

#[test]
fn has_feature_answers_as_clang_does() {
    let source = "#if __has_feature(capabilities) && __has_builtin(__builtin_cheri_address_get) \
                  && !__has_feature(cxx_exceptions)\nint yes;\n#endif\n";
    has(&import(&CHERIOT, source), "yes");
}

#[test]
fn intcap_mangles_as_the_oracle_does() {
    let source = "__intcap_t f(__intcap_t a, int i) { return a + i; }";
    has(&import(&CHERIOT, source), "cxx/_Z1fu10__intcap_ti");
}

#[test]
fn an_anonymous_enum_in_a_class_round_trips() {
    let source = "struct A { enum { value = 3, other }; int get() { return value + 1; } };\n\
                  int f() { A a; return A::value + A::other + a.get(); }";
    has(&import(&[], source), "(def ^:const A.value i32 3)");
    let out = round_trips(&[], source);
    has(&out, "enum { value = 3 };");
}

#[test]
fn a_named_enum_in_a_class_round_trips() {
    let source = "struct A { enum K { x = 3, y }; K k; };\n\
                  int f() { A a; a.k = A::y; return a.k + A::x; }";
    round_trips(&[], source);
}

#[test]
fn a_class_templates_enum_and_its_specialisations_round_trip() {
    let source = "template <class T> struct I { enum { value = 0 }; };\n\
                  template <> struct I<wchar_t> { enum { value = 1 }; };\n\
                  template <> struct I<char16_t> { enum { value = 2 }; };\n\
                  template <> struct I<unsigned short> { enum { value = 3 }; };\n\
                  int f() { return I<wchar_t>::value + I<char16_t>::value; }";
    let out = round_trips(&[], source);
    has(
        &out,
        "template <>\nstruct I<wchar_t> {\nenum { value = 1 };\n};",
    );
}

#[test]
fn character_types_overload_and_mangle_apart() {
    let source = "int g(wchar_t c) { return c; }\n\
                  int g(char32_t c) { return c + 1; }\n\
                  int h(char c) { return c; }\n\
                  int h(int c) { return c + 1; }\n\
                  int f() { return g(L'a') + g(U'b') + h('c'); }";
    let lisp = import(&[], source);
    has(&lisp, "cxx/_Z1gw");
    has(&lisp, "cxx/_Z1gDi");
    has(&lisp, "(cxx/_Z1hc (the char 99))");
    round_trips(&[], source);
}
