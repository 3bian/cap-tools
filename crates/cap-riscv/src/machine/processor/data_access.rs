// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum DataAccess {
    Load,
    LoadStore,
    Store,
}

impl DataAccess {
    pub fn loads(&self) -> bool {
        match self {
            DataAccess::Load | DataAccess::LoadStore => true,
            DataAccess::Store => false,
        }
    }

    pub fn stores(&self) -> bool {
        match self {
            DataAccess::LoadStore | DataAccess::Store => true,
            DataAccess::Load => false,
        }
    }
}
