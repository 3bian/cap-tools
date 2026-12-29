// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Lowered C/C++ header metadata consumed to emit lifetime-checked Rust FFI signatures (`RETRO-007`, `RUSTC-005`).
pub struct FfiParamMeta<'a> {
    pub name: &'a [u8],
    pub elem_ty: &'a [u8],
    pub is_mut: bool,
    pub lifetimebound: bool,
    pub noescape: bool,
    pub has_count: bool,
}
