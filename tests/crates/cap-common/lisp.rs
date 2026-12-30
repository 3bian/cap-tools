// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::printer::Printer;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::output::Output;

use crate::scratch_dir;

pub struct Outcome {
    pub forms: Vec<String>,
    pub errors: Vec<(String, u32, u32, bool)>,
    pub ids: Vec<Vec<u64>>,
    pub trivia: Vec<(String, u64, u64)>,
    pub source: Vec<u8>,
    pub plain: Vec<String>,
    pub printed: Vec<u8>,
}

fn show(system: &mut System, nodes: &mut Nodes, index: u32, out: &mut String, plain: bool) {
    let node = nodes.get(system, index).ok().unwrap();
    let mut text = vec![0u8; node.text_length as usize];
    nodes.text(system, &node, &mut text).ok().unwrap();
    match node.kind {
        Kind::List => {
            out.push('(');
            let mut at = node.first;
            let mut first = true;
            while at != NO_NODE {
                if !first {
                    out.push(' ');
                }
                first = false;
                show(system, nodes, at, out, plain);
                at = nodes.get(system, at).ok().unwrap().next;
            }
            out.push(')');
        }
        Kind::Symbol => out.push_str(&String::from_utf8(text).unwrap()),
        Kind::Integer => {
            out.push_str("int:");
            if node.negative {
                out.push('-');
            }
            out.push_str(&node.value.to_string());
        }
        Kind::Decimal if plain => out.push_str("dec"),
        Kind::Text if plain => {
            out.push_str("str:");
            for b in &text {
                out.push_str(&format!("{b:02x}"));
            }
        }
        Kind::Bytes if plain => {
            out.push_str("u8:");
            for b in &text {
                out.push_str(&format!("{b},"));
            }
        }
        Kind::Decimal => {
            out.push_str("dec:");
            out.push_str(&String::from_utf8(text).unwrap());
        }
        Kind::Boolean => out.push_str(if node.value != 0 { "true" } else { "false" }),
        Kind::Character => {
            out.push_str("char:");
            out.push_str(&node.value.to_string());
        }
        Kind::Text => {
            out.push_str("str:");
            out.push_str(&format!("{:?}", String::from_utf8_lossy(&text)));
        }
        Kind::Bytes => {
            out.push_str("u8:");
            out.push_str(&format!("{:?}", text));
        }
    }
}

pub fn read_with(input: &[u8], limits: Limits) -> Outcome {
    let dir = scratch_dir("reader");
    let path = dir.join("input.lisp");
    std::fs::write(&path, input).unwrap();
    let out_path = dir.join("printed.lisp");
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let directory = dir.to_str().unwrap().as_bytes().to_vec();
    let window = Input::new(&mut system, file, None, 16).ok().unwrap();
    let mut reader = Reader::new(window, 0, limits);
    let mut nodes = Nodes::new(&mut system, &directory, 16).ok().unwrap();
    let out_file = system
        .open(out_path.to_str().unwrap().as_bytes(), Access::Write)
        .ok()
        .unwrap();
    let mut output = Output::new(&mut system, out_file, 16).ok().unwrap();
    let mut printer = Printer::new();
    let mut outcome = Outcome {
        forms: Vec::new(),
        errors: Vec::new(),
        ids: Vec::new(),
        trivia: Vec::new(),
        source: Vec::new(),
        plain: Vec::new(),
        printed: Vec::new(),
    };
    loop {
        match reader.run(&mut system, &mut nodes) {
            Ok(more) => {
                let mut source = vec![0u8; nodes.source.length() as usize];
                nodes.source.copy(&mut system, 0, &mut source).ok().unwrap();
                outcome.source.extend_from_slice(&source);
                let mut t = 0;
                while t < nodes.trivia_length() {
                    let (kind, offset, length) = nodes.trivia(&mut system, t).ok().unwrap();
                    outcome
                        .trivia
                        .push((kind.name().to_string(), offset, length));
                    t += 1;
                }
                if !more {
                    break;
                }
                let mut shown = String::new();
                show(&mut system, &mut nodes, 0, &mut shown, false);
                outcome.forms.push(shown);
                let mut plain = String::new();
                show(&mut system, &mut nodes, 0, &mut plain, true);
                outcome.plain.push(plain);
                let mut ids = Vec::new();
                let mut i = 0;
                while i < nodes.length() {
                    ids.push(nodes.get(&mut system, i).ok().unwrap().id);
                    i += 1;
                }
                outcome.ids.push(ids);
                printer
                    .datum(&mut system, &mut nodes, 0, &mut output)
                    .ok()
                    .unwrap();
                output.write(&mut system, b"\n").ok().unwrap();
            }
            Err(e) => {
                outcome.errors.push((
                    e.code().to_string(),
                    reader.at.line,
                    reader.at.column,
                    e.incomplete(),
                ));
                reader.recover(&mut system).ok().unwrap();
            }
        }
    }
    output.finish(&mut system).ok().unwrap();
    nodes.finish(&mut system);
    outcome.printed = std::fs::read(&out_path).unwrap();
    outcome
}

pub fn read(input: &[u8]) -> Outcome {
    read_with(input, Limits::new())
}

pub fn forms(input: &[u8]) -> Vec<String> {
    let o = read(input);
    assert!(
        o.errors.is_empty(),
        "{:?} gave {:?}",
        String::from_utf8_lossy(input),
        o.errors
    );
    o.forms
}

pub fn error(input: &[u8]) -> String {
    let o = read(input);
    assert!(
        !o.errors.is_empty(),
        "{:?} read as {:?}",
        String::from_utf8_lossy(input),
        o.forms
    );
    o.errors[0].0.clone()
}

fn shape_of(input: &[u8], keys: &[&str]) -> (Vec<Option<String>>, Option<String>) {
    use cap_common::lisp::shape;
    let dir = scratch_dir("shape");
    let path = dir.join("input.lisp");
    std::fs::write(&path, input).unwrap();
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let directory = dir.to_str().unwrap().as_bytes().to_vec();
    let window = Input::new(&mut system, file, None, 16).ok().unwrap();
    let mut reader = Reader::new(window, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, &directory, 16).ok().unwrap();
    assert!(reader.run(&mut system, &mut nodes).ok().unwrap());
    let show = |system: &mut System, nodes: &mut Nodes, i: u32| {
        let n = nodes.get(system, i).ok().unwrap();
        let mut t = [0u8; 64];
        let k = nodes.text(system, &n, &mut t).ok().unwrap();
        String::from_utf8(t[..k].to_vec()).unwrap()
    };
    let mut values = Vec::new();
    for k in keys {
        let v = shape::get(&mut system, &mut nodes, 0, k.as_bytes())
            .ok()
            .unwrap();
        values.push(v.map(|i| show(&mut system, &mut nodes, i)));
    }
    let fault = shape::fault(&mut system, &mut nodes, 0).ok().unwrap();
    (values, fault.map(|i| show(&mut system, &mut nodes, i)))
}

#[test]
fn map_lookup_and_faults() {
    let (v, f) = shape_of(b"{:a 1, :b x :c \"s\"}", &[":a", ":b", ":c", ":d", "a"]);
    assert_eq!(
        v,
        vec![
            Some("1".into()),
            Some("x".into()),
            Some("s".into()),
            None,
            None
        ]
    );
    assert_eq!(f, None);
    let (v, _) = shape_of(b"{:a :b, :b 2}", &[":b"]);
    assert_eq!(v, vec![Some("2".into())]);
    let (v, _) = shape_of(b"(:a 1)", &[":a"]);
    assert_eq!(v, vec![None]);
    assert_eq!(shape_of(b"{:a 1 :b 2 :a 3}", &[]).1, Some(":a".into()));
    assert_eq!(shape_of(b"{:a 1 :b}", &[]).1, Some(":b".into()));
    assert_eq!(shape_of(b"{(x) 1}", &[]).1, Some("".into()));
}

#[test]
fn meta_keys_kept_accepts_atomic_order_keys() {
    use cap_common::lisp::shape;
    let dir = scratch_dir("meta-keys-kept");
    let path = dir.join("input.lisp");
    std::fs::write(&path, b"{:order :acq-rel, :failure-order :relaxed}").unwrap();
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let directory = dir.to_str().unwrap().as_bytes().to_vec();
    let window = Input::new(&mut system, file, None, 16).ok().unwrap();
    let mut reader = Reader::new(window, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, &directory, 16).ok().unwrap();
    assert!(reader.run(&mut system, &mut nodes).ok().unwrap());
    assert!(shape::meta_keys_kept(&mut system, &mut nodes, 0, false).ok().unwrap());
    let _ = system.close(file);
}
