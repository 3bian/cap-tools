// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    Erased,
    Hardware,
    Software,
}

impl Checked {
    pub fn name(self) -> &'static [u8] {
        match self {
            Checked::Erased => b"erased",
            Checked::Hardware => b"hardware",
            Checked::Software => b"software",
        }
    }
}
