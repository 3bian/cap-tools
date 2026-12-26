// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cc, root, scratch};
use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;

pub fn read_back(text: &str) -> Result<u64, String> {
    let thread = format!("{:?}", std::thread::current().id());
    let dir = scratch(&format!(
        "read-back-{}",
        thread.trim_matches(|c: char| !c.is_ascii_digit())
    ));
    let path = dir.join("output.lisp");
    std::fs::write(&path, text).unwrap();
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let directory = dir.to_str().unwrap().as_bytes().to_vec();
    let window = Input::new(&mut system, file, None, 16).ok().unwrap();
    let mut reader = Reader::new(window, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, &directory, 16).ok().unwrap();
    let result = reader.file(&mut system, &mut nodes);
    system.close(file);
    result.map_err(|e| e.code().to_string())
}

#[test]
fn every_construct_as_a_golden() {
    let source =
        std::fs::read_to_string(root().join("tests/crates/cap-lang-cc/data/constructs.c")).unwrap();
    let golden =
        std::fs::read_to_string(root().join("tests/crates/cap-lang-cc/data/constructs.lisp"))
            .unwrap();
    let r = cc(&[], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        r.stdout, golden,
        "tests/crates/cap-lang-cc/data/constructs.lisp differs"
    );
    let forms = read_back(&r.stdout).unwrap();
    assert!(forms > 40, "{forms}");
}

#[test]
fn awkward_text_reads_back() {
    let source = "char *s = \"quote \\\" back \\\\ tab \\t nul \\0 high \\xff\";\n\
                  char *u = \"caf\u{e9}\";\n\
                  char *j = \"a\" \"b\" \"c\";\n\
                  int c = '\\'';\n";
    let r = cc(&[], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(read_back(&r.stdout), Ok(9), "{}", r.stdout);
    assert!(
        r.stdout.contains("(byte-array [113 117 111 116 101 32 34"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("\"caf\u{e9}\""), "{}", r.stdout);
    assert!(r.stdout.contains("\"abc\""), "{}", r.stdout);
}
