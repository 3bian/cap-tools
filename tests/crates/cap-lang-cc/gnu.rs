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

#[test]
fn extern_global_asm_label_redeclaration_emits_alias() {
    let out = typed(
        &[],
        "extern int foo (int x) __asm (\"xyzzy\");\n\
         int bar (int x) { return x; }\n\
         extern __typeof (bar) foo __attribute ((weak, alias (\"bar\")));\n\
         extern int dfoo;\n\
         extern __typeof (dfoo) dfoo __asm (\"abccb\");\n\
         int dfoo = 1;\n",
    );
    assert!(
        out.contains("(.globl abccb) (.set abccb dfoo)"),
        "expected extern __asm(\"abccb\") global redeclaration to emit alias:\n{out}"
    );
}

#[test]
fn tls_model_and_access_attributes_are_accepted() {
    let out = typed(
        &[],
        "extern __thread int errno_slot __attribute__((tls_model(\"initial-exec\")));\n\
         extern int read_buf(const void *p, int n) __attribute__((__access__(read_only, 1, 2)));\n\
         int read_errno(void) { return errno_slot + read_buf(0, 0); }\n",
    );
    assert!(out.contains("(defn read_errno "), "{out}");
}

#[test]
fn typedef_mode_sync_synchronize_and_mempcpy_stpcpy_builtins_work() {
    let out = typed(
        &[],
        "typedef int reg_t __attribute__((__mode__(__word__)));\n\
         typedef unsigned unwind_ptr_t __attribute__((__mode__(__pointer__)));\n\
         typedef unsigned long exc_cls_t __attribute__((__mode__(__DI__)));\n\
         typedef unsigned int fpu_t __attribute__((__mode__(__SI__)));\n\
         struct s { exc_cls_t c; reg_t w; unwind_ptr_t p; fpu_t f; };\n\
         void *copy_end(void *d, const void *s, unsigned long n) {\n\
             __sync_synchronize();\n\
             return __builtin_mempcpy(d, s, n);\n\
         }\n\
         char *copy_str_end(char *d, const char *s) {\n\
             return __builtin_stpcpy(d, s);\n\
         }\n",
    );
    assert!(out.contains("(atomic-fence :seq-cst)"), "{out}");
    assert!(out.contains("(c/mempcpy "), "{out}");
    assert!(out.contains("(c/stpcpy "), "{out}");
}

#[test]
fn libc_hidden_proto_and_hidden_def_alias_pattern_works() {
    let out = typed(
        &[],
        "extern int hidden_fn(int);\n\
         extern __typeof(hidden_fn) hidden_fn __asm__(\"__GI_hidden_fn\") __attribute__((visibility(\"hidden\")));\n\
         int hidden_fn(int x) { return x + 1; }\n\
         extern __typeof(hidden_fn) __EI_hidden_fn __asm__(\"hidden_fn\");\n\
         extern __typeof(hidden_fn) __EI_hidden_fn __attribute__((alias(\"__GI_hidden_fn\")));\n\
         extern __typeof(hidden_fn) alias_hidden __attribute__((weak, alias(\"__GI_hidden_fn\")));\n",
    );
    assert!(out.contains("(.set __GI_hidden_fn hidden_fn)"), "{out}");
    assert!(out.contains("(.weak alias_hidden) (.set alias_hidden __GI_hidden_fn)"), "{out}");
    assert!(!out.contains("(.set hidden_fn __EI_hidden_fn)"), "{out}");
    assert!(!out.contains("(defalias __EI_hidden_fn"), "{out}");
}

#[test]
fn atomic_compare_exchange_casts_mismatched_expected_pointer() {
    let out = typed(
        &[],
        "int f(int *p, unsigned int exp) {\n\
             return __atomic_compare_exchange_n(p, &exp, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED);\n\
         }\n\
         int g(int *p, void *exp) {\n\
             return __atomic_compare_exchange_n(p, exp, 2, 1, __ATOMIC_ACQ_REL, __ATOMIC_RELAXED);\n\
         }\n",
    );
    assert!(out.contains("(cast (ptr i32) "), "{out}");
}

#[test]
fn wide_string_with_embedded_nul_emits_valid_lisp() {
    let out = typed(&[], "const int *w = L\"a\\0b\";\n");
    assert!(out.contains("(def w "), "{out}");
}

#[test]
fn ieee754_float_builtins_and_frame_address_lower_cleanly() {
    let out = typed(
        &[],
        "double f_inf(void) { return __builtin_inf() + __builtin_huge_val(); }\n\
         float f_nan(void) { return __builtin_nanf(\"\") + __builtin_nansf(\"\"); }\n\
         long double f_ldbl(long double a, long double b) {\n\
             return __builtin_copysignl(__builtin_huge_vall(), b) + __builtin_nanl(\"\");\n\
         }\n\
         int f_cls(double x) {\n\
             return __builtin_isfinite(x) + __builtin_isinf_sign(x) + __builtin_signbit(x);\n\
         }\n\
         void *f_fp(void) { return __builtin_frame_address(0); }\n",
    );
    assert!(out.contains("(defn f_inf "), "{out}");
    assert!(out.contains("(defn f_ldbl "), "{out}");
    assert!(out.contains("(defn f_cls "), "{out}");
    assert!(out.contains("(defn f_fp "), "{out}");
}

#[test]
fn header_extern_asm_rename_emits_declaration_for_inline_caller() {
    let out = typed(
        &[],
        "extern const char arr[10];\n\
         extern __typeof(arr) arr __asm__(\"__GI_arr\") __attribute__((visibility(\"hidden\")));\n\
         static inline char get0(void) { return arr[0]; }\n\
         char entry(void) { return get0(); }\n",
    );
    assert!(out.contains("(def ^{:extern true} c/__GI_arr "), "{out}");
}

#[test]
fn gnu_inline_with_asm_redirect_does_not_export_global_alias() {
    let before = typed(
        &[],
        "extern int foo(int x) __asm__(\"__GI_foo\");\n\
         extern __inline __attribute__((__gnu_inline__)) int foo(int x) { return x + 1; }\n\
         int caller(int y) { return foo(y); }\n",
    );
    assert!(!before.contains("(.globl __GI_foo)"), "{before}");
    assert!(before.contains(":private true"), "{before}");

    let after = typed(
        &[],
        "extern __inline __attribute__((__gnu_inline__)) int bar(int x) { return x + 2; }\n\
         extern __typeof(bar) bar __asm__(\"__GI_bar\") __attribute__((visibility(\"hidden\")));\n\
         int caller(int y) { return bar(y); }\n",
    );
    assert!(!after.contains("(.globl __GI_bar)"), "{after}");
    assert!(after.contains(":private true"), "{after}");
}

#[test]
fn block_scope_extern_typeof_function_emits_extern_not_global_def() {
    let out = typed(
        &[],
        "extern void foo(void);\n\
         void caller(void) {\n\
             extern __typeof__(foo) foo __attribute__((weak));\n\
             if (foo != 0) foo();\n\
         }\n",
    );
    assert!(out.contains("(extern c/foo {:abi :c, :weak true} [] unit)"), "{out}");
    assert!(!out.contains("(def ^{:extern true"), "{out}");
}
