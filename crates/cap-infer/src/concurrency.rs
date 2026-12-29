// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Lockset data-race, AB-BA lock-order deadlock, ISR-vs-thread race, and
//! non-local unwind-bypass analysis over canonical CAP LISP `Nodes`
//! (`INF-014`, `INF-015`).

pub mod concurrency_analysis;
pub mod concurrency_issue;
pub mod concurrency_issue_kind;

use cap_common::lisp::span::Span;

pub use crate::concurrency::concurrency_analysis::ConcurrencyAnalysis;
pub use crate::concurrency::concurrency_issue::ConcurrencyIssue;
pub use crate::concurrency::concurrency_issue_kind::ConcurrencyIssueKind;
use crate::text::SHORT_NAME;
use crate::text::ShortName;

pub const MAX_ACCESSES: usize = 128;
pub const MAX_CONC_ISSUES: usize = 32;
pub const MAX_LOCKS: usize = 32;
pub const MAX_SHARED: usize = 64;

#[derive(Clone, Copy)]
struct SharedAccess {
    location: ShortName,
    function: ShortName,
    is_write: bool,
    locks_held: u32,
    irq_masked: bool,
    is_isr: bool,
    is_concurrent: bool,
    span: Span,
}

fn short_join_field(base: &ShortName, field: &[u8]) -> ShortName {
    let mut out = *base;
    if out.length < SHORT_NAME {
        out.bytes[out.length] = b'.';
        out.length += 1;
    }
    let rem = SHORT_NAME - out.length;
    let take = if field.len() < rem { field.len() } else { rem };
    out.bytes[out.length..out.length + take].copy_from_slice(&field[..take]);
    out.length += take;
    out
}

fn short_of(bytes: &[u8]) -> ShortName {
    let mut s = ShortName::new();
    let n = if bytes.len() > SHORT_NAME {
        SHORT_NAME
    } else {
        bytes.len()
    };
    s.bytes[..n].copy_from_slice(&bytes[..n]);
    s.length = n;
    s
}
