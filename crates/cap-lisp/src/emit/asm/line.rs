// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::Bracket;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::text::number::decimal_wide;
use cap_common::window::store::Store;

pub const LINE: usize = 32768;
pub const TOKENS: usize = 8192;
pub const RECORD: usize = 512;
const PIECE: usize = RECORD - 3;

const OPEN: u8 = 1;
const CLOSE: u8 = 2;
const ATOM: u8 = 3;
const TEXT: u8 = 4;

pub struct Line {
    bytes: [u8; LINE],
    length: usize,
    kinds: [u8; TOKENS],
    starts: [u16; TOKENS],
    lengths: [u16; TOKENS],
    ends: [u16; TOKENS],
    count: usize,
}

impl Line {
    pub fn new() -> Line {
        Line {
            bytes: [0u8; LINE],
            length: 0,
            kinds: [0u8; TOKENS],
            starts: [0u16; TOKENS],
            lengths: [0u16; TOKENS],
            ends: [0u16; TOKENS],
            count: 0,
        }
    }

    pub fn encode(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Error> {
        self.length = 0;
        self.put_node(system, nodes, index)
    }

    fn put_byte(&mut self, b: u8) -> bool {
        if self.length == LINE {
            return false;
        }
        self.bytes[self.length] = b;
        self.length += 1;
        true
    }

    fn put_token(&mut self, tag: u8, text: &[u8]) -> bool {
        if self.length + 3 + text.len() > LINE || text.len() > u16::MAX as usize {
            return false;
        }
        self.put_byte(tag);
        self.put_byte(text.len() as u8);
        self.put_byte((text.len() >> 8) as u8);
        self.bytes[self.length..self.length + text.len()].copy_from_slice(text);
        self.length += text.len();
        true
    }

    fn put_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Error> {
        let node = nodes.get(system, index)?;
        match node.kind {
            Kind::List => {
                let bracket = match node.bracket {
                    Bracket::Square => b'[',
                    Bracket::Curly => b'{',
                    _ => b'(',
                };
                if !self.put_byte(OPEN) || !self.put_byte(bracket) {
                    return Ok(false);
                }
                let mut at = node.first;
                while at != NO_NODE {
                    if !self.put_node(system, nodes, at)? {
                        return Ok(false);
                    }
                    at = nodes.get(system, at)?.next;
                }
                Ok(self.put_byte(CLOSE))
            }
            Kind::Integer => {
                let mut d = [0u8; 40];
                let n = if node.negative {
                    d[0] = b'-';
                    1 + decimal_wide(node.value, &mut d[1..])
                } else {
                    decimal_wide(node.value, &mut d)
                };
                Ok(self.put_token(ATOM, &d[..n]))
            }
            Kind::Text => {
                let mut t = [0u8; crate::emit::asm::asm::atomic::TEXT];
                let n = nodes.text(system, &node, &mut t)?;
                if n > t.len() {
                    return Ok(false);
                }
                Ok(self.put_token(TEXT, &t[..n]))
            }
            _ => {
                let mut t = [0u8; 4096];
                let n = nodes.text(system, &node, &mut t)?;
                if n > t.len() {
                    return Ok(false);
                }
                Ok(self.put_token(ATOM, &t[..n]))
            }
        }
    }

    pub fn save(&self, system: &mut System, store: &mut Store) -> Result<(), Error> {
        let mut at = 0;
        loop {
            let n = if self.length - at > PIECE {
                PIECE
            } else {
                self.length - at
            };
            let mut record = [0u8; RECORD];
            record[0] = if at + n < self.length { 1 } else { 0 };
            record[1] = n as u8;
            record[2] = (n >> 8) as u8;
            record[3..3 + n].copy_from_slice(&self.bytes[at..at + n]);
            store.add(system, &record).map_err(Error::Window)?;
            at += n;
            if at >= self.length {
                return Ok(());
            }
        }
    }

    pub fn load(
        &mut self,
        system: &mut System,
        store: &mut Store,
        record: &mut u64,
    ) -> Result<bool, Error> {
        self.length = 0;
        loop {
            let mut r = [0u8; RECORD];
            store.get(system, *record, &mut r).map_err(Error::Window)?;
            *record += 1;
            let n = r[1] as usize | (r[2] as usize) << 8;
            if self.length + n > LINE {
                return Ok(false);
            }
            self.bytes[self.length..self.length + n].copy_from_slice(&r[3..3 + n]);
            self.length += n;
            if r[0] == 0 {
                break;
            }
        }
        Ok(self.split())
    }

    pub fn ready(&mut self) -> bool {
        self.split()
    }

    fn split(&mut self) -> bool {
        self.count = 0;
        let mut open = [0u16; 64];
        let mut depth = 0;
        let mut at = 0;
        while at < self.length {
            if self.count == TOKENS {
                return false;
            }
            let k = self.count;
            let tag = self.bytes[at];
            self.kinds[k] = tag;
            self.starts[k] = 0;
            self.lengths[k] = 0;
            self.ends[k] = 0;
            at += 1;
            if tag == OPEN {
                if depth == 64 || at >= self.length {
                    return false;
                }
                self.lengths[k] = self.bytes[at] as u16;
                at += 1;
                open[depth] = k as u16;
                depth += 1;
            } else if tag == CLOSE {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
                self.ends[open[depth] as usize] = k as u16;
            } else {
                if at + 2 > self.length {
                    return false;
                }
                let n = self.bytes[at] as usize | (self.bytes[at + 1] as usize) << 8;
                at += 2;
                self.starts[k] = at as u16;
                self.lengths[k] = n as u16;
                at += n;
            }
            self.count += 1;
        }
        depth == 0 && self.count > 0
    }

    pub fn brackets(&self, t: usize) -> (u8, u8) {
        if t < self.count && self.kinds[t] == OPEN {
            match self.lengths[t] as u8 {
                b'[' => return (b'[', b']'),
                b'{' => return (b'{', b'}'),
                _ => {}
            }
        }
        (b'(', b')')
    }

    pub fn is_list(&self, t: usize) -> bool {
        t < self.count && self.kinds[t] == OPEN
    }

    pub fn is_text(&self, t: usize) -> bool {
        t < self.count && self.kinds[t] == TEXT
    }

    pub fn is_end(&self, t: usize) -> bool {
        t >= self.count || self.kinds[t] == CLOSE
    }

    pub fn text(&self, t: usize) -> &[u8] {
        if t >= self.count || self.kinds[t] == OPEN || self.kinds[t] == CLOSE {
            return b"";
        }
        let s = self.starts[t] as usize;
        &self.bytes[s..s + self.lengths[t] as usize]
    }

    pub fn next(&self, t: usize) -> usize {
        if self.is_list(t) {
            self.ends[t] as usize + 1
        } else {
            t + 1
        }
    }

    pub fn child(&self, t: usize, k: usize) -> usize {
        if !self.is_list(t) {
            return self.count;
        }
        let mut e = t + 1;
        let mut i = 0;
        while i < k {
            if self.is_end(e) {
                return self.count;
            }
            e = self.next(e);
            i += 1;
        }
        if self.is_end(e) { self.count } else { e }
    }

    pub fn children(&self, t: usize) -> usize {
        let mut n = 0;
        let mut e = t + 1;
        while !self.is_end(e) {
            n += 1;
            e = self.next(e);
        }
        n
    }

    pub fn tokens(&self) -> usize {
        self.count
    }

    pub fn head(&self) -> &[u8] {
        self.text(1)
    }
}

pub fn integer(text: &[u8]) -> Option<i128> {
    let (negative, digits) = if !text.is_empty() && text[0] == b'-' {
        (true, &text[1..])
    } else {
        (false, text)
    };
    if digits.is_empty() || digits.len() > 39 {
        return None;
    }
    let mut v: i128 = 0;
    let mut i = 0;
    while i < digits.len() {
        let d = digits[i];
        if !d.is_ascii_digit() {
            return None;
        }
        let digit = (d - b'0') as i128;
        v = if negative {
            v.checked_mul(10)?.checked_sub(digit)?
        } else {
            v.checked_mul(10)?.checked_add(digit)?
        };
        i += 1;
    }
    Some(v)
}
