// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::language::Language;

pub fn foreign(name: &[u8]) -> Option<(Language, &[u8])> {
    let (language, prefix): (Language, &[u8]) = if name.starts_with(b"c/") {
        (Language::C, b"c/")
    } else if name.starts_with(b"cxx/") {
        (Language::Cpp, b"cxx/")
    } else if name.starts_with(b"rust/") {
        (Language::Rust, b"rust/")
    } else {
        return None;
    };
    if name.len() == prefix.len() {
        return None;
    }
    Some((language, &name[prefix.len()..]))
}

pub fn separator(target: Language) -> &'static [u8] {
    match target {
        Language::Cpp | Language::Rust => b"::",
        _ => b"_",
    }
}

pub fn segment_end(name: &[u8], start: usize) -> usize {
    let mut i = start;
    while i < name.len() && name[i] != b'.' {
        i += 1;
    }
    i
}

pub fn under(open: &[u8], name: &[u8]) -> usize {
    let l = open.len();
    if l > 0 && name.len() > l + 1 && name[..l] == *open && name[l] == b'.' {
        l + 1
    } else {
        0
    }
}
