// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::linker::NONE;
use super::label::Label;
use super::role::Role;

#[derive(Clone, Copy)]
pub struct Component {
    pub name: Label,
    pub library: bool,
    pub role: Role,
    pub object: u32,
    pub member: bool,
    pub code: u32,
    pub globals: u32,
    pub imports_at: u64,
    pub imports_size: u64,
    pub bss_offset: u64,
    pub export_section: u32,
    pub export_at: u64,
    pub export_size: u64,
    pub sealed_section: u32,
    pub sealed_at: u64,
    pub sealed_size: u64,
}

impl Component {
    pub(super) fn new(name: Label, library: bool, role: Role) -> Component {
        Component {
            name,
            library,
            role,
            object: NONE,
            member: false,
            code: NONE,
            globals: NONE,
            imports_at: 0,
            imports_size: 0,
            bss_offset: 0,
            export_section: NONE,
            export_at: 0,
            export_size: 0,
            sealed_section: NONE,
            sealed_at: 0,
            sealed_size: 0,
        }
    }
}
