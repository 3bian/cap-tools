// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Bool,
    Signed,
    Unsigned,
    Char,
    Float,
    Unit,
    Never,
    Array,
    Slice,
    Tuple,
    Ptr,
    Cap,
    Own,
    Lease,
    Option,
    Fn,
    Interior,
    Uninit,
    Opaque,
    Vector,
    Sealed,
    Record,
    Union,
    Enum,
    Variant,
    Label,
}
