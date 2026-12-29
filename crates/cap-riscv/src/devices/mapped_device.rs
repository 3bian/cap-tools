// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::protocol::message::Name;

use super::DeviceModel;

#[derive(Clone, Eq, PartialEq)]
pub struct MappedDevice {
    pub base: u64,
    pub channel: Name,
    pub interrupt: u32,
    pub model: DeviceModel,
    pub size: u64,
}

impl MappedDevice {
    pub const EMPTY: MappedDevice = MappedDevice {
        base: 0,
        channel: Name::EMPTY,
        interrupt: 0,
        model: DeviceModel::None,
        size: 0,
    };

    pub fn contains(&self, address: u64, length: u64) -> bool {
        address >= self.base && address.saturating_add(length) <= self.base + self.size
    }

    pub fn new(base: u64, channel: &[u8], interrupt: u32, model: DeviceModel) -> MappedDevice {
        let size = model.size();
        MappedDevice {
            base,
            channel: Name::new(channel),
            interrupt,
            model,
            size,
        }
    }

    pub fn overlaps(&self, base: u64, size: u64) -> bool {
        base < self.base + self.size && self.base < base + size
    }
}
