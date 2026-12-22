// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::style::Style;
use crate::tool::Tool;
use crate::words::Words;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Flag {
    pub name: &'static [u8],
    pub style: Style,
    pub id: u8,
}

impl Flag {
    pub const fn new(name: &'static [u8], style: Style, id: u8) -> Flag {
        Flag { name, style, id }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub flag: Flag,
    pub at: usize,
    pub next: bool,
}

pub struct Flags {
    pub table: &'static [Flag],
}

impl Flags {
    pub const fn new(table: &'static [Flag]) -> Flags {
        Flags { table }
    }

    pub fn find(&self, argument: &[u8]) -> Option<Found> {
        let mut best: Option<Found> = None;
        let mut k = 0;
        while k < self.table.len() {
            let f = self.table[k];
            let n = f.name.len();
            k += 1;
            if argument.len() < n || &argument[..n] != f.name {
                continue;
            }
            let found = match f.style {
                Style::Single => {
                    if argument.len() != n {
                        continue;
                    }
                    Found {
                        flag: f,
                        at: n,
                        next: false,
                    }
                }
                Style::Joined => Found {
                    flag: f,
                    at: n,
                    next: false,
                },
                Style::Separate => Found {
                    flag: f,
                    at: n,
                    next: argument.len() == n,
                },
            };
            let better = match best {
                Some(b) => n > b.flag.name.len(),
                None => true,
            };
            if better {
                best = Some(found);
            }
        }
        best
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub argument: usize,
    pub reason: &'static [u8],
}

pub fn refuse(system: &mut System, tool: Tool, line: &Words, r: &Refusal) -> i32 {
    let _ = system.write(File::ERROR, tool.name());
    let _ = system.write(
        File::ERROR,
        b": error[C001]: unrecognized command-line option '",
    );
    let _ = system.write(File::ERROR, line.get(r.argument));
    let _ = system.write(File::ERROR, b"'");
    if !r.reason.is_empty() {
        let _ = system.write(File::ERROR, b": ");
        let _ = system.write(File::ERROR, r.reason);
    }
    let _ = system.write(File::ERROR, b"\n");
    1
}
