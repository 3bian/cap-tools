// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::typing::typed;
use crate::{cc, expand, lisp};

#[test]
fn pragma_pack_push_pop_and_reset() {
    let source = "\
#pragma pack(1)\n\
struct p1 { char a; int b; };\n\
#pragma pack(push, saved, 2)\n\
struct p2 { char a; int b; };\n\
#pragma pack(push, 4)\n\
struct p4 { char a; long b; };\n\
#pragma pack(pop, saved)\n\
struct back1 { char a; int b; };\n\
#pragma pack()\n\
struct natural { char a; int b; };\n";
    let parsed = lisp(&[], source);
    assert!(parsed.contains("(record struct.p1 {:packed 1}"), "{parsed}");
    assert!(parsed.contains("(record struct.p2 {:packed 2}"), "{parsed}");
    assert!(parsed.contains("(record struct.p4 {:packed 4}"), "{parsed}");
    assert!(
        parsed.contains("(record struct.back1 {:packed 1}"),
        "{parsed}"
    );
    assert!(
        parsed.contains("(record struct.natural [a char, b int])"),
        "{parsed}"
    );
    let macro_src = "\
#define ALIGN 2\n\
#pragma pack(ALIGN)\n\
struct m1 { char a; int b; };\n\
_Pragma(\"pack()\")\n\
struct m2 { char a; int b; };\n";
    let parsed = lisp(&[], macro_src);
    assert!(parsed.contains("(record struct.m1 {:packed 2}"), "{parsed}");
    assert!(
        parsed.contains("(record struct.m2 [a char, b int])"),
        "{parsed}"
    );
}

#[test]
fn pragma_operator_and_stdc_pragmas() {
    let source = "\
#pragma STDC FENV_ACCESS ON\n\
#pragma STDC FP_CONTRACT OFF\n\
#pragma STDC CX_LIMITED_RANGE DEFAULT\n\
_Pragma(\"STDC FENV_ACCESS OFF\")\n\
#define DO_PRAGMA(x) _Pragma(#x)\n\
DO_PRAGMA(STDC FP_CONTRACT ON)\n\
int ok(void) { return 42; }\n";
    let parsed = lisp(&[], source);
    assert!(parsed.contains("(defn ok [] int"), "{parsed}");
    assert!(parsed.contains("(return (the int 42))"), "{parsed}");
}

#[test]
fn trigraphs_digraphs_and_ucns() {
    let trigraph_src = "\
??=define VAL 7\n\
int tri(int a, int b) ??<\n\
    int arr??(2??) = ??< VAL, (a ??' b) ??! (??-a) ??>;\n\
    return arr??(0??);\n\
??>\n";
    let parsed = lisp(&[], trigraph_src);
    assert!(parsed.contains("(defn tri [a int, b int] int"), "{parsed}");
    assert!(parsed.contains("(xor a b)"), "{parsed}");
    assert!(parsed.contains("(or (xor a b) (not a))"), "{parsed}");
    assert!(
        parsed.contains("(return (index arr (the int 0)))"),
        "{parsed}"
    );

    let digraph_src = "\
%:define JOIN(a, b) a %:%: b\n\
int dig(void) <%\n\
    int JOIN(x, 1)<:2:> = <% 10, 20 %>;\n\
    return x1<:1:>;\n\
%>\n";
    let parsed = lisp(&[], digraph_src);
    assert!(
        parsed.contains("(local x1 (array int (the int 2))"),
        "{parsed}"
    );
    assert!(
        parsed.contains("(return (index x1 (the int 1)))"),
        "{parsed}"
    );

    let ucn_src = "\
int caf\\u00e9 = 5;\n\
int get_ucn(void) { return caf\\u00e9; }\n\
const char *greet(void) { return \"\\u00e9\\U000003b1\"; }\n";
    let parsed = lisp(&[], ucn_src);
    assert!(parsed.contains("caf__u00e9"), "{parsed}");
    assert!(parsed.contains("(defn get_ucn [] int"), "{parsed}");
    let r = cc(&["-E"], "int a\\u03b1 = 1;\n");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("a__u03b1"), "{}", r.stdout);
}

#[test]
fn vlas_and_star_prototypes_parse() {
    let source = "\
int proto(int n, int a[*]);\n\
int sum_vla(int n, int a[n]) {\n\
    int buf[n];\n\
    buf[0] = a[0];\n\
    return buf[0];\n\
}\n\
int restricted_vla(int n, int a[restrict n]) { return a[0]; }\n";
    let parsed = lisp(&[], source);
    assert!(parsed.contains("(vla int *)"), "{parsed}");
    assert!(parsed.contains("(local buf (array int n))"), "{parsed}");
    assert!(parsed.contains("(restrict (array int n))"), "{parsed}");
}

#[test]
fn flexible_array_members_parse_as_fam() {
    let source = "\
struct packet {\n\
    int length;\n\
    unsigned char data[];\n\
};\n";
    let parsed = lisp(&[], source);
    assert!(
        parsed.contains("(record struct.packet [length int, data (fam unsigned-char)])"),
        "{parsed}"
    );
}

#[test]
fn complex_imaginary_and_long_double_parse() {
    let source = "\
_Complex float cf;\n\
_Complex double cd;\n\
_Complex long double cld;\n\
_Imaginary double id;\n\
long double ld;\n\
double parts(_Complex double z) {\n\
    _Complex double w = 1.0 + 2.0i;\n\
    return __real__ z + __imag__ w;\n\
}\n";
    let parsed = lisp(&[], source);
    assert!(parsed.contains("(def cf (complex float))"), "{parsed}");
    assert!(parsed.contains("(def cd (complex double))"), "{parsed}");
    assert!(
        parsed.contains("(def cld (complex long-double))"),
        "{parsed}"
    );
    assert!(parsed.contains("(def id (imaginary double))"), "{parsed}");
    assert!(parsed.contains("(def ld long-double)"), "{parsed}");
    assert!(
        parsed.contains("(complex-make (the double 0.0) (the double 2.0))"),
        "{parsed}"
    );
    assert!(parsed.contains("(complex-real z)"), "{parsed}");
    assert!(parsed.contains("(complex-imag w)"), "{parsed}");
    let pre = expand(
        &[],
        "#ifdef __STDC_NO_VLA__\nNO_VLA\n#endif\n#ifdef __STDC_NO_COMPLEX__\nNO_COMPLEX\n#endif\nOK\n",
    );
    assert!(!pre.contains("NO_VLA"), "{pre}");
    assert!(!pre.contains("NO_COMPLEX"), "{pre}");
    assert!(pre.contains("OK"), "{pre}");
}

#[test]
fn restrict_and_compound_literals_parse() {
    let source = "\
struct pt { int x; int y; };\n\
int copy_one(int *restrict dst, const int *restrict src) {\n\
    *dst = *src;\n\
    struct pt *p = &(struct pt){ .x = 3, .y = 4 };\n\
    return p->x + (int[]){ 10, 20 }[1];\n\
}\n";
    let parsed = lisp(&[], source);
    assert!(parsed.contains("(restrict (ptr int))"), "{parsed}");
    assert!(parsed.contains("(compound-literal struct.pt"), "{parsed}");
    assert!(parsed.contains("(compound-literal (array int)"), "{parsed}");
}

#[test]
fn extern_before_definition_and_tag_typedef_clashes() {
    let shadow = "\
typedef int T;\n\
int f(int T) { return T + 1; }\n\
T g(void) { return 2; }\n";
    let parsed = lisp(&[], shadow);
    assert!(parsed.contains("(defn f [T int] int"), "{parsed}");
    assert!(parsed.contains("(return (add T (the int 1)))"), "{parsed}");
    assert!(parsed.contains("(defn g [] T"), "{parsed}");

    let tag_clash = "\
struct S { int a; };\n\
union S { int b; double c; };\n\
int use_both(struct S *s, union S *u) { return s->a + u->b; }\n";
    let out = typed(&[], tag_clash);
    assert!(out.contains("(record struct.S {:repr :c}"), "{out}");
    assert!(out.contains("(union union.S {:repr :c}"), "{out}");

    let ext_before = "\
extern int shared_g;\n\
int read_g(void) { return shared_g; }\n\
int shared_g = 9;\n";
    let out = typed(&[], ext_before);
    assert!(out.contains("(def ^{:extern true} shared_g i32)"), "{out}");
    assert!(out.contains("(return shared_g)"), "{out}");
    assert!(out.contains("(def shared_g i32 (the i32 9))"), "{out}");
}
