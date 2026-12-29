// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::ExitStatus;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Progress {
    Finished(ExitStatus),
    Running,
    Blocked,
    WaitUntil(u64),
    Waiting,
}
