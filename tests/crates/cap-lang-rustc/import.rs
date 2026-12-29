// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{here, rustc, scratch_dir, write};
use std::path::Path;

const CONSTRUCTS: [&str; 6] = [
    "structs",
    "enums",
    "methods",
    "lifetimes",
    "options",
    "unsafety",
];

fn import(path: &Path, extra: &[&str]) -> String {
    let dir = path.parent().unwrap();
    let name = path.file_name().unwrap().to_str().unwrap();
    let mut args = vec!["import", name];
    args.extend_from_slice(extra);
    let r = rustc(dir, &args, "");
    assert_eq!(r.status, 0, "import of {name} failed:\n{}", r.stderr);
    r.stdout
}

#[test]
fn each_construct_gives_its_import_golden() {
    let folder = here().join("data/import");
    for name in CONSTRUCTS {
        let out = import(&folder.join(format!("{name}.rs")), &[]);
        let golden = folder.join(format!("{name}.lisp"));
        let want = std::fs::read_to_string(&golden).unwrap();
        assert_eq!(out, want, "{name}.rs no longer gives {}", golden.display());
    }
}

#[test]
fn every_let_and_scrutinee_is_typed() {
    let dir = scratch_dir("typed");
    let path = write(
        &dir,
        "typed.rs",
        "fn f(a: u8) -> u8 { let n = 2; let m = a; n + m }\n\
         fn g() -> u16 { let mut k = 0; k = k + 1; k }\n\
         fn h() -> i32 { let z = 4; let _ = z; 0 }\n",
    );
    let out = import(Path::new(&path), &[]);
    assert!(out.contains("(let [n (the u8 2)]"), "{out}");
    assert!(out.contains("(let [m (the u8 a)]"), "{out}");
    assert!(out.contains("(let [^:mut k (the u16 0)]"), "{out}");
    assert!(out.contains("(let [z (the i32 4)]"), "{out}");
}

#[test]
fn match_on_a_variant_is_a_switch_on_its_tag() {
    let out = import(&here().join("data/import/enums.rs"), &[]);
    assert!(out.contains("(switch (tag s)"), "{out}");
    assert!(out.contains("(case :Circle"), "{out}");
    assert!(out.contains("(field s Rect.w)"), "{out}");
    assert!(out.contains("(if (if (eq (tag (deref s)) :Rect)"), "{out}");
    assert!(out.contains("(switch k"), "{out}");
}

#[test]
fn question_mark_returns_the_failure() {
    let out = import(&here().join("data/import/options.rs"), &[]);
    assert!(out.contains("(let [h (the u32 (? (half x)))]"), "{out}");
    assert!(
        out.contains("(if-some [_v1 (find xs x)] _v1 (return (make (option u32))))"),
        "{out}"
    );
}

#[test]
fn variants_results_and_slices_take_the_core_shapes() {
    let out = import(&here().join("data/import/enums.rs"), &[]);
    assert!(out.contains("(make Shape [:Empty])"), "{out}");
    assert!(out.contains("(make Shape [:Circle {:0 r}])"), "{out}");
    let out = import(&here().join("data/import/options.rs"), &[]);
    assert!(
        out.contains("(make (result u32 u32) [:ok (div.trap x 2)])"),
        "{out}"
    );
    assert!(out.contains("(the (slice u32) (subslice xs i))"), "{out}");
    let out = import(&here().join("data/import/lifetimes.rs"), &[]);
    assert!(out.contains("(subslice (field self bytes_) 0 1)"), "{out}");
    let dir = scratch_dir("payload");
    let path = write(
        &dir,
        "payload.rs",
        "fn half(x: u32) -> Result<u32, u32> { if x % 2 == 0 { Ok(x / 2) } else { Err(x) } }\n\
         fn f(x: u32) -> u32 { match half(x) { Ok(v) => v, Err(e) => e + 1 } }\n",
    );
    let out = import(Path::new(&path), &[]);
    assert!(out.contains("(eq (tag _m1) :ok)"), "{out}");
    assert!(out.contains("(field _m1 ok.0)"), "{out}");
    assert!(out.contains("(field _m1 err.0)"), "{out}");
    let path = write(
        &dir,
        "within.rs",
        "pub fn f(t: &mut [u8; 8], n: usize) { t.copy_within(1..n, 0); t.copy_within(0..=2, 4); }\n",
    );
    let out = import(Path::new(&path), &[]);
    assert!(
        out.contains("(rust/slice.copy_within (subslice t 0) 1 n 0)"),
        "{out}"
    );
    assert!(
        out.contains("(rust/slice.copy_within (subslice t 0) 0 (add.trap 2 1) 4)"),
        "{out}"
    );
    let path = write(
        &dir,
        "err.rs",
        "fn half(x: u32) -> Result<u32, u16> { if x == 0 { Ok(x) } else { Err(1) } }\n\
         pub fn f(x: u32) -> Option<u16> { half(x).err() }\n",
    );
    let err = import(Path::new(&path), &[]);
    assert!(
        err.contains(
            "(if (eq (tag _r1) :err) (make (option u16) (field _r1 err.0)) (make (option u16)))"
        ),
        "{err}"
    );
    let path = write(
        &dir,
        "unwrap.rs",
        "fn half(x: u32) -> Result<u32, u16> { if x == 0 { Ok(x) } else { Err(1) } }\n\
         pub fn f(x: u32) -> u32 { half(x).unwrap_or(7) }\n",
    );
    let unwrap = import(Path::new(&path), &[]);
    assert!(
        unwrap.contains("(if (eq (tag _r1) :ok) (field _r1 ok.0) 7)"),
        "{unwrap}"
    );
    assert!(
        out.contains("(declare rust/slice.copy_within [self (slice-mut u8), start usize, end usize, dest usize] unit)\n"),
        "{out}"
    );
    let out = import(&here().join("data/import/options.rs"), &[]);
    assert!(out.contains("(rust/slice.u32.first tail)"), "{out}");
    assert_eq!(out.matches("(declare rust/").count(), 1, "{out}");
    let out = import(&here().join("data/import/enums.rs"), &[]);
    assert!(out.contains("(default (trap))"), "{out}");
}

pub fn interface_forms(lisp: &str) -> String {
    const HEADS: [&str; 9] = [
        "(def ",
        "(ns ",
        "(declare ",
        "(extern ",
        "(union ",
        "(record ",
        "(variant ",
        "(enum ",
        "(deftype ",
    ];
    let mut out = String::new();
    let mut keep = false;
    for line in lisp.lines() {
        if line.starts_with('(') {
            keep = HEADS.iter().any(|h| line.starts_with(h)) && !line.starts_with("(declare rust/");
        }
        if keep {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

pub fn interface_matches(got: &str, lisp: &str) -> Result<(), String> {
    let declarations: String = got
        .lines()
        .filter(|l| !l.starts_with("(import "))
        .map(|l| format!("{l}\n"))
        .collect();
    if declarations != interface_forms(lisp) {
        return Err(format!("declarations differ:\n{got}"));
    }
    let mut after = false;
    for line in got.lines() {
        if !line.starts_with("(import ") {
            if after {
                return Err(format!("an import before a declaration:\n{got}"));
            }
            continue;
        }
        after = true;
        let (path, names) = line.split_once(" [").ok_or(line.to_string())?;
        let names = names.trim_end_matches("])");
        let found = lisp
            .lines()
            .filter(|l| l.starts_with(&format!("{path} [")))
            .any(|source| {
                let all: Vec<&str> = source
                    .split_once(" [")
                    .unwrap()
                    .1
                    .trim_end_matches("])")
                    .split(' ')
                    .collect();
                names.split(' ').all(|n| all.contains(&n))
            });
        if !found {
            return Err(format!("{line}: not one of the file's imports"));
        }
    }
    Ok(())
}

#[test]
fn interface_out_writes_the_module_s_declarations() {
    let folder = here().join("data/import");
    let work = scratch_dir("interface");
    for name in CONSTRUCTS {
        let face = work.join(format!("{name}.cpi"));
        let out = import(
            &folder.join(format!("{name}.rs")),
            &["--interface-out", face.to_str().unwrap()],
        );
        let golden = std::fs::read_to_string(folder.join(format!("{name}.lisp"))).unwrap();
        assert_eq!(out, golden, "{name}: --interface-out changed the output");
        let got = std::fs::read_to_string(&face).unwrap();
        interface_matches(&got, &golden).unwrap();
        assert!(got.starts_with(&format!("(ns {name} ")), "{got}");
        assert!(!got.contains("(defn") && !got.contains("(loc "), "{got}");
    }
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn elided_lifetimes_name_their_parameter() {
    let out = import(&here().join("data/import/lifetimes.rs"), &[]);
    assert!(out.contains("(lease read u8 :from bytes_)"), "{out}");
    assert!(
        out.contains("(declare View.all [self (lease read View)] (slice u8 :from self))"),
        "{out}"
    );
    assert!(out.contains("(field self bytes_))"), "{out}");
    assert!(
        out.contains("[a (slice u8 :region a), b (slice u8 :region a)] (slice u8 :region a)\n"),
        "{out}"
    );
    let dir = scratch_dir("region");
    let path = write(
        &dir,
        "holder.rs",
        "pub struct H<'a> { x: &'a u32 }\nimpl<'a> H<'a> { pub fn get(&self) -> &'a u32 { self.x } }\n",
    );
    let out = import(Path::new(&path), &[]);
    assert!(
        out.contains("[self (lease read H)] (lease read u32 :from self))"),
        "{out}"
    );
}

#[test]
fn a_crate_file_is_named_by_its_module_path() {
    let dir = scratch_dir("module-path");
    let src = dir.join("my-crate/src/a");
    std::fs::create_dir_all(&src).unwrap();
    let path = src.join("b.rs");
    std::fs::write(
        &path,
        "use super::c::T;\nuse crate::d::U;\nuse self::inner::V;\nuse core::mem;\npub fn f() -> u32 { 1 }\n",
    )
    .unwrap();
    let r = rustc(&dir, &["import", path.to_str().unwrap()], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = r.stdout;
    assert!(out.starts_with("(ns my_crate.a.b "), "{out}");
    assert!(out.contains("(import my_crate.a.c [T])\n"), "{out}");
    assert!(out.contains("(import my_crate.d [U])\n"), "{out}");
    assert!(out.contains("(import my_crate.a.b.inner [V])\n"), "{out}");
    assert!(out.contains("(import core [mem])\n"), "{out}");
    let lisp = dir.join("b.lisp");
    std::fs::write(&lisp, &out).unwrap();
    let back = dir.join("b_back.rs");
    let r = rustc(
        &dir,
        &[
            "export",
            lisp.to_str().unwrap(),
            "-o",
            back.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let rust = std::fs::read_to_string(&back).unwrap();
    assert!(rust.contains("use crate::a::c::{T};"), "{rust}");
    assert!(rust.contains("use crate::d::{U};"), "{rust}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_import_is_written_as_listed() {
    let dir = scratch_dir("listing");
    write(
        &dir,
        "other.lisp",
        "(ns other)\n(record Gauge [level u16, unit Unit2])\n(declare read_gauge [g (lease read Gauge)] Reading)\n(record Reading [v u16])\n",
    );
    write(&dir, "third.lisp", "(ns third)\n(record Unit2 [x u8])\n");
    let path = write(
        &dir,
        "user.rs",
        "use crate::other::read_gauge;\npub fn f() -> u32 { 1 }\n",
    );
    let out = import(
        Path::new(&path),
        &["--contracts", "other.lisp", "--contracts", "third.lisp"],
    );
    assert!(out.contains("(import crate.other [read_gauge])\n"), "{out}");
    assert!(!out.contains("(import third"), "{out}");
    let out = import(&here().join("data/import/unsafety.rs"), &[]);
    assert!(
        out.contains("(def ^{:private true} MAGIC (array u8 3) (include-bytes \"bytes.bin\"))"),
        "{out}"
    );
    assert!(out.contains("(index (borrow MAGIC) "), "{out}");
    let out = import(Path::new(&path), &[]);
    assert!(out.contains("(import crate.other [read_gauge])\n"), "{out}");
}

#[test]
fn contracts_give_other_files_items_their_types() {
    let dir = scratch_dir("contracts");
    write(
        &dir,
        "other.lisp",
        "(record Gauge [level u16])\n(declare Gauge.read [self (lease read Gauge)] u16)\n",
    );
    let path = write(
        &dir,
        "user.rs",
        "fn f(g: &Gauge) -> u16 { let v = g.read(); v }\n",
    );
    let without = import(Path::new(&path), &[]);
    assert!(without.contains("(let [v (Gauge.read g)]"), "{without}");
    let with = import(Path::new(&path), &["--contracts", "other.lisp"]);
    assert!(with.contains("(let [v (the u16 (Gauge.read g))]"), "{with}");
    let r = rustc(
        &dir,
        &["import", "user.rs", "--contracts", "missing.lisp"],
        "",
    );
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("C006"), "{}", r.stderr);
}

fn calls(text: &str, prefix: &str) -> Vec<(String, usize)> {
    let mut found: Vec<(String, usize)> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(prefix) {
        let after = &rest[at + prefix.len()..];
        let end = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(after.len());
        let name = after[..end].to_string();
        if after[end..].starts_with(['(', ' ']) {
            match found.iter_mut().find(|(n, _)| *n == name) {
                Some(entry) => entry.1 += 1,
                None => found.push((name, 1)),
            }
        }
        rest = &after[end..];
    }
    found.sort();
    found
}

#[test]
fn every_system_call_reaches_its_contract() {
    let root = here().join("../../../crates/cap-common/src");
    let mut rust = String::new();
    let mut lisp = String::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs")
                && !path.ends_with("system/system.rs")
                && !path.ends_with("system/pool.rs")
                && !path.ends_with("system/region.rs")
            {
                rust.push_str(&std::fs::read_to_string(&path).unwrap());
                lisp.push_str(&import(&path, &[]));
            }
        }
    }
    let wanted = calls(&rust, "system.");
    assert!(!wanted.is_empty());
    assert_eq!(calls(&lisp, "(rust/System."), wanted);
    let table =
        std::fs::read_to_string(here().join("../../../tables/contracts/system.lisp")).unwrap();
    for (name, _) in &wanted {
        let head = format!("(extern rust/System.{name} {{");
        assert!(table.contains(&head), "no contract for System.{name}");
        assert!(
            table
                .lines()
                .any(|l| l.starts_with(&head) && l.contains(":retains"))
        );
    }
}

#[test]
fn arrays_destructure_and_bound_alternatives_split() {
    let dir = scratch_dir("split");
    let path = write(
        &dir,
        "split.rs",
        "pub enum E { A(u8), B(u8), C }\n\
         fn f(e: E) -> u8 { match e { E::A(t) | E::B(t) => t, E::C => 0 } }\n\
         fn g(n: [u32; 3]) -> u32 { let [a, _, c] = n; a + c }\n",
    );
    let out = import(Path::new(&path), &[]);
    assert!(
        out.contains("(case :A\n      (let [t (the u8 (field e A.0))]"),
        "{out}"
    );
    assert!(
        out.contains("(case :B\n      (let [t (the u8 (field e B.0))]"),
        "{out}"
    );
    assert!(
        out.contains("a (the u32 (index _p1 0)), c (the u32 (index _p1 2))"),
        "{out}"
    );
}

#[test]
fn a_case_of_another_files_variant_is_tested_by_tag() {
    let dir = scratch_dir("foreign-case");
    let path = write(
        &dir,
        "u.rs",
        "use crate::e::Error;\nfn f(e: Error) -> u8 { match e { Error::Limit(t) => t, _ => 2 } }\n",
    );
    let out = import(Path::new(&path), &[]);
    assert!(out.contains("(if (eq (tag e) :Limit)"), "{out}");
    assert!(out.contains("(field e Limit.0)"), "{out}");
}

#[test]
fn an_interface_lists_the_imports_its_declarations_use() {
    let dir = scratch_dir("interface-imports");
    let path = write(
        &dir,
        "m.rs",
        "use crate::a::{Kind as AKind, Other};\nuse crate::b::unused;\npub use crate::c::helper;\n\
         pub fn f(k: AKind) -> u32 { unused(); 1 }\n",
    );
    let face = dir.join("m.cpi");
    let out = import(
        Path::new(&path),
        &["--interface-out", face.to_str().unwrap()],
    );
    assert!(out.contains("(import crate.c [helper])\n"), "{out}");
    let got = std::fs::read_to_string(&face).unwrap();
    assert!(
        got.ends_with("(import crate.a [Kind :as AKind])\n(import crate.c [helper])\n"),
        "{got}"
    );
    assert!(!got.contains("unused") && !got.contains("Other"), "{got}");
    interface_matches(&got, &out).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn names_strings_and_arrays_are_written_as_cap_lisp_takes_them() {
    let dir = scratch_dir("cap-forms");
    let path = write(
        &dir,
        "m.rs",
        "use std::ptr::copy;\n\
         fn count(index: u32) -> u32 { index + 1 }\n\
         fn sum(xs: &[u32]) -> u32 { xs[0] }\n\
         fn put(xs: &mut [u32]) { xs[0] = 1; }\n\
         fn length(s: &str) -> usize { s.len() }\n\
         pub fn g(p: &[u32; 2]) -> u32 {\n\
             let mut a = [1u32, 2, 3];\n\
             put(&mut a);\n\
             put(&mut a[1..]);\n\
             count(sum(&a) + sum(p) + sum(&a[1..])) + length(\"abc\") as u32\n\
         }\n",
    );
    let out = import(Path::new(&path), &[]);
    assert!(
        out.contains("(defn count_ {:private true} [index_ u32] u32"),
        "{out}"
    );
    assert!(out.contains("(count_ "), "{out}");
    assert!(out.contains("(import std.ptr [copy])"), "{out}");
    assert!(out.contains("[s str]"), "{out}");
    assert!(out.contains("(length \"abc\")"), "{out}");
    assert!(out.contains("(put (subslice (borrow-mut a) 0))"), "{out}");
    assert!(out.contains("(put (subslice (borrow-mut a) 1))"), "{out}");
    assert!(out.contains("(sum (subslice a 0))"), "{out}");
    assert!(out.contains("(sum (subslice p 0))"), "{out}");
    assert!(out.contains("(sum (subslice a 1))"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn methods_byte_equality_and_crate_paths_are_written_as_cap_lisp_takes_them() {
    let dir = scratch_dir("cap-methods");
    let src = dir.join("my-crate/src/a");
    std::fs::create_dir_all(&src).unwrap();
    let path = write(
        &src,
        "m.rs",
        "pub struct W { n: u32 }\n\
         impl W { pub fn count(&self) -> u32 { self.n } }\n\
         pub fn count(w: &W, t: crate::b::T) -> u32 { w.count() }\n\
         pub fn same(s: &[u8], t: &str) -> bool { s == b\"ab\" && s != t.as_bytes() }\n\
         pub fn digits(out: &mut [u8; 4]) -> usize {\n\
             let mut d = 1;\n\
             while d < 3 { d += 1; }\n\
             out[0] = 1;\n\
             2 + d\n\
         }\n",
    );
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = r.stdout;
    assert!(out.contains("(defn W.count"), "{out}");
    assert!(out.contains("(W.count w)"), "{out}");
    assert!(out.contains("(defn count_"), "{out}");
    assert!(out.contains("t my_crate.b.T"), "{out}");
    assert!(out.contains("(rust/slice.eq s (bytes \"ab\"))"), "{out}");
    assert!(out.contains("(not (rust/slice.eq s (bytes t)))"), "{out}");
    assert!(out.contains("(declare rust/slice.eq "), "{out}");
    assert!(out.contains("(let [^:mut d (the usize 1)]"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn statements_in_nested_blocks_have_their_loc() {
    let dir = scratch_dir("nested-loc");
    let path = write(
        &dir,
        "c.rs",
        "pub fn f(mut n: u64) -> u64 {\n    while n != 1 {\n        if n % 2 == 0 {\n            n = n / 2;\n        } else {\n            n = 3 * n + 1;\n        }\n        if n > 1000 {\n            return n;\n        }\n    }\n    if n > 0 { 10 } else { 0 }\n}\n",
    );
    let out = import(Path::new(&path), &[]);
    for row in ["c.rs\" 4 13)", "c.rs\" 6 13)", "c.rs\" 9 13)"] {
        assert!(out.contains(row), "{row}:\n{out}");
    }
    assert!(out.contains("(if (gt n 0)\n      10\n      0)"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_module_is_not_imported_as_a_name() {
    let dir = scratch_dir("cap-submodule");
    let src = dir.join("my-crate/src/enc");
    std::fs::create_dir_all(&src).unwrap();
    write(&src, "csrs.rs", "pub fn name(x: u16) -> u16 { x }\n");
    let path = write(
        &src,
        "dec.rs",
        "use crate::enc::csrs;\nuse crate::field::Field;\npub fn f(v: u16) -> u16 { csrs::name(v) }\n",
    );
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = r.stdout;
    assert!(out.contains("(my_crate.enc.csrs.name v)"), "{out}");
    assert!(!out.contains("[csrs]"), "{out}");
    assert!(out.contains("(import my_crate.field [Field])"), "{out}");
    assert!(!out.contains("\n\n"), "{out}");
    let sys = dir.join("my-crate/src/system");
    std::fs::create_dir_all(&sys).unwrap();
    write(
        &sys,
        "pool.rs",
        "pub struct Pool { n: u32 }\npub fn count(p: &Pool) -> u32 { p.n }\n",
    );
    let path = write(
        &sys,
        "page.rs",
        "use crate::system::pool;\npub fn f(p: &pool::Pool) -> u32 { pool::count(p) }\n",
    );
    let face = dir.join("page.cpi");
    let r = rustc(
        &dir,
        &["import", &path, "--interface-out", face.to_str().unwrap()],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = r.stdout;
    assert!(
        out.contains("(declare f [p (lease read my_crate.system.pool.Pool)] u32)"),
        "{out}"
    );
    assert!(out.contains("(my_crate.system.pool.count_ p)"), "{out}");
    assert!(
        out.contains("(import my_crate.system.pool [count_ :as my_crate.system.pool.count_])\n"),
        "{out}"
    );
    let face = std::fs::read_to_string(&face).unwrap();
    assert!(!face.contains("(import"), "{face}");
    assert!(face.contains("my_crate.system.pool.Pool"), "{face}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_inferred_type_of_another_module_is_written_qualified() {
    let dir = scratch_dir("qualified");
    write(
        &dir,
        "other.lisp",
        "(ns cap_x.node)\n(record Node [v u16])\n(declare make_node [] Node)\n\
         (declare Node.get [self (lease read Node)] u16)\n",
    );
    let path = write(
        &dir,
        "user.rs",
        "use crate::node::{self, make_node};\npub fn f() -> u16 { let n = make_node(); n.v }\n\
         pub fn g() -> u16 { let n = make_node(); n.get() }\n",
    );
    let out = import(Path::new(&path), &["--contracts", "other.lisp"]);
    assert!(out.contains("(import crate.node [make_node])\n"), "{out}");
    assert!(out.contains("(the cap_x.node.Node (make_node))"), "{out}");
    assert_eq!(
        out.matches("(import cap_x.node [Node :as cap_x.node.Node])\n")
            .count(),
        1,
        "{out}"
    );
    assert!(out.contains("(cap_x.node.Node.get (borrow n))"), "{out}");
    let path = write(
        &dir,
        "user2.rs",
        "use crate::node::{make_node, Node};\npub fn f() -> u16 { let n: Node = make_node(); n.v }\n\
         pub fn g() -> u16 { let n = make_node(); n.v }\n",
    );
    let out = import(Path::new(&path), &["--contracts", "other.lisp"]);
    assert!(!out.contains("cap_x.node.Node"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn checked(dir: &Path, lisp: &str, interfaces: &[&str]) -> Option<(bool, String)> {
    let cap_lisp = crate::self_import::cap_lisp_with_interfaces()?;
    let path = write(dir, "checked.lisp", lisp);
    let mut c = std::process::Command::new(cap_lisp);
    c.current_dir(dir)
        .args([
            "--temp-dir",
            dir.to_str().unwrap(),
            "check",
            "--target",
            "rv64imac",
        ])
        .arg(&path)
        .args(["-o", "/dev/null"]);
    for i in interfaces {
        c.arg("--interface").arg(i);
    }
    let r = c.output().unwrap();
    Some((
        r.status.success(),
        String::from_utf8_lossy(&r.stderr).to_string(),
    ))
}

#[test]
fn std_methods_byte_patterns_and_integers_are_lowered_as_cap_lisp_takes_them() {
    let dir = scratch_dir("round-8");
    let src = "#[derive(Clone, Copy)]\npub enum E { Missing }\n\
        pub struct S { pub o: Option<u32>, pub newlines: usize }\n\
        const HEX: &[u8; 16] = b\"0123456789abcdef\";\n\
        pub fn kind(name: &[u8]) -> u32 { match name { b\"bool\" => 1, b\"i64\" => 2, _ => 0 } }\n\
        pub fn ok(o: Option<u32>) -> Result<u32, E> { let v = o.ok_or(E::Missing)?; Ok(v) }\n\
        pub fn bump(s: &mut S) { if let Some(v) = s.o.as_mut() { *v += 1; } }\n\
        pub fn count(c: usize) -> usize { let mut n = 0; let mut i = 0; \
        while i < c { n += 1; i += 1; } n }\n\
        pub fn lines(s: &S) -> u32 { let n = if s.newlines > 2 { 2 } else { s.newlines }; if n > 1 { 1 } else { 0 } }\n\
        pub fn base(path: &[u8]) -> &[u8] { let mut start = 0; let mut i = 0; \
        while i < path.len() { if path[i] == 47 { start = i + 1; } i += 1; } &path[start..] }\n\
        pub fn hex(x: usize) -> u8 { HEX[x % 16] }\n";
    let path = write(&dir, "round.rs", src);
    let out = import(Path::new(&path), &[]);
    assert!(
        out.contains("(rust/slice.eq name (subslice (byte-array [98 111 111 108]) 0))"),
        "{out}"
    );
    assert!(
        out.contains("(if-some [_v1 o] (make (result u32 E) [:ok _v1]) (make (result u32 E) [:err E.Missing]))"),
        "{out}"
    );
    assert!(out.contains("(borrow-mut (field s o))"), "{out}");
    assert!(
        out.contains("(if-some [v (borrow-mut (deref _m1))]"),
        "{out}"
    );
    assert!(!out.contains("rust/option."), "{out}");
    assert!(out.contains("(let [^:mut n (the usize 0)]"), "{out}");
    assert!(out.contains("(let [n (the usize (if"), "{out}");
    assert!(out.contains("(let [^:mut start (the usize 0)]"), "{out}");
    assert!(
        out.contains("(def ^:const HEX (lease read (array u8 16)) (borrow (byte-array ["),
        "{out}"
    );
    let path = write(
        &dir,
        "sys.rs",
        "use cap_common::system::system::System;\npub fn f() -> u32 { let s = System::new(); 1 }\n",
    );
    let sys = import(Path::new(&path), &[]);
    assert!(sys.contains("(rust/System.new)"), "{sys}");
    if let Some((ok, err)) = checked(&dir, &out, &[]) {
        assert!(ok, "{err}\n{out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn names_of_other_modules_reach_cap_lisp_through_imports() {
    let dir = scratch_dir("other-modules");
    let base = dir.join("cap-x/src");
    std::fs::create_dir_all(&base).unwrap();
    write(&base, "e.rs", "pub struct Error { pub code: u32 }\n");
    write(
        &base,
        "codes.rs",
        "use crate::e::Error;\npub struct Codes { pub n: u32 }\nimpl Codes {\n    \
         pub fn new(n: u32) -> Result<Codes, Error> { if n > 0 { Ok(Codes { n }) } else { Err(Error { code: 1 }) } }\n}\n",
    );
    write(
        &base,
        "ent.rs",
        "pub struct E { pub n: u32 }\nimpl E {\n    pub fn new(n: u32) -> E { E { n } }\n    \
         pub fn get(&self) -> u32 { self.n }\n}\npub static NAMES: [u32; 2] = [1, 2];\n",
    );
    write(
        &base,
        "holder.rs",
        "pub struct Holder { pub e: crate::ent::E }\n",
    );
    let run = |name: &str, contracts: &[&str]| -> (String, String) {
        let src = base.join(name);
        let lisp = dir.join(name).with_extension("lisp");
        let face = dir.join(name).with_extension("cpi");
        let mut args = vec![
            "import".to_string(),
            src.to_str().unwrap().to_string(),
            "-o".into(),
            lisp.to_str().unwrap().into(),
            "--interface-out".into(),
            face.to_str().unwrap().into(),
        ];
        for c in contracts {
            args.push("--contracts".into());
            args.push(dir.join(c).to_str().unwrap().into());
        }
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let r = rustc(&dir, &refs, "");
        assert_eq!(r.status, 0, "{name}: {}", r.stderr);
        (
            std::fs::read_to_string(&lisp).unwrap(),
            face.to_str().unwrap().to_string(),
        )
    };
    let (_, e_face) = run("e.rs", &[]);
    let (_, codes_face) = run("codes.rs", &["e.lisp"]);
    let (_, ent_face) = run("ent.rs", &[]);
    let (_, _) = run("holder.rs", &["ent.lisp"]);
    write(
        &base,
        "user.rs",
        "use crate::codes::Codes;\npub fn f() -> u32 {\n    \
         let c = match Codes::new(2) { Ok(c) => c, Err(_) => return 0 };\n    \
         let e = crate::ent::E::new(c.n);\n    e.n + crate::ent::NAMES[0]\n}\n",
    );
    let (user, _) = run("user.rs", &["codes.lisp", "ent.lisp"]);
    assert!(
        user.contains("(the (result Codes cap_x.e.Error) (Codes.new 2))"),
        "{user}"
    );
    assert!(
        user.contains("(import cap_x.ent [E :as cap_x.ent.E])\n"),
        "{user}"
    );
    assert!(user.contains("(cap_x.ent.E.new (field c n))"), "{user}");
    let face = std::fs::read_to_string(&ent_face).unwrap();
    assert!(face.contains("(def NAMES"), "{face}");
    if let Some((ok, err)) = checked(&dir, &user, &[&codes_face, &e_face, &ent_face]) {
        assert!(ok, "{err}\n{user}");
    }
    write(
        &base,
        "ent.rs",
        "pub struct E { pub n: u32 }\nimpl E {\n    pub fn get(&self) -> u32 { self.n }\n}\n\
         pub fn of(h: &crate::holder::Holder) -> u32 { h.e.get() }\n",
    );
    let (ent, _) = run("ent.rs", &["holder.lisp"]);
    assert!(ent.contains("(E.get "), "{ent}");
    assert!(!ent.contains("cap_x.ent.E"), "{ent}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_path_module_takes_the_name_given() {
    let dir = scratch_dir("path-module");
    let src = dir.join("x/src/emit");
    std::fs::create_dir_all(&src).unwrap();
    let path = write(
        &src,
        "include.rs",
        "use super::Lower;\npub fn f(l: &Lower) -> u32 { l.n }\n",
    );
    let r = rustc(
        &dir,
        &["import", &path, "--module", "x.emit.emit.include"],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.starts_with("(ns x.emit.emit.include "),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(import x.emit.emit [Lower])"),
        "{}",
        r.stdout
    );
    let r = rustc(&dir, &["import", &path], "");
    assert!(r.stdout.contains("(import x.emit [Lower])"), "{}", r.stdout);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_modules_types_of_one_name_stay_two() {
    let dir = scratch_dir("two-errors");
    let src = dir.join("x/src");
    std::fs::create_dir_all(&src).unwrap();
    write(
        &src,
        "we.rs",
        "pub struct Error { pub w: u32 }\nimpl Error {\n    pub fn get(&self) -> u32 { self.w }\n}\n",
    );
    write(&src, "le.rs", "pub struct Error { pub l: u32 }\n");
    write(
        &src,
        "wo.rs",
        "use crate::we::Error;\npub fn write(n: u32) -> Result<u32, Error> { if n > 0 { Ok(n) } else { Err(Error { w: 1 }) } }\n",
    );
    write(
        &src,
        "user.rs",
        "use crate::le::Error;\nuse crate::wo::write;\npub fn f(n: u32) -> Result<u32, Error> {\n    \
         let v = match write(n) { Ok(v) => v, Err(e) => return Err(Error { l: e.w }) };\n    Ok(v)\n}\n",
    );
    let go = |name: &str, contracts: &[&str]| -> String {
        let lisp = dir.join(name).with_extension("lisp");
        let face = dir.join(name).with_extension("cpi");
        let path = src.join(name);
        let mut args = vec![
            "import",
            path.to_str().unwrap(),
            "-o",
            lisp.to_str().unwrap(),
            "--interface-out",
            face.to_str().unwrap(),
        ];
        for c in contracts {
            args.push("--contracts");
            args.push(c);
        }
        let r = rustc(&dir, &args, "");
        assert_eq!(r.status, 0, "{name}: {}", r.stderr);
        std::fs::read_to_string(&lisp).unwrap()
    };
    go("we.rs", &[]);
    go("le.rs", &[]);
    go("wo.rs", &["we.lisp"]);
    let user = go("user.rs", &["wo.lisp", "le.lisp"]);
    assert!(
        user.contains("(the (result u32 x.we.Error) (write n))"),
        "{user}"
    );
    assert!(user.contains("(make Error {:l (field e w)})"), "{user}");
    if let Some((ok, err)) = checked(&dir, &user, &["wo.cpi", "we.cpi", "le.cpi"]) {
        assert!(ok, "{err}\n{user}");
    }
    write(
        &src,
        "same.rs",
        "use crate::we::Error;\nuse crate::wo::write;\npub fn g(n: u32) -> Result<u32, Error> {\n    \
         let v = write(n)?;\n    Ok(v)\n}\n\
         pub fn h(n: u32) -> u32 { match write(n) { Ok(v) => v, Err(e) => e.get() } }\n",
    );
    let same = go("same.rs", &["wo.lisp", "we.lisp"]);
    assert!(same.contains("(let [v (the u32 (? (write n)))]"), "{same}");
    assert!(same.contains("(Error.get (borrow e))"), "{same}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn paths_opaque_methods_and_untyped_bytes_are_written_as_cap_lisp_takes_them() {
    let dir = scratch_dir("round-9");
    let src = dir.join("x/src/a");
    std::fs::create_dir_all(&src).unwrap();
    write(&src, "m.rs", "pub struct T<'a> { pub s: &'a [u8] }\n");
    let path = write(
        &src,
        "s.rs",
        "use cap_common::system::system::System;\n\
         pub fn h(s: &[u8]) -> super::m::T<'_> { super::m::T { s } }\n\
         pub fn run(system: &mut System) -> u32 { y::program::run(system) }\n\
         pub fn bye() { let mut system = System::new(); system.exit(0) }\n\
         pub fn code(e: &y::E) -> usize { e.code().as_bytes().len() }\n",
    );
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = r.stdout;
    assert!(out.contains("(declare h [s (slice u8)] x.a.m.T)"), "{out}");
    assert!(out.contains("(make x.a.m.T {:s s})"), "{out}");
    assert!(
        out.contains("(import y.program [run :as y.program.run])\n"),
        "{out}"
    );
    assert!(
        out.contains("(rust/System.exit (borrow-mut system) 0)"),
        "{out}"
    );
    assert!(!out.contains("opaque."), "{out}");
    assert!(!out.contains(".as_bytes"), "{out}");
    let base = dir.join("y/src");
    std::fs::create_dir_all(&base).unwrap();
    write(
        &base,
        "p.rs",
        "pub struct P { pub n: u32 }\nimpl P {\n    pub fn get(&self) -> u32 { self.n }\n}\n",
    );
    write(
        &base,
        "q.rs",
        "use crate::p::P;\npub struct Q { pub p: P }\n",
    );
    let r = rustc(
        &dir,
        &[
            "import",
            base.join("q.rs").to_str().unwrap(),
            "-o",
            dir.join("q.lisp").to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let path = write(
        &base,
        "u.rs",
        "use crate::q::Q;\npub fn f(q: &Q) -> u32 { q.p.get() }\n",
    );
    let q = dir.join("q.lisp");
    let r = rustc(
        &dir,
        &["import", &path, "--contracts", q.to_str().unwrap()],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = r.stdout;
    assert!(out.contains("(import y.p [P :as y.p.P])"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_constant_of_a_constructor_shaped_const_fn_is_its_make() {
    let dir = scratch_dir("const-make");
    let src = dir.join("x/src");
    std::fs::create_dir_all(&src).unwrap();
    write(
        &src,
        "flag.rs",
        "pub struct Flag {\n    pub name: &'static [u8],\n    pub id: u8,\n}\n\
         impl Flag {\n    pub const fn new(name: &'static [u8], id: u8) -> Flag {\n        Flag { id, name }\n    }\n\
         pub const fn plus(name: &'static [u8], id: u8) -> Flag {\n        Flag { name, id: id + 1 }\n    }\n}\n\
         pub struct Hid {\n    n: u8,\n}\n\
         impl Hid {\n    pub const fn new(n: u8) -> Hid {\n        Hid { n }\n    }\n}\n",
    );
    write(
        &src,
        "user.rs",
        "use crate::flag::{Flag, Hid};\n\
         pub const ALL: [Flag; 2] = [Flag::new(b\"ab\", 1), Flag::new(b\"c\", 2)];\n\
         pub const P: Flag = Flag::plus(b\"d\", 3);\n\
         pub const H: Hid = Hid::new(4);\n\
         pub fn f() -> Flag {\n    Flag::new(b\"e\", 5)\n}\n",
    );
    let go = |name: &str, contracts: &[&str]| -> String {
        let lisp = dir.join(name).with_extension("lisp");
        let path = src.join(name);
        let mut args = vec![
            "import",
            path.to_str().unwrap(),
            "-o",
            lisp.to_str().unwrap(),
        ];
        for c in contracts {
            args.push("--contracts");
            args.push(c);
        }
        let r = rustc(&dir, &args, "");
        assert_eq!(r.status, 0, "{name}: {}", r.stderr);
        std::fs::read_to_string(&lisp).unwrap()
    };
    go("flag.rs", &[]);
    let user = go("user.rs", &["flag.lisp"]);
    assert!(
        user.contains("(make (array Flag 2) (make Flag {:id 1, :name (bytes \"ab\")}) (make Flag {:id 2, :name (bytes \"c\")}))"),
        "{user}"
    );
    assert!(user.contains("(Flag.plus (bytes \"d\") 3)"), "{user}");
    assert!(user.contains("(Hid.new 4)"), "{user}");
    assert!(user.contains("(Flag.new (bytes \"e\") 5)"), "{user}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_type_a_contract_imports_from_this_file_stays_short() {
    let dir = scratch_dir("own-type-cycle");
    let src = dir.join("x/src");
    std::fs::create_dir_all(&src).unwrap();
    write(
        &src,
        "a.rs",
        "use crate::b::S;\npub const NONE: u32 = 0;\npub fn f(s: &S) -> u32 { s.n }\n",
    );
    write(
        &src,
        "b.rs",
        "use crate::a::NONE;\npub struct S { pub n: u32 }\npub fn h() -> Option<S> { Some(S { n: NONE }) }\n",
    );
    let a = dir.join("a.lisp");
    let r = rustc(
        &dir,
        &[
            "import",
            src.join("a.rs").to_str().unwrap(),
            "-o",
            a.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = rustc(
        &dir,
        &[
            "import",
            src.join("b.rs").to_str().unwrap(),
            "--contracts",
            a.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(declare h [] (option S))"),
        "{}",
        r.stdout
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_question_mark_that_converts_its_error_calls_the_declared_conversion() {
    let dir = scratch_dir("converting-try");
    let src = "pub struct A { pub a: u32 }\npub struct B { pub b: u32 }\n\
        impl B {\n    pub fn from(e: A) -> B { B { b: e.a } }\n}\n\
        pub struct C { pub c: u32 }\n\
        fn f(n: u32) -> Result<u32, A> { if n > 0 { Ok(n) } else { Err(A { a: 1 }) } }\n\
        pub fn g(n: u32) -> Result<u32, B> {\n    let v = f(n)?;\n    Ok(v)\n}\n\
        pub fn h(n: u32) -> Result<u32, A> {\n    let v = f(n)?;\n    Ok(v)\n}\n\
        pub fn k(n: u32) -> Result<u32, C> {\n    let v = f(n)?;\n    Ok(v)\n}\n";
    let path = write(&dir, "conv.rs", src);
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = r.stdout;
    assert!(
        out.contains("(make (result u32 B) [:err (B.from (field _r1 err.0))])"),
        "{out}"
    );
    assert_eq!(out.matches("(the u32 (? (f n)))").count(), 2, "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn relative_paths_child_file_privates_and_clashing_block_uses() {
    let dir = scratch_dir("round-10-paths");
    let import = |name: &str, text: &str| -> String {
        let path = write(&dir, name, text);
        let r = rustc(&dir, &["import", &path], "");
        assert_eq!(r.status, 0, "{name}: {}", r.stderr);
        r.stdout
    };
    let vis = import("vis.rs", VIS);
    for want in [
        "(add.trap (i_vis_m.b.c) (i_vis_m.d))",
        "(add.trap (i_vis_m.b.e) (i_vis_m.f))",
        "  (i_vis_m.a))",
    ] {
        assert!(vis.contains(want), "{want} in:\n{vis}");
    }
    let lisp = write(&dir, "vis.lisp", &vis);
    let r = rustc(&dir, &["export", &lisp, "-o", "visx.rs"], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let rust = std::fs::read_to_string(dir.join("visx.rs")).unwrap();
    assert!(
        rust.contains("(b::c() + d())") && rust.contains("(e() + crate::i_vis_m::f())"),
        "{rust}"
    );
    let r = rustc(&dir, &["import", "visx.rs"], "");
    assert_eq!(
        crate::export::forms(&vis).replace("(ns vis ", "(ns visx "),
        crate::export::forms(&r.stdout)
    );
    write(&dir, "kid.rs", "pub fn k() -> u32 {\n    super::f()\n}\n");
    let parent = import("parent.rs", PARENT);
    for want in [
        "(record S {:rust/pub :crate} [v u32 {:private true}])",
        "(enum E {:allow [:dead_code], :rust/pub :crate} isize",
        "(enum F isize",
        "(defn f {:rust/pub :crate} [] u32",
        "(defn S.get {:rust/pub :crate} [self (lease read S)] u32",
        "(def ^{:rust/pub :crate} N u32 1)",
        "(def P u32 2)",
    ] {
        assert!(parent.contains(want), "{want} in:\n{parent}");
    }
    let clash = import("clash.rs", CLASH);
    for want in [
        "(import m [SIX])",
        "(import n [SIX :as n.SIX])",
        "(import k [SEVEN :as k.SEVEN])",
        "\n  m.SIX)",
        "\n  n.SIX)",
        "\n  k.SEVEN)",
    ] {
        assert!(clash.contains(want), "{want} in:\n{clash}");
    }
    let lisp = write(&dir, "clash.lisp", &clash);
    let r = rustc(&dir, &["export", &lisp, "-o", "clashx.rs"], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let rust = std::fs::read_to_string(dir.join("clashx.rs")).unwrap();
    assert!(rust.contains("    use n::SIX;\n"), "{rust}");
    let r = rustc(&dir, &["import", "clashx.rs"], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        crate::export::forms(&clash).replace("(ns clash ", "(ns clashx "),
        crate::export::forms(&r.stdout)
    );
    for (name, text) in [("vis", &vis), ("clash", &clash)] {
        if let Some((ok, err)) = checked(&dir, text, &[]) {
            assert!(ok, "{name}: {err}\n{text}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

const VIS: &str = r#"mod i_vis_m {
    pub(crate) fn a() -> u64 {
        b::c() + d()
    }
    pub(self) fn d() -> u64 {
        2
    }
    mod b {
        pub(super) fn c() -> u64 {
            self::e() + super::f()
        }
        fn e() -> u64 {
            4
        }
    }
    fn f() -> u64 {
        6
    }
}
pub fn i_vis_run() -> u64 {
    crate::i_vis_m::a()
}
// unit: i_const
"#;

const PARENT: &str = r#"mod kid;
static N: u32 = 1;
pub static P: u32 = 2;
struct S {
    v: u32,
}
#[allow(dead_code)]
enum E { A, B }
pub enum F { X }
enum V { W(u32) }
fn f() -> u32 { N }
impl S {
    fn get(&self) -> u32 { self.v }
}
"#;

const CLASH: &str = r#"mod m {
    pub const SIX: u64 = 6;
}
mod n {
    pub const SIX: u64 = 60;
}
const SEVEN: u64 = 7;
mod k {
    pub const SEVEN: u64 = 70;
}
pub fn a() -> u64 {
    use m::SIX;
    SIX
}
pub fn b() -> u64 {
    use n::SIX;
    SIX
}
pub fn c() -> u64 {
    use k::SEVEN;
    SEVEN
}
"#;

#[test]
fn constants_are_written_after_the_constants_they_name() {
    let dir = scratch_dir("constant-order");
    let path = write(
        &dir,
        "co.rs",
        "pub const A: usize = B + C;\npub const B: usize = C * 2;\npub struct S {\n    pub v: [u8; A],\n}\npub const C: usize = 3;\npub fn f() -> usize {\n    A\n}\n",
    );
    let r = rustc(&dir, &["import", &path, "--interface-out", "co.cpi"], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let face = std::fs::read_to_string(dir.join("co.cpi")).unwrap();
    for text in [&r.stdout, &face] {
        let c = text.find("(def ^:const C ").unwrap();
        let b = text.find("(def ^:const B ").unwrap();
        let a = text.find("(def ^:const A ").unwrap();
        let s = text.find("(record S ").unwrap();
        assert!(c < b && b < a && a < s, "{text}");
        assert_eq!(text.matches("(def ^:const ").count(), 3, "{text}");
    }
    if let Some((ok, err)) = checked(&dir, &r.stdout, &[]) {
        assert!(ok, "{err}\n{}", r.stdout);
    }
    let path = write(
        &dir,
        "co2.rs",
        "pub fn h(out: &mut [u8; NB]) -> u8 {\n    out[0]\n}\npub const NB: usize = NAME as usize;\npub const NAME: u32 = 260;\n",
    );
    let r = rustc(&dir, &["import", &path, "--interface-out", "co2.cpi"], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let face = std::fs::read_to_string(dir.join("co2.cpi")).unwrap();
    for text in [&r.stdout, &face] {
        let name = text.find("(def ^:const NAME ").unwrap();
        let nb = text.find("(def ^:const NB ").unwrap();
        let h = text.find("(declare h ").unwrap();
        assert!(name < nb && nb < h, "{text}");
    }
    if let Some((ok, err)) = checked(&dir, &r.stdout, &[]) {
        assert!(ok, "{err}\n{}", r.stdout);
    }
    let path = write(
        &dir,
        "co3.rs",
        "pub struct I {\n    pub a: [u8; LOCS],\n    pub b: [u8; LOC_FILE],\n}\nconst LOCS: usize = 4096;\nconst LOC_FILE: usize = 1024;\n",
    );
    let r = rustc(&dir, &["import", &path, "--interface-out", "co3.cpi"], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let face = std::fs::read_to_string(dir.join("co3.cpi")).unwrap();
    crate::import::interface_matches(&face, &r.stdout).unwrap();
    for text in [&r.stdout, &face] {
        let locs = text.find("(def ^:const LOCS ").unwrap();
        let file = text.find("(def ^:const LOC_FILE ").unwrap();
        let i = text.find("(record I ").unwrap();
        assert!(locs < file && file < i, "{text}");
    }
    let other = write(
        &dir,
        "other.lisp",
        "(ns other {:edition 2024})\n(def ^:const N usize 4)\n",
    );
    let mut uses = String::from("use other::N;\npub const M: usize = N + 1;\n");
    for k in 0..3000 {
        uses.push_str(&format!("pub fn g{k}() -> usize {{\n    M + {k}\n}}\n"));
    }
    let path = write(&dir, "uses.rs", &uses);
    let r = rustc(&dir, &["import", &path, "--contracts", &other], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(def ^:const M "), "{}", r.stdout);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_option_s_unwrap_or_default_of_a_number_or_bool_is_core_forms() {
    let dir = scratch_dir("unwrap-or-default");
    let path = write(
        &dir,
        "ud.rs",
        "pub fn j(x: u32) -> Option<usize> {\n    if x > 0 { Some(x as usize) } else { None }\n}\npub fn f(x: u32) -> usize {\n    j(x).unwrap_or_default()\n}\npub fn g(o: Option<bool>) -> bool {\n    o.unwrap_or_default()\n}\n",
    );
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(if-some [_v1 (j x)] _v1 (the usize 0))"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(if-some [_v1 o] _v1 (the bool false))"),
        "{}",
        r.stdout
    );
    assert!(!r.stdout.contains("unwrap_or_default"), "{}", r.stdout);
    if let Some((ok, err)) = checked(&dir, &r.stdout, &[]) {
        assert!(ok, "{err}\n{}", r.stdout);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_array_length_by_a_relative_path_is_the_constant_s_full_name() {
    let dir = scratch_dir("relative-length");
    let path = write(
        &dir,
        "o2.rs",
        "pub fn g() -> u8 {\n    let path = [0u8; super::includes::PATH];\n    let found = [0u8; crate::pp::includes::PATH];\n    path[0] + found[0]\n}\n",
    );
    let r = rustc(&dir, &["import", &path, "--module", "cap_x.pp.o2"], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(import cap_x.pp.includes [PATH :as cap_x.pp.includes.PATH])"),
        "{}",
        r.stdout
    );
    assert_eq!(
        r.stdout
            .matches("(array u8 cap_x.pp.includes.PATH)")
            .count(),
        2,
        "{}",
        r.stdout
    );
    assert_eq!(
        r.stdout
            .matches("(repeat cap_x.pp.includes.PATH #u8 0)")
            .count(),
        2,
        "{}",
        r.stdout
    );
    assert!(!r.stdout.contains("super."), "{}", r.stdout);
    assert!(!r.stdout.contains("crate."), "{}", r.stdout);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_library_call_s_arguments_are_what_its_parameters_want() {
    let dir = scratch_dir("library-arguments");
    let path = write(
        &dir,
        "sw.rs",
        "pub fn f(n: &[u8]) -> bool {\n    n.starts_with(b\"count-\") || n.ends_with(b\"xy\")\n}\n",
    );
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(rust/slice.starts_with n (bytes \"count-\"))"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(rust/slice.ends_with n (bytes \"xy\"))"),
        "{}",
        r.stdout
    );
    assert!(!r.stdout.contains("(byte-array ["), "{}", r.stdout);
    if let Some((ok, err)) = checked(&dir, &r.stdout, &[]) {
        assert!(ok, "{err}\n{}", r.stdout);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_range_s_contains_is_of_the_value_s_type() {
    let dir = scratch_dir("range-contains");
    let path = write(
        &dir,
        "rc.rs",
        "const SMALL: i128 = 9;\npub fn fits(ty: u8, v: i128) -> bool {\n    if ty == 0 {\n        return (0..=SMALL).contains(&v);\n    }\n    (194..=223).contains(&ty)\n}\n",
    );
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(the i128 (deref (borrow v)))"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(the u8 (deref (borrow ty)))"),
        "{}",
        r.stdout
    );
    if let Some((ok, err)) = checked(&dir, &r.stdout, &[]) {
        assert!(ok, "{err}\n{}", r.stdout);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_child_module_s_constant_as_a_length_is_its_full_name() {
    let dir = scratch_dir("child-length");
    write(&dir, "drops.rs", "pub const CHECKED: usize = 4;\n");
    let path = write(
        &dir,
        "emit.rs",
        "mod drops;\npub type Ty = u32;\npub struct E {\n    pub d: ([Ty; drops::CHECKED], usize),\n}\npub fn f() -> E {\n    E { d: ([0; drops::CHECKED], 0) }\n}\n",
    );
    let r = rustc(&dir, &["import", &path, "--module", "x.emit"], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(import x.emit.drops [CHECKED :as x.emit.drops.CHECKED])"),
        "{}",
        r.stdout
    );
    assert_eq!(
        r.stdout.matches("(array Ty x.emit.drops.CHECKED)").count(),
        3,
        "{}",
        r.stdout
    );
    assert!(!r.stdout.contains("{integer}"), "{}", r.stdout);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_let_of_a_partly_known_value_takes_the_type_it_is_returned_as() {
    let dir = scratch_dir("let-returned");
    let path = write(
        &dir,
        "lr.rs",
        "pub struct E {\n    pub c: u32,\n}\npub fn finish(n: u32) -> Result<(), E> {\n    let mut result = Ok(());\n    if n == 3 {\n        result = Err(E { c: n });\n    }\n    result\n}\npub fn find(xs: &[u32], v: u32) -> Option<usize> {\n    let mut found = None;\n    let mut i = 0;\n    while i < xs.len() {\n        if xs[i] == v {\n            found = Some(i);\n            return found;\n        }\n        i += 1;\n    }\n    None\n}\n",
    );
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains(
            "(let [^:mut result (the (result unit E) (make (result unit E) [:ok unit]))]"
        ),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains("(let [^:mut found (the (option usize) (make (option usize)))]"),
        "{}",
        r.stdout
    );
    if let Some((ok, err)) = checked(&dir, &r.stdout, &[]) {
        assert!(ok, "{err}\n{}", r.stdout);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_contract_s_type_in_a_binding_is_written_qualified() {
    let dir = scratch_dir("binding-qualified");
    let path = write(
        &dir,
        "op.rs",
        "use cap_common::system::access::Access;\nuse cap_common::system::system::System;\npub fn f(system: &mut System, a: &[u8]) -> bool {\n    let fa = match system.open(a, Access::Read) {\n        Ok(f) => f,\n        Err(_) => return false,\n    };\n    system.close(fa);\n    true\n}\n",
    );
    let file = write(
        &dir,
        "file.lisp",
        "(ns cap_common.system.file {:edition 2024})\n(record File [fd i32])\n",
    );
    let r = rustc(
        &dir,
        &["import", &path, "--module", "x.op", "--contracts", &file],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(the cap_common.system.file.File (field "),
        "{}",
        r.stdout
    );
    assert!(!r.stdout.contains("(the File "), "{}", r.stdout);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_name_two_contracts_declare_is_the_one_of_the_module_imported() {
    let dir = scratch_dir("two-gauges");
    let a = write(
        &dir,
        "a.lisp",
        "(ns x.a {:edition 2024})\n(record Gauge [level u16])\n(declare Gauge.read [self (lease read Gauge)] u16)\n",
    );
    let b = write(
        &dir,
        "b.lisp",
        "(ns x.b {:edition 2024})\n(record Gauge [count u8])\n(declare Gauge.read [self (lease read Gauge)] u8)\n",
    );
    let path = write(
        &dir,
        "user.rs",
        "use x::a::Gauge;\npub fn f(g: &Gauge) -> u16 {\n    let v = g.read();\n    let l = g.level;\n    v + l\n}\n",
    );
    for order in [[&a, &b], [&b, &a]] {
        let r = rustc(
            &dir,
            &[
                "import",
                &path,
                "--module",
                "x.user",
                "--contracts",
                order[0],
                "--contracts",
                order[1],
            ],
            "",
        );
        assert_eq!(r.status, 0, "{}", r.stderr);
        assert!(
            r.stdout.contains("(let [v (the u16 (Gauge.read g))]"),
            "{}",
            r.stdout
        );
        assert!(r.stdout.contains("(let [l (the u16 "), "{}", r.stdout);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_contract_s_items_are_known_by_their_full_names() {
    let dir = scratch_dir("full-names");
    let t = write(
        &dir,
        "t.lisp",
        "(ns z.t {:edition 2024})\n(record Target [abi u8])\n(declare build [] Target)\n(def ^:const LIMIT usize 4)\n",
    );
    let tree = write(
        &dir,
        "tree.lisp",
        "(ns x.tree {:edition 2024})\n(record Short [n u16])\n(declare text [] Short)\n",
    );
    let u = write(
        &dir,
        "u.lisp",
        "(ns w.u {:edition 2024})\n(record Reader [lines u32])\n(declare Reader.new [] Reader)\n",
    );
    let path = write(
        &dir,
        "user.rs",
        "use crate::tree::{self};\nuse w::u::Reader as Lines;\npub fn f(t: &z::t::Target) -> u8 {\n    let a = t.abi;\n    a\n}\npub fn g() -> u8 {\n    let t = z::t::build();\n    let l = z::t::LIMIT;\n    let s = tree::text();\n    let r = Lines::new();\n    let c = r.lines;\n    let i = 5.min(l);\n    t.abi\n}\n",
    );
    let r = rustc(
        &dir,
        &[
            "import",
            &path,
            "--module",
            "x.user",
            "--contracts",
            &t,
            "--contracts",
            &tree,
            "--contracts",
            &u,
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    for want in [
        "(let [a (the u8 (field t abi))]",
        "(import z.t [build :as z.t.build])",
        "(let [t (the z.t.Target (z.t.build))]",
        "(let [l (the usize z.t.LIMIT)]",
        "(import x.tree [text :as x.tree.text])",
        "(let [s (the x.tree.Short (x.tree.text))]",
        "(let [r (the Lines (Lines.new))]",
        "(let [c (the u32 (field r lines))]",
        "(let [i (the usize (rust/usize.min 5 l))]",
    ] {
        assert!(r.stdout.contains(want), "no {want} in:\n{}", r.stdout);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_value_returned_wrapped_or_in_a_tuple_takes_the_type_wanted() {
    let dir = scratch_dir("wrapped");
    let src = dir.join("x/src");
    std::fs::create_dir_all(&src).unwrap();
    let path = write(
        &src,
        "w.rs",
        "pub fn f(n: u32) -> Result<Option<u32>, i32> {\n    let mut found = None;\n    if n > 1 {\n        found = Some(n);\n    }\n    Ok(found)\n}\npub fn g() -> (u8, u32) {\n    (1, z::q())\n}\npub fn h(s: &mut cap_common::system::system::System) -> u64 {\n    let t = s.take();\n    s.mark()\n}\n",
    );
    let r = rustc(&dir, &["import", &path, "--module", "x.w"], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    for want in [
        "(let [^:mut found (the (option u32) (make (option u32)))]",
        "(make (tuple u8 u32) 1 (z.q))",
        "(let [t (the System (rust/System.take s))]",
        "(rust/System.mark s)",
    ] {
        assert!(r.stdout.contains(want), "no {want} in:\n{}", r.stdout);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_contracts_types_of_one_name_stay_two() {
    let dir = scratch_dir("two-places");
    write(
        &dir,
        "leases.lisp",
        "(ns cap_x.leases)\n(record Place [n u32])\n\
         (declare Place.push [self (lease write Place), v u32] unit)\n(declare start [] Place)\n",
    );
    write(
        &dir,
        "emit.lisp",
        "(ns cap_x.emit)\n(record Place [k u8])\n\
         (declare Place.push [self (lease write Place), v u8] unit)\n",
    );
    let path = write(
        &dir,
        "user.rs",
        "use crate::leases::start;\npub fn f() -> u32 { let mut p = start(); p.push(1); p.n }\n",
    );
    let out = import(
        Path::new(&path),
        &["--contracts", "leases.lisp", "--contracts", "emit.lisp"],
    );
    assert!(out.contains("(cap_x.leases.Place.push "), "{out}");
    assert!(!out.contains("cap_x.emit"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_none_bound_then_assigned_takes_the_assigned_type() {
    let dir = scratch_dir("none-later");
    write(
        &dir,
        "other.lisp",
        "(ns cap_x.place)\n(record Place [k u8])\n(declare parse [b u8] (option Place))\n\
         (declare get [] Place)\n",
    );
    let path = write(
        &dir,
        "user.rs",
        "use crate::place::{get, parse};\n\
         pub fn f(b: u8) -> bool { let mut p = None; if b > 0 { p = parse(b); } p.is_some() }\n\
         pub fn g(c: bool) -> bool { let m = if c { None } else { Some(get()) }; m.is_some() }\n",
    );
    let out = import(Path::new(&path), &["--contracts", "other.lisp"]);
    assert!(!out.contains("(option _)"), "{out}");
    assert!(!out.contains("(.is_some"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_method_not_known_of_a_type_not_imported_is_written_qualified() {
    let dir = scratch_dir("unknown-method");
    write(
        &dir,
        "other.lisp",
        "(ns cap_x.check)\n(record Check [n u32])\n(declare make_ [] Check)\n",
    );
    let path = write(
        &dir,
        "user.rs",
        "use crate::check::make;\npub fn f() -> u32 { let c = make(); c.size(2) }\n",
    );
    let out = import(Path::new(&path), &["--contracts", "other.lisp"]);
    assert!(out.contains("(cap_x.check.Check.size "), "{out}");
    assert!(
        out.contains("(import cap_x.check [Check :as cap_x.check.Check])"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_the_names_bound_mut_are_let_mut() {
    let dir = scratch_dir("mut-names");
    let path = write(
        &dir,
        "f.rs",
        "pub fn f(t: (u32, u32)) -> u32 { let (mut a, b) = t; a += b; a }\n\
         pub fn g(o: Option<u32>) -> u32 { match o { Some(mut x) => { x += 1; x } None => 0 } }\n\
         pub fn h() -> u32 { let mut n = 1; n += 1; n }\n",
    );
    let r = rustc(&dir, &["parse", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("[(mut a) b]"), "{}", r.stdout);
    assert!(r.stdout.contains("(let [^:mut n "), "{}", r.stdout);
    let out = import(Path::new(&path), &[]);
    assert!(out.contains("(let [^:mut a "), "{out}");
    assert!(out.contains("(let [^:mut x "), "{out}");
    assert!(!out.contains("(let [^:mut b "), "{out}");
    assert!(!out.contains("(mut "), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_scrutinee_known_from_a_contract_is_written_typed() {
    let dir = scratch_dir("scrutinee");
    write(
        &dir,
        "other.lisp",
        "(ns cap_x.v)\n(variant V [A [] B [n u32]])\n(declare make_v [] V)\n",
    );
    let path = write(
        &dir,
        "user.rs",
        "use crate::v::{make_v, V};\n\
         pub fn f() -> u32 { match make_v() { V::A => 0, V::B { n } => n } }\n",
    );
    let out = import(Path::new(&path), &["--contracts", "other.lisp"]);
    assert!(out.contains("(the V (make_v))"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_tuple_made_for_an_alias_takes_the_alias_s_parts() {
    let dir = scratch_dir("alias-tuple");
    let path = write(
        &dir,
        "t.rs",
        "pub type Value = (u64, bool);\n\
         pub fn f(mut a: Value, left: bool) -> Value {\n\
         let v = if left { u64::MAX } else { a.0 };\n    a = (v, a.1);\n    a\n}\n",
    );
    let out = import(Path::new(&path), &[]);
    assert!(!out.contains("(tuple _"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_integer_used_in_index_arithmetic_or_a_made_option_takes_that_type() {
    let dir = scratch_dir("literal-use");
    let path = write(
        &dir,
        "j.rs",
        "pub fn f(d: &[u8; 20]) -> u8 { let mut n = 0; n += 1; let s = &d[20 - n..]; s[0] }\n\
         pub fn g() -> Option<u64> { let mut x = 0; x += 1; Some(x) }\n",
    );
    let out = import(Path::new(&path), &[]);
    assert!(out.contains("(let [^:mut n (the usize 0)]"), "{out}");
    assert!(out.contains("(let [^:mut x (the u64 0)]"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_record_s_lifetimes_are_its_regions() {
    let dir = scratch_dir("regions");
    let path = write(
        &dir,
        "v.rs",
        "pub struct V<'a, 'b> { pub x: &'a u32, pub y: &'b u32 }\n\
         pub enum E<'a> { One(&'a u8), Two }\n\
         pub fn f<'a>(v: V<'a, 'a>) -> u32 { *v.x }\n\
         pub fn g(v: V<'_, '_>) -> u32 { *v.y }\n\
         pub fn h(e: E<'static>) -> u32 { match e { E::One(b) => *b as u32, E::Two => 0 } }\n",
    );
    let r = rustc(&dir, &["parse", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let p = r.stdout;
    assert!(p.contains("(record V {:regions [a b]}"), "{p}");
    assert!(p.contains("(variant E {:regions [a]}"), "{p}");
    assert!(p.contains("[v (V :region a :region a)]"), "{p}");
    assert!(p.contains("[v V]"), "{p}");
    assert!(p.contains("[e (E :region static)]"), "{p}");
    let out = import(Path::new(&path), &[]);
    assert!(out.contains("[e (E :region static)]"), "{out}");
    assert!(out.contains("(field v y)"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn slices_are_read_or_writable_leases_of_elements() {
    let dir = scratch_dir("slice-kinds");
    let path = write(
        &dir,
        "s.rs",
        "pub fn first<'a>(s: &'a [u8]) -> u8 { s[0] }\n\
         pub fn fill(d: &mut [u8], s: &[u8]) { d.copy_from_slice(s); }\n\
         pub fn part() -> u8 { let mut a = [0u8; 4]; let b = [1u8, 2]; fill(&mut a[1..3], &b); first(&a) }\n",
    );
    let r = rustc(&dir, &["parse", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("[s (slice u8 :region a)]"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("[d (slice-mut u8), s (slice u8)]"),
        "{}",
        r.stdout
    );
    let out = import(Path::new(&path), &[]);
    assert!(out.contains("(rust/slice.copy_from_slice d s)"), "{out}");
    assert!(out.contains("(subslice (borrow-mut a) 1 3)"), "{out}");
    assert!(out.contains("(subslice b 0)"), "{out}");
    assert!(out.contains("(first (subslice a 0))"), "{out}");
    assert!(!out.contains("lease read (slice"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_str_is_cap_s_string_type() {
    let dir = scratch_dir("str");
    let path = write(
        &dir,
        "s.rs",
        "pub fn f(s: &str) -> usize { s.len() }\n\
         pub fn g<'a>(s: &'a str) -> &'a [u8] { s.as_bytes() }\n\
         pub fn h() -> &'static str { \"hi\" }\n\
         pub fn k(s: &str) -> bool { s == \"x\" }\n\
         pub fn m(s: &str) -> u32 { match s { \"a\" => 1, _ => 0 } }\n",
    );
    let r = rustc(&dir, &["parse", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("[s str]"), "{}", r.stdout);
    assert!(r.stdout.contains("[s (str :region a)]"), "{}", r.stdout);
    assert!(r.stdout.contains("[] (str :region static)"), "{}", r.stdout);
    let out = import(Path::new(&path), &[]);
    assert!(out.contains("(count s)"), "{out}");
    assert!(out.contains("(bytes s)"), "{out}");
    assert!(!out.contains("(subslice \"hi\""), "{out}");
    assert!(
        out.contains("(rust/slice.eq (bytes s) (bytes \"x\"))"),
        "{out}"
    );
    assert!(
        out.contains("(rust/slice.eq (bytes s) (bytes \"a\"))"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cfg_keeps_or_drops_an_item_as_rustc_does() {
    let dir = scratch_dir("cfg");
    let path = write(
        &dir,
        "c.rs",
        "#[cfg(test)]\npub fn only_test() -> u32 { 1 }\n\
         #[cfg(not(test))]\npub fn not_test() -> u32 { 2 }\n\
         #[cfg(target_arch = \"riscv64\")]\npub fn rv64() -> u32 { 3 }\n\
         #[cfg(all(feature = \"x\", any(unix, test)))]\npub fn both() -> u32 { 4 }\n\
         #[cfg(unknown_thing(a))]\npub const NEVER: u32 = S { a: 1 }.a;\n\
         #[cfg_attr(test, inline)]\npub fn hinted() -> u32 { 5 }\n\
         #[cfg(test)]\nmod tests;\n",
    );
    let plain = rustc(&dir, &["parse", &path], "");
    assert_eq!(plain.status, 0, "{}", plain.stderr);
    assert!(!plain.stdout.contains("only_test"), "{}", plain.stdout);
    assert!(plain.stdout.contains("not_test"), "{}", plain.stdout);
    assert!(!plain.stdout.contains("rv64"), "{}", plain.stdout);
    assert!(!plain.stdout.contains("both"), "{}", plain.stdout);
    assert!(!plain.stdout.contains("NEVER"), "{}", plain.stdout);
    assert!(!plain.stdout.contains("self.tests"), "{}", plain.stdout);
    assert!(!plain.stdout.contains(":inline"), "{}", plain.stdout);
    let set = rustc(
        &dir,
        &[
            "parse",
            &path,
            "--cfg",
            "test",
            "--cfg",
            "target_arch=\"riscv64\"",
            "--cfg",
            "feature=\"x\"",
        ],
        "",
    );
    assert_eq!(set.status, 0, "{}", set.stderr);
    assert!(set.stdout.contains("only_test"), "{}", set.stdout);
    assert!(!set.stdout.contains("not_test"), "{}", set.stdout);
    assert!(set.stdout.contains("rv64"), "{}", set.stdout);
    assert!(set.stdout.contains("both"), "{}", set.stdout);
    assert!(set.stdout.contains(":inline true"), "{}", set.stdout);
    assert!(
        set.stdout.contains("(import self.tests [])"),
        "{}",
        set.stdout
    );
    assert!(!set.stdout.contains(":cfg"), "{}", set.stdout);
}

#[test]
fn the_modules_pass_lists_module_files_and_tests() {
    let dir = scratch_dir("modules");
    let path = write(
        &dir,
        "lib.rs",
        "mod a;\n#[path = \"other/b.rs\"]\nmod b;\n\
         fn main() {}\n\
         #[cfg(test)]\nmod tests {\n    #[test]\n    fn adds() {}\n\
         #[test]\n    #[ignore]\n    #[should_panic]\n    fn slow() {}\n}\n",
    );
    let plain = rustc(&dir, &["modules", &path], "");
    assert_eq!(plain.status, 0, "{}", plain.stderr);
    assert_eq!(plain.stdout, "mod a \nmod b other/b.rs\n");
    let test = rustc(&dir, &["modules", &path, "--test", "--cfg", "test"], "");
    assert_eq!(test.status, 0, "{}", test.stderr);
    assert!(test.stdout.contains("test tests.adds\n"), "{}", test.stdout);
    assert!(
        test.stdout
            .contains("test tests.slow ignore should_panic\n"),
        "{}",
        test.stdout
    );
    let main = rustc(
        &dir,
        &[
            "parse",
            &path,
            "--test",
            "--cfg",
            "test",
            "--test-main",
            "tests.adds",
        ],
        "",
    );
    assert_eq!(main.status, 0, "{}", main.stderr);
    assert!(
        main.stdout.contains("main_replaced_by_test"),
        "{}",
        main.stdout
    );
    assert!(
        main.stdout.contains("(defn main [] unit\n  (tests.adds))"),
        "{}",
        main.stdout
    );
}

#[test]
fn items_are_private_unless_pub_and_a_const_fn_is_const() {
    let dir = scratch_dir("cap-visibility");
    let path = write(
        &dir,
        "v.rs",
        "fn hidden() -> u32 { 1 }\n\
         pub fn shown() -> u32 { hidden() }\n\
         pub(crate) fn inner() -> u32 { 2 }\n\
         pub const fn twice(x: u32) -> u32 { x }\n\
         pub struct S { pub a: u32, b: u32 }\n",
    );
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = r.stdout;
    assert!(out.contains("(defn hidden {:private true} ["), "{out}");
    assert!(out.contains("(defn shown ["), "{out}");
    assert!(out.contains("(defn inner {:rust/pub :crate} ["), "{out}");
    assert!(out.contains("(defn twice {:const true} ["), "{out}");
    assert!(out.contains("b u32 {:private true}"), "{out}");
    assert!(!out.contains("a u32 {:private true}"), "{out}");
    assert!(!out.contains(":pub "), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn aliased_pub_use_reexport_resolves_methods_and_borrows() {
    let dir = scratch_dir("pub-use-reexport-alias");
    let a_inner_i = write(
        &dir,
        "a_inner.i1",
        "(ns demo.a.inner)\n\
         (record Item [v u32])\n\
         (declare Item.is_a [self (lease read Item)] bool)\n",
    );
    let b_inner_i = write(
        &dir,
        "b_inner.i1",
        "(ns demo.b.inner)\n\
         (record Item [w u64])\n\
         (declare Item.is_b [self (lease read Item)] bool)\n",
    );
    let a_i = write(
        &dir,
        "a.i1",
        "(ns demo.a)\n\
         (import demo.a.inner [Item])\n",
    );
    let b_i = write(
        &dir,
        "b.i1",
        "(ns demo.b)\n\
         (import demo.b.inner [Item])\n",
    );
    let src = write(
        &dir,
        "consumer.rs",
        "use crate::a::Item as ItemA;\n\
         use crate::b::Item as ItemB;\n\
         pub fn check(x: ItemA, y: ItemB) -> bool {\n\
             x.is_a() && y.is_b()\n\
         }\n",
    );
    let r = rustc(
        &dir,
        &[
            "import",
            "--module",
            "demo.consumer",
            "--contracts",
            &a_inner_i,
            "--contracts",
            &b_inner_i,
            "--contracts",
            &a_i,
            "--contracts",
            &b_i,
            &src,
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = r.stdout;
    assert!(out.contains("(ItemA.is_a (borrow x))"), "{out}");
    assert!(out.contains("(ItemB.is_b (borrow y))"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}
