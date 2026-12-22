// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::value::{NONE, Origin, Store};
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::system::System;
use cap_common::text::words::append;

pub struct Problems {
    pub reporter: Reporter,
    pub codes: Codes,
}

impl Problems {
    pub fn at(
        &mut self,
        system: &mut System,
        store: &Store,
        origin: Origin,
        code: &[u8],
        detail: &[u8],
    ) {
        if origin.file == u16::MAX {
            self.reporter.bare(system, &self.codes, code, detail);
            return;
        }
        let start = Position {
            offset: 0,
            line: origin.line,
            column: origin.column,
        };
        let span = Span::new(origin.file as u32, start, 1);
        let file = store.path(origin.file);
        if let Some(mut d) = Diagnostic::new(&self.codes, Severity::Error, code, file, span) {
            d.detail(detail);
            self.reporter.report(system, &d, b"");
        }
    }

    pub fn item(
        &mut self,
        system: &mut System,
        store: &Store,
        index: u32,
        code: &[u8],
        detail: &[u8],
    ) {
        let origin = if index == NONE {
            Origin::NOWHERE
        } else {
            store.origin(index)
        };
        self.at(system, store, origin, code, detail);
    }

    pub fn parts(
        &mut self,
        system: &mut System,
        store: &Store,
        index: u32,
        code: &[u8],
        parts: &[&[u8]],
    ) {
        let mut detail = [0u8; 256];
        let mut n = 0;
        let mut i = 0;
        while i < parts.len() {
            n = append(&mut detail, n, parts[i]);
            i += 1;
        }
        self.item(system, store, index, code, &detail[..n]);
    }

    pub fn bare(&mut self, system: &mut System, code: &[u8], detail: &[u8]) {
        self.reporter.bare(system, &self.codes, code, detail);
    }

    pub fn failed(&self) -> bool {
        self.reporter.status() != 0
    }
}
