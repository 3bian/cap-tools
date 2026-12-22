// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;

pub const DETAIL: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Reported,
    Full,
    Unwritten,
    Unread,
    Beyond,
    Evicted,
    Pages,
}

pub struct Report {
    pub code: &'static [u8],
    pub at: Position,
    pub length: u64,
    bytes: [u8; DETAIL],
    count: usize,
}

impl Report {
    pub fn new() -> Report {
        Report {
            code: b"",
            at: Position::new(),
            length: 0,
            bytes: [0; DETAIL],
            count: 0,
        }
    }

    pub fn problem(
        &mut self,
        code: &'static [u8],
        at: Position,
        length: u64,
        parts: &[&[u8]],
    ) -> Problem {
        self.code = code;
        self.at = at;
        self.length = length;
        self.count = 0;
        let mut i = 0;
        while i < parts.len() {
            self.add(parts[i]);
            i += 1;
        }
        Problem::Reported
    }

    pub fn add(&mut self, text: &[u8]) {
        let mut i = 0;
        while i < text.len() && self.count < DETAIL {
            self.bytes[self.count] = text[i];
            self.count += 1;
            i += 1;
        }
    }

    pub fn copy(&mut self, other: &Report) {
        self.code = other.code;
        self.at = other.at;
        self.length = other.length;
        self.bytes = other.bytes;
        self.count = other.count;
    }

    pub fn text(&self) -> &[u8] {
        &self.bytes[..self.count]
    }

    pub fn output(&mut self, problem: Problem) {
        match problem {
            Problem::Reported => {}
            Problem::Full => {
                self.problem(
                    b"R010",
                    Position::new(),
                    0,
                    &[b"a statement is too long for the output buffer"],
                );
            }
            Problem::Unread => {
                self.problem(
                    b"C006",
                    Position::new(),
                    0,
                    &[b"a temporary file of the type pass could not be read or written"],
                );
            }
            Problem::Beyond => {
                self.problem(
                    b"R010",
                    Position::new(),
                    0,
                    &[b"a record past the end of a window was asked for (a bad node index)"],
                );
            }
            Problem::Evicted => {
                self.problem(
                    b"C003",
                    Position::new(),
                    0,
                    &[b"a page of piped input was evicted and cannot be read again"],
                );
            }
            Problem::Pages => {
                self.problem(
                    b"C002",
                    Position::new(),
                    0,
                    &[b"the window's page ring cannot be made"],
                );
            }
            Problem::Unwritten => {
                self.problem(
                    b"C006",
                    Position::new(),
                    0,
                    &[b"the output could not be written"],
                );
            }
        }
    }
}
