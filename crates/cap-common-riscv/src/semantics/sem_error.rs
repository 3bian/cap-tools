// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SemError {
    UnexpectedEof,
    ExpectedChar(u8),
    UnexpectedForm,
    MissingSection,
    UnknownSection,
    UnknownOperator,
    UnknownKeyword,
    UnknownSymbol,
    NameTooLong,
    InvalidInteger,
    UnterminatedString,
    TooManyRules,
    TooManyNodes,
    TooManyOperands,
    TooManyArgs,
    TooManyLocals,
    BadLetBinding,
    BadArity,
    DepthExceeded,
}

impl SemError {
    pub fn message(self) -> &'static [u8] {
        match self {
            SemError::UnexpectedEof => b"unexpected end of semantics table",
            SemError::ExpectedChar(_) => b"unexpected character in semantics table",
            SemError::UnexpectedForm => b"expected (semantics ...) or (sem ...)",
            SemError::MissingSection => b"(sem ...) appeared before any (semantics ...) header",
            SemError::UnknownSection => b"unknown semantics section name",
            SemError::UnknownOperator => b"unknown semantics operator",
            SemError::UnknownKeyword => b"unknown semantics keyword",
            SemError::UnknownSymbol => b"unknown symbol in semantics expression",
            SemError::NameTooLong => b"name exceeds MAX_NAME bytes",
            SemError::InvalidInteger => b"invalid integer literal",
            SemError::UnterminatedString => b"unterminated string literal",
            SemError::TooManyRules => b"too many rules in semantics table",
            SemError::TooManyNodes => b"too many AST nodes in semantics table",
            SemError::TooManyOperands => b"too many operands in (sem ...) rule",
            SemError::TooManyArgs => b"too many arguments in expression",
            SemError::TooManyLocals => b"too many nested let bindings",
            SemError::BadLetBinding => b"malformed let binding vector",
            SemError::BadArity => b"wrong number of arguments in special form",
            SemError::DepthExceeded => b"expression nesting depth exceeded",
        }
    }
}
