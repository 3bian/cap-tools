// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn import(source: &str) -> String {
    let r = cc(&["--language", "c++", "import"], source);
    assert!(r.stdout.starts_with("(ns "), "{source}\n{}", r.stderr);
    r.stdout
}

fn exported(lisp: &str) -> String {
    let r = cc(&["export"], lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    r.stdout
}

fn round_trips(source: &str) -> String {
    let first = import(source);
    let out = exported(&first);
    let second = import(&out);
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

fn defn<'a>(lisp: &'a str, name: &str) -> &'a str {
    let head = format!("(defn {name} ");
    let at = lisp
        .find(&head)
        .unwrap_or_else(|| panic!("no {head} in\n{lisp}"));
    let rest = &lisp[at..];
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let mut end = rest.len();
    for (i, ch) in rest.char_indices() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        if ch == '"' {
            in_str = true;
        } else if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 {
                end = i + 1;
                break;
            }
        }
    }
    &rest[..end]
}

const TWINS: &str = "struct S {\n\
      int v;\n\
      int get() { return v + 1; }\n\
      int get() const { return v + 2; }\n\
      int twice() const { return get() * 2; }\n\
      int more() { return get() * 3; }\n\
    };\n\
    struct V { S inner; S arr[2]; };\n\
    int a() { const S s = {3}; return s.get(); }\n\
    int b(const S *p) { return p->get(); }\n\
    int c(const V &v) { return v.inner.get(); }\n\
    int d(S *p) { return p->get(); }\n\
    int e(const S &r) { return r.get(); }\n\
    int f(S &r) { return r.get(); }\n\
    int g() { S s = {3}; return s.get(); }\n\
    int h(const V *v) { return v->arr[1].get(); }\n\
    int i(V &v) { return v.arr[0].get(); }\n\
    int j(const V &v) { return v.arr[0].get(); }\n";

#[test]
fn a_const_twin_is_chosen_by_the_objects_constness() {
    let lisp = import(TWINS);
    let konst = "(cxx/_ZNK1S3getEv ";
    let plain = "(cxx/_ZN1S3getEv ";
    for (f, want) in [
        ("cxx/_ZNK1S5twiceEv", konst),
        ("cxx/_ZN1S4moreEv", plain),
        ("cxx/_Z1av", konst),
        ("cxx/_Z1bPK1S", konst),
        ("cxx/_Z1cRK1V", konst),
        ("cxx/_Z1dP1S", plain),
        ("cxx/_Z1eRK1S", konst),
        ("cxx/_Z1fR1S", plain),
        ("cxx/_Z1gv", plain),
        ("cxx/_Z1hPK1V", konst),
        ("cxx/_Z1iR1V", plain),
        ("cxx/_Z1jRK1V", konst),
    ] {
        has(defn(&lisp, f), want);
    }
    round_trips(TWINS);
}

const TWINS_MORE: &str = "struct S {\n\
      int v;\n\
      int get() { return v + 1; }\n\
      int get() const { return v + 2; }\n\
    };\n\
    const S g = {5};\n\
    int a() { return g.get(); }\n\
    int e() { const S s = {3}; auto &r = s; return r.get(); }\n";

#[test]
fn a_const_global_and_a_deduced_reference_choose_the_const_twin() {
    let lisp = import(TWINS_MORE);
    has(defn(&lisp, "cxx/_Z1av"), "(cxx/_ZNK1S3getEv ");
    let e = defn(&lisp, "cxx/_Z1ev");
    has(e, "(the (lease read S) (borrow s))");
    has(e, "(cxx/_ZNK1S3getEv ");
    round_trips(TWINS_MORE);
}

const ARRAY_BINDING: &str =
    "int g() { int arr[2] = {3, 4}; auto [m, n] = arr; m = 9; return arr[0] + n; }\n";

#[test]
fn a_structured_binding_of_an_array_copies_it() {
    let lisp = import(ARRAY_BINDING);
    has(&lisp, "__cap_bind_1 (the (array i32 2) arr)");
    let out = round_trips(ARRAY_BINDING);
    has(&out, "auto [m, n] = arr;");
}

const LATER_CALLEES: &str = "struct S { int v; int a() const; int b() const; int c() const; };\n\
    int f() { S s; s.v = 3; return s.a(); }\n\
    int S::a() const { return b() + 1; }\n\
    int S::b() const { return c() + 1; }\n\
    int S::c() const { return v; }\n";

#[test]
fn callees_defined_later_are_worked_out_first() {
    let r = cc(&["--language", "c++", "import"], LATER_CALLEES);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("(unsafe ") && r.stderr.trim().is_empty(),
        "{}\n{}",
        r.stderr,
        r.stdout
    );
    round_trips(LATER_CALLEES);
}

const CALLEE_CYCLE: &str = "struct S { int v; int a(int n) const; int b(int n) const; };\n\
    int f() { S s; s.v = 3; return s.a(2); }\n\
    int S::a(int n) const { return n ? b(n - 1) : v; }\n\
    int S::b(int n) const { return n ? a(n - 1) : v; }\n\
    int g(int n) { return n ? g(n - 1) : 0; }\n";

#[test]
fn a_cycle_of_later_callees_is_warned_of_once() {
    let r = cc(&["--language", "c++", "import"], CALLEE_CYCLE);
    assert!(r.stdout.starts_with("(ns "), "{}", r.stderr);
    assert_eq!(r.stderr.matches("warning[W019]").count(), 1, "{}", r.stderr);
}

const TWO_INSTANCES: &str = "template <typename X> struct S { X a; };\n\
    int f(S<int> &r, S<long> &q) { S<int> x = r; return x.a + (int)q.a; }\n";

#[test]
fn a_substituted_template_name_demangles_with_its_arguments() {
    let out = round_trips(TWO_INSTANCES);
    has(&out, "int f(S<int>& r, S<long>& q)");
}

const GENERIC_OVERLOADS: &str = "struct X { int v; int get() { return v; } int get(int k) { return v + k; } };\n\
    template <typename T> struct S { T v; int run(X &x) { return x.get() + x.get(2); } };\n\
    int use(X &x) { S<int> s = {1}; return s.run(x); }\n";

#[test]
fn overloaded_members_in_a_generic_body_are_member_calls() {
    let lisp = import(GENERIC_OVERLOADS);
    has(&lisp, "(call cxx/_ZN1X3getEv (addr-of (deref x)))");
    has(
        &lisp,
        "(call cxx/_ZN1X3getEi (addr-of (deref x)) (the int 2))",
    );
    let out = round_trips(GENERIC_OVERLOADS);
    has(&out, "return (x.get() + x.get(2));");
}

const MEMBER_TYPEDEFS: &str = "struct W {\n\
      typedef int I;\n\
      using P = I *;\n\
      I n;\n\
      P where() { return &n; }\n\
      I get() const { I k = n; return k; }\n\
    };\n\
    struct D : W { I twice() const { return get() * 2; } };\n\
    int f() { W w; w.n = 1; D d; d.n = 2; return w.get() + d.twice(); }\n";

#[test]
fn member_typedefs_are_kept_by_their_class() {
    let lisp = import(MEMBER_TYPEDEFS);
    has(&lisp, "(deftype W.I i32)");
    has(&lisp, "(deftype W.P (ptr i32))");
    let out = round_trips(MEMBER_TYPEDEFS);
    has(&out, "struct W {\ntypedef int I;\ntypedef int *P;\n");
}

const MEMBER_TYPES: &str = "template <typename T> struct V {\n\
      typedef T value_type;\n\
      value_type x;\n\
    };\n\
    struct W { using size_type = unsigned; size_type n; };\n\
    template <typename C> typename C::value_type first(C &c) { typename C::value_type k = c.x; return k; }\n\
    int f() { V<long> v; v.x = 3; W w; w.n = 2; W::size_type s = w.n; return (int)first(v) + (int)s; }\n";

#[test]
fn a_member_type_of_a_template_parameter_is_its_typedef() {
    let lisp = import(MEMBER_TYPES);
    has(&lisp, "(deftype V<T_>.value_type T)");
    has(&lisp, "(member-type C value_type)");
    has(&lisp, "(defn cxx/_Z5firstI1VIlEENT_10value_typeERS2_ ");
    let out = round_trips(MEMBER_TYPES);
    has(&out, "typename C::value_type first(C & c)");
}

const CONSTRUCTORS: &str = "struct S {\n\
      int v;\n\
      S(int x) : v(x) {}\n\
      S(long x) : v((int)x + 1) {}\n\
      S(const S &o) : v(o.v) {}\n\
    };\n\
    int f() { S a(1); S b(2L); S c = a; return a.v + b.v + c.v + S(3).v; }\n\
    template <typename T> struct B { T v; B() : v(0) {} B(T x) : v(x) {} };\n\
    int h() { B<int> p; B<int> q(4); return p.v + q.v; }\n";

#[test]
fn overloaded_constructors_are_chosen_by_their_arguments() {
    let lisp = import(CONSTRUCTORS);
    has(&lisp, "(cxx/_ZN1SC1El (borrow-mut b) (the i64 2))");
    has(&lisp, "(cxx/_ZN1BIiEC1Ei (borrow-mut q) (the i32 4))");
    let out = round_trips(CONSTRUCTORS);
    has(&out, "S(S const& o) : v(o.v) {");
    has(&out, "B(T x) : v(x) {\n}\n};");
}

const OUTSIDE_OVERLOADS: &str = "template <typename T> struct S {\n\
      T v;\n\
      T get() const;\n\
      T get(T d) const;\n\
    };\n\
    template <typename T> T S<T>::get() const { return v; }\n\
    template <typename T> T S<T>::get(T d) const { return v + d; }\n\
    int f() { S<int> s; s.v = 1; return s.get() + s.get(2); }\n";

#[test]
fn a_class_templates_overloads_are_defined_outside_it() {
    let lisp = import(OUTSIDE_OVERLOADS);
    defn(&lisp, "cxx/_ZNK1SIiE3getEv");
    defn(&lisp, "cxx/_ZNK1SIiE3getEi");
    round_trips(OUTSIDE_OVERLOADS);
}

const FORWARD: &str = "struct S;\n\
    typedef struct S T;\n\
    int g(T *p) { return 0; }\n\
    struct S { int a; };\n\
    int h(void) { T x; x.a = 1; return x.a; }\n";

#[test]
fn a_class_used_before_its_definition_is_declared_first() {
    let lisp = import(FORWARD);
    let at = lisp.find("(declare-record S)").expect("no declare-record");
    assert!(at < lisp.find("(defn cxx/_Z1gP1S ").unwrap());
    let out = round_trips(FORWARD);
    assert!(out.find("struct S;").unwrap() < out.find("int g(").unwrap());
    let later = import("struct S;\nstruct S { int a; };\nint f(S *p) { return p->a; }\n");
    assert!(later.contains("(declare-record S)"), "{later}");
}

const COPY_FIRST: &str = "struct S {\n\
      int v;\n\
      S(const S &o) : v(o.v) {}\n\
      S(int x) : v(x) {}\n\
    };\n\
    struct D : S { D() : S(5) {} };\n\
    int f() { S b(2); int r = (S(3).v + b.v); D d; return r + d.v; }\n";

#[test]
fn a_copy_constructor_declared_first_is_not_the_one_constructed_with() {
    let lisp = import(COPY_FIRST);
    has(&lisp, "(cxx/_ZN1SC1Ei (addr-of __cap_tmp.1) (the i32 3))");
    round_trips(COPY_FIRST);
}
