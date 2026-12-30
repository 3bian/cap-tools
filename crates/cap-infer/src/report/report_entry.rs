// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::words;

pub const FIELD: usize = 160;
pub const SHORT: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ReportEntry {
    pub action: [u8; FIELD],
    pub action_len: usize,
    pub detail: [u8; FIELD],
    pub detail_len: usize,
    pub domain: [u8; SHORT],
    pub domain_len: usize,
    pub enforced_by: [u8; SHORT],
    pub enforced_by_len: usize,
    pub file: [u8; FIELD],
    pub file_len: usize,
    pub function: [u8; SHORT],
    pub function_len: usize,
    pub kind: [u8; SHORT],
    pub kind_len: usize,
    pub line: u64,
    pub severity: [u8; SHORT],
    pub severity_len: usize,
    pub subject: [u8; SHORT],
    pub subject_len: usize,
    pub verdict: [u8; SHORT],
    pub verdict_len: usize,
}

impl ReportEntry {
    pub const EMPTY: ReportEntry = ReportEntry {
        action: [0; FIELD],
        action_len: 0,
        detail: [0; FIELD],
        detail_len: 0,
        domain: [0; SHORT],
        domain_len: 0,
        enforced_by: [0; SHORT],
        enforced_by_len: 0,
        file: [0; FIELD],
        file_len: 0,
        function: [0; SHORT],
        function_len: 0,
        kind: [0; SHORT],
        kind_len: 0,
        line: 0,
        severity: [0; SHORT],
        severity_len: 0,
        subject: [0; SHORT],
        subject_len: 0,
        verdict: [0; SHORT],
        verdict_len: 0,
    };

    pub fn action_bytes(&self) -> &[u8] {
        &self.action[..self.action_len]
    }

    pub fn detail_bytes(&self) -> &[u8] {
        &self.detail[..self.detail_len]
    }

    pub fn domain_bytes(&self) -> &[u8] {
        &self.domain[..self.domain_len]
    }

    pub fn enforced_by_bytes(&self) -> &[u8] {
        &self.enforced_by[..self.enforced_by_len]
    }

    pub fn file_bytes(&self) -> &[u8] {
        &self.file[..self.file_len]
    }

    pub fn function_bytes(&self) -> &[u8] {
        &self.function[..self.function_len]
    }

    pub fn kind_bytes(&self) -> &[u8] {
        &self.kind[..self.kind_len]
    }

    pub fn new(
        file: &[u8],
        line: u64,
        function: &[u8],
        domain: &[u8],
        kind: &[u8],
        severity: &[u8],
        verdict: &[u8],
        enforced_by: &[u8],
        subject: &[u8],
        detail: &[u8],
        action: &[u8],
    ) -> ReportEntry {
        let mut e = ReportEntry::EMPTY;
        e.file_len = words::copy(&mut e.file, file);
        e.line = line;
        e.function_len = words::copy(&mut e.function, function);
        e.domain_len = words::copy(&mut e.domain, domain);
        e.kind_len = words::copy(&mut e.kind, kind);
        e.severity_len = words::copy(&mut e.severity, severity);
        e.verdict_len = words::copy(&mut e.verdict, verdict);
        e.enforced_by_len = words::copy(&mut e.enforced_by, enforced_by);
        e.subject_len = words::copy(&mut e.subject, subject);
        e.detail_len = words::copy(&mut e.detail, detail);
        e.action_len = words::copy(&mut e.action, action);
        e
    }

    pub fn severity_bytes(&self) -> &[u8] {
        &self.severity[..self.severity_len]
    }

    pub fn subject_bytes(&self) -> &[u8] {
        &self.subject[..self.subject_len]
    }

    pub fn verdict_bytes(&self) -> &[u8] {
        &self.verdict[..self.verdict_len]
    }
}
