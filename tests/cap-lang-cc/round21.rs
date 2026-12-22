// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn import_as(language: &str, source: &str) -> String {
    let r = cc(&["--language", language, "import"], source);
    assert!(r.stdout.starts_with("(ns "), "{source}\n{}", r.stderr);
    r.stdout
}

fn import(source: &str) -> String {
    import_as("c++", source)
}

fn exported(lisp: &str) -> String {
    let r = cc(&["export"], lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    r.stdout
}

fn round_trips_as(language: &str, source: &str) -> String {
    let first = import_as(language, source);
    let out = exported(&first);
    let second = import_as(language, &out);
    assert_eq!(
        crate::export::normal(&second),
        crate::export::normal(&first),
        "{out}"
    );
    out
}

fn round_trips(source: &str) -> String {
    round_trips_as("c++", source)
}

fn has(text: &str, want: &str) {
    assert!(text.contains(want), "missing {want:?} in\n{text}");
}

fn lacks(text: &str, unwanted: &str) {
    assert!(
        !text.contains(unwanted),
        "unexpected {unwanted:?} in\n{text}"
    );
}

const FLAT_BINDING: &str = "struct P { int a; int b; };\n\
    int main() { P p = {1, 2}; auto [x, y] = p; int s = x + y; if (s) goto out; s = 1; out: return s; }\n";

#[test]
fn a_flat_function_binds_a_reference_where_it_is_initialised() {
    let lisp = import(FLAT_BINDING);
    lacks(&lisp, "(uninit (lease");
    has(
        &lisp,
        "(let [^:mut x (the (lease write i32) (borrow-mut (field __cap_bind_1 a)))]\n(tagbody",
    );
    has(&round_trips(FLAT_BINDING), "auto [x, y] = p;");
}

#[test]
fn a_go_leaves_a_reference_s_tagbody_for_an_outer_tag() {
    let out = round_trips(
        "struct P { int a; int b; };\n\
         int g(P &q, int n) { again: n--; int &r = q.a; r++; if (r < n) goto again; return r; }\n",
    );
    has(&out, "int & r = q.a;");
}

#[test]
fn a_reference_in_a_block_with_a_target_keeps_its_braces() {
    round_trips(
        "struct P { int a; int b; };\n\
         int g(P &q, int n) { { int &r = q.a; if (r) goto in; r = 1; in: r++; } int arr[2] = {1, 2}; if (n) goto out; n = arr[0]; out: return n; }\n",
    );
}

#[test]
fn import_writes_parse_and_inference_facts_into_one_file() {
    let dir = std::env::temp_dir().join(format!("cap-round21-facts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let facts = dir.join("f.facts");
    let r = cc(
        &["import", "--facts", facts.to_str().unwrap()],
        "#define ONE 1\nint f(int x, int y) { return /* cap:origin rust sar.mask */ (x >> (y & 31)) + ONE; }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let text = std::fs::read_to_string(&facts).unwrap();
    has(&text, "lowered");
    has(&text, "\"rust sar.mask\"");
    has(&text, "c-macro");
    has(&text, "(facts verdict [");
    let _ = std::fs::remove_dir_all(&dir);
}

const OVERLOADS: &str = "struct S {\n\
      int v;\n\
      int get() const { return v; }\n\
      int get(int d) const { return v + d; }\n\
      int twice() const { return get() + get(1); }\n\
    };\n\
    int f() { S s; s.v = 1; return s.get() + s.get(2) + s.twice(); }\n";

#[test]
fn member_overloads_are_chosen_by_the_type_pass() {
    let lisp = import(OVERLOADS);
    has(&lisp, "(cxx/_ZNK1S3getEv (borrow s))");
    has(&lisp, "(cxx/_ZNK1S3getEi (borrow s) (the i32 2))");
    let out = round_trips(OVERLOADS);
    has(&out, "int get(int d) const {");
}

#[test]
fn a_class_template_s_overloads_share_their_dotted_name() {
    let source = "template <typename T> struct S {\n\
          T v;\n\
          T get() const { return v; }\n\
          T get(T d) const { return v + d; }\n\
          T twice() const { return get() + get(v); }\n\
        };\n\
        int f() { S<int> s; s.v = 1; return s.get() + s.get(2) + s.twice(); }\n";
    let lisp = import(source);
    has(&lisp, "(call S<T_>.get this)");
    let out = round_trips(source);
    has(&out, "T get() const {");
    has(&out, "T get(T d) const {");
}

#[test]
fn an_outside_definition_picks_its_overload() {
    round_trips(
        "struct S { int v; int get() const; int get(int d) const; };\n\
         int S::get() const { return v; }\n\
         int S::get(int d) const { return v + d; }\n\
         int f() { S s; s.v = 1; return s.get() + s.get(2); }\n",
    );
}

#[test]
fn a_const_object_calls_the_const_twin() {
    let lisp = import(
        "struct V {\n\
           int a[4];\n\
           int &operator[](int i) { return a[0]; }\n\
           const int &operator[](int i) const { return a[0]; }\n\
         };\n\
         int sum(const V &v) { return v[0]; }\n\
         int f() { V v; v[0] = 1; return sum(v); }\n",
    );
    has(&lisp, "(cxx/_ZNK1VixEi (borrow (deref v)) (the i32 0))");
    has(&lisp, "(cxx/_ZN1VixEi (borrow-mut v) (the i32 0))");
}

#[test]
fn a_record_typedef_is_a_name_for_the_record() {
    let source = "struct S { int a; };\ntypedef S T;\nint f(T &r) { T x = r; return x.a + r.a; }\n";
    let lisp = import(source);
    has(&lisp, "(record S {:repr :c} [a i32])\n(deftype T S)");
    has(&lisp, "[r (lease write T)]");
    has(&lisp, "(the T (deref r))");
    let out = round_trips(source);
    has(&out, "int f(T& r)");
}

#[test]
fn a_typedef_of_a_class_s_own_name_is_nothing() {
    round_trips("struct S { int a; };\ntypedef struct S S;\nint g(S s) { return s.a; }\n");
}
