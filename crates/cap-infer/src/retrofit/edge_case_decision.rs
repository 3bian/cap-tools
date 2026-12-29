// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Semantic edge-case decisions for `libwebp`/`spanify` LISP rewriting (`RETRO-016`, `INF-008`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EdgeCaseDecision {
    /// Keep `__single` external callback/comparator ABI (e.g. `qsort`) behind a boundary shim.
    PreserveSingleCallbackAbi,
    /// Reject cross-allocation incremental pointer forging (`libwebp` `DoRemap`); require explicit size field.
    RefactorToExplicitSizeField,
    /// Require checked non-negative conversion before indexing a slice with signed `int` (`url_canon_ip`).
    CastSignedIndexChecked,
    /// Lower valid non-dereferenced `&arr[len]` frontier to empty-tail `(subslice arr len len)`.
    LowerToEmptyTailSubspan,
    /// Index is provably in-bounds (`0 <= idx < len`).
    InBoundsElement,
    /// Index is provably out-of-bounds (`idx < 0` or `idx > len`, or dereferencing `idx == len`).
    RejectOutOfBounds,
}
