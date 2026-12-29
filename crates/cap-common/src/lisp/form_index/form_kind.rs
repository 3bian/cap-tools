// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FormKind {
    Defn,
    Declare,
    Define,
    Def,
    Struct,
    Record,
    Union,
    Enum,
    Variant,
    Deftype,
    Extern,
    Ns,
    Defmacro,
    Defalias,
    DeclareType,
    CombineRule,
    Function,
    Label,
    AsmSection,
    MmioImport,
    Other,
}

impl FormKind {
    pub fn from_head(head: &[u8]) -> Option<FormKind> {
        if head == b"defn" {
            Some(FormKind::Defn)
        } else if head == b"declare" {
            Some(FormKind::Declare)
        } else if head == b"define" {
            Some(FormKind::Define)
        } else if head == b"def" || head == b"def-const" || head == b"def-extern" {
            Some(FormKind::Def)
        } else if head == b"struct" {
            Some(FormKind::Struct)
        } else if head == b"record" {
            Some(FormKind::Record)
        } else if head == b"union" {
            Some(FormKind::Union)
        } else if head == b"enum" {
            Some(FormKind::Enum)
        } else if head == b"variant" {
            Some(FormKind::Variant)
        } else if head == b"deftype" {
            Some(FormKind::Deftype)
        } else if head == b"extern" {
            Some(FormKind::Extern)
        } else if head == b"ns" {
            Some(FormKind::Ns)
        } else if head == b"defmacro" || head == b"defmacro-rules" {
            Some(FormKind::Defmacro)
        } else if head == b"defalias" {
            Some(FormKind::Defalias)
        } else if head == b"declare-record" || head == b"declare-type" {
            Some(FormKind::DeclareType)
        } else if head == b"combine-rule" {
            Some(FormKind::CombineRule)
        } else if head == b"function" {
            Some(FormKind::Function)
        } else if head == b"label" {
            Some(FormKind::Label)
        } else if head == b"asm-section" {
            Some(FormKind::AsmSection)
        } else if head == b"mmio-import" {
            Some(FormKind::MmioImport)
        } else if head == b"concept"
            || head == b"trait"
            || head == b"vtable"
            || head == b"rtti-info"
            || head == b"template"
            || head == b"theorem"
            || head == b"lemma"
            || head == b"proof"
            || head == b"spec"
        {
            Some(FormKind::Other)
        } else {
            None
        }
    }

    pub fn from_u8(v: u8) -> FormKind {
        match v {
            0 => FormKind::Defn,
            1 => FormKind::Declare,
            2 => FormKind::Define,
            3 => FormKind::Def,
            4 => FormKind::Struct,
            5 => FormKind::Record,
            6 => FormKind::Union,
            7 => FormKind::Enum,
            8 => FormKind::Variant,
            9 => FormKind::Deftype,
            10 => FormKind::Extern,
            11 => FormKind::Ns,
            12 => FormKind::Defmacro,
            13 => FormKind::Defalias,
            14 => FormKind::DeclareType,
            15 => FormKind::CombineRule,
            16 => FormKind::Function,
            17 => FormKind::Label,
            18 => FormKind::AsmSection,
            19 => FormKind::MmioImport,
            _ => FormKind::Other,
        }
    }

    pub fn is_forward_decl(self) -> bool {
        self == FormKind::Declare || self == FormKind::DeclareType || self == FormKind::Extern
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            FormKind::Defn => b"defn",
            FormKind::Declare => b"declare",
            FormKind::Define => b"define",
            FormKind::Def => b"def",
            FormKind::Struct => b"struct",
            FormKind::Record => b"record",
            FormKind::Union => b"union",
            FormKind::Enum => b"enum",
            FormKind::Variant => b"variant",
            FormKind::Deftype => b"deftype",
            FormKind::Extern => b"extern",
            FormKind::Ns => b"ns",
            FormKind::Defmacro => b"defmacro",
            FormKind::Defalias => b"defalias",
            FormKind::DeclareType => b"declare-type",
            FormKind::CombineRule => b"combine-rule",
            FormKind::Function => b"function",
            FormKind::Label => b"label",
            FormKind::AsmSection => b"asm-section",
            FormKind::MmioImport => b"mmio-import",
            FormKind::Other => b"other",
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            FormKind::Defn => 0,
            FormKind::Declare => 1,
            FormKind::Define => 2,
            FormKind::Def => 3,
            FormKind::Struct => 4,
            FormKind::Record => 5,
            FormKind::Union => 6,
            FormKind::Enum => 7,
            FormKind::Variant => 8,
            FormKind::Deftype => 9,
            FormKind::Extern => 10,
            FormKind::Ns => 11,
            FormKind::Defmacro => 12,
            FormKind::Defalias => 13,
            FormKind::DeclareType => 14,
            FormKind::CombineRule => 15,
            FormKind::Function => 16,
            FormKind::Label => 17,
            FormKind::AsmSection => 18,
            FormKind::MmioImport => 19,
            FormKind::Other => 20,
        }
    }
}
