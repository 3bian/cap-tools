// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{Run, cc};

pub fn typed(args: &[&str], source: &str) -> String {
    let r = typed_run(args, source);
    assert_eq!(r.status, 0, "{source}\n{}", r.stderr);
    r.stdout
        .lines()
        .skip(1)
        .filter(|l| !l.starts_with("(loc "))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn typed_run(args: &[&str], source: &str) -> Run {
    let mut parse = vec!["parse"];
    parse.extend_from_slice(args);
    let p = cc(&parse, source);
    assert_eq!(p.status, 0, "{source}\n{}", p.stderr);
    let mut ty = vec!["type"];
    ty.extend_from_slice(args);
    cc(&ty, &p.stdout)
}

fn import(args: &[&str], source: &str) -> Run {
    let mut all = vec!["import"];
    all.extend_from_slice(args);
    cc(&all, source)
}

const ALLOC: &str = "typedef unsigned long size_t;\n\
                     void *malloc(size_t n);\n\
                     void free(void *p);\n\
                     void *memcpy(void *restrict dst, const void *restrict src, size_t n);\n";

#[test]
fn integer_promotion_shows_both_zero_extensions_and_the_width() {
    let out = typed(
        &[],
        "int f(unsigned char a, unsigned char b) { int c = a + b; return c; }",
    );
    assert!(out.contains("(defn f [a u8, b u8] i32"), "{out}");
    assert!(
        out.contains("(let [^:mut c (add.trap (cast i32 a) (cast i32 b))]"),
        "{out}"
    );
}

#[test]
fn usual_arithmetic_conversions_are_casts() {
    let out = typed(
        &[],
        "long f(int i, unsigned u, long l) { return i + u + l; }",
    );
    assert!(
        out.contains("(add.trap (cast i64 (add.wrap (cast u32 i) u)) l)"),
        "{out}"
    );
    let out = typed(&[], "double f(int i, double d) { return i * d; }");
    assert!(out.contains("(mul.wrap (cast f64 i) d)"), "{out}");
    let out = typed(&[], "int f(double d) { return d; }");
    assert!(out.contains("(return (cast.trap i32 d))"), "{out}");
}

#[test]
fn fwrapv_makes_signed_add_wrap() {
    let source = "int f(int a, int b) { return a + b - a * b; }\n\
                  unsigned g(unsigned a) { return a + 1; }";
    let trapping = typed(&[], source);
    assert!(
        trapping.contains("(sub.trap (add.trap a b) (mul.trap a b))"),
        "{trapping}"
    );
    let wrapping = typed(&["-fwrapv"], source);
    assert!(
        wrapping.contains("(sub.wrap (add.wrap a b) (mul.wrap a b))"),
        "{wrapping}"
    );
    assert!(trapping.contains("(add.wrap a (the u32 1))"), "{trapping}");
}

#[test]
fn undefined_behaviour_has_an_outcome() {
    let out = typed(
        &[],
        "int f(int a, int b, unsigned u) { return a / b + a % b + (a << b) + (a >> b) + (int)(u >> 2); }",
    );
    assert!(out.contains("(div.trap a b)"), "{out}");
    assert!(out.contains("(rem.trap a b)"), "{out}");
    assert!(out.contains("(shl.trap a b)"), "{out}");
    assert!(out.contains("(sar.trap a b)"), "{out}");
    assert!(out.contains("(shr.trap u (the u32 2))"), "{out}");
    let out = typed(
        &[],
        "unsigned f(unsigned u, int n) { u <<= 3; return (u << 31) + (u << n) + (u << 32); }",
    );
    assert!(out.contains("(set! u (shl.mask u (the u32 3)))"), "{out}");
    assert!(out.contains("(shl.mask u (the u32 31))"), "{out}");
    assert!(
        out.contains(
            "(let [shift.1 (cast u32 n)] (shl.trap (and u (shr.trap (not (the u32 0)) shift.1)) shift.1))"
        ),
        "{out}"
    );
    assert!(
        out.contains("(let [shift.2 (the u32 32)] (shl.trap (and u (shr.trap (not (the u32 0)) shift.2)) shift.2))"),
        "{out}"
    );
    let out = typed(&[], "int f(int x) { if (x) return 1; }\nint main(void) { }");
    assert!(
        out.contains("(return (the i32 1)))\n(unreachable))"),
        "{out}"
    );
    assert!(out.contains("(return (the i32 0)))"), "{out}");
    let out = typed(&[], "int f(void) { int x; x = 1; return x; }");
    assert!(
        out.contains("(let [^:mut x (the i32 (uninit i32))]"),
        "{out}"
    );
}

#[test]
fn long_and_char_follow_the_target_and_dialect() {
    let out = typed(&[], "long x; unsigned long y; char c; long long z;");
    assert!(out.contains("(def x i64 (the i64 0))"), "{out}");
    assert!(out.contains("(def y u64 (the u64 0))"), "{out}");
    assert!(out.contains("(def c char (the char 0))"), "{out}");
    assert!(out.contains("(deftype long-long i64)"), "{out}");
    assert!(out.contains("(def z long-long (the long-long 0))"), "{out}");
    let out = typed(
        &["--target", "rv32imac", "--abi", "ilp32"],
        "long x; char *p;",
    );
    assert!(out.contains("(deftype long i32)"), "{out}");
    assert!(out.contains("(def x long (the long 0))"), "{out}");
    let out = typed(&["-fsigned-char"], "char c;");
    assert!(
        out.contains("(deftype char i8)") && out.contains("(def c char (the char 0))"),
        "{out}"
    );
    let out = typed(&["-funsigned-char"], "char c;");
    assert!(
        out.contains("(deftype char u8)") && out.contains("(def c char (the char 0))"),
        "{out}"
    );
    let out = typed(&[], "typedef unsigned long size_t; size_t n;");
    assert!(out.contains("(def n usize (the usize 0))"), "{out}");
}

#[test]
fn forceful_attributes_are_kept() {
    let out = typed(
        &[],
        "__attribute__((section(\".init.text\"))) int init(void) { return 1; }\n\
         static inline __attribute__((always_inline)) int sq(int x) { return x * x; }\n\
         __attribute__((noinline, used)) int k(void) { return 2; }\n\
         __attribute__((naked)) void n(void) { }\n\
         __attribute__((weak)) int w(void) { return 3; }\n\
         struct __attribute__((packed)) s { char a; int b; };\n\
         int t __attribute__((aligned(16)));",
    );
    assert!(
        out.contains("(defn init {:section \".init.text\"} [] i32"),
        "{out}"
    );
    assert!(
        out.contains("(defn sq {:private true, :inline :always} [x i32] i32"),
        "{out}"
    );
    assert!(
        out.contains("(defn k {:inline :never, :used true} [] i32"),
        "{out}"
    );
    assert!(out.contains("(defn n {:naked true} [] unit"), "{out}");
    assert!(out.contains("(defn w {:weak true} [] i32"), "{out}");
    assert!(
        out.contains("(record s {:repr :c, :packed true} [a char, b i32])"),
        "{out}"
    );
    assert!(out.contains("(def ^{:align 16} t i32"), "{out}");
    let out = typed(
        &[],
        "int g(void) { return 3; }\nint h(void) __attribute__((weak, alias(\"g\")));\nint k(void) __attribute__((alias(\"g\")));\nint u(void) { return h() + k(); }",
    );
    assert!(out.contains("(defalias h {:weak true} g)"), "{out}");
    assert!(out.contains("(defalias k g)"), "{out}");
    assert!(out.contains("(add.trap (h) (k))"), "{out}");
    assert!(
        !out.contains("(extern h") && !out.contains("(extern c/h"),
        "{out}"
    );
    let r = typed_run(
        &[],
        "int g(void); int h(void) __attribute__((alias(\"g\"), section(\".x\")));",
    );
    assert_eq!(r.codes(), vec!["X005"], "{}", r.stderr);
    let out = typed(
        &[],
        "int h(void) __attribute__((weak)); int f(void) { return h(); }",
    );
    assert!(
        out.contains("(extern c/h {:abi :c, :weak true} [] i32)"),
        "{out}"
    );
    let r = typed_run(&[], "__attribute__((naked)) int k(void);");
    assert_eq!(r.codes(), vec!["X005"], "{}", r.stderr);
    let out = typed(
        &[],
        "static int f(void); void abort(void) __attribute__((noreturn)); static int f(void) { return 1; }",
    );
    assert!(out.contains("(defn f {:private true} [] i32"), "{out}");
    let out = typed(
        &[],
        "void g(int *p); void f(void) { __attribute__((cleanup(g))) int x = 1; }",
    );
    assert!(out.contains("(c/g (addr-of x))"), "{out}");
}

#[test]
fn foreign_calls_get_their_contract() {
    let out = typed(
        &[],
        &format!("{ALLOC}void f(char *d, char *s) {{ memcpy(d, s, 4); }}"),
    );
    assert!(
        out.contains("(c/memcpy (cast (ptr u8) d) (cast (ptr u8) s) (the usize 4))"),
        "{out}"
    );
    assert!(
        out.contains(
            "(extern c/memcpy {:abi :c, :reads [src (bytes n)], :writes [dst (bytes n)], :retains :none, :returns dst} [dst (ptr u8), src (ptr u8), n usize] (ptr u8))"
        ),
        "{out}"
    );
    assert!(!out.contains("(extern c/malloc"), "{out}");
    let out = typed(&[], "int other(int x); int f(void) { return other(1); }");
    assert!(
        out.contains("(extern c/other {:abi :c} [p0 i32] i32)"),
        "{out}"
    );
    let out = typed(
        &[],
        "int g(int x); int f(void) { return g(1); } int g(int x) { return x; }",
    );
    assert!(out.contains("(return (g (the i32 1)))"), "{out}");
    assert!(!out.contains("extern"), "{out}");
}

#[test]
fn memcpy_bounds_are_checked_against_n_for_both_pointers() {
    let ok = format!("{ALLOC}void f(void) {{ char a[4] = \"abc\"; char b[4]; memcpy(b, a, 4); }}");
    let r = import(&[], &ok);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stderr.is_empty(), "{}", r.stderr);
    let r = import(
        &[],
        &format!("{ALLOC}void f(void) {{ char a[8] = \"abc\"; char b[4]; memcpy(b, a, 8); }}"),
    );
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert!(r.codes().contains(&"X002".to_string()), "{}", r.stderr);
    let r = import(
        &[],
        &format!("{ALLOC}void f(void) {{ char a[4] = \"abc\"; char b[8]; memcpy(b, a, 8); }}"),
    );
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert!(r.codes().contains(&"X002".to_string()), "{}", r.stderr);
}

#[test]
fn malloc_index_free_is_proven() {
    let source = format!(
        "{ALLOC}int sum(int n) {{\n\
           int *p = malloc(n * sizeof(int));\n\
           if (!p) return -1;\n\
           for (int i = 0; i < n; i++) p[i] = i;\n\
           int s = 0;\n\
           for (int i = 0; i < n; i++) s += p[i];\n\
           free(p);\n\
           return s;\n\
         }}"
    );
    let r = import(&[], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(!r.stderr.contains("W035"), "{}", r.stderr);
    assert!(!r.stderr.contains("W036"), "{}", r.stderr);
    assert!(!r.stderr.contains("(summary "), "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(cast (ptr i32) (c/malloc (mul.wrap (cast usize n) (sizeof i32))))"),
        "{}",
        r.stdout
    );
}

#[test]
fn unknown_lengths_and_use_after_free_are_reported() {
    let r = import(
        &[],
        "void fill(char *buf, int n) { for (int i = 0; i < n; i++) buf[i] = 0; }",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stderr.contains("warning[W036]"), "{}", r.stderr);
    assert!(r.stderr.contains("`buf`"), "{}", r.stderr);
    assert!(
        r.stdout.contains("(unsafe {:ignore :spatial"),
        "{}",
        r.stdout
    );
    let r = import(
        &[],
        &format!("{ALLOC}int f(void) {{ int *p = malloc(4); free(p); return *p; }}"),
    );
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert_eq!(r.codes(), vec!["X001"], "{}", r.stderr);
    let r = import(
        &["--ignore-spatial"],
        "void fill(char *buf, int n) { for (int i = 0; i < n; i++) buf[i] = 0; }",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(unsafe {:ignore :spatial"),
        "{}",
        r.stdout
    );
}

#[test]
fn passes_as_processes_equal_import() {
    let source = format!(
        "{ALLOC}struct p {{ int x, y; }};\n\
         static const char *s = \"hi\";\n\
         int f(struct p *q, int n) {{ int t = 0; while (n--) t += q->x; return t + s[0]; }}\n\
         int g(int x) {{ again: if (x > 3) {{ x--; goto again; }} return x; }}\n"
    );
    let whole = import(&[], &source);
    let parsed = cc(&["parse"], &source);
    let typed = cc(&["type"], &parsed.stdout);
    let inferred = cc(&["infer"], &typed.stdout);
    assert_eq!(whole.stdout, inferred.stdout);
    assert_eq!(whole.status, inferred.status);
    assert!(!whole.stdout.is_empty());
}

#[test]
fn uncovered_constructs_are_x005() {
    {
        let (source, what) = ("int f(void) { return g(); }", "implicit declaration");
        let r = typed_run(&[], source);
        assert_eq!(r.status, 1, "{source}: {}", r.stdout);
        assert_eq!(r.codes(), vec!["X005"], "{source}: {}", r.stderr);
        assert!(r.stderr.contains(what), "{source}: {}", r.stderr);
    }
}

#[test]
fn deep_expressions_fail_closed() {
    let mut source = String::from("int f(int x) { return x");
    for _ in 0..300 {
        source.push_str(" + x");
    }
    source.push_str("; }");
    let r = typed_run(&[], &source);
    assert_eq!(r.status, 1, "{}", r.stdout);
    assert_eq!(r.codes(), vec!["R010"], "{}", r.stderr);
}

#[test]
fn nesting_below_the_limit_is_typed() {
    let mut source = String::from("int f(int x) { return x");
    for _ in 0..200 {
        source.push_str(" + x");
    }
    source.push_str("; }");
    let r = typed_run(&[], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn constants_fold_in_their_converted_type() {
    let out = typed(
        &[],
        "int a[(-1 < 1u) ? 1 : 2]; int b[(sizeof(int) > -1) ? 1 : 3]; unsigned c = -8 / 2u; int d = 7 >> 1;",
    );
    assert!(out.contains("(def a (array i32 2)"), "{out}");
    assert!(out.contains("(def b (array i32 3)"), "{out}");
    assert!(out.contains("(def c u32 (the u32 2147483644))"), "{out}");
    assert!(out.contains("(def d i32 (the i32 3))"), "{out}");
}

#[test]
fn post_increments_are_written_once() {
    let out = typed(&[], "void f(int i, int j) { i++, j--; }");
    assert_eq!(
        out.matches("(set! i (add.trap i (the i32 1)))").count(),
        1,
        "{out}"
    );
    assert_eq!(
        out.matches("(set! j (sub.trap j (the i32 1)))").count(),
        1,
        "{out}"
    );
    let out = typed(
        &[],
        "int f(int i) { int x; x = (i++, 5); (void)i++; return x; }",
    );
    assert_eq!(
        out.matches("(set! i (add.trap i (the i32 1)))").count(),
        2,
        "{out}"
    );
    let out = typed(
        &[],
        "int f(void) { int x = 0; int *px = &x; x++, *px = 3; return x; }",
    );
    let inc = out.find("(set! x (add.trap x (the i32 1)))").unwrap();
    let store = out.find("(set! (deref px) (the i32 3))").unwrap();
    assert!(inc < store, "{out}");
    assert_eq!(out.matches("(set! x (add.trap x").count(), 1, "{out}");
}

#[test]
fn a_string_in_a_static_initializer_is_its_own_global() {
    let out = typed(&[], "void f(void) { static const char *s = \"hi\"; }");
    assert!(
        out.contains("(def ^{:static true, :private true} str.1 (array u8 3) (make (array u8 3) 104 105 0))\n(def ^{:static true, :private true} f.s (ptr char) (addr-of (index str.1 0)))"),
        "{out}"
    );
}

#[test]
fn flat_functions_are_still_proven() {
    let source = format!(
        "{ALLOC}int sum(int n) {{\n\
           int *p = malloc(n * sizeof(int));\n\
           if (!p) goto fail;\n\
           int s = 0;\n\
           for (int i = 0; i < n; i++) s += p[i] = i;\n\
           free(p);\n\
           return s;\n\
         fail:\n\
           return -1;\n\
         }}"
    );
    let r = import(&[], &source);
    assert!(r.stdout.contains("(tagbody"), "{}", r.stdout);
    assert!(
        r.stdout
            .contains("[^:mut p (the (ptr i32) (uninit (ptr i32)))"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("(while (lt i n)"), "{}", r.stdout);
    assert_eq!(r.status, 0, "{}\n{}", r.stdout, r.stderr);
    assert!(r.stderr.is_empty(), "{}", r.stderr);
}

#[test]
fn calloc_lengths_are_known() {
    let source = "typedef unsigned long size_t;\n\
                  void *calloc(size_t n, size_t size); void free(void *p);\n\
                  int f(void) { int *p = calloc(8, sizeof(int)); if (!p) return 0; p[7] = 1; int r = p[7]; free(p); return r; }";
    let r = import(&[], source);
    assert_eq!(r.status, 0, "{}\n{}", r.stdout, r.stderr);
    let r = import(&[], &source.replace("p[7] = 1", "p[8] = 1"));
    assert_eq!(r.codes(), vec!["X002"], "{}", r.stderr);
}

#[test]
fn many_locals_in_one_block() {
    let mut source = String::from("int f(void) {\n");
    for i in 0..60 {
        source.push_str(&format!("  int v{i} = {i};\n"));
    }
    source.push_str("  return v59; }\n");
    let r = import(&[], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn the_contract_table_reads_as_contracts() {
    use cap_common::system::system::System;
    let dir = crate::scratch("contract-table");
    let mut system = System::new();
    let directory = dir.to_str().unwrap().as_bytes().to_vec();
    let mut module = cap_infer::module::Module::new(&mut system, &directory, 8)
        .ok()
        .unwrap();
    let path = crate::root().join("tables/contracts/c.lisp");
    let n = module
        .contracts
        .read(
            &mut system,
            path.to_str().unwrap().as_bytes(),
            &mut module.types,
            &directory,
        )
        .ok()
        .unwrap();
    assert_eq!(n, 38);
    let text = std::fs::read_to_string(path).unwrap();
    for line in text.lines().filter(|l| l.starts_with("(extern ")) {
        let name = line[8..].split(' ').next().unwrap();
        assert!(
            cap_lang_cc::typing::contracts::find(name.as_bytes()).is_some(),
            "{name}"
        );
    }
}

#[test]
fn answers_to_the_c_import_questions() {
    let out = typed(
        &[],
        "int *p; int f(int *q, float x) { double d = x; return q == 0 && d > 0; }",
    );
    assert!(out.contains("(def p (ptr i32) nil)"), "{out}");
    assert!(out.contains("(eq q nil)"), "{out}");
    assert!(out.contains("[^:mut d (cast f64 x)]"), "{out}");
    let out = typed(
        &[],
        "int copy(int x) { return x; } int g(int y) { return copy(y); }",
    );
    assert!(out.contains("(defn c/copy [x i32] i32"), "{out}");
    assert!(out.contains("(return (c/copy y))"), "{out}");
    let out = typed(
        &[],
        "int sq(int x) { return x * x; } int ap(int (*f)(int), int v) { int (*g)(int) = &sq; return f(v) + (*g)(v); } int u(void) { return ap(sq, 2); }",
    );
    assert!(
        out.contains("(defn ap [f (fn [i32] i32), v i32] i32"),
        "{out}"
    );
    assert!(out.contains("[^:mut g (the (fn [i32] i32) sq)]"), "{out}");
    assert!(out.contains("(add.trap (f v) (g v))"), "{out}");
    assert!(out.contains("(ap sq (the i32 2))"), "{out}");
    let out = typed(
        &[],
        "int printf(const char *f, ...); void f(char c, float x) { printf(\"%c %f\", c, x); }",
    );
    assert!(
        out.contains("(extern c/printf {:abi :c, :variadic true} [p0 (ptr char)] i32)"),
        "{out}"
    );
    assert!(out.contains("(cast i32 c) (cast f64 x))"), "{out}");
}

#[test]
fn zero_terminated_contracts_are_unproven_without_a_size() {
    let source = "typedef unsigned long size_t;\n\
                  size_t strlen(const char *s); size_t strnlen(const char *s, size_t n);\n\
                  int f(void) {\n  char b[4] = \"abc\";\n  return (int)strnlen(b, 4);\n}\n\
                  int g(void) {\n  char b[4] = \"abc\";\n  return (int)strlen(b);\n}\n";
    let r = import(&[], source);
    assert!(r.stderr.contains("warning[W036]"), "{}", r.stderr);
    assert!(r.stderr.contains("`c/strlen` reads"), "{}", r.stderr);
    assert!(r.stderr.contains("<stdin>:9:3"), "{}", r.stderr);
    assert!(!r.stderr.contains("<stdin>:5:"), "{}", r.stderr);
    let r = import(&[], &source.replace("strnlen(b, 4)", "strnlen(b, 5)"));
    assert!(r.codes().contains(&"X002".to_string()), "{}", r.stderr);
}

#[test]
fn the_access_attribute_bounds_pointer_parameters() {
    let source = "__attribute__((access(read_only, 1, 2)))\n\
                  static unsigned sum(const unsigned char *p, unsigned n) {\n\
                    unsigned s = 0; for (unsigned i = 0; i < n; i++) s += p[i]; return s; }\n\
                  struct pt { long x; };\n\
                  __attribute__((access(read_write, 1))) static void bump(struct pt *p) { p->x++; }\n\
                  unsigned run(void) { unsigned char b[8] = {1, 2}; struct pt ps[3] = {{0}};\n\
                    for (int i = 0; i < 3; i++) bump(&ps[i]); return sum(b, 8) + (unsigned)ps[2].x; }\n";
    let r = import(&[], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("[p (slice u8) {:counted-by n}, n u32]"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("[p (lease write pt) {:counted-by 1}]"),
        "{}",
        r.stdout
    );
    assert!(
        !r.stdout.contains("(unsafe ") && r.stderr.trim().is_empty(),
        "{}\n{}",
        r.stderr,
        r.stdout
    );
    let r = import(&[], &source.replace("sum(b, 8)", "sum(b, 9)"));
    assert_eq!(r.codes(), ["X002"], "{}", r.stderr);
    let r = import(
        &[],
        "__attribute__((access(read_only, 3))) static int f(const int *p) { return *p; }",
    );
    assert_eq!(r.codes(), ["X005"], "{}", r.stderr);
}

#[test]
fn access_attributes_merge_and_fills_get_writes() {
    let source = "void dup(unsigned char *to, const unsigned char *from, int n)\n\
                    __attribute__((access(write_only, 1, 3), access(read_only, 2, 3)));\n\
                  int main(void) { unsigned char a[4] = {1, 2, 3, 4}; unsigned char b[4];\n\
                    dup(b, a, 4); return b[3]; }\n\
                  void dup(unsigned char *to, const unsigned char *from, int n) {\n\
                    for (int i = 0; i < n; i++) to[i] = from[i]; }\n";
    let r = import(&[], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains(
            "(declare dup {:reads [p1 (count p2)], :writes [p0 (count p2)], :retains :none} [p0 (slice-mut u8), p1 (slice u8), p2 i32] unit)"
        ),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains(
            "(defn dup {:reads [from (count n)], :writes [to (count n)], :retains :none} [to (slice-mut u8) {:counted-by n}, from (slice u8) {:counted-by n}, n i32] unit"
        ),
        "{}",
        r.stdout
    );
    assert!(
        !r.stdout.contains("(unsafe ") && r.stderr.trim().is_empty(),
        "{}\n{}",
        r.stderr,
        r.stdout
    );
    let r = import(&[], &source.replace("i++) to[i]", "i += 2) to[i]"));
    assert!(r.stdout.contains("(defn dup [to"), "{}", r.stdout);
    assert!(r.stdout.contains("(declare dup [p0"), "{}", r.stdout);
}

#[test]
fn a_function_name_of_260_bytes_is_read_and_261_is_r010() {
    let program = |n: usize| {
        let f = "f".repeat(n);
        format!("int {f}(int x) {{ return x + 1; }} int g(void) {{ return {f}(2); }}")
    };
    let out = typed(&[], &program(260));
    assert!(
        out.contains(&format!("(defn {} [x i32] i32", "f".repeat(260))),
        "{out}"
    );
    let r = typed_run(&[], &program(261));
    assert_eq!(r.status, 1, "{}", r.stdout);
    assert_eq!(r.codes(), vec!["R010"], "{}", r.stderr);
    assert!(
        r.stderr.contains("a name longer than 260 bytes"),
        "{}",
        r.stderr
    );
    let local = format!("int g(void) {{ int {} = 1; return 0; }}", "x".repeat(65));
    let r = typed_run(&[], &local);
    assert_eq!(r.codes(), vec!["R010"], "{}", r.stderr);
}

#[test]
fn cheriot_attributes_become_cap_keys() {
    let out = typed(
        &["--target", "rv32emc_xcheriot"],
        "__attribute__((cheri_compartment(\"hello\"))) int say(void) { return 1; }\n\
         __attribute__((cheri_libcall)) int lib(void) { return 2; }\n\
         __attribute__((cheriot_minimum_stack(256))) int deep(void) { return 3; }\n\
         [[cheriot::interrupt_state(disabled)]] int quiet(void) { return 4; }\n",
    );
    assert!(out.contains(":compartment \"hello\", :entry true"), "{out}");
    assert!(out.contains(":libcall true"), "{out}");
    assert!(out.contains(":min-stack 256"), "{out}");
    assert!(out.contains(":interrupts :disabled"), "{out}");
}

#[test]
fn rtos_mmio_capability_becomes_an_import_global() {
    let out = typed(
        &["--target", "rv32emc_xcheriot"],
        "struct Uart { int data; };\n\
         struct Uart *uart(void) { return ({ __attribute__((cheri_no_subobject_bounds)) __attribute__((cheriot_mmio(\"uart\", \"RW\"))) volatile extern char v3; (struct Uart *)&v3; }); }\n",
    );
    assert!(out.contains("(def ^{:extern true, :subobject-bounds false, :mmio \"uart\", :permissions \"RW\"} c/v3"), "{out}");
    assert!(out.contains("c/v3"), "{out}");
}

#[test]
fn file_scope_externs_are_marked_extern() {
    let out = typed(
        &[],
        "extern int errno_value;\nint get(void) { return errno_value; }\n",
    );
    assert!(
        out.contains("(def ^{:extern true} c/errno_value i32)"),
        "{out}"
    );
}

#[test]
fn cheri_builtins_become_capability_operations() {
    let out = typed(
        &["--target", "rv32emc_xcheriot"],
        "unsigned long len(void *p) { return __builtin_cheri_length_get(p); }\n\
         _Bool ok(void *p) { return __builtin_cheri_tag_get(p); }\n\
         void *narrow(void *p, unsigned long n) { return __builtin_cheri_bounds_set_exact(p, n); }\n\
         void *step(void *p) { return __builtin_cheri_address_increment(p, 4); }\n\
         void *mask(void *p) { return __builtin_cheri_perms_and(p, 0x7e); }\n",
    );
    assert!(out.contains("(cap-length p"), "{out}");
    assert!(out.contains("(cap-valid? p"), "{out}");
    assert!(out.contains("(cap-narrow p"), "{out}");
    assert!(out.contains("(cap-add p"), "{out}");
    assert!(out.contains("(cap-and-perms p"), "{out}");
}

#[test]
fn asm_immediate_operands_are_folded() {
    let out = typed(
        &[],
        "unsigned f(unsigned x) { unsigned r; __asm__ volatile(\"addi %0, %1, %2\" : \"=r\"(r) : \"r\"(x), \"i\"((1 << 3) + 1)); return r; }\n",
    );
    assert!(out.contains("(in \"i\" 9)"), "{out}");
}

#[test]
fn volatile_accesses_are_kept() {
    let out = typed(
        &[],
        "unsigned poll(volatile unsigned *reg) { *reg = 1; *reg += 2; return *reg; }\n",
    );
    assert!(out.contains("(ptr (volatile u32))"), "{out}");
    assert!(out.contains("(vreset! (deref reg) "), "{out}");
    assert!(out.contains("(deref (deref reg))"), "{out}");
    assert!(!out.contains("(set! (deref reg)"), "{out}");
}

#[test]
fn fields_of_a_volatile_record_are_volatile() {
    let out = typed(
        &[],
        "struct Uart { unsigned data; unsigned status; };\n\
         unsigned read(volatile struct Uart *u) { u->data = 5; return u->status; }\n",
    );
    assert!(
        out.contains("(vreset! (cast (ptr (volatile u32)) (addr-of (field (deref u) data)))"),
        "{out}"
    );
    assert!(
        out.contains(
            "(deref (deref (cast (ptr (volatile u32)) (addr-of (field (deref u) status)))))"
        ),
        "{out}"
    );
}

#[test]
fn program_counter_and_stack_builtins() {
    let out = typed(
        &["--target", "rv32emc_xcheriot"],
        "void *pc(void) { return __builtin_cheri_program_counter_get(); }\nvoid *sp(void) { return __builtin_cheri_stack_get(); }\n",
    );
    assert!(
        out.contains("(cap-pcc)") && out.contains("(cap-csp)"),
        "{out}"
    );
}

#[test]
fn a_cheriot_attribute_on_the_wrong_declaration_is_e002() {
    let r = typed_run(
        &["--target", "rv32emc_xcheriot"],
        "int x __attribute__((cheriot_compartment(\"c\")));\n",
    );
    assert_eq!(r.codes(), vec!["E002"], "{}", r.stderr);
    assert!(r.stderr.contains("belongs on a function"), "{}", r.stderr);
}

#[test]
fn cheri_callbacks_are_marked() {
    let out = typed(
        &["--target", "rv32emc_xcheriot"],
        "typedef __attribute__((cheri_ccallback)) void (*CB)(void *);\n\
         __attribute__((cheri_ccallback)) void work(void *p) {}\n\
         void run(CB cb, void *p) { cb(p); }\n\
         CB get(void) { return work; }\n",
    );
    assert!(out.contains(":callback true"), "{out}");
    assert!(out.contains("(fn {:callback true} ["), "{out}");
}

#[test]
fn static_names_are_private_and_others_public() {
    let out = typed(
        &[],
        "static int count;\nstatic int bump(void) { return ++count; }\nint g;\n\
         int api(void) { static int calls; calls++; return bump() + calls + g; }\n\
         const char *hello(void) { return \"hi\"; }\n",
    );
    assert!(out.contains("(def ^{:private true} count i32 "), "{out}");
    assert!(out.contains("(defn bump {:private true} "), "{out}");
    assert!(out.contains("(def g i32 "), "{out}");
    assert!(out.contains("(defn api ["), "{out}");
    assert!(
        out.contains("(def ^{:static true, :private true} api.calls i32 "),
        "{out}"
    );
    assert!(
        out.contains("(def ^{:static true, :private true} str.1 "),
        "{out}"
    );
    assert!(!out.contains(":pub"), "{out}");
}

#[test]
fn a_prototypes_attributes_are_a_functions() {
    let r = typed_run(
        &["--target", "rv32emc_xcheriot"],
        "int entry(void) __attribute__((cheriot_compartment(\"c\")));\nint call(void) { return entry(); }\n",
    );
    assert!(r.codes().is_empty(), "{}", r.stderr);
    assert!(
        r.stdout.contains(
            "(extern c/entry {:abi :c, :cpp/mangled \"_Z5entryv\", :compartment \"c\", :entry true}"
        ),
        "{}",
        r.stdout
    );
}

#[test]
fn c99_vlas_and_sizeof_val() {
    let source = "\
typedef unsigned long size_t;\n\
int sum(int n) {\n\
    int a[n];\n\
    int b[n + 1];\n\
    a[0] = (int)sizeof(a);\n\
    b[0] = (int)sizeof(int[n]);\n\
    return a[0] + b[0];\n\
}\n";
    let out = typed(&[], source);
    assert!(
        out.contains("(vla-alloc (vla i32 n) (cast usize n))"),
        "{out}"
    );
    assert!(out.contains("(defer (vla-restore a))"), "{out}");
    assert!(out.contains("(vla-alloc (vla i32 vla.1) vla.1)"), "{out}");
    assert!(out.contains("(defer (vla-restore b))"), "{out}");
    assert!(out.contains("(sizeof-val a)"), "{out}");
    assert!(
        out.contains("(mul.wrap (cast usize n) (sizeof i32))"),
        "{out}"
    );

    let one_past = "\
int vla_end(int n) {\n\
    int a[n];\n\
    int *end = &a[n];\n\
    return (int)(end - &a[0]);\n\
}\n";
    let end_out = typed(&[], one_past);
    assert!(
        end_out.contains("(addr-of (index a"),
        "expected &a[n] to preserve (addr-of (index ...)) for one-past-end check:\n{end_out}"
    );
}

#[test]
fn c99_fam_and_pragma_pack_layout() {
    let source = "\
#pragma pack(2)\n\
struct packed2 { char a; int b; };\n\
#pragma pack()\n\
struct pkt { int len; unsigned char data[]; };\n\
int sizes(struct pkt *p) {\n\
    return (int)sizeof(struct packed2) + (int)sizeof(struct pkt) + p->data[1];\n\
}\n";
    let out = typed(&[], source);
    assert!(
        out.contains("(record packed2 {:repr :c, :packed 2} [a char, b i32])"),
        "{out}"
    );
    assert!(
        out.contains("(record pkt {:repr :c} [len i32, data (fam u8)])"),
        "{out}"
    );
    assert!(
        out.contains("(index (field (deref p) data) (the i32 1))"),
        "{out}"
    );
}

#[test]
fn c99_complex_long_double_and_hex_floats() {
    let source = "\
long double add_ld(long double a, long double b) { return a + b + 0x1.8p+1L; }\n\
_Complex float cf_ops(_Complex float a, _Complex float b) { return (a + b) * (a - b) / b; }\n\
double cd_parts(_Complex double z) {\n\
    _Complex double c = __builtin_complex(1.0, 2.0);\n\
    _Complex double w = ~c;\n\
    return __real__ z + __imag__ w;\n\
}\n\
_Complex long double cld_id(_Complex long double z) { return z; }\n";
    let out = typed(&[], source);
    assert!(out.contains("(defn add_ld [a f128, b f128] f128"), "{out}");
    assert!(out.contains("(the f128 3.0)"), "{out}");
    assert!(
        out.contains("(defn cf_ops [a (complex f32), b (complex f32)] (complex f32)"),
        "{out}"
    );
    assert!(out.contains("(complex-add a b)"), "{out}");
    assert!(out.contains("(complex-sub a b)"), "{out}");
    assert!(out.contains("(complex-mul "), "{out}");
    assert!(out.contains("(complex-div "), "{out}");
    assert!(
        out.contains("(complex-make (the f64 1.0) (the f64 2.0))"),
        "{out}"
    );
    assert!(out.contains("(complex-conj c)"), "{out}");
    assert!(out.contains("(complex-real z)"), "{out}");
    assert!(out.contains("(complex-imag w)"), "{out}");
    assert!(out.contains("(complex f128)"), "{out}");
}

#[test]
fn c99_setjmp_fenv_and_stdarg() {
    let source = "\
typedef int jmp_buf[16];\n\
typedef __builtin_va_list va_list;\n\
int use_setjmp(jmp_buf env) {\n\
    if (setjmp(env) == 0) { longjmp(env, 1); }\n\
    return 0;\n\
}\n\
int use_fenv(int mode, int mask) {\n\
    int r = fegetround();\n\
    fesetround(mode);\n\
    int e = fetestexcept(mask);\n\
    feclearexcept(mask);\n\
    return r + e;\n\
}\n\
int sum_va(int n, ...) {\n\
    va_list ap;\n\
    va_list copy;\n\
    __builtin_va_start(ap, n);\n\
    __builtin_va_copy(copy, ap);\n\
    int x = __builtin_va_arg(ap, int);\n\
    __builtin_va_end(copy);\n\
    __builtin_va_end(ap);\n\
    return x;\n\
}\n";
    let out = typed(&[], source);
    assert!(out.contains("(cast i32 (setjmp "), "{out}");
    assert!(out.contains("(longjmp "), "{out}");
    assert!(out.contains("(cast i32 (fe-get-round))"), "{out}");
    assert!(out.contains("(cast i32 (fe-set-round mode))"), "{out}");
    assert!(out.contains("(cast i32 (fe-test-except mask))"), "{out}");
    assert!(out.contains("(cast i32 (fe-clear-except mask))"), "{out}");
    assert!(
        out.contains("(defn sum_va {:variadic true} [n i32] i32"),
        "{out}"
    );
    assert!(out.contains("(va-list)"), "{out}");
    assert!(out.contains("(va-start ap n)"), "{out}");
    assert!(out.contains("(va-copy c.copy ap)"), "{out}");
    assert!(out.contains("(va-arg i32 ap)"), "{out}");
    assert!(out.contains("(va-end c.copy)"), "{out}");
    assert!(out.contains("(va-end ap)"), "{out}");
}

#[test]
fn c99_explicit_atomic_orderings_and_fences() {
    let source = "\
int ops(int *p, int *exp) {\n\
    int v = __atomic_load_n(p, __ATOMIC_ACQUIRE);\n\
    __atomic_store_n(p, v, __ATOMIC_RELEASE);\n\
    __atomic_fetch_add(p, 1, __ATOMIC_ACQ_REL);\n\
    __atomic_compare_exchange_n(p, exp, 2, 0, __ATOMIC_ACQ_REL, __ATOMIC_RELAXED);\n\
    __atomic_thread_fence(__ATOMIC_SEQ_CST);\n\
    __atomic_signal_fence(__ATOMIC_ACQUIRE);\n\
    return __atomic_is_lock_free(4, p) ? v : 0;\n\
}\n";
    let out = typed(&[], source);
    assert!(out.contains("^{:order :acquire} (deref (deref "), "{out}");
    assert!(out.contains("^{:order :release} (reset! "), "{out}");
    assert!(out.contains("^{:order :acq-rel} (swap-vals! "), "{out}");
    assert!(
        out.contains("^{:order :acq-rel, :failure-order :relaxed} (compare-and-set-vals! "),
        "{out}"
    );
    assert!(out.contains("(atomic-fence :seq-cst)"), "{out}");
    assert!(out.contains("(compiler-fence :acquire)"), "{out}");
    assert!(
        out.contains("(atomic-is-lock-free? (the usize 4))"),
        "{out}"
    );
}

#[test]
fn c99_asm_labels_sections_restrict_and_compound_lit() {
    let source = "\
__asm__(\".section .custom, \\\"ax\\\", @progbits\\n.globl boot_entry\\n.align 4\");\n\
__asm__(\".globl alias_sym\\nalias_sym = target_sym\");\n\
extern int ext_fn(void) __asm__(\"real_ext_fn\");\n\
int local_fn(void) __asm__(\"exported_local_fn\");\n\
int local_fn(void) { return ext_fn(); }\n\
struct pt { int x; int y; };\n\
int use_rc(int *restrict p) {\n\
    struct pt *q = &(struct pt){ .x = 5, .y = 6 };\n\
    return *p + q->x;\n\
}\n";
    let out = typed(&[], source);
    assert!(
        out.contains("(asm-section .custom {:flags \"ax\", :type \"progbits\"} (.globl boot_entry) (.align 4))"),
        "{out}"
    );
    assert!(
        out.contains("(asm-global (.globl alias_sym) (.set alias_sym target_sym))"),
        "{out}"
    );
    assert!(out.contains("(c/real_ext_fn)"), "{out}");
    assert!(
        out.contains("(extern c/real_ext_fn {:abi :c, :cpp/mangled \"real_ext_fn\"} [] i32)"),
        "{out}"
    );
    assert!(
        out.contains("(asm-global (.globl exported_local_fn) (.set exported_local_fn local_fn))"),
        "{out}"
    );
    assert!(out.contains("[p (ptr i32) {:restrict true}]"), "{out}");
    assert!(
        out.contains("(addr-of (compound-lit pt (make pt {:x (the i32 5), :y (the i32 6)})))"),
        "{out}"
    );
}

#[test]
fn c99_contract_table_reads_and_matches_math_calls() {
    use cap_common::system::system::System;
    let dir = crate::scratch("c99-contract-table");
    let mut system = System::new();
    let directory = dir.to_str().unwrap().as_bytes().to_vec();
    let mut module = cap_infer::module::Module::new(&mut system, &directory, 8)
        .ok()
        .unwrap();
    let path = crate::root().join("tables/contracts/c99.lisp");
    let n = module
        .contracts
        .read(
            &mut system,
            path.to_str().unwrap().as_bytes(),
            &mut module.types,
            &directory,
        )
        .ok()
        .unwrap();
    assert!(n >= 100, "expected >= 100 C99 contracts, got {n}");
    let text = std::fs::read_to_string(path).unwrap();
    for line in text.lines().filter(|l| l.starts_with("(extern ")) {
        let name = line[8..].split(' ').next().unwrap();
        assert!(
            cap_lang_cc::typing::contracts::find(name.as_bytes()).is_some(),
            "{name}"
        );
    }
    let out = typed(
        &[],
        "double frexp(double x, int *exp);\ndouble f(double x, int *e) { return frexp(x, e); }\n",
    );
    assert!(
        out.contains("(extern c/frexp {:abi :c, :writes [exp (count 1)], :retains :none} [x f64, exp (ptr i32)] f64)"),
        "{out}"
    );
}

#[test]
fn purecap_uintptr_provenance_int_to_ptr_and_va_list() {
    let source = "\
typedef __UINTPTR_TYPE__ uintptr_t;\n\
typedef __builtin_va_list va_list;\n\
int *roundtrip(int *p) {\n\
    uintptr_t u = (uintptr_t)p;\n\
    u = u + 4;\n\
    return (int *)u;\n\
}\n\
int *from_plain_int(unsigned long a) { return (int *)a; }\n\
int *from_const_int(void) { return (int *)0x1000UL; }\n\
int *va_ptr(int n, ...) {\n\
    va_list ap;\n\
    __builtin_va_start(ap, n);\n\
    int *p = __builtin_va_arg(ap, int *);\n\
    __builtin_va_end(ap);\n\
    return p;\n\
}\n";
    for target in ["rv32emc_xcheriot", "rv64imacy"] {
        let r = crate::cc(&["--language", "c", "--target", target, "import"], source);
        let out = r.stdout;
        assert!(out.starts_with("(ns "), "{target}:\n{}", r.stderr);
        assert!(
            out.contains("(let [^:mut u (cast uintcap p)]"),
            "{target}:\n{out}"
        );
        assert!(
            out.contains("(add.wrap u (the uintcap 4))"),
            "{target}:\n{out}"
        );
        assert!(
            out.contains("(return (cast (ptr i32) u))"),
            "{target}:\n{out}"
        );
        assert!(
            out.contains("(cap-with-address (cast (ptr u8) nil) (cast usize a))"),
            "{target}:\n{out}"
        );
        assert!(
            out.contains("(cap-with-address (cast (ptr u8) nil) (the usize 4096))"),
            "{target}:\n{out}"
        );
        assert!(out.contains("(va-list)"), "{target}:\n{out}");
        assert!(out.contains("(va-start ap n)"), "{target}:\n{out}");
        assert!(out.contains("(va-arg (ptr i32) ap)"), "{target}:\n{out}");
    }
}

#[test]
fn safety_attributes_lower_to_cap_lisp_metadata() {
    let source = "\
struct Packet {\n\
    unsigned int len;\n\
    unsigned char * __attribute__((counted_by(len))) data;\n\
    unsigned char * __attribute__((sized_by(len))) raw;\n\
    unsigned char * __attribute__((ended_by(end))) begin;\n\
    unsigned char *end;\n\
    unsigned char * __attribute__((counted_by_or_null(len))) opt;\n\
};\n\
void release_int(int *p);\n\
int *borrow_view(int *p) __attribute__((lifetimebound)) { return p; }\n\
void sink_noescape(int *p) __attribute__((noescape)) { (void)p; }\n\
void *make_owner(void) __attribute__((owner)) { return 0; }\n\
void use_cleanup(void) {\n\
    int __attribute__((cleanup(release_int))) fd = 3;\n\
    (void)fd;\n\
}\n";
    let out = typed(&[], source);
    assert!(out.contains(":counted-by len"), "{out}");
    assert!(out.contains(":sized-by len"), "{out}");
    assert!(out.contains(":ended-by end"), "{out}");
    assert!(out.contains(":counted-by-or-null len"), "{out}");
    assert!(out.contains(":lifetimebound true"), "{out}");
    assert!(out.contains(":noescape true"), "{out}");
    assert!(out.contains(":owner true"), "{out}");
    assert!(out.contains("(c/release_int (addr-of fd))"), "{out}");
}
