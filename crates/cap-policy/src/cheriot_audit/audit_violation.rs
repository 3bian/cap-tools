// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AuditViolation {
    EmptyRelationFailClosed,
    UnauthorizedMmioOwner,
    QuotaExceedsHeap,
    InvalidHazardPointersSpan,
    InvalidAllocatorEpochSize,
    UnauthorizedSharedLibraryAccess,
    DisallowedExportSymbol,
    SealedObjectAbiDrift,
    ElfFactsDigestMismatch,
    RustFfiUnwindRisk,
    InvalidSynthesizedPermissions,
    InvalidSealingHeaderBits,
    NonZeroMallocKeyTrailingBytes,
    NetworkStackPolicyViolation,
    ProhibitedOptOrBinaryFlag,
    HardeningProfileMismatch,
    CapabilityProvenanceViolation,
    SuperoptMetadataWeakened,
    UnsafeBoundsElision,
    CheriotBudgetExceeded,
    SharedLibMutableGlobalOrSwitcher,
    BinaryVendorSbomViolation,
    InvalidRetrofitProfile,
}
