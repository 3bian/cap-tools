// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::atom::Atom;
use super::error::Error;
use super::kind::Kind;
use super::limits::Limits;
use super::node::{Bracket, NO_NODE, Node};
use super::nodes::Nodes;
use super::position::Position;
use super::quote::Quote;
use super::trivia::Trivia;
use crate::system::system::System;
use crate::text::hash::Hash;
use crate::window::input::Input;

pub const TOKEN_MAX: usize = 4096;
const HELD: usize = 512;

pub struct Reader {
    pub input: Input,
    pub limits: Limits,
    pub file: u32,
    pub position: Position,
    pub at: Position,
    pub digest: Hash,
    next_id: u64,
    form_nodes: u64,
    depth: u32,
    skipping: u32,
    hash: Option<Position>,
    last: u8,
    need: u8,
    low: u8,
    high: u8,
    token: [u8; TOKEN_MAX],
    held: [u8; HELD],
    held_length: usize,
}

fn delimiter(b: Option<u8>) -> bool {
    match b {
        None => true,
        Some(c) => {
            c == b' '
                || c == b'\t'
                || c == b'\n'
                || c == b'\r'
                || c == b'('
                || c == b')'
                || c == b'['
                || c == b']'
                || c == b'{'
                || c == b'}'
                || c == b','
                || c == b'"'
                || c == b';'
        }
    }
}

fn blank(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' || c == b','
}

fn closer(c: u8) -> bool {
    c == b')' || c == b']' || c == b'}'
}

fn encode(c: u32, out: &mut [u8; 4]) -> usize {
    if c < 0x80 {
        out[0] = c as u8;
        1
    } else if c < 0x800 {
        out[0] = 0xC0 | (c >> 6) as u8;
        out[1] = 0x80 | (c & 0x3F) as u8;
        2
    } else if c < 0x10000 {
        out[0] = 0xE0 | (c >> 12) as u8;
        out[1] = 0x80 | ((c >> 6) & 0x3F) as u8;
        out[2] = 0x80 | (c & 0x3F) as u8;
        3
    } else {
        out[0] = 0xF0 | (c >> 18) as u8;
        out[1] = 0x80 | ((c >> 12) & 0x3F) as u8;
        out[2] = 0x80 | ((c >> 6) & 0x3F) as u8;
        out[3] = 0x80 | (c & 0x3F) as u8;
        4
    }
}

impl Reader {
    pub fn new(input: Input, file: u32, limits: Limits) -> Reader {
        Reader {
            input,
            limits,
            file,
            position: Position::new(),
            at: Position::new(),
            digest: Hash::new(),
            next_id: 0,
            form_nodes: 0,
            depth: 0,
            skipping: 0,
            hash: None,
            last: 0,
            need: 0,
            low: 0x80,
            high: 0xBF,
            token: [0; TOKEN_MAX],
            held: [0; HELD],
            held_length: 0,
        }
    }

    pub fn restart(&mut self) {
        self.input.replay(0);
        self.position = Position::new();
        self.at = Position::new();
        self.digest = Hash::new();
        self.next_id = 0;
        self.form_nodes = 0;
        self.depth = 0;
        self.skipping = 0;
        self.hash = None;
        self.last = 0;
        self.need = 0;
        self.low = 0x80;
        self.high = 0xBF;
        self.held_length = 0;
    }

    pub fn number_from(&mut self, id: u64) {
        self.next_id = id;
    }

    fn fail(&mut self, e: Error) -> Error {
        self.at = self.position;
        e
    }

    fn peek(&mut self, system: &mut System) -> Result<Option<u8>, Error> {
        match self.input.peek(system) {
            Ok(b) => Ok(b),
            Err(e) => Err(self.fail(Error::Window(e))),
        }
    }

    fn take(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<Option<u8>, Error> {
        let b = match self.input.next(system) {
            Ok(Some(b)) => b,
            Ok(None) => return Ok(None),
            Err(e) => return Err(self.fail(Error::Window(e))),
        };
        if b == 0 {
            return Err(self.fail(Error::BadEncoding));
        }
        self.position = self.position.next(b);
        self.last = b;
        self.digest.add(&[b]);
        if self.held_length == HELD {
            self.flush(system, nodes)?;
        }
        self.held[self.held_length] = b;
        self.held_length += 1;
        Ok(Some(b))
    }

    fn flush(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let n = self.held_length;
        self.held_length = 0;
        match nodes.add_source(system, &self.held[..n]) {
            Ok(()) => Ok(()),
            Err(e) => Err(self.fail(e)),
        }
    }

    fn utf8(&mut self, b: u8) -> Result<(), Error> {
        if self.need == 0 {
            if b < 0x80 {
                return Ok(());
            }
            let (need, low, high) = if (0xC2..=0xDF).contains(&b) {
                (1, 0x80, 0xBF)
            } else if b == 0xE0 {
                (2, 0xA0, 0xBF)
            } else if b == 0xED {
                (2, 0x80, 0x9F)
            } else if (0xE1..=0xEF).contains(&b) {
                (2, 0x80, 0xBF)
            } else if b == 0xF0 {
                (3, 0x90, 0xBF)
            } else if (0xF1..=0xF3).contains(&b) {
                (3, 0x80, 0xBF)
            } else if b == 0xF4 {
                (3, 0x80, 0x8F)
            } else {
                return Err(self.fail(Error::BadEncoding));
            };
            self.need = need;
            self.low = low;
            self.high = high;
            return Ok(());
        }
        if b < self.low || b > self.high {
            return Err(self.fail(Error::BadEncoding));
        }
        self.need -= 1;
        self.low = 0x80;
        self.high = 0xBF;
        Ok(())
    }

    fn utf8_end(&mut self) -> Result<(), Error> {
        if self.need != 0 {
            self.need = 0;
            return Err(self.fail(Error::BadEncoding));
        }
        Ok(())
    }

    fn trivia(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        kind: Trivia,
        start: Position,
    ) -> Result<(), Error> {
        if self.skipping > 0 {
            return Ok(());
        }
        let length = self.position.offset - start.offset;
        match nodes.add_trivia(system, kind, start.offset, length) {
            Ok(()) => Ok(()),
            Err(e) => Err(self.fail(e)),
        }
    }

    fn node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &mut Node,
    ) -> Result<u32, Error> {
        if self.skipping > 0 {
            return Ok(NO_NODE);
        }
        self.form_nodes += 1;
        if self.form_nodes > self.limits.nodes {
            return Err(self.fail(Error::Limit));
        }
        node.id = self.next_id;
        self.next_id += 1;
        match nodes.add(system, node) {
            Ok(i) => Ok(i),
            Err(e) => Err(self.fail(e)),
        }
    }

    fn close(&mut self, system: &mut System, nodes: &mut Nodes, index: u32) -> Result<(), Error> {
        if index == NO_NODE {
            return Ok(());
        }
        let mut node = match nodes.get(system, index) {
            Ok(n) => n,
            Err(e) => return Err(self.fail(e)),
        };
        node.length = self.position.offset - node.start.offset;
        match nodes.set(system, index, &node) {
            Ok(()) => Ok(()),
            Err(e) => Err(self.fail(e)),
        }
    }

    fn value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        bytes: &[u8],
    ) -> Result<u64, Error> {
        if self.skipping > 0 {
            return Ok(0);
        }
        match nodes.add_value(system, bytes) {
            Ok(at) => Ok(at),
            Err(e) => Err(self.fail(e)),
        }
    }

    pub fn run(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<bool, Error> {
        nodes.clear(self.position.offset);
        self.form_nodes = 0;
        self.space(system, nodes)?;
        let more = if self.hash.is_some() {
            true
        } else {
            match self.peek(system)? {
                None => false,
                Some(c) if closer(c) => {
                    self.take(system, nodes)?;
                    return Err(self.fail(Error::CloseWithoutOpen));
                }
                Some(_) => true,
            }
        };
        if more {
            self.datum(system, nodes, NO_NODE)?;
        }
        self.flush(system, nodes)?;
        Ok(more)
    }

    pub fn file(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<u64, Error> {
        let mut forms = 0;
        while self.run(system, nodes)? {
            forms += 1;
        }
        Ok(forms)
    }

    pub fn recover(&mut self, system: &mut System) -> Result<(), Error> {
        self.hash = None;
        self.depth = 0;
        self.skipping = 0;
        self.need = 0;
        self.held_length = 0;
        loop {
            if self.last == b'\n' && self.peek(system)? == Some(b'(') {
                return Ok(());
            }
            let b = match self.input.next(system) {
                Ok(Some(b)) => b,
                Ok(None) => return Ok(()),
                Err(e) => return Err(self.fail(Error::Window(e))),
            };
            self.position = self.position.next(b);
            self.last = b;
        }
    }

    pub fn datum(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        parent: u32,
    ) -> Result<u32, Error> {
        if let Some(start) = self.hash {
            self.hash = None;
            return self.hash_datum(system, nodes, parent, start);
        }
        let start = self.position;
        match self.peek(system)? {
            Some(b'(') | Some(b'[') | Some(b'{') => self.list(system, nodes, parent),
            Some(b'\'') | Some(b'`') | Some(b'~') | Some(b'^') => {
                self.quoted(system, nodes, parent)
            }
            Some(b'"') => self.string(system, nodes, parent),
            Some(b'#') => {
                self.take(system, nodes)?;
                self.hash = Some(start);
                self.datum(system, nodes, parent)
            }
            Some(c) if closer(c) => {
                self.take(system, nodes)?;
                Err(self.fail(Error::CloseWithoutOpen))
            }
            None => Err(self.fail(Error::EndInList)),
            Some(_) => self.atom(system, nodes, parent, start, false),
        }
    }

    pub fn list(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        parent: u32,
    ) -> Result<u32, Error> {
        let start = self.position;
        let bracket = match self.take(system, nodes)? {
            Some(b'[') => Bracket::Square,
            Some(b'{') => Bracket::Curly,
            _ => Bracket::Round,
        };
        self.depth += 1;
        if self.depth > self.limits.nesting {
            return Err(self.fail(Error::Limit));
        }
        let mut held = 0;
        let mut held_at = start;
        if bracket == Bracket::Round && self.peek(system)? == Some(b'b') {
            held_at = self.position;
            held = self.run_token(system, nodes, false)?;
            if &self.token[..held] == b"byte-array" {
                self.depth -= 1;
                return self.byte_array(system, nodes, parent, start);
            }
        }
        let mut node = Node::new(Kind::List, parent, 0, start);
        node.bracket = bracket;
        let index = self.node(system, nodes, &mut node)?;
        if held > 0 {
            self.token_atom(system, nodes, index, held_at, held)?;
        }
        loop {
            self.space(system, nodes)?;
            if self.hash.is_some() {
                self.datum(system, nodes, index)?;
                continue;
            }
            match self.peek(system)? {
                None => return Err(self.fail(Error::EndInList)),
                Some(c) if closer(c) => {
                    self.take(system, nodes)?;
                    if c != bracket.close() {
                        return Err(self.fail(Error::Mismatched));
                    }
                    break;
                }
                Some(_) => {
                    self.datum(system, nodes, index)?;
                }
            }
        }
        self.depth -= 1;
        self.close(system, nodes, index)?;
        Ok(index)
    }

    pub fn quoted(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        parent: u32,
    ) -> Result<u32, Error> {
        let start = self.position;
        let quote = match self.take(system, nodes)? {
            Some(b'\'') => Quote::Quote,
            Some(b'`') => Quote::Quasiquote,
            Some(b'^') => Quote::Meta,
            _ => {
                if self.peek(system)? == Some(b'@') {
                    self.take(system, nodes)?;
                    Quote::Splice
                } else {
                    Quote::Unquote
                }
            }
        };
        self.depth += 1;
        if self.depth > self.limits.nesting {
            return Err(self.fail(Error::Limit));
        }
        let mut node = Node::new(Kind::List, parent, 0, start);
        node.quote = quote;
        let index = self.node(system, nodes, &mut node)?;
        let text = self.value(system, nodes, quote.symbol())?;
        let mut symbol = Node::new(Kind::Symbol, index, 0, start);
        symbol.synthetic = true;
        symbol.text = text;
        symbol.text_length = quote.symbol().len() as u64;
        self.node(system, nodes, &mut symbol)?;
        let mut data = if quote == Quote::Meta { 2 } else { 1 };
        while data > 0 {
            self.space(system, nodes)?;
            if self.hash.is_none() {
                let next = self.peek(system)?;
                let ends = match next {
                    None => true,
                    Some(c) => closer(c),
                };
                if ends {
                    return Err(self.fail(Error::NothingQuoted));
                }
            }
            self.datum(system, nodes, index)?;
            data -= 1;
        }
        self.depth -= 1;
        self.close(system, nodes, index)?;
        Ok(index)
    }

    pub fn string(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        parent: u32,
    ) -> Result<u32, Error> {
        let start = self.position;
        self.take(system, nodes)?;
        let text = if self.skipping > 0 {
            0
        } else {
            nodes.values.length()
        };
        let mut length: u64 = 0;
        loop {
            let b = match self.take(system, nodes)? {
                None => return Err(self.fail(Error::EndInString)),
                Some(b) => b,
            };
            if b == b'"' {
                break;
            }
            if self.position.offset - start.offset - 1 > self.limits.string {
                return Err(self.fail(Error::Limit));
            }
            if b == b'\\' {
                self.utf8_end()?;
                let c = self.escape(system, nodes)?;
                let mut out = [0u8; 4];
                let n = encode(c, &mut out);
                self.value(system, nodes, &out[..n])?;
                length += n as u64;
                continue;
            }
            self.utf8(b)?;
            self.value(system, nodes, &[b])?;
            length += 1;
        }
        self.utf8_end()?;
        if self.position.offset - start.offset - 2 > self.limits.string {
            return Err(self.fail(Error::Limit));
        }
        let mut node = Node::new(Kind::Text, parent, 0, start);
        node.text = text;
        node.text_length = length;
        node.length = self.position.offset - start.offset;
        self.node(system, nodes, &mut node)
    }

    pub fn escape(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<u32, Error> {
        let b = match self.take(system, nodes)? {
            None => return Err(self.fail(Error::EndInString)),
            Some(b) => b,
        };
        match b {
            b'a' => Ok(7),
            b'b' => Ok(8),
            b't' => Ok(9),
            b'n' => Ok(10),
            b'f' => Ok(12),
            b'r' => Ok(13),
            b'"' => Ok(34),
            b'\\' => Ok(92),
            b'u' => {
                let mut c: u32 = 0;
                let mut digits = 0;
                while digits < 4 {
                    let d = match self.take(system, nodes)? {
                        None => return Err(self.fail(Error::EndInString)),
                        Some(d) => d,
                    };
                    let v = if d.is_ascii_digit() {
                        d - b'0'
                    } else if (b'a'..=b'f').contains(&d) {
                        d - b'a' + 10
                    } else if (b'A'..=b'F').contains(&d) {
                        d - b'A' + 10
                    } else {
                        return Err(self.fail(Error::BadEscape));
                    };
                    c = c * 16 + v as u32;
                    digits += 1;
                }
                if (0xD800..0xE000).contains(&c) {
                    return Err(self.fail(Error::BadEscape));
                }
                Ok(c)
            }
            b'x' => {
                let mut c: u32 = 0;
                let mut digits = 0;
                loop {
                    let d = match self.take(system, nodes)? {
                        None => return Err(self.fail(Error::EndInString)),
                        Some(d) => d,
                    };
                    if d == b';' {
                        break;
                    }
                    let v = if d.is_ascii_digit() {
                        d - b'0'
                    } else if (b'a'..=b'f').contains(&d) {
                        d - b'a' + 10
                    } else if (b'A'..=b'F').contains(&d) {
                        d - b'A' + 10
                    } else {
                        return Err(self.fail(Error::BadEscape));
                    };
                    c = c * 16 + v as u32;
                    if c > 0x10_FFFF {
                        return Err(self.fail(Error::BadEscape));
                    }
                    digits += 1;
                }
                if digits == 0 || (0xD800..0xE000).contains(&c) {
                    return Err(self.fail(Error::BadEscape));
                }
                Ok(c)
            }
            _ => Err(self.fail(Error::BadEscape)),
        }
    }

    pub fn byte_array(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        parent: u32,
        start: Position,
    ) -> Result<u32, Error> {
        self.space(system, nodes)?;
        if self.hash.is_some() || self.take(system, nodes)? != Some(b'[') {
            return Err(self.fail(Error::BadByteArray));
        }
        let text = if self.skipping > 0 {
            0
        } else {
            nodes.values.length()
        };
        let mut length: u64 = 0;
        loop {
            self.space(system, nodes)?;
            let hash = self.hash.is_some();
            if !hash {
                match self.peek(system)? {
                    None => return Err(self.fail(Error::EndInList)),
                    Some(b']') => {
                        self.take(system, nodes)?;
                        break;
                    }
                    Some(b'(') | Some(b'[') | Some(b'{') | Some(b')') | Some(b'}') | Some(b'"')
                    | Some(b'\'') | Some(b'`') | Some(b'~') | Some(b'^') => {
                        return Err(self.fail(Error::BadToken));
                    }
                    Some(_) => {}
                }
            }
            self.hash = None;
            let n = self.run_token(system, nodes, hash)?;
            let atom = match Atom::parse(&self.token[..n]) {
                Ok(a) => a,
                Err(e) => return Err(self.fail(e)),
            };
            if atom.kind != Kind::Integer {
                return Err(self.fail(Error::BadToken));
            }
            if atom.negative || atom.value > 255 {
                return Err(self.fail(Error::ByteRange));
            }
            self.value(system, nodes, &[atom.value as u8])?;
            length += 1;
        }
        self.space(system, nodes)?;
        if self.hash.is_some() || self.take(system, nodes)? != Some(b')') {
            return Err(self.fail(Error::BadByteArray));
        }
        let mut node = Node::new(Kind::Bytes, parent, 0, start);
        node.text = text;
        node.text_length = length;
        node.length = self.position.offset - start.offset;
        self.node(system, nodes, &mut node)
    }

    fn run_token(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        hash: bool,
    ) -> Result<usize, Error> {
        let mut n: usize = 0;
        let limit = if (self.limits.token as usize) < TOKEN_MAX {
            self.limits.token as usize
        } else {
            TOKEN_MAX
        };
        let mut long = false;
        let mut wide = false;
        if hash {
            self.token[0] = b'#';
            n = 1;
            if self.peek(system)? == Some(b'\\') {
                self.take(system, nodes)?;
                self.token[1] = b'\\';
                match self.take(system, nodes)? {
                    None => return Err(self.fail(Error::BadToken)),
                    Some(b) => {
                        wide = b >= 0x80;
                        self.token[2] = b;
                        n = 3;
                    }
                }
            }
        } else if self.peek(system)? == Some(b'\\') {
            self.take(system, nodes)?;
            self.token[0] = b'\\';
            match self.take(system, nodes)? {
                None => return Err(self.fail(Error::BadToken)),
                Some(b) => {
                    wide = b >= 0x80;
                    self.token[1] = b;
                    n = 2;
                }
            }
        }
        loop {
            let b = self.peek(system)?;
            if delimiter(b) {
                break;
            }
            let c = match self.take(system, nodes)? {
                Some(c) => c,
                None => break,
            };
            if c >= 0x80 {
                wide = true;
            }
            if n < limit {
                self.token[n] = c;
                n += 1;
            } else {
                long = true;
            }
        }
        if wide {
            return Err(self.fail(Error::BadEncoding));
        }
        if long {
            return Err(self.fail(Error::Limit));
        }
        Ok(n)
    }

    #[inline(never)]
    fn hash_datum(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        parent: u32,
        start: Position,
    ) -> Result<u32, Error> {
        let n = self.run_token(system, nodes, true)?;
        if n > 1 && Atom::is_type_tag(&self.token[1..n]) {
            if self.peek(system)? == Some(b'(') {
                return Err(self.fail(Error::OldBytes));
            }
            let mut tag = [0u8; 8];
            let tag_len = n - 1;
            tag[..tag_len].copy_from_slice(&self.token[1..n]);
            self.space(system, nodes)?;
            if self.hash.is_some() {
                self.hash = None;
                return Err(self.fail(Error::BadToken));
            }
            match self.peek(system)? {
                None => return Err(self.fail(Error::NothingQuoted)),
                Some(c) if closer(c) => return Err(self.fail(Error::NothingQuoted)),
                Some(_) => {}
            }
            let m = self.run_token(system, nodes, false)?;
            if m == 0 {
                return Err(self.fail(Error::BadToken));
            }
            let atom = match Atom::parse_tagged_number(&tag[..tag_len], &self.token[..m]) {
                Ok(a) => a,
                Err(e) => return Err(self.fail(e)),
            };
            let total = 1 + tag_len + 1 + m;
            if total > TOKEN_MAX {
                return Err(self.fail(Error::Limit));
            }
            let mut spelling = [0u8; TOKEN_MAX];
            spelling[0] = b'#';
            spelling[1..1 + tag_len].copy_from_slice(&tag[..tag_len]);
            spelling[1 + tag_len] = b' ';
            spelling[2 + tag_len..total].copy_from_slice(&self.token[..m]);
            let text = self.value(system, nodes, &spelling[..total])?;
            let mut node = Node::new(atom.kind, parent, 0, start);
            node.negative = atom.negative;
            node.value = atom.value;
            node.text = text;
            node.text_length = total as u64;
            node.length = self.position.offset - start.offset;
            return self.node(system, nodes, &mut node);
        }
        self.token_atom(system, nodes, parent, start, n)
    }

    pub fn atom(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        parent: u32,
        start: Position,
        hash: bool,
    ) -> Result<u32, Error> {
        let n = self.run_token(system, nodes, hash)?;
        self.token_atom(system, nodes, parent, start, n)
    }

    fn token_atom(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        parent: u32,
        start: Position,
        n: usize,
    ) -> Result<u32, Error> {
        let atom = match Atom::parse(&self.token[..n]) {
            Ok(a) => a,
            Err(e) => return Err(self.fail(e)),
        };
        let mut spelling = [0u8; TOKEN_MAX];
        spelling[..n].copy_from_slice(&self.token[..n]);
        let text = self.value(system, nodes, &spelling[..n])?;
        let mut node = Node::new(atom.kind, parent, 0, start);
        node.negative = atom.negative;
        node.value = atom.value;
        node.text = text;
        node.text_length = n as u64;
        node.length = self.position.offset - start.offset;
        self.node(system, nodes, &mut node)
    }

    pub fn space(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        loop {
            if self.hash.is_some() {
                return Ok(());
            }
            match self.peek(system)? {
                Some(b';') => self.line(system, nodes)?,
                Some(b'#') => {
                    let start = self.position;
                    self.take(system, nodes)?;
                    match self.peek(system)? {
                        Some(b'|') => self.block(system, nodes, start)?,
                        Some(b';') | Some(b'_') => self.skip(system, nodes, start)?,
                        _ => {
                            self.hash = Some(start);
                            return Ok(());
                        }
                    }
                }
                Some(c) if blank(c) => {
                    let start = self.position;
                    while let Some(c) = self.peek(system)? {
                        if !blank(c) {
                            break;
                        }
                        self.take(system, nodes)?;
                    }
                    self.trivia(system, nodes, Trivia::Space, start)?;
                }
                _ => return Ok(()),
            }
        }
    }

    pub fn line(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let start = self.position;
        self.take(system, nodes)?;
        loop {
            match self.peek(system)? {
                None | Some(b'\n') => break,
                Some(_) => {
                    if let Some(b) = self.take(system, nodes)? {
                        self.utf8(b)?;
                    }
                }
            }
        }
        self.utf8_end()?;
        self.trivia(system, nodes, Trivia::Line, start)
    }

    pub fn block(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        start: Position,
    ) -> Result<(), Error> {
        self.take(system, nodes)?;
        let mut depth = 1;
        while depth > 0 {
            let b = match self.take(system, nodes)? {
                None => return Err(self.fail(Error::EndInBlock)),
                Some(b) => b,
            };
            if b == b'|' && self.peek(system)? == Some(b'#') {
                self.take(system, nodes)?;
                depth -= 1;
            } else if b == b'#' && self.peek(system)? == Some(b'|') {
                self.take(system, nodes)?;
                depth += 1;
            } else {
                self.utf8(b)?;
            }
        }
        self.utf8_end()?;
        self.trivia(system, nodes, Trivia::Block, start)
    }

    pub fn skip(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        start: Position,
    ) -> Result<(), Error> {
        self.take(system, nodes)?;
        self.skipping += 1;
        self.space(system, nodes)?;
        if self.hash.is_none() {
            let next = self.peek(system)?;
            let ends = match next {
                None => true,
                Some(c) => closer(c),
            };
            if ends {
                return Err(self.fail(Error::NothingQuoted));
            }
        }
        self.datum(system, nodes, NO_NODE)?;
        self.skipping -= 1;
        self.trivia(system, nodes, Trivia::Skip, start)
    }
}
