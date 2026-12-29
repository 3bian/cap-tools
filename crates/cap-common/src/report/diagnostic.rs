// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::lisp::position::Position;
use crate::lisp::span::Span;
use crate::text::words::copy;

use super::codes::{Code, Codes};
use super::fix::Fix;
use super::severity::Severity;

pub const DATA: usize = 512;
pub const DETAIL: usize = 256;
pub const FILE: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: Code,
    pub detail: [u8; DETAIL],
    pub detail_length: usize,
    pub file: [u8; FILE],
    pub file_length: usize,
    pub span: Span,
    pub fix: Option<Fix>,
    pub data: [u8; DATA],
    pub data_length: usize,
}

impl Diagnostic {
    pub fn bare(codes: &Codes, severity: Severity, name: &[u8]) -> Option<Diagnostic> {
        Diagnostic::new(codes, severity, name, b"", Span::new(0, Position::new(), 0))
    }

    pub fn data(&mut self, text: &[u8]) {
        self.data_length = copy(&mut self.data, text);
    }

    pub fn detail(&mut self, text: &[u8]) {
        self.detail_length = copy(&mut self.detail, text);
    }

    pub fn fix(&mut self, fix: Fix) {
        self.fix = Some(fix);
    }

    pub fn has_file(&self) -> bool {
        self.file_length > 0
    }

    pub fn message(&self) -> &[u8] {
        &self.code.message[..self.code.message_length]
    }

    pub fn name(&self) -> &[u8] {
        &self.code.name[..self.code.name_length]
    }

    pub fn new(
        codes: &Codes,
        severity: Severity,
        name: &[u8],
        file: &[u8],
        span: Span,
    ) -> Option<Diagnostic> {
        let code = codes.find(name)?;
        let mut d = Diagnostic {
            severity,
            code,
            detail: [0; DETAIL],
            detail_length: 0,
            file: [0; FILE],
            file_length: 0,
            span,
            fix: None,
            data: [0; DATA],
            data_length: 0,
        };
        d.file_length = copy(&mut d.file, file);
        Some(d)
    }
}
