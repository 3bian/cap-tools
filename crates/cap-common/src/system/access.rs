// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Both,
    Read,
    Temporary,
    Write,
    Executable,
}
