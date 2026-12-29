// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT


use super::Page;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum TerminalStyle {
    Emphasis,
    Error,
    Good,
    Header,
    Help,
    Literal,
    Note,
    Placeholder,
    Transient,
    Warning,
}

impl TerminalStyle {
    pub fn paint(self, page: &mut Page, text: &[u8], colored: bool) {
        if !colored || text.is_empty() {
            page.add(text);
            return;
        }
        page.add(self.select_graphic_rendition());
        page.add(text);
        page.add(b"\x1b[0m");
    }

    pub fn select_graphic_rendition(self) -> &'static [u8] {
        match self {
            TerminalStyle::Emphasis => b"\x1b[1m",
            TerminalStyle::Error => b"\x1b[1m\x1b[91m",
            TerminalStyle::Good | TerminalStyle::Header | TerminalStyle::Note => b"\x1b[1m\x1b[92m",
            TerminalStyle::Help | TerminalStyle::Literal | TerminalStyle::Transient => {
                b"\x1b[1m\x1b[96m"
            }
            TerminalStyle::Placeholder => b"\x1b[36m",
            TerminalStyle::Warning => b"\x1b[1m\x1b[33m",
        }
    }
}
