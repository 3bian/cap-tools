// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::collections::HashMap;

use crate::*;

const STREAM: &str = r#"
(relation file [id u64, path str, length u64, hash u64] {:key [id]})
(relation origin [unit u64, id u64, kind sym, parent u64, file u64
                 start u64, end u64, name str] {:key [unit id]})
(relation node_origin [unit u64, node u64, origin u64, role sym]
  {:key [unit node origin]})
(relation insn [unit u64, node u64, object str, section str, offset u64]
  {:key [unit node]})
(facts file [1 "src/lib.rs" 300 9])
(facts origin [7 1 file-span 1 1 120 131 ""] [7 2 inline 1 1 0 0 "call"] [7 3 rule 2 1 0 0 "select"] [7 4 file-span 4 1 200 210 ""])
(facts node_origin [7 5 3 primary] [7 6 4 primary] [7 9 4 primary])
(facts insn [7 5 "a.o" ".text" 0] [7 6 "a.o" ".text" 4] [7 9 "a.o" ".text.unused" 0] [7 10 "other.o" ".text" 0])
"#;

fn rows(text: &str, name: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let head = format!("(facts {name} ");
    let mut rest = text;
    while let Some(at) = rest.find(&head) {
        rest = &rest[at + head.len()..];
        let end = rest.find(")\n").unwrap_or(rest.len());
        for v in rest[..end].split('[').skip(1) {
            let v = v.split(']').next().unwrap();
            let mut atoms = Vec::new();
            let mut quoted = false;
            let mut cur = String::new();
            for c in v.chars() {
                match c {
                    '"' => quoted = !quoted,
                    ' ' if !quoted => {
                        if !cur.is_empty() {
                            atoms.push(std::mem::take(&mut cur));
                        }
                    }
                    _ => cur.push(c),
                }
            }
            if !cur.is_empty() || v.ends_with("\"\"") {
                atoms.push(cur);
            }
            out.push(atoms);
        }
    }
    out
}

fn trace(text: &str, address: u64) -> Option<(String, u64, u64)> {
    let addr = rows(text, "addr_of");
    let (unit, node) = addr
        .iter()
        .find(|r| r[2].parse::<u64>().unwrap() == address)
        .map(|r| (r[0].clone(), r[1].clone()))?;
    let origin = rows(text, "node_origin")
        .into_iter()
        .find(|r| r[0] == unit && r[1] == node)?[2]
        .clone();
    let origins: HashMap<String, Vec<String>> = rows(text, "origin")
        .into_iter()
        .filter(|r| r[0] == unit)
        .map(|r| (r[1].clone(), r))
        .collect();
    let files: HashMap<String, String> = rows(text, "file")
        .into_iter()
        .map(|r| (r[0].clone(), r[1].clone()))
        .collect();
    let mut at = origin;
    for _ in 0..64 {
        let o = &origins[&at];
        if o[2] == "file-span" {
            return Some((
                files[&o[4]].clone(),
                o[5].parse().unwrap(),
                o[6].parse().unwrap(),
            ));
        }
        at = o[3].clone();
    }
    None
}

#[test]
fn addresses_trace_back_to_source_spans() {
    let dir = scratch("facts");
    let mut o = Obj::new(64);
    o.text(".text", &nops(3))
        .global("_start", ".text", 0)
        .text(".text.unused", &nops(1));
    o.save(&dir, "a.o");
    std::fs::write(dir.join("a.facts"), STREAM).unwrap();
    link_ok(
        &dir,
        &[
            "a.o",
            "-o",
            "prog",
            "--gc",
            "--text-start",
            "0x1a0",
            "--insn",
            "a.facts",
            "--facts",
            "out.facts",
        ],
    );
    let text = std::fs::read_to_string(dir.join("out.facts")).unwrap();
    let mut addr = rows(&text, "addr_of");
    addr.sort();
    assert_eq!(
        addr,
        vec![vec!["7", "5", "416"], vec!["7", "6", "420"]],
        "{text}"
    );
    assert_eq!(trace(&text, 0x1a0), Some(("src/lib.rs".into(), 120, 131)));
    assert_eq!(trace(&text, 0x1a4), Some(("src/lib.rs".into(), 200, 210)));
    assert_eq!(trace(&text, 0x1a8), None);
}

#[test]
fn bad_insn_stream_is_c006() {
    let dir = scratch("facts-bad");
    let mut o = Obj::new(64);
    o.text(".text", &nops(1)).global("_start", ".text", 0);
    o.save(&dir, "a.o");
    std::fs::write(dir.join("a.facts"), "(facts insn [1 2])\n").unwrap();
    let (status, err) = link(
        &dir,
        &[
            "a.o", "-o", "prog", "--insn", "a.facts", "--facts", "o.facts",
        ],
    );
    assert_eq!(status, 1);
    assert!(err.contains("C006"), "{err}");
    assert!(!dir.join("prog").exists());
    let (status, err) = link(
        &dir,
        &[
            "a.o",
            "-o",
            "prog",
            "--insn",
            "missing.facts",
            "--facts",
            "o.facts",
        ],
    );
    assert_eq!(status, 1, "{err}");
}

#[test]
fn build_manifest_indexes_entry_and_all_lisp_stages() {
    let dir = scratch("build-manifest");
    std::fs::create_dir_all(dir.join("mirror/sub")).unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let mut o = Obj::new(64);
    o.text(".text", &nops(2)).global("entry_fn", ".text", 0);
    o.save(&dir, "sub/a.o");
    std::fs::write(dir.join("sub/a.lisp"), "(ns a)\n").unwrap();
    std::fs::write(dir.join("sub/a.s.lisp"), "(section .text)\n").unwrap();
    std::fs::write(dir.join("sub/a.facts"), "(facts file [1 \"a.c\" 1 0])\n").unwrap();
    std::fs::write(dir.join("mirror/sub/a.opt.lisp"), "(ns a)\n").unwrap();
    std::fs::write(dir.join("mirror/sub/a.s.opt.lisp"), "(section .text)\n").unwrap();

    link_ok(
        &dir,
        &[
            "sub/a.o",
            "-o",
            "prog.elf",
            "--entry",
            "entry_fn",
            "--lisp-dir",
            "mirror",
            "--emit-build-manifest",
            "prog.elf.build.lisp",
        ],
    );
    let text = std::fs::read_to_string(dir.join("prog.elf.build.lisp")).unwrap();
    assert!(text.contains("(build-manifest"), "{text}");
    assert!(text.contains(":output \"prog.elf\""), "{text}");
    assert!(text.contains(":entry \"entry_fn\""), "{text}");
    assert!(text.contains(":bits 64"), "{text}");
    assert!(text.contains(":sha1 \""), "{text}");
    assert!(text.contains(":object \"sub/a.o\""), "{text}");
    assert!(text.contains(":source-lisp \"sub/a.lisp\""), "{text}");
    assert!(text.contains(":opt-lisp \"mirror/sub/a.opt.lisp\""), "{text}");
    assert!(text.contains(":lowered-lisp \"sub/a.s.lisp\""), "{text}");
    assert!(text.contains(":asm-opt-lisp \"mirror/sub/a.s.opt.lisp\""), "{text}");
    assert!(text.contains(":facts \"sub/a.facts\""), "{text}");

    // Default link (zero extra flags) auto-emits <output>.build.lisp when companion LISP exists.
    link_ok(&dir, &["sub/a.o", "-o", "auto.elf", "--entry", "entry_fn"]);
    let auto_text = std::fs::read_to_string(dir.join("auto.elf.build.lisp")).unwrap();
    assert!(auto_text.contains(":source-lisp \"sub/a.lisp\""), "{auto_text}");

    // --no-lisp suppresses automatic manifest emission.
    link_ok(
        &dir,
        &["sub/a.o", "-o", "quiet.elf", "--entry", "entry_fn", "--no-lisp"],
    );
    assert!(!dir.join("quiet.elf.build.lisp").exists());
}

#[test]
fn shared_lib_manifest_records_dt_needed_foreign_no_lisp_and_static() {
    let dir = scratch("shared-lib-manifest");

    // 1. Build CAP shared library `libhelper.so` with companion `.lisp` so `libhelper.so.build.lisp` is emitted.
    let mut lib_obj = Obj::new(64);
    lib_obj.text(".text", &nops(2)).global("helper_fn", ".text", 0);
    lib_obj.save(&dir, "helper.o");
    std::fs::write(dir.join("helper.lisp"), "(ns helper)\n(defn helper_fn [] i32 (return 1))\n")
        .unwrap();
    link_ok(&dir, &["-shared", "helper.o", "-o", "libhelper.so"]);
    assert!(
        dir.join("libhelper.so.build.lisp").exists(),
        "expected libhelper.so.build.lisp"
    );

    // 2. Build foreign shared library `libforeign.so` with `--no-lisp` (no sibling `.build.lisp`).
    let mut foreign_obj = Obj::new(64);
    foreign_obj
        .text(".text", &nops(2))
        .global("foreign_fn", ".text", 0);
    foreign_obj.save(&dir, "foreign.o");
    link_ok(
        &dir,
        &["-shared", "--no-lisp", "foreign.o", "-o", "libforeign.so"],
    );
    assert!(!dir.join("libforeign.so.build.lisp").exists());

    // 3. Build app object with companion `.lisp`.
    let mut app_obj = Obj::new(64);
    app_obj.text(".text", &nops(2)).global("_start", ".text", 0);
    app_obj.save(&dir, "app.o");
    std::fs::write(dir.join("app.lisp"), "(ns app)\n(defn _start [] unit)\n").unwrap();

    // Dynamic link against both CAP `.so` and foreign `.so`.
    link_ok(
        &dir,
        &[
            "--dynamic-linker",
            "/lib/ld-musl-riscv64.so.1",
            "app.o",
            "libhelper.so",
            "libforeign.so",
            "-o",
            "app_dyn",
        ],
    );
    let dyn_text = std::fs::read_to_string(dir.join("app_dyn.build.lisp")).unwrap();
    assert!(dyn_text.contains(":shared-libs"), "{dyn_text}");
    assert!(dyn_text.contains(":soname \"libhelper.so\""), "{dyn_text}");
    assert!(dyn_text.contains(":path \"libhelper.so\""), "{dyn_text}");
    assert!(
        dyn_text.contains(":manifest \"libhelper.so.build.lisp\""),
        "{dyn_text}"
    );
    assert!(dyn_text.contains(":soname \"libforeign.so\""), "{dyn_text}");
    assert!(dyn_text.contains(":path \"libforeign.so\""), "{dyn_text}");
    assert!(
        !dyn_text.contains("libforeign.so.build.lisp"),
        "foreign .so without manifest must omit :manifest:\n{dyn_text}"
    );

    // 4. `--no-lisp` suppresses automatic `<output>.build.lisp` on dynamic links too.
    link_ok(
        &dir,
        &[
            "--dynamic-linker",
            "/lib/ld-musl-riscv64.so.1",
            "--no-lisp",
            "app.o",
            "libhelper.so",
            "-o",
            "app_nolisp",
        ],
    );
    assert!(!dir.join("app_nolisp.build.lisp").exists());

    // 5. Static link omits `:shared-libs`.
    link_ok(&dir, &["app.o", "helper.o", "-o", "app_static"]);
    let static_text = std::fs::read_to_string(dir.join("app_static.build.lisp")).unwrap();
    assert!(
        !static_text.contains(":shared-libs"),
        "static link must not emit :shared-libs:\n{static_text}"
    );
}
