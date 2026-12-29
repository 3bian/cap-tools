// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_REFS_PER_NODE;
use super::NodeKind;
use super::SymName;

#[derive(Clone, Copy)]
pub struct ConeNode {
    pub name: SymName,
    pub kind: NodeKind,
    pub self_hash: [u8; 64],
    pub refs: [SymName; MAX_REFS_PER_NODE],
    pub ref_count: usize,
}

impl ConeNode {
    pub fn empty() -> ConeNode {
        ConeNode {
            name: SymName::empty(),
            kind: NodeKind::Def,
            self_hash: [b'0'; 64],
            refs: [SymName::empty(); MAX_REFS_PER_NODE],
            ref_count: 0,
        }
    }

    pub(super) fn add_ref(&mut self, sym: &[u8]) {
        if sym.is_empty() || sym == self.name.slice() || self.ref_count >= MAX_REFS_PER_NODE {
            return;
        }
        let mut i = 0;
        while i < self.ref_count {
            if self.refs[i].slice() == sym {
                return;
            }
            i += 1;
        }
        self.refs[self.ref_count] = SymName::from_slice(sym);
        self.ref_count += 1;
    }
}
