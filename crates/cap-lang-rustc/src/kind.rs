// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Identifier,
    Keyword,
    Lifetime,
    Number,
    Float,
    Punctuation,
    Text,
    Character,
    End,
}
