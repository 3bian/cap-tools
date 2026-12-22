// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    CMacro,
    Edit,
    Include,
    Inline,
    LispMacro,
    Lowered,
    Rule,
    RustMacro,
    Span,
    Synthetic,
    Template,
}

impl Source {
    pub fn name(self) -> &'static [u8] {
        match self {
            Source::CMacro => b"c-macro",
            Source::Edit => b"edit",
            Source::Include => b"include",
            Source::Inline => b"inline",
            Source::LispMacro => b"lisp-macro",
            Source::Lowered => b"lowered",
            Source::Rule => b"rule",
            Source::RustMacro => b"rust-macro",
            Source::Span => b"file-span",
            Source::Synthetic => b"synthetic",
            Source::Template => b"template",
        }
    }

    pub fn ends(self) -> bool {
        self == Source::Span || self == Source::Synthetic
    }
}
