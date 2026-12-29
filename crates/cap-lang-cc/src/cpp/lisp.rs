// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const NIL: usize = usize::MAX;
pub const NODES: usize = 512;
pub const TEXT: usize = 4096;

pub struct Lisp {
    pub text: [u8; TEXT],
    pub length: usize,
    pub(crate) nodes: [Node; NODES],
    pub count: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct Node {
    pub shape: Shape,
    pub start: usize,
    pub end: usize,
    pub first: usize,
    pub next: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    Atom,
    List,
    Vector,
    Map,
    Text,
}

impl Lisp {
    pub fn bytes(&self, n: usize) -> &[u8] {
        &self.text[self.nodes[n].start..self.nodes[n].end]
    }

    pub fn first(&self, n: usize) -> usize {
        self.nodes[n].first
    }

    pub fn is(&self, n: usize, head: &[u8]) -> bool {
        if n == NIL || self.nodes[n].shape != Shape::List {
            return false;
        }
        let f = self.nodes[n].first;
        f != NIL && self.nodes[f].shape == Shape::Atom && self.bytes(f) == head
    }

    pub fn new() -> Lisp {
        Lisp {
            text: [0; TEXT],
            length: 0,
            nodes: [Node {
                shape: Shape::Atom,
                start: 0,
                end: 0,
                first: NIL,
                next: NIL,
            }; NODES],
            count: 0,
        }
    }

    pub fn next(&self, n: usize) -> usize {
        self.nodes[n].next
    }

    pub fn nth(&self, n: usize, i: usize) -> usize {
        let mut c = self.first(n);
        let mut k = 0;
        while c != NIL && k < i {
            c = self.next(c);
            k += 1;
        }
        c
    }

    pub fn read(&mut self, bytes: &[u8]) -> Option<usize> {
        if bytes.len() > TEXT {
            return None;
        }
        self.text[..bytes.len()].copy_from_slice(bytes);
        self.length = bytes.len();
        self.count = 0;
        let mut at = 0;
        let (first, _) = self.sequence(&mut at, 0)?;
        if at != self.length {
            return None;
        }
        Some(first)
    }

    fn make(&mut self, shape: Shape, start: usize) -> Option<usize> {
        if self.count == NODES {
            return None;
        }
        let n = self.count;
        self.count += 1;
        self.nodes[n] = Node {
            shape,
            start,
            end: start,
            first: NIL,
            next: NIL,
        };
        Some(n)
    }

    fn node(&mut self, at: &mut usize) -> Option<usize> {
        let start = *at;
        let c = self.text[start];
        if c == b'^' && start + 1 < self.length && self.text[start + 1] == b'{' {
            *at += 1;
            let count = self.count;
            self.node(at)?;
            self.count = count;
            while *at < self.length && self.text[*at] == b' ' {
                *at += 1;
            }
            if *at >= self.length {
                return None;
            }
            return self.node(at);
        }
        if c == b'(' || c == b'[' || c == b'{' {
            let (shape, close) = if c == b'(' {
                (Shape::List, b')')
            } else if c == b'[' {
                (Shape::Vector, b']')
            } else {
                (Shape::Map, b'}')
            };
            let n = self.make(shape, start)?;
            *at += 1;
            let (first, _) = self.sequence(at, close)?;
            self.nodes[n].first = first;
            self.nodes[n].end = *at;
            return Some(n);
        }
        if c == b'"' {
            let n = self.make(Shape::Text, start)?;
            *at += 1;
            while *at < self.length && self.text[*at] != b'"' {
                if self.text[*at] == b'\\' {
                    *at += 1;
                }
                *at += 1;
            }
            if *at >= self.length {
                return None;
            }
            *at += 1;
            self.nodes[n].end = *at;
            return Some(n);
        }
        let n = self.make(Shape::Atom, start)?;
        while *at < self.length {
            let b = self.text[*at];
            if b == b' '
                || b == b','
                || b == b'\n'
                || b == b'('
                || b == b')'
                || b == b'['
                || b == b']'
                || b == b'{'
                || b == b'}'
            {
                break;
            }
            *at += 1;
        }
        self.nodes[n].end = *at;
        Some(n)
    }

    fn sequence(&mut self, at: &mut usize, close: u8) -> Option<(usize, usize)> {
        let mut first = NIL;
        let mut last = NIL;
        loop {
            while *at < self.length
                && (self.text[*at] == b' ' || self.text[*at] == b',' || self.text[*at] == b'\n')
            {
                *at += 1;
            }
            if *at >= self.length {
                if close != 0 {
                    return None;
                }
                return Some((first, last));
            }
            let c = self.text[*at];
            if c == close {
                *at += 1;
                return Some((first, last));
            }
            if c == b')' || c == b']' || c == b'}' {
                return None;
            }
            let n = self.node(at)?;
            if first == NIL {
                first = n;
            } else {
                self.nodes[last].next = n;
            }
            last = n;
        }
    }

    pub(crate) fn shape(&self, n: usize) -> Shape {
        self.nodes[n].shape
    }
}

pub fn parameter(l: &Lisp, name: usize) -> (usize, usize) {
    if name == NIL || l.bytes(name) == b"..." {
        return (NIL, if name == NIL { NIL } else { l.next(name) });
    }
    let ty = l.next(name);
    if ty == NIL {
        return (NIL, NIL);
    }
    let mut after = l.next(ty);
    if after != NIL && l.shape(after) == Shape::Map {
        after = l.next(after);
    }
    (ty, after)
}
