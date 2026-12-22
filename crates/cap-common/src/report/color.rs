// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::file::File;
use crate::system::system::System;

pub const GREEN: &[u8] = b"\x1b[1;32m";
pub const CYAN: &[u8] = b"\x1b[1;36m";
pub const PLACEHOLDER: &[u8] = b"\x1b[36m";
pub const YELLOW: &[u8] = b"\x1b[1;33m";
pub const RED: &[u8] = b"\x1b[1;31m";
pub const BOLD: &[u8] = b"\x1b[1m";
pub const RESET: &[u8] = b"\x1b[0m";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Always,
    Automatic,
    Never,
}

impl Color {
    pub fn parse(text: &[u8]) -> Option<Color> {
        if text == b"always" {
            return Some(Color::Always);
        }
        if text == b"auto" {
            return Some(Color::Automatic);
        }
        if text == b"never" {
            return Some(Color::Never);
        }
        None
    }

    pub fn enabled(self, system: &System, file: File) -> bool {
        match self {
            Color::Always => true,
            Color::Never => false,
            Color::Automatic => system.is_terminal(file),
        }
    }
}
