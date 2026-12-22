// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::export::spelling::Spelling;

pub static SPELLINGS: [Spelling; 39] = [
    Spelling {
        head: b"let",
        c: b"",
        rust: b"let",
    },
    Spelling {
        head: b"if",
        c: b"if",
        rust: b"if",
    },
    Spelling {
        head: b"while",
        c: b"while",
        rust: b"while",
    },
    Spelling {
        head: b"loop",
        c: b"",
        rust: b"loop",
    },
    Spelling {
        head: b"break",
        c: b"break",
        rust: b"break",
    },
    Spelling {
        head: b"continue",
        c: b"continue",
        rust: b"continue",
    },
    Spelling {
        head: b"return",
        c: b"return",
        rust: b"return",
    },
    Spelling {
        head: b"switch",
        c: b"switch",
        rust: b"match",
    },
    Spelling {
        head: b"case",
        c: b"case",
        rust: b"",
    },
    Spelling {
        head: b"default",
        c: b"default",
        rust: b"",
    },
    Spelling {
        head: b"go",
        c: b"goto",
        rust: b"",
    },
    Spelling {
        head: b"borrow",
        c: b"&",
        rust: b"&",
    },
    Spelling {
        head: b"borrow-mut",
        c: b"&",
        rust: b"&mut ",
    },
    Spelling {
        head: b"deref",
        c: b"*",
        rust: b"*",
    },
    Spelling {
        head: b"addr-of",
        c: b"&",
        rust: b"&raw const ",
    },
    Spelling {
        head: b"add.wrap",
        c: b" + ",
        rust: b"",
    },
    Spelling {
        head: b"add.trap",
        c: b" + ",
        rust: b" + ",
    },
    Spelling {
        head: b"sub.wrap",
        c: b" - ",
        rust: b"",
    },
    Spelling {
        head: b"sub.trap",
        c: b" - ",
        rust: b" - ",
    },
    Spelling {
        head: b"mul.wrap",
        c: b" * ",
        rust: b"",
    },
    Spelling {
        head: b"mul.trap",
        c: b" * ",
        rust: b" * ",
    },
    Spelling {
        head: b"div",
        c: b" / ",
        rust: b"",
    },
    Spelling {
        head: b"div.trap",
        c: b" / ",
        rust: b" / ",
    },
    Spelling {
        head: b"rem",
        c: b" % ",
        rust: b"",
    },
    Spelling {
        head: b"rem.trap",
        c: b" % ",
        rust: b" % ",
    },
    Spelling {
        head: b"shl.trap",
        c: b" << ",
        rust: b" << ",
    },
    Spelling {
        head: b"shl.mask",
        c: b" << ",
        rust: b"",
    },
    Spelling {
        head: b"shr.trap",
        c: b" >> ",
        rust: b" >> ",
    },
    Spelling {
        head: b"sar.trap",
        c: b" >> ",
        rust: b" >> ",
    },
    Spelling {
        head: b"and",
        c: b" & ",
        rust: b" & ",
    },
    Spelling {
        head: b"or",
        c: b" | ",
        rust: b" | ",
    },
    Spelling {
        head: b"xor",
        c: b" ^ ",
        rust: b" ^ ",
    },
    Spelling {
        head: b"not",
        c: b"~",
        rust: b"!",
    },
    Spelling {
        head: b"eq",
        c: b" == ",
        rust: b" == ",
    },
    Spelling {
        head: b"ne",
        c: b" != ",
        rust: b" != ",
    },
    Spelling {
        head: b"lt",
        c: b" < ",
        rust: b" < ",
    },
    Spelling {
        head: b"le",
        c: b" <= ",
        rust: b" <= ",
    },
    Spelling {
        head: b"gt",
        c: b" > ",
        rust: b" > ",
    },
    Spelling {
        head: b"ge",
        c: b" >= ",
        rust: b" >= ",
    },
];
