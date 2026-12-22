// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cap_lisp;

fn functions(n: usize) -> String {
    let mut s = String::from(
        "(ns big)\n(defmacro twice [e] `(add.wrap ~e ~e))\n\
         (defn h {:inline :always} [x u32] u32 (add.wrap x (the u32 1)))\n\
         (defn f0 [x u32] u32 x)\n",
    );
    for i in 1..n {
        s.push_str(&format!(
            "(defn f{i} [x u32] u32 (let [y (the u32 (twice (h x)))] (add.wrap y (f{} y))))\n",
            i - 1
        ));
    }
    s
}

fn status(n: usize) -> Vec<String> {
    let r = cap_lisp(&["-v", "--target", "rv64imac"], &functions(n));
    assert_eq!(r.status, 0, "{}", r.stderr);
    r.stderr.lines().map(str::to_string).collect()
}

#[test]
fn peak_pages_do_not_grow_with_the_input() {
    let small = status(2000);
    assert_eq!(small.len(), 3, "{small:#?}");
    for (line, pass) in small.iter().zip(["check", "lower", "emit"]) {
        let prefix = format!("cap-lisp {pass}: at most ");
        let pages: usize = line
            .strip_prefix(&prefix)
            .and_then(|l| l.strip_suffix(" pages in use"))
            .unwrap_or_else(|| panic!("{line}"))
            .parse()
            .unwrap();
        assert!(pages < 256, "{line}");
    }
    assert_eq!(status(6000), small);
}

#[test]
fn without_v_nothing_is_said() {
    let r = cap_lisp(&["--target", "rv64imac"], &functions(3));
    assert_eq!((r.status, r.stderr.as_str()), (0, ""));
}

#[test]
fn status_lines_follow_the_message_format() {
    let r = cap_lisp(
        &["-v", "--message-format", "lisp", "--target", "rv64imac"],
        &functions(3),
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let lines: Vec<&str> = r.stderr.lines().collect();
    assert_eq!(lines.len(), 3, "{lines:#?}");
    for (line, pass) in lines.iter().zip(["check", "lower", "emit"]) {
        let prefix = format!("(status cap-lisp {pass} {{:pages ");
        assert!(line.starts_with(&prefix) && line.ends_with("})"), "{line}");
    }
}
