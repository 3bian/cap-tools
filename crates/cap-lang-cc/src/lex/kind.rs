// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Character,
    End,
    Identifier,
    Keyword,
    Line,
    Number,
    Other,
    Placemarker,
    Punctuator,
    StringLiteral,
    TypedefName,
}
