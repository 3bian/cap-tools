// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::parse::dialect::Dialect;

pub const TABLE: [(&[u8], Keyword, u8); 87] = [
    (b"_Alignas", Keyword::Alignas, 1),
    (b"_Alignof", Keyword::Alignof, 1),
    (b"_Atomic", Keyword::Atomic, 1),
    (b"_Bool", Keyword::Bool, 0),
    (b"_Complex", Keyword::Complex, 0),
    (b"_Generic", Keyword::Generic, 1),
    (b"_Nonnull", Keyword::CheriCast, 0),
    (b"_Noreturn", Keyword::Noreturn, 1),
    (b"_Null_unspecified", Keyword::CheriCast, 0),
    (b"_Nullable", Keyword::CheriCast, 0),
    (b"_Nullable_result", Keyword::CheriCast, 0),
    (b"_Static_assert", Keyword::StaticAssert, 1),
    (b"_Thread_local", Keyword::ThreadLocal, 1),
    (b"__alignof", Keyword::Alignof, 0),
    (b"__alignof__", Keyword::Alignof, 0),
    (b"__asm", Keyword::Asm, 0),
    (b"__asm__", Keyword::Asm, 0),
    (b"__attribute", Keyword::Attribute, 0),
    (b"__attribute__", Keyword::Attribute, 0),
    (b"__auto_type", Keyword::AutoType, 0),
    (b"__builtin_offsetof", Keyword::BuiltinOffsetof, 0),
    (
        b"__builtin_types_compatible_p",
        Keyword::BuiltinTypesCompatible,
        0,
    ),
    (b"__builtin_va_arg", Keyword::BuiltinVaArg, 0),
    (b"__capability", Keyword::CheriCast, 0),
    (b"__cheri_addr", Keyword::CheriCast, 0),
    (b"__cheri_fromcap", Keyword::CheriCast, 0),
    (b"__cheri_tocap", Keyword::CheriCast, 0),
    (b"__complex", Keyword::Complex, 0),
    (b"__complex__", Keyword::Complex, 0),
    (b"__const", Keyword::Const, 0),
    (b"__const__", Keyword::Const, 0),
    (b"__extension__", Keyword::Extension, 0),
    (b"__inline", Keyword::Inline, 0),
    (b"__inline__", Keyword::Inline, 0),
    (b"__int128", Keyword::Int128, 0),
    (b"__int128_t", Keyword::Int128T, 0),
    (b"__intcap", Keyword::Intcap, 0),
    (b"__intcap_t", Keyword::IntcapT, 0),
    (b"__label__", Keyword::Label, 0),
    (b"__restrict", Keyword::Restrict, 0),
    (b"__restrict__", Keyword::Restrict, 0),
    (b"__sealed_capability", Keyword::CheriCast, 0),
    (b"__signed", Keyword::Signed, 0),
    (b"__signed__", Keyword::Signed, 0),
    (b"__thread", Keyword::ThreadLocal, 0),
    (b"__typeof", Keyword::Typeof, 0),
    (b"__typeof__", Keyword::Typeof, 0),
    (b"__uint128_t", Keyword::Uint128T, 0),
    (b"__uintcap_t", Keyword::UintcapT, 0),
    (b"__volatile", Keyword::Volatile, 0),
    (b"__volatile__", Keyword::Volatile, 0),
    (b"asm", Keyword::Asm, 2),
    (b"auto", Keyword::Auto, 0),
    (b"break", Keyword::Break, 0),
    (b"case", Keyword::Case, 0),
    (b"char", Keyword::Char, 0),
    (b"const", Keyword::Const, 0),
    (b"continue", Keyword::Continue, 0),
    (b"default", Keyword::Default, 0),
    (b"do", Keyword::Do, 0),
    (b"double", Keyword::Double, 0),
    (b"else", Keyword::Else, 0),
    (b"enum", Keyword::Enum, 0),
    (b"extern", Keyword::Extern, 0),
    (b"float", Keyword::Float, 0),
    (b"for", Keyword::For, 0),
    (b"goto", Keyword::Goto, 0),
    (b"if", Keyword::If, 0),
    (b"inline", Keyword::Inline, 0),
    (b"int", Keyword::Int, 0),
    (b"long", Keyword::Long, 0),
    (b"register", Keyword::Register, 0),
    (b"restrict", Keyword::Restrict, 0),
    (b"return", Keyword::Return, 0),
    (b"short", Keyword::Short, 0),
    (b"signed", Keyword::Signed, 0),
    (b"sizeof", Keyword::Sizeof, 0),
    (b"static", Keyword::Static, 0),
    (b"struct", Keyword::Struct, 0),
    (b"switch", Keyword::Switch, 0),
    (b"typedef", Keyword::Typedef, 0),
    (b"typeof", Keyword::Typeof, 2),
    (b"union", Keyword::Union, 0),
    (b"unsigned", Keyword::Unsigned, 0),
    (b"void", Keyword::Void, 0),
    (b"volatile", Keyword::Volatile, 0),
    (b"while", Keyword::While, 0),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Keyword {
    Alignas,
    Alignof,
    Asm,
    Atomic,
    Attribute,
    Auto,
    AutoType,
    Bool,
    Break,
    BuiltinOffsetof,
    BuiltinTypesCompatible,
    BuiltinVaArg,
    Case,
    Char,
    Complex,
    Const,
    Continue,
    Default,
    Do,
    Double,
    Else,
    Enum,
    Extension,
    Extern,
    Float,
    For,
    Generic,
    Goto,
    If,
    Inline,
    Int,
    Int128,
    Int128T,
    Intcap,
    IntcapT,
    Uint128T,
    UintcapT,
    Label,
    Long,
    None,
    Noreturn,
    Register,
    Restrict,
    CheriCast,
    Return,
    Short,
    Signed,
    Sizeof,
    Static,
    StaticAssert,
    Struct,
    Switch,
    ThreadLocal,
    Typedef,
    Typeof,
    Union,
    Unsigned,
    Void,
    Volatile,
    While,
}

impl Keyword {
    pub fn find(text: &[u8], dialect: &Dialect) -> (Keyword, bool) {
        if text.len() < 2 {
            return (Keyword::None, false);
        }
        if dialect.cpp && text == b"alignas" {
            return (Keyword::Alignas, false);
        }
        let mut low = 0;
        let mut high = TABLE.len();
        while low < high {
            let middle = (low + high) / 2;
            let entry = TABLE[middle];
            if entry.0 == text {
                if entry.2 == 2 && !dialect.gnu && !(dialect.cpp && entry.1 == Keyword::Asm) {
                    return (Keyword::None, false);
                }
                if dialect.cpp && entry.1 == Keyword::Auto {
                    return (Keyword::AutoType, false);
                }
                return (entry.1, entry.2 == 1);
            }
            if entry.0 < text {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        (Keyword::None, false)
    }
}
