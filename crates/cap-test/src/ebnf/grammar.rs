// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::NONE;
use super::PARTS;
use super::Part;
use super::RULES;
use super::Rule;
use super::SOURCE;
use super::Shape;
use super::is_lexical_rule_name;
use super::name_byte;

pub struct Grammar {
    pub source: [u8; SOURCE],
    pub length: usize,
    pub parts: [Part; PARTS],
    pub count: usize,
    pub rules: [Rule; RULES],
    pub rule_count: usize,
    pub(super) at: usize,
}

impl Grammar {
    pub fn find(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.rule_count {
            if self.rule_name(i) == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn is_lexical_rule(&self, rule: usize) -> bool {
        if rule >= self.rule_count {
            return false;
        }
        let name = self.rule_name(rule);
        if name.is_empty() || name[0].is_ascii_uppercase() {
            return true;
        }
        if is_lexical_rule_name(name) {
            return true;
        }
        self.part_has_except(self.rules[rule].root)
    }

    pub fn new() -> Grammar {
        Grammar {
            source: [0; SOURCE],
            length: 0,
            parts: [Part {
                shape: Shape::Terminal,
                start: 0,
                length: 0,
                first: NONE,
                next: NONE,
            }; PARTS],
            count: 0,
            rules: [Rule {
                start: 0,
                length: 0,
                root: NONE,
            }; RULES],
            rule_count: 0,
            at: 0,
        }
    }

    pub fn parse(&mut self, text: &[u8]) -> Result<(), usize> {
        if text.len() > SOURCE {
            return Err(SOURCE);
        }
        self.source[..text.len()].copy_from_slice(text);
        self.length = text.len();
        self.at = 0;
        loop {
            self.space();
            if self.at >= self.length {
                return Ok(());
            }
            let start = self.at;
            let n = self.name();
            if n == 0 {
                return Err(self.at);
            }
            self.space();
            if self.peek() != Some(b'=') {
                return Err(self.at);
            }
            self.at += 1;
            let root = self.choice()?;
            self.space();
            if self.peek() != Some(b';') {
                return Err(self.at);
            }
            self.at += 1;
            if self.rule_count == RULES {
                return Err(self.at);
            }
            self.rules[self.rule_count] = Rule {
                start: start as u32,
                length: n as u32,
                root,
            };
            self.rule_count += 1;
        }
    }

    pub fn rule_name(&self, rule: usize) -> &[u8] {
        let r = self.rules[rule];
        self.text(r.start, r.length)
    }

    pub fn text(&self, start: u32, length: u32) -> &[u8] {
        &self.source[start as usize..(start + length) as usize]
    }

    pub(super) fn add(&mut self, shape: Shape, start: usize, length: usize) -> Result<u32, usize> {
        if self.count == PARTS {
            return Err(self.at);
        }
        self.parts[self.count] = Part {
            shape,
            start: start as u32,
            length: length as u32,
            first: NONE,
            next: NONE,
        };
        self.count += 1;
        Ok((self.count - 1) as u32)
    }

    pub(super) fn choice(&mut self) -> Result<u32, usize> {
        let first = self.sequence()?;
        let mut last = first;
        let mut items = 1;
        loop {
            self.space();
            if self.peek() != Some(b'|') {
                break;
            }
            self.at += 1;
            let s = self.sequence()?;
            self.parts[last as usize].next = s;
            last = s;
            items += 1;
        }
        self.wrap(Shape::Choice, first, items)
    }

    pub(super) fn except(&mut self) -> Result<u32, usize> {
        let a = self.primary()?;
        self.space();
        if self.peek() == Some(b'-') {
            self.at += 1;
            let b = self.primary()?;
            let p = self.add(Shape::Except, 0, 0)?;
            self.parts[p as usize].first = a;
            self.parts[a as usize].next = b;
            return Ok(p);
        }
        Ok(a)
    }

    pub(super) fn name(&mut self) -> usize {
        let start = self.at;
        if self.at >= self.length || !self.source[self.at].is_ascii_alphabetic() {
            return 0;
        }
        while self.at < self.length {
            let b = self.source[self.at];
            let inner_dash = b == b'-'
                && self.at + 1 < self.length
                && self.source[self.at + 1].is_ascii_alphabetic()
                && self.at > start;
            if !name_byte(b) && !inner_dash {
                break;
            }
            self.at += 1;
        }
        self.at - start
    }

    pub(super) fn part_has_except(&self, part: u32) -> bool {
        if part == NONE || (part as usize) >= self.count {
            return false;
        }
        let p = self.parts[part as usize];
        if p.shape == Shape::Except {
            return true;
        }
        let mut child = p.first;
        while child != NONE {
            if self.part_has_except(child) {
                return true;
            }
            child = self.parts[child as usize].next;
        }
        false
    }

    pub(super) fn peek(&self) -> Option<u8> {
        if self.at < self.length {
            Some(self.source[self.at])
        } else {
            None
        }
    }

    pub(super) fn primary(&mut self) -> Result<u32, usize> {
        self.space();
        let b = match self.peek() {
            Some(b) => b,
            None => return Err(self.at),
        };
        if b == b'"' || b == b'\'' {
            self.at += 1;
            let start = self.at;
            while self.at < self.length && self.source[self.at] != b {
                self.at += 1;
            }
            if self.at >= self.length {
                return Err(start);
            }
            self.at += 1;
            return self.add(Shape::Terminal, start, self.at - 1 - start);
        }
        if b == b'(' || b == b'[' || b == b'{' {
            self.at += 1;
            let inner = self.choice()?;
            self.space();
            let close = match b {
                b'(' => b')',
                b'[' => b']',
                _ => b'}',
            };
            if self.peek() != Some(close) {
                return Err(self.at);
            }
            self.at += 1;
            if b == b'(' {
                return Ok(inner);
            }
            let p = self.add(
                if b == b'[' {
                    Shape::Optional
                } else {
                    Shape::Repeat
                },
                0,
                0,
            )?;
            self.parts[p as usize].first = inner;
            return Ok(p);
        }
        let start = self.at;
        let n = self.name();
        if n == 0 {
            return Err(self.at);
        }
        self.add(Shape::Name, start, n)
    }

    pub(super) fn sequence(&mut self) -> Result<u32, usize> {
        let first = self.except()?;
        let mut last = first;
        let mut items = 1;
        loop {
            self.space();
            if self.peek() != Some(b',') {
                break;
            }
            self.at += 1;
            let s = self.except()?;
            self.parts[last as usize].next = s;
            last = s;
            items += 1;
        }
        self.wrap(Shape::Sequence, first, items)
    }

    pub(super) fn space(&mut self) {
        loop {
            while self.at < self.length && (self.source[self.at] as char).is_ascii_whitespace() {
                self.at += 1;
            }
            if self.at + 1 < self.length
                && self.source[self.at] == b'('
                && self.source[self.at + 1] == b'*'
            {
                self.at += 2;
                while self.at + 1 < self.length
                    && !(self.source[self.at] == b'*' && self.source[self.at + 1] == b')')
                {
                    self.at += 1;
                }
                self.at += 2;
                continue;
            }
            return;
        }
    }

    pub(super) fn wrap(&mut self, shape: Shape, first: u32, items: usize) -> Result<u32, usize> {
        if items == 1 {
            return Ok(first);
        }
        let p = self.add(shape, 0, 0)?;
        self.parts[p as usize].first = first;
        Ok(p)
    }
}
