// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::board_device::BoardDevice;
use super::mmio_grant::MmioGrant;

#[derive(Clone, Copy)]
pub struct RtosGlobalState<'a> {
    pub board_devices: &'a [BoardDevice<'a>],
    pub mmio_grants: &'a [MmioGrant<'a>],
    pub malloc_quotas: &'a [u64],
    pub heap_size: u64,
    pub hazard_pointers_size: u64,
    pub thread_count: u64,
    pub allocator_epoch_size: u64,
}
