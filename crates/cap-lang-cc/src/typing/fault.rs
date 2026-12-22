// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Fault {
    pub code: &'static [u8],
    pub detail: &'static [u8],
}

impl Fault {
    pub fn new(code: &'static [u8], detail: &'static [u8]) -> Fault {
        Fault { code, detail }
    }

    pub fn window(e: cap_common::window::error::Error) -> Fault {
        Fault::new(e.code().as_bytes(), b"cannot read or write a window")
    }
}
