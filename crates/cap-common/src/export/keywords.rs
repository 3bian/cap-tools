// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::export::spelling::Keyword;

pub static KEYWORDS: [Keyword; 5] = [
    Keyword {
        head: b"if",
        role: b"else",
        c: b"else",
        rust: b"else",
    },
    Keyword {
        head: b"while",
        role: b"for",
        c: b"for",
        rust: b"",
    },
    Keyword {
        head: b"loop",
        role: b"for",
        c: b"for",
        rust: b"",
    },
    Keyword {
        head: b"loop",
        role: b"do",
        c: b"do",
        rust: b"",
    },
    Keyword {
        head: b"cast",
        role: b"as",
        c: b"",
        rust: b" as ",
    },
];
