// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Name,
    Names,
    Attrs,
    Params,
    Type,
    Expr,
    Body,
    Fields,
    Members,
    Cases,
    Alternatives,
    MacroParams,
    Template,
    Clauses,
    Asm,
    Text,
    Integer,
}

impl Part {
    pub fn parse(text: &[u8]) -> Option<Part> {
        match text {
            b"name" => Some(Part::Name),
            b"names" => Some(Part::Names),
            b"attrs" => Some(Part::Attrs),
            b"params" => Some(Part::Params),
            b"type" => Some(Part::Type),
            b"expr" => Some(Part::Expr),
            b"body" => Some(Part::Body),
            b"fields" => Some(Part::Fields),
            b"members" => Some(Part::Members),
            b"cases" => Some(Part::Cases),
            b"alternatives" => Some(Part::Alternatives),
            b"macro-params" => Some(Part::MacroParams),
            b"template" => Some(Part::Template),
            b"clauses" => Some(Part::Clauses),
            b"asm" => Some(Part::Asm),
            b"text" => Some(Part::Text),
            b"integer" => Some(Part::Integer),
            _ => None,
        }
    }

    pub fn rest(self) -> bool {
        match self {
            Part::Body | Part::Clauses | Part::Asm => true,
            _ => false,
        }
    }

    pub fn describe(self) -> &'static [u8] {
        match self {
            Part::Name => b"a name",
            Part::Names => b"a vector of names",
            Part::Attrs => b"an attribute map",
            Part::Params => b"a parameter vector [name type, ...]",
            Part::Type => b"a type",
            Part::Expr => b"an expression",
            Part::Body => b"expressions",
            Part::Fields => b"a field vector [name type {attrs}, ...]",
            Part::Members => b"a member vector [name type, ...]",
            Part::Cases => b"a case vector [name value, ...]",
            Part::Alternatives => b"an alternative vector [name [field type, ...], ...]",
            Part::MacroParams => b"a macro parameter vector",
            Part::Template => b"a template",
            Part::Clauses => b"(requirement forms...) clauses",
            Part::Asm => b"assembly forms",
            Part::Text => b"a string",
            Part::Integer => b"an integer",
        }
    }
}
