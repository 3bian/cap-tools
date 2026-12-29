// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SynthesizedPerms {
    pub permits_load: bool,
    pub permits_store: bool,
    pub permits_load_mutable: bool,
    pub permits_load_store_capabilities: bool,
}
