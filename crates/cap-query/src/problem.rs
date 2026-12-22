// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::access;
use cap_common::lisp::node::Node;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::system::system::System;

pub const TEXT: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Problem {
    pub code: &'static [u8],
    pub text: [u8; TEXT],
    pub length: usize,
    pub at: Option<(u64, u64)>,
    pub source: Option<(usize, Position, u64)>,
}

impl Problem {
    pub fn new(code: &'static [u8], parts: &[&[u8]]) -> Problem {
        let mut p = Problem {
            code,
            text: [0; TEXT],
            length: 0,
            at: None,
            source: None,
        };
        let mut i = 0;
        while i < parts.len() {
            let mut j = 0;
            while j < parts[i].len() && p.length < TEXT {
                p.text[p.length] = parts[i][j];
                p.length += 1;
                j += 1;
            }
            i += 1;
        }
        p
    }

    pub fn at(mut self, start: u64, length: u64) -> Problem {
        if self.at.is_none() {
            self.at = Some((start, length));
        }
        self
    }

    pub fn with(mut self, other: Problem) -> Problem {
        if self.source.is_none() {
            self.source = other.source;
        }
        self
    }

    pub fn text(&self) -> &[u8] {
        &self.text[..self.length]
    }

    pub fn system() -> Problem {
        Problem::new(
            b"C006",
            &[b"a file or temporary store could not be read or written"],
        )
    }

    pub fn lisp(e: cap_common::lisp::error::Error) -> Problem {
        match e {
            cap_common::lisp::error::Error::Window(_) => Problem::system(),
            _ => Problem::new(code_of(e.code()), &[e.message().as_bytes()]),
        }
    }
}

pub fn get(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Node, Problem> {
    access::get(system, nodes, index).map_err(Problem::lisp)
}

fn code_of(code: &str) -> &'static [u8] {
    match code.as_bytes() {
        b"R001" => b"R001",
        b"R002" => b"R002",
        b"R003" => b"R003",
        b"R004" => b"R004",
        b"R005" => b"R005",
        b"R006" => b"R006",
        b"R007" => b"R007",
        b"R008" => b"R008",
        b"R009" => b"R009",
        b"R010" => b"R010",
        b"R011" => b"R011",
        b"R013" => b"R013",
        _ => b"R012",
    }
}

pub fn window(_e: cap_common::window::error::Error) -> Problem {
    Problem::system()
}

pub fn facts(e: cap_common::facts::error::Error) -> Problem {
    match e {
        cap_common::facts::error::Error::Shape => {
            Problem::new(b"Q001", &[b"a fact stream form does not match its schema"])
        }
        cap_common::facts::error::Error::Unknown => Problem::new(
            b"Q002",
            &[b"a fact stream uses a relation it does not declare"],
        ),
        cap_common::facts::error::Error::Lisp(l) => Problem::lisp(l),
    }
}
