// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{here, rustc, scratch_dir, write};
use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;

fn inputs() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(here().join("data"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".rs"))
        .map(|n| n.trim_end_matches(".rs").to_string())
        .collect();
    v.sort();
    v
}

fn parse(name: &str) -> String {
    let data = here().join("data");
    let file = format!("{name}.rs");
    let mut args = vec!["parse", file.as_str()];
    if name.ends_with("-2021") {
        args.extend(["--edition", "2021"]);
    }
    let r = rustc(&data, &args, "");
    assert_eq!(r.status, 0, "{name}.rs: {}", r.stderr);
    r.stdout
}

pub fn read_back(text: &str) -> u64 {
    let dir = scratch_dir("read-back");
    let path = dir.join("out.lisp");
    std::fs::write(&path, text).unwrap();
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let input = Input::new(&mut system, file, None, 16).ok().unwrap();
    let mut reader = Reader::new(input, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, dir.to_str().unwrap().as_bytes(), 16)
        .ok()
        .unwrap();
    match reader.file(&mut system, &mut nodes) {
        Ok(n) => n,
        Err(_) => panic!(
            "the output does not read back as LISP at line {}:\n{text}",
            reader.at.line
        ),
    }
}

#[test]
fn each_file_gives_its_golden() {
    let mut failures = Vec::new();
    for name in inputs() {
        let out = parse(&name);
        read_back(&out);
        let golden = here().join("data").join(format!("{name}.lisp"));
        let expected = std::fs::read_to_string(&golden).unwrap_or_default();
        if out != expected {
            failures.push(format!("data/{name}.lisp differs; the output is:\n{out}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn mutual_recursion_declares_both_before_either_body() {
    let out = parse("even");
    let at = |s: &str| out.find(s).unwrap_or_else(|| panic!("no `{s}` in:\n{out}"));
    let first_body = at("(defn is_even").min(at("(defn is_odd"));
    assert!(at("(declare is_even") < first_body);
    assert!(at("(declare is_odd") < first_body);
    assert!(at("(ns even") < at("(declare is_even"));
}

fn long_source() -> String {
    let mut s = String::new();
    for i in 0..1000 {
        s.push_str(&format!(
            "pub fn f{i}(x: u32) -> u32 {{\n    f{}(x + 1)\n}}\n",
            (i + 1) % 1000
        ));
    }
    s
}

#[test]
fn piped_input_is_replayed_through_the_spill() {
    let dir = scratch_dir("spill");
    let source = long_source();
    assert!(source.len() > 3 * 8192);
    let path = crate::write(&dir, "long.rs", &source);
    let from_file = rustc(&dir, &["parse", "--window-pages", "2", &path], "");
    assert_eq!(from_file.status, 0, "{}", from_file.stderr);
    let piped = rustc(
        &dir,
        &["parse", "--window-pages", "2", "--spill", "spill.bin"],
        &source,
    );
    assert_eq!(piped.status, 0, "{}", piped.stderr);
    assert_eq!(
        piped
            .stdout
            .replace("\"<stdin>\"", "\"F\"")
            .replace("(ns stdin", "(ns long"),
        from_file.stdout.replace(&format!("\"{path}\""), "\"F\"")
    );
    assert!(piped.stdout.contains("(declare f999"));
    assert!(std::fs::metadata(dir.join("spill.bin")).unwrap().len() > 0);
    read_back(&piped.stdout);
}

#[test]
fn piped_input_beyond_the_window_needs_a_spill() {
    let dir = scratch_dir("no-spill");
    let r = rustc(&dir, &["parse", "--window-pages", "2"], &long_source());
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("[C003]"), "{}", r.stderr);
    let r = rustc(&dir, &["parse"], "fn a() { b() }\nfn b() { a() }\n");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(declare b") && r.stdout.contains("(defn a"));
}

#[test]
fn import_runs_the_parse_pass_then_the_type_pass() {
    let dir = scratch_dir("import");
    let source = "fn f() -> u64 { let x = 1; x }\n";
    let a = rustc(&dir, &["import"], source);
    let b = rustc(&dir, &["parse"], source);
    let c = rustc(&dir, &[], source);
    assert_eq!(a.status, 0, "{}", a.stderr);
    assert_eq!(a.stdout, c.stdout);
    assert!(b.stdout.contains("(let [x 1]"), "{}", b.stdout);
    assert!(a.stdout.contains("(let [x (the u64 1)]"), "{}", a.stdout);
}

#[test]
fn output_goes_to_a_file_with_o() {
    let dir = scratch_dir("output");
    let r = rustc(&dir, &["parse", "-o", "out.lisp"], "fn f() {}\n");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.is_empty());
    let text = std::fs::read_to_string(dir.join("out.lisp")).unwrap();
    assert!(text.contains("(defn f {:private true} [] unit"));
}

#[test]
fn no_struct_literal_in_a_condition() {
    let dir = scratch_dir("no-struct");
    let out = crate::convert(
        &dir,
        "struct B { x: u32 }\n\
         fn f(a: B, n: u32) {\n\
         if n == N { }\n\
         while n == N { }\n\
         match n { _ => {} }\n\
         if a.x == (B { x: 1 }).x { }\n\
         if g(B { x: 1 }) { }\n\
         let b = B { x: 2 };\n\
         }\n",
        &[],
    );
    read_back(&out);
    assert!(out.contains("(if (eq n N)"), "{out}");
    assert!(out.contains("(while (eq n N)"), "{out}");
    assert!(out.contains("(field (make B {:x 1}) x)"), "{out}");
    assert!(out.contains("(g (make B {:x 1}))"), "{out}");
    assert!(out.contains("(let [b (make B {:x 2})]"), "{out}");
}

#[test]
fn a_fn_type_s_parameter_names_are_dropped() {
    let dir = scratch_dir("fn-names");
    let path = write(
        &dir,
        "f.rs",
        "pub fn call(f: fn(x: u32, _: u8) -> u32, g: fn(u16)) -> u32 { f(1, 2) }\n",
    );
    let r = rustc(&dir, &["parse", &path], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(fn [u32 u8] u32)"), "{}", r.stdout);
    assert!(r.stdout.contains("(fn [u16] unit)"), "{}", r.stdout);
    let _ = std::fs::remove_dir_all(&dir);
}
