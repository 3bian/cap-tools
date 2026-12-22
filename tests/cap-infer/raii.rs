// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{infer, infer_in, module, scratch_dir};

#[test]
fn c99_malloc_and_free_promoted_to_own_slice_mut_and_drop() {
    let src = module(
        "(defn fill [n usize] unit
  (let [buf (the (ptr u8) (c/malloc n))]
    (let [^:mut i (the usize 0)]
      (while (lt i n)
        (set! (index buf i) (the u8 1))
        (set! i (add.trap i 1))))
    (c/free buf)))
",
    );
    let r = infer("raii-malloc-slice", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.raii_unproven, 0, "{}", r.report);
    assert!(r.diagnostics().is_empty(), "{}", r.report);
    assert!(
        r.output.contains("(the (own (slice-mut u8)) (c/malloc n))"),
        "{}",
        r.output
    );
    assert!(r.output.contains("(drop buf)"), "{}", r.output);
}

#[test]
fn fopen_and_fclose_promoted_to_own_and_drop() {
    let dir = scratch_dir("raii-fopen");
    let c_table = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tables/contracts/c.lisp");
    let src = module(
        "(defn read_file [path (ptr u8) {:zero-terminated true}, mode (ptr u8) {:zero-terminated true}] unit
  (let [fp (the (ptr u8) (c/fopen path mode))]
    (c/fclose fp)))
",
    );
    let r = infer_in(&dir, "f.lisp", &src, &["--contracts", c_table]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.raii_unproven, 0, "{}", r.report);
    assert!(r.output.contains("(the (own u8) (c/fopen"), "{}", r.output);
    assert!(r.output.contains("(drop fp)"), "{}", r.output);
}

#[test]
fn goto_cleanup_and_defer_prove_raii_release() {
    let goto_src = module(
        "(defn f [ok bool] i32
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (tagbody
      (if (not ok) (go cleanup))
      (set! (index p 0) (the u8 1))
      cleanup
      (c/free p))
    (the i32 0)))
",
    );
    let r = infer("raii-goto-cleanup", &goto_src, &[]);
    assert_eq!(r.raii_unproven, 0, "{}", r.report);
    assert!(r.count("W030") == 0, "{}", r.report);

    let defer_src = module(
        "(defn g [c bool] i32
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (defer (c/free p))
    (if c (return (the i32 1)))
    (the i32 0)))
",
    );
    let r = infer("raii-defer", &defer_src, &[]);
    assert_eq!(r.raii_unproven, 0, "{}", r.report);
    assert!(r.count("W030") == 0, "{}", r.report);
}

#[test]
fn ownership_transfer_rewrites_to_move() {
    let src = module(
        "(extern consume {:abi :c, :frees [p], :retains :none} [p (ptr u8)] unit)
(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (consume p)))
",
    );
    let r = infer("raii-move", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.raii_unproven, 0, "{}", r.report);
    assert!(r.output.contains("(consume (move p))"), "{}", r.output);
}

#[test]
fn record_destructor_inferred_and_annotated() {
    let src = module(
        "(record Buf [data (ptr u8) {:owned true, :counted-by 4}])
(defn Buf-drop [this (ptr Buf) {:counted-by 1}] unit
  (c/free (field (deref this) data)))
",
    );
    let r = infer("raii-record-dtor", &src, &[]);
    assert!(
        r.output.contains("(record Buf {:destructor Buf-drop}"),
        "{}",
        r.output
    );
}

#[test]
fn w030_conditional_leak_on_early_return() {
    let src = module(
        "(defn f [c bool] i32
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (if c (return (the i32 -1)))
    (c/free p)
    (the i32 0)))
",
    );
    let r = infer("raii-w030", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.raii_unproven, 1, "{}", r.report);
    let lines = r.with_reason("W030", "conditional-leak");
    assert_eq!(lines.len(), 1, "{}", r.report);
    assert!(lines[0].contains(":level :warning"), "{}", lines[0]);
    assert!(
        lines[0].contains(":action [:add-drop \"p\"]"),
        "{}",
        lines[0]
    );
    assert!(lines[0].contains(":fix [["), "{}", lines[0]);

    let strict = infer("raii-w030-strict", &src, &["--strict-safety"]);
    assert_eq!(strict.status, 1, "{}", strict.report);
    assert_eq!(
        strict.with_reason("X003", "conditional-leak").len(),
        1,
        "{}",
        strict.report
    );
    let ignored = infer(
        "raii-w030-ignore",
        &src,
        &["--strict-safety", "--ignore-raii"],
    );
    assert_eq!(ignored.status, 0, "{}", ignored.report);
    assert_eq!(
        ignored.with_reason("W030", "conditional-leak").len(),
        1,
        "{}",
        ignored.report
    );
}

#[test]
fn w031_escaping_owner_into_untracked_global() {
    let src = module(
        "(def g (ptr u8) nil)
(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (set! g p)))
",
    );
    let r = infer("raii-w031", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    let lines = r.with_reason("W031", "escaping-owner");
    assert_eq!(lines.len(), 1, "{}", r.report);
    assert!(lines[0].contains(":owned true"), "{}", lines[0]);
}

#[test]
fn w032_allocator_mismatch_malloc_vs_operator_delete() {
    let src = module(
        "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (cxx/operator-delete p)))
",
    );
    let r = infer("raii-w032", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    let lines = r.with_reason("W032", "allocator-mismatch");
    assert_eq!(lines.len(), 1, "{}", r.report);
    assert!(lines[0].contains(":match-release"), "{}", lines[0]);
    assert!(lines[0].contains("c/free"), "{}", lines[0]);
}

#[test]
fn w033_longjmp_bypass_while_resource_owned() {
    let src = module(
        "(defn f [env (ptr u8)] unit
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (longjmp env (the i32 1))
    (c/free p)))
",
    );
    let r = infer("raii-w033", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    let lines = r.with_reason("W033", "longjmp-bypass");
    assert_eq!(lines.len(), 1, "{}", r.report);
    assert!(lines[0].contains(":mark-unsafe"), "{}", lines[0]);
}

#[test]
fn w034_unknown_destructor_on_unpaired_owned_allocator() {
    let src = module(
        "(declare make_handle {:returns :owned, :result-size (count 1)} [] (ptr u8))
(defn f [] unit
  (let [h (the (ptr u8) (make_handle))]
    (index h 0)))
",
    );
    let r = infer("raii-w034", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    let lines = r.with_reason("W034", "unknown-destructor");
    assert_eq!(lines.len(), 1, "{}", r.report);
    assert!(lines[0].contains(":destructor"), "{}", lines[0]);
}

#[test]
fn standard_c_and_cpp_contract_tables_load_cleanly() {
    let dir = scratch_dir("raii-tables");
    let c_table = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tables/contracts/c.lisp");
    let cpp_table = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tables/contracts/cpp.lisp"
    );
    let src = module(
        "(defn f [] unit
  (let [p (the (ptr u8) (cxx/_Znwm (the usize 16)))]
    (set! (index p 0) (the u8 3))
    (cxx/_ZdlPv p)))
",
    );
    let r = infer_in(
        &dir,
        "t.lisp",
        &src,
        &["--contracts", c_table, "--contracts", cpp_table],
    );
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.proven, 1, "{}", r.report);
}
