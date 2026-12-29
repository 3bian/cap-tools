// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KindCheck {
    None,
    Hardware,
    Software,
}

impl KindCheck {
    pub fn is_checked(self) -> bool {
        self != KindCheck::None
    }
}
