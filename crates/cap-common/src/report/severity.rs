// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Note,
    Warning,
}

impl Severity {
    pub fn name(self) -> &'static [u8] {
        match self {
            Severity::Error => b"error",
            Severity::Note => b"note",
            Severity::Warning => b"warning",
        }
    }
}
