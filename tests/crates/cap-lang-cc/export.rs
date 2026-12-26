// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cc, root};

fn import(c: &str) -> String {
    let r = cc(&["import"], c);
    assert!(r.stdout.starts_with("(ns "), "{c}\n{}", r.stderr);
    r.stdout
}

fn export(lisp: &str) -> String {
    let r = cc(&["export"], lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    r.stdout
}

pub fn normal(lisp: &str) -> String {
    let body: Vec<&str> = lisp.lines().filter(|l| !l.starts_with("(ns ")).collect();
    let text = body.join(" ");
    let b = text.as_bytes();
    let mut out = String::new();
    let mut names: Vec<String> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if text[i..].starts_with("(loc \"") {
            let mut j = i + 6;
            while b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            while b[j] != b')' {
                j += 1;
            }
            i = j + 1;
            continue;
        }
        if c == b'"' {
            let mut j = i + 1;
            while b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            out.push_str(&text[i..=j]);
            i = j + 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if !out.ends_with(' ')
                && !out.ends_with('(')
                && !out.ends_with('[')
                && i < b.len()
                && b[i] != b')'
                && b[i] != b']'
            {
                out.push(' ');
            }
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b"_./-?!*<>=".contains(&b[j])) {
                j += 1;
            }
            let name = text[i..j].replace(['.', '-'], "_");
            let counted = name
                .as_bytes()
                .windows(2)
                .any(|w| w[0] == b'_' && w[1].is_ascii_digit());
            if counted {
                let k = match names.iter().position(|n| *n == name) {
                    Some(k) => k,
                    None => {
                        names.push(name);
                        names.len() - 1
                    }
                };
                out.push_str(&format!("${k}"));
            } else {
                out.push_str(&name);
            }
            i = j;
            continue;
        }
        if (c == b')' || c == b']') && out.ends_with(' ') {
            out.pop();
        }
        out.push(c as char);
        i += 1;
    }
    out
}

fn round_trip(name: &str, c: &str) -> String {
    let first = import(c);
    let exported = export(&first);
    let second = import(&exported);
    let (a, b) = (normal(&first), normal(&second));
    if a != b {
        let at = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
        let from = at.saturating_sub(300);
        panic!(
            "{name}: the round trip differs\nfirst:  ...{}\nsecond: ...{}\nexported:\n{exported}",
            &a[from..(at + 300).min(a.len())],
            &b[from..(at + 300).min(b.len())]
        );
    }
    exported
}

fn sample(name: &str) -> String {
    std::fs::read_to_string(root().join("tests/crates/cap-lang-cc/data").join(name)).unwrap()
}

#[test]
fn the_round_trip_law_holds_for_the_samples() {
    let mut count = 0;
    let dir = root().join("tests/crates/cap-lang-cc/data/roundtrip");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    for f in files {
        let c = std::fs::read_to_string(&f).unwrap();
        round_trip(&f.display().to_string(), &c);
        count += 1;
    }
    assert_eq!(count, 4);
    round_trip("duff.c", &sample("duff.c"));
}

#[test]
fn the_round_trip_law_holds_for_small_programs() {
    let programs = [
        "int f(int x) { return -x + ~x + !x; }",
        "unsigned g(unsigned a, unsigned b) { return a * b - a / b + a % b; }",
        "long h(long *p, int n) { long s = 0; for (int i = 0; i < n; i++) s += p[i] << 1; return s; }",
        "void k(char *p, int i) { p++; p--; p += 2; p -= i; p = p + i; p = &p[i]; }",
        "int m(int c) { switch (c) { case 1: return 2; case 2: c++; default: c--; } return c; }",
        "int n(int x) { int y = x; { int y = 3; x += y; } return x + y; }",
        "int x = 3; int r(void) { int x = x + 1; return x; }",
        "double d(float f, double g) { return f * g + (double)(int)g + 1.0 + 2.5f; }",
        "int s(void) { static int k = 1; static int t[2] = { 1, 2 }; return k++ + t[1]; }",
        "struct a { int v[3]; }; int t(struct a *p) { struct a q = *p; q.v[1] = 2; return q.v[1] + p->v[0]; }",
        "int u(int a, int b) { int c = 0; while (a > 0 && b > 0) { a--; if (a == b) break; c = a > b ? a : b; } return c; }",
        "int w(int n) { int i = 0; do { if (i == 2) { i += 3; continue; } i++; } while (i < n); return i; }",
        "unsigned y(unsigned u, int n) { u <<= n; u <<= 3; return (u << n) + (u << 31) + (u >> n); }",
        "__attribute__((access(write_only, 1, 2))) void z(char *p, int n) { for (int i = 0; i < n; i++) p[i] = 0; }\n\
         __attribute__((access(read_write, 1))) void o(long *p) { *p = 1; }",
    ];
    for p in programs {
        round_trip(p, p);
    }
}

#[test]
fn computed_goto_and_asm_goto_export_as_gnu_c() {
    let c = round_trip(
        "gnu.c",
        &std::fs::read_to_string(root().join("tests/crates/cap-lang-cc/data/roundtrip/gnu.c"))
            .unwrap(),
    );
    assert!(
        c.contains("void * table[3] = { &&zero, &&one, &&two };"),
        "{c}"
    );
    assert!(c.contains("goto *table[i];"), "{c}");
    assert!(c.contains("__asm__ goto (\"\" : : : : out);"), "{c}");
    assert!(c.contains("__asm__ volatile (\"add %0, %1, %2\" : \"=r\"(r) : \"r\"(a), [bb] \"r\"(b) : \"memory\");"), "{c}");
    assert!(c.contains("(a ?: 5)"), "{c}");
    assert!(
        c.contains("__builtin_offsetof(struct anonymous_1, i)"),
        "{c}"
    );
}

#[test]
fn export_writes_plain_c() {
    let c = export(&import(
        "struct p { int x; long y; };\n\
         static int g = 3;\n\
         const char *m = \"a\\\"b\\n\";\n\
         int add(int a, int b) { return a + b; }\n\
         int main(void) { struct p q = {1, 2}; return add(q.x, g) + (q.x && g) + m[0]; }\n",
    ));
    let lines = [
        "typedef unsigned long size_t;",
        "struct p { int x; long y; };",
        "int add(int a, int b);",
        "static int g = 3;",
        "char *m = \"a\\\"b\\012\";",
        "struct p q = { .x = 1, .y = 2L };",
        "return ((add(q.x, g) + ((q.x != 0) && (g != 0))) + ((int)m[0]));",
    ];
    for l in lines {
        assert!(c.lines().any(|x| x == l), "no `{l}` in\n{c}");
    }
    assert!(!c.contains("(q.x + g)"), "{c}");
}

#[test]
fn export_follows_the_target() {
    let lisp =
        import("long f(long x, unsigned long long y) { return x + (long)y + sizeof(long); }");
    let c = export(&lisp);
    assert!(c.contains("long f(long x, unsigned long long y)"), "{c}");
    let r = cc(
        &["--target", "rv32imac", "--abi", "ilp32", "import"],
        "long f(long x, long long y) { return x + (long)y; }",
    );
    let e = cc(
        &["--target", "rv32imac", "--abi", "ilp32", "export"],
        &r.stdout,
    );
    assert_eq!(e.status, 0, "{}", e.stderr);
    assert!(
        e.stdout.contains("typedef unsigned int size_t;"),
        "{}",
        e.stdout
    );
    assert!(
        e.stdout.contains("long f(long x, long long y)"),
        "{}",
        e.stdout
    );
}

#[test]
fn export_names_what_it_does_not_cover() {
    let cases = [
        (
            "(ns m {:language :cap})\n(trait Tr [])\n",
            "top-level `trait`",
        ),
        (
            "(ns m {:language :cap})\n(defn f [x i32] i32 (move x))\n",
            "`move` in an expression",
        ),
        (
            "(ns m {:language :cap})\n(defn f [x (cap u8)] usize (the usize 0))\n",
            "type `cap`",
        ),
        (
            "(ns m {:language :cap})\n(defn f [x i32] i32 (pack-index x 0))\n",
            "`pack-index` in an expression",
        ),
    ];
    for (lisp, what) in cases {
        let r = cc(&["export"], lisp);
        assert_eq!(r.status, 1, "{lisp}");
        assert_eq!(r.codes(), ["X005"], "{lisp}\n{}", r.stderr);
        assert!(r.stderr.contains(what), "{lisp}\n{}", r.stderr);
    }
}

#[test]
fn passes_as_processes_equal_import_for_the_samples() {
    let dir = root().join("tests/crates/cap-lang-cc/data/roundtrip");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.push(root().join("tests/crates/cap-lang-cc/data/duff.c"));
    files.sort();
    for f in files {
        let c = std::fs::read_to_string(&f).unwrap();
        let whole = cc(&["import"], &c);
        let parsed = cc(&["parse"], &c);
        let typed = cc(&["type"], &parsed.stdout);
        let inferred = cc(&["infer"], &typed.stdout);
        assert!(!whole.stdout.is_empty(), "{}", f.display());
        assert_eq!(whole.stdout, inferred.stdout, "{}", f.display());
        assert_eq!(whole.status, inferred.status, "{}", f.display());
        assert_eq!(whole.stderr, inferred.stderr, "{}", f.display());
        assert_eq!(
            export(&whole.stdout),
            export(&inferred.stdout),
            "{}",
            f.display()
        );
    }
}

#[test]
fn a_definitions_attributes_lead_it() {
    let c = export(&import("_Noreturn static void stop(void) { for (;;) { } }"));
    assert!(
        c.contains("static void stop(void) __attribute__((noreturn));"),
        "{c}"
    );
    assert!(
        c.contains("__attribute__((noreturn)) static void stop(void) {"),
        "{c}"
    );
    assert!(!c.contains(") __attribute__((noreturn)) {"), "{c}");
}

#[test]
fn a_for_whose_init_is_an_expression_keeps_it() {
    let lisp =
        import("int f(void) { int s = 0; int j; for (j = 2; j < 4; j++) s += j; return s; }");
    assert!(lisp.contains("(set! j (the i32 2))"), "{lisp}");
    let c = export(&lisp);
    assert!(c.contains("for ((j = 2); (j < 4); (j = (j + 1)))"), "{c}");
}

#[test]
fn private_names_are_written_static() {
    let exported = round_trip(
        "private",
        "static int count;\nstatic int bump(void) { return ++count; }\nint g;\n\
         int api(void) { static int calls; calls++; return bump() + calls + g; }\n",
    );
    assert!(exported.contains("static int bump("), "{exported}");
    assert!(exported.contains("static int count"), "{exported}");
    assert!(!exported.contains("static int g"), "{exported}");
    assert!(!exported.contains("static int api("), "{exported}");
}

#[test]
fn a_c_tag_is_a_plain_type_name_and_its_typedef_folds() {
    let c = "typedef struct point { int x, y; } point;\n\
             struct list { struct list *next; int v; };\n\
             int sum(point *p, struct list *l) { return p->x + p->y + l->v; }\n";
    let lisp = import(c);
    assert!(
        lisp.contains("(record point {:repr :c, :c/typedef true} [x i32, y i32])"),
        "{lisp}"
    );
    assert!(
        lisp.contains("(record list {:repr :c} [next (ptr list), v i32])"),
        "{lisp}"
    );
    assert!(lisp.contains("[p (ptr point)"), "{lisp}");
    assert!(!lisp.contains("struct."), "{lisp}");
    assert!(!lisp.contains("deftype point"), "{lisp}");
    let exported = round_trip("tags", c);
    assert!(exported.contains("struct point {"), "{exported}");
    assert!(
        exported.contains("typedef struct point point;"),
        "{exported}"
    );
    assert!(exported.contains("struct list *next;"), "{exported}");
}

#[test]
fn a_tag_that_names_a_value_keeps_its_c_spelling() {
    let c = "struct stat { int size; };\n\
             struct total { int n; };\n\
             struct pair { int a; }; typedef int pair;\n\
             struct file { int fd; }; int file(const char *p, struct file *f);\n\
             int stat(struct stat *s) { return s->size; }\n\
             int total;\n\
             int g(struct file *f, pair q) { return file(\"x\", f) + q + total; }\n";
    let lisp = import(c);
    assert!(
        lisp.contains("(record struct.stat {:repr :c} [size i32])"),
        "{lisp}"
    );
    assert!(lisp.contains("(record struct.total {:repr :c}"), "{lisp}");
    assert!(lisp.contains("(record struct.pair {:repr :c}"), "{lisp}");
    assert!(lisp.contains("(record file {:repr :c} [fd i32])"), "{lisp}");
    let exported = round_trip("clashes", c);
    assert!(exported.contains("struct stat {"), "{exported}");
    assert!(exported.contains("int stat(struct stat *"), "{exported}");
    assert!(exported.contains("struct file {"), "{exported}");
}

#[test]
fn union_and_enum_names_are_plain() {
    let c = "union number { int i; float f; };\n\
             enum color { RED, GREEN = 2 };\n\
             int h(union number *n, enum color c) { return n->i + c + GREEN; }\n";
    let lisp = import(c);
    assert!(
        lisp.contains("(union number {:repr :c} [i i32, f f32])"),
        "{lisp}"
    );
    assert!(lisp.contains("[n (ptr number)"), "{lisp}");
    let exported = round_trip("union", c);
    assert!(exported.contains("union number {"), "{exported}");
    let board =
        export("(ns board {:language :c})\n(enum InterruptName [Uart (the i32 1), Timer _])\n");
    assert!(
        board.contains("enum InterruptName { Uart = 1, Timer, };"),
        "{board}"
    );
    let old = export("(ns board {:language :c})\n(enum enum.E [A _])\n");
    assert!(old.contains("enum E { A, };"), "{old}");
}

#[test]
fn c99_extended_forms_export_cleanly() {
    let lisp = r#"(ns c99ext {:language :c})
(record packed_hdr {:repr :c, :packed 1} [tag u8, data (fam u8)])
(defn use_c99 [n i32, ap (va-list), env (ptr (jmp-buf)), p (own i32), q (lease read i32)] f128
  (let [^:mut buf (vla-alloc i32 n)]
    (let [^:mut z (the (complex f64) (complex-make 1.0 2.0))]
      (fe-set-round :rdn)
      (let [^:mut r (the i32 (fe-get-round))]
        (let [^:mut pt (the (array i32 2) (compound-lit (array i32 2) 1 2))]
          (let [^:mut v (the i32 (va-arg ap i32))]
            (if (eq (setjmp env) 0)
              (longjmp env 1))
            (vla-restore buf)
            (the f128 3.5)))))))
"#;
    let c = export(lisp);
    assert!(c.contains("#pragma pack(push, 1)"), "{c}");
    assert!(c.contains("unsigned char data[];"), "{c}");
    assert!(c.contains("#pragma pack(pop)"), "{c}");
    assert!(c.contains("__STDC_VERSION__ >= 202311L"), "{c}");
    assert!(c.contains("CAP_OWN"), "{c}");
    assert!(c.contains("CAP_LEASE_READ"), "{c}");
    assert!(c.contains("long double use_c99("), "{c}");
    assert!(c.contains("va_list ap"), "{c}");
    assert!(c.contains("jmp_buf *env"), "{c}");
    assert!(c.contains("int buf[n];"), "{c}");
    assert!(
        c.contains("double _Complex z = ((1.0) + (2.0) * _Complex_I);"),
        "{c}"
    );
    assert!(c.contains("fesetround(FE_DOWNWARD);"), "{c}");
    assert!(c.contains("fegetround()"), "{c}");
    assert!(c.contains("((int [2]){ 1, 2 })"), "{c}");
    assert!(c.contains("va_arg(ap, int)"), "{c}");
    assert!(c.contains("setjmp(env)"), "{c}");
    assert!(c.contains("longjmp(env, 1)"), "{c}");
    assert!(c.contains("3.5L"), "{c}");
}

#[test]
fn c99_explicit_atomic_orderings_export_cleanly() {
    let lisp = r#"(ns atom_ord {:language :c})
(defn atomics [p (ptr (atom u32))] u32
  (atomic-fence :acquire)
  (compiler-fence :release)
  (atomic-store p 1 {:order :release})
  (let [^:mut old (the u32 (atomic-rmw :add p 2 {:order :acq-rel}))]
    (return (add.wrap old (atomic-load p {:order :relaxed})))))
"#;
    let c = export(lisp);
    assert!(c.contains("__atomic_thread_fence(__ATOMIC_ACQUIRE)"), "{c}");
    assert!(c.contains("__atomic_signal_fence(__ATOMIC_RELEASE)"), "{c}");
    assert!(
        c.contains("__atomic_store_n(p, 1, __ATOMIC_RELEASE)"),
        "{c}"
    );
    assert!(
        c.contains("__atomic_fetch_add(p, 2, __ATOMIC_ACQ_REL)"),
        "{c}"
    );
    assert!(c.contains("__atomic_load_n(p, __ATOMIC_RELAXED)"), "{c}");
}

#[test]
fn c99_cross_language_adapters_export_variant_lambda_and_vtable() {
    let lisp = r#"(ns cross {:language :c})
(variant Shape [Circle [r f64], Point []])
(record Base {:repr :c} [x i32])
(record Derived {:repr :c, :bases [Base]} [y i32])
(vtable BaseVtbl {:type Base} [draw])
(defn use_cross [d (ptr Derived), s Shape] (ptr Base)
  (let [^:mut cl (lambda [] [a i32] i32 (add.wrap a 1))]
    (return (base-cast (ptr Base) d))))
"#;
    let c = export(lisp);
    assert!(c.contains("typedef enum {"), "{c}");
    assert!(c.contains("Shape_Circle,"), "{c}");
    assert!(c.contains("Shape_Point,"), "{c}");
    assert!(c.contains("} Shape_tag;"), "{c}");
    assert!(c.contains("typedef struct Shape {"), "{c}");
    assert!(c.contains("struct Base __base_Base;"), "{c}");
    assert!(c.contains("typedef struct BaseVtbl {"), "{c}");
    assert!(c.contains("void *env;"), "{c}");
    assert!(c.contains("(*invoke)(void *env, int a);"), "{c}");
    assert!(
        c.contains("-> __base_Base") || c.contains("->__base_Base"),
        "{c}"
    );
}

#[test]
fn cpp23_full_forms_export_cleanly() {
    let lisp = r#"(ns demo.mod {:language :c++, :export-module true})
(reexport std.core [])
(record Base {:repr :c} [x i32])
(record Mixin {:repr :c} [m i32])
(record Derived {:bases [Base {:type Mixin, :virtual true, :access :public}]} [y i32])
(rtti-info DerivedRtti {:type Derived, :name "Derived"})
(concept Integral [(type-param T)] (concept-atomic true))
(template sum_all {:kind :function} [(pack-param Args)]
  (defn sum_all [xs (expand Args)] i32
    (return (fold :pl :right xs 0))))
(defn cpp23_ops {:noexcept true} [b (ptr Base), pm (member-ptr Base i32), rr (rref i32), h (coro-handle unit)] i32
  (try
    (let [^:mut d (the (ptr Derived) (cast.dynamic (ptr Derived) b))]
      (let [^:mut f (lambda [{:move rr}, :this] [v i32] i32 (add.wrap v 1))]
        (if-consteval
          (return (spaceship 1 2))
          (co-return (forward i32 rr)))))
    (catch [e i32]
      (rethrow))
    (catch-all
      (throw 0)))
  (let [^:mut m (the i32 (member-access (deref b) pm))]
    (co-await h)
    (co-yield m)
    (return (noexcept-expr (typeid Derived)))))
"#;
    let cpp = export(lisp);
    assert!(cpp.contains("export module demo.mod;"), "{cpp}");
    assert!(cpp.contains("export import std.core;"), "{cpp}");
    assert!(
        cpp.contains("struct Derived : public Base, virtual public Mixin"),
        "{cpp}"
    );
    assert!(
        cpp.contains("template<typename T> concept Integral = (true);"),
        "{cpp}"
    );
    assert!(cpp.contains("template <typename... Args>"), "{cpp}");
    assert!(cpp.contains("noexcept"), "{cpp}");
    assert!(cpp.contains("int Base::*pm"), "{cpp}");
    assert!(cpp.contains("int && rr"), "{cpp}");
    assert!(cpp.contains("std::coroutine_handle<> h"), "{cpp}");
    assert!(cpp.contains("try {"), "{cpp}");
    assert!(cpp.contains("dynamic_cast<Derived *>(b)"), "{cpp}");
    assert!(
        cpp.contains("[rr = std::move(rr), this](int v) -> int"),
        "{cpp}"
    );
    assert!(cpp.contains("if consteval"), "{cpp}");
    assert!(cpp.contains("(1 <=> 2)"), "{cpp}");
    assert!(cpp.contains("co_return std::forward<int>(rr);"), "{cpp}");
    assert!(cpp.contains("catch (int e)"), "{cpp}");
    assert!(cpp.contains("catch (...)"), "{cpp}");
    assert!(cpp.contains("throw;"), "{cpp}");
    assert!(cpp.contains("throw 0;"), "{cpp}");
    assert!(cpp.contains("(b)->*(pm)"), "{cpp}");
    assert!(cpp.contains("(co_await h)"), "{cpp}");
    assert!(cpp.contains("(co_yield m)"), "{cpp}");
    assert!(cpp.contains("noexcept(typeid(Derived))"), "{cpp}");
}
