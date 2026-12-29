// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::UsbTransferStage;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct UsbTransfer {
    pub cancelled: bool,
    pub endpoint: u8,
    pub errors: u8,
    pub filled: usize,
    pub inward: bool,
    pub length: usize,
    pub packets: u32,
    pub sent: usize,
    pub sequence: Option<u32>,
    pub setup: Option<[u8; 8]>,
    pub stage: UsbTransferStage,
    pub start_frame: u32,
    pub toggle: u8,
}
