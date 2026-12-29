// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RepairRejectReason {
    DynamicTestsOnlyForbidden,
    UnderApproxClaimedSound,
    FailedLispCheck,
    FailedInferCheck,
    MissingKernelProof,
    NonZeroAxioms,
    IntroducesDoubleFree,
    IntroducesUaf,
    CrossFfiPanicUnwind,
}
