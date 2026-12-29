// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Non-lexical last-use lease shortening and origin-inferred view diagnostics (`INF-009`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NllIssueKind {
    MutationWhileLeased,
    LocalViewEscape,
    OriginCeilingMismatch,
}
