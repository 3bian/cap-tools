// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;
use crate::text::bytes::Bytes;
use crate::window::store::Store;

use super::error::Error;
use super::node::{NO_NODE, Node, WIDTH};
use super::trivia::Trivia;

const TRIVIA: usize = 24;

pub struct Nodes {
    records: Store,
    pub source: Bytes,
    pub values: Bytes,
    trivia: Store,
    pub origin: u64,
}

impl Nodes {
    pub fn add(&mut self, system: &mut System, node: &Node) -> Result<u32, Error> {
        let mut b = [0u8; WIDTH];
        node.write(&mut b);
        let index = match self.records.add(system, &b) {
            Ok(i) => i as u32,
            Err(e) => return Err(Error::Window(e)),
        };
        if node.parent != NO_NODE {
            let mut parent = self.get(system, node.parent)?;
            if parent.last == NO_NODE {
                parent.first = index;
            } else {
                let mut previous = self.get(system, parent.last)?;
                previous.next = index;
                self.set(system, parent.last, &previous)?;
            }
            parent.last = index;
            parent.children += 1;
            self.set(system, node.parent, &parent)?;
        }
        Ok(index)
    }

    pub fn add_source(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Error> {
        match self.source.add(system, bytes) {
            Ok(_) => Ok(()),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub fn add_trivia(
        &mut self,
        system: &mut System,
        kind: Trivia,
        offset: u64,
        length: u64,
    ) -> Result<(), Error> {
        let mut b = [0u8; TRIVIA];
        b[0] = kind.number();
        let mut i = 0;
        while i < 8 {
            b[8 + i] = (offset >> (8 * i)) as u8;
            b[16 + i] = (length >> (8 * i)) as u8;
            i += 1;
        }
        match self.trivia.add(system, &b) {
            Ok(_) => Ok(()),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub fn add_value(&mut self, system: &mut System, bytes: &[u8]) -> Result<u64, Error> {
        match self.values.add(system, bytes) {
            Ok(at) => Ok(at),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub fn child(&mut self, system: &mut System, index: u32, n: u32) -> Result<Option<u32>, Error> {
        let node = self.get(system, index)?;
        let mut at = node.first;
        let mut i = 0;
        while at != NO_NODE && i < n {
            at = self.get(system, at)?.next;
            i += 1;
        }
        if at == NO_NODE {
            return Ok(None);
        }
        Ok(Some(at))
    }

    pub fn clear(&mut self, origin: u64) {
        self.records.truncate(0);
        self.source.clear();
        self.values.clear();
        self.trivia.truncate(0);
        self.origin = origin;
    }

    pub fn finish(&mut self, system: &mut System) {
        self.records.finish(system);
        self.source.finish(system);
        self.values.finish(system);
        self.trivia.finish(system);
    }

    pub fn get(&mut self, system: &mut System, index: u32) -> Result<Node, Error> {
        let mut b = [0u8; WIDTH];
        match self.records.get(system, index as u64, &mut b) {
            Ok(()) => Ok(Node::read(&b)),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub fn is(&mut self, system: &mut System, node: &Node, word: &[u8]) -> Result<bool, Error> {
        if node.text_length != word.len() as u64 {
            return Ok(false);
        }
        let mut i = 0;
        while i < word.len() {
            if self.value(system, node, i as u64)? != word[i] {
                return Ok(false);
            }
            i += 1;
        }
        Ok(true)
    }

    pub fn length(&self) -> u32 {
        self.records.length() as u32
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Nodes, Error> {
        let records = match Store::new(system, directory, WIDTH, pages) {
            Ok(s) => s,
            Err(e) => return Err(Error::Window(e)),
        };
        let source = match Bytes::new(system, directory, pages) {
            Ok(b) => b,
            Err(e) => return Err(Error::Window(e)),
        };
        let values = match Bytes::new(system, directory, pages) {
            Ok(b) => b,
            Err(e) => return Err(Error::Window(e)),
        };
        let trivia = match Store::new(system, directory, TRIVIA, pages) {
            Ok(s) => s,
            Err(e) => return Err(Error::Window(e)),
        };
        Ok(Nodes {
            records,
            source,
            values,
            trivia,
            origin: 0,
        })
    }

    pub fn set(&mut self, system: &mut System, index: u32, node: &Node) -> Result<(), Error> {
        let mut b = [0u8; WIDTH];
        node.write(&mut b);
        match self.records.set(system, index as u64, &b) {
            Ok(()) => Ok(()),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub fn source_byte(&mut self, system: &mut System, offset: u64) -> Result<u8, Error> {
        match self.source.get(system, offset - self.origin) {
            Ok(b) => Ok(b),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub fn text(
        &mut self,
        system: &mut System,
        node: &Node,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        let mut n = node.text_length as usize;
        if n > out.len() {
            n = out.len();
        }
        match self.values.copy(system, node.text, &mut out[..n]) {
            Ok(_) => Ok(node.text_length as usize),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub fn trivia(&mut self, system: &mut System, index: u64) -> Result<(Trivia, u64, u64), Error> {
        let mut b = [0u8; TRIVIA];
        if let Err(e) = self.trivia.get(system, index, &mut b) {
            return Err(Error::Window(e));
        }
        let mut offset = 0u64;
        let mut length = 0u64;
        let mut i = 0;
        while i < 8 {
            offset |= (b[8 + i] as u64) << (8 * i);
            length |= (b[16 + i] as u64) << (8 * i);
            i += 1;
        }
        Ok((Trivia::from_number(b[0]), offset, length))
    }

    pub fn trivia_length(&self) -> u64 {
        self.trivia.length()
    }

    pub fn truncate(&mut self, length: u32) {
        self.records.truncate(length as u64);
    }

    pub fn truncate_trivia(&mut self, length: u64) {
        self.trivia.truncate(length);
    }

    pub fn value(&mut self, system: &mut System, node: &Node, i: u64) -> Result<u8, Error> {
        match self.values.get(system, node.text + i) {
            Ok(b) => Ok(b),
            Err(e) => Err(Error::Window(e)),
        }
    }
}
