// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::name_buf::{CAPACITY as NAME_CAP, NameBuf};
use cap_common::text::path_buf::{CAPACITY as PATH_CAP, PathBuf};
use cap_common::text::text_buf::TextBuf;
use cap_common::text::word_buf::{CAPACITY as WORD_CAP, WordBuf};

#[test]
fn text_buf_formatting_and_bounds() {
    let mut raw = [0u8; 32];
    let mut b = TextBuf::new(&mut raw);
    assert!(b.is_empty());
    assert_eq!(b.capacity(), 32);
    assert_eq!(b.remaining(), 32);
    assert!(b.append(b"val="));
    assert!(b.decimal(12345));
    assert!(b.push(b','));
    assert!(b.signed(-99));
    assert!(b.push(b','));
    assert!(b.hex(b"0x", 0x1a2b));
    assert!(b.equals(b"val=12345,-99,0x1a2b"));
    assert_eq!(b.len(), 20);
    assert_eq!(b.remaining(), 12);

    // Atomic overflow: prefix would fit, but prefix+digits would not.
    assert!(!b.hex(b"0x00000000", 0x1234));
    assert!(b.equals(b"val=12345,-99,0x1a2b"));

    b.truncate(9);
    assert!(b.equals(b"val=12345"));
    b.truncate(999);
    assert!(b.equals(b"val=12345"));

    assert!(b.set(b"reset"));
    assert!(b.equals(b"reset"));
    b.clear();
    assert!(b.is_empty());

    // Extreme integer bounds.
    let mut big = [0u8; 20];
    let mut tb = TextBuf::new(&mut big);
    assert!(tb.signed(i64::MIN));
    assert!(tb.equals(b"-9223372036854775808"));
    assert!(!tb.push(b'!'));

    tb.clear();
    assert!(tb.decimal(u64::MAX));
    assert!(tb.equals(b"18446744073709551615"));
    assert!(!tb.push(b'!'));

    // Clamping in from_parts.
    let mut small = [b'a'; 4];
    let clamped = TextBuf::from_parts(&mut small, 99);
    assert_eq!(clamped.len(), 4);
    assert_eq!(clamped.as_slice(), b"aaaa");
}

#[test]
fn concrete_fixed_buffers_copy_and_capacity() {
    assert_eq!(WORD_CAP, 64);
    assert_eq!(NAME_CAP, 256);
    assert_eq!(PATH_CAP, 4096);

    let mut w = WordBuf::from_slice(b"hello").unwrap();
    let w_copy = w;
    assert!(w.append(b"_world"));
    assert!(w.equals(b"hello_world"));
    assert!(w_copy.equals(b"hello"));
    assert_eq!(w.capacity(), 64);
    assert!(w.decimal(7));
    assert!(w.signed(-3));
    assert!(w.hex(b"x", 0xf));
    assert!(w.equals(b"hello_world7-3xf"));
    assert!(WordBuf::from_slice(&[b'a'; 65]).is_none());
    assert!(WordBuf::from_slice(&[b'a'; 64]).is_some());

    let mut n = NameBuf::new();
    assert!(n.set(b"cap_common"));
    assert!(n.push(b':'));
    assert!(n.append(b":text"));
    assert!(n.equals(b"cap_common::text"));
    assert_eq!(n.capacity(), 256);
    assert!(NameBuf::from_slice(&[b'b'; 257]).is_none());

    let mut p = PathBuf::new();
    assert!(p.join(b"usr"));
    assert!(p.equals(b"usr"));
    assert!(p.join(b"bin"));
    assert!(p.equals(b"usr/bin"));
    assert!(p.set(b"/"));
    assert!(p.join(b"tmp"));
    assert!(p.equals(b"/tmp"));
    assert!(p.set(b"/tmp/"));
    assert!(p.join(b"file"));
    assert!(p.equals(b"/tmp/file"));

    // Atomic join overflow must not leave a trailing '/'.
    let mut full = PathBuf::from_slice(&[b'x'; 4095]).unwrap();
    assert!(!full.join(b"a"));
    assert_eq!(full.len(), 4095);
    assert!(PathBuf::from_slice(&[b'x'; 4097]).is_none());
}
