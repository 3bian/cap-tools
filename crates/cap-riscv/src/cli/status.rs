// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::report::color::Color;
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::error::Error;
use crate::error::Phrase;

use super::Page;
use super::TerminalStyle;

#[derive(Clone, Copy)]
pub struct Status {
    pub(super) colored: bool,
    pub(super) quiet: bool,
    pub(super) verbose: bool,
}

impl Status {
    pub fn error(&self, system: &mut System, error: &Error) {
        let mut page = Page::new();
        self.code(&mut page, error);
        self.emphasize(&mut page, error.text());
        if let Some(help) = error.help() {
            page.add(b"\n  ");
            TerminalStyle::Help.paint(&mut page, b"help", self.colored);
            page.add(b": ");
            self.emphasize(&mut page, help);
        }
        Status::emit(system, &mut page);
    }

    pub fn is_colored(&self) -> bool {
        self.colored
    }

    pub fn is_verbose(&self) -> bool {
        self.verbose
    }

    pub fn new(system: &System, quiet: bool, verbose: bool) -> Status {
        Status::with_color(system, quiet, verbose, Color::Automatic)
    }

    pub fn plain(&self, system: &mut System, text: &[u8]) {
        let mut page = Page::new();
        page.add(text);
        Status::emit(system, &mut page);
    }

    pub fn status(&self, system: &mut System, verb: &[u8], text: &[u8]) {
        if self.verbose {
            self.line(system, TerminalStyle::Good, verb, text);
        }
    }

    pub fn usage_error(&self, system: &mut System, error: &Error, usage: &[u8]) {
        let mut page = Page::new();
        self.code(&mut page, error);
        page.add(error.text());
        page.byte(b'\n');
        if let Some(help) = error.help() {
            page.add(b"\n  ");
            TerminalStyle::Good.paint(&mut page, b"tip", self.colored);
            page.add(b": ");
            page.add(help);
            page.byte(b'\n');
        }
        page.byte(b'\n');
        page.add(usage);
        page.add(b"\n\nFor more information, try '");
        TerminalStyle::Literal.paint(&mut page, b"--help", self.colored);
        page.add(b"'.");
        Status::emit(system, &mut page);
    }

    pub fn waiting(&self, system: &mut System, text: &[u8]) {
        if self.verbose {
            self.line(system, TerminalStyle::Transient, b"Waiting", text);
        }
    }

    pub fn warning(&self, system: &mut System, text: &[u8]) {
        if !self.quiet {
            let mut page = Page::new();
            TerminalStyle::Warning.paint(&mut page, b"warning", self.colored);
            page.add(b": ");
            self.emphasize(&mut page, text);
            Status::emit(system, &mut page);
        }
    }

    pub fn with_color(system: &System, quiet: bool, verbose: bool, color: Color) -> Status {
        Status {
            colored: color.enabled(system, File::ERROR),
            quiet,
            verbose,
        }
    }

    pub(super) fn code(&self, page: &mut Page, error: &Error) {
        TerminalStyle::Error.paint(
            page,
            Phrase::of(&[b"error[", error.code, b"]"]).bytes(),
            self.colored,
        );
        page.add(b": ");
    }

    pub(super) fn emit(system: &mut System, page: &mut Page) {
        page.byte(b'\n');
        let _ = system.write(File::ERROR, page.bytes());
    }

    pub(super) fn emphasize(&self, page: &mut Page, text: &[u8]) {
        if !self.colored {
            page.add(text);
            return;
        }
        let mut start = 0;
        let mut part = 0;
        let mut index = 0;
        while index <= text.len() {
            if index == text.len() || text[index] == b'`' {
                let piece = &text[start..index];
                if part % 2 == 1 {
                    TerminalStyle::Emphasis.paint(
                        page,
                        Phrase::of(&[b"`", piece, b"`"]).bytes(),
                        true,
                    );
                } else {
                    page.add(piece);
                }
                part += 1;
                start = index + 1;
            }
            index += 1;
        }
    }

    pub(super) fn line(&self, system: &mut System, style: TerminalStyle, verb: &[u8], text: &[u8]) {
        let mut padded = Phrase::new();
        let mut pad = verb.len();
        while pad < 12 {
            padded.byte(b' ');
            pad += 1;
        }
        padded.add(verb);
        let mut page = Page::new();
        style.paint(&mut page, padded.bytes(), self.colored);
        page.byte(b' ');
        page.add(text);
        Status::emit(system, &mut page);
    }
}
