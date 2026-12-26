// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::form_index::{FormEntry, FormIndex, FormKind};
use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::sha1;
use cap_common::window::input::Input;
use cap_common::window::output::Output;

use crate::scratch_dir;

struct ExpectedForm {
    name: String,
    kind: FormKind,
    offset: u64,
    len: u32,
    sha1: [u8; 20],
}

#[test]
fn form_index_2000_forms_offsets_sha1_single_form_seek_and_missing() {
    let dir = scratch_dir("form-index-2000");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let path = dir.join("synthetic.lisp");

    let mut source = Vec::new();
    let mut expected: Vec<ExpectedForm> = Vec::with_capacity(2000);

    // Leading comments, skipped top-level form, and non-indexed (loc ...) form.
    source.extend_from_slice(b";; synthetic 2000-form CAP LISP file\n");
    source.extend_from_slice(b"; (defn commented_out [x i32] i32 x)\n");
    source.extend_from_slice(b"#_(defn skipped_top [x i32] i32 x)\n");
    source.extend_from_slice(b"(loc \"synthetic.c\" 1 1)\n\n");

    let push_form = |source: &mut Vec<u8>,
                     expected: &mut Vec<ExpectedForm>,
                     name: &str,
                     kind: FormKind,
                     form_text: &str| {
        let offset = source.len() as u64;
        let bytes = form_text.as_bytes();
        source.extend_from_slice(bytes);
        expected.push(ExpectedForm {
            name: name.to_string(),
            kind,
            offset,
            len: bytes.len() as u32,
            sha1: sha1::digest(bytes),
        });
        source.push(b'\n');
    };

    // Form 0: (ns ...)
    push_form(
        &mut source,
        &mut expected,
        "demo.synthetic",
        FormKind::Ns,
        "(ns demo.synthetic {:version 1})",
    );

    // Forms 1..2000: mix of defn, declare, define, def (with metadata), struct, record, extern, combine-rule.
    for i in 1..2000usize {
        if i % 50 == 0 {
            source.extend_from_slice(
                format!("; separator comment (defn fake_{i} [] i32 0)\n").as_bytes(),
            );
            source.extend_from_slice(format!("(loc \"synthetic.c\" {i} 1)\n").as_bytes());
        }
        match i % 8 {
            0 => {
                // defn with nested parens/brackets/braces, strings with parens & escaped quotes,
                // line comments inside body, and character literals \( \) \".
                let name = format!("fn_{i}");
                let text = format!(
                    "(defn {name} {{:inline true}} [a i32, b i32] i32\n  ; (defn not_a_form [] i32 0)\n  (let [s \"(defn fake_str) \\\"quoted\\\"\" c1 \\( c2 \\) c3 \\\"]\n    (add.wrap a (add.wrap b {i}))))"
                );
                push_form(&mut source, &mut expected, &name, FormKind::Defn, &text);
            }
            1 => {
                let name = format!("decl_{i}");
                let text = format!("(declare {name} [x i32] i32)");
                push_form(&mut source, &mut expected, &name, FormKind::Declare, &text);
            }
            2 => {
                let name = format!("define_{i}");
                let text = format!("(define {name} [x u64] u64 (add.wrap x {i}))");
                push_form(&mut source, &mut expected, &name, FormKind::Define, &text);
            }
            3 => {
                let name = format!("const_{i}");
                let text = if i % 16 == 3 {
                    format!("(def ^:const {name} u32 {i})")
                } else {
                    format!("(def ^{{:export true}} {name} u32 {i})")
                };
                push_form(&mut source, &mut expected, &name, FormKind::Def, &text);
            }
            4 => {
                let name = format!("st_{i}");
                let text = format!("(struct {name} [x i32, y u64])");
                push_form(&mut source, &mut expected, &name, FormKind::Struct, &text);
            }
            5 => {
                let name = format!("rec_{i}");
                let text = format!("(record {name} {{:packed false}} [a u8, b u32])");
                push_form(&mut source, &mut expected, &name, FormKind::Record, &text);
            }
            6 => {
                let name = format!("ext_{i}");
                let text = format!("(extern {name} [p (ptr u8)] i32)");
                push_form(&mut source, &mut expected, &name, FormKind::Extern, &text);
            }
            _ => {
                let name = format!("rule_{i}");
                let text = format!(
                    "(combine-rule {name} {{:priority 2, :match [(addi ?d ?x 0)], :emit (mv ?d ?x)}})"
                );
                push_form(
                    &mut source,
                    &mut expected,
                    &name,
                    FormKind::CombineRule,
                    &text,
                );
            }
        }
    }
    assert_eq!(expected.len(), 2000);
    std::fs::write(&path, &source).unwrap();

    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let mut input = Input::new(&mut system, file, None, 4).ok().unwrap();

    let mut index = FormIndex::build_with_pages(&mut system, &mut input, dir_bytes, 4)
        .ok()
        .unwrap();
    assert_eq!(index.count(), 2000);
    assert!(!index.is_empty());

    // Verify sequential entry iteration matches all 2,000 forms.
    let mut name_buf = [0u8; 128];
    for (i, exp) in expected.iter().enumerate() {
        let entry = index.entry(&mut system, i as u64).ok().unwrap();
        assert_eq!(entry.byte_offset, exp.offset, "entry {i} offset");
        assert_eq!(entry.byte_len, exp.len, "entry {i} len");
        assert!(entry.kind == exp.kind, "entry {i} kind");
        assert_eq!(entry.sha1, exp.sha1, "entry {i} sha1");
        let n = index.name_bytes(&mut system, &entry, &mut name_buf).ok().unwrap();
        assert_eq!(&name_buf[..n], exp.name.as_bytes());
    }

    // Verify lookup by symbol name + single-form seek extraction for every form.
    let mut form_buf = [0u8; 512];
    for exp in &expected {
        let entry = index
            .lookup(&mut system, exp.name.as_bytes())
            .ok()
            .unwrap()
            .expect("indexed form must be found");
        assert_eq!(entry.byte_offset, exp.offset);
        assert_eq!(entry.byte_len, exp.len);
        assert!(entry.kind == exp.kind);
        assert_eq!(entry.sha1, exp.sha1);

        let n = FormIndex::read_form_bytes(&mut system, &mut input, &entry, &mut form_buf)
            .ok()
            .unwrap();
        assert_eq!(n, exp.len as usize);
        let slice = &source[exp.offset as usize..(exp.offset as usize + exp.len as usize)];
        assert_eq!(&form_buf[..n], slice);
    }

    // Verify copy_form_to_output streams a form cleanly into window::Output.
    let target_entry: FormEntry = index.lookup(&mut system, b"fn_1600").ok().unwrap().unwrap();
    let out_path = dir.join("single.lisp");
    let out_file = system
        .open(out_path.to_str().unwrap().as_bytes(), Access::Write)
        .ok()
        .unwrap();
    let mut out = Output::new(&mut system, out_file, 4).ok().unwrap();
    let copied = FormIndex::copy_form_to_output(&mut system, &mut input, &target_entry, &mut out)
        .ok()
        .unwrap();
    out.finish(&mut system).ok().unwrap();
    system.close(out_file);
    assert_eq!(copied, target_entry.byte_len);
    let extracted = std::fs::read(&out_path).unwrap();
    assert_eq!(
        extracted,
        &source[target_entry.byte_offset as usize
            ..(target_entry.byte_offset as usize + target_entry.byte_len as usize)]
    );
    assert_eq!(sha1::digest(&extracted), target_entry.sha1);

    // Verify single-form Reader parsing directly after seek_to_form.
    let rfile = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let rinput = Input::new(&mut system, rfile, None, 4).ok().unwrap();
    let mut reader = Reader::new(rinput, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, dir_bytes, 4).ok().unwrap();
    FormIndex::seek_to_form(&mut reader.input, &target_entry);
    reader.position.offset = target_entry.byte_offset;
    assert!(reader.run(&mut system, &mut nodes).ok().unwrap());
    let root = nodes.get(&mut system, 0).ok().unwrap();
    assert_eq!(root.start.offset, target_entry.byte_offset);
    assert_eq!(root.length, target_entry.byte_len as u64);
    nodes.finish(&mut system);
    reader.input.finish();
    system.close(rfile);

    // Verify commented-out, #_-skipped, string-embedded, and absent symbols are NOT found.
    for absent in [
        b"commented_out".as_slice(),
        b"skipped_top",
        b"not_a_form",
        b"fake_str",
        b"fake_50",
        b"does_not_exist",
        b"",
    ] {
        assert!(index.lookup(&mut system, absent).ok().unwrap().is_none());
    }

    index.finish(&mut system);
    input.finish();
    system.close(file);
}

#[test]
fn form_index_prefers_definition_over_forward_declaration() {
    let dir = scratch_dir("form-index-precedence");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let path = dir.join("decls.lisp");
    let source = b"(declare foo [x i32] i32)\n(defn foo [x i32] i32 x)\n(declare only_decl [y i32] i32)\n";
    std::fs::write(&path, source).unwrap();

    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let mut input = Input::new(&mut system, file, None, 4).ok().unwrap();

    let mut index = FormIndex::build(&mut system, &mut input, dir_bytes)
        .ok()
        .unwrap();
    assert_eq!(index.count(), 3);

    // lookup("foo") returns the defn, while lookup_kind can fetch the forward declare.
    let defn = index.lookup(&mut system, b"foo").ok().unwrap().unwrap();
    assert!(defn.kind == FormKind::Defn);
    assert_eq!(defn.byte_offset, 26);

    let decl = index
        .lookup_kind(&mut system, b"foo", FormKind::Declare)
        .ok()
        .unwrap()
        .unwrap();
    assert!(decl.kind == FormKind::Declare);
    assert_eq!(decl.byte_offset, 0);

    // Symbol with only a forward declaration still resolves cleanly.
    let only = index
        .lookup(&mut system, b"only_decl")
        .ok()
        .unwrap()
        .unwrap();
    assert!(only.kind == FormKind::Declare);

    index.finish(&mut system);
    input.finish();
    system.close(file);
}

#[test]
fn form_index_handles_legacy_hash_backslash_char_literals() {
    let dir = scratch_dir("form-index-hash-char");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let path = dir.join("chars.lisp");
    let source = b"(defn first [] i32 #\\()\n(defn second [] i32 #\\\")\n";
    std::fs::write(&path, source).unwrap();

    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let mut input = Input::new(&mut system, file, None, 4).ok().unwrap();

    let mut index = FormIndex::build(&mut system, &mut input, dir_bytes)
        .ok()
        .unwrap();
    assert_eq!(index.count(), 2);
    assert!(index.lookup(&mut system, b"first").ok().unwrap().is_some());
    assert!(index.lookup(&mut system, b"second").ok().unwrap().is_some());

    index.finish(&mut system);
    input.finish();
    system.close(file);
}
