// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::codes::Codes;
use super::color::Color;
use super::diagnostic::Diagnostic;
use super::edit::Edit;
use super::fix::Fix;
use super::format::Format;
use super::place::Place;
use super::severity::Severity;
use crate::lisp::span::Span;
use crate::system::file::File;
use crate::system::system::System;
use crate::text::number::decimal;

const LINE: usize = 8192;

pub struct Reporter {
    pub file: File,
    pub format: Format,
    pub colored: bool,
    pub errors: u64,
    pub warnings: u64,
    pub notes: u64,
    line: [u8; LINE],
    used: usize,
}

const RED: &[u8] = b"\x1b[1;31m";
const YELLOW: &[u8] = b"\x1b[1;33m";
const CYAN: &[u8] = b"\x1b[1;36m";
const BLUE: &[u8] = b"\x1b[1;34m";
const BOLD: &[u8] = b"\x1b[1m";
const RESET: &[u8] = b"\x1b[0m";

impl Reporter {
    pub fn new(system: &mut System, file: File, format: Format, color: Color) -> Reporter {
        let colored = match color {
            Color::Always => true,
            Color::Never => false,
            Color::Automatic => system.is_terminal(file),
        };
        Reporter {
            file,
            format,
            colored: colored && format == Format::Human,
            errors: 0,
            warnings: 0,
            notes: 0,
            line: [0; LINE],
            used: 0,
        }
    }

    fn put(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() && self.used < LINE {
            self.line[self.used] = bytes[i];
            self.used += 1;
            i += 1;
        }
    }

    fn number(&mut self, v: u64) {
        let mut digits = [0u8; 20];
        let n = decimal(v, &mut digits);
        self.put(&digits[..n]);
    }

    fn paint(&mut self, color: &[u8]) {
        if self.colored {
            self.put(color);
        }
    }

    fn flush(&mut self, system: &mut System) {
        let n = self.used;
        self.used = 0;
        let _ = system.write(self.file, &self.line[..n]);
    }

    pub fn report(&mut self, system: &mut System, d: &Diagnostic, source: &[u8]) {
        match d.severity {
            Severity::Error => self.errors += 1,
            Severity::Warning => self.warnings += 1,
            Severity::Note => self.notes += 1,
        }
        match self.format {
            Format::Human => self.human(d, source),
            Format::Lisp => self.lisp(d),
        }
        self.flush(system);
    }

    pub fn bare(&mut self, system: &mut System, codes: &Codes, code: &[u8], detail: &[u8]) {
        if let Some(mut d) = Diagnostic::bare(codes, Severity::Error, code) {
            d.detail(detail);
            self.report(system, &d, b"");
        }
    }

    pub fn human(&mut self, d: &Diagnostic, source: &[u8]) {
        let color = match d.severity {
            Severity::Error => RED,
            Severity::Warning => YELLOW,
            Severity::Note => CYAN,
        };
        self.paint(color);
        self.put(d.severity.name());
        self.put(b"[");
        self.put(d.name());
        self.put(b"]");
        self.paint(RESET);
        self.paint(BOLD);
        self.put(b": ");
        self.put(d.message());
        if d.detail_length > 0 {
            self.put(b": ");
            self.put(&d.detail[..d.detail_length]);
        }
        self.paint(RESET);
        self.put(b"\n");
        let mut width = 1;
        let mut l = d.span.start.line / 10;
        while l > 0 {
            width += 1;
            l /= 10;
        }
        if d.has_file() {
            self.gutter(width);
            self.paint(BLUE);
            self.put(b"--> ");
            self.paint(RESET);
            self.put(&d.file[..d.file_length]);
            self.put(b":");
            self.number(d.span.start.line as u64);
            self.put(b":");
            self.number(d.span.start.column as u64);
            self.put(b"\n");
            if !source.is_empty() {
                self.bar(width);
                self.put(b"\n");
                self.paint(BLUE);
                self.number(d.span.start.line as u64);
                self.put(b" |");
                self.paint(RESET);
                self.put(b" ");
                self.put(source);
                self.put(b"\n");
                self.bar(width);
                self.put(b" ");
                let mut i = 1;
                while i < d.span.start.column {
                    if (i as usize) <= source.len() && source[i as usize - 1] == b'\t' {
                        self.put(b"\t");
                    } else {
                        self.put(b" ");
                    }
                    i += 1;
                }
                let mut carets = d.span.length;
                let room = (source.len() as u64 + 1).saturating_sub(d.span.start.column as u64);
                if carets > room {
                    carets = room;
                }
                if carets == 0 {
                    carets = 1;
                }
                self.paint(color);
                while carets > 0 {
                    self.put(b"^");
                    carets -= 1;
                }
                self.paint(RESET);
                self.put(b"\n");
            }
        }
        self.gutter(width);
        self.paint(BLUE);
        self.put(b"= ");
        self.paint(RESET);
        self.put(b"help: cap explain ");
        self.put(d.name());
        self.put(b"\n");
    }

    fn gutter(&mut self, width: u32) {
        let mut i = 0;
        while i < width {
            self.put(b" ");
            i += 1;
        }
    }

    fn bar(&mut self, width: u32) {
        self.gutter(width);
        self.paint(BLUE);
        self.put(b" |");
        self.paint(RESET);
    }

    fn string(&mut self, text: &[u8]) {
        self.put(b"\"");
        let mut i = 0;
        while i < text.len() {
            let b = text[i];
            if b == b'"' {
                self.put(b"\\\"");
            } else if b == b'\\' {
                self.put(b"\\\\");
            } else if b == b'\n' {
                self.put(b"\\n");
            } else if b == b'\t' {
                self.put(b"\\t");
            } else if b == b'\r' {
                self.put(b"\\r");
            } else if b < 32 || b == 127 {
                self.put(b"\\x");
                let hex = b"0123456789abcdef";
                if b >= 16 {
                    self.put(&[hex[(b >> 4) as usize]]);
                }
                self.put(&[hex[(b & 15) as usize]]);
                self.put(b";");
            } else {
                self.put(&[b]);
            }
            i += 1;
        }
        self.put(b"\"");
    }

    fn span(&mut self, file: &[u8], span: Span) {
        self.put(b":file ");
        self.string(file);
        self.put(b", :row ");
        self.number(span.start.line as u64);
        self.put(b", :col ");
        self.number(span.start.column as u64);
        self.put(b", :length ");
        self.number(span.length);
    }

    fn place(&mut self, file: &[u8], place: Place) {
        self.put(b"{");
        match place {
            Place::Span(s) => self.span(file, s),
            Place::Node(id) => {
                self.put(b":node ");
                self.number(id);
            }
        }
        self.put(b"}");
    }

    fn fix(&mut self, file: &[u8], fix: &Fix) {
        self.put(b", :fix [");
        let mut i = 0;
        while i < fix.count {
            if i > 0 {
                self.put(b" ");
            }
            match fix.edits[i] {
                Edit::Delete(p) => {
                    self.put(b"[:delete ");
                    self.place(file, p);
                }
                Edit::Insert(p, start, length) => {
                    self.put(b"[:insert ");
                    self.place(file, p);
                    self.put(b" ");
                    self.string(&fix.text[start as usize..(start + length) as usize]);
                }
                Edit::Replace(p, start, length) => {
                    self.put(b"[:replace ");
                    self.place(file, p);
                    self.put(b" ");
                    self.string(&fix.text[start as usize..(start + length) as usize]);
                }
            }
            self.put(b"]");
            i += 1;
        }
        self.put(b"]");
    }

    pub fn lisp(&mut self, d: &Diagnostic) {
        self.put(b"(diagnostic {:level :");
        self.put(d.severity.name());
        self.put(b", :code ");
        self.put(d.name());
        self.put(b", :message ");
        let mut message = [0u8; 512];
        let mut n = 0;
        let m = d.message();
        message[..m.len()].copy_from_slice(m);
        n += m.len();
        if d.detail_length > 0 {
            message[n] = b':';
            message[n + 1] = b' ';
            n += 2;
            message[n..n + d.detail_length].copy_from_slice(&d.detail[..d.detail_length]);
            n += d.detail_length;
        }
        self.string(&message[..n]);
        let file = d.file;
        let length = d.file_length;
        if d.has_file() {
            self.put(b", ");
            self.span(&file[..length], d.span);
        }
        if d.data_length > 0 {
            self.put(b", ");
            self.put(&d.data[..d.data_length]);
        }
        if let Some(f) = &d.fix {
            self.fix(&file[..length], f);
        }
        self.put(b"})\n");
    }

    pub fn status(&self) -> i32 {
        if self.errors > 0 { 1 } else { 0 }
    }

    pub fn summary(&mut self, system: &mut System) {
        if self.format != Format::Human || (self.errors == 0 && self.warnings == 0) {
            return;
        }
        self.paint(RED);
        self.put(b"error");
        self.paint(RESET);
        self.put(b": ");
        self.number(self.errors);
        if self.errors == 1 {
            self.put(b" error, ");
        } else {
            self.put(b" errors, ");
        }
        self.number(self.warnings);
        if self.warnings == 1 {
            self.put(b" warning\n");
        } else {
            self.put(b" warnings\n");
        }
        self.flush(system);
    }
}
