// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::mmio_grant::MmioGrant;

pub struct BinaryVendorCompartment<'a> {
    pub name: &'a [u8],
    pub pre_link_elf_section: &'a [u8],
    pub post_link_elf_section: &'a [u8],
    pub expected_sbom_sha256: [u8; 32],
    pub allowed_exports: &'a [&'a [u8]],
    pub actual_exports: &'a [&'a [u8]],
    pub mmio_grants: &'a [MmioGrant<'a>],
}
