// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;
use std::process::Command;

use crate::{cap_test, scratch_dir};

#[test]
fn ebnf_coverage_passes_when_every_non_lexical_rule_has_parse_fn() {
    let dir = scratch_dir("ebnf-ok");
    let grammar = dir.join("grammar.ebnf");
    let parser = dir.join("parser.rs");
    fs::write(
        &grammar,
        "(* Sample grammar *)\n\
         program = { stmt } ;\n\
         stmt = assign-stmt | \"halt\" ;\n\
         assign-stmt = IDENT , \"=\" , NUMBER ;\n\
         space = \" \" | \"\t\" ;\n\
         line = \";\" , { any - LF } ;\n\
         IDENT = letter , { letter } ;\n",
    )
    .unwrap();
    fs::write(
        &parser,
        "// parser\n\
         pub struct Parser;\n\
         impl Parser {\n\
             pub fn parse_assign_stmt(&mut self) {}\n\
             pub fn parse_expr_bp(&mut self, _min_bp: u8) {}\n\
             pub fn parse_program(&mut self) {}\n\
             pub fn parse_stmt(&mut self) {}\n\
         }\n",
    )
    .unwrap();

    let r = cap_test(
        &dir,
        &[
            "ebnf",
            grammar.to_str().unwrap(),
            parser.to_str().unwrap(),
        ],
    );
    assert_eq!(r.status, 0, "stdout: {}\nstderr: {}", r.stdout, r.stderr);
    assert!(r.stdout.contains("(ebnf-ok"), "{}", r.stdout);
    assert!(r.stdout.contains(":checked 3"), "{}", r.stdout);
}

#[test]
fn ebnf_coverage_fails_on_planted_missing_parse_rule() {
    let dir = scratch_dir("ebnf-missing");
    let grammar = dir.join("grammar.ebnf");
    let parser = dir.join("parser.rs");
    fs::write(
        &grammar,
        "program = { stmt } ;\n\
         stmt = \"halt\" | return-stmt ;\n\
         return-stmt = \"return\" ;\n",
    )
    .unwrap();
    fs::write(
        &parser,
        "// fn parse_return_stmt() {} in comment must be ignored\n\
         const S: &str = \"fn parse_return_stmt() {}\";\n\
         pub fn parse_program() {}\n\
         pub fn parse_stmt() {}\n",
    )
    .unwrap();

    let r = cap_test(
        &dir,
        &[
            "ebnf",
            grammar.to_str().unwrap(),
            parser.to_str().unwrap(),
        ],
    );
    assert_eq!(r.status, 1, "expected missing EBNF rule to exit 1");
    assert!(
        r.stdout.contains("(ebnf-missing")
            && r.stdout.contains(":rule \"return-stmt\"")
            && r.stdout.contains(":expected \"parse_return_stmt\"")
            && r.stdout.contains("grammar.ebnf"),
        "expected diagnostic naming uncovered rule and grammar path:\n{}",
        r.stdout
    );
}

#[test]
fn doc_anchor_passes_for_exact_mirrored_symbols_and_rejects_missing_stale_or_unsorted() {
    let dir = scratch_dir("doc-anchor");
    let fake_repo = dir.join("repo");
    let src_dir = fake_repo.join("crates/cap-demo/src");
    let docs_root = dir.join("refdocs");
    let crate_docs = docs_root.join("cap-demo");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&crate_docs).unwrap();

    fs::write(src_dir.join("lib.rs"), "pub mod widget;\n").unwrap();
    let widget_rs = src_dir.join("widget.rs");
    fs::write(
        &widget_rs,
        "// Copyright 3bian Limited and Contributors.\n\
         // SPDX-License-Identifier: MIT\n\
         \n\
         pub struct Widget {\n\
             n: usize,\n\
         }\n\
         \n\
         impl Widget {\n\
             pub fn count(&self) -> usize { self.n }\n\
             pub fn new() -> Widget { Widget { n: 0 } }\n\
             fn private_helper(&self) {}\n\
         }\n\
         \n\
         pub fn make_widget() -> Widget { Widget::new() }\n\
         fn hidden_fn() {}\n",
    )
    .unwrap();

    let widget_md = crate_docs.join("widget.md");
    fs::write(
        &widget_md,
        "# `cap-demo::widget`\n\
         \n\
         ## Overview\n\
         \n\
         Widget counter helper.\n\
         \n\
         ## `Widget`\n\
         \n\
         Public counter type.\n\
         \n\
         ### `Widget::count`\n\
         \n\
         Returns the current count.\n\
         \n\
         ### `Widget::new`\n\
         \n\
         Constructs a zeroed widget.\n\
         \n\
         ## `make_widget`\n\
         \n\
         Creates a default widget.\n",
    )
    .unwrap();

    // 1. Clean 1-to-1 mirrored docs via `--docs-root` + `--crate` MUST pass!
    let out = Command::new(env!("CARGO_BIN_EXE_cap-test"))
        .args([
            "--root",
            fake_repo.to_str().unwrap(),
            "--temp-dir",
            dir.to_str().unwrap(),
            "--docs-root",
            docs_root.to_str().unwrap(),
            "--crate",
            "cap-demo",
            "docs",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert!(stdout.contains("(docs-ok {:files 1})"), "{stdout}");

    // 2. Planted missing public symbol (`Widget::count` removed from doc) -> fails!
    fs::write(
        &widget_md,
        "# `cap-demo::widget`\n\
         \n\
         ## `Widget`\n\
         \n\
         ### `Widget::new`\n\
         \n\
         ## `make_widget`\n",
    )
    .unwrap();
    let r = cap_test(
        &dir,
        &[
            "--docs-root",
            docs_root.to_str().unwrap(),
            "docs",
            widget_rs.to_str().unwrap(),
        ],
    );
    assert_eq!(r.status, 1, "missing public symbol anchor must exit 1");
    assert!(
        r.stdout.contains("(doc-missing") && r.stdout.contains("Widget::count"),
        "{}",
        r.stdout
    );

    // 3. Planted stale heading (`Widget::deleted_method`) -> fails!
    fs::write(
        &widget_md,
        "# `cap-demo::widget`\n\
         \n\
         ## `Widget`\n\
         \n\
         ### `Widget::count`\n\
         \n\
         ### `Widget::deleted_method`\n\
         \n\
         ### `Widget::new`\n\
         \n\
         ## `make_widget`\n",
    )
    .unwrap();
    let r = cap_test(
        &dir,
        &[
            "docs",
            widget_rs.to_str().unwrap(),
            widget_md.to_str().unwrap(),
        ],
    );
    assert_eq!(r.status, 1, "stale heading anchor must exit 1");
    assert!(
        r.stdout.contains("(doc-stale") && r.stdout.contains("Widget::deleted_method"),
        "{}",
        r.stdout
    );

    // 4. Planted unsorted method headings (`Widget::new` before `Widget::count`) -> fails!
    fs::write(
        &widget_md,
        "# `cap-demo::widget`\n\
         \n\
         ## `Widget`\n\
         \n\
         ### `Widget::new`\n\
         \n\
         ### `Widget::count`\n\
         \n\
         ## `make_widget`\n",
    )
    .unwrap();
    let r = cap_test(
        &dir,
        &[
            "docs",
            widget_rs.to_str().unwrap(),
            widget_md.to_str().unwrap(),
        ],
    );
    assert_eq!(r.status, 1, "unsorted heading anchors must exit 1");
    assert!(
        r.stdout.contains("(doc-unsorted") && r.stdout.contains("Widget::count"),
        "{}",
        r.stdout
    );
}
