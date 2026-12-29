// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::edition::Edition;

const KEYWORDS: [&[u8]; 51] = [
    b"Self",
    b"_",
    b"abstract",
    b"as",
    b"async",
    b"await",
    b"become",
    b"box",
    b"break",
    b"const",
    b"continue",
    b"crate",
    b"do",
    b"dyn",
    b"else",
    b"enum",
    b"extern",
    b"false",
    b"final",
    b"fn",
    b"for",
    b"if",
    b"impl",
    b"in",
    b"let",
    b"loop",
    b"macro",
    b"match",
    b"mod",
    b"move",
    b"mut",
    b"override",
    b"priv",
    b"pub",
    b"ref",
    b"return",
    b"self",
    b"static",
    b"struct",
    b"super",
    b"trait",
    b"true",
    b"type",
    b"typeof",
    b"unsafe",
    b"unsized",
    b"use",
    b"virtual",
    b"where",
    b"while",
    b"yield",
];

pub fn keyword(text: &[u8], edition: Edition) -> bool {
    if text == b"try" || (text == b"gen" && edition == Edition::Rust2024) {
        return true;
    }
    let mut i = 0;
    while i < KEYWORDS.len() {
        if KEYWORDS[i] == text {
            return true;
        }
        i += 1;
    }
    false
}
