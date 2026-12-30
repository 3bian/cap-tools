// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::passes::read_back;
use crate::{here, rustc, scratch_dir, write};

fn import_ok(label: &str, source: &str) -> String {
    let dir = scratch_dir(label);
    let path = write(&dir, "in.rs", source);
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "import failed:\n{source}\n{}", r.stderr);
    read_back(&r.stdout);
    r.stdout
}

#[test]
fn trait_impl_dyn_impl_trait_and_assoc_type_emit() {
    let out = import_ok(
        "r24-imp-trait",
        "pub trait Area {\n\
             type Num;\n\
             fn area(&self) -> Self::Num;\n\
         }\n\
         pub struct Sq { pub s: u32 }\n\
         impl Area for Sq {\n\
             type Num = u32;\n\
             fn area(&self) -> u32 { self.s * self.s }\n\
         }\n\
         pub fn use_dyn(a: &dyn Area) {}\n\
         pub fn use_impl(x: impl Area) {}\n\
         pub fn use_assoc<T: Area>(x: <T as Area>::Num) -> <T as Area>::Num { x }\n",
    );
    assert!(out.contains("(trait Area"), "{out}");
    assert!(out.contains("(impl {:trait Area, :for Sq} []"), "{out}");
    assert!(out.contains("(deftype Num u32)"), "{out}");
    assert!(
        out.contains("(mul.trap (field self s) (field self s))"),
        "{out}"
    );
    assert!(out.contains("(lease read (dyn Area))"), "{out}");
    assert!(out.contains("(impl-trait Area)"), "{out}");
    assert!(out.contains("(assoc-type T Area Num)"), "{out}");
}

#[test]
fn const_generics_emit_const_param_and_ref() {
    let out = import_ok(
        "r24-imp-const",
        "pub struct Arr<const N: usize> { pub data: [u8; N] }\n\
         pub fn len_of<const N: usize>() -> usize { N }\n",
    );
    assert!(out.contains("(const-param N usize)"), "{out}");
    assert!(out.contains("(const-param-ref N)"), "{out}");
}

#[test]
fn closures_infer_captures_and_emit_lambda() {
    let out = import_ok(
        "r24-imp-lambda",
        "pub fn closures(x: u32) -> u32 {\n\
             let mut acc: u32 = 1;\n\
             let borrow_fn = |a: u32| a + x;\n\
             let mut_fn = |a: u32| { acc = acc + a; acc };\n\
             let move_fn = move |a: u32| a + x;\n\
             borrow_fn(1) + mut_fn(2) + move_fn(3)\n\
         }\n",
    );
    assert!(out.contains("(lambda [{:borrow x}] [a u32] u32"), "{out}");
    assert!(
        out.contains("(lambda [{:borrow-mut acc}] [a u32] u32"),
        "{out}"
    );
    assert!(out.contains("(lambda [{:move x}] [a u32] u32"), "{out}");
    assert!(out.contains(":kind :fn"), "{out}");
    assert!(out.contains(":kind :fn-mut"), "{out}");
    assert!(out.contains(":kind :fn-once"), "{out}");
}

#[test]
fn for_async_gen_union_and_let_else_emit() {
    let out = import_ok(
        "r24-imp-control",
        "#[repr(C)]\n\
         pub union Word { pub u: u32, pub f: f32 }\n\
         pub async fn fetch(opt: Option<u32>) -> u32 {\n\
             let Some(base) = opt else { return 0; };\n\
             let mut total: u32 = base;\n\
             for i in 0u32..4u32 {\n\
                 total = total + i;\n\
             }\n\
             let fut = async { total };\n\
             fut.await\n\
         }\n\
         pub fn make_gen() {\n\
             let _g = gen { yield 1u32; };\n\
         }\n\
         pub fn union_read(w: Word) -> u32 { unsafe { w.u } }\n",
    );
    assert!(out.contains("(union Word"), "{out}");
    assert!(out.contains("(future u32)"), "{out}");
    assert!(out.contains("(match opt ((Some base)"), "{out}");
    assert!(out.contains("(_ (begin") && out.contains("(return 0)"), "{out}");
    assert!(out.contains("(for-iter i (range #u32 0 #u32 4)"), "{out}");
    assert!(out.contains("(async-block"), "{out}");
    assert!(out.contains("(await fut)"), "{out}");
    assert!(out.contains("(gen-block"), "{out}");
    assert!(out.contains("(yield #u32 1)"), "{out}");
}

#[test]
fn ownership_and_wrapper_types_map_to_cap_types() {
    let out = import_ok(
        "r24-imp-wrappers",
        "use core::cell::{Cell, UnsafeCell};\n\
         use core::mem::MaybeUninit;\n\
         use core::pin::Pin;\n\
         pub fn types(\n\
             p: Pin<&mut u32>,\n\
             b: Box<u32>,\n\
             r: Rc<u32>,\n\
             a: Arc<u32>,\n\
             c: Cell<u32>,\n\
             u: UnsafeCell<u32>,\n\
             m: MaybeUninit<u32>,\n\
         ) {\n\
             let _ = (p, b, r, a, c, u, m);\n\
         }\n\
         pub fn ops(x: &mut u32) -> u32 {\n\
             let _p = Pin::new(x);\n\
             let mut mu: MaybeUninit<u32> = MaybeUninit::uninit();\n\
             mu.write(7);\n\
             unsafe { mu.assume_init() }\n\
         }\n",
    );
    assert!(out.contains("(pinned (lease write u32))"), "{out}");
    assert!(out.contains("(own u32)"), "{out}");
    assert!(out.contains("(shared u32)"), "{out}");
    assert!(out.contains("(cell u32)"), "{out}");
    assert!(out.contains("(uninit u32)"), "{out}");
    assert!(out.contains("(pin-new x)"), "{out}");
    assert!(out.contains("(undef (uninit u32))"), "{out}");
    assert!(out.contains("(the u32 mu)"), "{out}");
}

#[test]
fn atomics_order_rmw_fences_and_panic_unwinding() {
    let out = import_ok(
        "r24-imp-atomic-panic",
        "use core::sync::atomic::{AtomicU32, Ordering, compiler_fence, fence};\n\
         pub fn atomic_ops(a: &AtomicU32) -> u32 {\n\
             fence(Ordering::Acquire);\n\
             compiler_fence(Ordering::Release);\n\
             a.store(1, Ordering::Release);\n\
             let x = a.load(Ordering::Acquire);\n\
             let y = a.fetch_max(x, Ordering::AcqRel);\n\
             let z = a.fetch_nand(y, Ordering::Relaxed);\n\
             z\n\
         }\n\
         pub fn boom() -> ! {\n\
             panic!(\"failed\")\n\
         }\n\
         pub fn guarded() {\n\
             let _ = std::panic::catch_unwind(|| 1u32);\n\
         }\n",
    );
    assert!(out.contains("(atomic-fence :acquire)"), "{out}");
    assert!(out.contains("(compiler-fence :release)"), "{out}");
    assert!(out.contains(":order :release"), "{out}");
    assert!(out.contains(":order :acquire"), "{out}");
    assert!(
        out.contains("(atomic-rmw :umax (deref a) x {:order :acq-rel})"),
        "{out}"
    );
    assert!(
        out.contains("(atomic-rmw :nand (deref a) y {:order :relaxed})"),
        "{out}"
    );
    assert!(out.contains("(panic {:mode :unwind} \"failed\")"), "{out}");
    assert!(out.contains("(catch-unwind "), "{out}");
}

#[test]
fn builtin_macros_and_stdlib_combinators() {
    let dir = scratch_dir("r24-imp-macros");
    write(&dir, "inc.txt", "hello");
    let path = write(
        &dir,
        "m.rs",
        "pub fn macros() -> &'static str {\n\
             let _a = include_str!(\"inc.txt\");\n\
             let _b = concat!(\"foo\", \"bar\", 42);\n\
             let _c = file!();\n\
             let _d = line!();\n\
             let _e = column!();\n\
             let _f = stringify!(1 + 2);\n\
             _b\n\
         }\n\
         pub fn str_and_opt(s: &str, o: Option<u32>) -> bool {\n\
             let _v = o.unwrap();\n\
             let _t = s.trim();\n\
             s.starts_with(\"a\") && s.ends_with(\"z\") && s.contains(\"m\")\n\
         }\n",
    );
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    read_back(&r.stdout);
    assert!(r.stdout.contains("\"hello\""), "{}", r.stdout);
    assert!(r.stdout.contains("\"foobar42\""), "{}", r.stdout);
    assert!(r.stdout.contains("\"1 + 2\""), "{}", r.stdout);
    assert!(r.stdout.contains("(rust/str.starts_with "), "{}", r.stdout);
    assert!(r.stdout.contains("(rust/str.ends_with "), "{}", r.stdout);
    assert!(r.stdout.contains("(rust/str.contains "), "{}", r.stdout);
    assert!(r.stdout.contains("(rust/str.trim "), "{}", r.stdout);
    assert!(r.stdout.contains("(panic {:mode :unwind}"), "{}", r.stdout);
}

#[test]
fn class_f_full_path_call_inside_struct_literal_emits_import() {
    let out = import_ok(
        "r24-class-f",
        "use cap_common::lisp::span::Span;\n\
         pub struct Node { pub span: Span, pub a: u32, pub b: u32 }\n\
         pub fn build() -> Node {\n\
             Node {\n\
                 span: Span::new(0, cap_common::lisp::position::Position::new(), 0),\n\
                 a: cap_common::one::Field::set(1),\n\
                 b: cap_common::two::Field::set(2),\n\
             }\n\
         }\n",
    );
    assert!(
        out.contains(
            "(import cap_common.lisp.position [Position :as cap_common.lisp.position.Position])"
        ),
        "{out}"
    );
    assert!(
        out.contains("(import cap_common.one [Field :as cap_common.one.Field])"),
        "{out}"
    );
    assert!(
        out.contains("(import cap_common.two [Field :as cap_common.two.Field])"),
        "{out}"
    );
}

#[test]
fn return_position_mixed_elided_lifetime_resolves_to_from_self() {
    let out = import_ok(
        "r24-ret-from",
        "pub struct View<'a, 'b> { pub a: &'a [u8], pub b: &'b [u8] }\n\
         pub struct Holder { pub data: [u8; 4] }\n\
         impl Holder {\n\
             pub fn get<'a>(&self, x: &'a [u8]) -> View<'a, '_> {\n\
                 View { a: x, b: &self.data }\n\
             }\n\
         }\n",
    );
    assert!(out.contains("(View :region a :from self)"), "{out}");
}

#[test]
fn rust_stdlib_and_contract_tables_parse_as_lisp() {
    let root = here().join("../../..");
    let lib = std::fs::read_to_string(root.join("tables/lib/rust.lisp")).unwrap();
    read_back(&lib);
    assert!(lib.contains("(defn str.starts_with"));
    assert!(lib.contains("(defn str.ends_with"));
    assert!(lib.contains("(defn str.contains"));
    assert!(lib.contains("(defn option.u32.unwrap_or"));

    let contracts = std::fs::read_to_string(root.join("tables/contracts/rust.lisp")).unwrap();
    read_back(&contracts);
    assert!(contracts.contains("(ns rust"));
    assert!(contracts.contains("__rust_alloc"));
    assert!(contracts.contains("(extern rust/str.trim"));
}

#[test]
fn selfhost_parity_builtin_mangling_out_of_order_consts_and_shift_width() {
    let out = import_ok(
        "r24-selfhost-parity",
        "const BIG: usize = SMALL + 2;\n\
         const SMALL: usize = 4;\n\
         fn fail(x: u32) -> u32 { x + 1 }\n\
         pub fn check(opt: Option<u32>, h: u32, buf: &[u8; BIG]) -> u64 {\n\
             let Some(v) = opt else { return 0; };\n\
             let f = fail(v);\n\
             let mask = 1u64 << (h & 63u32);\n\
             (f as u64) + mask + (buf.len() as u64)\n\
         }\n",
    );
    assert!(
        out.contains("(defn fail_ {:private true} [x u32] u32"),
        "{out}"
    );
    assert!(out.contains("(fail_ v)"), "{out}");
    assert!(out.contains("(match opt ((Some v)"), "{out}");
    assert!(
        out.contains("(shl.trap 1 (cast u64") || out.contains("(shl.trap #u64 1 (cast u64"),
        "{out}"
    );
    assert!(out.contains("(array u8 6)"), "{out}");
}
