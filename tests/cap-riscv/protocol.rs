// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::node::Node;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_riscv::protocol::message::Messages;
use cap_riscv::protocol::message::Stamp;
use cap_riscv::protocol::message::Value;
use cap_riscv::protocol::stream::Line;
use cap_riscv::protocol::stream::MessageDecoder;
use cap_riscv::protocol::stream::decode;
use cap_riscv::protocol::stream::encode;

fn ring() -> Messages {
    Messages::create().ok().expect("a ring")
}

fn sample(messages: &mut Messages, stamp: Stamp) -> u16 {
    let slot = messages.allocate();
    messages.begin(slot, stamp, b"uart0", b"data");
    messages.bytes(slot, b"bytes", &[0x68, 0x69, 0, 255]);
    messages.boolean(slot, b"done", true);
    messages.text(slot, b"name", "he said \"hi\"\n\\ \u{1}\u{00e9}".as_bytes());
    messages.integer(slot, b"value", u64::MAX);
    slot
}

fn plain(messages: &mut Messages, stamp: Stamp, channel: &[u8], kind: &[u8]) -> u16 {
    let slot = messages.allocate();
    messages.begin(slot, stamp, channel, kind);
    slot
}

fn recorded_input(messages: &mut Messages) -> u16 {
    let slot = plain(messages, Stamp::Count(1500), b"trace", b"input");
    messages.bytes(slot, b"bytes", b"hi");
    messages.text(slot, b"input-channel", b"uart0");
    messages.text(slot, b"input-kind", b"data");
    slot
}

fn every_kind(messages: &mut Messages) -> Vec<u16> {
    let mut slots = Vec::new();
    for stamp in [
        Stamp::Next,
        Stamp::Count(0),
        Stamp::Count(7),
        Stamp::At(u64::MAX),
    ] {
        slots.push(sample(messages, stamp));
    }
    slots.push(plain(messages, Stamp::Next, b"*", b"begin"));
    let slot = plain(messages, Stamp::Next, b"spi0/1", b"select");
    messages.boolean(slot, b"active", false);
    slots.push(slot);
    let slot = plain(messages, Stamp::Count(3), b"i2c0*", b"hello");
    messages.integer(slot, b"clock", 1);
    slots.push(slot);
    slots.push(plain(messages, Stamp::Next, b"true", b"a kind with spaces"));
    let slot = plain(messages, Stamp::Next, b":keyword", b"data");
    messages.bytes(slot, b"bytes", b"");
    slots.push(slot);
    slots.push(recorded_input(messages));
    slots
}

fn free_all(messages: &mut Messages, slots: &[u16]) {
    for slot in slots {
        messages.free(*slot);
    }
}

fn payload(messages: &Messages, slot: u16, start: u32, length: u32) -> Vec<u8> {
    let mut out = vec![0u8; length as usize];
    let count = messages.payload(slot, start, length, 0, &mut out);
    out.truncate(count);
    out
}

fn same(messages: &Messages, a: u16, b: u16) -> bool {
    if messages.stamp(a) != messages.stamp(b)
        || messages.channel(a).as_bytes() != messages.channel(b).as_bytes()
        || messages.kind(a).as_bytes() != messages.kind(b).as_bytes()
        || messages.count(a) != messages.count(b)
    {
        return false;
    }
    for index in 0..messages.count(a) {
        let left = messages.field(a, index);
        let right = messages.field(b, index);
        if left.name.as_bytes() != right.name.as_bytes() {
            return false;
        }
        let equal = match (left.value, right.value) {
            (Value::Boolean(x), Value::Boolean(y)) => x == y,
            (Value::Integer(x), Value::Integer(y)) => x == y,
            (
                Value::Text {
                    start: s,
                    length: l,
                },
                Value::Text {
                    start: t,
                    length: m,
                },
            ) => payload(messages, a, s, l) == payload(messages, b, t, m),
            (
                Value::Bytes {
                    start: s,
                    length: l,
                },
                Value::Bytes {
                    start: t,
                    length: m,
                },
            ) => payload(messages, a, s, l) == payload(messages, b, t, m),
            _ => false,
        };
        if !equal {
            return false;
        }
    }
    true
}

fn line_of(messages: &Messages, slot: u16) -> Vec<u8> {
    let mut line = Line::create().ok().expect("a line");
    encode(messages, slot, &mut line);
    assert!(!line.overflowed);
    let mut out = vec![0u8; line.length()];
    line.read(0, &mut out);
    line.release();
    out
}

fn decoded(line: &[u8], messages: &mut Messages) -> u16 {
    match decode(line, messages) {
        Ok(slot) => slot,
        Err(error) => panic!(
            "{}: {}",
            String::from_utf8_lossy(line),
            String::from_utf8_lossy(error.text())
        ),
    }
}

#[test]
fn every_value_type_survives_a_round_trip() {
    let mut messages = ring();
    let originals = every_kind(&mut messages);
    for original in &originals {
        let bytes = line_of(&messages, *original);
        assert!(bytes.ends_with(b"})\n"));
        assert!(!bytes[..bytes.len() - 1].contains(&b'\n'));
        let read = decoded(&bytes[..bytes.len() - 1], &mut messages);
        assert!(
            same(&messages, read, *original),
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        messages.free(read);
    }
    free_all(&mut messages, &originals);
    messages.release();
}

#[test]
fn the_line_is_the_documented_form() {
    let mut messages = ring();
    let recorded = recorded_input(&mut messages);
    assert_eq!(
        line_of(&messages, recorded),
        b"(msg 1500 trace input {:bytes (byte-array [104 105]), :input-channel \"uart0\", :input-kind \"data\"})\n"
    );
    let at = plain(&mut messages, Stamp::At(16), b"gpio0", b"level");
    messages.integer(at, b"value", 255);
    assert_eq!(
        line_of(&messages, at),
        b"(msg (at 16) gpio0 level {:value #xff})\n"
    );
    let next = plain(&mut messages, Stamp::Next, b"*", b"begin");
    assert_eq!(line_of(&messages, next), b"(msg nil * begin {})\n");
    messages.release();
}

#[test]
fn a_stream_decodes_however_it_is_split() {
    let mut messages = ring();
    let originals = every_kind(&mut messages);
    let mut bytes = b"; a comment line\n\n".to_vec();
    for slot in &originals {
        bytes.extend(line_of(&messages, *slot));
    }
    for size in [1, 3, 64, bytes.len()] {
        let mut decoder = MessageDecoder::create().ok().expect("a decoder");
        let mut received = 0;
        for piece in bytes.chunks(size) {
            assert!(decoder.push(piece).is_ok());
            while let Some(slot) = decoder
                .next(&mut messages)
                .ok()
                .expect("the stream is good")
            {
                assert!(same(&messages, slot, originals[received]));
                messages.free(slot);
                received += 1;
            }
        }
        assert!(
            decoder
                .finish(&mut messages)
                .ok()
                .expect("nothing is left")
                .is_none()
        );
        assert_eq!(received, originals.len());
        decoder.release();
    }
    free_all(&mut messages, &originals);
    messages.release();
}

#[test]
fn hand_written_lines_are_read() {
    let mut messages = ring();
    let read = decoded(
        b"( msg nil uart0 data { :value 10 , :bytes (byte-array [#x68 105]) } ) ; note",
        &mut messages,
    );
    let expected = plain(&mut messages, Stamp::Next, b"uart0", b"data");
    messages.bytes(expected, b"bytes", b"hi");
    messages.integer(expected, b"value", 10);
    assert!(same(&messages, read, expected));
    let bare = decoded(b"(msg 5 \"uart0\" data)", &mut messages);
    let expected = plain(&mut messages, Stamp::Count(5), b"uart0", b"data");
    assert!(same(&messages, bare, expected));
    messages.release();
}

#[test]
fn malformed_lines_are_refused() {
    let mut messages = ring();
    let bad: [&[u8]; 14] = [
        b"",
        b"(msg nil c k {}",
        b"(message nil c k {})",
        b"(msg -1 c k {})",
        b"(msg (when 1) c k {})",
        b"(msg nil 12 k {})",
        b"(msg nil c k {:a 1 :a 2})",
        b"(msg nil c k {a 1})",
        b"(msg nil c k {:a -1})",
        b"(msg nil c k {:a #x10000000000000000})",
        b"(msg nil c k {:a (byte-array [256])})",
        b"(msg nil c k {:a \"\\q\"})",
        b"(msg nil c k {:a 1.5})",
        b"(msg nil c k {}) (msg nil c k {})",
    ];
    for line in bad {
        let free = messages.free_count();
        assert!(
            decode(line, &mut messages).is_err(),
            "{}",
            String::from_utf8_lossy(line)
        );
        assert_eq!(
            messages.free_count(),
            free,
            "{}",
            String::from_utf8_lossy(line)
        );
    }
    let mut decoder = MessageDecoder::create().ok().expect("a decoder");
    assert!(decoder.push(b"(msg nil c k {})\n(msg nil").is_ok());
    let first = decoder
        .next(&mut messages)
        .ok()
        .expect("one whole line")
        .expect("a message");
    messages.free(first);
    assert!(decoder.next(&mut messages).ok().expect("no more").is_none());
    assert!(decoder.finish(&mut messages).is_err());
    decoder.release();
    messages.release();
}

#[test]
fn fields_are_kept_in_name_order() {
    let mut messages = ring();
    let read = decoded(b"(msg nil c k {:b 1, :a 2})", &mut messages);
    assert_eq!(messages.count(read), 2);
    let first = messages.field(read, 0);
    let second = messages.field(read, 1);
    assert_eq!(first.name.as_bytes(), b"a");
    assert!(first.value == Value::Integer(2));
    assert_eq!(second.name.as_bytes(), b"b");
    assert!(second.value == Value::Integer(1));
    messages.release();
}

fn text(system: &mut System, nodes: &mut Nodes, node: &Node) -> Vec<u8> {
    let mut out = vec![0u8; node.text_length as usize];
    nodes.text(system, node, &mut out).ok().expect("its text");
    out
}

fn children(system: &mut System, nodes: &mut Nodes, node: &Node) -> Vec<Node> {
    let mut out = Vec::new();
    let mut at = node.first;
    while at != NO_NODE {
        let Ok(child) = nodes.get(system, at) else {
            panic!("a node");
        };
        at = child.next;
        out.push(child);
    }
    out
}

fn message_of(system: &mut System, nodes: &mut Nodes, messages: &mut Messages) -> u16 {
    let Ok(root) = nodes.get(system, 0) else {
        panic!("a root");
    };
    let parts = children(system, nodes, &root);
    assert!(parts.len() == 5 && text(system, nodes, &parts[0]) == b"msg");
    let stamp = match parts[1].kind {
        Kind::Integer => Stamp::Count(parts[1].value as u64),
        Kind::List => {
            let at = children(system, nodes, &parts[1]);
            Stamp::At(at[1].value as u64)
        }
        _ => Stamp::Next,
    };
    let channel = text(system, nodes, &parts[2]);
    let kind = text(system, nodes, &parts[3]);
    let slot = plain(messages, stamp, &channel, &kind);
    let entries = children(system, nodes, &parts[4]);
    let mut index = 0;
    while index + 1 < entries.len() {
        let written = text(system, nodes, &entries[index]);
        let name = written.strip_prefix(b":").unwrap_or(&written);
        let value_node = entries[index + 1];
        match value_node.kind {
            Kind::Boolean => messages.boolean(slot, name, value_node.value == 1),
            Kind::Integer => messages.integer(slot, name, value_node.value as u64),
            Kind::Bytes => messages.bytes(slot, name, &text(system, nodes, &value_node)),
            Kind::Text => messages.text(slot, name, &text(system, nodes, &value_node)),
            _ => panic!("an unexpected value"),
        }
        index += 2;
    }
    slot
}

#[test]
fn a_recording_reads_back_with_cap_commons_reader() {
    let directory = std::env::temp_dir().join(format!("cap-riscv-protocol-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("a directory");
    let path = directory.join("run.lisp");
    let mut messages = ring();
    let originals = every_kind(&mut messages);
    let mut bytes = Vec::new();
    for slot in &originals {
        bytes.extend(line_of(&messages, *slot));
    }
    std::fs::write(&path, &bytes).expect("it writes");
    let mut system = System::new();
    let Ok(file) = system.open(path.to_str().expect("a path").as_bytes(), Access::Read) else {
        panic!("it opens");
    };
    let Ok(input) = Input::new(&mut system, file, None, 4) else {
        panic!("an input");
    };
    let mut reader = Reader::new(input, 0, Limits::new());
    let mut nodes = Nodes::new(
        &mut system,
        directory.to_str().expect("a path").as_bytes(),
        4,
    )
    .ok()
    .expect("nodes");
    let mut count = 0;
    while reader
        .run(&mut system, &mut nodes)
        .ok()
        .expect("the reader accepts it")
    {
        let slot = message_of(&mut system, &mut nodes, &mut messages);
        assert!(same(&messages, slot, originals[count]));
        messages.free(slot);
        count += 1;
    }
    assert_eq!(count, originals.len());
    messages.release();
    std::fs::remove_dir_all(&directory).ok();
}
