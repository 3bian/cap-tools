// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::severity::Severity;
use cap_common::text::number::parse_decimal;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Off,
    Info,
    Warning,
    Error,
}

impl Level {
    pub fn parse(word: &[u8]) -> Option<Level> {
        let w = if !word.is_empty() && word[0] == b':' {
            &word[1..]
        } else {
            word
        };
        match w {
            b"off" => Some(Level::Off),
            b"info" => Some(Level::Info),
            b"warning" => Some(Level::Warning),
            b"error" => Some(Level::Error),
            _ => None,
        }
    }

    pub fn severity(self) -> Severity {
        match self {
            Level::Error => Severity::Error,
            Level::Warning => Severity::Warning,
            _ => Severity::Note,
        }
    }
}

pub const NAME: usize = 32;

#[derive(Clone, Copy)]
pub struct Rule {
    pub name: [u8; NAME],
    pub name_length: usize,
    pub code: [u8; 4],
    pub level: Level,
    pub keep: u64,
    pub has_keep: bool,
    pub fix: bool,
    pub check: bool,
    pub rust: bool,
    pub checked: bool,
    pub table: &'static [u8],
    pub body: usize,
}

impl Rule {
    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }

    pub fn statements(&self) -> &'static [u8] {
        &self.table[self.body..]
    }
}

pub const RULES: usize = 16;

pub static TABLES: [&[u8]; RULES] = [
    include_bytes!("../../../tables/lint/unused-binding.lisp"),
    include_bytes!("../../../tables/lint/unused-private-var.lisp"),
    include_bytes!("../../../tables/lint/unused-import.lisp"),
    include_bytes!("../../../tables/lint/unresolved-symbol.lisp"),
    include_bytes!("../../../tables/lint/shadowed-var.lisp"),
    include_bytes!("../../../tables/lint/redundant-let.lisp"),
    include_bytes!("../../../tables/lint/redundant-do.lisp"),
    include_bytes!("../../../tables/lint/missing-else-branch.lisp"),
    include_bytes!("../../../tables/lint/invalid-arity.lisp"),
    include_bytes!("../../../tables/lint/type-mismatch.lisp"),
    include_bytes!("../../../tables/lint/loop-without-recur.lisp"),
    include_bytes!("../../../tables/lint/inline-def.lisp"),
    include_bytes!("../../../tables/lint/misplaced-docstring.lisp"),
    include_bytes!("../../../tables/lint/redundant-call.lisp"),
    include_bytes!("../../../tables/lint/old-shape.lisp"),
    include_bytes!("../../../tables/lint/base-rust.lisp"),
];

fn space(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' || c == b','
}

fn word<'a>(line: &'a [u8], i: &mut usize) -> &'a [u8] {
    while *i < line.len() && space(line[*i]) {
        *i += 1;
    }
    let start = *i;
    while *i < line.len()
        && !space(line[*i])
        && line[*i] != b'{'
        && line[*i] != b'}'
        && line[*i] != b'('
        && line[*i] != b')'
    {
        *i += 1;
    }
    &line[start..*i]
}

const MOST_DIGITS: u64 = 999_999_999_999_999_999;

pub fn parse(table: &'static [u8]) -> Option<Rule> {
    let mut r = Rule {
        name: [0; NAME],
        name_length: 0,
        code: [0; 4],
        level: Level::Off,
        keep: 0,
        has_keep: false,
        fix: false,
        check: false,
        rust: false,
        checked: false,
        table,
        body: 0,
    };
    let mut at = 0;
    while at < table.len() && (table[at] == b';' || table[at] == b'\n' || table[at] == b'\r') {
        while at < table.len() && table[at] != b'\n' {
            at += 1;
        }
        at += 1;
    }
    let mut end = at;
    while end < table.len() && table[end] != b'\n' {
        end += 1;
    }
    if at >= table.len() {
        return None;
    }
    let line = &table[at..end];
    r.body = if end < table.len() { end + 1 } else { end };
    let mut i = 0;
    if !line.starts_with(b"(lint ") {
        return None;
    }
    i += 6;
    let name = word(line, &mut i);
    if name.is_empty() || name.len() > NAME {
        return None;
    }
    r.name[..name.len()].copy_from_slice(name);
    r.name_length = name.len();
    while i < line.len() && line[i] != b'{' {
        i += 1;
    }
    i += 1;
    let mut has_code = false;
    let mut has_level = false;
    loop {
        let key = word(line, &mut i);
        if key.is_empty() {
            break;
        }
        let value = word(line, &mut i);
        match key {
            b":code" => {
                if value.len() != 4 {
                    return None;
                }
                r.code.copy_from_slice(value);
                has_code = true;
            }
            b":level" => {
                r.level = Level::parse(value)?;
                has_level = true;
            }
            b":keep" => {
                r.keep = parse_decimal(value, MOST_DIGITS)?;
                r.has_keep = true;
            }
            b":fix" => r.fix = value == b":old-shape",
            b":check" => r.check = true,
            b":rust" => r.rust = value == b"true",
            b":checked" => r.checked = value == b"true",
            _ => return None,
        }
    }
    if !has_code || !has_level {
        return None;
    }
    Some(r)
}

pub fn find(rules: &[Rule; RULES], name: &[u8]) -> Option<usize> {
    let n = if !name.is_empty() && name[0] == b':' {
        &name[1..]
    } else {
        name
    };
    let mut k = 0;
    while k < RULES {
        if rules[k].name() == n {
            return Some(k);
        }
        k += 1;
    }
    None
}

pub fn all() -> Option<[Rule; RULES]> {
    let first = parse(TABLES[0])?;
    let mut rules = [first; RULES];
    let mut k = 1;
    while k < RULES {
        rules[k] = parse(TABLES[k])?;
        k += 1;
    }
    Some(rules)
}
