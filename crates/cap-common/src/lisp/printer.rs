// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;
use crate::text::number::{decimal, decimal_wide};
use crate::window::output::Output;

use super::error::Error;
use super::kind::Kind;
use super::node::{NO_NODE, Node};
use super::nodes::Nodes;
use super::quote::Quote;
use super::shape::FORM_META;

const HEX: &[u8; 16] = b"0123456789abcdef";

pub struct Printer {
    pub written: u64,
}

impl Printer {
    pub fn atom(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        out: &mut Output,
    ) -> Result<(), Error> {
        if node.text_length > 0 {
            let mut i = 0;
            while i < node.text_length {
                let b = nodes.value(system, node, i)?;
                self.put(system, out, &[b])?;
                i += 1;
            }
            return Ok(());
        }
        match node.kind {
            Kind::Boolean => {
                if node.value != 0 {
                    self.put(system, out, b"true")
                } else {
                    self.put(system, out, b"false")
                }
            }
            Kind::Integer => {
                let mut digits = [0u8; 39];
                let n = decimal_wide(node.value, &mut digits);
                if node.negative {
                    self.put(system, out, b"-")?;
                }
                self.put(system, out, &digits[..n])
            }
            Kind::Character => self.character(system, out, node.value as u32),
            _ => Ok(()),
        }
    }

    pub fn datum(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        out: &mut Output,
    ) -> Result<(), Error> {
        let node = nodes.get(system, index)?;
        match node.kind {
            Kind::List => self.list(system, nodes, &node, out),
            Kind::Text => self.string(system, nodes, &node, out),
            Kind::Bytes => self.bytes(system, nodes, &node, out),
            _ => self.atom(system, nodes, &node, out),
        }
    }

    pub fn list(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        out: &mut Output,
    ) -> Result<(), Error> {
        if node.quote == Quote::Meta && node.children == 3 {
            self.put(system, out, node.quote.prefix())?;
            let meta = nodes.get(system, node.first)?.next;
            self.datum(system, nodes, meta, out)?;
            self.put(system, out, b" ")?;
            let second = nodes.get(system, meta)?.next;
            return self.datum(system, nodes, second, out);
        }
        if node.quote != Quote::None && node.quote != Quote::Meta && node.children == 2 {
            self.put(system, out, node.quote.prefix())?;
            let second = nodes.get(system, node.first)?.next;
            return self.datum(system, nodes, second, out);
        }
        if node.kind == Kind::List && node.value & FORM_META != 0 {
            let w = nodes.get(system, ((node.value & !FORM_META) - 1) as u32)?;
            let meta = nodes.get(system, w.first)?.next;
            self.put(system, out, b"^")?;
            self.datum(system, nodes, meta, out)?;
            self.put(system, out, b" ")?;
        }
        self.put(system, out, &[node.bracket.open()])?;
        let mut at = node.first;
        let mut first = true;
        let folded = node.kind == Kind::List && node.value != 0 && node.value & FORM_META == 0;
        let mut k = 0;
        while at != NO_NODE {
            let child = nodes.get(system, at)?;
            k += 1;
            if folded && k == 3 && node.value & 1 == 0 {
                at = child.next;
                continue;
            }
            if child.synthetic && child.kind == Kind::List && child.children == 0 {
                at = child.next;
                continue;
            }
            if !first {
                self.put(system, out, b" ")?;
            }
            first = false;
            if folded && k == 2 {
                let meta = ((node.value >> 1) - 1) as u32;
                let m = nodes.get(system, meta)?;
                let at_m = nodes.get(system, m.first)?.next;
                self.put(system, out, b"^")?;
                self.datum(system, nodes, at_m, out)?;
                self.put(system, out, b" ")?;
            }
            self.datum(system, nodes, at, out)?;
            at = child.next;
        }
        self.put(system, out, &[node.bracket.close()])
    }

    pub fn new() -> Printer {
        Printer { written: 0 }
    }

    pub fn source(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
    ) -> Result<(), Error> {
        let length = nodes.source.length();
        let mut buffer = [0u8; 512];
        let mut at = 0;
        while at < length {
            let n = match nodes.source.copy(system, at, &mut buffer) {
                Ok(n) => n,
                Err(e) => return Err(Error::Window(e)),
            };
            self.put(system, out, &buffer[..n])?;
            at += n as u64;
        }
        Ok(())
    }

    pub fn string(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        out: &mut Output,
    ) -> Result<(), Error> {
        self.put(system, out, b"\"")?;
        let mut i = 0;
        while i < node.text_length {
            let b = nodes.value(system, node, i)?;
            match b {
                b'"' => self.put(system, out, b"\\\"")?,
                b'\\' => self.put(system, out, b"\\\\")?,
                7 => self.put(system, out, b"\\a")?,
                8 => self.put(system, out, b"\\b")?,
                9 => self.put(system, out, b"\\t")?,
                10 => self.put(system, out, b"\\n")?,
                13 => self.put(system, out, b"\\r")?,
                _ => {
                    if b < 32 || b == 127 {
                        self.put(system, out, b"\\x")?;
                        self.hex(system, out, b as u32)?;
                        self.put(system, out, b";")?;
                    } else {
                        self.put(system, out, &[b])?;
                    }
                }
            }
            i += 1;
        }
        self.put(system, out, b"\"")
    }

    fn bytes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        out: &mut Output,
    ) -> Result<(), Error> {
        self.put(system, out, b"(byte-array [")?;
        let mut i = 0;
        while i < node.text_length {
            if i > 0 {
                self.put(system, out, b" ")?;
            }
            let b = nodes.value(system, node, i)?;
            let mut digits = [0u8; 3];
            let n = decimal(b as u64, &mut digits);
            self.put(system, out, &digits[..n])?;
            i += 1;
        }
        self.put(system, out, b"])")
    }

    fn character(&mut self, system: &mut System, out: &mut Output, c: u32) -> Result<(), Error> {
        self.put(system, out, b"\\")?;
        if c == 32 {
            return self.put(system, out, b"space");
        }
        if c == 10 {
            return self.put(system, out, b"newline");
        }
        if c == 9 {
            return self.put(system, out, b"tab");
        }
        if c == 13 {
            return self.put(system, out, b"return");
        }
        if c == 12 {
            return self.put(system, out, b"formfeed");
        }
        if c == 8 {
            return self.put(system, out, b"backspace");
        }
        if c > 32 && c < 127 {
            return self.put(system, out, &[c as u8]);
        }
        let u = [
            b'u',
            HEX[((c >> 12) & 0xf) as usize],
            HEX[((c >> 8) & 0xf) as usize],
            HEX[((c >> 4) & 0xf) as usize],
            HEX[(c & 0xf) as usize],
        ];
        self.put(system, out, &u)
    }

    fn hex(&mut self, system: &mut System, out: &mut Output, v: u32) -> Result<(), Error> {
        let mut digits = [0u8; 8];
        let mut n = 0;
        let mut x = v;
        loop {
            digits[7 - n] = HEX[(x % 16) as usize];
            n += 1;
            x /= 16;
            if x == 0 {
                break;
            }
        }
        self.put(system, out, &digits[8 - n..])
    }

    fn put(&mut self, system: &mut System, out: &mut Output, bytes: &[u8]) -> Result<(), Error> {
        self.written += bytes.len() as u64;
        match out.write(system, bytes) {
            Ok(()) => Ok(()),
            Err(e) => Err(Error::Window(e)),
        }
    }
}
