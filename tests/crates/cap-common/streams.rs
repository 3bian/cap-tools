// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::bin_stream::BinStream;
use cap_common::text::byte_stream::ByteStream;

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[test]
fn byte_stream_scanning_and_backtracking() {
    let mut s = ByteStream::new(b"  fn_1 = 42, 0xdeadBEEF;");
    assert_eq!(s.offset(), 0);
    assert!(!s.is_empty());
    assert_eq!(s.remaining_len(), 24);
    assert_eq!(s.bytes(), b"  fn_1 = 42, 0xdeadBEEF;");

    s.skip_ascii_ws();
    assert_eq!(s.offset(), 2);
    assert_eq!(s.peek(), Some(b'f'));
    assert_eq!(s.peek_at(0), Some(b'f'));
    assert_eq!(s.peek_at(3), Some(b'1'));
    assert_eq!(s.peek_at(100), None);
    assert_eq!(s.peek_at(usize::MAX), None);

    let mark = s;
    assert_eq!(s.take_while(is_ident), b"fn_1");
    assert_eq!(s.slice_from(mark.offset()), b"fn_1");

    // Copy snapshot restores cleanly without save/restore machinery.
    let mut rewind = mark;
    assert!(rewind.starts_with(b"fn_1"));
    assert!(!rewind.starts_with(b"fn_2"));
    assert_eq!(rewind.take_n(4), Some(&b"fn_1"[..]));
    assert_eq!(rewind.offset(), s.offset());

    s.skip_ascii_ws();
    assert!(s.eat_byte(b'='));
    assert!(!s.eat_byte(b'='));
    s.skip_ascii_ws();
    assert_eq!(s.u64_decimal(), Some(42));
    assert_eq!(s.expect(b", "), Ok(()));
    assert_eq!(s.expect(b"0X"), Err(s.offset()));
    assert!(s.eat(b"0x"));
    assert_eq!(s.u64_hex(), Some(0xdead_beef));
    assert_eq!(s.next(), Some(b';'));
    assert_eq!(s.next(), None);
    assert!(s.is_empty());
    assert_eq!(s.remaining(), b"");
    assert_eq!(s.advance(10), 0);
}

#[test]
fn byte_stream_number_edges_and_overflow() {
    let mut max_dec = ByteStream::new(b"18446744073709551615!");
    assert_eq!(max_dec.u64_decimal(), Some(u64::MAX));
    assert_eq!(max_dec.peek(), Some(b'!'));

    let mut over_dec = ByteStream::new(b"18446744073709551616");
    assert_eq!(over_dec.u64_decimal(), None);
    assert_eq!(over_dec.offset(), 0);

    let mut not_dec = ByteStream::new(b"abc");
    assert_eq!(not_dec.u64_decimal(), None);
    assert_eq!(not_dec.offset(), 0);

    let mut max_hex = ByteStream::new(b"ffffffffffffffff.");
    assert_eq!(max_hex.u64_hex(), Some(u64::MAX));
    assert_eq!(max_hex.peek(), Some(b'.'));

    let mut over_hex = ByteStream::new(b"10000000000000000");
    assert_eq!(over_hex.u64_hex(), None);
    assert_eq!(over_hex.offset(), 0);

    let mut not_hex = ByteStream::new(b"xyz");
    assert_eq!(not_hex.u64_hex(), None);
    assert_eq!(not_hex.offset(), 0);

    let mut s = ByteStream::new(b"abcdef");
    assert_eq!(s.advance(2), 2);
    assert_eq!(s.slice_from(5), b"");
    assert_eq!(s.take_n(5), None);
    assert_eq!(s.offset(), 2);
    assert_eq!(s.advance(10), 4);
    assert!(s.is_empty());
}

#[test]
fn bin_stream_fixed_widths_and_cstr() {
    let mut data = Vec::new();
    data.extend_from_slice(b"\x7fELF");
    data.push(0x02);
    data.extend_from_slice(&0x1234u16.to_le_bytes());
    data.extend_from_slice(&0x1234u16.to_be_bytes());
    data.extend_from_slice(&0x1234_5678u32.to_le_bytes());
    data.extend_from_slice(&0x1234_5678u32.to_be_bytes());
    data.extend_from_slice(&0x0123_4567_89ab_cdefu64.to_le_bytes());
    data.extend_from_slice(&0x0123_4567_89ab_cdefu64.to_be_bytes());
    data.extend_from_slice(&(-7i16).to_le_bytes());
    data.extend_from_slice(&(-7i16).to_be_bytes());
    data.extend_from_slice(&(-123_456i32).to_le_bytes());
    data.extend_from_slice(&(-123_456i32).to_be_bytes());
    data.extend_from_slice(&(-9_876_543_210i64).to_le_bytes());
    data.extend_from_slice(&(-9_876_543_210i64).to_be_bytes());
    data.extend_from_slice(b"hello\0\0tail");

    let mut r = BinStream::new(&data);
    assert_eq!(r.bytes(4), Some(&b"\x7fELF"[..]));
    assert_eq!(r.peek_u8(), Some(0x02));
    assert_eq!(r.u8(), Some(0x02));
    assert_eq!(r.u16_le(), Some(0x1234));
    assert_eq!(r.u16_be(), Some(0x1234));
    assert_eq!(r.u32_le(), Some(0x1234_5678));
    assert_eq!(r.u32_be(), Some(0x1234_5678));
    assert_eq!(r.u64_le(), Some(0x0123_4567_89ab_cdef));
    assert_eq!(r.u64_be(), Some(0x0123_4567_89ab_cdef));
    assert_eq!(r.i16_le(), Some(-7));
    assert_eq!(r.i16_be(), Some(-7));
    assert_eq!(r.i32_le(), Some(-123_456));
    assert_eq!(r.i32_be(), Some(-123_456));
    assert_eq!(r.i64_le(), Some(-9_876_543_210));
    assert_eq!(r.i64_be(), Some(-9_876_543_210));
    assert_eq!(r.cstr(), Some(&b"hello"[..]));
    assert_eq!(r.cstr(), Some(&b""[..]));
    let mark = r;
    assert_eq!(r.cstr(), None);
    assert_eq!(r.offset(), mark.offset());
    assert_eq!(r.remaining(), b"tail");
    assert!(r.skip(2));
    assert_eq!(r.remaining_len(), 2);
    assert!(!r.skip(3));
    assert!(r.seek(0));
    assert!(!r.seek(data.len() + 1));
    assert_eq!(r.offset(), 0);
}

#[test]
fn bin_stream_leb128_and_truncation() {
    // Standard DWARF unsigned LEB128 vectors: 0, 127, 128, 624485, u64::MAX
    let uleb_bytes: &[u8] = &[
        0x00,
        0x7f,
        0x80, 0x01,
        0xe5, 0x8e, 0x26,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01,
    ];
    let mut r = BinStream::new(uleb_bytes);
    assert_eq!(r.uleb128(), Some(0));
    assert_eq!(r.uleb128(), Some(127));
    assert_eq!(r.uleb128(), Some(128));
    assert_eq!(r.uleb128(), Some(624_485));
    assert_eq!(r.uleb128(), Some(u64::MAX));
    assert!(r.is_empty());

    // Overflow on 10th byte (0x02) must fail and restore offset.
    let uleb_over: &[u8] = &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02];
    let mut ro = BinStream::new(uleb_over);
    assert_eq!(ro.uleb128(), None);
    assert_eq!(ro.offset(), 0);

    // Truncated ULEB128 must fail and restore offset.
    let mut rt = BinStream::new(&[0x80, 0x81]);
    assert_eq!(rt.uleb128(), None);
    assert_eq!(rt.offset(), 0);

    // Standard DWARF signed LEB128 vectors: 0, -1, 63, -64, 64, -65, -123456, i64::MAX, i64::MIN
    let sleb_bytes: &[u8] = &[
        0x00,
        0x7f,
        0x3f,
        0x40,
        0xc0, 0x00,
        0xbf, 0x7f,
        0xc0, 0xbb, 0x78,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00,
        0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x7f,
    ];
    let mut sr = BinStream::new(sleb_bytes);
    assert_eq!(sr.sleb128(), Some(0));
    assert_eq!(sr.sleb128(), Some(-1));
    assert_eq!(sr.sleb128(), Some(63));
    assert_eq!(sr.sleb128(), Some(-64));
    assert_eq!(sr.sleb128(), Some(64));
    assert_eq!(sr.sleb128(), Some(-65));
    assert_eq!(sr.sleb128(), Some(-123_456));
    assert_eq!(sr.sleb128(), Some(i64::MAX));
    assert_eq!(sr.sleb128(), Some(i64::MIN));
    assert!(sr.is_empty());

    // SLEB128 10th-byte overflow (0x01 and 0x7e) must fail and restore offset.
    let sleb_over_pos: &[u8] = &[0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01];
    let mut sop = BinStream::new(sleb_over_pos);
    assert_eq!(sop.sleb128(), None);
    assert_eq!(sop.offset(), 0);

    let sleb_over_neg: &[u8] = &[0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x7e];
    let mut son = BinStream::new(sleb_over_neg);
    assert_eq!(son.sleb128(), None);
    assert_eq!(son.offset(), 0);

    // Truncated fixed-width reads must return None without panicking.
    let mut short = BinStream::new(&[1]);
    assert_eq!(short.u16_le(), None);
    assert_eq!(short.u16_be(), None);
    assert_eq!(short.u32_le(), None);
    assert_eq!(short.u32_be(), None);
    assert_eq!(short.u64_le(), None);
    assert_eq!(short.u64_be(), None);
    assert_eq!(short.bytes(2), None);
    assert_eq!(short.offset(), 0);
}
