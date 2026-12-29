// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::IMPORT_NAME;

#[derive(Clone, Copy)]
pub struct Import {
    pub global: [u8; crate::shape::shape::NAME_BYTES],
    pub global_length: usize,
    pub target: [u8; IMPORT_NAME],
    pub target_length: usize,
    pub shared: bool,
    pub permissions: [u8; 5],
    pub permission_length: usize,
}
