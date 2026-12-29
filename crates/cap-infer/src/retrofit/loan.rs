// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct Loan {
    pub owner: u8,
    pub active: bool,
    pub maybe_invalidated: bool,
    pub definitely_dead: bool,
    pub moved: bool,
    pub container_mutated: bool,
    pub destroyed: bool,
    pub opaque_external: bool,
}

impl Loan {
    pub fn new(owner: u8) -> Loan {
        Loan {
            owner,
            active: true,
            maybe_invalidated: false,
            definitely_dead: false,
            moved: false,
            container_mutated: false,
            destroyed: false,
            opaque_external: false,
        }
    }
}
