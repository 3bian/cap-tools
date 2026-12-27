// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::{BOLD, CYAN, Color, GREEN, RED, RESET};
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::commands::Commands;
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

pub fn parse_diagnostics_color(v: &[u8]) -> Option<Color> {
    if v == b"always" {
        return Some(Color::Always);
    }
    if v == b"never" {
        return Some(Color::Never);
    }
    if v == b"auto" {
        return Some(Color::Automatic);
    }
    None
}

pub fn scan_color(line: &Words) -> Color {
    let mut color = Color::Automatic;
    let mut i = 0;
    while i < line.count() {
        let a = line.get(i);
        i += 1;
        if a == b"--" {
            break;
        }
        if a == b"--color" {
            if i < line.count()
                && let Some(c) = Color::parse(line.get(i))
            {
                color = c;
            }
            i += 1;
        } else if a.starts_with(b"--color=") {
            if let Some(c) = Color::parse(&a[8..]) {
                color = c;
            }
        } else if a == b"-fcolor-diagnostics"
            || a == b"-fdiagnostics-color"
            || a == b"--color-diagnostics"
        {
            color = Color::Always;
        } else if a == b"-fno-color-diagnostics" {
            color = Color::Never;
        } else if a.starts_with(b"-fdiagnostics-color=")
            && let Some(c) = parse_diagnostics_color(&a[20..])
        {
            color = c;
        }
    }
    color
}

pub fn push_color(system: &System, color: Color, c: &mut Commands) {
    match color {
        Color::Always => {
            c.arg(b"--color");
            c.arg(b"always");
        }
        Color::Never => {
            c.arg(b"--color");
            c.arg(b"never");
        }
        Color::Automatic => {
            if system.is_terminal(File::ERROR) {
                c.arg(b"--color");
                c.arg(b"always");
            }
        }
    }
}

pub fn write_error_parts(
    system: &mut System,
    name: &[u8],
    color: Color,
    code: &[u8],
    parts: &[&[u8]],
) {
    let ansi = color.enabled(system, File::ERROR);
    if !name.is_empty() {
        let _ = system.write(File::ERROR, name);
        let _ = system.write(File::ERROR, b": ");
    }
    if ansi {
        let _ = system.write(File::ERROR, RED);
    }
    let _ = system.write(File::ERROR, b"error");
    if !code.is_empty() {
        let _ = system.write(File::ERROR, b"[");
        let _ = system.write(File::ERROR, code);
        let _ = system.write(File::ERROR, b"]");
    }
    if ansi {
        let _ = system.write(File::ERROR, RESET);
        let _ = system.write(File::ERROR, BOLD);
    }
    let _ = system.write(File::ERROR, b": ");
    let mut i = 0;
    while i < parts.len() {
        let _ = system.write(File::ERROR, parts[i]);
        i += 1;
    }
    if ansi {
        let _ = system.write(File::ERROR, RESET);
    }
    let _ = system.write(File::ERROR, b"\n");
}

pub fn write_fatal_parts(system: &mut System, name: &[u8], color: Color, parts: &[&[u8]]) {
    let ansi = color.enabled(system, File::ERROR);
    if !name.is_empty() {
        let _ = system.write(File::ERROR, name);
        let _ = system.write(File::ERROR, b": ");
    }
    if ansi {
        let _ = system.write(File::ERROR, RED);
    }
    let _ = system.write(File::ERROR, b"fatal error");
    if ansi {
        let _ = system.write(File::ERROR, RESET);
        let _ = system.write(File::ERROR, BOLD);
    }
    let _ = system.write(File::ERROR, b": ");
    let mut i = 0;
    while i < parts.len() {
        let _ = system.write(File::ERROR, parts[i]);
        i += 1;
    }
    if ansi {
        let _ = system.write(File::ERROR, RESET);
    }
    let _ = system.write(File::ERROR, b"\n");
}

pub fn write_help_colored(system: &mut System, color: Color, text: &[u8]) {
    if !color.enabled(system, File::OUTPUT) {
        let _ = system.write(File::OUTPUT, text);
        return;
    }
    let mut start = 0;
    while start < text.len() {
        let mut end = start;
        while end < text.len() && text[end] != b'\n' {
            end += 1;
        }
        let line = &text[start..end];
        if line.starts_with(b"Usage: ") {
            let rest = &line[7..];
            let mut sp = 0;
            while sp < rest.len() && rest[sp] != b' ' {
                sp += 1;
            }
            let _ = system.write(File::OUTPUT, GREEN);
            let _ = system.write(File::OUTPUT, b"Usage:");
            let _ = system.write(File::OUTPUT, RESET);
            let _ = system.write(File::OUTPUT, b" ");
            let _ = system.write(File::OUTPUT, CYAN);
            let _ = system.write(File::OUTPUT, &rest[..sp]);
            let _ = system.write(File::OUTPUT, RESET);
            let _ = system.write(File::OUTPUT, &rest[sp..]);
        } else if line == b"Options:"
            || line == b"Tools:"
            || line == b"Commands:"
            || line == b"Operations:"
            || line == b"Modifiers:"
        {
            let _ = system.write(File::OUTPUT, GREEN);
            let _ = system.write(File::OUTPUT, line);
            let _ = system.write(File::OUTPUT, RESET);
        } else {
            let _ = system.write(File::OUTPUT, line);
        }
        if end < text.len() {
            let _ = system.write(File::OUTPUT, b"\n");
        }
        start = end + 1;
    }
}

pub fn refuse_as(system: &mut System, name: &[u8], color: Color, line: &Words, r: &Refusal) -> i32 {
    if r.reason.is_empty() {
        write_error_parts(
            system,
            name,
            color,
            b"C001",
            &[
                b"unrecognized command-line option '",
                line.get(r.argument),
                b"'",
            ],
        );
    } else {
        write_error_parts(
            system,
            name,
            color,
            b"C001",
            &[
                b"unrecognized command-line option '",
                line.get(r.argument),
                b"': ",
                r.reason,
            ],
        );
    }
    1
}

pub fn refuse(system: &mut System, tool: Tool, line: &Words, r: &Refusal) -> i32 {
    refuse_as(system, tool.name(), scan_color(line), line, r)
}
