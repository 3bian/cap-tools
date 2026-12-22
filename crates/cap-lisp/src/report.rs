// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::span::Span;
use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::system::System;

pub const FILE: usize = 256;

pub struct Report {
    pub codes: Codes,
    pub reporter: Reporter,
    file: [u8; FILE],
    file_length: usize,
    pub errors: u64,
}

impl Report {
    pub fn new(codes: Codes, reporter: Reporter, file: &[u8]) -> Report {
        let mut r = Report {
            codes,
            reporter,
            file: [0; FILE],
            file_length: 0,
            errors: 0,
        };
        let n = if file.len() > FILE { FILE } else { file.len() };
        r.file[..n].copy_from_slice(&file[..n]);
        r.file_length = n;
        r
    }

    pub fn file(&self, out: &mut [u8; FILE]) -> usize {
        out[..self.file_length].copy_from_slice(&self.file[..self.file_length]);
        self.file_length
    }

    pub fn set_file(&mut self, file: &[u8]) {
        let n = if file.len() > FILE { FILE } else { file.len() };
        self.file[..n].copy_from_slice(&file[..n]);
        self.file_length = n;
    }

    pub fn error(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        code: &[u8],
        index: u32,
        detail: &[u8],
    ) {
        self.errors += 1;
        self.at(system, nodes, Severity::Error, code, index, detail);
    }

    pub fn warning(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        code: &[u8],
        index: u32,
        detail: &[u8],
    ) {
        self.at(system, nodes, Severity::Warning, code, index, detail);
    }

    fn at(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        severity: Severity,
        code: &[u8],
        index: u32,
        detail: &[u8],
    ) {
        let node = match nodes.get(system, index) {
            Ok(n) => n,
            Err(_) => return,
        };
        let span = Span::new(0, node.start, node.length);
        let mut d = match Diagnostic::new(
            &self.codes,
            severity,
            code,
            &self.file[..self.file_length],
            span,
        ) {
            Some(d) => d,
            None => return,
        };
        d.detail(detail);
        let mut line = [0u8; 256];
        let n = Report::line(system, nodes, node.start.offset, &mut line);
        self.reporter.report(system, &d, &line[..n]);
    }

    pub fn bare(&mut self, system: &mut System, code: &[u8], detail: &[u8]) {
        self.errors += 1;
        if let Some(mut d) = Diagnostic::bare(&self.codes, Severity::Error, code) {
            d.detail(detail);
            self.reporter.report(system, &d, b"");
        }
    }

    fn line(system: &mut System, nodes: &mut Nodes, offset: u64, out: &mut [u8; 256]) -> usize {
        let origin = nodes.origin;
        let end = origin + nodes.source.length();
        if offset < origin || offset >= end {
            return 0;
        }
        let mut start = offset;
        while start > origin {
            match nodes.source_byte(system, start - 1) {
                Ok(b'\n') | Err(_) => break,
                Ok(_) => start -= 1,
            }
        }
        let mut n = 0;
        let mut at = start;
        while at < end && n < out.len() {
            match nodes.source_byte(system, at) {
                Ok(b'\n') | Err(_) => break,
                Ok(b) => {
                    out[n] = b;
                    n += 1;
                }
            }
            at += 1;
        }
        n
    }
}
