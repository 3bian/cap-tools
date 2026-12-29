// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::tys::Ty;

use super::item::Item;

#[derive(Clone, Copy)]
pub struct Entry {
    pub item: Item,
    pub ty: Ty,
    pub extra: u32,
}
