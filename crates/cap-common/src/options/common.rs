// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::arguments::{ARGUMENT, Arguments};
use super::flag::Flag;
use super::takes::Takes;
use crate::report::color::Color;
use crate::report::format::Format;
use crate::window::window::{DEFAULT_PAGES, Window};

pub const UNIT_FLAG: Flag = Flag::new(
    b"--unit",
    Takes::Value,
    b"N",
    b"the facts' unit: the compilation's number (default 0)",
);

pub fn parse_unit(text: &[u8]) -> Option<u64> {
    crate::text::number::parse_decimal(text, (1 << 22) - 1)
}

pub const VERSION: &[u8] = b"0.1.0";

pub const COMMON: [Flag; 12] = [
    Flag::new(b"-h", Takes::Nothing, b"", b"show this help"),
    Flag::new(b"--help", Takes::Nothing, b"", b"show this help"),
    Flag::new(b"-V", Takes::Nothing, b"", b"print version"),
    Flag::new(b"--version", Takes::Nothing, b"", b"print version"),
    Flag::new(
        b"--help-lisp",
        Takes::Nothing,
        b"",
        b"show every flag as LISP data",
    ),
    Flag::new(
        b"--window-pages",
        Takes::Value,
        b"N",
        b"pages per window ring (power of two, at least 2; default 16)",
    ),
    Flag::new(
        b"--spill",
        Takes::Value,
        b"FILE",
        b"keep evicted pages of piped input in FILE",
    ),
    Flag::new(
        b"--temp-dir",
        Takes::Value,
        b"DIR",
        b"where temporary files go (default: beside the output)",
    ),
    Flag::new(
        b"--message-format",
        Takes::Value,
        b"human|lisp",
        b"how diagnostics are printed",
    ),
    Flag::new(
        b"--color",
        Takes::Value,
        b"auto|always|never",
        b"colour in human diagnostics",
    ),
    Flag::new(b"-q", Takes::Nothing, b"", b"print nothing on success"),
    Flag::new(
        b"-v",
        Takes::Nothing,
        b"",
        b"print status lines on standard error",
    ),
];

pub struct Common {
    pub help: bool,
    pub version: bool,
    pub help_lisp: bool,
    pub window_pages: u32,
    pub spill: [u8; ARGUMENT],
    pub spill_length: usize,
    pub temp_dir: [u8; ARGUMENT],
    pub temp_dir_length: usize,
    pub format: Format,
    pub color: Color,
    pub quiet: bool,
    pub verbose: bool,
}

fn number(text: &[u8]) -> Option<u32> {
    if text.is_empty() || text.len() > 9 {
        return None;
    }
    let mut v: u32 = 0;
    let mut i = 0;
    while i < text.len() {
        if !text[i].is_ascii_digit() {
            return None;
        }
        v = v * 10 + (text[i] - b'0') as u32;
        i += 1;
    }
    Some(v)
}

impl Common {
    pub fn new() -> Common {
        Common {
            help: false,
            version: false,
            help_lisp: false,
            window_pages: DEFAULT_PAGES,
            spill: [0; ARGUMENT],
            spill_length: 0,
            temp_dir: [0; ARGUMENT],
            temp_dir_length: 0,
            format: Format::Human,
            color: Color::Automatic,
            quiet: false,
            verbose: false,
        }
    }

    pub fn parse(&mut self, arguments: &Arguments) -> Result<bool, &'static [u8]> {
        let v = arguments.value();
        if arguments.is(b"--help") || arguments.is(b"-h") {
            self.help = true;
        } else if arguments.is(b"--version") || arguments.is(b"-V") {
            self.version = true;
        } else if arguments.is(b"--help-lisp") {
            self.help_lisp = true;
        } else if arguments.is(b"-q") {
            self.quiet = true;
        } else if arguments.is(b"-v") {
            self.verbose = true;
        } else if arguments.is(b"--window-pages") {
            match number(v) {
                Some(n) if Window::valid(n) => self.window_pages = n,
                _ => return Err(b"C002"),
            }
        } else if arguments.is(b"--spill") {
            if v.is_empty() {
                return Err(b"C002");
            }
            self.spill[..v.len()].copy_from_slice(v);
            self.spill_length = v.len();
        } else if arguments.is(b"--temp-dir") {
            if v.is_empty() {
                return Err(b"C002");
            }
            self.temp_dir[..v.len()].copy_from_slice(v);
            self.temp_dir_length = v.len();
        } else if arguments.is(b"--message-format") {
            match Format::parse(v) {
                Some(f) => self.format = f,
                None => return Err(b"C002"),
            }
        } else if arguments.is(b"--color") {
            match Color::parse(v) {
                Some(c) => self.color = c,
                None => return Err(b"C002"),
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    pub fn spill(&self) -> Option<&[u8]> {
        if self.spill_length == 0 {
            return None;
        }
        Some(&self.spill[..self.spill_length])
    }

    pub fn temp_dir<'a>(&'a self, fallback: &'a [u8]) -> &'a [u8] {
        if self.temp_dir_length == 0 {
            return fallback;
        }
        &self.temp_dir[..self.temp_dir_length]
    }
}
