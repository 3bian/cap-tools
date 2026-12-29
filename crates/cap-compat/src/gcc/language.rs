// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Assembler,
    AssemblerCpp,
    C,
    Cxx,
    NoWholeArchive,
    Object,
    WholeArchive,
}
