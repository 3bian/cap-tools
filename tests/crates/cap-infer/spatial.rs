// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{infer, module};

#[test]
fn index_inside_a_malloc_is_proven() {
    let r = infer("s-proven", &module(crate::temporal::PROVEN), &[]);
    assert_eq!(r.spatial_unproven, 0, "{}", r.report);
    assert!(r.diagnostics().is_empty(), "{}", r.report);
}

#[test]
fn constant_index_past_the_end_is_x002() {
    let src = module(
        "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (set! (index p 4) (the u8 0))
    (c/free p)))
",
    );
    let r = infer("s-x002", &src, &[]);
    assert_eq!(r.count("X002"), 1, "{}", r.report);
    let r = infer(
        "s-x002-flags",
        &src,
        &["--ignore-temporal", "--ignore-spatial"],
    );
    assert_eq!(r.count("X002"), 1, "{}", r.report);
    assert_eq!(r.status, 1);
}

#[test]
fn loop_one_past_the_end_is_not_proven() {
    let src = module(
        "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 10)))]
    (let [^:mut i (the usize 0)]
      (while (le i 10)
        (set! (index p i) (the u8 0))
        (set! i (add.trap i 1))))
    (c/free p)))
",
    );
    let warn = infer("s-le-warn", &src, &[]);
    assert_eq!(
        warn.count("X002") + warn.count("W036"),
        1,
        "{}",
        warn.report
    );
    let strict = infer("s-le-strict", &src, &["--strict-safety"]);
    assert_eq!(strict.status, 1, "{}", strict.report);
    assert_eq!(
        strict.count("X002") + strict.count("X004"),
        1,
        "{}",
        strict.report
    );
}

#[test]
fn unknown_length_parameter_is_reported_missing_bound() {
    let src = module(
        "(defn f [buf (ptr u8), n usize] unit
  (let [^:mut i (the usize 0)]
    (while (lt i n)
      (set! (index buf i) (the u8 0))
      (set! i (add.trap i 1)))))
",
    );
    let warn = infer("s-buf-warn", &src, &[]);
    assert_eq!(warn.status, 0, "{}", warn.report);
    let lines = warn.with_reason("W036", "missing-bound");
    assert_eq!(lines.len(), 1, "{}", warn.report);
    assert!(
        lines[0].contains(":action [:add-attribute \"buf\" {:counted-by n}]"),
        "{}",
        lines[0]
    );
    let strict = infer("s-buf-strict", &src, &["--strict-safety"]);
    assert_eq!(strict.status, 1, "{}", strict.report);
    assert_eq!(
        strict.with_reason("X004", "missing-bound").len(),
        1,
        "{}",
        strict.report
    );
}

#[test]
fn counted_by_parameter_is_proven() {
    let r = infer(
        "s-counted",
        &module(
            "(defn f [buf (ptr u8) {:counted-by n}, n usize] unit
  (let [^:mut i (the usize 0)]
    (while (lt i n)
      (set! (index buf i) (the u8 0))
      (set! i (add.trap i 1)))))
",
        ),
        &[],
    );
    assert!(r.diagnostics().is_empty(), "{}", r.report);
}

#[test]
fn a_dominating_check_proves_an_index() {
    let r = infer(
        "s-check",
        &module(
            "(defn f [buf (ptr u8) {:counted-by n}, n usize, i usize] u8
  (if (lt i n) (index buf i) (the u8 0)))
",
        ),
        &[],
    );
    assert!(r.diagnostics().is_empty(), "{}", r.report);
    let unchecked = module(
        "(defn f [buf (ptr u8) {:counted-by n}, n usize, i usize] u8
  (index buf i))
",
    );
    let warn = infer("s-nocheck-warn", &unchecked, &[]);
    assert_eq!(
        warn.with_reason("W036", "missing-bound").len(),
        1,
        "{}",
        warn.report
    );
    let strict = infer("s-nocheck-strict", &unchecked, &["--strict-safety"]);
    assert_eq!(
        strict.with_reason("X004", "missing-bound").len(),
        1,
        "{}",
        strict.report
    );
}

#[test]
fn array_types_give_lengths() {
    let ok = infer(
        "s-array",
        &module(
            "(defn f [] u8
  (let [^:mut a (the (array u8 8) (make (array u8 8)))]
    (index a 7)))
",
        ),
        &[],
    );
    assert!(ok.diagnostics().is_empty(), "{}", ok.report);
    let bad = infer(
        "s-array-bad",
        &module(
            "(defn f [] u8
  (let [^:mut a (the (array u8 8) (make (array u8 8)))]
    (index a 8)))
",
        ),
        &[],
    );
    assert_eq!(bad.count("X002"), 1, "{}", bad.report);
}

#[test]
fn byte_sizes_become_element_counts() {
    let r = infer(
        "s-sizeof",
        &module(
            "(defn f [n usize] unit
  (let [p (the (ptr u32) (c/malloc (mul.trap n (sizeof u32))))]
    (let [^:mut i (the usize 0)]
      (while (lt i n)
        (set! (index p i) (the u32 0))
        (set! i (add.trap i 1))))
    (c/free p)))
",
        ),
        &[],
    );
    assert!(r.diagnostics().is_empty(), "{}", r.report);
}

#[test]
fn unknown_allocator_is_reported() {
    let src = module(
        "(declare my_alloc {:returns :owned} [n usize] (ptr u8))
(declare my_free {:frees [p]} [p (ptr u8)] unit)
(defn f [] u8
  (let [p (the (ptr u8) (my_alloc (the usize 4)))
        v (index p 0)]
    (my_free p)
    v))
",
    );
    let warn = infer("s-alloc-warn", &src, &[]);
    assert_eq!(warn.status, 0, "{}", warn.report);
    assert_eq!(
        warn.with_reason("W036", "unknown-allocator").len(),
        1,
        "{}",
        warn.report
    );
    let strict = infer("s-alloc-strict", &src, &["--strict-safety"]);
    assert_eq!(strict.status, 1, "{}", strict.report);
    assert_eq!(
        strict.with_reason("X004", "unknown-allocator").len(),
        1,
        "{}",
        strict.report
    );
}

#[test]
fn integer_cast_pointer_has_no_known_length() {
    let src = module(
        "(defn f [a usize] u8
  (let [p (the (ptr u8) (cast (ptr u8) a))]
    (index p 0)))
",
    );
    let warn = infer("s-cast-warn", &src, &[]);
    assert!(
        !warn.with_reason("W036", "integer-cast").is_empty(),
        "{}",
        warn.report
    );
    let strict = infer("s-cast-strict", &src, &["--strict-safety"]);
    assert!(
        !strict.with_reason("X004", "integer-cast").is_empty(),
        "{}",
        strict.report
    );
}

#[test]
fn hand_built_container_field_is_w020() {
    let r = infer(
        "s-field",
        &module(
            "(record vec [data (ptr u8), len usize])
(defn f [v (ptr vec), i usize] u8
  (if (lt i (field (deref v) len))
    (index (field (deref v) data) i)
    (the u8 0)))
",
        ),
        &[],
    );
    assert_eq!(r.count("X004"), 0, "{}", r.report);
    assert_eq!(
        r.with_reason("W020", "hand-built-container").len(),
        1,
        "{}",
        r.report
    );
    assert!(
        r.lines("W020")[0].contains(":counted-by len"),
        "{}",
        r.report
    );
    assert_eq!(r.count("X003"), 0, "{}", r.report);
    assert_eq!(
        r.with_reason("W022", "hand-built-container").len(),
        1,
        "{}",
        r.report
    );
    assert!(r.lines("W022")[0].contains(":owned true"), "{}", r.report);
    assert!(
        r.output
            .contains("[data (ptr u8) {:bounds :capability, :lifetime :capability}, len usize]"),
        "{}",
        r.output
    );
    assert_eq!(
        (r.proven, r.temporal_unproven, r.spatial_unproven),
        (0, 1, 1),
        "{}",
        r.report
    );
}

#[test]
fn counted_by_field_is_proven() {
    let r = infer(
        "s-field-ok",
        &module(
            "(record vec [data (ptr u8) {:counted-by len, :owned true}, len usize])
(defn f [v (ptr vec) {:counted-by 1}, i usize] u8
  (if (lt i (field (deref v) len))
    (index (field (deref v) data) i)
    (the u8 0)))
",
        ),
        &[],
    );
    assert!(r.diagnostics().is_empty(), "{}", r.report);
}

#[test]
fn a_lease_or_owner_is_one_element() {
    let r = infer(
        "s-lease-one",
        &module(
            "(defn f [a (lease write i64), o (own i64)] i64
  (let [^:mut r (the (lease write i64) (borrow-mut (deref a)))]
    (set! (deref r) (deref o))
    (return (index a 0))))
",
        ),
        &[],
    );
    assert_eq!(r.spatial_unproven, 0, "{}", r.report);
    assert_eq!(r.count("X004"), 0, "{}", r.report);
    let r = infer(
        "s-lease-two",
        &module(
            "(defn f [a (lease write i64)] i64
  (return (index a 1)))
",
        ),
        &[],
    );
    assert_eq!(r.count("X002"), 1, "{}", r.report);
}

#[test]
fn word_cast_memset_and_memcpy_are_proven() {
    let src = module(
        "(defn fast_memset [dst (ptr u8) {:counted-by n}, val u8, n usize] unit
  (let [^:mut w (the (ptr u64) (cast (ptr u64) dst))
        ^:mut rem n]
    (while (ge rem (the usize 8))
      (set! (deref w) (the u64 0))
      (set! w (addr-of (index w (the isize 1))))
      (set! rem (sub.trap rem (the usize 8))))
    (let [^:mut tail (the (ptr u8) (cast (ptr u8) w))]
      (while (gt rem (the usize 0))
        (set! (deref tail) val)
        (set! tail (addr-of (index tail (the isize 1))))
        (set! rem (sub.trap rem (the usize 1)))))))
(defn fast_memcpy [dst (ptr u8) {:counted-by n}, src (ptr u8) {:counted-by n}, n usize] unit
  (let [words (the usize (div.trap n (the usize 8)))
        dw (the (ptr u64) (cast (ptr u64) dst))
        sw (the (ptr u64) (cast (ptr u64) src))
        ^:mut i (the usize 0)]
    (while (lt i words)
      (set! (index dw i) (index sw i))
      (set! i (add.trap i (the usize 1))))))
",
    );
    let r = infer("s-word-cast", &src, &["--strict-safety"]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.spatial_unproven, 0, "{}", r.report);
    assert_eq!(r.proven, 2, "{}", r.report);
}

#[test]
fn strchr_strcmp_strlcpy_loops_are_proven() {
    let src = module(
        "(defn my_strchr [s (ptr u8) {:zero-terminated true}, target u8] (ptr u8)
  (let [^:mut p s]
    (while (ne (deref p) (the u8 0))
      (let [ch (deref p)]
        (if (eq ch target) (return p)))
      (set! p (addr-of (index p (the isize 1)))))
    (return p)))
(defn my_strcmp [a (ptr u8) {:zero-terminated true}, b (ptr u8) {:zero-terminated true}] i32
  (let [^:mut pa a
        ^:mut pb b]
    (while (and-then (ne (deref pa) (the u8 0)) (eq (deref pa) (deref pb)))
      (set! pa (addr-of (index pa (the isize 1))))
      (set! pb (addr-of (index pb (the isize 1)))))
    (return (sub.wrap (cast i32 (deref pa)) (cast i32 (deref pb))))))
(defn my_strlcpy [dst (ptr u8) {:counted-by n}, src (ptr u8) {:zero-terminated true}, n usize] usize
  (let [^:mut i (the usize 0)]
    (if (gt n (the usize 0))
      (begin
        (while (and-then (lt (add.trap i (the usize 1)) n) (ne (index src i) (the u8 0)))
          (set! (index dst i) (index src i))
          (set! i (add.trap i (the usize 1))))
        (set! (index dst i) (the u8 0))))
    (return i)))
",
    );
    let r = infer("s-strings", &src, &["--strict-safety"]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.spatial_unproven, 0, "{}", r.report);
    assert_eq!(r.proven, 3, "{}", r.report);
}

#[test]
fn slice_types_and_pointer_length_promotion() {
    let src = module(
        "(defn sum_slice [s (slice u32)] u32
  (let [^:mut acc (the u32 0)
        ^:mut i (the usize 0)]
    (while (lt i (len s))
      (set! acc (add.wrap acc (index s i)))
      (set! i (add.trap i (the usize 1))))
    acc))
(defn sum_raw [buf (ptr u32) {:counted-by n}, n usize] u32
  (let [^:mut acc (the u32 0)
        ^:mut i (the usize 0)]
    (while (lt i n)
      (set! acc (add.wrap acc (index buf i)))
      (set! i (add.trap i (the usize 1))))
    acc))
(defn caller [] u32
  (let [^:mut a (the (array u32 4) (make (array u32 4) 1 2 3 4))]
    (sum_raw (addr-of (index a 0)) (the usize 4))))
",
    );
    let r = infer("s-slice-promote", &src, &["--strict-safety"]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.spatial_unproven, 0, "{}", r.report);
    assert_eq!(r.proven, 3, "{}", r.report);
    assert!(
        r.output
            .contains("[buf (slice u32) {:counted-by n}, n usize]"),
        "{}",
        r.output
    );
    assert!(
        r.output
            .contains("(slice-from-raw (addr-of (index a 0)) (the usize 4))"),
        "{}",
        r.output
    );
}

#[test]
fn record_address_byte_cast_does_not_falsely_violate_bounds() {
    let src = module(
        "(record in_addr {:repr :c} [s_addr u32])
(defn read_byte1 [in in_addr] u8
  (let [^:mut a (the (ptr u8) (cast (ptr u8) (addr-of in)))]
    (index a (the i32 1))))
",
    );
    let r = infer("s-rec-byte-cast", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.count("X002"), 0, "{}", r.report);
}
