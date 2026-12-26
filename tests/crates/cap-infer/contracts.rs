// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{infer_in, module, scratch_dir};

const B: &str = "(defn zero [buf (ptr u8) {:counted-by n}, n usize] unit
  (let [^:mut i (the usize 0)]
    (while (lt i n)
      (set! (index buf i) (the u8 0))
      (set! i (add.trap i 1)))))
(defn buffer [n usize] (ptr u8)
  (c/malloc n))
(defn release [p (ptr u8)] unit
  (c/free p))
";

const A: &str = "(declare zero [buf (ptr u8), n usize] unit)
(declare buffer [n usize] (ptr u8))
(declare release [p (ptr u8)] unit)
(defn main [] i32
  (let [p (the (ptr u8) (buffer (the usize 16)))]
    (zero p 16)
    (set! (index p 15) (the u8 1))
    (release p)
    (the i32 0)))
";

#[test]
fn two_file_program() {
    let dir = scratch_dir("c-two");
    let sig = dir.join("b.sig");
    let sig = sig.to_str().unwrap();
    let b = infer_in(&dir, "b.lisp", &module(B), &["--emit-signatures", sig]);
    assert_eq!(b.status, 0, "{}", b.report);
    assert_eq!(
        b.signatures,
        "(extern zero {:abi :c, :writes [buf (count n)], :retains :none} [buf (ptr u8) {:counted-by n}, n usize] unit)
(extern buffer {:abi :c, :retains :none, :returns :owned, :result-size (count n)} [n usize] (ptr u8))
(extern release {:abi :c, :retains :none, :frees [p]} [p (ptr u8)] unit)
"
    );
    let alone = infer_in(&dir, "a.lisp", &module(A), &["--strict-safety"]);
    assert!(
        !alone.with_reason("X003", "unknown-function").is_empty()
            || !alone.with_reason("X004", "unknown-function").is_empty(),
        "{}",
        alone.report
    );
    let a = infer_in(&dir, "a.lisp", &module(A), &["--contracts", sig]);
    assert!(
        !a.report.contains(":reason [:unknown-function "),
        "{}",
        a.report
    );
    assert_eq!(a.status, 0, "{}", a.report);
    assert_eq!(a.proven, 1);
}

#[test]
fn contracts_check_the_caller() {
    let dir = scratch_dir("c-caller");
    let sig = dir.join("b.sig");
    let sig = sig.to_str().unwrap();
    infer_in(&dir, "b.lisp", &module(B), &["--emit-signatures", sig]);
    let bad = A.replace("(index p 15)", "(index p 16)");
    let a = infer_in(&dir, "a.lisp", &module(&bad), &["--contracts", sig]);
    assert_eq!(a.count("X002"), 1, "{}", a.report);
    let after = A.replace(
        "    (release p)\n    (the i32 0)",
        "    (release p)\n    (the i32 (cast i32 (index p 0)))",
    );
    let a = infer_in(&dir, "a.lisp", &module(&after), &["--contracts", sig]);
    assert_eq!(a.count("X001"), 1, "{}", a.report);
}

#[test]
fn unproven_functions_get_no_signature() {
    let dir = scratch_dir("c-unproven");
    let sig = dir.join("s.sig");
    let sig = sig.to_str().unwrap();
    let src = format!(
        "{B}{}",
        crate::coverage_cases::X004_MISSING_BOUND.replace("(defn f ", "(defn g ")
    );
    let r = infer_in(&dir, "b.lisp", &module(&src), &["--emit-signatures", sig]);
    assert_eq!(r.signatures.lines().count(), 3, "{}", r.signatures);
    assert!(!r.signatures.contains("extern g "), "{}", r.signatures);
}

#[test]
fn a_function_defined_later_in_the_file_is_known() {
    let src = "(defn main [] unit
  (let [p (the (ptr u8) (buffer (the usize 4)))]
    (set! (index p 3) (the u8 0))
    (release p)))
(defn buffer [n usize] (ptr u8)
  (c/malloc n))
(defn release [p (ptr u8)] unit
  (c/free p))
";
    let r = crate::infer("c-later", &module(src), &[]);
    assert!(r.diagnostics().is_empty(), "{}", r.report);
}

#[test]
fn signatures_read_back_as_contracts() {
    let dir = scratch_dir("c-hand");
    let sig = crate::write(
        &dir,
        "lib.sig",
        "(extern fill {:abi :c, :retains :none, :writes [p (count n)]} [p (ptr u8), n usize] unit)\n",
    );
    let src = "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (fill p 8)
    (c/free p)))
";
    let ok = infer_in(
        &dir,
        "a.lisp",
        &module(src),
        &["--contracts", sig.to_str().unwrap()],
    );
    assert!(ok.diagnostics().is_empty(), "{}", ok.report);
    let over = infer_in(
        &dir,
        "a.lisp",
        &module(&src.replace("(fill p 8)", "(fill p 9)")),
        &["--contracts", sig.to_str().unwrap()],
    );
    assert_eq!(over.count("X002"), 1, "{}", over.report);
}

#[test]
fn a_missing_contracts_file_fails() {
    let dir = scratch_dir("c-missing");
    let r = infer_in(
        &dir,
        "a.lisp",
        &module(A),
        &["--contracts", "/no/such/b.sig"],
    );
    assert_eq!(r.status, 1);
    assert!(r.report.contains(":code C006,"), "{}", r.report);
}

#[test]
fn a_malformed_contract_fails_closed() {
    for bad in [":retains :all", ":frees p", ":retains [q]"] {
        let src = format!(
            "(declare keep {{{bad}}} [p (ptr u8)] unit)
(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (keep p)
    (c/free p)))
"
        );
        let r = crate::infer("c-bad", &module(&src), &[]);
        assert_eq!(r.status, 1, "{bad}: {}", r.report);
        assert!(r.report.contains(":code E002,"), "{bad}: {}", r.report);
    }
}

#[test]
fn writes_means_filled() {
    let dir = scratch_dir("c-fills");
    let sig = dir.join("f.sig");
    let sig = sig.to_str().unwrap();
    let fill = |name: &str, body: &str| {
        format!(
            "(defn {name} [p (ptr u8) {{:counted-by n}}, n i32] unit\n\
             (let [^:mut i (the i32 0)] (while (lt i n) {body} (set! i (add.trap i (the i32 1))))))\n"
        )
    };
    let src = format!(
        "{}{}{}\
         (defn one [p (ptr i32) {{:counted-by 1}}] unit (set! (deref p) (the i32 7)))\n\
         (defn pair [p (ptr i32) {{:counted-by 2}}] unit (set! (index p (the i32 1)) (the i32 1)) (set! (deref p) (the i32 0)))\n\
         (defn first-only [p (ptr i32) {{:counted-by 2}}] unit (set! (deref p) (the i32 0)))\n\
         (defn late [p (ptr u8) {{:counted-by n}}, n i32] unit\n\
         (if (eq n (the i32 3)) (return))\n\
         (let [^:mut i (the i32 0)] (while (lt i n) (set! (index p i) (the u8 0)) (set! i (add.trap i (the i32 1))))))\n",
        fill("all", "(begin (set! (index p i) (cast u8 i)))"),
        fill(
            "some",
            "(if (eq i (the i32 2)) (set! (index p i) (the u8 0)))"
        ),
        fill(
            "leaves",
            "(set! (index p i) (the u8 0)) (if (eq i (the i32 2)) (break))"
        ),
    );
    let r = infer_in(&dir, "f.lisp", &module(&src), &["--emit-signatures", sig]);
    assert_eq!(r.status, 0, "{}", r.report);
    let has = |name: &str| r.signatures.contains(&format!("(extern {name} "));
    assert!(
        r.signatures.contains(
            "(extern all {:abi :c, :writes [p (count n)], :retains :none} [p (ptr u8) {:counted-by n}, n i32] unit)"
        ),
        "{}",
        r.signatures
    );
    assert!(
        r.signatures
            .contains("(extern one {:abi :c, :writes [p (count 1)], :retains :none}"),
        "{}",
        r.signatures
    );
    assert!(has("pair"), "{}", r.signatures);
    for partial in ["some", "leaves", "first-only", "late"] {
        assert!(!has(partial), "{partial}\n{}", r.signatures);
    }
    let declared = format!(
        "(declare all [q (ptr u8), k i32] unit)\n{}",
        fill("all", "(set! (index p i) (the u8 0))")
    );
    let r = infer_in(&dir, "g.lisp", &module(&declared), &[]);
    assert!(
        r.output.contains(
            "(declare all {:writes [q (count k)], :retains :none} [q (ptr u8), k i32] unit)"
        ),
        "{}",
        r.output
    );
    assert!(
        r.output
            .contains("(defn all {:writes [p (count n)], :retains :none} [p (ptr u8)"),
        "{}",
        r.output
    );
    let partial = fill(
        "some",
        "(if (eq i (the i32 2)) (set! (index p i) (the u8 0)))",
    );
    let r = infer_in(&dir, "h.lisp", &module(&partial), &[]);
    assert!(r.output.contains("(defn some [p"), "{}", r.output);
}
