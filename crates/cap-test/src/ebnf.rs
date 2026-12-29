// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod grammar;
pub mod part;
pub mod rule;
pub mod shape;

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_query::problem::Problem;

pub use crate::ebnf::grammar::Grammar;
pub use crate::ebnf::part::Part;
pub use crate::ebnf::rule::Rule;
pub use crate::ebnf::shape::Shape;

pub const MAX_FN_NAME: usize = 96;
pub const MAX_PARSER_FNS: usize = 512;
pub const NONE: u32 = u32::MAX;
pub const PARTS: usize = 16384;
pub const RULES: usize = 1024;
pub const SOURCE: usize = 131072;

static LEXICAL_RULE_NAMES: [&[u8]; 29] = [
    b"alnum",
    b"alpha",
    b"any",
    b"bin",
    b"char",
    b"comment",
    b"digit",
    b"digits",
    b"dot-subsequent",
    b"eof",
    b"eol",
    b"escape",
    b"explicit-sign",
    b"hex",
    b"ident_continue",
    b"ident_start",
    b"initial",
    b"letter",
    b"letters",
    b"line",
    b"newline",
    b"nondelim",
    b"oct",
    b"run",
    b"sign-subsequent",
    b"skip",
    b"space",
    b"subsequent",
    b"whitespace",
];

pub fn check_parser_coverage(
    system: &mut System,
    grammar_path: &[u8],
    parser_paths: &[&[u8]],
    out: &mut Output,
) -> Result<usize, Problem> {
    let fd = match system.open(grammar_path, Access::Read) {
        Ok(f) => f,
        Err(_) => return Err(Problem::new(b"C006", &[b"cannot open grammar ", grammar_path])),
    };
    let mut buf = [0u8; SOURCE];
    let mut len = 0usize;
    while len < buf.len() {
        match system.read(fd, &mut buf[len..]) {
            Ok(0) => break,
            Ok(n) => len += n,
            Err(_) => {
                system.close(fd);
                return Err(Problem::new(b"C006", &[b"cannot read grammar ", grammar_path]));
            }
        }
    }
    system.close(fd);

    let mut grammar = Grammar::new();
    if let Err(byte) = grammar.parse(&buf[..len]) {
        let mut num = [0u8; 20];
        let nn = decimal(byte as u64, &mut num);
        return Err(Problem::new(
            b"E002",
            &[grammar_path, b": not valid EBNF at byte ", &num[..nn]],
        ));
    }

    let mut names = [[0u8; MAX_FN_NAME]; MAX_PARSER_FNS];
    let mut lens = [0usize; MAX_PARSER_FNS];
    let mut fn_count = 0usize;

    let mut p = 0;
    while p < parser_paths.len() {
        let path = parser_paths[p];
        let pfd = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(Problem::new(b"C006", &[b"cannot open parser ", path])),
        };
        let mut input = match Input::new(system, pfd, None, 4) {
            Ok(i) => i,
            Err(_) => {
                system.close(pfd);
                return Err(Problem::new(b"C006", &[b"cannot read parser ", path]));
            }
        };
        collect_parser_fns_input(system, &mut input, &mut names, &mut lens, &mut fn_count);
        input.finish();
        system.close(pfd);
        p += 1;
    }

    let mut missing = 0usize;
    let mut checked = 0usize;
    let mut expected = [0u8; MAX_FN_NAME];
    let mut r = 0;
    while r < grammar.rule_count {
        if !grammar.is_lexical_rule(r) {
            checked += 1;
            let rname = grammar.rule_name(r);
            let elen = expected_parser_fn(rname, &mut expected);
            if !has_fn(&expected[..elen], &names, &lens, fn_count) {
                missing += 1;
                let _ = out.write(system, b"(ebnf-missing {:grammar \"");
                let _ = out.write(system, grammar_path);
                let _ = out.write(system, b"\", :rule \"");
                let _ = out.write(system, rname);
                let _ = out.write(system, b"\", :expected \"");
                let _ = out.write(system, &expected[..elen]);
                let _ = out.write(system, b"\"})\n");
            }
        }
        r += 1;
    }
    if missing == 0 {
        let mut nbuf = [0u8; 20];
        let nlen = decimal(checked as u64, &mut nbuf);
        let _ = out.write(system, b"(ebnf-ok {:grammar \"");
        let _ = out.write(system, grammar_path);
        let _ = out.write(system, b"\", :checked ");
        let _ = out.write(system, &nbuf[..nlen]);
        let _ = out.write(system, b"})\n");
    }
    Ok(missing)
}

pub fn collect_parser_fns(
    source: &[u8],
    names: &mut [[u8; MAX_FN_NAME]; MAX_PARSER_FNS],
    lens: &mut [usize; MAX_PARSER_FNS],
    count: &mut usize,
) {
    let mut i = 0usize;
    let mut expect_fn_name = false;
    while i < source.len() {
        let c = source[i];
        if c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' {
            i += 1;
            continue;
        }
        if c == b'/' && i + 1 < source.len() && source[i + 1] == b'/' {
            while i < source.len() && source[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && i + 1 < source.len() && source[i + 1] == b'*' {
            let mut depth = 0u32;
            while i < source.len() {
                if i + 1 < source.len() && source[i] == b'/' && source[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if i + 1 < source.len() && source[i] == b'*' && source[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if c == b'"' || ((c == b'b' || c == b'c') && i + 1 < source.len() && source[i + 1] == b'"')
        {
            i += if c == b'"' { 1 } else { 2 };
            while i < source.len() {
                if source[i] == b'\\' && i + 1 < source.len() {
                    i += 2;
                } else if source[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            expect_fn_name = false;
            continue;
        }
        if (c == b'r' || (c == b'b' && i + 1 < source.len() && source[i + 1] == b'r'))
            && i + 1 < source.len()
        {
            let mut j = if c == b'r' { i + 1 } else { i + 2 };
            let mut hashes = 0usize;
            while j < source.len() && source[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < source.len() && source[j] == b'"' {
                j += 1;
                while j < source.len() {
                    if source[j] == b'"' {
                        let mut k = 0usize;
                        while k < hashes && j + 1 + k < source.len() && source[j + 1 + k] == b'#' {
                            k += 1;
                        }
                        if k == hashes {
                            j += 1 + hashes;
                            break;
                        }
                    }
                    j += 1;
                }
                i = j;
                expect_fn_name = false;
                continue;
            }
        }
        if c == b'\'' {
            if i + 2 < source.len() && source[i + 1] == b'\\' {
                i += 2;
                while i < source.len() && source[i] != b'\'' {
                    i += 1;
                }
                if i < source.len() {
                    i += 1;
                }
                expect_fn_name = false;
                continue;
            }
            if i + 2 < source.len() && source[i + 2] == b'\'' {
                i += 3;
                expect_fn_name = false;
                continue;
            }
            i += 1;
            expect_fn_name = false;
            continue;
        }
        if is_rust_ident_start(c) {
            let start = i;
            i += 1;
            while i < source.len() && is_rust_ident_continue(source[i]) {
                i += 1;
            }
            let tok = &source[start..i];
            if expect_fn_name {
                record_fn_name(tok, names, lens, count);
                expect_fn_name = false;
            } else if tok == b"fn" {
                expect_fn_name = true;
            }
            continue;
        }
        expect_fn_name = false;
        i += 1;
    }
}

pub fn expected_parser_fn(rule_name: &[u8], out: &mut [u8; MAX_FN_NAME]) -> usize {
    let prefix = b"parse_";
    let mut n = 0usize;
    while n < prefix.len() && n < MAX_FN_NAME {
        out[n] = prefix[n];
        n += 1;
    }
    let mut i = 0usize;
    while i < rule_name.len() && n < MAX_FN_NAME {
        out[n] = if rule_name[i] == b'-' {
            b'_'
        } else {
            rule_name[i]
        };
        n += 1;
        i += 1;
    }
    n
}

fn collect_parser_fns_input(
    system: &mut System,
    input: &mut Input,
    names: &mut [[u8; MAX_FN_NAME]; MAX_PARSER_FNS],
    lens: &mut [usize; MAX_PARSER_FNS],
    count: &mut usize,
) {
    let mut i = 0u64;
    let mut expect_fn_name = false;
    while let Some(c) = input_byte(system, input, i) {
        if c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' {
            i += 1;
            continue;
        }
        if c == b'/' && input_byte(system, input, i + 1) == Some(b'/') {
            i += 2;
            while let Some(d) = input_byte(system, input, i) {
                if d == b'\n' {
                    break;
                }
                i += 1;
            }
            continue;
        }
        if c == b'/' && input_byte(system, input, i + 1) == Some(b'*') {
            let mut depth = 0u32;
            while let Some(d) = input_byte(system, input, i) {
                if d == b'/' && input_byte(system, input, i + 1) == Some(b'*') {
                    depth += 1;
                    i += 2;
                } else if d == b'*' && input_byte(system, input, i + 1) == Some(b'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if c == b'"' || ((c == b'b' || c == b'c') && input_byte(system, input, i + 1) == Some(b'"'))
        {
            i += if c == b'"' { 1 } else { 2 };
            while let Some(d) = input_byte(system, input, i) {
                if d == b'\\' {
                    i += 2;
                } else if d == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            expect_fn_name = false;
            continue;
        }
        if c == b'r' || (c == b'b' && input_byte(system, input, i + 1) == Some(b'r')) {
            let mut j = if c == b'r' { i + 1 } else { i + 2 };
            let mut hashes = 0u64;
            while input_byte(system, input, j) == Some(b'#') {
                hashes += 1;
                j += 1;
            }
            if input_byte(system, input, j) == Some(b'"') {
                j += 1;
                while let Some(d) = input_byte(system, input, j) {
                    if d == b'"' {
                        let mut k = 0u64;
                        while k < hashes && input_byte(system, input, j + 1 + k) == Some(b'#') {
                            k += 1;
                        }
                        if k == hashes {
                            j += 1 + hashes;
                            break;
                        }
                    }
                    j += 1;
                }
                i = j;
                expect_fn_name = false;
                continue;
            }
        }
        if c == b'\'' {
            if input_byte(system, input, i + 1) == Some(b'\\') {
                i += 2;
                while let Some(d) = input_byte(system, input, i) {
                    i += 1;
                    if d == b'\'' {
                        break;
                    }
                }
                expect_fn_name = false;
                continue;
            }
            if input_byte(system, input, i + 2) == Some(b'\'') {
                i += 3;
                expect_fn_name = false;
                continue;
            }
            i += 1;
            expect_fn_name = false;
            continue;
        }
        if is_rust_ident_start(c) {
            let mut buf = [0u8; MAX_FN_NAME];
            let mut len = 0usize;
            while let Some(d) = input_byte(system, input, i) {
                if !is_rust_ident_continue(d) {
                    break;
                }
                if len < MAX_FN_NAME {
                    buf[len] = d;
                    len += 1;
                }
                i += 1;
            }
            let tok = &buf[..len];
            if expect_fn_name {
                record_fn_name(tok, names, lens, count);
                expect_fn_name = false;
            } else if tok == b"fn" {
                expect_fn_name = true;
            }
            continue;
        }
        expect_fn_name = false;
        i += 1;
    }
}

fn has_fn(
    target: &[u8],
    names: &[[u8; MAX_FN_NAME]; MAX_PARSER_FNS],
    lens: &[usize; MAX_PARSER_FNS],
    count: usize,
) -> bool {
    let mut i = 0;
    while i < count {
        if &names[i][..lens[i]] == target {
            return true;
        }
        i += 1;
    }
    false
}

fn input_byte(system: &mut System, input: &mut Input, at: u64) -> Option<u8> {
    match input.byte(system, at) {
        Ok(Some(b)) => Some(b),
        _ => None,
    }
}

fn is_lexical_rule_name(name: &[u8]) -> bool {
    if name == b"ws" {
        return true;
    }
    let mut i = 0;
    while i < LEXICAL_RULE_NAMES.len() {
        if LEXICAL_RULE_NAMES[i] == name {
            return true;
        }
        i += 1;
    }
    false
}

fn is_rust_ident_continue(b: u8) -> bool {
    b == b'_' || b.is_ascii_alphanumeric()
}

fn is_rust_ident_start(b: u8) -> bool {
    b == b'_' || b.is_ascii_alphabetic()
}

fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn record_fn_name(
    name: &[u8],
    names: &mut [[u8; MAX_FN_NAME]; MAX_PARSER_FNS],
    lens: &mut [usize; MAX_PARSER_FNS],
    count: &mut usize,
) {
    if !name.starts_with(b"parse_") || name.is_empty() || *count >= MAX_PARSER_FNS {
        return;
    }
    let mut i = 0;
    while i < *count {
        if &names[i][..lens[i]] == name {
            return;
        }
        i += 1;
    }
    let n = if name.len() > MAX_FN_NAME {
        MAX_FN_NAME
    } else {
        name.len()
    };
    names[*count][..n].copy_from_slice(&name[..n]);
    lens[*count] = n;
    *count += 1;
}
