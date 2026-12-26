// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::passes::read_back;
use crate::{convert, rustc, scratch_dir, write};

fn parse_ok(label: &str, source: &str) -> String {
    let dir = scratch_dir(label);
    let out = convert(&dir, source, &[]);
    read_back(&out);
    out
}

#[test]
fn macro_rules_and_builtin_macros_parse() {
    let out = parse_ok(
        "r24-macros",
        "#[macro_export]\n\
         macro_rules! my_vec {\n\
             () => { 0 };\n\
             ($x:expr) => { $x };\n\
             ($($e:expr),+) => { ($($e),+) };\n\
         }\n\
         core::arch::global_asm!(\"nop\", \"ret\");\n\
         fn f() {\n\
             let s = stringify!(a + b);\n\
             let c = cfg!(unix);\n\
             let g = concat!(\"hi\", \"!\");\n\
             let fl = file!();\n\
             let ln = line!();\n\
             let cl = column!();\n\
         }\n",
    );
    assert!(
        out.contains("(defmacro-rules my_vec {:macro_export true}"),
        "{out}"
    );
    assert!(out.contains("($x :expr)"), "{out}");
    assert!(out.contains("($+ ($e :expr))"), "{out}");
    assert!(out.contains("(asm-text \"nop\\nret\")"), "{out}");
    assert!(out.contains("(stringify! \"a + b\")"), "{out}");
    assert!(out.contains("(concat! \"hi\" \"!\")"), "{out}");
    assert!(out.contains("(file!)"), "{out}");
    assert!(out.contains("(line!)"), "{out}");
    assert!(out.contains("(column!)"), "{out}");

    let dir = scratch_dir("r24-cfg");
    let out_on = convert(
        &dir,
        "fn f() -> bool { cfg!(feature = \"fast\") }\n",
        &["--cfg", "feature=\"fast\""],
    );
    read_back(&out_on);
    assert!(out_on.contains("true"), "{out_on}");
    let out_off = convert(&dir, "fn f() -> bool { cfg!(feature = \"fast\") }\n", &[]);
    read_back(&out_off);
    assert!(out_off.contains("false"), "{out_off}");
}

#[test]
fn trait_and_trait_impl_parse() {
    let out = parse_ok(
        "r24-trait",
        "pub trait Measurable: Copy + Send {\n\
             type Unit;\n\
             const SCALE: u32 = 1;\n\
             fn size(&self) -> Self::Unit;\n\
             fn doubled(&self) -> u32 { 2 }\n\
             async fn fetch(&self) -> u32;\n\
         }\n\
         pub unsafe trait Marker {}\n\
         pub struct Boxed { pub v: u32 }\n\
         impl Measurable for Boxed {\n\
             type Unit = u32;\n\
             const SCALE: u32 = 4;\n\
             fn size(&self) -> u32 { self.v }\n\
             async fn fetch(&self) -> u32 { self.v }\n\
         }\n\
         unsafe impl Marker for Boxed {}\n",
    );
    assert!(out.contains("(trait Measurable"), "{out}");
    assert!(out.contains(":super [Copy Send]"), "{out}");
    assert!(out.contains("(declare-type Unit)"), "{out}");
    assert!(out.contains("(def ^:const SCALE u32 1)"), "{out}");
    assert!(out.contains("(declare size "), "{out}");
    assert!(out.contains("(defn doubled "), "{out}");
    assert!(out.contains(":async true"), "{out}");
    assert!(out.contains("(trait Marker {:unsafe true}"), "{out}");
    assert!(
        out.contains("(impl {:trait Measurable, :for Boxed} []"),
        "{out}"
    );
    assert!(out.contains("(deftype Unit u32)"), "{out}");
    assert!(
        out.contains("(impl {:trait Marker, :for Boxed, :unsafe true} []"),
        "{out}"
    );
}

#[test]
fn dyn_impl_trait_hrtb_precise_capture_and_qualified_paths_parse() {
    let out = parse_ok(
        "r24-types",
        "fn take_dyn<'a>(x: &'a dyn Display + Send + 'a) {}\n\
         fn make_impl<'a, T>(x: &'a T) -> impl Iterator<Item = u8> + use<'a, T> { x }\n\
         fn hrtb(f: for<'a> fn(&'a u8) -> &'a u8) {}\n\
         fn assoc<T: Iter>(x: <T as Iter>::Item) -> <T as Iter>::Item {\n\
             <T as Iter>::next(x)\n\
         }\n",
    );
    assert!(out.contains("(dyn Display + Send :region a)"), "{out}");
    assert!(out.contains("(impl-trait (Iterator"), "{out}");
    assert!(out.contains(":use [a T]"), "{out}");
    assert!(out.contains("(fn {:for [a]}"), "{out}");
    assert!(out.contains("(assoc-type T Iter Item)"), "{out}");
    assert!(out.contains("(trait-call Iter next x)"), "{out}");
}

#[test]
fn closures_for_async_gen_yield_let_else_and_struct_update_parse() {
    let out = parse_ok(
        "r24-exprs",
        "struct Pt { x: u32, y: u32 }\n\
         async fn run(opt: Option<u32>, base: Pt) -> u32 {\n\
             let Some(v) = opt else { return 0; };\n\
             let add = |a: u32, b: u32| a + b;\n\
             let mv = move |k| k + v;\n\
             let am = async move |k: u32| k;\n\
             let mut sum: u32 = 0;\n\
             for i in 0..4 {\n\
                 sum = sum + i;\n\
             }\n\
             let fut = async { sum };\n\
             let r = fut.await;\n\
             let g = gen { yield 1; yield 2; };\n\
             let p = Pt { x: r, ..base };\n\
             add(mv(p.x), am(1).await)\n\
         }\n",
    );
    assert!(out.contains(":async true"), "{out}");
    assert!(out.contains("(let-pat (Some v) opt "), "{out}");
    assert!(out.contains("(return 0)"), "{out}");
    assert!(
        out.contains("(lambda [] [a u32, b u32] _ (add.trap a b))"),
        "{out}"
    );
    assert!(
        out.contains("(lambda {:move true} [k _] _ (add.trap k v))"),
        "{out}"
    );
    assert!(
        out.contains("(lambda {:move true, :async true} [k u32] _ k)"),
        "{out}"
    );
    assert!(out.contains("(for-iter i (range 0 4)"), "{out}");
    assert!(out.contains("(async-block"), "{out}");
    assert!(out.contains("(await fut)"), "{out}");
    assert!(out.contains("(gen-block"), "{out}");
    assert!(out.contains("(yield 1)"), "{out}");
    assert!(out.contains("(make Pt {:x r, :.. base})"), "{out}");
}

#[test]
fn const_generics_and_union_parse() {
    let out = parse_ok(
        "r24-const-union",
        "pub struct Fixed<const N: usize> { pub data: [u8; N] }\n\
         pub fn size_of_fixed<const N: usize>() -> usize { N }\n\
         pub fn use_fixed(b: Fixed<16>) -> usize { size_of_fixed::<16>() }\n\
         #[repr(C)]\n\
         pub union Bits { pub u: u32, pub f: f32 }\n",
    );
    assert!(out.contains("(const-param N usize)"), "{out}");
    assert!(out.contains("(instance Fixed 16)"), "{out}");
    assert!(out.contains("(union Bits"), "{out}");
    assert!(out.contains("[u u32, f f32]"), "{out}");
}

#[test]
fn floats_raw_strings_c_strings_and_raw_idents_parse() {
    let out = parse_ok(
        "r24-lex",
        "pub fn lex_test(r#type: f64) -> f64 {\n\
             let a = 1.5f64;\n\
             let b = 2.0e-3;\n\
             let s = r#\"hello \"raw\"\"#;\n\
             let c = c\"nul\";\n\
             let _ = (s, c);\n\
             r#type + a + b\n\
         }\n",
    );
    assert!(out.contains("1.5"), "{out}");
    assert!(out.contains("2.0e-3"), "{out}");
    assert!(out.contains("\"hello \\\"raw\\\"\""), "{out}");
    assert!(out.contains("\"nul\""), "{out}");
    assert!(out.contains("type"), "{out}");
}

#[test]
fn return_position_mixed_elided_lifetime_is_preserved() {
    let out = parse_ok(
        "r24-ret-elision",
        "pub struct View<'a, 'b> { a: &'a [u8], b: &'b [u8] }\n\
         pub struct Holder { data: [u8; 4] }\n\
         impl Holder {\n\
             pub fn take<'a>(&self, x: View<'a, '_>) -> View<'a, '_> {\n\
                 View { a: x.a, b: &self.data }\n\
             }\n\
             pub fn plain(&self, x: View<'_, '_>) -> View<'_, '_> { x }\n\
         }\n",
    );
    assert!(
        out.contains("[self (lease read Holder), x (View :region a)]"),
        "{out}"
    );
    assert!(out.contains("(View :region a :region _)"), "{out}");
    assert!(
        out.contains("[self (lease read Holder), x View] View"),
        "{out}"
    );
}

#[test]
fn edition_2024_gen_keyword_vs_2021_identifier() {
    let dir = scratch_dir("r24-gen-ed");
    let p24 = write(&dir, "g24.rs", "fn f() { let _ = gen { yield 1; }; }\n");
    let r24 = rustc(&dir, &["parse", "--edition", "2024", &p24], "");
    assert_eq!(r24.status, 0, "{}", r24.stderr);
    read_back(&r24.stdout);
    assert!(r24.stdout.contains("(gen-block"), "{}", r24.stdout);
    assert!(r24.stdout.contains("(yield 1)"), "{}", r24.stdout);
}
