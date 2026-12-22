// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{rustc, scratch_dir, write};

fn read(source: &str, edition: &str) -> (i32, String, String) {
    let dir = scratch_dir(&format!("edition-{edition}"));
    let path = write(&dir, "e.rs", source);
    let r = rustc(&dir, &["parse", "--edition", edition, &path], "");
    (r.status, r.stdout, r.stderr)
}

fn accepted(source: &str, edition: &str) -> String {
    let (status, out, err) = read(source, edition);
    assert_eq!(status, 0, "{edition}: {source:?}: {err}");
    out
}

fn refused(source: &str, edition: &str, message: &str) {
    let (status, _, err) = read(source, edition);
    assert_eq!(status, 1, "{edition}: {source:?} should be refused");
    assert!(
        err.contains("[X006]") && err.contains(message),
        "{edition}: {source:?}: wanted {message:?}, got {err}"
    );
}

const PLAIN_EXTERN: &str = "extern \"C\" { fn abs(x: i32) -> i32; }";
const UNSAFE_EXTERN: &str = "unsafe extern \"C\" { fn abs(x: i32) -> i32; }";
const BARE_ATTRIBUTE: &str = "#[no_mangle] pub fn f() {}";
const UNSAFE_ATTRIBUTE: &str = "#[unsafe(export_name = \"g\")] pub fn f() {}";
const GEN: &str = "fn f(gen: u32) -> u32 { gen }";
const CHAIN: &str = "fn f(o: Option<u32>) { if let Some(x) = o && x > 1 { } }";
const GUARDED: &str = "fn f() { g(#\"x\"#) }";
const UNSAFE_FN: &str = "unsafe fn f(p: *const u8) -> u8 { *p }";

#[test]
fn edition_2024_rules() {
    let dir = scratch_dir("edition-default");
    let path = write(&dir, "e.rs", PLAIN_EXTERN);
    let r = rustc(&dir, &["parse", &path], "");
    assert!(
        r.status == 1 && r.stderr.contains("unsafe extern"),
        "{}",
        r.stderr
    );
    refused(PLAIN_EXTERN, "2024", "edition 2024 needs `unsafe extern`");
    let out = accepted(UNSAFE_EXTERN, "2024");
    assert!(out.contains("(extern abs {:abi :c} [x i32] i32)"), "{out}");
    refused(
        BARE_ATTRIBUTE,
        "2024",
        "edition 2024 needs `#[unsafe(no_mangle)]`",
    );
    let out = accepted(UNSAFE_ATTRIBUTE, "2024");
    assert!(out.contains("{:export_name \"g\"}"), "{out}");
    refused(GEN, "2024", "found `gen`");
    let out = accepted(CHAIN, "2024");
    assert!(
        out.contains("(if (if (let? (Some x) o) (gt x 1) false)"),
        "{out}"
    );
    refused(GUARDED, "2024", "reserved (guarded strings)");
    let out = accepted(UNSAFE_FN, "2024");
    assert!(!out.contains("(unsafe {"), "{out}");
    assert!(out.contains("{:edition 2024}"), "{out}");
}

#[test]
fn edition_2021_rules() {
    let out = accepted(PLAIN_EXTERN, "2021");
    assert!(out.contains("(extern abs {:abi :c} [x i32] i32)"), "{out}");
    accepted(UNSAFE_EXTERN, "2021");
    let out = accepted(BARE_ATTRIBUTE, "2021");
    assert!(out.contains("{:no_mangle true}"), "{out}");
    accepted(UNSAFE_ATTRIBUTE, "2021");
    let out = accepted(GEN, "2021");
    assert!(out.contains("[gen u32]"), "{out}");
    refused(CHAIN, "2021", "a `let` chain needs edition 2024");
    let (status, _, err) = read(GUARDED, "2021");
    assert!(status == 1 && !err.contains("guarded"), "{err}");
    let out = accepted(UNSAFE_FN, "2021");
    assert!(
        out.contains("(unsafe {:safety \"the body of an unsafe fn (edition 2021)\"}"),
        "{out}"
    );
    assert!(out.contains("{:edition 2021}"), "{out}");
}

#[test]
fn let_chains_in_any_position() {
    let later = accepted(
        "fn f(a: bool, o: Option<u32>) { if a && let Some(x) = o && x > 1 { } }",
        "2024",
    );
    assert!(out_has(&later, "(let? "), "{later}");
    let parens = accepted(
        "fn f(a: bool, b: bool, o: Option<u32>) { if let Some(x) = o && (a || b) { } }",
        "2024",
    );
    assert!(out_has(&parens, "(if a true b)"), "{parens}");
    accepted(
        "fn f(o: Option<u32>) { while let Some(x) = o && x > 1 { } }",
        "2024",
    );
    refused(
        "fn f(a: bool, o: Option<u32>) { if let Some(x) = o || a { } }",
        "2024",
        "a `let` chain cannot use `||`",
    );
    refused(
        "fn f(o: Option<u32>) -> bool { let y = let Some(x) = o; y }",
        "2024",
        "`let` is an expression only in an `if` or `while` condition",
    );
    refused(
        "fn f(o: Option<u32>) { if g(let Some(x) = o) { } }",
        "2024",
        "found `let`",
    );
    refused(
        "fn f(a: bool, o: Option<u32>) { if a && let Some(x) = o { } }",
        "2021",
        "a `let` chain needs edition 2024",
    );
}

fn out_has(out: &str, text: &str) -> bool {
    out.contains(text)
}
