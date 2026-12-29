// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Structural re-entrancy stack-pinning violations directly over CAP LISP (`RETRO-017`, `RETRO-008`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PinningViolation {
    UncountedMember,
    UncountedCallArg,
    UncountedLocalVar,
    UncountedLambdaCapture,
    UnprotectedBorrowedView,
}
