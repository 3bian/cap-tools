// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Target ownership representation for hybrid CAP LISP escape classification (`ptr-tidy` parity, `RETRO-016`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OwnershipTarget {
    OwnUnique,
    BorrowedLease,
    SharedRc,
    RawQuarantined,
}
