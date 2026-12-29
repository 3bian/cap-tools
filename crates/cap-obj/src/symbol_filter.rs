// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SymbolFilter {
    pub debug_syms: bool,
    pub defined_only: bool,
    pub dynamic: bool,
    pub extern_only: bool,
    pub numeric: bool,
    pub reverse: bool,
    pub size_sort: bool,
    pub special_syms: bool,
    pub undefined_only: bool,
    pub unsorted: bool,
}

impl SymbolFilter {
    pub fn new() -> SymbolFilter {
        SymbolFilter {
            debug_syms: false,
            defined_only: false,
            dynamic: false,
            extern_only: false,
            numeric: false,
            reverse: false,
            size_sort: false,
            special_syms: false,
            undefined_only: false,
            unsorted: false,
        }
    }
}
