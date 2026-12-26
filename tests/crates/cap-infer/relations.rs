// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_infer::relations::{DIMS, Lin, Relations};

struct Random(u64);

impl Random {
    fn next(&mut self) -> i64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as i64
    }
    fn small(&mut self, k: i64) -> i64 {
        self.next() % (2 * k + 1) - k
    }
}

const R: i64 = 6;

fn value(l: &Lin, p: &[i64; 3]) -> i64 {
    l.c + l.a[0] * p[0] + l.a[1] * p[1] + l.a[2] * p[2]
}

fn random_lin(r: &mut Random) -> Lin {
    let mut l = Lin::constant(r.small(9));
    for d in 0..3 {
        let k = r.next() % 3;
        l.a[d] = if k == 0 { 0 } else { r.small(8) };
    }
    l
}

fn points(rows: &[(Lin, bool)]) -> Vec<[i64; 3]> {
    let mut out = Vec::new();
    for x in -R..=R {
        for y in -R..=R {
            for z in -R..=R {
                let p = [x, y, z];
                if rows.iter().all(|(l, eq)| {
                    if *eq {
                        value(l, &p) == 0
                    } else {
                        value(l, &p) >= 0
                    }
                }) {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn holds(s: &Relations, p: &[i64; 3]) -> bool {
    let at = |a: &[i8; DIMS], c: i32| c as i64 + (0..3).map(|d| a[d] as i64 * p[d]).sum::<i64>();
    (0..s.eq_count).all(|i| at(&s.eq[i].a, s.eq[i].c) == 0)
        && (0..s.ge_count).all(|i| at(&s.ge[i].a, s.ge[i].c) >= 0)
}

fn system(r: &mut Random) -> (Relations, Vec<(Lin, bool)>, bool) {
    let mut s = Relations::new();
    let mut rows = Vec::new();
    let mut feasible = true;
    for d in 0..3 {
        let lo = Lin::dim(d).add_constant(R).unwrap();
        let hi = Lin::dim(d).scale(-1).unwrap().add_constant(R).unwrap();
        feasible &= s.assume_ge(&lo) && s.assume_ge(&hi);
        rows.push((lo, false));
        rows.push((hi, false));
    }
    for _ in 0..(r.next() % 4) {
        let l = random_lin(r);
        let eq = r.next() % 4 == 0;
        feasible &= if eq { s.assume_eq(&l) } else { s.assume_ge(&l) };
        rows.push((l, eq));
    }
    (s, rows, feasible)
}

#[test]
fn the_domain_keeps_every_point() {
    let mut r = Random(12);
    for round in 0..400 {
        let (a, ra, fa) = system(&mut r);
        let (b, rb, fb) = system(&mut r);
        let pa = points(&ra);
        let pb = points(&rb);
        assert!(fa || pa.is_empty(), "round {round}: a point left out");
        assert!(fb || pb.is_empty(), "round {round}");
        if pa.is_empty() || pb.is_empty() {
            continue;
        }
        for p in &pa {
            assert!(holds(&a, p), "round {round}: {p:?} excluded");
        }
        let l = random_lin(&mut r);
        if a.entails_ge(&l, &[]) {
            assert!(
                pa.iter().all(|p| value(&l, p) >= 0),
                "round {round}: entails wrongly"
            );
        }
        if a.entails_eq(&l, &[]) {
            assert!(
                pa.iter().all(|p| value(&l, p) == 0),
                "round {round}: entails = wrongly"
            );
        }
        let (lo, hi) = a.bounds(&l, &[]);
        for p in &pa {
            let v = value(&l, p);
            assert!(
                lo.is_none_or(|x| x <= v) && hi.is_none_or(|x| v <= x),
                "round {round}: bounds {lo:?} {hi:?} v={v} p={p:?} l={:?} {:?} rows={:?}",
                l.a,
                l.c,
                ra.iter().map(|(l, e)| (l.a, l.c, *e)).collect::<Vec<_>>()
            );
        }
        let j = a.join(&b);
        let w = a.widen(&b);
        for p in pa.iter().chain(pb.iter()) {
            assert!(holds(&j, p), "round {round}: join excludes {p:?}");
            assert!(holds(&w, p), "round {round}: widen excludes {p:?}");
        }
        let x = (r.next() % 3) as usize;
        let mut s = a;
        s.assign(x, &l);
        for p in &pa {
            let mut q = *p;
            q[x] = value(&l, p);
            assert!(holds(&s, &q), "round {round}: assign excludes {q:?}");
        }
        let mut f = a;
        f.forget(x);
        for p in &pa {
            for v in -20..=20 {
                let mut q = *p;
                q[x] = v;
                assert!(holds(&f, &q), "round {round}: forget excludes {q:?}");
            }
        }
    }
}

#[test]
fn joins_keep_strided_equalities() {
    let (len, count, n) = (0, 1, 2);
    let mut a = Relations::new();
    assert!(
        a.assume_eq(
            &Lin::dim(len)
                .minus(&Lin::dim(count))
                .unwrap()
                .add_constant(1)
                .unwrap()
        )
    );
    assert!(
        a.assume_eq(
            &Lin::dim(count)
                .minus(&Lin::dim(n).scale(8).unwrap())
                .unwrap()
        )
    );
    assert!(a.assume_ge(&Lin::dim(count).add_constant(-1).unwrap()));
    let mut b = Relations::new();
    assert!(b.assume_eq(&Lin::dim(len).minus(&Lin::dim(count)).unwrap()));
    assert!(
        b.assume_eq(
            &Lin::dim(count)
                .minus(&Lin::dim(n).scale(8).unwrap())
                .unwrap()
                .add_constant(1)
                .unwrap()
        )
    );
    assert!(b.assume_ge(&Lin::dim(count).add_constant(-1).unwrap()));
    let j = a.join(&b);
    let want = Lin::dim(len)
        .minus(&Lin::dim(n).scale(8).unwrap())
        .unwrap()
        .add_constant(1)
        .unwrap();
    assert!(j.entails_eq(&want, &[]));
    assert!(j.entails_ge(&Lin::dim(n).add_constant(-1).unwrap(), &[]));
    assert!(
        !j.entails_eq(
            &Lin::dim(count)
                .minus(&Lin::dim(n).scale(8).unwrap())
                .unwrap(),
            &[]
        )
    );
}

#[test]
fn the_relations_stay_small() {
    let r = std::mem::size_of::<Relations>();
    let s = std::mem::size_of::<cap_infer::state::State>();
    let f = std::mem::size_of::<cap_infer::function::Function>();
    println!("relations {r} state {s} function {f}");
    assert!(r <= 700, "relations {r}");
}

fn duff(guard: &str, copies: &dyn Fn(usize) -> usize) -> String {
    let copy = "(begin (set! (deref to) (deref from)) \
                (set! to (addr-of (index to (the isize 1)))) \
                (set! from (addr-of (index from (the isize 1)))))";
    let mut labels = String::new();
    for c in 1..=8 {
        labels.push_str(&format!("sw.1.c{c}\n"));
        if c == 1 {
            labels.push_str("loop.2.top\n");
        }
        for _ in 0..copies(c) {
            labels.push_str(copy);
            labels.push('\n');
        }
    }
    format!(
        "(defn duff [to (ptr u8) {{:counted-by count}}, from (ptr u8) {{:counted-by count}}, count i32] unit\n\
         (let [^:mut to to]\n(let [^:mut from from]\n(let [^:mut n (the i32 (uninit i32))]\n(tagbody\n\
         {guard}\n\
         (set! n (div.trap (add.trap count (the i32 7)) (the i32 8)))\n\
         (switch (rem.trap count (the i32 8))\n\
         (case 0 (go sw.1.c1)) (case 7 (go sw.1.c2)) (case 6 (go sw.1.c3)) (case 5 (go sw.1.c4))\n\
         (case 4 (go sw.1.c5)) (case 3 (go sw.1.c6)) (case 2 (go sw.1.c7)) (case 1 (go sw.1.c8))\n\
         (default (go sw.1.end)))\n\
         {labels}\
         loop.3.next\n\
         (if (gt (begin (set! n (sub.trap n (the i32 1))) n) (the i32 0)) (go loop.2.top))\n\
         loop.4.end\nsw.1.end)))))\n"
    )
}

fn spatial(label: &str, source: &str) -> (String, String) {
    let dir = crate::scratch_dir(label);
    let sig = dir.join("f.sig");
    let r = crate::infer_in(
        &dir,
        "f.lisp",
        &crate::module(source),
        &[
            "--strict-safety",
            "--emit-signatures",
            sig.to_str().unwrap(),
        ],
    );
    assert!(!r.report.contains(":code R0"), "{}", r.report);
    (r.report, r.signatures)
}

#[test]
fn duff_is_proven_when_the_count_is_checked() {
    let one = |_: usize| 1;
    let (report, sigs) = spatial(
        "r-duff",
        &duff("(if (le count (the i32 0)) (return))", &one),
    );
    assert!(!report.contains(":code X0"), "{report}");
    assert!(
        sigs.contains(":reads [from (count count)], :writes [to (count count)]"),
        "{sigs}"
    );
    let (report, _) = spatial(
        "r-duff-lt1",
        &duff("(if (lt count (the i32 1)) (return))", &one),
    );
    assert!(!report.contains(":code X0"), "{report}");
}

#[test]
fn duff_stays_unproven_when_it_can_overrun() {
    let one = |_: usize| 1;
    let nine = |c: usize| if c == 4 { 2 } else { 1 };
    for (label, guard, copies) in [
        ("r-duff-none", "", &one as &dyn Fn(usize) -> usize),
        ("r-duff-lt0", "(if (lt count (the i32 0)) (return))", &one),
        ("r-duff-eq0", "(if (eq count (the i32 0)) (return))", &one),
        ("r-duff-nine", "(if (le count (the i32 0)) (return))", &nine),
    ] {
        let (report, sigs) = spatial(label, &duff(guard, copies));
        assert!(report.contains(":code X004"), "{label}: {report}");
        assert!(!report.contains(":code X001"), "{label}: {report}");
        assert!(!report.contains(":code X002"), "{label}: {report}");
        assert!(!sigs.contains("(extern duff "), "{label}: {sigs}");
    }
}

#[test]
fn duff_with_seven_copies_does_not_fill() {
    let seven = |c: usize| if c == 8 { 0 } else { 1 };
    let (report, sigs) = spatial(
        "r-duff-seven",
        &duff("(if (le count (the i32 0)) (return))", &seven),
    );
    assert!(!report.contains(":code X0"), "{report}");
    assert!(!sigs.contains(":writes [to"), "{sigs}");
}

#[test]
fn an_index_under_a_relation_is_proven() {
    let sort = |start: i64, offset: i64| {
        format!(
            "(defn run [] i64\n\
             (let [^:mut xs (the (array i64 6) (make (array i64 6) (the i64 5) (the i64 1) (the i64 9) (the i64 3) (the i64 7) (the i64 2)))]\n\
             (let [^:mut i (the i32 {start})] (while (lt i (the i32 6))\n\
             (let [^:mut j (the i32 0)] (while (lt (add.trap j (the i32 1)) (sub.trap (the i32 6) i))\n\
             (set! (index xs (add.trap j (the i32 {offset}))) (index xs j))\n\
             (set! j (add.trap j (the i32 1)))))\n\
             (set! i (add.trap i (the i32 1)))))\n\
             (index xs (the i32 0))))\n"
        )
    };
    let (report, _) = spatial("r-sort", &sort(0, 1));
    assert!(!report.contains(":code X0"), "{report}");
    for (label, start, offset) in [("r-sort-from-1", -1, 1), ("r-sort-two", 0, 2)] {
        let (report, _) = spatial(label, &sort(start, offset));
        assert!(report.contains(":code X004"), "{label}: {report}");
        assert!(!report.contains(":code X002"), "{label}: {report}");
    }
}

#[test]
fn a_condition_with_effects_is_not_misread() {
    let (report, _) = spatial(
        "r-begin",
        "(defn g [p (ptr u8) {:counted-by 4}, j i32] u8\n\
         (let [^:mut i j]\n\
         (if (lt (add.trap i (the i32 0)) (begin (set! i (add.trap i (the i32 1))) i))\n\
         (index p (the i32 9)) (the u8 0))))\n",
    );
    assert!(report.contains(":code X002"), "{report}");
}
