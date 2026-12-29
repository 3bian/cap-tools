// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::value::{NONE, Store};

pub struct Resolved {
    pub forms: u32,
    pub project: u32,
    pub board: u32,
    pub firmware: u32,
    pub release: bool,
}

impl Resolved {
    pub fn body(store: &Store, form: u32) -> u32 {
        store.child(form, 2)
    }

    pub fn find(store: &Store, forms: u32, head: &[u8], name: &[u8]) -> u32 {
        let mut f = store.first(forms);
        while f != NONE {
            if store.head(f) == head && store.is(store.child(f, 1), name) {
                return f;
            }
            f = store.next(f);
        }
        NONE
    }

    pub fn name(store: &Store, form: u32) -> &[u8] {
        store.text(store.child(form, 1))
    }
}
