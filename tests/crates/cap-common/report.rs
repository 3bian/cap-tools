// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::color::Color;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::fix::Fix;
use cap_common::report::format::Format;
use cap_common::report::place::Place;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::access::Access;
use cap_common::system::system::System;

use crate::child::spawn_child;
use crate::scratch_dir;

fn codes(system: &mut System) -> Codes {
    let dir = scratch_dir("codes");
    Codes::new(system, dir.to_str().unwrap().as_bytes())
        .ok()
        .unwrap()
}

fn span(line: u32, column: u32, length: u64) -> Span {
    Span::new(
        0,
        Position {
            offset: 0,
            line,
            column,
        },
        length,
    )
}

fn use_after_free(codes: &Codes) -> Diagnostic {
    let mut d =
        Diagnostic::new(codes, Severity::Error, b"L002", b"main.c", span(12, 12, 2)).unwrap();
    let mut fix = Fix::new();
    assert!(fix.delete(Place::Span(span(11, 5, 8))));
    d.fix(fix);
    d
}

fn report(format: Format, color: Color, diagnostics: &[(Diagnostic, &[u8])]) -> (Vec<u8>, i32) {
    let dir = scratch_dir("report");
    let path = dir.join("err.txt");
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Write)
        .ok()
        .unwrap();
    let mut r = Reporter::new(&mut system, file, format, color);
    for (d, line) in diagnostics {
        r.report(&mut system, d, line);
    }
    r.summary(&mut system);
    let status = r.status();
    system.close(file);
    (std::fs::read(&path).unwrap(), status)
}

#[test]
fn register_lists_every_letter() {
    let mut system = System::new();
    let c = codes(&mut system);
    assert_eq!(c.length(), 143);
    for name in [
        "R001", "R012", "M005", "L009", "T01", "T11", "C006", "E008", "F004", "A004", "K005",
        "P001", "P012", "Q004", "V004", "W016", "X007",
    ] {
        assert!(c.find(name.as_bytes()).is_some(), "{name}");
    }
    assert!(c.find(b"T10").is_none(), "T10 is retired");
    let l = c.find(b"L002").unwrap();
    assert_eq!(&l.message[..l.message_length], b"use after free");
}

#[test]
fn unlisted_codes_cannot_make_a_diagnostic() {
    let mut system = System::new();
    let c = codes(&mut system);
    assert!(Diagnostic::new(&c, Severity::Error, b"Z999", b"f", span(1, 1, 1)).is_none());
    assert!(Diagnostic::new(&c, Severity::Error, b"R099", b"f", span(1, 1, 1)).is_none());
    assert!(Diagnostic::bare(&c, Severity::Error, b"C001").is_some());
}

#[test]
fn explain_texts() {
    let mut system = System::new();
    let c = codes(&mut system);
    let dir = scratch_dir("explain");
    let d = dir.to_str().unwrap().as_bytes();
    let mut out = [0u8; 4096];
    let n = c
        .explain(&mut system, d, b"L002", &mut out)
        .ok()
        .unwrap()
        .unwrap();
    let text = std::str::from_utf8(&out[..n]).unwrap();
    assert!(text.contains("freed"), "{text}");
    assert!(
        c.explain(&mut system, d, b"Z999", &mut out)
            .ok()
            .unwrap()
            .is_none()
    );
    let mut i = 0;
    while i < c.length() {
        let code = c.get(i);
        let name = &code.name[..code.name_length];
        let n = c.explain(&mut system, d, name, &mut out).ok().unwrap();
        assert!(n.unwrap_or(0) > 20, "{:?}", std::str::from_utf8(name));
        i += 1;
    }
}

#[test]
fn lisp_format_golden() {
    let mut system = System::new();
    let c = codes(&mut system);
    let mut second = Diagnostic::new(
        &c,
        Severity::Warning,
        b"X004",
        b"dir/a \"b\".c",
        span(3, 1, 0),
    )
    .unwrap();
    second.detail(b"length of `buf` is not known");
    let mut fix = Fix::new();
    assert!(fix.insert(Place::Node(17), b"{:ignore :spatial}"));
    assert!(fix.replace(Place::Span(span(3, 1, 4)), b"x\ny"));
    second.fix(fix);
    let third = Diagnostic::bare(&c, Severity::Error, b"C001").unwrap();
    let (out, status) = report(
        Format::Lisp,
        Color::Always,
        &[(use_after_free(&c), b""), (second, b""), (third, b"")],
    );
    assert_eq!(
        String::from_utf8(out.clone()).unwrap(),
        concat!(
            "(diagnostic {:level :error, :code L002, :message \"use after free\", :file \"main.c\", :row 12, :col 12, :length 2, :fix [[:delete {:file \"main.c\", :row 11, :col 5, :length 8}]]})\n",
            "(diagnostic {:level :warning, :code X004, :message \"spatial unproven: bounds could not be established: length of `buf` is not known\", :file \"dir/a \\\"b\\\".c\", :row 3, :col 1, :length 0, :fix [[:insert {:node 17} \"{:ignore :spatial}\"] [:replace {:file \"dir/a \\\"b\\\".c\", :row 3, :col 1, :length 4} \"x\\ny\"]]})\n",
            "(diagnostic {:level :error, :code C001, :message \"unknown flag\"})\n",
        )
    );
    assert_eq!(status, 1);
    let o = crate::lisp::read(&out);
    assert!(o.errors.is_empty());
    assert_eq!(o.forms.len(), 3);
}

#[test]
fn human_format_golden() {
    let mut system = System::new();
    let c = codes(&mut system);
    let (out, status) = report(
        Format::Human,
        Color::Never,
        &[(use_after_free(&c), b"  free(p); use(p);")],
    );
    assert_eq!(
        String::from_utf8(out).unwrap(),
        concat!(
            "error[L002]: use after free\n",
            "  --> main.c:12:12\n",
            "   |\n",
            "12 |   free(p); use(p);\n",
            "   |            ^^\n",
            "  = help: cap explain L002\n",
            "error: 1 error, 0 warnings\n",
        )
    );
    assert_eq!(status, 1);
    let w = Diagnostic::bare(&c, Severity::Warning, b"C005").unwrap();
    let (out, status) = report(Format::Human, Color::Never, &[(w, b"")]);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "warning[C005]: draft module not enabled, or version mismatch\n = help: cap explain C005\nerror: 0 errors, 1 warning\n"
    );
    assert_eq!(status, 0);
    let (out, status) = report(Format::Human, Color::Never, &[]);
    assert!(out.is_empty());
    assert_eq!(status, 0);
}

#[test]
fn colour_only_when_asked_or_on_a_terminal() {
    let mut system = System::new();
    let c = codes(&mut system);
    let (out, _) = report(Format::Human, Color::Always, &[(use_after_free(&c), b"x")]);
    assert!(out.contains(&0x1b));
    let (out, _) = report(Format::Lisp, Color::Always, &[(use_after_free(&c), b"x")]);
    assert!(!out.contains(&0x1b));
    let child = spawn_child(&["report", "auto"], b"", 0);
    assert!(
        child.stderr.starts_with(b"error[L002]"),
        "{:?}",
        String::from_utf8_lossy(&child.stderr)
    );
    assert!(!child.stderr.contains(&0x1b));
    let child = spawn_child(&["report", "always"], b"", 0);
    assert!(child.stderr.contains(&0x1b));
}

#[test]
fn format_and_color_names() {
    assert!(Format::parse(b"lisp") == Some(Format::Lisp));
    assert!(Format::parse(b"human") == Some(Format::Human));
    assert!(Format::parse(b"json").is_none());
    assert!(Color::parse(b"auto") == Some(Color::Automatic));
    assert!(Color::parse(b"always") == Some(Color::Always));
    assert!(Color::parse(b"never") == Some(Color::Never));
    assert!(Color::parse(b"yes").is_none());
}

#[test]
fn every_code_reads_back_as_a_map_matching_its_human_form() {
    let mut system = System::new();
    let c = codes(&mut system);
    let mut i = 0;
    while i < c.length() {
        let code = c.get(i);
        let name = code.name[..code.name_length].to_vec();
        let mut d = Diagnostic::new(&c, Severity::Error, &name, b"f.lisp", span(4, 7, 3)).unwrap();
        d.detail(b"a \"quoted\" detail");
        let mut fix = Fix::new();
        assert!(fix.replace(Place::Node(5), b"[x]"));
        d.fix(fix);
        let (lisp, _) = report(Format::Lisp, Color::Never, &[(d, b"")]);
        let (human, _) = report(Format::Human, Color::Never, &[(d, b"")]);
        let lisp = String::from_utf8(lisp).unwrap();
        let human = String::from_utf8(human).unwrap();
        let o = crate::lisp::read(lisp.as_bytes());
        assert!(o.errors.is_empty(), "{lisp}: {:?}", o.errors);
        assert_eq!(o.forms.len(), 1, "{lisp}");
        let name = std::str::from_utf8(&name).unwrap();
        let first = human.lines().next().unwrap();
        let message = first.split_once("]: ").unwrap().1;
        assert!(first.starts_with(&format!("error[{name}]")), "{human}");
        let quoted = message.replace('\\', "\\\\").replace('"', "\\\"");
        for part in [
            "(diagnostic {:level :error".to_string(),
            format!(":code {name},"),
            format!(":message \"{quoted}\""),
            ":file \"f.lisp\", :row 4, :col 7, :length 3".to_string(),
            ":fix [[:replace {:node 5} \"[x]\"]]})".to_string(),
        ] {
            assert!(lisp.contains(&part), "{part}\n{lisp}");
        }
        assert!(human.contains("f.lisp:4:7"), "{human}");
        i += 1;
    }
}
