// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Image {
    Executable,
    Pie,
    Raw,
    Relocatable,
    Shared,
}

impl Image {
    pub fn dynamic(self) -> bool {
        self == Image::Pie || self == Image::Shared
    }

    pub fn fixed(self) -> bool {
        self == Image::Executable || self == Image::Raw
    }
}
