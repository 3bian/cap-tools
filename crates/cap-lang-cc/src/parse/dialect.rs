// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub type Foreign = fn(&[u8]) -> bool;

pub struct Dialect {
    pub name: &'static [u8],
    pub version: &'static [u8],
    pub c11: bool,
    pub gnu: bool,
    pub foreign: Foreign,
    pub cpp: bool,
}

fn cplusplus(word: &[u8]) -> bool {
    match word {
        b"class" | b"namespace" | b"template" | b"using" | b"public" | b"private"
        | b"protected" | b"friend" | b"operator" => true,
        _ => false,
    }
}

pub const DEFAULT: usize = 3;

pub static DIALECTS: [Dialect; 6] = [
    Dialect {
        name: b"c99",
        version: b"199901L",
        c11: false,
        gnu: false,
        foreign: cplusplus,
        cpp: false,
    },
    Dialect {
        name: b"gnu99",
        version: b"199901L",
        c11: true,
        gnu: true,
        foreign: cplusplus,
        cpp: false,
    },
    Dialect {
        name: b"c11",
        version: b"201112L",
        c11: true,
        gnu: false,
        foreign: cplusplus,
        cpp: false,
    },
    Dialect {
        name: b"gnu11",
        version: b"201112L",
        c11: true,
        gnu: true,
        foreign: cplusplus,
        cpp: false,
    },
    Dialect {
        name: b"c17",
        version: b"201710L",
        c11: true,
        gnu: false,
        foreign: cplusplus,
        cpp: false,
    },
    Dialect {
        name: b"gnu17",
        version: b"201710L",
        c11: true,
        gnu: true,
        foreign: cplusplus,
        cpp: false,
    },
];

impl Dialect {
    pub fn find(name: &[u8]) -> Option<&'static Dialect> {
        let mut i = 0;
        while i < DIALECTS.len() {
            if DIALECTS[i].name == name {
                return Some(&DIALECTS[i]);
            }
            i += 1;
        }
        let rows = &crate::cpp::dialect::DIALECTS;
        i = 0;
        while i < rows.len() {
            if rows[i].name == name {
                return Some(&rows[i]);
            }
            i += 1;
        }
        None
    }
}
