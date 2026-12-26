// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{convert, here, rustc, scratch_dir, write};
use std::path::Path;

const CONSTRUCTS: [&str; 6] = [
    "structs",
    "enums",
    "methods",
    "lifetimes",
    "options",
    "unsafety",
];

pub fn forms(lisp: &str) -> String {
    let mut out = String::new();
    for line in lisp.lines() {
        if line.trim_start().starts_with("(loc ") {
            continue;
        }
        let mut rest = line.trim();
        while let Some(at) = rest.find("(loc \"") {
            out.push_str(&rest[..at]);
            let end = rest[at..].find(')').map_or(rest.len(), |e| at + e + 1);
            rest = rest[end..].trim_start();
        }
        out.push_str(rest);
        out.push(' ');
    }
    let bytes = out.as_bytes();
    let mut renamed = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let temp = bytes[i] == b'_'
            && i + 2 < bytes.len()
            && b"pmvrtsxi".contains(&bytes[i + 1])
            && bytes[i + 2].is_ascii_digit()
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'));
        if temp {
            renamed.push_str("_T");
            i += 2;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            continue;
        }
        renamed.push(bytes[i] as char);
        i += 1;
    }
    renamed
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("( ", "(")
        .replace(" )", ")")
}

fn round_trip(dir: &Path, name: &str, lisp: &str) -> (String, String) {
    let input = write(dir, &format!("{name}.lisp"), lisp);
    let rs = format!("{name}.rs");
    let r = rustc(dir, &["export", &input, "-o", &rs], "");
    assert_eq!(r.status, 0, "export of {name} failed:\n{}", r.stderr);
    let rust = std::fs::read_to_string(dir.join(&rs)).unwrap();
    let r = rustc(dir, &["import", &rs], "");
    assert_eq!(
        r.status, 0,
        "import of the export of {name} failed:\n{}\n{rust}",
        r.stderr
    );
    (rust, r.stdout)
}

#[test]
fn each_construct_survives_export_and_import() {
    let dir = scratch_dir("export");
    let folder = here().join("data/import");
    std::fs::copy(folder.join("bytes.bin"), dir.join("bytes.bin")).unwrap();
    for name in CONSTRUCTS {
        let lisp = std::fs::read_to_string(folder.join(format!("{name}.lisp"))).unwrap();
        let (rust, back) = round_trip(&dir, name, &lisp);
        assert_eq!(
            forms(&back),
            forms(&lisp),
            "{name}: the round trip changed it; the Rust:\n{rust}"
        );
    }
}

#[test]
fn matches_come_back_as_patterns() {
    let dir = scratch_dir("export-shapes");
    let folder = here().join("data/import");
    let lisp = std::fs::read_to_string(folder.join("enums.lisp")).unwrap();
    let (rust, _) = round_trip(&dir, "enums", &lisp);
    assert!(rust.contains("Shape::Circle(r, ..) =>"), "{rust}");
    assert!(rust.contains("Shape::Rect { w: w, h: h, .. } =>"), "{rust}");
    assert!(rust.contains("Shape::Rect { w: w, .. } if"), "{rust}");
    let lisp = std::fs::read_to_string(folder.join("methods.lisp")).unwrap();
    let (rust, _) = round_trip(&dir, "methods", &lisp);
    assert!(rust.contains("impl Counter {"), "{rust}");
    assert!(rust.contains("fn bump(&mut self, by: u32)"), "{rust}");
}

#[test]
fn tagbody_exports_as_rust_state_machine_loop() {
    let dir = scratch_dir("export-tagbody");
    let input = write(
        &dir,
        "jumps.lisp",
        "(ns jumps)\n(defn f [n u32] u32\n  (tagbody\n    top\n    (if (eq n 0) (go done))\n    (go top)\n    done)\n  n)\n",
    );
    let out = dir.join("jumps.rs");
    let r = rustc(&dir, &["export", &input, "-o", out.to_str().unwrap()], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let rust = std::fs::read_to_string(&out).unwrap();
    assert!(rust.contains("let mut __cap_state: u32 = 0;"), "{rust}");
    assert!(rust.contains("loop {"), "{rust}");
    assert!(rust.contains("match __cap_state {"), "{rust}");
    assert!(rust.contains("__cap_state = 1; continue;"), "{rust}");
    assert!(rust.contains("__cap_state = 0; continue;"), "{rust}");
    assert!(rust.contains("_ => break,"), "{rust}");
}

#[test]
fn export_needs_a_file() {
    let dir = scratch_dir("export-pipe");
    let r = rustc(&dir, &["export"], "(ns m)\n");
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("C003"), "{}", r.stderr);
}

#[test]
fn a_key_with_no_rust_spelling_is_x005() {
    let dir = scratch_dir("export-keys");
    let input = write(
        &dir,
        "keys.lisp",
        "(ns keys)\n(defn f {:requires (gt n 0)} [n u32] u32\n  n)\n",
    );
    let r = rustc(&dir, &["export", &input], "");
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert!(
        r.stderr
            .contains("the attribute `:requires` has no base Rust spelling"),
        "{}",
        r.stderr
    );
}

#[test]
fn an_opaque_layout_is_asserted_in_rust() {
    let dir = scratch_dir("opaque-layout");
    let lisp = dir.join("o.lisp");
    std::fs::write(
        &lisp,
        "(ns o)\n(deftype System (opaque System {:size 72, :align 8}))\n(deftype Bare (opaque Bare))\n",
    )
    .unwrap();
    let out = dir.join("o.rs");
    let r = rustc(
        &dir,
        &[
            "export",
            lisp.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let rust = std::fs::read_to_string(&out).unwrap();
    let line = "const _: () = assert!(size_of::<System>() == 72 && align_of::<System>() == 8);";
    assert!(rust.contains(line), "{rust}");
    assert!(!rust.contains("type Bare"), "{rust}");
    for (fields, builds) in [("[u64; 9]", true), ("[u64; 8]", false)] {
        let src = dir.join("check.rs");
        std::fs::write(&src, format!("pub struct System({fields});\n{line}\n")).unwrap();
        let status = std::process::Command::new("rustc")
            .args(["--edition", "2024", "--crate-type", "lib", "--out-dir"])
            .arg(&dir)
            .arg(&src)
            .output();
        if let Ok(o) = status {
            assert_eq!(
                o.status.success(),
                builds,
                "{fields}: {}",
                String::from_utf8_lossy(&o.stderr)
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_elements_of_one_array_in_one_call_export_with_split_at_mut() {
    let dir = scratch_dir("split-at-mut");
    let lisp = dir.join("sw.lisp");
    let source = "(ns sw)\n\
(defn sw [a (lease write u32), b (lease write u32)] unit\n  (let [t (deref a)] (set! (deref a) (deref b)) (set! (deref b) t)))\n\
(defn f [xs (lease write (array u32 4)), j usize] unit\n  (sw (borrow-mut (index xs j)) (borrow-mut (index xs (add.trap j 1)))))\n\
(defn g [xs (lease write (array u32 4))] unit\n  (sw (borrow-mut (index xs 2)) (borrow-mut (index xs 0))))\n";
    std::fs::write(&lisp, source).unwrap();
    let rs = dir.join("sw.rs");
    let r = rustc(
        &dir,
        &["export", lisp.to_str().unwrap(), "-o", rs.to_str().unwrap()],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let rust = std::fs::read_to_string(&rs).unwrap();
    assert!(
        rust.contains("{ let (lo, hi) = xs.split_at_mut(j + 1); sw(&mut lo[j], &mut hi[0]) }"),
        "{rust}"
    );
    assert!(
        rust.contains("{ let (lo, hi) = xs.split_at_mut(2); sw(&mut hi[0], &mut lo[0]) }"),
        "{rust}"
    );
    assert!(!rust.contains("unsafe"), "{rust}");
    if let Ok(o) = std::process::Command::new("rustc")
        .args(["--edition", "2024", "--crate-type", "lib", "--out-dir"])
        .arg(&dir)
        .arg(&rs)
        .output()
    {
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
    let back = rustc(&dir, &["import", "sw.rs"], "");
    assert_eq!(back.status, 0, "{}", back.stderr);
    assert!(
        back.stdout
            .contains("(sw (borrow-mut (index xs j)) (borrow-mut (index xs (add.trap j 1))))"),
        "{}",
        back.stdout
    );
    assert!(
        back.stdout
            .contains("(sw (borrow-mut (index xs 2)) (borrow-mut (index xs 0)))"),
        "{}",
        back.stdout
    );
    std::fs::write(
        &lisp,
        "(ns sw)\n(defn sw [a (lease write u32), b (lease write u32)] unit unit)\n\
(defn h [xs (lease write (array u32 4)), j usize, k usize] unit\n  (sw (borrow-mut (index xs j)) (borrow-mut (index xs k))))\n",
    )
    .unwrap();
    let r = rustc(
        &dir,
        &["export", lisp.to_str().unwrap(), "-o", rs.to_str().unwrap()],
        "",
    );
    assert_ne!(r.status, 0);
    assert!(r.stderr.contains("X005"), "{}", r.stderr);
    std::fs::write(
        &lisp,
        "(ns sw)\n(defn sw [a (lease write u32), b (lease write u32)] unit unit)\n\
(defn h [xs (lease write (array u32 4)), j usize] unit\n  (sw (borrow-mut (index xs j)) (borrow-mut (index xs j))))\n",
    )
    .unwrap();
    let r = rustc(
        &dir,
        &["export", lisp.to_str().unwrap(), "-o", rs.to_str().unwrap()],
        "",
    );
    assert_ne!(r.status, 0);
    assert!(r.stderr.contains("X005"), "{}", r.stderr);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_if_let_with_no_else_exports() {
    let dir = scratch_dir("if-let-no-else");
    let source = "fn g(x: u32) -> Result<u32, u32> {\n    if x > 1 { Ok(x) } else { Err(x) }\n}\n\
pub fn f(o: u32) -> u32 {\n    let mut n = 0;\n    if let Ok(x) = g(o) {\n        n = x;\n    }\n    n\n}\n";
    let rs = dir.join("f.rs");
    std::fs::write(&rs, source).unwrap();
    let lisp = dir.join("f.lisp");
    let r = rustc(
        &dir,
        &["import", rs.to_str().unwrap(), "-o", lisp.to_str().unwrap()],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let back = dir.join("back.rs");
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
    assert!(rust.contains("if let Ok(x) = "), "{rust}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_included_file_lent_as_a_slice_exports_as_include_bytes() {
    let dir = scratch_dir("include-slice");
    std::fs::write(dir.join("f.txt"), "abc").unwrap();
    let lisp = dir.join("p.lisp");
    std::fs::write(
        &lisp,
        "(ns p)\n(record Part [text (slice u8 :region static)])\n\
         (def P Part (make Part {:text (subslice (include-bytes \"f.txt\") 0)}))\n",
    )
    .unwrap();
    let out = dir.join("p.rs");
    let r = rustc(
        &dir,
        &[
            "export",
            lisp.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("text: include_bytes!(\"f.txt\")"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn modules_visibility_and_short_forms_come_back_as_they_were_read() {
    let dir = scratch_dir("short-forms");
    write(&dir, "sub.rs", "pub fn four() -> u64 {\n    4\n}\n");
    let source = write(&dir, "p.rs", SHORT_FORMS);
    let r = rustc(&dir, &["import", &source], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let lisp = r.stdout;
    for want in [
        "(import self.sub [])",
        "(import m [])",
        "(import m [SIX])\n(loc ",
        "(make E [:D])",
        "(make E [:F])",
        "(let [x (the u64 1)]",
        "(let [s (the str \"ab\")]",
        "(if (let [n (the u64 x)] (gt n 100))",
    ] {
        assert!(lisp.contains(want), "{want} in:\n{lisp}");
    }
    let (rust, back) = round_trip(&dir, "x", &lisp);
    for want in [
        "pub mod m {",
        "pub(crate) fn a()",
        "pub(self) fn d()",
        "pub(super) fn c()",
        "\npub mod b {",
        "pub const SIX: u64 = 6;",
        "    pub const SIX: u64 = 6;\n}\n\npub mod sub;",
        "\nuse m::{};",
        "\nuse m::{a};",
        "    #[allow(dead_code)]\n    v: u64,",
        "    #[allow(dead_code)]\n    fn absent(",
        "let &mut z: &mut u64 = r;",
        "let x: u64 = 1;",
    ] {
        assert!(rust.contains(want), "{want} in:\n{rust}");
    }
    assert_eq!(
        forms(&lisp).replace("(ns p ", "(ns x "),
        forms(&back),
        "{rust}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

const SHORT_FORMS: &str = r#"mod m {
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
    pub const SIX: u64 = 6;
}
mod sub;
use m::a;
use m::{};
struct S {
    #[allow(dead_code)]
    v: u64,
}
enum E {
    A,
    B(u64),
    D(),
    F {},
}
unsafe extern "C" {
    #[allow(dead_code)]
    fn absent(x: u64) -> u64;
}
fn g(e: E) -> u64 {
    match e {
        E::A => 1,
        E::B(v) => v,
        E::D() => 2,
        E::F {} => 3,
    }
}
pub fn run() -> u64 {
    use m::SIX;
    let (x): u64 = 1;
    let mut y: u64 = 2;
    let r: &mut u64 = &mut y;
    let &mut z = r;
    let s: &str = "ab";
    let k = match x {
        n if n > 100 => 6,
        _ => 0,
    };
    let _s = S { v: 1 };
    a() + SIX + x + z + s.len() as u64 + k + g(E::A) + g(E::D()) + g(E::F {})
}
"#;

#[test]
fn imports_the_importer_adds_are_not_exported() {
    let dir = scratch_dir("added-imports");
    let input = write(
        &dir,
        "m.lisp",
        "(ns cap_x.user)\n(import cap_x.node [Node :as cap_x.node.Node])\n\
         (import u32 [from_le_bytes :as u32.from_le_bytes])\n\
         (defn f [] u32 7)\n",
    );
    let r = rustc(&dir, &["export", &input], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(!r.stdout.contains("use "), "{}", r.stdout);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reserved_name_and_a_full_path_are_valid_rust() {
    let dir = scratch_dir("export-names");
    let input = write(
        &dir,
        "m.lisp",
        "(ns cap_x.user)\n(defn index_ [n u32] u32 n)\n\
         (defn f [] u32 (cap_x.other.Node.size 3))\n",
    );
    let r = rustc(&dir, &["export", &input], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("fn index("), "{}", r.stdout);
    assert!(!r.stdout.contains("index_"), "{}", r.stdout);
    assert!(
        r.stdout.contains("crate::other::Node::size(3"),
        "{}",
        r.stdout
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_record_of_a_region_is_exported_with_its_lifetime() {
    let dir = scratch_dir("export-regions");
    let input = write(
        &dir,
        "r.lisp",
        "(ns cap_x.r)\n\
         (record V {:regions [a]} [x (lease read u32 :region a)])\n\
         (variant E {:regions [a]} [One [0 (lease read u8 :region a)], Two []])\n\
         (defn f [v (V :region a)] u32 (deref (field v x)))\n",
    );
    let r = rustc(&dir, &["export", &input], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("struct V<'a>"), "{}", r.stdout);
    assert!(r.stdout.contains("enum E<'a>"), "{}", r.stdout);
    assert!(r.stdout.contains("v: V<'a>"), "{}", r.stdout);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn slices_are_exported_as_shared_and_mutable_references() {
    let dir = scratch_dir("export-slices");
    let input = write(
        &dir,
        "s.lisp",
        "(ns cap_x.s)\n\
         (defn first [s (slice u8 :region a)] u8 (index s 0))\n\
         (defn clear [d (slice-mut u8)] unit (set! (index d 0) 0))\n\
         (defn part [] unit\n  (let [^:mut a (the (array u8 4) (make (array u8 4) 0 0 0 0))]\n    (clear (subslice (borrow-mut a) 1 3))))\n",
    );
    let r = rustc(&dir, &["export", &input], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("s: &'a [u8]"), "{}", r.stdout);
    assert!(r.stdout.contains("d: &mut [u8]"), "{}", r.stdout);
    assert!(r.stdout.contains("&mut a[1..3]"), "{}", r.stdout);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_str_is_exported_as_a_string_slice() {
    let dir = scratch_dir("export-str");
    let input = write(
        &dir,
        "s.lisp",
        "(ns cap_x.s)\n\
         (defn f [s str] usize (count (bytes s)))\n\
         (defn g [s (str :region a)] (str :region a) s)\n",
    );
    let r = rustc(&dir, &["export", &input], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("s: &str"), "{}", r.stdout);
    assert!(r.stdout.contains("s: &'a str"), "{}", r.stdout);
    assert!(r.stdout.contains("(s).as_bytes()"), "{}", r.stdout);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn owners_export_as_cap_own_attributes_and_read_back() {
    let dir = scratch_dir("cap-own");
    let source = "#[cfg_attr(cap, cap::own(p, result))]\n\
pub unsafe fn pass(p: *mut u32) -> *mut u32 { p }\n\
pub struct Holder { #[cfg_attr(cap, cap::own)] pub item: *mut u32, pub count: u32 }\n";
    let lisp = convert(&dir, source, &[]);
    assert!(lisp.contains("[p (own u32)] (own u32)"), "{lisp}");
    assert!(lisp.contains("item (own u32)"), "{lisp}");
    assert!(lisp.contains("count_ u32"), "{lisp}");
    assert!(!lisp.contains("cap.own"), "{lisp}");
    let path = write(&dir, "own.lisp", &lisp);
    let rs = dir.join("own.rs");
    let r = rustc(&dir, &["export", &path, "-o", rs.to_str().unwrap()], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let rust = std::fs::read_to_string(&rs).unwrap();
    assert!(
        rust.contains("#[cfg_attr(cap, cap::own(p, result))]"),
        "{rust}"
    );
    assert!(rust.contains("p: *mut u32) -> *mut u32"), "{rust}");
    assert!(
        rust.contains("#[cfg_attr(cap, cap::own)] pub item: *mut u32"),
        "{rust}"
    );
}

#[test]
fn cap_own_on_a_value_that_is_not_a_raw_pointer_is_refused() {
    let dir = scratch_dir("cap-own-bad");
    let path = write(
        &dir,
        "input.rs",
        "#[cfg_attr(cap, cap::own(n))]\npub fn f(n: u32) {}\n",
    );
    let r = rustc(&dir, &["parse", &path], "");
    assert_ne!(r.status, 0);
    assert!(r.stderr.contains("not a raw pointer"), "{}", r.stderr);
}

#[test]
fn visibility_and_const_fn_are_written_back() {
    let dir = scratch_dir("cap-export-visibility");
    let (rust, again) = round_trip(
        &dir,
        "v",
        "(ns v)\n(defn hidden {:private true} [] u32 1)\n(defn shown [] u32 (hidden))\n\
         (defn inner {:rust/pub :crate} [] u32 2)\n(defn twice {:const true} [x u32] u32 x)\n",
    );
    assert!(rust.contains("\nfn hidden()"), "{rust}");
    assert!(rust.contains("pub fn shown()"), "{rust}");
    assert!(rust.contains("pub(crate) fn inner()"), "{rust}");
    assert!(rust.contains("pub const fn twice("), "{rust}");
    assert!(again.contains("(defn hidden {:private true} ["), "{again}");
    assert!(again.contains("(defn shown ["), "{again}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_foreign_functions_visibility_round_trips() {
    let source = "unsafe extern \"C\" {\n    pub fn shown(x: u64) -> u64;\n    fn plain(x: u64) -> u64;\n}\npub fn run() -> u64 {\n    unsafe { shown(1) + plain(2) }\n}\n";
    let dir = scratch_dir("export-foreign-visibility");
    let rs = write(&dir, "f.rs", source);
    let r = rustc(&dir, &["import", &rs], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains(":rust/pub :pub"), "{}", r.stdout);
    let (back, _) = round_trip(&dir, "f2", &r.stdout);
    assert!(back.contains("pub fn shown("), "{back}");
    assert!(
        back.contains("    fn plain(") && !back.contains("pub fn plain("),
        "{back}"
    );
}

#[test]
fn a_drop_impl_is_the_records_destructor_and_round_trips() {
    let source = "pub struct Guard {\n    pub n: u64,\n}\nimpl Drop for Guard {\n    fn drop(&mut self) {\n        self.n = 0;\n    }\n}\npub fn run() -> u64 {\n    let g = Guard { n: 3 };\n    g.n\n}\n";
    let dir = scratch_dir("export-drop");
    let rs = write(&dir, "d.rs", source);
    let r = rustc(&dir, &["import", &rs], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(record Guard {:destructor Guard.drop} [n u64])"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains("(defn Guard.drop [self (lease write Guard)] unit"),
        "{}",
        r.stdout
    );
    assert!(!r.stdout.contains(":rust/drop"), "{}", r.stdout);
    assert!(
        !r.stdout.contains("(Guard.drop "),
        "no explicit drop call: {}",
        r.stdout
    );
    let (back, again) = round_trip(&dir, "d2", &r.stdout);
    assert!(back.contains("impl Drop for Guard {"), "{back}");
    assert!(
        back.contains("    fn drop(&mut self)") && !back.contains("pub fn drop("),
        "{back}"
    );
    assert_eq!(
        forms(&r.stdout).replace("(ns d ", "(ns d2 "),
        forms(&again),
        "{back}"
    );
}

#[test]
fn volatile_reads_and_writes_share_cs_forms() {
    let source = "pub fn poll(p: *mut u32) -> u32 {\n    unsafe {\n        core::ptr::write_volatile(p, 1);\n        p.write_volatile(2);\n        core::ptr::read_volatile(p) + p.read_volatile()\n    }\n}\n";
    let dir = scratch_dir("export-volatile");
    let rs = write(&dir, "v.rs", source);
    let r = rustc(&dir, &["import", &rs], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(vreset! (cast (ptr (volatile u32)) p) (the u32 1))")
            || r.stdout
                .contains("(vreset! (cast (ptr (volatile u32)) p) 1)"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains("(deref (deref (cast (ptr (volatile u32)) p)))"),
        "{}",
        r.stdout
    );
    assert!(
        !r.stdout.contains("read_volatile") && !r.stdout.contains("write_volatile"),
        "{}",
        r.stdout
    );
    let (back, again) = round_trip(&dir, "v2", &r.stdout);
    assert!(back.contains("core::ptr::write_volatile(p, "), "{back}");
    assert!(back.contains("core::ptr::read_volatile(p)"), "{back}");
    assert_eq!(
        forms(&r.stdout).replace("(ns v ", "(ns v2 "),
        forms(&again),
        "{back}"
    );
}

#[test]
fn generic_items_are_template_forms_and_come_back() {
    let dir = scratch_dir("export-generics");
    let source = "pub struct Pair<T> {\n    pub a: T,\n    pub b: T,\n}\n\n\
        impl<T: Copy + PartialOrd> Pair<T> {\n    pub fn larger(&self) -> T {\n        \
        if self.a < self.b { self.b } else { self.a }\n    }\n}\n\n\
        pub fn max<T: PartialOrd>(a: T, b: T) -> T {\n    if a < b { b } else { a }\n}\n\n\
        fn first<'a, T>(p: &'a Pair<T>) -> &'a T {\n    &p.a\n}\n\n\
        pub fn three() -> u32 {\n    3\n}\n";
    let path = write(&dir, "generics.rs", source);
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let lisp = r.stdout;
    let flat = forms(&lisp);
    for want in [
        "(template Pair {:kind :class} [(typename T)] (record Pair [a T b T]))",
        "(template max {:kind :function} [(typename T {:rust/bounds [PartialOrd]})] (defn max [a T b T] T",
        "(template Pair.larger {:kind :member, :of Pair} [(typename T {:rust/bounds [Copy PartialOrd], :rust/impl true})] (defn Pair.larger [self (lease read (instance Pair T))] T",
        "(lease read (instance Pair T) :region a)",
    ] {
        assert!(flat.contains(want), "{want}:\n{lisp}");
    }
    assert!(!lisp.contains("(declare max"), "{lisp}");
    let (rust, back) = round_trip(&dir, "generics", &lisp);
    for want in [
        "pub struct Pair<T> {",
        "impl<T: Copy + PartialOrd> Pair<T> {",
        "pub fn max<T: PartialOrd>(a: T, b: T) -> T {",
        "fn first<'a, T>(p: &'a Pair<T>) -> &'a T {",
    ] {
        assert!(rust.contains(want), "{want}:\n{rust}");
    }
    assert_eq!(forms(&back), forms(&lisp), "the Rust:\n{rust}");
}

#[test]
fn generic_calls_make_v0_named_instances_and_come_back() {
    let dir = scratch_dir("export-instances");
    let source = "pub struct Pair<T = u32> where T: Copy {\n    a: T,\n    b: T,\n}\n\n\
        fn max<T: PartialOrd + Copy>(a: T, b: T) -> T where T: Clone {\n    if a > b { a } else { b }\n}\n\n\
        fn pick<I: Iterator<Item = u8, IntoIter = u8>, U: From<u8>>(x: U) -> U {\n    x\n}\n\n\
        pub fn use_it(x: u32, y: u8) -> u32 {\n    let z = max(x, 3);\n    let w = max::<u8>(y, 2);\n    max::<u32>(x, x);\n    z + w as u32\n}\n";
    let path = write(&dir, "inst.rs", source);
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let lisp = r.stdout;
    let flat = forms(&lisp);
    for want in [
        "(typename T {:rust/where [Copy], :default u32})",
        "(typename T {:rust/where [Clone], :rust/bounds [PartialOrd Copy]})",
        "(typename I {:rust/bounds [(Iterator {:Item u8, :IntoIter u8})]}) (typename U {:rust/bounds [(From u8)]})",
        "(declare _RINvC4inst3maxmE [a u32 b u32] u32)",
        "(declare _RINvC4inst3maxhE [a u8 b u8] u8)",
        "(the u32 (_RINvC4inst3maxmE x 3))",
        "^{:rust/turbofish true} (_RINvC4inst3maxhE y 2)",
        "^{:rust/turbofish true} (_RINvC4inst3maxmE x x)",
        "(defn _RINvC4inst3maxmE {:private true} [a u32, b u32] u32",
    ] {
        assert!(flat.contains(want), "{want}:\n{lisp}");
    }
    let (rust, back) = round_trip(&dir, "inst", &lisp);
    for want in [
        "pub struct Pair<T = u32> where T: Copy {",
        "fn max<T: PartialOrd + Copy>(a: T, b: T) -> T where T: Clone {",
        "fn pick<I: Iterator<Item = u8, IntoIter = u8>, U: From<u8>>(x: U) -> U {",
        "= max(x, 3);",
        "max::<u8>(y, 2)",
        "    max::<u32>(x, x);",
    ] {
        assert!(rust.contains(want), "{want}:\n{rust}");
    }
    assert!(!rust.contains("{max::"), "{rust}");
    assert!(!rust.contains("_R"), "{rust}");
    assert_eq!(forms(&back), forms(&lisp), "the Rust:\n{rust}");
}

#[test]
fn struct_instances_typed_generic_lets_and_module_paths_come_back() {
    let dir = scratch_dir("export-struct-instances");
    let source = "struct Pair<T> {\n    a: T,\n    b: T,\n}\n\n\
        fn get(p: Pair<u8>) -> u8 {\n    p.b\n}\n\n\
        fn mk(x: u32) -> u32 {\n    let p: Pair<u32> = Pair { a: x, b: x };\n    p.a\n}\n\n\
        fn g<T: Copy>(a: T) -> T {\n    let s: &[u8] = b\"hi\";\n    a\n}\n\n\
        mod m {\n    pub fn max<T: PartialOrd + Copy>(a: T, b: T) -> T {\n        if a > b { a } else { b }\n    }\n\n    \
        pub fn h(x: u8) -> u8 {\n        max::<u8>(x, 1)\n    }\n}\n\n\
        pub fn f(x: u32) -> u32 {\n    m::max(x, 3)\n}\n";
    let path = write(&dir, "sti.rs", source);
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let lisp = r.stdout;
    let flat = forms(&lisp);
    for want in [
        "(record _RINtC3sti4PairhE {:rust/instance (instance Pair u8), :private true} [a u8 {:private true} b u8 {:private true}])",
        "(record _RINtC3sti4PairmE {:rust/instance (instance Pair u32), :private true} [a u32 {:private true} b u32 {:private true}])",
        "[p _RINtC3sti4PairhE] u8",
        "(the _RINtC3sti4PairmE (make _RINtC3sti4PairmE {:a x, :b x}))",
        "(let [s (the (slice u8) (byte-array [104 105]))]",
        "(_RINvNtC3sti1m3maxmE x 3)",
        "^{:rust/turbofish true} (_RINvNtC3sti1m3maxhE x 1)",
    ] {
        assert!(flat.contains(want), "{want}:\n{lisp}");
    }
    let (rust, back) = round_trip(&dir, "sti", &lisp);
    for want in [
        "fn get(p: Pair<u8>) -> u8 {",
        "let p: Pair<u32> = Pair { a: x, b: x };",
        "let s: &[u8] = b\"hi\";",
        "crate::m::max(x, 3)",
        "crate::m::max::<u8>(x, 1)",
    ] {
        assert!(rust.contains(want), "{want}:\n{rust}");
    }
    assert!(!rust.contains("_RINt"), "{rust}");
    assert_eq!(forms(&back), forms(&lisp), "the Rust:\n{rust}");
    let path = write(
        &dir,
        "untyped.rs",
        "struct Pair<T> {\n    a: T,\n}\n\nfn mk(x: u32) -> u32 {\n    let p = Pair { a: x };\n    p.a\n}\n",
    );
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        forms(&r.stdout)
            .contains("(the _RINtC7untyped4PairmE (make _RINtC7untyped4PairmE {:a x}))"),
        "{}",
        r.stdout
    );
}

#[test]
fn deduced_literals_member_instances_and_struct_signatures_come_back() {
    let dir = scratch_dir("export-member-instances");
    let source = "struct Pair<T> {\n    a: T,\n    b: T,\n}\n\n\
        impl<T: Copy> Pair<T> {\n    fn new(x: T) -> Pair<T> {\n        Pair { a: x, b: x }\n    }\n\n    \
        fn pick<U: Copy>(&self, u: U) -> U {\n        u\n    }\n\n    \
        fn set(&mut self, x: T) {\n        self.a = x;\n    }\n\n    \
        fn first(&self) -> T {\n        self.a\n    }\n}\n\n\
        fn first<T: Copy>(p: &Pair<T>) -> T {\n    p.a\n}\n\n\
        fn wrap<T: Copy>(x: T) -> Pair<T> {\n    Pair { a: x, b: x }\n}\n\n\
        fn max<T: PartialOrd>(a: T, b: T) -> T {\n    if a > b { a } else { b }\n}\n\n\
        fn use_them(x: u8, y: u16) -> u16 {\n    let mut p = Pair { a: 1, b: x };\n    p.set(x);\n    \
        let n = Pair::new(y);\n    let q = wrap(x);\n    let z = max(3, y);\n    \
        let w = first(&p) + q.b + p.first() + Pair::first(&q);\n    p.pick(z) + n.a + w as u16\n}\n";
    let path = write(&dir, "mi.rs", source);
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let lisp = r.stdout;
    let flat = forms(&lisp);
    for want in [
        "(record _RINtC2mi4PairhE {:rust/instance (instance Pair u8), :private true}",
        "(record _RINtC2mi4PairtE {:rust/instance (instance Pair u16), :private true}",
        "(make _RINtC2mi4PairhE {:a 1, :b x})",
        "(_RNvMC2miINtC2mi4PairhE3set (borrow-mut p) x)",
        "(declare _RNvMC2miINtC2mi4PairtE3new [x u16] _RINtC2mi4PairtE)",
        "(declare _RINvC2mi4wraphE [x u8] _RINtC2mi4PairhE)",
        "(declare _RINvC2mi5firsthE [p (lease read _RINtC2mi4PairhE)] u8)",
        "(_RNvMC2miINtC2mi4PairhE5first (borrow p))",
        "(_RNvMC2miINtC2mi4PairhE5first (borrow q))",
        "(_RINvC2mi3maxtE 3 y)",
        "(_RINvMC2miINtC2mi4PairhE4picktE (borrow p) z)",
        "(defn _RNvMC2miINtC2mi4PairhE3set {:private true} [self (lease write _RINtC2mi4PairhE), x u8] unit",
    ] {
        assert!(flat.contains(want), "{want}:\n{lisp}");
    }
    let (rust, back) = round_trip(&dir, "mi", &lisp);
    for want in [
        "let mut p: Pair<u8> = Pair { a: 1, b: x };",
        "Pair::set((&mut p), x);",
        "let n: Pair<u16> = Pair::new(y);",
        "let q: Pair<u8> = wrap(x);",
        "first((&p))",
        "Pair::first((&q))",
    ] {
        assert!(rust.contains(want), "{want}:\n{rust}");
    }
    assert!(!rust.contains("_RN"), "{rust}");
    assert_eq!(forms(&back), forms(&lisp), "the Rust:\n{rust}");
}

const RUST_LAWS: [(&str, &str, &str); 68] = [
    (
        "let",
        "(let [",
        "fn f(x: u32) -> u32 {\n    let y = x;\n    y\n}\n",
    ),
    (
        "set!",
        "(set! ",
        "fn f(x: u32) -> u32 {\n    let mut y = 0;\n    y = x;\n    y\n}\n",
    ),
    (
        "the",
        "(the ",
        "fn f(x: u32) -> u32 {\n    let y: u32 = x;\n    y\n}\n",
    ),
    (
        "if",
        "(if ",
        "fn f(x: u32) -> u32 {\n    if x > 1 { x } else { 1 }\n}\n",
    ),
    (
        "while",
        "(while ",
        "fn f(x: u32) -> u32 {\n    let mut n = x;\n    while n > 0 {\n        n = n - 1;\n    }\n    n\n}\n",
    ),
    (
        "loop",
        "(loop",
        "fn f(x: u32) -> u32 {\n    let mut n = x;\n    loop {\n        if n == 0 {\n            break;\n        }\n        n = n - 1;\n    }\n    n\n}\n",
    ),
    (
        "break",
        "(break",
        "fn f(x: u32) -> u32 {\n    let mut n = x;\n    loop {\n        if n == 0 {\n            break;\n        }\n        n = n - 1;\n    }\n    n\n}\n",
    ),
    (
        "continue",
        "(continue",
        "fn f(x: u32) -> u32 {\n    let mut n = x;\n    while n > 0 {\n        n = n - 1;\n        if n == 3 {\n            continue;\n        }\n    }\n    n\n}\n",
    ),
    (
        "return",
        "(return ",
        "fn f(x: u32) -> u32 {\n    if x == 0 {\n        return 1;\n    }\n    x\n}\n",
    ),
    (
        "switch",
        "(switch ",
        "fn f(x: u32) -> u32 {\n    match x {\n        1 => 2,\n        2 => 3,\n        _ => 0,\n    }\n}\n",
    ),
    (
        "case",
        "(case ",
        "fn f(x: u32) -> u32 {\n    match x {\n        1 => 2,\n        2 => 3,\n        _ => 0,\n    }\n}\n",
    ),
    (
        "default",
        "(default",
        "fn f(x: u32) -> u32 {\n    match x {\n        1 => 2,\n        2 => 3,\n        _ => 0,\n    }\n}\n",
    ),
    (
        "borrow",
        "(borrow ",
        "fn g(x: &u32) -> u32 {\n    *x\n}\n\nfn f(x: u32) -> u32 {\n    g(&x)\n}\n",
    ),
    (
        "borrow-mut",
        "(borrow-mut ",
        "fn g(x: &mut u32) {\n    *x = 1;\n}\n\nfn f(x: u32) -> u32 {\n    let mut y = x;\n    g(&mut y);\n    y\n}\n",
    ),
    (
        "forget",
        "(forget ",
        "struct S {\n    a: u32,\n    b: u32,\n}\n\nfn f(s: S) {\n    core::mem::forget(s);\n}\n",
    ),
    (
        "field",
        "(field ",
        "struct S {\n    a: u32,\n    b: u32,\n}\n\nfn f(s: S) -> u32 {\n    s.a\n}\n",
    ),
    (
        "index",
        "(index ",
        "fn f(a: [u32; 4]) -> u32 {\n    a[1]\n}\n",
    ),
    ("deref", "(deref ", "fn f(x: &u32) -> u32 {\n    *x\n}\n"),
    (
        "addr-of",
        "(addr-of ",
        "fn f(x: u32) -> *const u32 {\n    &raw const x\n}\n",
    ),
    (
        "count",
        "(count ",
        "fn f(a: &[u8]) -> usize {\n    a.len()\n}\n",
    ),
    (
        "subslice",
        "(subslice ",
        "fn f(a: &[u8]) -> &[u8] {\n    &a[1..2]\n}\n",
    ),
    (
        "bytes",
        "(bytes ",
        "fn f(s: &str) -> &[u8] {\n    s.as_bytes()\n}\n",
    ),
    (
        "add.wrap",
        "(add.wrap ",
        "fn f(x: u32) -> u32 {\n    x.wrapping_add(1)\n}\n",
    ),
    (
        "add.trap",
        "(add.trap ",
        "fn f(x: u32) -> u32 {\n    x + 1\n}\n",
    ),
    (
        "add.sat",
        "(add.sat ",
        "fn f(x: u32) -> u32 {\n    x.saturating_add(1)\n}\n",
    ),
    (
        "sub.wrap",
        "(sub.wrap ",
        "fn f(x: u32) -> u32 {\n    x.wrapping_sub(1)\n}\n",
    ),
    (
        "sub.trap",
        "(sub.trap ",
        "fn f(x: u32) -> u32 {\n    x - 1\n}\n",
    ),
    (
        "sub.sat",
        "(sub.sat ",
        "fn f(x: u32) -> u32 {\n    x.saturating_sub(1)\n}\n",
    ),
    (
        "mul.wrap",
        "(mul.wrap ",
        "fn f(x: u32) -> u32 {\n    x.wrapping_mul(3)\n}\n",
    ),
    (
        "mul.trap",
        "(mul.trap ",
        "fn f(x: u32) -> u32 {\n    x * 3\n}\n",
    ),
    (
        "mul.sat",
        "(mul.sat ",
        "fn f(x: u32) -> u32 {\n    x.saturating_mul(3)\n}\n",
    ),
    (
        "div.trap",
        "(div.trap ",
        "fn f(x: i32, y: i32) -> i32 {\n    x / y\n}\n",
    ),
    (
        "rem.trap",
        "(rem.trap ",
        "fn f(x: i32, y: i32) -> i32 {\n    x % y\n}\n",
    ),
    (
        "shl.trap",
        "(shl.trap ",
        "fn f(x: u32, n: u32) -> u32 {\n    x << n\n}\n",
    ),
    (
        "shl.mask",
        "(shl.mask x n)",
        "fn f(x: i64, n: u32) -> i64 {\n    x.wrapping_shl(n)\n}\n",
    ),
    (
        "shr.trap",
        "(shr.trap ",
        "fn f(x: u32, n: u32) -> u32 {\n    x >> n\n}\n",
    ),
    (
        "shr.mask",
        "(shr.mask x n)",
        "fn f(x: u32, n: u32) -> u32 {\n    x.wrapping_shr(n)\n}\n",
    ),
    (
        "sar.trap",
        "(sar.trap ",
        "fn f(x: i32, n: u32) -> i32 {\n    x >> n\n}\n",
    ),
    (
        "sar.mask",
        "(sar.mask x n)",
        "fn f(x: i64, n: u32) -> i64 {\n    x.wrapping_shr(n)\n}\n",
    ),
    ("and", "(and ", "fn f(x: u32) -> u32 {\n    x & 3\n}\n"),
    ("or", "(or ", "fn f(x: u32) -> u32 {\n    x | 3\n}\n"),
    ("xor", "(xor ", "fn f(x: u32) -> u32 {\n    x ^ 3\n}\n"),
    ("not", "(not ", "fn f(x: u32) -> u32 {\n    !x\n}\n"),
    ("eq", "(eq ", "fn f(x: u32) -> bool {\n    x == 3\n}\n"),
    ("ne", "(ne ", "fn f(x: u32) -> bool {\n    x != 3\n}\n"),
    ("lt", "(lt ", "fn f(x: u32) -> bool {\n    x < 3\n}\n"),
    ("le", "(le ", "fn f(x: u32) -> bool {\n    x <= 3\n}\n"),
    ("gt", "(gt ", "fn f(x: u32) -> bool {\n    x > 3\n}\n"),
    ("ge", "(ge ", "fn f(x: u32) -> bool {\n    x >= 3\n}\n"),
    ("cast", "(cast ", "fn f(x: u32) -> u8 {\n    x as u8\n}\n"),
    (
        "cast.bits",
        "(cast.bits ",
        "fn f(x: f32) -> f32 {\n    let u = x.to_bits();\n    f32::from_bits(u)\n}\n",
    ),
    (
        "sizeof",
        "(sizeof ",
        "struct S {\n    a: u32,\n    b: u32,\n}\n\nfn f() -> usize {\n    core::mem::size_of::<S>()\n}\n",
    ),
    (
        "alignof",
        "(alignof ",
        "fn f() -> usize {\n    core::mem::align_of::<u32>()\n}\n",
    ),
    (
        "vreset!",
        "(vreset! ",
        "fn f(p: *mut u32) {\n    unsafe {\n        core::ptr::write_volatile(p, 1);\n    }\n}\n",
    ),
    (
        "unsafe",
        "(unsafe",
        "fn f(p: *mut u32) -> u32 {\n    unsafe { *p }\n}\n",
    ),
    (
        "make",
        "(make ",
        "struct S {\n    a: u32,\n    b: u32,\n}\n\nfn f(x: u32) -> S {\n    S { a: x, b: x }\n}\n",
    ),
    (
        "tag",
        "(tag ",
        "enum E {\n    A,\n    B(u32),\n}\n\nfn f(e: E) -> u32 {\n    match e {\n        E::A => 0,\n        E::B(x) => x,\n    }\n}\n",
    ),
    (
        "include-bytes",
        "(include-bytes ",
        "fn f() -> &'static [u8; 2] {\n    include_bytes!(\"two.bin\")\n}\n",
    ),
    (
        "repeat",
        "(repeat ",
        "fn f() -> [u8; 4] {\n    [1u8; 4]\n}\n",
    ),
    (
        "?",
        "(? ",
        "fn g(x: u32) -> Result<u32, u32> {\n    Ok(x)\n}\n\nfn f(x: u32) -> Result<u32, u32> {\n    let y = g(x)?;\n    Ok(y)\n}\n",
    ),
    (
        "some?",
        "(some? ",
        "fn f(o: Option<u32>) -> bool {\n    o.is_some()\n}\n",
    ),
    (
        "if-some",
        "(if-some ",
        "fn f(o: Option<u32>) -> u32 {\n    if let Some(x) = o { x } else { 0 }\n}\n",
    ),
    (
        "reset!",
        "^{:order :release, :rust/ordering :release} (reset! A x)",
        "use core::sync::atomic::{AtomicU32, Ordering};\nstatic A: AtomicU32 = AtomicU32::new(0);\npub fn f(x: u32) {\n    A.store(x, Ordering::Release);\n}\n",
    ),
    (
        "reset-vals!",
        "^{:order :acq-rel, :rust/ordering :acq-rel} (reset-vals! (deref r) x)",
        "use core::sync::atomic::{AtomicU32, Ordering};\npub fn f(r: &AtomicU32, x: u32) -> u32 {\n    r.swap(x, Ordering::AcqRel)\n}\n",
    ),
    (
        "compare-and-set-vals!",
        "^{:order :acq-rel, :rust/ordering :acq-rel, :rust/failure :acquire, :rust/weak true} (compare-and-set-vals! (deref r) a x)",
        "use core::sync::atomic::{AtomicU32, Ordering};\npub fn f(r: &AtomicU32, a: u32, x: u32) -> bool {\n    r.compare_exchange_weak(a, x, Ordering::AcqRel, Ordering::Acquire).is_ok()\n}\n",
    ),
    (
        "swap-vals!",
        "(field ^{:order :relaxed, :rust/ordering :relaxed} (swap-vals! A add.wrap 1) 0)",
        "use core::sync::atomic::{AtomicU32, Ordering};\nstatic A: AtomicU32 = AtomicU32::new(0);\npub fn f() -> u32 {\n    A.fetch_add(1, Ordering::Relaxed)\n}\n",
    ),
    (
        "asm",
        "(asm {:volatile true} [(out \"=r\" y), (in \"r\" x), (clobber \"memory\")] \"addi %0, %1, 1\")",
        "pub fn f(x: u32) -> u32 {\n    let mut y: u32 = 0;\n    unsafe {\n        core::arch::asm!(\"addi {0}, {1}, 1\", lateout(reg) y, in(reg) x);\n    }\n    y\n}\n",
    ),
    (
        "offsetof",
        "(offsetof S b)",
        "pub struct S {\n    pub a: u32,\n    pub b: u32,\n}\n\npub fn f() -> usize {\n    core::mem::offset_of!(S, b)\n}\n",
    ),
];

#[test]
fn a_noted_masked_shift_is_read_back_and_a_stray_note_warns() {
    let dir = scratch_dir("export-noted-shift");
    let source = "fn f(x: u32, n: u32) -> u32 {\n    /* cap:origin rust shr.mask */ (x >> (n & 31))\n}\n\
        fn g(x: i64, n: u32) -> i64 {\n    let y = /* cap:origin rust sar.mask */ x;\n    /* cap:origin rust sar.mask */ (y >> (n & 63))\n}\n";
    let path = write(&dir, "noted.rs", source);
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(shr.mask x n)"), "{}", r.stdout);
    assert!(r.stdout.contains("(sar.mask y n)"), "{}", r.stdout);
    assert!(!r.stdout.contains(":origin"), "{}", r.stdout);
    assert_eq!(r.stderr.matches("warning[W018]").count(), 1, "{}", r.stderr);
    assert!(r.stderr.contains("noted.rs:5:13"), "{}", r.stderr);
    let (rust, back) = round_trip(&dir, "noted", &r.stdout);
    assert!(rust.contains("(x).wrapping_shr(n)"), "{rust}");
    assert!(!rust.contains("cap:origin"), "{rust}");
    assert_eq!(forms(&back), forms(&r.stdout), "the Rust:\n{rust}");
}

pub fn round_trip_rows(table: &str, lang: &str) -> Vec<String> {
    keyed_rows(table, ":round-trips [", lang)
}

fn keyed_rows(table: &str, key: &str, lang: &str) -> Vec<String> {
    table
        .lines()
        .filter(|l| l.starts_with("(construct "))
        .filter(|l| {
            l.split(key)
                .nth(1)
                .and_then(|r| r.split(']').next())
                .is_some_and(|r| r.split_whitespace().any(|w| w == lang))
        })
        .map(|l| {
            l["(construct ".len()..]
                .split(' ')
                .next()
                .unwrap()
                .to_string()
        })
        .collect()
}

#[test]
fn each_c_family_row_round_trips_in_rust() {
    let table = std::fs::read_to_string(here().join("../../../tables/lisp/c-family.lisp")).unwrap();
    let mut rows = round_trip_rows(&table, ":rust");
    rows.extend(keyed_rows(&table, ":lowered [", ":rust"));
    let mut cases: Vec<String> = RUST_LAWS.iter().map(|c| c.0.to_string()).collect();
    rows.sort();
    cases.sort();
    assert_eq!(
        rows, cases,
        "c-family.lisp's `:round-trips` and `:lowered` against RUST_LAWS"
    );
    let dir = scratch_dir("export-laws");
    write(&dir, "two.bin", "hi");
    for (k, (head, want, source)) in RUST_LAWS.iter().enumerate() {
        let name = format!("law{k}");
        let path = write(&dir, &format!("{name}.rs"), source);
        let r = rustc(&dir, &["import", &path], "");
        assert_eq!(r.status, 0, "{head}: {}", r.stderr);
        assert!(
            r.stdout.contains(want),
            "{head}: no `{want}`:\n{}",
            r.stdout
        );
        let (rust, back) = round_trip(&dir, &name, &r.stdout);
        assert_eq!(forms(&back), forms(&r.stdout), "{head}: the Rust:\n{rust}");
    }
}

const ATOMICS: &str = "use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};\n\
static A: AtomicU32 = AtomicU32::new(0);\n\
static F: AtomicBool = AtomicBool::new(false);\n\
pub struct S { pub n: AtomicU32, pub k: u8 }\n\
pub fn f(x: u32) -> u32 {\n\
    A.store(x, Ordering::Release);\n\
    A.load(Ordering::Acquire)\n\
}\n\
pub fn g(r: &AtomicU32, x: u32) -> u32 {\n\
    let old = r.swap(x, Ordering::SeqCst);\n\
    let a = r.fetch_add(1, Ordering::Relaxed);\n\
    let ok = r.compare_exchange(a, x, Ordering::AcqRel, Ordering::Acquire).is_ok();\n\
    while r.compare_exchange_weak(a, x, Ordering::SeqCst, Ordering::Relaxed).is_err() {}\n\
    F.fetch_or(true, Ordering::SeqCst);\n\
    let l = AtomicU32::new(3);\n\
    l.store(old, core::sync::atomic::Ordering::SeqCst);\n\
    if ok { old } else { a + l.load(Ordering::SeqCst) }\n\
}\n\
pub fn h(s: &S) -> u32 {\n\
    match s.n.compare_exchange(1, 2, Ordering::SeqCst, Ordering::SeqCst) {\n\
        Ok(v) => v,\n\
        Err(e) => e,\n\
    }\n\
}\n\
pub fn k(x: u32) {\n\
    A.store(x, Ordering::SeqCst)\n\
}\n\
pub fn mk(x: u32) -> u32 {\n\
    let s = S { n: AtomicU32::new(x), k: 1 };\n\
    s.n.fetch_sub(1, Ordering::AcqRel) + s.n.fetch_xor(3, Ordering::Release) + s.n.fetch_and(3, Ordering::SeqCst)\n\
}\n\
";

const SEQ_CST_LOADS: &str = "use core::sync::atomic::{AtomicU32, Ordering};\n\
static A: AtomicU32 = AtomicU32::new(0);\n\
pub struct S {\n\
    pub n: AtomicU32,\n\
    pub k: u32,\n\
}\n\
impl S {\n\
    pub fn get(&self) -> u32 {\n\
        self.n.load(Ordering::SeqCst)\n\
    }\n\
}\n\
pub fn f() -> u32 {\n\
    A.load(Ordering::SeqCst)\n\
}\n\
pub fn g(r: &AtomicU32) -> u32 {\n\
    r.load(Ordering::SeqCst)\n\
}\n\
pub fn h(s: &S) -> u32 {\n\
    s.n.load(Ordering::SeqCst) + s.k\n\
}\n\
pub fn p(r: &u32, q: &&u32) -> u32 {\n\
    *r + **q\n\
}\n\
pub fn c(r: &AtomicU32) -> bool {\n\
    r.compare_exchange(1, 2, Ordering::SeqCst, Ordering::SeqCst).is_ok()\n\
}\n\
";

#[test]
fn atomics_come_back_with_their_orderings() {
    let dir = scratch_dir("export-atomics");
    let path = write(&dir, "at.rs", ATOMICS);
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    for want in [
        "(def ^{:private true} A (atom u32) 0)",
        "(record S [n (atom u32), k u8])",
        "^{:order :release, :rust/ordering :release} (reset! A x)",
        "^{:order :acquire, :rust/ordering :acquire} (deref A)",
        "(field ^{:order :relaxed, :rust/ordering :relaxed} (swap-vals! (deref r) add.wrap 1) 0)",
        "(let [l (the (atom u32) 3)]",
        "(make (result u32 u32) [:ok (field _c1 1)])",
        "^{:rust/failure :relaxed, :rust/weak true} (compare-and-set-vals!",
        "(field (swap-vals! F or true) 0)",
        "(add.trap a (deref l))",
        "(make S {:n x, :k 1})",
    ] {
        assert!(r.stdout.contains(want), "no `{want}`:\n{}", r.stdout);
    }
    let (rust, back) = round_trip(&dir, "at", &r.stdout);
    assert_eq!(forms(&back), forms(&r.stdout), "the Rust:\n{rust}");
    for want in [
        "static A: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);",
        "A.load(core::sync::atomic::Ordering::Acquire)",
        "r.compare_exchange_weak(a, x, core::sync::atomic::Ordering::SeqCst, core::sync::atomic::Ordering::Relaxed)",
        "let l: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(3);",
        "S { n: core::sync::atomic::AtomicU32::new(x), k: 1 }",
        "s.n.fetch_sub(1, core::sync::atomic::Ordering::AcqRel)",
    ] {
        assert!(rust.contains(want), "no `{want}`:\n{rust}");
    }
    assert!(!r.stdout.contains(":seq-cst"), "{}", r.stdout);
    let path = write(&dir, "ld.rs", SEQ_CST_LOADS);
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(!r.stdout.contains(":rust/"), "{}", r.stdout);
    let (rust, back) = round_trip(&dir, "ld", &r.stdout);
    assert_eq!(forms(&back), forms(&r.stdout), "the Rust:\n{rust}");
    for want in [
        "self.n.load(core::sync::atomic::Ordering::SeqCst)",
        "A.load(core::sync::atomic::Ordering::SeqCst)",
        "r.load(core::sync::atomic::Ordering::SeqCst)",
        "s.n.load(core::sync::atomic::Ordering::SeqCst)",
        "((*r) + (*(*q)))",
        "r.compare_exchange(1, 2, core::sync::atomic::Ordering::SeqCst, core::sync::atomic::Ordering::SeqCst)",
    ] {
        assert!(rust.contains(want), "no `{want}`:\n{rust}");
    }
    let lisp = "(ns nm {:edition 2024})\n(def A (atom u32) 0)\n(defn k [x u32] u32\n  (reset! A x)\n  (reset-vals! A x))\n";
    let input = write(&dir, "nm.lisp", lisp);
    let r = rustc(&dir, &["export", &input], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("A.swap(x, core::sync::atomic::Ordering::SeqCst)"),
        "{}",
        r.stdout
    );
    {
        let (source, why) = (
            "use core::sync::atomic::{AtomicU32, Ordering};\npub fn f(a: &AtomicU32, o: Ordering) -> u32 { a.load(o) }\n",
            "an atomic ordering not written as `Ordering::X`",
        );
        let path = write(&dir, "x.rs", source);
        let r = rustc(&dir, &["import", &path], "");
        assert_ne!(r.status, 0, "{source}");
        assert!(r.stderr.contains(why), "{}", r.stderr);
    }
    let path = write(
        &dir,
        "own.rs",
        "use core::cmp::Ordering;\npub struct AtomicU32 { pub v: u32 }\nimpl AtomicU32 {\n    pub fn load(&self, k: u32) -> u32 { self.v + k }\n}\npub fn f(a: &AtomicU32) -> u32 { a.load(1) }\npub fn g(a: u32, b: u32) -> bool { a.cmp(&b) == Ordering::Less }\n",
    );
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(AtomicU32.load a 1)"), "{}", r.stdout);
    assert!(!r.stdout.contains("(atom "), "{}", r.stdout);
}

const MACROS: &str = "use core::arch::asm;\n\
pub struct P { pub a: u32, pub b: u32 }\n\
pub fn f(x: u32) -> u32 {\n\
    let mut y: u32 = 0;\n\
    let mut z: u32 = x;\n\
    unsafe {\n\
        asm!(\"add {0}, {1}, {1}\", \"mv {t}, {0} # 100%\", out(reg) y, in(reg) x, t = inout(reg) z, options(nostack));\n\
    }\n\
    y + z\n\
}\n\
pub fn g() {\n\
    unsafe {\n\
        core::arch::asm!(\"nop\", options(nomem, nostack, preserves_flags));\n\
        asm!(\"fence {{}}\");\n\
    }\n\
}\n\
pub fn h() -> usize {\n\
    core::mem::offset_of!(P, b)\n\
}\n\
";

#[test]
fn asm_and_offset_of_come_back() {
    let dir = scratch_dir("export-macros");
    let path = write(&dir, "am.rs", MACROS);
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    for want in [
        "(asm {:volatile true, :rust/options [:nostack]} [(out \"=&r\" y), (in \"r\" x), (out t \"+r\" z), (clobber \"memory\")] \"add %0, %2, %2\\nmv %[t], %0 # 100%%\")",
        "(asm {:volatile true, :rust/options [:nostack :preserves_flags]} [] \"nop\")",
        "(asm {:volatile true} [(clobber \"memory\")] \"fence {}\")",
        "(offsetof P b)",
    ] {
        assert!(r.stdout.contains(want), "no `{want}`:\n{}", r.stdout);
    }
    assert!(!r.stdout.contains("(import core.arch"), "{}", r.stdout);
    let (rust, back) = round_trip(&dir, "am", &r.stdout);
    assert_eq!(forms(&back), forms(&r.stdout), "the Rust:\n{rust}");
    for want in [
        "core::arch::asm!(\"add {0}, {1}, {1}\\nmv {t}, {0} # 100%\", out(reg) y, in(reg) x, t = inout(reg) z, options(nostack))",
        "core::arch::asm!(\"nop\", options(nomem, nostack, preserves_flags))",
        "core::arch::asm!(\"fence {{}}\")",
        "core::mem::offset_of!(P, b)",
    ] {
        assert!(rust.contains(want), "no `{want}`:\n{rust}");
    }
    for (source, why) in [
        (
            "pub fn f() -> u32 {\n    let mut y: u32 = 0;\n    unsafe { core::arch::asm!(\"li a0, 1\", out(\"a0\") y); }\n    y\n}\n",
            "an explicit register",
        ),
        (
            "pub fn f() {\n    unsafe { core::arch::asm!(\"li {0}, 1\", out(reg) _); }\n}\n",
            "of `_` or with `=>`",
        ),
        (
            "pub fn f(x: u32) {\n    unsafe { core::arch::asm!(\"mv {0:x}, {0}\", in(reg) x); }\n}\n",
            "template modifier",
        ),
        (
            "pub fn f() {\n    unsafe { core::arch::asm!(\"call {0}\", sym f); }\n}\n",
            "the `asm!` operand `sym`",
        ),
    ] {
        let path = write(&dir, "x.rs", source);
        let r = rustc(&dir, &["import", &path], "");
        assert_ne!(r.status, 0, "{source}");
        assert!(r.stderr.contains(why), "{}", r.stderr);
    }
}

const MODULE_GENERIC: &str = "mod m {\n\
    pub struct Q<T> {\n\
        pub a: T,\n\
    }\n\
    impl<T: Copy> Q<T> {\n\
        pub fn get(&self) -> T {\n\
            self.a\n\
        }\n\
    }\n\
}\n\
pub fn f(x: u8) -> u8 {\n\
    let q = m::Q { a: x };\n\
    q.get()\n\
}\n\
";

#[test]
fn a_generic_struct_in_an_inline_module_makes_instances() {
    let dir = scratch_dir("export-module-generic");
    let path = write(&dir, "gm.rs", MODULE_GENERIC);
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    for want in [
        "(record _RINtNtC2gm1m1QhE {:rust/instance (instance m.Q u8)} [a u8])",
        "(make _RINtNtC2gm1m1QhE {:a x})",
        "(_RNvMNtC2gm1mINtNtC2gm1m1QhE3get (borrow q))",
    ] {
        assert!(r.stdout.contains(want), "no `{want}`:\n{}", r.stdout);
    }
}

const INLINE_MODULE: &str = "pub fn top(x: u32) -> u32 {\n\
    x + 1\n\
}\n\
\n\
pub mod m {\n\
    pub struct T {\n\
        pub v: u32,\n\
    }\n\
\n\
    pub const N: usize = 2;\n\
\n\
    pub struct S {\n\
        pub t: T,\n\
        pub ts: [T; N],\n\
        pub o: Option<T>,\n\
    }\n\
\n\
    pub enum E {\n\
        A,\n\
        B,\n\
    }\n\
\n\
    pub enum V {\n\
        One(T),\n\
        Two(u32),\n\
    }\n\
\n\
    pub static Z: T = T { v: 3 };\n\
\n\
    impl T {\n\
        pub fn new(v: u32) -> Self {\n\
            Self { v }\n\
        }\n\
        pub fn twice(&self) -> T {\n\
            let x: T = T::new(self.v * 2);\n\
            x\n\
        }\n\
    }\n\
\n\
    pub fn pick(e: E) -> u32 {\n\
        match e {\n\
            E::A => 1,\n\
            E::B => super::top(2),\n\
        }\n\
    }\n\
\n\
    pub fn payload(v: V) -> u32 {\n\
        match v {\n\
            V::One(t) => t.v,\n\
            V::Two(n) => n,\n\
        }\n\
    }\n\
\n\
    pub mod n {\n\
        pub fn up(s: &super::S) -> u32 {\n\
            s.t.v\n\
        }\n\
    }\n\
}\n\
\n\
pub fn use_it(s: &m::S) -> u32 {\n\
    m::n::up(s) + m::Z.v\n\
}\n\
";

#[test]
fn an_inline_module_comes_back_in_its_mod() {
    let dir = scratch_dir("export-inline-module");
    let path = write(&dir, "im.rs", INLINE_MODULE);
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    for want in [
        "(record m.S [t m.T, ts (array m.T m.N), o (option m.T)])",
        "(variant m.V [One [0 m.T], Two [0 u32]])",
        "(def m.Z m.T (make m.T {:v 3}))",
        "(declare m.T.twice [self (lease read m.T)] m.T)",
        "(let [x (the m.T (m.T.new (mul.trap (field self v) 2)))]",
        "(case m.E.A",
        "(declare m.n.up [s (lease read m.S)] u32)",
    ] {
        assert!(r.stdout.contains(want), "no `{want}`:\n{}", r.stdout);
    }
    let (rust, back) = round_trip(&dir, "im", &r.stdout);
    assert_eq!(forms(&back), forms(&r.stdout), "the Rust:\n{rust}");
    for want in [
        "pub mod m {",
        "impl T {",
        "pub static Z: T = T { v: 3 };",
        "E::B => crate::top(2),",
        "pub fn up(s: &crate::m::S) -> u32 {",
        "(m::n::up(s) + m::Z.v)",
    ] {
        assert!(rust.contains(want), "no `{want}`:\n{rust}");
    }
    assert_eq!(rust.matches("pub mod m").count(), 1, "{rust}");
    assert!(!rust.contains("impl m"), "{rust}");
    let path = write(
        &dir,
        "ms.rs",
        "pub mod q {\n    pub fn a() -> u32 {\n        1\n    }\n    pub static Z: u32 = 4;\n}\npub struct T {\n    pub b: u32,\n}\npub fn f() -> u32 {\n    q::Z\n}\n",
    );
    let r = rustc(&dir, &["import", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let (rust, back) = round_trip(&dir, "ms", &r.stdout);
    assert_eq!(forms(&back), forms(&r.stdout), "the Rust:\n{rust}");
    assert_eq!(rust.matches("pub mod q").count(), 1, "{rust}");
}

#[test]
fn rust2024_forms_export_cleanly() {
    let dir = scratch_dir("export-rust2024");
    let lisp = r#"(ns r2024)
(union Bits {:repr :c} [i i32, f f32])
(trait Greeter {:super [Clone]} [(typename T)]
  (declare-type Output)
  (declare greet [self (lease read Self), x T] u32))
(impl {:trait (instance Greeter u32), :for Bits} []
  (deftype Output u32)
  (defn greet [self (lease read Self), x u32] u32
    x))
(template Fixed {:kind :class} [(typename T) (const-param N usize)]
  (record Fixed [buf (array T N)]))
(defmacro-rules my_id [[ [($x :expr)] [$x] ]])
(defn use_rust2024 {:async true} [
    obj (lease read (dyn Greeter)),
    p (pinned (lease write u32)),
    s (shared u32),
    w (weak u32),
    a (lease read (atom u32)),
    xs (slice u32)
] (impl-trait Clone)
  (let [f (lambda {:move true} [v u32] u32 (add.wrap v 1))]
    (for-iter x xs
      (atomic-store a x {:order :release}))
    (let-pat [:some v] (make (option u32) 1) (return 0))
    (let [fut (async-block {:move true} (await (f v)))]
      (let [g (gen-block (yield v))]
        (atomic-fence :acquire)
        (compiler-fence :release)
        (let [old (atomic-rmw :add a 1 {:order :acq-rel})]
          (let [cur (atomic-load a {:order :relaxed})]
            (catch-unwind (lambda [] [] unit (panic "boom")))
            (add.wrap old cur)))))))
"#;
    let input = write(&dir, "r2024.lisp", lisp);
    let out = dir.join("r2024.rs");
    let r = rustc(&dir, &["export", &input, "-o", out.to_str().unwrap()], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let rust = std::fs::read_to_string(&out).unwrap();
    for want in [
        "pub union Bits {",
        "pub trait Greeter<T>: Clone {",
        "type Output;",
        "fn greet(&self, x: T) -> u32;",
        "impl Greeter<u32> for Bits {",
        "type Output = u32;",
        "pub struct Fixed<T, const N: usize> {",
        "macro_rules! my_id {",
        "($x:expr) => {$x};",
        "pub async fn use_rust2024(",
        "&dyn Greeter",
        "core::pin::Pin<&mut u32>",
        "std::sync::Arc<u32>",
        "std::sync::Weak<u32>",
        "-> impl Clone",
        "move |v: u32| -> u32",
        "for x in xs {",
        "a.store(x, core::sync::atomic::Ordering::Release)",
        "let Some(v) = Some(1) else {",
        "async move {",
        ".await",
        "gen {",
        "(yield v)",
        "core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire)",
        "core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::Release)",
        "a.fetch_add(1, core::sync::atomic::Ordering::AcqRel)",
        "a.load(core::sync::atomic::Ordering::Relaxed)",
        "std::panic::catch_unwind(",
        "panic!(\"boom\")",
    ] {
        assert!(rust.contains(want), "missing `{want}` in:\n{rust}");
    }
}
