// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::report::color::{CYAN, Color, GREEN, PLACEHOLDER, RESET};
use crate::system::file::File;
use crate::system::system::System;

use super::common::{COMMON, VERSION};
use super::flag::Flag;
use super::takes::Takes;

pub const ARGUMENT: usize = 4096;

pub struct Arguments {
    pub program: &'static [u8],
    pub summary: &'static [u8],
    pub flags: &'static [Flag],
    pub index: usize,
    rest: bool,
    found: Option<Flag>,
    joined: &'static [&'static [u8]],
    value: [u8; ARGUMENT],
    value_length: usize,
    color: Color,
}

impl Arguments {
    pub fn flag(&self) -> Option<Flag> {
        self.found
    }

    pub fn help(&self, system: &mut System, file: File) {
        let colored = self.color.enabled(system, file);
        let mut out = [0u8; 16384];
        let mut n = 0;
        n = put(&mut out, n, self.summary);
        n = put(&mut out, n, b"\n\n");
        n = styled(&mut out, n, colored, GREEN, b"Usage:");
        n = put(&mut out, n, b" ");
        n = styled(&mut out, n, colored, CYAN, self.program);
        n = put(&mut out, n, b" ");
        n = styled(&mut out, n, colored, PLACEHOLDER, b"[OPTIONS]");
        let mut has_positions = false;
        let mut has_options = false;
        let mut i = 0;
        while i < self.flags.len() {
            if self.flags[i].takes == Takes::Position {
                has_positions = true;
                n = put(&mut out, n, b" ");
                n = styled(&mut out, n, colored, PLACEHOLDER, self.flags[i].name);
            } else {
                has_options = true;
            }
            i += 1;
        }
        n = put(&mut out, n, b"\n");
        if has_positions {
            n = put(&mut out, n, b"\n");
            n = styled(&mut out, n, colored, GREEN, b"Arguments:");
            n = put(&mut out, n, b"\n");
            i = 0;
            while i < self.flags.len() {
                if self.flags[i].takes == Takes::Position {
                    n = line(&mut out, n, self.flags[i], colored);
                }
                i += 1;
            }
        }
        if has_options {
            n = put(&mut out, n, b"\n");
            n = styled(&mut out, n, colored, GREEN, b"Options:");
            n = put(&mut out, n, b"\n");
            i = 0;
            while i < self.flags.len() {
                if self.flags[i].takes != Takes::Position {
                    n = line(&mut out, n, self.flags[i], colored);
                }
                i += 1;
            }
        }
        n = put(&mut out, n, b"\n");
        n = styled(&mut out, n, colored, GREEN, b"Common options:");
        n = put(&mut out, n, b"\n  ");
        let mut column = 2usize;
        i = 0;
        while i < COMMON.len() {
            let f = COMMON[i];
            let paired = (f.name == b"-h"
                && i + 1 < COMMON.len()
                && COMMON[i + 1].name == b"--help")
                || (f.name == b"-V" && i + 1 < COMMON.len() && COMMON[i + 1].name == b"--version");
            let token_width = if paired {
                f.name.len() + 2 + COMMON[i + 1].name.len()
            } else {
                f.name.len()
            };
            let sep = if column > 2 { 2 } else { 0 };
            if column + sep + token_width > 80 {
                n = put(&mut out, n, b"\n  ");
                column = 2;
            } else if sep > 0 {
                n = put(&mut out, n, b"  ");
                column += 2;
            }
            n = styled(&mut out, n, colored, CYAN, f.name);
            if paired {
                n = put(&mut out, n, b", ");
                n = styled(&mut out, n, colored, CYAN, COMMON[i + 1].name);
                i += 1;
            }
            column += token_width;
            i += 1;
        }
        n = put(&mut out, n, b"\n");
        let _ = system.write(file, &out[..n]);
    }

    pub fn help_lisp(&self, system: &mut System, file: File) {
        let mut out = [0u8; 16384];
        let mut n = 0;
        n = put(&mut out, n, b"(program ");
        n = put(&mut out, n, self.program);
        n = put(&mut out, n, b" ");
        n = string(&mut out, n, self.summary);
        n = put(&mut out, n, b")\n");
        let mut i = 0;
        while i < self.flags.len() {
            n = lisp(&mut out, n, self.flags[i]);
            i += 1;
        }
        i = 0;
        while i < COMMON.len() {
            n = lisp(&mut out, n, COMMON[i]);
            i += 1;
        }
        let _ = system.write(file, &out[..n]);
    }

    pub fn is(&self, name: &[u8]) -> bool {
        match self.found {
            Some(f) => f.name == name,
            None => false,
        }
    }

    pub fn join(&mut self, names: &'static [&'static [u8]]) {
        self.joined = names;
    }

    pub fn new(
        program: &'static [u8],
        summary: &'static [u8],
        flags: &'static [Flag],
    ) -> Arguments {
        Arguments {
            program,
            summary,
            flags,
            index: 1,
            rest: false,
            found: None,
            joined: &[],
            value: [0; ARGUMENT],
            value_length: 0,
            color: Color::Automatic,
        }
    }

    pub fn next(&mut self, system: &mut System) -> Result<bool, &'static [u8]> {
        let mut text = [0u8; ARGUMENT];
        let n = match system.arguments(self.index, &mut text) {
            Some(n) => n,
            None => return Ok(false),
        };
        self.index += 1;
        let word = &text[..n];
        let flagged = !self.rest && n > 1 && word[0] == b'-';
        if !flagged {
            self.found = None;
            self.keep(word);
            return Ok(true);
        }
        if word == b"--" {
            self.rest = true;
            return self.next(system);
        }
        let mut name_end = n;
        let mut i = 0;
        while i < n {
            if word[i] == b'=' {
                name_end = i;
                break;
            }
            i += 1;
        }
        let flag = match self.find(&word[..name_end]) {
            Some(f) => f,
            None if n > 2 && self.joined.contains(&&word[..2]) => match self.find(&word[..2]) {
                Some(f) if f.takes == Takes::Value => {
                    self.found = Some(f);
                    self.keep(&word[2..]);
                    return Ok(true);
                }
                _ => {
                    self.keep(&word[..name_end]);
                    return Err(b"C001");
                }
            },
            None => {
                self.keep(&word[..name_end]);
                return Err(b"C001");
            }
        };
        self.found = Some(flag);
        if flag.takes == Takes::Nothing {
            if name_end < n {
                self.keep(word);
                return Err(b"C002");
            }
            self.value_length = 0;
            return Ok(true);
        }
        if name_end < n {
            self.keep(&word[name_end + 1..]);
            if flag.name == b"--color"
                && let Some(c) = Color::parse(&self.value[..self.value_length])
            {
                self.color = c;
            }
            return Ok(true);
        }
        let mut value = [0u8; ARGUMENT];
        match system.arguments(self.index, &mut value) {
            Some(m) => {
                self.index += 1;
                self.keep(&value[..m]);
                if flag.name == b"--color"
                    && let Some(c) = Color::parse(&self.value[..self.value_length])
                {
                    self.color = c;
                }
                Ok(true)
            }
            None => {
                self.keep(flag.name);
                Err(b"C002")
            }
        }
    }

    pub fn set_color(&mut self, color: Color) {
        self.color = color;
    }

    pub fn value(&self) -> &[u8] {
        &self.value[..self.value_length]
    }

    pub fn version(&self, system: &mut System, file: File) {
        let mut out = [0u8; 256];
        let mut n = 0;
        n = put(&mut out, n, self.program);
        n = put(&mut out, n, b" ");
        n = put(&mut out, n, VERSION);
        n = put(&mut out, n, b"\n");
        let _ = system.write(file, &out[..n]);
    }

    fn find(&self, name: &[u8]) -> Option<Flag> {
        let mut i = 0;
        while i < self.flags.len() {
            let f = self.flags[i];
            if f.takes != Takes::Position && f.name == name {
                return Some(f);
            }
            i += 1;
        }
        i = 0;
        while i < COMMON.len() {
            if COMMON[i].name == name {
                return Some(COMMON[i]);
            }
            i += 1;
        }
        None
    }

    fn keep(&mut self, text: &[u8]) {
        let mut n = text.len();
        if n > ARGUMENT {
            n = ARGUMENT;
        }
        self.value[..n].copy_from_slice(&text[..n]);
        self.value_length = n;
    }
}

fn line(out: &mut [u8], at: usize, f: Flag, colored: bool) -> usize {
    let mut n = put(out, at, b"  ");
    let name_style = if f.takes == Takes::Position {
        PLACEHOLDER
    } else {
        CYAN
    };
    n = styled(out, n, colored, name_style, f.name);
    let mut col = 2 + f.name.len();
    if f.takes == Takes::Value {
        n = put(out, n, b" ");
        n = styled(out, n, colored, PLACEHOLDER, f.value);
        col += 1 + f.value.len();
    }
    if col < 24 {
        while col < 24 {
            n = put(out, n, b" ");
            col += 1;
        }
    } else {
        n = put(out, n, b" ");
        col += 1;
    }
    let help = f.help;
    let mut pos = 0;
    let mut first = true;
    while pos < help.len() {
        while pos < help.len() && help[pos] == b' ' {
            pos += 1;
        }
        if pos >= help.len() {
            break;
        }
        let start = pos;
        while pos < help.len() && help[pos] != b' ' {
            pos += 1;
        }
        let word = &help[start..pos];
        if first {
            if col > 24 && col + word.len() > 80 {
                n = put(out, n, b"\n                        ");
                col = 24;
            }
            first = false;
        } else if col + 1 + word.len() > 80 {
            n = put(out, n, b"\n                        ");
            col = 24;
        } else {
            n = put(out, n, b" ");
            col += 1;
        }
        n = put(out, n, word);
        col += word.len();
    }
    put(out, n, b"\n")
}

fn lisp(out: &mut [u8], at: usize, f: Flag) -> usize {
    let mut n = match f.takes {
        Takes::Position => put(out, at, b"(position "),
        _ => put(out, at, b"(flag "),
    };
    n = string(out, n, f.name);
    match f.takes {
        Takes::Value => {
            n = put(out, n, b" value ");
            n = string(out, n, f.value);
        }
        Takes::Nothing => n = put(out, n, b" nothing"),
        Takes::Position => {}
    }
    n = put(out, n, b" ");
    n = string(out, n, f.help);
    put(out, n, b")\n")
}

fn put(out: &mut [u8], at: usize, bytes: &[u8]) -> usize {
    let mut n = at;
    let mut i = 0;
    while i < bytes.len() && n < out.len() {
        out[n] = bytes[i];
        n += 1;
        i += 1;
    }
    n
}

fn string(out: &mut [u8], at: usize, text: &[u8]) -> usize {
    let mut n = put(out, at, b"\"");
    let mut i = 0;
    while i < text.len() {
        if text[i] == b'"' || text[i] == b'\\' {
            n = put(out, n, b"\\");
        }
        n = put(out, n, &text[i..i + 1]);
        i += 1;
    }
    put(out, n, b"\"")
}

fn styled(out: &mut [u8], at: usize, colored: bool, ansi: &[u8], text: &[u8]) -> usize {
    if !colored {
        return put(out, at, text);
    }
    let n = put(out, at, ansi);
    let n = put(out, n, text);
    put(out, n, RESET)
}
