// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoanIssue {
    DanglingUse,
    UseAfterMove,
    ContainerInvalidated,
    UseAfterDestructor,
}
