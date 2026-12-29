// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct UpgradeStats {
    pub functions_upgraded: u32,
    pub wrappers_stripped: u32,
    pub traps_erased: u32,
    pub vcs_proved: u32,
    pub vcs_unproved: u32,
}

impl UpgradeStats {
    pub fn new() -> UpgradeStats {
        UpgradeStats {
            functions_upgraded: 0,
            wrappers_stripped: 0,
            traps_erased: 0,
            vcs_proved: 0,
            vcs_unproved: 0,
        }
    }
}
