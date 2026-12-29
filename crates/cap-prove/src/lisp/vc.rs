// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_kernel::check::MAX_HYPS;
use cap_kernel::expr::NO_EXPR;

use super::VcKind;

#[derive(Clone, Copy)]
pub struct Vc {
    pub name: [u8; 96],
    pub name_len: usize,
    pub kind: VcKind,
    pub hyps: [u16; MAX_HYPS],
    pub hyp_count: usize,
    pub goal: u16,
    pub unsafe_site: i16,
    pub trap_site: i16,
    pub use_loop_induct: bool,
}

impl Vc {
    pub fn empty() -> Vc {
        Vc {
            name: [0u8; 96],
            name_len: 0,
            kind: VcKind::Postcondition,
            hyps: [0u16; MAX_HYPS],
            hyp_count: 0,
            goal: NO_EXPR,
            unsafe_site: -1,
            trap_site: -1,
            use_loop_induct: false,
        }
    }

    pub fn name_slice(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}
