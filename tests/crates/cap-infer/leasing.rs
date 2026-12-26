// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::*;

fn out(label: &str, forms: &str) -> String {
    let r = infer(label, &module(forms), &[]);
    r.output
}

#[test]
fn a_proven_pointer_parameter_becomes_a_lease() {
    let o = out(
        "lease-write",
        "(defn inc [p (ptr i32) {:counted-by 1}] unit (set! (deref p) (add.wrap (deref p) 1)))\n\
         (defn get [p (ptr i32) {:counted-by 1}] i32 (deref p))\n\
         (defn f [] i32 (let [^:mut x (the i32 1)] (inc (addr-of x)) (get (addr-of x))))\n",
    );
    assert!(o.contains("[p (lease write i32) {:counted-by 1}]"), "{o}");
    assert!(o.contains("[p (lease read i32) {:counted-by 1}]"), "{o}");
    assert!(o.contains("(inc (borrow-mut x))"), "{o}");
    assert!(o.contains("(get (borrow x))"), "{o}");
}

#[test]
fn unsure_parameters_stay_raw() {
    for (label, forms) in [
        (
            "raw-nil",
            "(defn g [p (ptr i32)] bool (eq p nil))\n(defn f [] bool (let [^:mut x (the i32 1)] (g (addr-of x))))\n",
        ),
        (
            "raw-on",
            "(defn h [p (ptr i32)] i32 (deref p))\n(defn g [p (ptr i32)] i32 (h p))\n",
        ),
        (
            "raw-var",
            "(defn g [p (ptr i32)] i32 (deref p))\n(defn f [q (ptr i32)] i32 (g q))\n",
        ),
        (
            "raw-alias",
            "(defn g [p (ptr i32), q (ptr i32)] unit (set! (deref p) (deref q)))\n\
             (defn f [] unit (let [^:mut x (the i32 1)] (g (addr-of x) (addr-of x))))\n",
        ),
        (
            "raw-taken",
            "(defn g [p (ptr i32)] i32 (deref p))\n(defalias g2 g)\n",
        ),
    ] {
        let o = out(label, forms);
        assert!(!o.contains("(lease "), "{label}: {o}");
        assert!(!o.contains("(borrow"), "{label}: {o}");
    }
}

#[test]
fn an_element_of_a_member_array_is_leased_from_this() {
    let o = out(
        "member-array",
        "(record V [a (array i32 4)])\n\
         (defn at [this (ptr V) {:counted-by 1}, i i32] (lease write i32)\n\
           (return (borrow-mut (index (field (deref this) a) (and i 3)))))\n\
         (defn get [this (ptr V) {:counted-by 1}, i u64] (lease read i32)\n\
           (if (eq (if (lt i 4) 1 0) 0) (trap))\n\
           (return (borrow (index (field (deref this) a) i))))\n\
         (defn sum [v (lease read V)] i32\n\
           (return (add.wrap (deref (get (addr-of (deref v)) 0)) (deref (get (addr-of (deref v)) 1)))))\n\
         (defn f [] i32 (let [^:mut v (the V (uninit V))]\n\
           (let [t (addr-of (deref (at (addr-of v) 1)))] (set! (deref t) 2))\n\
           (return (add.wrap (sum (borrow v)) (deref (at (addr-of v) 1))))))\n",
    );
    assert!(
        o.contains("[this (lease write V) {:counted-by 1}, i i32] (lease write i32 :from this)"),
        "{o}"
    );
    assert!(
        o.contains("[this (lease read V) {:counted-by 1}, i u64] (lease read i32 :from this)"),
        "{o}"
    );
    assert!(o.contains("(get (borrow (deref v)) 0)"), "{o}");
    assert!(o.contains("(at (borrow-mut v) 1)"), "{o}");
    assert!(!o.contains("error["), "{o}");
}

#[test]
fn leases_through_members_and_their_limits() {
    let o = out(
        "member-pointer",
        "(record Vec [b (ptr i32) {:owned true, :counted-by n}, n u64])\n\
         (defn at [this (ptr Vec) {:counted-by 1}, i u64] (lease write i32)\n\
           (if (ge i (field (deref this) n)) (trap))\n\
           (return (borrow-mut (index (field (deref this) b) i))))\n\
         (defn f [v (lease write Vec)] i32\n\
           (let [t (addr-of (deref (at (addr-of (deref v)) 0)))] (return (deref t))))\n",
    );
    assert!(o.contains("(lease write i32 :from this)"), "{o}");
    assert!(o.contains("(at (borrow-mut (deref v)) 0)"), "{o}");
    let o = out(
        "member-unchecked",
        "(record V [a (array i32 4)])\n\
         (defn at [this (ptr V) {:counted-by 1}, i u64] (lease write i32)\n\
           (return (borrow-mut (index (field (deref this) a) i))))\n",
    );
    assert!(!o.contains(":from this"), "{o}");
    let o = out(
        "through-read",
        "(record V [a (array i32 4)])\n\
         (defn at [this (ptr V) {:counted-by 1}] (lease write i32)\n\
           (return (borrow-mut (index (field (deref this) a) 0))))\n\
         (defn f [v (lease read V)] i32 (return (deref (at (addr-of (deref v))))))\n",
    );
    assert!(!o.contains("(borrow-mut (deref v))"), "{o}");
}

#[test]
fn unread_initializes_and_from_in_the_output_and_signatures() {
    let dir = crate::scratch_dir("lease-keys");
    let sig = dir.join("s.sig");
    let sig = sig.to_str().unwrap();
    let r = crate::infer_in(
        &dir,
        "k.lisp",
        &module(
            "(record S {:repr :c} [a i32, b i32])\n\
             (defn size [this (ptr S) {:counted-by 1}] i32 (return 4))\n\
             (defn sz [this (ptr S), q (ptr S) {}] i32 (return 4))\n\
             (defn ctor [this (ptr S) {:initializes true, :counted-by 1}] unit \
               (set! (field (deref this) a) 1) (set! (field (deref this) b) 2))\n\
             (defn init [p (ptr i32) {:counted-by 1}] unit (set! (deref p) 1))\n\
             (defn at [this (ptr S) {:counted-by 1}] (lease write i32) \
               (return (borrow-mut (field (deref this) b))))\n\
             (defn h [] i32 (let [^:mut s (the S (uninit S))] (ctor (addr-of s)) \
               (return (add.wrap (size (addr-of s)) (deref (at (addr-of s)))))))\n",
        ),
        &["--emit-signatures", sig],
    );
    let o = &r.output;
    assert!(
        o.contains("[this (ptr S) {:unread true, :counted-by 1}] i32"),
        "{o}"
    );
    assert!(
        o.contains("[this (ptr S) {:unread true}, q (ptr S) {:unread true}] i32"),
        "{o}"
    );
    assert!(
        o.contains("[this (lease write S) {:initializes true, :counted-by 1}] unit"),
        "{o}"
    );
    assert!(o.contains("(ctor (borrow-mut s))"), "{o}");
    let s = &r.signatures;
    assert!(
        s.contains("[this (ptr S) {:unread true, :counted-by 1}] i32)"),
        "{s}"
    );
    assert!(
        s.contains("[this (ptr S) {:unread true}, q (ptr S) {:unread true}] i32)"),
        "{s}"
    );
    assert!(
        s.contains("[p (lease write i32) {:initializes true, :counted-by 1}] unit)"),
        "{s}"
    );
    assert!(s.contains("(lease write i32 :from this))"), "{s}");
}
