// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap_lisp, root};

const DECLARATIONS: &str = "(record pair [a u32, b u32])
(record node [value u32, next (option (own node))])
(record holder [c (cap u8 :permissions (load))])
(record boxed [f (own u32)])
(record counter [n (cell u32)])
(def g u32 0)
(declare look [r (lease read u32)] unit)
(declare poke [r (lease write u32)] unit)
(declare sink [o (own u32)] unit)
(declare look-owner [r (lease read (own u32))] unit)
(declare next-of [n (lease write node)] (lease write node))
(extern pick [a (lease read u32), b (lease read u32)] (lease read u32 :from a))";

fn check(functions: &str) -> crate::Run {
    cap_lisp(
        &["check", "--target", "rv64imac-softcaps"],
        &format!("(ns m)\n{DECLARATIONS}\n{functions}\n"),
    )
}

fn accepted(functions: &str) {
    let r = check(functions);
    assert_eq!(r.status, 0, "{functions}\n{}", r.stderr);
}

fn rejected(functions: &str, code: &str) {
    let r = check(functions);
    assert_eq!(r.codes(), vec![code], "{functions}\n{}", r.stderr);
}

#[test]
fn l001_use_after_move() {
    rejected(
        "(defn f [o (own u32)] unit (let [y (move o)] (sink y)) (sink o))",
        "L001",
    );
    rejected("(defn f [o (own u32)] unit (sink o) (sink o))", "L001");
    accepted("(defn f [o (own u32)] unit (let [y (move o)] (sink y)))");
    accepted(
        "(defn f [o (own u32), p (own u32)] unit (let [^:mut q (the (own u32) (move o))] (sink (move q)) (set! q (move p)) (sink q)))",
    );
}

#[test]
fn l002_use_after_free() {
    rejected(
        "(defn f [o (own u32)] unit (cap-free (move o)) (sink o))",
        "L002",
    );
    accepted("(defn f [o (own u32)] unit (cap-free (move o)))");
}

#[test]
fn l003_conflicting_leases() {
    rejected(
        "(defn f [x u32] unit (let [r (borrow-mut x), s (borrow-mut x)] (poke r) (poke s)))",
        "L003",
    );
    rejected(
        "(defn f [x u32] unit (let [r (borrow x)] (set! x 2) (look r)))",
        "L003",
    );
    accepted("(defn f [x u32] unit (let [r (borrow x)] (look r) (set! x 7)))");
    accepted("(defn f [x u32] unit (let [r (borrow x), s (borrow x)] (look r) (look s)))");
    rejected(
        "(defn f [x u32] unit (let [^:mut a (borrow-mut x), ^:mut b (borrow-mut x)] (loop (set! a b) (set! b (borrow-mut x)) (poke a))))",
        "L003",
    );
}

#[test]
fn a_call_reads_its_arguments_before_its_write_lease() {
    let head = "(declare pair-head [p (lease write pair), x u32] u32)\n";
    accepted(&format!(
        "{head}(defn f [p (lease write pair), h u32] u32 (pair-head p (rem.trap h (field p a))))"
    ));
    accepted(&format!(
        "{head}(defn f [h u32] u32 (let [^:mut q (the pair (make pair {{:a 1, :b 2}}))] (pair-head (borrow-mut q) (field q b))))"
    ));
    let twice = "(declare pair-bump [p (lease write pair)] u32)\n";
    rejected(
        &format!("{head}{twice}(defn f [p (lease write pair)] u32 (pair-head p (pair-bump p)))"),
        "L003",
    );
    rejected(
        &format!(
            "{head}{twice}(defn f [h u32] u32 (let [^:mut q (the pair (make pair {{:a 1, :b 2}}))] (pair-head (borrow-mut q) (pair-bump (borrow-mut q)))))"
        ),
        "L003",
    );
    let look_pair = "(declare pair-look [p (lease read pair), x u32] u32)\n";
    accepted(&format!(
        "{look_pair}(defn f [p (lease read pair)] u32 (pair-look p (field p a)))"
    ));
}

#[test]
fn leases_on_different_fields_do_not_conflict() {
    accepted(
        "(defn f [p pair] unit (let [a (borrow-mut (field p a)), b (borrow-mut (field p b))] (poke a) (poke b)))",
    );
    rejected(
        "(defn f [p pair] unit (let [a (borrow-mut (field p a)), b (borrow-mut p)] (poke a) (look (borrow (field b b)))))",
        "L003",
    );
}

#[test]
fn reborrows_and_list_walks() {
    accepted(
        "(defn f [x u32] unit (let [r (borrow-mut x)] (let [s (borrow-mut (deref r))] (poke s)) (poke r)))",
    );
    rejected(
        "(defn f [x u32] unit (let [r (borrow-mut x)] (let [s (borrow-mut (deref r))] (look (borrow x)) (poke s))))",
        "L003",
    );
    accepted(
        "(defn f [head (lease write node)] unit (let [^:mut p (the (lease write node) head)] (loop (set! (field p value) 1) (set! p (next-of p)))))",
    );
}

#[test]
fn calls_are_checked_against_signatures_only() {
    accepted(
        "(defn f [x u32, y u32] unit (let [r (pick (borrow x) (borrow y))] (set! y 2) (look r)))",
    );
    rejected(
        "(defn f [x u32, y u32] unit (let [r (pick (borrow x) (borrow y))] (set! x 2) (look r)))",
        "L003",
    );
}

#[test]
fn l004_lease_outlives_owner() {
    rejected(
        "(defn f [x u32] unit (let [^:mut r (borrow x)] (let [y (the u32 5)] (set! r (borrow y))) (look r)))",
        "L004",
    );
    accepted(
        "(defn f [x u32] unit (let [^:mut r (borrow x)] (let [y (the u32 5)] (set! r (borrow y)) (look r))))",
    );
    rejected(
        "(defn f [a (lease read u32 :region p), b (lease read u32 :region q)] (lease read u32 :region p) b)",
        "L004",
    );
    accepted(
        "(defn f [a (lease read u32 :region p), b (lease read u32 :region q)] (lease read u32 :region p) a)",
    );
}

#[test]
fn l005_lease_to_a_local_returned() {
    rejected(
        "(defn f [x u32, q (lease read u32)] (lease read u32) (borrow x))",
        "L005",
    );
    accepted("(defn f [r (lease read pair)] (lease read u32) (borrow (field r a)))");
}

#[test]
fn l006_region_must_be_written() {
    rejected(
        "(declare f [a (lease read u32), b (lease read u32)] (lease read u32))",
        "L006",
    );
    rejected("(declare f [] (lease read u32))", "L006");
    rejected(
        "(declare f [a (lease read u32)] (lease read u32 :from z))",
        "L006",
    );
    accepted("(declare f [a (lease read u32), b (lease read u32)] (lease read u32 :from b))");
    accepted("(declare f [a (lease read u32)] (lease read u32))");
}

#[test]
fn l007_free_while_leased() {
    rejected(
        "(defn f [o (own u32)] unit (let [r (borrow o)] (cap-free (move o)) (look-owner r)))",
        "L007",
    );
    accepted("(defn f [o (own u32)] unit (let [r (borrow o)] (look-owner r)) (cap-free (move o)))");
}

#[test]
fn l008_read_of_uninitialised_storage() {
    rejected(
        "(defn f [] u32 (let [^:mut x (the u32 (uninit u32))] (add.wrap x 1)))",
        "L008",
    );
    rejected(
        "(defn f [c bool] u32 (let [^:mut x (the u32 (uninit u32))] (if c (set! x 1) unit) x))",
        "L008",
    );
    accepted("(defn f [] u32 (let [^:mut x (the u32 (uninit u32))] (set! x 3) (add.wrap x 1)))");
}

#[test]
fn l009_capabilities_copied_as_bytes() {
    rejected(
        "(defn f [d (lease write holder), s (lease read holder)] unit (copy-bytes d s))",
        "L009",
    );
    accepted("(defn f [d (lease write pair), s (lease read pair)] unit (copy-bytes d s))");
    let r = cap_lisp(
        &["check", "--target", "rv64imac"],
        &format!(
            "(ns m)\n{DECLARATIONS}\n(defn f [d (lease write holder), s (lease read holder)] unit (copy-bytes d s))\n"
        ),
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn unsafe_regions_need_a_reason_and_are_exempt() {
    rejected("(defn f [] unit (unsafe unit))", "E007");
    rejected("(defn f [] unit (unsafe {:safety \"\"} unit))", "E007");
    accepted(
        "(defn f [o (own u32)] unit (sink o) (unsafe {:safety \"o is still valid here\"} (sink o)))",
    );
    accepted(
        "(defn f [d (lease write holder), s (lease read holder)] unit (unsafe {:ignore :spatial, :safety \"tags not needed\"} (copy-bytes d s)))",
    );
}

#[test]
fn independent_errors_are_all_reported() {
    let r = check(
        "(defn f [o (own u32)] unit (sink o) (sink o))\n(defn g [x u32] unit (let [r (borrow x)] (set! x 2) (look r)))",
    );
    assert_eq!(r.codes(), vec!["L001", "L003"], "{}", r.stderr);
}

#[test]
fn lease_facts_match_their_golden() {
    let dir = root().join("tests/crates/cap-lisp/data/leases");
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("conflict.facts");
    let source = std::fs::read_to_string(dir.join("conflict.lisp")).unwrap();
    let r = cap_lisp(
        &[
            "check",
            "--target",
            "rv64imac",
            "--facts",
            out.to_str().unwrap(),
        ],
        &source,
    );
    assert_eq!(r.codes(), vec!["L003"], "{}", r.stderr);
    let written = std::fs::read_to_string(&out).unwrap();
    crate::bless(&dir.join("conflict.facts"), &written);
    let golden = std::fs::read_to_string(dir.join("conflict.facts")).unwrap();
    assert_eq!(written, golden);
}

#[test]
fn a_write_lease_used_as_a_value_is_lent_again() {
    rejected(
        "(defn f [r (lease write u32)] unit (let [s r] (poke r) (poke s)))",
        "L003",
    );
    rejected(
        "(defn f [r (lease write u32)] unit (let [s r] (let [a (borrow-mut (deref r)), b (borrow-mut (deref s))] (poke a) (poke b))))",
        "L003",
    );
    accepted("(defn f [r (lease write u32)] unit (poke r) (poke r))");
    accepted("(defn f [r (lease write u32)] unit (let [s r] (poke s)) (poke r))");
}

#[test]
fn only_a_cell_changes_through_a_read_lease() {
    rejected(
        "(defn f [r (lease read u32)] unit (set! (deref r) 1))",
        "L003",
    );
    rejected(
        "(defn f [r (lease read pair)] unit (set! (field r a) 1))",
        "L003",
    );
    rejected(
        "(defn f [r (lease read u32)] unit (poke (borrow-mut (deref r))))",
        "L003",
    );
    accepted("(defn f [r (lease read counter), v (cell u32)] unit (set! (field r n) v))");
    accepted("(defn f [r (lease write pair)] unit (set! (field r a) 1))");
}

#[test]
fn an_owner_is_never_duplicated() {
    rejected(
        "(defn f [o (own u32)] unit (sink (copy o)) (sink o))",
        "E005",
    );
    rejected(
        "(defn f [p boxed] unit (sink (field p f)) (sink (field p f)))",
        "L001",
    );
    accepted("(defn f [p boxed] unit (sink (field p f)))");
    rejected(
        "(defn f [p (lease write boxed)] unit (sink (field p f)))",
        "L003",
    );
}

#[test]
fn globals_are_places_too() {
    rejected(
        "(defn f [] unit (let [r (borrow g)] (set! g 2) (look r)))",
        "L003",
    );
    accepted("(defn f [] unit (let [r (borrow g)] (look r)) (set! g 2))");
    accepted("(defn f [q (lease read u32)] (lease read u32) (borrow g))");
}

#[test]
fn a_lease_through_a_local_lease_carries_its_region() {
    accepted(
        "(defn f [p (lease write node)] (lease write u32) (let [q (next-of p)] (borrow-mut (field q value))))",
    );
    rejected(
        "(defn f [q (lease read u32)] (lease read u32) (let [y (the u32 1)] (borrow y)))",
        "L005",
    );
}

#[test]
fn uninitialised_storage_lowers() {
    let checked = cap_lisp(
        &["check", "--target", "rv64imac"],
        "(ns m)\n(defn f [] u32 (let [^:mut x (the u32 (uninit u32))] (set! x 3) x))\n",
    );
    assert_eq!(checked.status, 0, "{}", checked.stderr);
    let lowered = cap_lisp(&["lower", "--target", "rv64imac"], &checked.stdout);
    assert_eq!(lowered.status, 0, "{}", lowered.stderr);
    assert!(
        lowered.stdout.contains("(slot x 4 4)"),
        "{}",
        lowered.stdout
    );
}

#[test]
fn records_and_initialising_parameters_are_written_field_by_field() {
    accepted(
        "(defn f [] u32 (let [^:mut p (the pair (uninit pair))] \
           (set! (field p a) 1) (set! (field p b) 2) (add.wrap (field p a) (field p b))))",
    );
    accepted(
        "(defn f [] pair (let [^:mut p (the pair (uninit pair))] \
           (set! (field p a) 1) (set! (field p b) 2) p))",
    );
    rejected(
        "(defn f [] pair (let [^:mut p (the pair (uninit pair))] (set! (field p a) 1) p))",
        "L008",
    );
    rejected(
        "(defn f [c bool] u32 (let [^:mut p (the pair (uninit pair))] \
           (set! (field p a) 1) (if c (set! (field p b) 2) unit) (field p b)))",
        "L008",
    );
    accepted(
        "(defn init [this (ptr pair) {:initializes true}, v u32] unit \
           (set! (field (deref this) a) v) (set! (field (deref this) b) (field (deref this) a)))\n\
         (defn f [] u32 (let [^:mut p (the pair (uninit pair))] (init (addr-of p) 3) (field p b)))",
    );
    rejected(
        "(defn init [this (ptr pair) {:initializes true}] unit \
           (set! (field (deref this) a) (field (deref this) b)))",
        "L008",
    );
    accepted(
        "(defn init [this (ptr u32) {:initializes true}] unit (set! (deref this) 1))\n\
         (defn f [] u32 (let [^:mut x (the u32 (uninit u32))] (init (addr-of x)) x))",
    );
    rejected(
        "(defn init [this (ptr unit) {:initializes true}] unit unit)",
        "E005",
    );
    rejected(
        "(defn init [this (lease read pair) {:initializes true}] unit unit)",
        "E005",
    );
    rejected(
        "(record wa [arr (array u32 2), n u32])\n\
         (defn f [] wa (let [^:mut c (the wa (uninit wa))] \
           (set! (index (field c arr) 0) 1) (set! (field c n) 2) c))",
        "L008",
    );
    rejected(
        "(defn init [this (ptr pair) {:initializes true}] unit \
           (set! (field (deref this) a) 1) (set! (field (deref this) b) 2))\n\
         (defn f [] pair (let [^:mut a (the (array pair 4) (uninit (array pair 4)))] \
           (init (addr-of (index a 3))) (index a 0)))",
        "L008",
    );
    rejected(
        "(defn f [i u32] (array u32 2) (let [^:mut a (the (array u32 2) (uninit (array u32 2)))] \
           (asm [(out \"=r\" (index a i))] \"li %0, 1\") a))",
        "L008",
    );
    accepted(
        "(defn f [a u32] u32 (let [^:mut r (the u32 (uninit u32))] \
           (asm [(out \"=r\" r), (in \"r\" a)] \"mv %0, %1\") r))",
    );
}

#[test]
fn parts_written_one_by_one_and_out_parameters() {
    let records = "(record inner [v u32, w u32])\n(record outer [b inner, n u32])\n\
                   (record empty [])\n";
    let a2 = "(the (array u32 2) (uninit (array u32 2)))";
    accepted(&format!(
        "(defn f [] u32 (let [^:mut a {a2}] (set! (index a 0) 1) (index a 0)))"
    ));
    rejected(
        &format!("(defn f [] u32 (let [^:mut a {a2}] (set! (index a 0) 1) (index a 1)))"),
        "L008",
    );
    rejected(
        &format!("(defn f [i usize] u32 (let [^:mut a {a2}] (set! (index a 0) 1) (index a i)))"),
        "L008",
    );
    rejected(
        &format!("(defn f [i usize] u32 (let [^:mut a {a2}] (set! (index a i) 1) (index a 0)))"),
        "L008",
    );
    accepted(&format!(
        "(defn f [i usize] u32 (let [^:mut a {a2}] (set! (index a 0) 1) (set! (index a 1) 2) \
           (index a i)))"
    ));
    rejected(
        &format!("(defn f [] u32 (let [^:mut a {a2}] (set! (index a 5) 1) (index a 0)))"),
        "L008",
    );
    rejected(
        "(defn f [] u32 (let [^:mut a (the (array u32 3) (uninit (array u32 3)))] \
           (add.wrap (index a 0) (index a 1))))",
        "L008",
    );
    accepted(&format!(
        "{records}(defn f [] inner (let [^:mut x (the outer (uninit outer))] \
           (set! (field (field x b) v) 3) (set! (field (field x b) w) 4) (field x b)))"
    ));
    rejected(
        &format!(
            "{records}(defn f [] inner (let [^:mut x (the outer (uninit outer))] \
               (set! (field (field x b) v) 3) (field x b)))"
        ),
        "L008",
    );
    rejected(
        &format!(
            "{records}(defn f [] outer (let [^:mut x (the outer (uninit outer))] \
               (set! (field (field x b) v) 3) (set! (field (field x b) w) 4) x))"
        ),
        "L008",
    );
    accepted(&format!(
        "{records}(defn f [] u32 (let [^:mut x (the outer (uninit outer))] \
           (set! (field (field x b) v) 3) (field (field x b) v)))"
    ));
    accepted(&format!(
        "{records}(defn f [] empty (let [^:mut x (the empty (uninit empty))] x))"
    ));
    let init = "(defn init [this (lease write pair) {:initializes true}, o (lease read pair)] unit \
                  (set! (field (deref this) a) 1) (set! (field (deref this) b) 2))\n";
    accepted(&format!(
        "{init}(defn f [o pair] u32 (let [^:mut p (the pair (uninit pair))] \
           (init (borrow-mut p) (borrow o)) (field p a)))"
    ));
    rejected(
        &format!(
            "{init}(defn f [] u32 (let [^:mut p (the pair (uninit pair))] \
               (init (borrow-mut p) (borrow p)) (field p a)))"
        ),
        "L003",
    );
    rejected(
        "(defn put [this (lease write pair), v u32] unit (set! (field (deref this) a) v))\n\
         (defn f [] u32 (let [^:mut p (the pair (uninit pair))] (put (borrow-mut p) 3) (field p a)))",
        "L008",
    );
    rejected(
        "(defn init [this (ptr u32) {:initializes true}] unit \
           (set! (deref this) (add.wrap (deref this) 1)))",
        "L008",
    );
}

#[test]
fn arrays_filled_by_a_counted_loop_or_a_contract_are_written() {
    let fill = |test: &str, write: &str, step: &str| {
        format!(
            "(defn f [] i32 (let [^:mut v (the (array i32 4) (uninit (array i32 4)))] \
               (let [^:mut i (the i32 0)] (while {test} (begin {write}) {step})) \
               (index v 3)))"
        )
    };
    let step = "(set! i (add.trap i (the i32 1)))";
    accepted(&fill("(lt i (the i32 4))", "(set! (index v i) i)", step));
    accepted(&fill("(le i 3)", "(set! (index v i) i)", step));
    accepted(&fill("(ne i 4)", "(set! (index v i) i)", step));
    rejected(&fill("(lt i 3)", "(set! (index v i) i)", step), "L008");
    rejected(
        &fill("(lt i 4)", "(set! (index v (add.trap i 1)) i)", step),
        "L008",
    );
    rejected(
        &fill("(lt i 4)", "(if (ne i 2) (set! (index v i) i) unit)", step),
        "L008",
    );
    rejected(
        &fill(
            "(lt i 4)",
            "(set! (index v i) i)",
            "(set! i (add.trap i 2))",
        ),
        "L008",
    );
    rejected(
        &fill(
            "(lt i 4)",
            "(set! (index v i) i) (if (eq i 1) (break) unit)",
            step,
        ),
        "L008",
    );
    rejected(
        &fill(
            "(lt i 4)",
            "(set! (index v i) i) (set! i (add.trap i 1))",
            step,
        ),
        "L008",
    );
    rejected(
        "(defn f [] i32 (let [^:mut v (the (array i32 4) (uninit (array i32 4)))] \
           (let [^:mut i (the i32 1)] (while (lt i 4) (set! (index v i) i) \
             (set! i (add.trap i 1)))) (index v 3)))",
        "L008",
    );
    let set = "(extern memset {:writes [s (bytes n)]} [s (ptr u8), c i32, n usize] (ptr u8))\n\
               (extern fill {:writes [p (count n)]} [p (ptr i32), n usize] unit)\n";
    accepted(&format!(
        "{set}(defn f [] i32 (let [^:mut w (the (array i32 6) (uninit (array i32 6)))] \
           (memset (cast (ptr u8) (addr-of (index w 0))) 0 (sizeof (array i32 6))) (index w 5)))"
    ));
    accepted(&format!(
        "{set}(defn f [] i32 (let [^:mut w (the (array i32 6) (uninit (array i32 6)))] \
           (fill (addr-of (index w 0)) 6) (index w 5)))"
    ));
    rejected(
        &format!(
            "{set}(defn f [] i32 (let [^:mut w (the (array i32 6) (uninit (array i32 6)))] \
               (memset (cast (ptr u8) (addr-of (index w 0))) 0 20) (index w 5)))"
        ),
        "L008",
    );
    rejected(
        &format!(
            "{set}(defn f [] i32 (let [^:mut w (the (array i32 6) (uninit (array i32 6)))] \
               (fill (addr-of (index w 1)) 6) (index w 5)))"
        ),
        "L008",
    );
}

#[test]
fn an_array_read_inside_its_written_prefix_is_written() {
    let b = "(the (array u8 8) (uninit (array u8 8)))";
    accepted(&format!(
        "(defn f [m u32] u8 (let [^:mut b {b}] (let [^:mut n (the i32 0)] (let [^:mut u m] \
           (loop (begin (set! (index b n) (cast u8 u)) (set! n (add.trap n 1))) \
             (set! u (div.trap u 10)) (if (ne u 0) (begin) (break))) \
           (let [^:mut s (the u8 0)] \
             (while (ne n 0) (set! s (add.wrap s (index b (begin (set! n (sub.trap n 1)) n))))) s)))))"
    ));
    let to = |fill: &str, read: &str| {
        format!(
            "(defn f [m i32] u8 (let [^:mut b {b}] (let [^:mut n (the i32 0)] \
               (while (lt n m) {fill}) (if (gt n 0) {read} 0))))"
        )
    };
    let fill = "(set! (index b n) 1) (set! n (add.trap n 1))";
    accepted(&to(fill, "(index b (sub.trap n 1))"));
    rejected(&to(fill, "(index b n)"), "L008");
    rejected(&to(fill, "(index b 0)"), "L008");
    rejected(&to(fill, "(index b (sub.wrap n 1))"), "L008");
    rejected(
        &to(
            "(set! n (add.trap n 1)) (set! (index b n) 1)",
            "(index b (sub.trap n 1))",
        ),
        "L008",
    );
    rejected(
        &to(
            "(set! (index b n) 1) (set! n (add.trap n 2))",
            "(index b (sub.trap n 1))",
        ),
        "L008",
    );
    rejected(
        &to(
            "(set! (index b n) 1) (set! n (add.trap n 1)) (let [q (addr-of n)] unit)",
            "(index b (sub.trap n 1))",
        ),
        "L008",
    );
    rejected(
        &format!(
            "(defn f [m i32] u8 (let [^:mut b {b}] (let [^:mut n (the i32 1)] \
               (while (lt n m) {fill}) (if (gt n 0) (index b (sub.trap n 1)) 0))))"
        ),
        "L008",
    );
    let slice = |fill: &str, end: &str| {
        format!(
            "(defn f [m usize] usize (let [^:mut b {b}] (let [^:mut n (the usize 0)] \
               (while (lt n m) {fill}) (count (subslice b 0 {end})))))"
        )
    };
    accepted(&slice(fill, "n"));
    rejected(&slice(fill, "(add.trap n 1)"), "L008");
    rejected(
        &slice("(set! n (add.trap n 1)) (set! (index b n) 1)", "n"),
        "L008",
    );
    rejected(
        &format!(
            "(defn f [m i32] u8 (let [^:mut b {b}] (let [^:mut n (the i32 0)] \
               (let [x (index b n)] (while (lt n m) {fill}) x))))"
        ),
        "L008",
    );
}

#[test]
fn records_filled_field_by_field_and_by_a_one_element_contract() {
    let fields = |writes: &str| {
        format!(
            "(defn f [] u32 (let [^:mut v (the (array pair 3) (uninit (array pair 3)))] \
               (let [^:mut i (the i32 0)] (while (lt i 3) (begin {writes}) \
                 (set! i (add.trap i 1)))) (field (index v 2) b)))"
        )
    };
    accepted(&fields(
        "(set! (field (index v i) a) 1) (set! (field (index v i) b) 2)",
    ));
    rejected(&fields("(set! (field (index v i) a) 1)"), "L008");
    rejected(
        &fields("(set! (field (index v i) a) 1) (if (eq i 1) (set! (field (index v i) b) 2) unit)"),
        "L008",
    );
    let one = "(extern one {:writes [p (count 1)]} [p (ptr u32)] unit)\n\
               (extern both {:writes [p (count 1)]} [p (ptr pair)] unit)\n\
               (extern touch [p (ptr u32)] unit)\n";
    accepted(&format!(
        "{one}(defn f [] u32 (let [^:mut x (the u32 (uninit u32))] (one (addr-of x)) x))"
    ));
    accepted(&format!(
        "{one}(defn f [] u32 (let [^:mut r (the pair (uninit pair))] (both (addr-of r)) (field r b)))"
    ));
    rejected(
        &format!(
            "{one}(defn f [] u32 (let [^:mut x (the u32 (uninit u32))] (touch (addr-of x)) x))"
        ),
        "L008",
    );
}

#[test]
fn a_loop_bound_by_a_named_constant_reads_no_node_out_of_range() {
    let source = "(ns m)\n(def ^:const N i32 4)\n\
        (defn f [] i32 (let [^:mut v (the (array i32 4) (uninit (array i32 4)))] \
           (let [^:mut i (the i32 0)] (while (lt i N) (begin (set! (index v i) i)) \
           (set! i (add.trap i (the i32 1))))) (index v 3)))\n";
    let temp = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cap-lisp");
    std::fs::create_dir_all(&temp).unwrap();
    let file = temp.join("named-bound.lisp");
    std::fs::write(&file, source).unwrap();
    let out = std::process::Command::new("sh")
        .arg("-c")
        .arg("ulimit -f 20000; exec \"$0\" \"$@\"")
        .arg(env!("CARGO_BIN_EXE_cap-lisp"))
        .args(["--window-pages", "2", "--temp-dir"])
        .arg(&temp)
        .args(["check", "--target", "rv64imac"])
        .arg(&file)
        .args(["-o", "/dev/null"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.code().is_some_and(|c| c <= 1),
        "{:?}: {stderr}",
        out.status
    );
}

#[test]
fn l003_distinct_elements_in_one_call() {
    let swap = "(declare sw [a (lease write u32), b (lease write u32)] unit)\n\
                (declare both [a (lease write u32), b (lease write u32)] (lease write u32 :from a))\n\
                (declare deep [a (lease write (lease write u32)), b (lease write (lease write u32))] unit)\n";
    let body = |call: &str| {
        format!(
            "{swap}(defn f [j u32, k u32, xs (lease write (array u32 8))] unit \
             (let [^:mut ys (the (array u32 4) (make (array u32 4) (the u32 1) (the u32 2) (the u32 3) (the u32 4)))] {call}))"
        )
    };
    for call in [
        "(sw (borrow-mut (index ys j)) (borrow-mut (index ys (add.trap j 1))))",
        "(sw (borrow-mut (index ys (the u32 0))) (borrow-mut (index ys 1)))",
        "(sw (borrow-mut (index ys (add.trap 2 j))) (borrow-mut (index ys (add.trap j 1))))",
        "(sw (borrow-mut (index xs j)) (borrow-mut (index xs (add.trap j 1))))",
    ] {
        accepted(&body(call));
    }
    for call in [
        "(sw (borrow-mut (index ys j)) (borrow-mut (index ys j)))",
        "(sw (borrow-mut (index ys j)) (borrow-mut (index ys k)))",
        "(sw (borrow-mut (index ys j)) (borrow-mut (index ys (add.trap j 0))))",
        "(sw (borrow-mut (index ys j)) (borrow-mut (index ys 0)))",
        "(let [r (both (borrow-mut (index ys j)) (borrow-mut (index ys (add.trap j 1))))] (set! (deref r) 0))",
        "(let [r (borrow-mut (index ys j))] (sw r (borrow-mut (index ys (add.trap j 1)))))",
        "(sw (borrow-mut (index ys j)) (borrow-mut (index ys (add.trap (add.trap j 1) 0))))",
        "(sw (borrow-mut (index ys j)) (borrow-mut (index ys (begin (set! j 0) (add.trap j 1)))))",
    ] {
        rejected(&body(call), "L003");
    }
}

#[test]
fn l005_a_deref_of_an_address_is_the_place_itself() {
    accepted(
        "(def ^{:mut true} B (array u32 4) (make (array u32 4)))\n\
         (defn f [p (lease write pair), i usize] (lease write u32 :from p) \
         (unsafe {:safety \"the pool\"} (borrow-mut (deref (addr-of (index B i))))))",
    );
    rejected(
        "(defn f [p (lease write pair)] (lease write u32 :from p) \
         (let [^:mut x (the u32 1)] (unsafe {:safety \"no\"} (borrow-mut (deref (addr-of x))))))",
        "L005",
    );
    let r = check(
        "(defn f [p (lease write pair), q (ptr u32)] (lease write u32 :from p) \
         (unsafe {:safety \"no\"} (borrow-mut (deref q))))",
    );
    assert_eq!(r.codes(), vec!["L005"], "{}", r.stderr);
    assert!(r.stderr.contains("through raw pointer `q`"), "{}", r.stderr);
    rejected(
        "(def ^{:mut true} B (array u32 4) (make (array u32 4)))\n\
         (defn f [] unit (let [r (borrow-mut (deref (addr-of (index B 0))))] \
         (set! (index B 0) 0) (poke r)))",
        "L003",
    );
}

#[test]
fn if_some_leases_the_payload_of_an_option() {
    let decl = "(declare peek [r (lease read (option u32))] unit)\n";
    accepted(&format!(
        "{decl}(defn f [o (lease write (option u32))] unit \
         (if-some [v (borrow-mut (deref o))] (set! (deref v) (add.trap (deref v) 1))))\n\
         (defn g [o (lease read (option u32))] unit (if-some [v (borrow (deref o))] (look v)))\n\
         (defn h [x u32] unit (let [^:mut n (the (option u32) (make (option u32) x))] \
         (if-some [v (borrow-mut n)] (begin (poke v) (peek (borrow n))))))"
    ));
    rejected(
        "(defn f [o (lease read (option u32))] unit (if-some [v (borrow (deref o))] (poke v)))",
        "E005",
    );
    rejected(
        "(defn f [o (lease read (option u32))] unit (if-some [v (borrow-mut (deref o))] (poke v)))",
        "L003",
    );
    rejected(
        "(defn f [o (lease write (option u32))] unit (if-some [v (deref o)] (set! (deref v) 1)))",
        "E005",
    );
    rejected(
        "(defn f [o (lease write (option u32))] unit (if-some [v (borrow-mut (deref o))] \
         (begin (set! (deref o) (make (option u32))) (poke v))))",
        "L003",
    );
    rejected(
        &format!(
            "{decl}(defn h [x u32] unit (let [^:mut n (the (option u32) (make (option u32) x))] \
             (if-some [v (borrow-mut n)] (begin (peek (borrow n)) (poke v)))))"
        ),
        "L003",
    );
    accepted(
        "(defn f [o (lease write (option u32))] unit (if-some [v (borrow-mut (deref o))] \
         (begin (poke v) (set! (deref o) (make (option u32))))))",
    );
}

const VIEWS: &str = "(record view {:regions [a]} [bytes (lease read u32 :region a), n u32])
(record pair2 {:regions [a b]} [x (lease read u32 :region a), y (lease read u32 :region b)])
(variant either {:regions [a]} [one [r (lease read u32)], none []])
(declare make-view [r (lease read u32)] view)
(declare first-of [v (view :region p)] (lease read u32 :region p))";

fn with_views(functions: &str) -> crate::Run {
    check(&format!("{VIEWS}\n{functions}"))
}

#[test]
fn leases_inside_data_are_followed() {
    let ok = |f: &str| {
        let r = with_views(f);
        assert_eq!(r.status, 0, "{f}\n{}", r.stderr);
    };
    let code = |f: &str, c: &str| {
        let r = with_views(f);
        assert_eq!(r.codes(), vec![c], "{f}\n{}", r.stderr);
    };
    code(
        "(defn f [x u32, q (lease read u32)] view (make view {:bytes (borrow x), :n 1}))",
        "L005",
    );
    ok("(defn f [r (lease read u32)] view (make view {:bytes r, :n 1}))");
    ok(
        "(defn f [x u32] u32 (let [v (the view (make view {:bytes (borrow x), :n 1}))] (deref (field v bytes))))",
    );
    code(
        "(defn f [] u32 (let [^:mut x (the u32 1)] (let [v (make-view (borrow x))] (set! x 2) (deref (field v bytes)))))",
        "L003",
    );
    ok(
        "(defn f [] u32 (let [^:mut x (the u32 1)] (let [v (make-view (borrow x))] (deref (field v bytes)))))",
    );
    ok("(defn f [v (view :region p)] (lease read u32 :region p) (field v bytes))");
    code(
        "(defn f [v (view :region p), w (view :region q)] (lease read u32 :region p) (field w bytes))",
        "L004",
    );
    code(
        "(defn f [x u32, q (lease read u32)] (option (lease read u32)) (make (option (lease read u32)) (borrow x)))",
        "L005",
    );
    code(
        "(defn f [x u32, q (lease read u32)] either (make either [:one {:r (borrow x)}]))",
        "L005",
    );
    code("(declare g [] view)", "L006");
    code(
        "(declare g [a (lease read u32), b (lease read u32)] view)",
        "L006",
    );
    ok("(declare g [a (lease read u32), b (lease read u32)] (view :from b))");
}

#[test]
fn records_holding_leases_declare_their_regions() {
    let code = |f: &str, c: &str| {
        let r = check(f);
        assert_eq!(r.codes(), vec![c], "{f}\n{}", r.stderr);
    };
    code("(record v [r (lease read u32)])", "L006");
    code(
        "(record v {:regions [a]} [r (lease read u32 :region b)])",
        "L006",
    );
    code("(record v {:regions [a b]} [r (lease read u32)])", "L006");
    code(
        "(record v {:regions [a]} [r (lease read u32 :from a)])",
        "E004",
    );
    code("(union u [r (lease read u32), n u32])", "E005");
    code(
        "(record v [n u32])\n(defn f [x (v :region a)] unit unit)",
        "E004",
    );
    let r = check(
        "(record v {:regions [a]} [r (lease read u32), o (option (lease read u32 :region a))])",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn slices_are_read_and_write_leases() {
    let ok = |f: &str| {
        let r = check(f);
        assert_eq!(r.status, 0, "{f}\n{}", r.stderr);
    };
    let code = |f: &str, c: &str| {
        let r = check(f);
        assert_eq!(r.codes(), vec![c], "{f}\n{}", r.stderr);
    };
    code(
        "(defn f [s (slice u32)] unit (set! (index s 0) 1) unit)",
        "L003",
    );
    ok("(defn f [s (slice-mut u32)] unit (set! (index s 0) 1) unit)");
    code(
        "(defn f [s (lease write (slice u32))] unit (set! (index (deref s) 0) 1) unit)",
        "L003",
    );
    code(
        "(defn f [] u32 (let [^:mut a (the (array u32 4) (make (array u32 4) 0 0 0 0))] (let [x (subslice (borrow-mut a) 0 2), y (subslice (borrow-mut a) 2 4)] (set! (index x 0) 1) (set! (index y 0) 2) (index x 0))))",
        "L003",
    );
    ok(
        "(defn f [] u32 (let [^:mut a (the (array u32 4) (make (array u32 4) 0 0 0 0))] (let [x (subslice (borrow-mut a) 0 2)] (set! (index x 0) 1)) (let [y (subslice (borrow-mut a) 2 4)] (set! (index y 0) 2)) (index a 0)))",
    );
    ok(
        "(defn f [] u32 (let [a (the (array u32 4) (make (array u32 4) 1 2 3 4)), x (subslice a 0 2), y (subslice a 2 4)] (add.wrap (index x 0) (index y 0))))",
    );
    code(
        "(defn f [q (slice u32)] (slice u32) (let [a (the (array u32 2) (make (array u32 2) 1 2))] (subslice a 0)))",
        "L005",
    );
    ok("(defn f [s (slice u32)] (slice u32) (subslice s 1))");
    ok("(defn f [s (slice-mut u32)] (slice-mut u32) (subslice s 1))");
    ok("(declare g [s (slice u32)] u32)\n(defn f [s (slice-mut u32)] u32 (g s))");
    code(
        "(declare g [s (slice-mut u32)] unit)\n(defn f [s (slice u32)] unit (g s))",
        "E005",
    );
    code(
        "(defn f [a (slice u8 :region p), b (slice u8 :region q)] (slice u8 :region p) b)",
        "L004",
    );
}

#[test]
fn str_is_a_read_only_lease_of_bytes() {
    let ok = |f: &str| {
        let r = check(f);
        assert_eq!(r.status, 0, "{f}\n{}", r.stderr);
    };
    let code = |f: &str, c: &str| {
        let r = check(f);
        assert_eq!(r.codes(), vec![c], "{f}\n{}", r.stderr);
    };
    ok("(defn f [] (str :region static) \"hello\")");
    ok("(defn f [s str] (slice u8) (bytes s))");
    ok("(defn f [s str] usize (count s))");
    code("(defn f [s str] (slice u8) s)", "E005");
    code("(defn f [s (slice u8)] str s)", "E005");
    code("(defn f [s str] u8 (index s 0))", "E005");
    code("(defn f [s str] str (subslice s 1))", "E005");
    ok("(defn f [s str] u8 (index (bytes s) 0))");
    code("(defn f [s str] (str :region static) s)", "L004");
    code(
        "(defn f [a (str :region p), b (str :region q)] (str :region p) b)",
        "L004",
    );
}

#[test]
fn unread_parameters_and_initializes_at_every_return() {
    let size = "(defn size [this (ptr pair) {:unread true}] u32 4)\n";
    accepted(&format!(
        "{size}(defn f [] u32 (let [^:mut p (the pair (uninit pair))] (size (addr-of p))))"
    ));
    accepted(
        "(defn size [this (lease read pair) {:unread true}] u32 4)\n\
         (defn f [] u32 (let [^:mut p (the pair (uninit pair))] (size (borrow p))))",
    );
    rejected(
        &format!(
            "{size}(defn f [] u32 (let [^:mut p (the pair (uninit pair))] (size (addr-of p)) (field p a)))"
        ),
        "L008",
    );
    rejected(
        "(defn bad [this (ptr pair) {:unread true}] u32 (field (deref this) a))",
        "L008",
    );
    accepted(
        "(defn put [this (lease write pair) {:unread true}] u32 \
           (set! (field (deref this) b) 1) (field (deref this) b))",
    );
    rejected("(defn bad [p (ptr unit) {:unread true}] unit unit)", "E005");
    rejected("(defn bad [p u32 {:unread true}] unit unit)", "E005");
    rejected(
        "(defn init [this (ptr pair) {:initializes true}] unit (set! (field (deref this) a) 1))",
        "L010",
    );
    rejected(
        "(defn init [this (ptr pair) {:initializes true}, c bool] unit \
           (set! (field (deref this) a) 1) (if c (return) unit) (set! (field (deref this) b) 2))",
        "L010",
    );
    accepted(
        "(defn init [this (lease write pair) {:initializes true}, c bool] unit \
           (set! (field (deref this) a) 1) (set! (field (deref this) b) 2) (if c (return) unit))",
    );
    rejected(
        "(defn fill [p (ptr pair)] unit unit)\n\
         (defn init [this (ptr pair) {:initializes true}] unit (fill this))",
        "L008",
    );
    accepted(
        "(defn fill [p (ptr pair) {:initializes true}] unit \
           (set! (field (deref p) a) 1) (set! (field (deref p) b) 2))\n\
         (defn init [this (ptr pair) {:initializes true}] unit (fill this))",
    );
    rejected(
        "(defn size [p (ptr pair) {:unread true}] u32 4)\n\
         (defn init [this (ptr pair) {:initializes true}] unit (size this))",
        "L010",
    );
    rejected(
        "(defn init [this (ptr pair) {:initializes true}] unit \
           (let [q this] (set! (field (deref q) a) 1) (set! (field (deref q) b) 2)))",
        "L008",
    );
    rejected(
        "(defn init [this (lease write pair) {:initializes true}] unit \
           (let [r (borrow-mut (field (deref this) a))] (set! (deref r) 1)) \
           (set! (field (deref this) b) 2))",
        "L008",
    );
    let memset =
        "(extern memset {:abi :c, :writes [s (bytes n)]} [s (ptr u8), c i32, n usize] (ptr u8))\n";
    let all = check(&format!(
        "{memset}(defn init [this (ptr pair) {{:initializes true}}] unit \
           (memset (cast (ptr u8) this) 0 (sizeof pair)))"
    ));
    assert_eq!(all.status, 0, "{}", all.stderr);
    assert!(!all.stderr.contains("W021"), "{}", all.stderr);
    let part = check(&format!(
        "{memset}(defn init [this (ptr pair) {{:initializes true}}] unit \
           (memset (cast (ptr u8) this) 0 4))"
    ));
    assert_eq!(part.status, 0, "{}", part.stderr);
    assert_eq!(
        part.stderr.matches("warning[W021]").count(),
        1,
        "{}",
        part.stderr
    );
    let loop_ = check(
        "(record arr [v (array u32 2)])\n\
         (defn init [this (ptr arr) {:initializes true}, i usize] unit \
           (set! (index (field (deref this) v) i) 0))",
    );
    assert_eq!(loop_.status, 0, "{}", loop_.stderr);
    assert_eq!(
        loop_.stderr.matches("warning[W021]").count(),
        1,
        "{}",
        loop_.stderr
    );
    let deferred_w021 = cap_lisp(
        &[
            "check",
            "--target",
            "rv64imac-softcaps",
            "--defer-cross-tu-warnings",
        ],
        &format!(
            "(ns m)\n{DECLARATIONS}\n(record arr [v (array u32 2)])\n\
             (defn init [this (ptr arr) {{:initializes true}}, i usize] unit \
               (set! (index (field (deref this) v) i) 0))\n"
        ),
    );
    assert_eq!(deferred_w021.status, 0, "{}", deferred_w021.stderr);
    assert!(
        !deferred_w021.stderr.contains("W021"),
        "--defer-cross-tu-warnings must suppress unproven-initializes W021:\n{}",
        deferred_w021.stderr
    );
}

#[test]
fn distinct_constant_indices_are_disjoint() {
    accepted(
        "(defn f [] u32 (let [^:mut a (the (array u32 2) (make (array u32 2) [1 2])) \
           x (borrow-mut (index a 0)) y (borrow-mut (index a 1))] \
           (set! (deref x) 3) (set! (deref y) 4) (index a 1)))",
    );
    rejected(
        "(defn f [] u32 (let [^:mut a (the (array u32 2) (make (array u32 2) [1 2])) \
           x (borrow-mut (index a 0)) y (borrow-mut (index a 0))] \
           (set! (deref x) 3) (set! (deref y) 4) 0))",
        "L003",
    );
    rejected(
        "(defn f [i usize] u32 (let [^:mut a (the (array u32 2) (make (array u32 2) [1 2])) \
           x (borrow-mut (index a 0)) y (borrow-mut (index a i))] \
           (set! (deref x) 3) (set! (deref y) 4) 0))",
        "L003",
    );
}

#[test]
fn drop_and_borrow_rref_are_tracked_by_leases() {
    rejected(
        "(defn f [] u32 (let [p (cap-alloc u32)] (drop p) (deref p)))",
        "L002",
    );
    rejected(
        "(defn f [] u32 (let [^:mut x (the u32 1)] (let [r (borrow-rref x)] (set! x 2) (deref r))))",
        "L003",
    );
    accepted("(defn f [] u32 (let [p (cap-alloc u32)] (let [v (deref p)] (drop p) v)))");
}

#[test]
fn simultaneous_write_and_read_leases_rejected_across_nested_slices_variants_unions_atom_volatile()
{
    let nested = "(record outer [inner pair, tag u32])\n";
    rejected(
        &format!(
            "{nested}(defn f [o outer] u32 \
              (let [w (borrow-mut (field (field o inner) a)), r (borrow (field o inner))] \
                (set! (deref w) 1) (field (deref r) b)))"
        ),
        "L003",
    );
    rejected(
        &format!(
            "{nested}(defn f [o outer] u32 \
              (let [w (borrow-mut (field (field o inner) a)), r (borrow (field (field o inner) a))] \
                (set! (deref w) 1) (deref r)))"
        ),
        "L003",
    );
    accepted(&format!(
        "{nested}(defn f [o outer] u32 \
          (let [w (borrow-mut (field (field o inner) a)), r (borrow (field (field o inner) b))] \
            (set! (deref w) 1) (deref r)))"
    ));

    rejected(
        "(defn f [] u32 \
          (let [^:mut a (the (array u32 4) (make (array u32 4) [1 2 3 4])), \
                w (subslice (borrow-mut a) 0 2), \
                r (subslice a 2 4)] \
            (set! (index w 0) 9) (index r 0)))",
        "L003",
    );
    rejected(
        "(defn f [] u32 \
          (let [^:mut a (the (array u32 4) (make (array u32 4) [1 2 3 4])), \
                w (subslice (borrow-mut a) 0 2), \
                r (borrow (index a 3))] \
            (set! (index w 0) 9) (deref r)))",
        "L003",
    );
    rejected(
        "(defn f [s (slice-mut u32)] u32 \
          (let [w (subslice s 0 2), r (borrow (index s 3))] \
            (set! (index w 0) 9) (deref r)))",
        "L003",
    );

    let variant_decl = "(variant choice [one [a u32, b u32], two [x u32]])\n";
    rejected(
        &format!(
            "{variant_decl}(defn f [v choice] u32 \
              (let [w (borrow-mut (field v one.a)), r (borrow (field v two.x))] \
                (set! (deref w) 1) (deref r)))"
        ),
        "L003",
    );
    rejected(
        &format!(
            "{variant_decl}(defn f [v choice] u32 \
              (let [w (borrow-mut (field v one.a)), r (borrow v)] \
                (set! (deref w) 1) (field (deref r) one.a)))"
        ),
        "L003",
    );

    let union_decl = "(union raw [a u32, b u32])\n\
                      (union nested-u [p pair, q pair])\n\
                      (record wrap-u [u raw, other u32])\n";
    rejected(
        &format!(
            "{union_decl}(defn f [u raw] u32 \
              (let [w (borrow-mut (field u a)), r (borrow (field u b))] \
                (set! (deref w) 1) (deref r)))"
        ),
        "L003",
    );
    rejected(
        &format!(
            "{union_decl}(defn f [u nested-u] u32 \
              (let [w (borrow-mut (field (field u p) a)), r (borrow (field (field u q) b))] \
                (set! (deref w) 1) (deref r)))"
        ),
        "L003",
    );
    accepted(&format!(
        "{union_decl}(defn f [w wrap-u] u32 \
          (let [wu (borrow-mut (field (field w u) a)), ro (borrow (field w other))] \
            (set! (deref wu) 1) (deref ro)))"
    ));

    rejected(
        "(defn f [] u32 \
          (let [^:mut a (the (atom u32) 0), \
                w (borrow-mut a), \
                r (borrow a)] \
            (reset! w 1) (deref (deref r))))",
        "L003",
    );
    rejected(
        "(defn f [] u32 \
          (let [^:mut a (the (atom u32) 0), \
                r (borrow a)] \
            (reset! a 1) (deref (deref r))))",
        "L003",
    );

    rejected(
        "(defn f [] u32 \
          (let [^:mut v (the (volatile u32) 0), \
                w (borrow-mut v), \
                r (borrow v)] \
            (vreset! w 1) (deref (deref r))))",
        "L003",
    );
    rejected(
        "(defn f [] u32 \
          (let [^:mut v (the (volatile u32) 0), \
                r (borrow v)] \
            (vreset! v 1) (deref (deref r))))",
        "L003",
    );
    rejected(
        "(record mmio [ctrl (volatile u32), status (volatile u32)])\n\
         (defn f [] u32 \
          (let [^:mut d (the mmio (make mmio {:ctrl 0, :status 0})), \
                w (borrow-mut (field d ctrl)), \
                r (borrow d)] \
            (vreset! w 1) (deref (field (deref r) status))))",
        "L003",
    );
}
