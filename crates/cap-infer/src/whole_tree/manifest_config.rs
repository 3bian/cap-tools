// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::options::PATH;

pub struct ManifestConfig {
    pub manifest: [u8; PATH],
    pub manifest_length: usize,
    pub follow_shared_libs: bool,
    pub strict_cross_tu: bool,
    pub no_facts: bool,
    pub roots: [u8; 2048],
    pub roots_length: usize,
}

impl ManifestConfig {
    pub fn has_manifest(&self) -> bool {
        self.manifest_length > 0
    }

    pub fn manifest_slice(&self) -> &[u8] {
        &self.manifest[..self.manifest_length]
    }

    pub fn new() -> ManifestConfig {
        ManifestConfig {
            manifest: [0; PATH],
            manifest_length: 0,
            follow_shared_libs: false,
            strict_cross_tu: false,
            no_facts: false,
            roots: [0; 2048],
            roots_length: 0,
        }
    }
}
