// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::IMPORT_NAME;

#[derive(Clone, Copy)]
pub struct Sealed {
    pub global: [u8; crate::shape::shape::NAME_BYTES],
    pub global_length: usize,
    pub compartment: [u8; IMPORT_NAME],
    pub compartment_length: usize,
    pub key: [u8; IMPORT_NAME],
    pub key_length: usize,
}
