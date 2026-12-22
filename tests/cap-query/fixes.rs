// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::lisp::repair::Repair;
use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::color::Color;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::format::Format;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;

use crate::{ok, query, scratch_dir, write};

fn first_error(path: &str, dir: &str) -> Option<String> {
    let mut system = System::new();
    let file = system.open(path.as_bytes(), Access::Read).ok().unwrap();
    let input = Input::new(&mut system, file, None, 2).ok().unwrap();
    let mut reader = Reader::new(input, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, dir.as_bytes(), 2).ok().unwrap();
    let r = reader.file(&mut system, &mut nodes);
    nodes.finish(&mut system);
    reader.input.finish();
    system.close(file);
    r.err().map(|e| e.code().to_string())
}

fn diagnose(path: &str, out: &str, dir: &str) -> String {
    let mut system = System::new();
    let file = system.open(path.as_bytes(), Access::Read).ok().unwrap();
    let input = Input::new(&mut system, file, None, 2).ok().unwrap();
    let mut reader = Reader::new(input, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, dir.as_bytes(), 2).ok().unwrap();
    let error = loop {
        match reader.run(&mut system, &mut nodes) {
            Ok(true) => continue,
            Ok(false) => panic!("{path} read cleanly"),
            Err(e) => break e,
        }
    };
    let fix = Repair::fix(&mut system, &mut nodes, error, 0, reader.at)
        .ok()
        .unwrap()
        .expect("a fix");
    let codes = Codes::new(&mut system, dir.as_bytes()).ok().unwrap();
    let mut d = Diagnostic::new(
        &codes,
        Severity::Error,
        error.code().as_bytes(),
        path.as_bytes(),
        Span::new(0, reader.at, 0),
    )
    .unwrap();
    d.fix(fix);
    let target = system.open(out.as_bytes(), Access::Write).ok().unwrap();
    let mut r = Reporter::new(&mut system, target, Format::Lisp, Color::Never);
    r.report(&mut system, &d, b"");
    system.close(target);
    error.code().to_string()
}

#[test]
fn reader_error_fixes_read_cleanly() {
    let dir = scratch_dir("reader-fix");
    let d = dir.to_str().unwrap();
    let cases = [
        ("open.lisp", "(a (b '(c d)\n  ; note\n", "R002"),
        ("close.lisp", "(a b))\n(c)\n", "R001"),
        ("string.lisp", "(a \"b c", "R003"),
        ("block.lisp", "(a) #| open", "R004"),
    ];
    for (name, text, code) in cases {
        let path = write(&dir, name, text);
        let diagnostics = dir.join(format!("{name}.diag"));
        let diagnostics = diagnostics.to_str().unwrap();
        assert_eq!(diagnose(&path, diagnostics, d), code);
        let shown = std::fs::read_to_string(diagnostics).unwrap();
        assert!(shown.contains(":fix [["), "{shown}");
        ok(&dir, &["--fix", diagnostics]);
        assert_eq!(
            first_error(&path, d),
            None,
            "{name} after the fix: {:?}",
            std::fs::read_to_string(&path)
        );
    }
    assert_eq!(
        std::fs::read_to_string(dir.join("close.lisp")).unwrap(),
        "(a b)\n(c)\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("open.lisp")).unwrap(),
        "(a (b '(c d)\n  ; note\n))"
    );
}

#[test]
fn span_edits_apply_to_plain_text() {
    let dir = scratch_dir("span-fix");
    let c = write(
        &dir,
        "main.c",
        "int main(void) {\n    foo(p);\n    free(p);\n}\n",
    );
    let diagnostics = write(
        &dir,
        "d.lisp",
        &format!(
            "(diagnostic {{:level :error, :code L002, :message \"use after free\", :file \"{c}\", :row 2, :col 5, :length 3, :fix [[:replace {{:file \"{c}\", :row 2, :col 5, :length 3}} \"bar\"] [:delete {{:file \"{c}\", :row 3, :col 1, :length 13}}]]}})\n"
        ),
    );
    ok(&dir, &["--fix", &diagnostics]);
    assert_eq!(
        std::fs::read_to_string(&c).unwrap(),
        "int main(void) {\n    bar(p);\n}\n"
    );
}

#[test]
fn bad_fixes_are_q004_and_change_nothing() {
    let dir = scratch_dir("bad-fix");
    let c = write(&dir, "main.c", "abcdef\n");
    let cases = [
        format!("(diagnostic {{:level :error, :code X001, :message \"m\", :fix [[:replace {{:file \"{c}\", :row 1, :col 1, :length 4}} \"x\"] [:delete {{:file \"{c}\", :row 1, :col 3, :length 4}}]]}})"),
        format!("(diagnostic {{:level :error, :code X001, :message \"m\", :fix [[:replace {{:file \"{c}\", :row 1, :col 2, :length 2}} \"x\"] [:replace {{:file \"{c}\", :row 1, :col 2, :length 2}} \"y\"]]}})"),
        format!("(diagnostic {{:level :error, :code X001, :message \"m\", :fix [[:delete {{:file \"{c}\", :row 9, :col 1, :length 1}}]]}})"),
        format!("(diagnostic {{:level :error, :code X001, :message \"m\", :fix [[:delete {{:file \"{c}\", :row 1, :col 1, :length 99}}]]}})"),
        "(diagnostic {:level :error, :code X001, :message \"m\", :fix [[:delete {:file \"/no/such/file\", :row 1, :col 1, :length 1}]]})".to_string(),
        format!("(diagnostic {{:level :error, :code X001, :message \"m\", :file \"{c}\", :row 1, :col 1, :length 1, :fix [[:delete {{:node 3}}]]}})"),
    ];
    for case in &cases {
        let d = write(&dir, "d.lisp", case);
        let r = query(&dir, &["--fix", &d]);
        assert_eq!(r.status, 1, "{case}");
        assert!(
            r.stderr.contains("Q004") || r.stderr.contains("R0"),
            "{case}: {}",
            r.stderr
        );
        assert_eq!(std::fs::read_to_string(&c).unwrap(), "abcdef\n", "{case}");
    }
}
