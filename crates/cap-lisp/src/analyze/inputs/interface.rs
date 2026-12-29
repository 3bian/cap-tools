// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::NAMES;
use super::Opened;
use super::PATH;

pub struct Interface {
    pub opened: Opened,
    pub(super) names: [u32; NAMES],
    pub(super) aliases: [u32; NAMES],
    pub(super) at_nodes: [u32; NAMES],
    pub(super) found: [bool; NAMES],
    pub(super) clash: [bool; NAMES],
    pub(super) count: usize,
    pub(super) pending: usize,
    pub(super) module: u32,
    pub(super) path: [u8; PATH],
    pub(super) path_length: usize,
    pub head: crate::shape::word::Word,
    pub original: u32,
}
