// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::severity::Severity;


#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Off,
    Info,
    Warning,
    Error,
}

impl Level {
    pub fn parse(word: &[u8]) -> Option<Level> {
        let w = if !word.is_empty() && word[0] == b':' {
            &word[1..]
        } else {
            word
        };
        match w {
            b"off" => Some(Level::Off),
            b"info" => Some(Level::Info),
            b"warning" => Some(Level::Warning),
            b"error" => Some(Level::Error),
            _ => None,
        }
    }

    pub fn severity(self) -> Severity {
        match self {
            Level::Error => Severity::Error,
            Level::Warning => Severity::Warning,
            _ => Severity::Note,
        }
    }
}
