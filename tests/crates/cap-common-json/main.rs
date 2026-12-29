// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::PathBuf;

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common_json::emitter::Emitter;
use cap_common_json::frame::{
    MAX_HEADER, MAX_HEADER_BYTES, format_header, parse_content_length, parse_header, read_frame,
    write_frame,
};
use cap_common_json::frame_status::FrameStatus;
use cap_common_json::header_status::HeaderStatus;
use cap_common_json::parse_error::ParseError;
use cap_common_json::reader::Reader;
use cap_common_json::span::Span;

#[test]
fn reader_validates_all_rfc8259_value_kinds() {
    let cases: [&[u8]; 12] = [
        b"null",
        b"true",
        b"false",
        b"0",
        b"-42",
        b"3.14159",
        b"-1.25e+10",
        b"6.02E-23",
        b"\"hello\\n\\t\\\"\\\\\\/\\b\\f\\u0041\\u00e9\\u2603\"",
        b"[]",
        b"[1, true, null, \"x\", {}, []]",
        b"{\"a\": 1, \"b\": [false, {\"nested\": -0.5e2}]}",
    ];
    for input in cases {
        let span = Reader::check(input).ok().expect("valid JSON document");
        assert!(!span.is_empty());
        assert_eq!(span.slice(input), input);
    }
}

#[test]
fn reader_rejects_malformed_json_with_accurate_positions() {
    let bad: [&[u8]; 14] = [
        b"",
        b"   ",
        b"tru",
        b"fals",
        b"nul",
        b"01",
        b"-01",
        b"1.",
        b"1e",
        b"{\"a\":1,}",
        b"[1,]",
        b"\"unterminated",
        b"\"bad\\xescape\"",
        b"\"bad\\u123g\"",
    ];
    for input in bad {
        let err = Reader::check(input)
            .err()
            .expect("must reject invalid JSON");
        assert!(!err.message().is_empty());
        assert!(err.position() <= input.len());
    }

    // Trailing garbage after valid value is rejected.
    let err = Reader::check(b"{} trailing")
        .err()
        .expect("trailing garbage");
    assert_eq!(err.position(), 3);

    // Unescaped control character inside string is rejected.
    let err = Reader::check(b"\"a\nb\"")
        .err()
        .expect("unescaped newline");
    assert_eq!(err.position(), 2);

    // Excessive nesting depth is rejected cleanly.
    let mut deep = vec![b'['; 600];
    deep.resize(1200, b']');
    assert!(Reader::check(&deep).is_err());
}

#[test]
fn reader_rule_methods_map_to_ebnf_productions() {
    let mut r = Reader::new(b"  {\"k\": [10, -2.5e+1, true, false, null]}  ");
    let doc = r.parse_document().ok().expect("document");
    assert_eq!(
        doc.slice(r.stream().bytes()),
        b"{\"k\": [10, -2.5e+1, true, false, null]}"
    );
    assert!(r.is_empty());

    let mut r_obj = Reader::new(b"{\"a\": 1}");
    assert_eq!(r_obj.parse_object().ok().expect("object").len(), 8);

    let mut r_mem = Reader::new(b"\"key\" : 42");
    let (ks, vs) = r_mem.parse_member().ok().expect("member");
    assert_eq!(ks.slice(b"\"key\" : 42"), b"\"key\"");
    assert_eq!(vs.slice(b"\"key\" : 42"), b"42");

    let mut r_arr = Reader::new(b"[1, 2]");
    assert_eq!(r_arr.parse_array().ok().expect("array").len(), 6);

    let mut r_str = Reader::new(b"\"abc\"");
    assert_eq!(r_str.parse_string().ok().expect("string").len(), 5);

    let mut r_num = Reader::new(b"-12.34e-5");
    assert_eq!(r_num.parse_number().ok().expect("number").len(), 9);

    let mut r_int = Reader::new(b"12345");
    assert_eq!(r_int.parse_integer().ok().expect("integer").len(), 5);

    let mut r_frac = Reader::new(b".789");
    assert_eq!(r_frac.parse_fraction().ok().expect("fraction").len(), 4);

    let mut r_exp = Reader::new(b"E+12");
    assert_eq!(r_exp.parse_exponent().ok().expect("exponent").len(), 4);

    let mut r_bool = Reader::new(b"true");
    assert!(r_bool.parse_boolean().ok().expect("boolean"));

    let mut r_null = Reader::new(b"null");
    assert!(r_null.parse_null().is_ok());
}

#[test]
fn reader_navigation_and_decoding_match_lsp_and_dap_needs() {
    let msg = br#"{"jsonrpc":"2.0","id":7,"method":"textDocument/hover","params":{"textDocument":{"uri":"file:///a\"b\\c.lisp"},"position":{"line":12,"character":34},"flags":[true,false,-9223372036854775808,9223372036854775807,18446744073709551615]}}"#;
    let reader = Reader::new(msg);
    assert!(Reader::check(msg).is_ok());

    let id = reader.find_member(0, b"id").expect("id");
    assert_eq!(reader.decode_u64(id.start), Some(7));
    assert_eq!(id.slice(msg), b"7");

    let method = reader.find_member(0, b"method").expect("method");
    assert!(reader.string_equals(method.start, b"textDocument/hover"));
    assert!(!reader.string_equals(method.start, b"textDocument/definition"));

    let uri_span = reader
        .find_path(0, &[b"params", b"textDocument", b"uri"])
        .expect("uri");
    let mut uri_out = [0u8; 64];
    let ulen = reader
        .decode_string(uri_span.start, &mut uri_out)
        .expect("decode uri");
    assert_eq!(&uri_out[..ulen], b"file:///a\"b\\c.lisp");

    // Buffer overflow returns None rather than silently truncating.
    let mut tiny = [0u8; 4];
    assert_eq!(reader.decode_string(uri_span.start, &mut tiny), None);

    // Array iteration via array_first + array_next.
    let flags = reader.find_path(0, &[b"params", b"flags"]).expect("flags");
    let e0 = reader.array_first(flags.start).expect("e0");
    assert_eq!(reader.decode_bool(e0.start), Some(true));
    let e1 = reader.array_next(e0.start).expect("e1");
    assert_eq!(reader.decode_bool(e1.start), Some(false));
    let e2 = reader.array_next(e1.start).expect("e2");
    assert_eq!(reader.decode_i64(e2.start), Some(i64::MIN));
    let e3 = reader.array_next(e2.start).expect("e3");
    assert_eq!(reader.decode_i64(e3.start), Some(i64::MAX));
    let e4 = reader.array_next(e3.start).expect("e4");
    assert_eq!(reader.decode_u64(e4.start), Some(u64::MAX));
    assert!(reader.array_next(e4.start).is_none());

    // UTF-8 \uXXXX escape decoding and lone surrogate replacement (U+FFFD).
    let esc = br#""\u0041\u00e9\u2603\ud800\b\f""#;
    let r_esc = Reader::new(esc);
    let mut decoded = [0u8; 32];
    let n = r_esc.decode_string(0, &mut decoded).expect("decode utf8");
    let expected: &[u8] = &[
        b'A', 0xc3, 0xa9, 0xe2, 0x98, 0x83, 0xef, 0xbf, 0xbd, 0x08, 0x0c,
    ];
    assert_eq!(&decoded[..n], expected);
    assert!(r_esc.string_equals(0, expected));
}

#[test]
fn emitter_builds_valid_compact_json_and_tracks_overflow() {
    let mut buf = [0u8; 512];
    let mut em = Emitter::new(&mut buf);
    assert!(em.is_empty());
    em.begin_object();
    em.string_member(b"jsonrpc", b"2.0");
    em.raw_member(b"id", b"42");
    em.i64_member(b"delta", -32601);
    em.u64_member(b"count", 99);
    em.bool_member(b"ok", true);
    em.null_member(b"empty");
    em.hex_member(b"pc", 0x8000_1234);
    em.key(b"list");
    em.begin_array();
    em.string_value(b"a\"b\\c\n\r\t\x01");
    em.begin_string();
    em.string_piece(b"part1-");
    em.string_piece(b"part2");
    em.end_string();
    em.raw_value(b"false");
    em.end_array();
    em.end_object();
    assert!(!em.overflowed());
    assert!(!em.is_empty());

    let expected = br#"{"jsonrpc":"2.0","id":42,"delta":-32601,"count":99,"ok":true,"empty":null,"pc":"0x80001234","list":["a\"b\\c\n\r\t\u0001","part1-part2",false]}"#;
    assert_eq!(em.as_slice(), expected);
    assert!(Reader::check(em.as_slice()).is_ok());

    // Overflow flag triggers cleanly without panicking.
    let mut small = [0u8; 8];
    let mut em_small = Emitter::new(&mut small);
    em_small.begin_object();
    em_small.string_member(b"longkey", b"longvalue");
    em_small.end_object();
    assert!(em_small.overflowed());

    em_small.clear();
    assert!(!em_small.overflowed());
    assert!(em_small.is_empty());
}

#[test]
fn content_length_header_formatting_and_streaming_parsing() {
    let mut hdr = [0u8; MAX_HEADER_BYTES];
    let n = format_header(1234, &mut hdr).expect("format header");
    assert_eq!(&hdr[..n], b"Content-Length: 1234\r\n\r\n");

    let mut tiny = [0u8; 8];
    assert_eq!(format_header(1234, &mut tiny), None);

    assert_eq!(
        parse_content_length(b"Content-Type: application/json\r\ncontent-length: 55", 1024),
        Some(55)
    );
    assert_eq!(
        parse_content_length(b"CONTENT-LENGTH:\t 99 \r\n", 1024),
        Some(99)
    );
    assert_eq!(parse_content_length(b"Content-Length: 9999", 1024), None);
    assert_eq!(parse_content_length(b"Content-Length: abc", 1024), None);
    assert_eq!(parse_content_length(b"NoColonHeader", 1024), None);

    assert!(parse_header(b"Content-Length: 10\r\n", MAX_HEADER) == HeaderStatus::Incomplete);
    assert!(
        parse_header(b"Content-Length: 10\r\n\r\n{\"a\":1234}", MAX_HEADER)
            == HeaderStatus::Ok {
                body_len: 10,
                header_end: 22,
            }
    );
    assert!(parse_header(b"X-Other: 1\r\n\r\n{}", MAX_HEADER) == HeaderStatus::Malformed(10));
    let oversized = vec![b'a'; MAX_HEADER + 8];
    assert!(parse_header(&oversized, MAX_HEADER) == HeaderStatus::TooLong);
}

#[test]
fn system_read_frame_and_write_frame_round_trip_and_reject_hostile_input() {
    let mut system = System::new();
    let dir = std::env::temp_dir().join(format!("cap-common-json-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("frames.bin");
    let path_bytes = path.to_str().expect("utf8 path").as_bytes();

    // Write two frames via write_frame and read them back via read_frame.
    let wfd = system.open(path_bytes, Access::Write).expect("open write");
    assert!(write_frame(&mut system, wfd, b"{\"seq\":1}"));
    assert!(write_frame(&mut system, wfd, b"{\"seq\":2,\"ok\":true}"));
    system.close(wfd);

    let rfd = system.open(path_bytes, Access::Read).expect("open read");
    let mut out = [0u8; 256];
    assert!(read_frame(&mut system, rfd, &mut out) == FrameStatus::Ok(9));
    assert_eq!(&out[..9], b"{\"seq\":1}");
    assert!(read_frame(&mut system, rfd, &mut out) == FrameStatus::Ok(19));
    assert_eq!(&out[..19], b"{\"seq\":2,\"ok\":true}");
    assert!(read_frame(&mut system, rfd, &mut out) == FrameStatus::Eof);
    system.close(rfd);

    // Hostile frames all return Malformed cleanly.
    let hostile: [&[u8]; 5] = [
        b"Content-Length: 0\r\n\r\n",
        b"Content-Length: 999999999\r\n\r\n{}",
        b"Content-Length: xyz\r\n\r\n{}",
        b"Content-Length: 50\r\n\r\n{\"short\":1}",
        b"InvalidHeaderWithoutColon\r\n\r\n",
    ];
    for (idx, payload) in hostile.iter().enumerate() {
        let hpath = dir.join(format!("hostile-{idx}.bin"));
        std::fs::write(&hpath, payload).expect("write hostile");
        let hbytes = hpath.to_str().expect("path").as_bytes();
        let fd = system.open(hbytes, Access::Read).expect("open hostile");
        assert!(
            read_frame(&mut system, fd, &mut out) == FrameStatus::Malformed,
            "hostile case {idx}"
        );
        system.close(fd);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn span_and_parse_error_accessors_work() {
    let s = Span::new(2, 5);
    assert!(!s.is_empty());
    assert_eq!(s.len(), 3);
    assert_eq!(s.slice(b"abcdef"), b"cde");
    assert!(Span::new(5, 2).is_empty());
    assert_eq!(Span::new(5, 2).slice(b"abcdef"), b"");

    let e = ParseError::new(17, b"expected `:`");
    assert_eq!(e.position(), 17);
    assert_eq!(e.message(), b"expected `:`");
}

#[test]
fn grammar_ebnf_rules_map_one_to_one_to_reader_parse_functions() {
    let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let grammar =
        std::fs::read_to_string(crate_dir.join("src/grammar.ebnf")).expect("read grammar.ebnf");
    let reader =
        std::fs::read_to_string(crate_dir.join("src/reader.rs")).expect("read reader.rs");

    let mut checked = 0usize;
    for line in grammar.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("(*") || trimmed.starts_with('*') {
            continue;
        }
        if let Some((lhs, _)) = trimmed.split_once('=') {
            let rule = lhs.trim();
            if rule.bytes().next().is_some_and(|b| b.is_ascii_lowercase()) {
                let expected = format!("pub fn parse_{rule}(");
                assert!(
                    reader.contains(&expected),
                    "missing `{expected}` for EBNF rule `{rule}`"
                );
                checked += 1;
            }
        }
    }
    assert!(
        checked >= 12,
        "expected at least 12 non-lexical JSON EBNF rules, found {checked}"
    );
}
