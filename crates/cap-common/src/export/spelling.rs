// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::export::keywords::KEYWORDS;
use crate::export::spellings::SPELLINGS;
use crate::language::Language;

#[derive(Clone, Copy)]
pub struct Spelling {
    pub head: &'static [u8],
    pub c: &'static [u8],
    pub rust: &'static [u8],
}

pub fn spelling(head: &[u8], target: Language) -> Option<&'static [u8]> {
    let mut i = 0;
    while i < SPELLINGS.len() {
        if SPELLINGS[i].head == head {
            let s = match target {
                Language::C | Language::Cpp => SPELLINGS[i].c,
                Language::Rust => SPELLINGS[i].rust,
                _ => b"",
            };
            return if s.is_empty() { None } else { Some(s) };
        }
        i += 1;
    }
    None
}

pub fn spelled(head: &'static [u8], target: Language) -> &'static [u8] {
    match spelling(head, target) {
        Some(s) => s,
        None => head,
    }
}

#[derive(Clone, Copy)]
pub struct Keyword {
    pub head: &'static [u8],
    pub role: &'static [u8],
    pub c: &'static [u8],
    pub rust: &'static [u8],
}

pub fn keyword(head: &[u8], role: &'static [u8], target: Language) -> &'static [u8] {
    let mut i = 0;
    while i < KEYWORDS.len() {
        let k = KEYWORDS[i];
        if k.head == head && k.role == role {
            let s = match target {
                Language::C | Language::Cpp => k.c,
                Language::Rust => k.rust,
                _ => b"",
            };
            if !s.is_empty() {
                return s;
            }
        }
        i += 1;
    }
    role
}
