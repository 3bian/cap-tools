// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::form_stream::FormStream;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;

use crate::scratch_dir;

fn parse_one(label: &str, text: &[u8]) -> (System, Nodes, u32) {
    let dir = scratch_dir(label);
    let path = dir.join("input.lisp");
    std::fs::write(&path, text).unwrap();
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let path_bytes = path.to_str().unwrap().as_bytes();

    let mut system = System::new();
    let mut nodes = Nodes::new(&mut system, dir_bytes, 4).ok().unwrap();
    let file = system.open(path_bytes, Access::Read).ok().unwrap();
    let input = Input::new(&mut system, file, None, 4).ok().unwrap();
    let mut reader = Reader::new(input, 0, Limits::new());
    assert!(reader.run(&mut system, &mut nodes).ok().unwrap());
    reader.input.finish();
    system.close(file);
    (system, nodes, 0)
}

#[test]
fn form_stream_parses_form_with_optional_map_and_typed_children() {
    let src = b"(defn {:export true, :inline false} add [a b] \"sum\" 42 -7 true (ret a))";
    let (mut system, mut nodes, root) = parse_one("form-stream-full", src);

    let mut f = FormStream::enter_list(&mut system, &mut nodes, root)
        .ok()
        .unwrap()
        .unwrap();
    assert!(f.at_head(&mut system, &mut nodes, b"defn").ok().unwrap());
    assert!(!f.at_head(&mut system, &mut nodes, b"def").ok().unwrap());
    assert!(!f.eat_head(&mut system, &mut nodes, b"def").ok().unwrap());
    assert!(f.eat_head(&mut system, &mut nodes, b"defn").ok().unwrap());

    assert!(f.at_map(&mut system, &mut nodes).ok().unwrap());
    let attrs = f.eat_map(&mut system, &mut nodes).ok().unwrap().unwrap();
    // Walk {:export true, :inline false} using enter_map + next_pair.
    let mut mf = FormStream::enter_map(&mut system, &mut nodes, attrs)
        .ok()
        .unwrap()
        .unwrap();
    let (k1, v1) = mf.next_pair(&mut system, &mut nodes).ok().unwrap().unwrap();
    let k1_node = nodes.get(&mut system, k1).ok().unwrap();
    assert!(nodes.is(&mut system, &k1_node, b":export").ok().unwrap());
    let v1_node = nodes.get(&mut system, v1).ok().unwrap();
    assert!(v1_node.kind == Kind::Boolean);
    assert_eq!(v1_node.value, 1);
    let (k2, v2) = mf.next_pair(&mut system, &mut nodes).ok().unwrap().unwrap();
    let k2_node = nodes.get(&mut system, k2).ok().unwrap();
    assert!(nodes.is(&mut system, &k2_node, b":inline").ok().unwrap());
    let v2_node = nodes.get(&mut system, v2).ok().unwrap();
    assert_eq!(v2_node.value, 0);
    assert!(mf.is_empty());

    // Required symbol `add`.
    let name_idx = f.next_symbol(&mut system, &mut nodes).ok().unwrap().unwrap();
    let name_node = nodes.get(&mut system, name_idx).ok().unwrap();
    assert!(nodes.is(&mut system, &name_node, b"add").ok().unwrap());

    // Required vector `[a b]`.
    assert!(f.at_vector(&mut system, &mut nodes).ok().unwrap());
    let params = f.next_vector(&mut system, &mut nodes).ok().unwrap().unwrap();
    let mut pf = FormStream::enter_vector(&mut system, &mut nodes, params)
        .ok()
        .unwrap()
        .unwrap();
    let p0 = pf
        .next_symbol(&mut system, &mut nodes)
        .ok()
        .unwrap()
        .unwrap();
    let p1 = pf
        .next_symbol(&mut system, &mut nodes)
        .ok()
        .unwrap()
        .unwrap();
    let p0n = nodes.get(&mut system, p0).ok().unwrap();
    let p1n = nodes.get(&mut system, p1).ok().unwrap();
    assert!(nodes.is(&mut system, &p0n, b"a").ok().unwrap());
    assert!(nodes.is(&mut system, &p1n, b"b").ok().unwrap());
    assert!(pf.is_empty());

    // String `"sum"`.
    assert!(f.at_kind(&mut system, &mut nodes, Kind::Text).ok().unwrap());
    let doc_idx = f.next_text(&mut system, &mut nodes).ok().unwrap().unwrap();
    let doc_node = nodes.get(&mut system, doc_idx).ok().unwrap();
    assert!(nodes.is(&mut system, &doc_node, b"sum").ok().unwrap());

    // Unsigned integer 42 via next_u64_value, with Copy snapshot check.
    let snap = f;
    assert_eq!(
        f.next_u64_value(&mut system, &mut nodes).ok().unwrap(),
        Some(42)
    );
    let mut snap_mut = snap;
    let int_idx = snap_mut
        .next_integer(&mut system, &mut nodes)
        .ok()
        .unwrap()
        .unwrap();
    assert_eq!(nodes.get(&mut system, int_idx).ok().unwrap().value, 42);

    // Negative integer -7 must be rejected by next_u64_value without advancing.
    let at_neg = f.current();
    assert_eq!(
        f.next_u64_value(&mut system, &mut nodes).ok().unwrap(),
        None
    );
    assert_eq!(f.current(), at_neg);
    let neg_idx = f
        .next_integer(&mut system, &mut nodes)
        .ok()
        .unwrap()
        .unwrap();
    let neg_node = nodes.get(&mut system, neg_idx).ok().unwrap();
    assert!(neg_node.negative);
    assert_eq!(neg_node.value, 7);

    // Boolean `true`.
    assert_eq!(
        f.next_bool_value(&mut system, &mut nodes).ok().unwrap(),
        Some(true)
    );

    // Nested list `(ret a)`.
    assert!(f.at_list(&mut system, &mut nodes).ok().unwrap());
    let body = f.next_list(&mut system, &mut nodes).ok().unwrap().unwrap();
    let mut bf = FormStream::enter_form(&mut system, &mut nodes, body, b"ret")
        .ok()
        .unwrap()
        .unwrap();
    let arg = bf
        .next_symbol(&mut system, &mut nodes)
        .ok()
        .unwrap()
        .unwrap();
    let arg_node = nodes.get(&mut system, arg).ok().unwrap();
    assert!(nodes.is(&mut system, &arg_node, b"a").ok().unwrap());
    assert_eq!(bf.next_node(&mut system, &mut nodes).ok().unwrap(), None);
    assert!(f.is_empty());

    nodes.finish(&mut system);
}

#[test]
fn form_stream_without_optional_map_and_mismatch_safety() {
    let src = b"(defn sub [x] x)";
    let (mut system, mut nodes, root) = parse_one("form-stream-nomap", src);

    assert!(
        FormStream::enter_form(&mut system, &mut nodes, root, b"def")
            .ok()
            .unwrap()
            .is_none()
    );
    let mut f = FormStream::enter_form(&mut system, &mut nodes, root, b"defn")
        .ok()
        .unwrap()
        .unwrap();

    // No {:attr ...} map present: eat_map must return None and leave cursor on `sub`.
    let before = f.peek();
    assert_eq!(f.eat_map(&mut system, &mut nodes).ok().unwrap(), None);
    assert_eq!(f.peek(), before);

    // Wrong typed extractors must not advance cursor.
    assert_eq!(f.next_vector(&mut system, &mut nodes).ok().unwrap(), None);
    assert_eq!(f.next_list(&mut system, &mut nodes).ok().unwrap(), None);
    assert_eq!(f.next_integer(&mut system, &mut nodes).ok().unwrap(), None);
    assert_eq!(f.next_boolean(&mut system, &mut nodes).ok().unwrap(), None);
    assert_eq!(f.next_text(&mut system, &mut nodes).ok().unwrap(), None);
    assert_eq!(f.peek(), before);

    assert!(f.skip(&mut system, &mut nodes).ok().unwrap());
    let vec_node = f.peek_node(&mut system, &mut nodes).ok().unwrap().unwrap();
    assert!(vec_node.kind == Kind::List);
    f.skip_all();
    assert!(f.is_empty());
    assert!(!f.skip(&mut system, &mut nodes).ok().unwrap());

    // NO_NODE and odd pair guard.
    assert!(
        FormStream::enter(&mut system, &mut nodes, NO_NODE)
            .ok()
            .unwrap()
            .is_none()
    );
    let mut odd = FormStream::from_first(root);
    assert_eq!(odd.next_pair(&mut system, &mut nodes).ok().unwrap(), None);
    assert_eq!(odd.current(), root);

    nodes.finish(&mut system);
}
