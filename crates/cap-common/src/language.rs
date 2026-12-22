// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    C,
    Cpp,
    Lisp,
    Rust,
    Assembly,
    Gnu,
    GnuPreprocessed,
    Object,
}

pub static EXTENSIONS: [(&[u8], Language); 15] = [
    (b".s.lisp", Language::Assembly),
    (b".lisp", Language::Lisp),
    (b".cap", Language::Lisp),
    (b".c", Language::C),
    (b".cc", Language::Cpp),
    (b".cpp", Language::Cpp),
    (b".cxx", Language::Cpp),
    (b".c++", Language::Cpp),
    (b".C", Language::Cpp),
    (b".rs", Language::Rust),
    (b".s", Language::Gnu),
    (b".S", Language::GnuPreprocessed),
    (b".sx", Language::GnuPreprocessed),
    (b".o", Language::Object),
    (b".a", Language::Object),
];

pub struct Converter {
    pub language: Language,
    pub program: &'static [u8],
    pub dialect: &'static [u8],
    pub target: bool,
    pub infer: bool,
}

pub static CONVERTERS: [Converter; 5] = [
    Converter {
        language: Language::C,
        program: b"cap-lang-cc",
        dialect: b"",
        target: true,
        infer: true,
    },
    Converter {
        language: Language::Cpp,
        program: b"cap-lang-cc",
        dialect: b"c++",
        target: true,
        infer: true,
    },
    Converter {
        language: Language::Rust,
        program: b"cap-lang-rustc",
        dialect: b"",
        target: false,
        infer: false,
    },
    Converter {
        language: Language::Gnu,
        program: b"cap-lang-asm",
        dialect: b"",
        target: true,
        infer: false,
    },
    Converter {
        language: Language::GnuPreprocessed,
        program: b"cap-lang-asm",
        dialect: b"",
        target: true,
        infer: false,
    },
];

impl Language {
    pub fn is_assembly(self) -> bool {
        self == Language::Assembly || self == Language::Gnu || self == Language::GnuPreprocessed
    }

    pub fn is_gnu(self) -> bool {
        self == Language::Gnu || self == Language::GnuPreprocessed
    }

    pub fn parse(path: &[u8]) -> Option<Language> {
        let mut i = 0;
        while i < EXTENSIONS.len() {
            let e = EXTENSIONS[i].0;
            if path.len() > e.len() && &path[path.len() - e.len()..] == e {
                return Some(EXTENSIONS[i].1);
            }
            i += 1;
        }
        None
    }

    pub fn from_name(name: &[u8]) -> Option<Language> {
        match name {
            b"c" => Some(Language::C),
            b"c++" => Some(Language::Cpp),
            b"rust" => Some(Language::Rust),
            b"asm" => Some(Language::Gnu),
            b"lisp" => Some(Language::Lisp),
            _ => None,
        }
    }

    pub fn converter(self) -> Option<&'static Converter> {
        let mut i = 0;
        while i < CONVERTERS.len() {
            if CONVERTERS[i].language == self {
                return Some(&CONVERTERS[i]);
            }
            i += 1;
        }
        None
    }
}
