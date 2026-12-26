// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::export::normal;
use crate::{cc, root};

const TARGET: [&str; 2] = ["--target", "rv32emc_xcheriot"];

const C_LAWS: [(&str, &str, &str); 76] = [
    ("let", "(let [", "int f(int x) { int y = x; return y; }\n"),
    (
        "set!",
        "(set! ",
        "int f(int x) { int y; y = x; return y; }\n",
    ),
    ("the", "(the ", "int f(int x) { return x + 1; }\n"),
    (
        "begin",
        "(begin",
        "int f(int x) { { int y = x; x = y + 1; } return x; }\n",
    ),
    (
        "if",
        "(if ",
        "int f(int x) { if (x > 1) return x; return 1; }\n",
    ),
    (
        "while",
        "(while ",
        "int f(int x) { while (x > 0) x--; return x; }\n",
    ),
    (
        "loop",
        "(loop",
        "int f(int x) { for (;;) { if (x == 0) break; x--; } return x; }\n",
    ),
    (
        "break",
        "(break",
        "int f(int x) { for (;;) { if (x == 0) break; x--; } return x; }\n",
    ),
    (
        "continue",
        "(continue",
        "int f(int x) { int n = 0; while (x > 0) { x--; if (x == 3) continue; n++; } return n; }\n",
    ),
    ("return", "(return ", "int f(int x) { return x; }\n"),
    (
        "switch",
        "(switch ",
        "int f(int x) { switch (x) { case 1: return 2; default: return 0; } }\n",
    ),
    (
        "case",
        "(case ",
        "int f(int x) { switch (x) { case 1: return 2; default: return 0; } }\n",
    ),
    (
        "default",
        "(default",
        "int f(int x) { switch (x) { case 1: return 2; default: return 0; } }\n",
    ),
    (
        "fallthrough",
        "(fallthrough",
        "int f(int x) { switch (x) { case 1: x++; case 2: return x; default: return 0; } }\n",
    ),
    (
        "tagbody",
        "(tagbody",
        "int f(int x) { again: x--; if (x > 0) goto again; return x; }\n",
    ),
    (
        "go",
        "(go ",
        "int f(int x) { again: x--; if (x > 0) goto again; return x; }\n",
    ),
    (
        "unreachable",
        "(unreachable",
        "int f(int x) { if (x) __builtin_unreachable(); return x; }\n",
    ),
    (
        "trap",
        "(trap",
        "int f(int x) { if (x) __builtin_trap(); return x; }\n",
    ),
    (
        "field",
        "(field ",
        "struct s { int a; }; int f(struct s v) { return v.a; }\n",
    ),
    ("index", "(index ", "int f(int *a) { return a[1]; }\n"),
    ("deref", "(deref ", "int f(int *p) { return *p; }\n"),
    ("addr-of", "(addr-of ", "int *f(int *a) { return &a[1]; }\n"),
    (
        "add.wrap",
        "(add.wrap ",
        "unsigned f(unsigned x) { return x + 1; }\n",
    ),
    (
        "sub.wrap",
        "(sub.wrap ",
        "unsigned f(unsigned x) { return x - 1; }\n",
    ),
    ("sub.trap", "(sub.trap ", "int f(int x) { return x - 1; }\n"),
    (
        "mul.wrap",
        "(mul.wrap ",
        "unsigned f(unsigned x) { return x * 3; }\n",
    ),
    (
        "div.trap",
        "(div.trap ",
        "int f(int x, int y) { return x / y; }\n",
    ),
    (
        "shl.trap",
        "(shl.trap ",
        "int f(int x, int n) { return x << n; }\n",
    ),
    (
        "shl.mask",
        "(shl.mask ",
        "unsigned f(unsigned x) { return x << 3; }\n",
    ),
    (
        "shr.trap",
        "(shr.trap ",
        "unsigned f(unsigned x, int n) { return x >> n; }\n",
    ),
    (
        "sar.trap",
        "(sar.trap ",
        "int f(int x, int n) { return x >> n; }\n",
    ),
    ("and", "(and ", "int f(int x) { return x & 3; }\n"),
    ("or", "(or ", "int f(int x) { return x | 3; }\n"),
    ("xor", "(xor ", "int f(int x) { return x ^ 3; }\n"),
    ("not", "(not ", "int f(int x) { return ~x; }\n"),
    ("eq", "(eq ", "int f(int x) { return x == 3; }\n"),
    ("ne", "(ne ", "int f(int x) { return x != 3; }\n"),
    ("lt", "(lt ", "int f(int x) { return x < 3; }\n"),
    ("le", "(le ", "int f(int x) { return x <= 3; }\n"),
    ("gt", "(gt ", "int f(int x) { return x > 3; }\n"),
    ("ge", "(ge ", "int f(int x) { return x >= 3; }\n"),
    ("cast", "(cast ", "char f(int x) { return (char)x; }\n"),
    (
        "cast.trap",
        "(cast.trap ",
        "int f(double d) { return (int)d; }\n",
    ),
    (
        "reset!",
        "(reset! ",
        "void f(int *p, int v) { __atomic_store_n(p, v, 5); }\n",
    ),
    (
        "reset-vals!",
        "(reset-vals! ",
        "int f(int *p, int v) { return __atomic_exchange_n(p, v, 5); }\n",
    ),
    (
        "compare-and-set-vals!",
        "(compare-and-set-vals! ",
        "_Bool f(int *p, int *e, int v) { return __atomic_compare_exchange_n(p, e, v, 0, 5, 5); }\n",
    ),
    (
        "swap!",
        "(swap! ",
        "int f(int *p, int v) { return __atomic_add_fetch(p, v, 5); }\n",
    ),
    (
        "swap-vals!",
        "(swap-vals! ",
        "int f(int *p, int v) { return __atomic_fetch_add(p, v, 5); }\n",
    ),
    (
        "asm",
        "(asm ",
        "void f(void) { __asm__ volatile(\"nop\"); }\n",
    ),
    (
        "make",
        "(make ",
        "struct s { int a; int b; }; struct s f(int x) { struct s v = { x, x }; return v; }\n",
    ),
    (
        "cap-address",
        "(cap-address ",
        "unsigned long f(void *p) { return __builtin_cheri_address_get(p); }\n",
    ),
    (
        "cap-with-address",
        "(cap-with-address ",
        "void *f(void *p, unsigned long a) { return __builtin_cheri_address_set(p, a); }\n",
    ),
    (
        "cap-add",
        "(cap-add ",
        "void *f(void *p) { return __builtin_cheri_address_increment(p, 4); }\n",
    ),
    (
        "cap-base",
        "(cap-base ",
        "unsigned long f(void *p) { return __builtin_cheri_base_get(p); }\n",
    ),
    (
        "cap-length",
        "(cap-length ",
        "unsigned long f(void *p) { return __builtin_cheri_length_get(p); }\n",
    ),
    (
        "cap-top",
        "(cap-top ",
        "unsigned long f(void *p) { return __builtin_cheri_top_get(p); }\n",
    ),
    (
        "cap-valid?",
        "(cap-valid? ",
        "_Bool f(void *p) { return __builtin_cheri_tag_get(p); }\n",
    ),
    (
        "cap-perms",
        "(cap-perms ",
        "unsigned long f(void *p) { return __builtin_cheri_perms_get(p); }\n",
    ),
    (
        "cap-narrow",
        "(cap-narrow ",
        "void *f(void *p, unsigned long n) { return __builtin_cheri_bounds_set_exact(p, n); }\n",
    ),
    (
        "cap-narrow-round",
        "(cap-narrow-round ",
        "void *f(void *p, unsigned long n) { return __builtin_cheri_bounds_set(p, n); }\n",
    ),
    (
        "representable-mask",
        "(representable-mask ",
        "unsigned long f(unsigned long n) { return __builtin_cheri_representable_alignment_mask(n); }\n",
    ),
    (
        "representable-length",
        "(representable-length ",
        "unsigned long f(unsigned long n) { return __builtin_cheri_round_representable_length(n); }\n",
    ),
    (
        "cap-equal-exact",
        "(cap-equal-exact ",
        "_Bool f(void *p, void *q) { return __builtin_cheri_equal_exact(p, q); }\n",
    ),
    (
        "cap-subset?",
        "(cap-subset? ",
        "_Bool f(void *p, void *q) { return __builtin_cheri_subset_test(p, q); }\n",
    ),
    (
        "cap-type",
        "(cap-type ",
        "unsigned long f(void *p) { return __builtin_cheri_type_get(p); }\n",
    ),
    (
        "cap-seal-entry",
        "(cap-seal-entry ",
        "void *f(void *p) { return __builtin_cheri_seal_entry(p); }\n",
    ),
    (
        "cap-seal",
        "(cap-seal ",
        "void *f(void *p, void *k) { return __builtin_cheri_seal(p, k); }\n",
    ),
    (
        "cap-unseal",
        "(cap-unseal ",
        "void *f(void *p, void *k) { return __builtin_cheri_unseal(p, k); }\n",
    ),
    (
        "cap-build",
        "(cap-build ",
        "void *f(void *a, void *b) { return __builtin_cheri_cap_build(a, b); }\n",
    ),
    (
        "cap-clear-tag",
        "(cap-clear-tag ",
        "void *f(void *p) { return __builtin_cheri_tag_clear(p); }\n",
    ),
    (
        "cap-and-perms",
        "(cap-and-perms ",
        "void *f(void *p) { return __builtin_cheri_perms_and(p, 0x7e); }\n",
    ),
    (
        "cap-pcc",
        "(cap-pcc",
        "void *f(void) { return __builtin_cheri_program_counter_get(); }\n",
    ),
    (
        "cap-csp",
        "(cap-csp",
        "void *f(void) { return __builtin_cheri_stack_get(); }\n",
    ),
    (
        "sizeof",
        "(cast u32 (sizeof s))",
        "struct s { int a; int b; };\nunsigned f(void) { return (unsigned)sizeof(struct s); }\n",
    ),
    (
        "alignof",
        "(cast u32 (alignof s))",
        "struct s { int a; int b; };\nunsigned f(void) { return (unsigned)_Alignof(struct s); }\n",
    ),
    (
        "offsetof",
        "(cast u32 (offsetof s b))",
        "struct s { int a; int b; };\nunsigned f(void) { return (unsigned)__builtin_offsetof(struct s, b); }\n",
    ),
];

fn round_trip_rows(table: &str) -> Vec<String> {
    keyed_rows(table, ":round-trips [")
}

fn keyed_rows(table: &str, key: &str) -> Vec<String> {
    table
        .lines()
        .filter(|l| l.starts_with("(construct "))
        .filter(|l| {
            l.split(key)
                .nth(1)
                .and_then(|r| r.split(']').next())
                .is_some_and(|r| r.split_whitespace().any(|w| w == ":c"))
        })
        .map(|l| {
            l["(construct ".len()..]
                .split(' ')
                .next()
                .unwrap()
                .to_string()
        })
        .collect()
}

fn import(c: &str) -> String {
    let r = cc(&[TARGET[0], TARGET[1], "import"], c);
    assert!(r.stdout.starts_with("(ns "), "{c}\n{}", r.stderr);
    r.stdout
}

#[test]
fn each_c_family_row_round_trips_in_c() {
    let table = std::fs::read_to_string(root().join("tables/lisp/c-family.lisp")).unwrap();
    let mut rows = round_trip_rows(&table);
    let mut cases: Vec<String> = C_LAWS.iter().map(|c| c.0.to_string()).collect();
    rows.sort();
    cases.sort();
    assert_eq!(rows, cases, "c-family.lisp's `:round-trips` against C_LAWS");
    for (head, want, source) in C_LAWS {
        let first = import(source);
        assert!(first.contains(want), "{head}: no `{want}`:\n{first}");
        let e = cc(&[TARGET[0], TARGET[1], "export"], &first);
        assert_eq!(e.status, 0, "{head}: {}", e.stderr);
        let second = import(&e.stdout);
        assert_eq!(
            normal(&second),
            normal(&first),
            "{head}: the C:\n{}",
            e.stdout
        );
    }
}

const C_LOWERED: [(&str, &str, &str); 2] = [
    (
        "sar.mask",
        "(ns t)\n(defn f [x i32, y i32] i32\n  (return (sar.mask x y)))\n",
        "return /* cap:origin rust sar.mask */ (x >> (y & 31));",
    ),
    (
        "shr.mask",
        "(ns t)\n(defn g [x u32, y u32] u32\n  (let [z (the u64 7)]\n    (return (cast u32 (shr.mask (add.wrap z (the u64 1)) y)))))\n",
        "/* cap:origin rust shr.mask */ ((z + 1ULL) >> (y & 63))",
    ),
];

#[test]
fn each_lowered_c_family_row_is_exported_to_c_with_its_origin_note() {
    let table = std::fs::read_to_string(root().join("tables/lisp/c-family.lisp")).unwrap();
    let mut rows = keyed_rows(&table, ":lowered [");
    let mut cases: Vec<String> = C_LOWERED.iter().map(|c| c.0.to_string()).collect();
    rows.sort();
    cases.sort();
    assert_eq!(rows, cases, "c-family.lisp's `:lowered` against C_LOWERED");
    for (head, lisp, want) in C_LOWERED {
        let e = cc(&[TARGET[0], TARGET[1], "export"], lisp);
        assert_eq!(e.status, 0, "{head}: {}", e.stderr);
        assert!(
            e.stdout.contains(want),
            "{head}: no `{want}`:\n{}",
            e.stdout
        );
    }
    let noted = "(ns t)\n(defn f [x i32, y i32] i32\n  (return ^{:origin {:from :rust, :form sar.mask}} (sar.trap x (and y (the i32 31)))))\n";
    let e = cc(&[TARGET[0], TARGET[1], "export"], noted);
    assert_eq!(e.status, 0, "{}", e.stderr);
    let want = "return /* cap:origin rust sar.mask */ (x >> (y & 31));";
    assert!(e.stdout.contains(want), "{}", e.stdout);
    let tail = "(ns t)\n(defn f [x u32, y u32] u32\n  (shr.mask x y))\n(defn g [x u32] u32\n  (if (gt x 1) (let [y (the u32 (add.trap x 1))] y) 1))\n";
    let e = cc(&[TARGET[0], TARGET[1], "export"], tail);
    assert_eq!(e.status, 0, "{}", e.stderr);
    for want in [
        "return /* cap:origin rust shr.mask */ (x >> (y & 31));",
        "return y;",
        "else return 1;",
    ] {
        assert!(e.stdout.contains(want), "no `{want}`:\n{}", e.stdout);
    }
    let back = cc(&[TARGET[0], TARGET[1], "import"], &e.stdout);
    assert_eq!(back.status, 0, "{}", back.stderr);
    for want in [
        "(return (shr.mask x y))",
        "(return y)",
        "(return (the u32 1))",
    ] {
        assert!(back.stdout.contains(want), "no `{want}`:\n{}", back.stdout);
    }
    let unknown = "(ns t)\n(defn f [y u32] u32\n  (return (shr.mask (f y) y)))\n";
    let e = cc(&[TARGET[0], TARGET[1], "export"], unknown);
    assert_ne!(e.status, 0, "{}", e.stdout);
    assert!(e.stderr.contains("X005"), "{}", e.stderr);
}
