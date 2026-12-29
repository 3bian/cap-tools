// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::text::ShortName;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ResKind {
    pub tag: ShortName,
}

impl ResKind {
    pub fn from(bytes: &[u8]) -> ResKind {
        ResKind {
            tag: match ShortName::from(bytes) {
                Some(s) => s,
                None => ShortName::new(),
            },
        }
    }

    pub fn is_unknown(&self) -> bool {
        self.tag.is_empty()
    }

    pub fn unknown() -> ResKind {
        ResKind {
            tag: ShortName::new(),
        }
    }
}
