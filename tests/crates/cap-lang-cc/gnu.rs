// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;
use crate::typing::{typed, typed_run};

#[test]
fn computed_goto_is_go_indirect_over_the_taken_labels() {
    let out = typed(
        &[],
        "int f(int i) {\n\
           static void *t[] = {&&a, &&b};\n\
           goto *t[i];\n\
         a: return 1;\n\
         b: return 2;\n\
         }",
    );
    assert!(
        out.contains("[^:mut t (the (array label 2) (uninit (array label 2)))]"),
        "{out}"
    );
    assert!(
        out.contains("(set! t (make (array label 2) (label-address a) (label-address b)))"),
        "{out}"
    );
    assert!(out.contains("(go-indirect (index t i))"), "{out}");
    assert!(
        out.contains("\na\n(return (the i32 1))\nb\n(return (the i32 2)))"),
        "{out}"
    );
    let out = typed(
        &[],
        "int f(int c) { void *k = c ? &&x : &&y; goto *k; x: return 1; y: return 2; }",
    );
    assert!(
        out.contains("[^:mut k (the label (uninit label))]"),
        "{out}"
    );
    assert!(
        out.contains("(set! k (if (ne c (the i32 0)) (label-address x) (label-address y)))"),
        "{out}"
    );
    assert!(out.contains("(go-indirect k)"), "{out}");
}

#[test]
fn label_values_stay_in_their_function() {
    for (source, what) in [
        ("void *f(void) { a: return &&a; }", "label address"),
        ("long f(void) { a: return (long)&&a; }", "label address"),
        (
            "int f(int i) { static void *s = &&a; s = &&b; goto *s; a: return 1; b: return 2; }",
            "kept between calls",
        ),
        ("int f(void *p) { goto *p; }", "`goto *`"),
    ] {
        let r = typed_run(&[], source);
        assert_eq!(r.codes(), vec!["X005"], "{source}: {}", r.stderr);
        assert!(r.stderr.contains(what), "{source}: {}", r.stderr);
    }
}

#[test]
fn asm_goto_names_its_successors() {
    let out = typed(
        &[],
        "int f(int x) {\n\
           asm goto(\"beqz %0, %l1\" : : \"r\"(x) : \"memory\" : out);\n\
           return 0;\n\
         out:\n\
           return 1;\n\
         }",
    );
    assert!(
        out.contains("(asm {:goto [out]} [(in \"r\" x), (clobber \"memory\")] \"beqz %0, %l1\")"),
        "{out}"
    );
    assert!(out.contains("\nout\n(return (the i32 1))"), "{out}");
    let out = typed(
        &[],
        "int f(int x) { int y; asm volatile(\"add %0, %1, %[k]\" : \"=r\"(y) : \"r\"(x), [k] \"i\"(4) : \"a0\"); return y; }",
    );
    assert!(
        out.contains("(asm {:volatile true} [(out \"=r\" y), (in \"r\" x), (in k \"i\" 4), (clobber \"a0\")] \"add %0, %1, %[k]\")"),
        "{out}"
    );
}

#[test]
fn statement_expressions_are_begins_with_their_locals() {
    let out = typed(
        &[],
        "int f(int x) { int y = ({ int z = x; if (z) z++; z * 2; }); ({ y++; }); return y; }",
    );
    assert!(
        out.contains("[^:mut y (begin\n(let [^:mut z x]\n(if (ne z (the i32 0)) (set! z (add.trap z (the i32 1))))\n(mul.trap z (the i32 2))))]"),
        "{out}"
    );
    assert!(
        out.contains("(begin\n(set! y (add.trap y (the i32 1))))"),
        "{out}"
    );
    let out = typed(
        &[],
        "int f(int x) { int r = 0; r = x++ + ({ x; }); return r; }",
    );
    assert!(out.contains("(let [t."), "{out}");
    let out = typed(&[], "int f(void) { return ({ l: 1; }); }");
    assert!(out.contains("tagbody"), "{out}");
}

#[test]
fn elvis_generic_compound_literals_and_ranges() {
    let out = typed(
        &[],
        "struct p { int a, b; };\n\
         int f(int *q, int x) {\n\
           int *r = q ?: &x;\n\
           int g = _Generic(x, long: 1, int: 2, default: 3);\n\
           struct p s = (struct p){ .b = 4 };\n\
           int a[6] = { [1 ... 3] = 7, [5] = 9 };\n\
           return *r + g + s.b + a[2];\n\
         }",
    );
    assert!(
        out.contains(
            "[^:mut r (the (ptr i32) (let [elvis.1 q] (if (ne elvis.1 nil) elvis.1 (addr-of x))))]"
        ),
        "{out}"
    );
    assert!(out.contains("[^:mut g (the i32 2)]"), "{out}");
    assert!(out.contains("(make p {:b (the i32 4)})"), "{out}");
    assert!(
        out.contains("(make (array i32 6) (the i32 0) (the i32 7) (the i32 7) (the i32 7) (the i32 0) (the i32 9))"),
        "{out}"
    );
}

#[test]
fn builtins_are_forms_or_library_calls() {
    let out = typed(
        &[],
        "typedef unsigned long size_t;\n\
         void *memset(void *s, int c, size_t n);\n\
         struct q { char c; int i; };\n\
         int f(int x, char *b) {\n\
           _Static_assert(__builtin_offsetof(struct q, i) == 4, \"layout\");\n\
           if (__builtin_expect(x < 0, 0)) __builtin_trap();\n\
           __builtin_memset(b, 0, 4);\n\
           __builtin_memset(b, 0, 32);\n\
           __builtin_prefetch(b);\n\
           if (x > 9) __builtin_unreachable();\n\
           return __builtin_constant_p(3) + __builtin_constant_p(x)\n\
             + __builtin_types_compatible_p(int, long) + __builtin_choose_expr(1, 5, b)\n\
             + (int)__builtin_offsetof(struct q, i);\n\
         }",
    );
    assert!(
        out.contains("(if (ne (cast i64 (if (lt x (the i32 0)) (the i32 1) (the i32 0))) (the i64 0)) (trap))"),
        "{out}"
    );
    assert!(out.contains("(set! (index ms.d."), "{out}");
    assert!(
        out.contains("(c/memset (cast (ptr u8) b) (the i32 0) (the usize 32))"),
        "{out}"
    );
    assert!(out.contains("(begin (begin))"), "{out}");
    assert!(
        out.contains("(if (gt x (the i32 9)) (unreachable))"),
        "{out}"
    );
    assert!(out.contains("(return (the i32 10))"), "{out}");
    let out = typed(
        &[],
        "typedef unsigned long size_t; struct q { char c; int i; }; size_t g(size_t n) { return n + __builtin_offsetof(struct q, i); }",
    );
    assert!(out.contains("(add.wrap n (offsetof q i))"), "{out}");
    let r = cc(
        &["parse"],
        "#if __has_builtin(__builtin_expect) && !__has_builtin(__builtin_clz)\nint ok;\n#endif\n",
    );
    assert!(r.stdout.contains("(def ok"), "{}", r.stdout);
}

#[test]
fn local_labels_and_types_declared_in_functions() {
    let out = typed(
        &[],
        "int f(int x) { struct s { int a; } v = { x }; { __label__ l; goto l; l: ; } return v.a; }",
    );
    assert!(out.contains("(record s {:repr :c} [a i32])"), "{out}");
    assert!(out.contains("(go l)"), "{out}");
    let out = typed(
        &[],
        "int f(int x) { { __label__ l; l: x++; } { __label__ l; l: x++; } return x; }",
    );
    assert!(out.contains("tagbody"), "{out}");
    assert!(out.contains("\nl\n") || out.contains("l."), "{out}");
}

#[test]
fn offsetof_folds_a_member_designator() {
    let out = typed(
        &[],
        "typedef unsigned long size_t;\n\
         struct in { int a; int b; };\n\
         struct s { int x; struct in in; int arr[4]; };\n\
         size_t f(void) { return __builtin_offsetof(struct s, in.b); }\n\
         size_t g(void) { return __builtin_offsetof(struct s, arr[2]) + 0; }\n\
         int h(void) { return (int)__builtin_offsetof(struct s, in) + (int)__builtin_offsetof(struct s, in.b); }",
    );
    assert!(
        out.contains("(defn f [] usize\n(return (the usize 8)))"),
        "{out}"
    );
    assert!(out.contains("(return (the usize 20))"), "{out}");
    assert!(out.contains("(return (the i32 12))"), "{out}");
}

#[test]
fn linux_m1_m2_c_extensions() {
    let out = typed(
        &[],
        "register unsigned long cur_tp __asm__(\"tp\");\n\
         extern void dead_target(void);\n\
         extern int side_effect(void);\n\
         static inline int always_false(void) { return 0; }\n\
         int weak_var __attribute__((weak));\n\
         int weak_var = 7;\n\
         unsigned long f(void) {\n\
             if (side_effect() && always_false()) dead_target();\n\
             return cur_tp + __builtin_strlen(\"hello\");\n\
         }",
    );
    assert!(out.contains(":weak true"), "{out}");
    assert!(out.contains("mv %0, tp"), "{out}");
    assert!(out.contains("(the usize 5)"), "{out}");
    assert!(!out.contains("(dead_target)"), "{out}");
}

#[test]
fn large_gnu_case_range_lowers_with_bounds_checks() {
    let out = typed(
        &[],
        "int classify(unsigned int x) {\n\
             switch (x) {\n\
             case 1: return 10;\n\
             case 0x70000000U ... 0x7fffffffU: return 20;\n\
             default: return 30;\n\
             }\n\
         }",
    );
    assert!(out.contains("(ge "), "{out}");
    assert!(out.contains("(le "), "{out}");
}

#[test]
fn statement_expression_hoisted_struct_sees_local_typeof() {
    let out = typed(
        &[],
        "struct __kfifo { int x; };\n\
         union fifo { struct __kfifo kfifo; unsigned char *type; };\n\
         int f(union fifo *f0) {\n\
             int n = 0;\n\
             ({\n\
                 typeof((f0) + 1) __tmp = (f0);\n\
                 n = (int)sizeof(struct { typeof(*__tmp->type) *t; });\n\
             });\n\
             return n;\n\
         }",
    );
    assert!(out.contains("(defn f "), "{out}");
}

#[test]
fn leading_digit_filename_produces_valid_ns_symbol() {
    let dir = std::env::temp_dir().join("cap-test-digit-ns");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("8250_core.c");
    std::fs::write(&path, "int serial_ok(void) { return 1; }\n").unwrap();
    let r = cc(&["import", path.to_str().unwrap()], "");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.starts_with("(ns _8250_core "), "{}", r.stdout);
}

#[test]
fn flat_scoped_guard_runs_cleanup_attribute() {
    let out = typed(
        &[],
        "extern void release(int *p);\n\
         extern int acquire(void);\n\
         int work(int x) {\n\
             int r = 0;\n\
             for (int scope __attribute__((cleanup(release))) = acquire(); 1; ({ goto done; }))\n\
                 if (0) {\n\
                 done:\n\
                     break;\n\
                 } else {\n\
                     r = x + scope;\n\
                 }\n\
             return r;\n\
         }",
    );
    assert!(
        out.contains("(c/release (addr-of scope))"),
        "expected cleanup attribute to run on exit from flat scoped_guard for-loop:\n{out}"
    );
}

#[test]
fn wrapv_signed_left_shift_uses_mask_not_trap() {
    let out = typed(&["-fwrapv"], "unsigned f(int k) { return 1 << k; }");
    assert!(
        out.contains("(shl.mask "),
        "expected -fwrapv signed << to lower to shl.mask:\n{out}"
    );
    assert!(
        !out.contains("(shl.trap "),
        "did not expect shl.trap under -fwrapv:\n{out}"
    );
}
