// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::devices::virtqueue::Virtqueue;

pub const QUEUES: usize = 4;
pub const CONFIGURATION_BYTES: usize = 64;

const CONFIGURATION: u64 = 0x100;
const DEVICE_FEATURES: u64 = 0x010;
const DEVICE_FEATURES_SELECT: u64 = 0x014;
const DEVICE_ID: u64 = 0x008;
const DRIVER_FEATURES: u64 = 0x020;
const DRIVER_FEATURES_SELECT: u64 = 0x024;
const FEATURES_OK: u32 = 8;
const INTERRUPT_ACKNOWLEDGE: u64 = 0x064;
const INTERRUPT_STATUS: u64 = 0x060;
const MAGIC: u32 = 0x7472_6976;
const MAGIC_VALUE: u64 = 0x000;
const QUEUE_DESCRIPTOR_HIGH: u64 = 0x084;
const QUEUE_DESCRIPTOR_LOW: u64 = 0x080;
const QUEUE_DEVICE_HIGH: u64 = 0x0a4;
const QUEUE_DEVICE_LOW: u64 = 0x0a0;
const QUEUE_DRIVER_HIGH: u64 = 0x094;
const QUEUE_DRIVER_LOW: u64 = 0x090;
const QUEUE_NOTIFY: u64 = 0x050;
const QUEUE_NUMBER: u64 = 0x038;
const QUEUE_NUMBER_MAXIMUM: u64 = 0x034;
const QUEUE_READY: u64 = 0x044;
const QUEUE_SELECT: u64 = 0x030;
const QUEUE_SIZE: u32 = 256;
const SHARED_MEMORY_BASE_HIGH: u64 = 0x0bc;
const SHARED_MEMORY_BASE_LOW: u64 = 0x0b8;
const SHARED_MEMORY_LENGTH_HIGH: u64 = 0x0b4;
const SHARED_MEMORY_LENGTH_LOW: u64 = 0x0b0;
const STATUS: u64 = 0x070;
const USED_BUFFER: u32 = 1;
const VENDOR: u32 = 0x0065_7672;
const VENDOR_ID: u64 = 0x00c;
const VERSION: u32 = 2;
const VERSION_REGISTER: u64 = 0x004;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct VirtioTransport {
    configuration: [u8; CONFIGURATION_BYTES],
    configuration_length: usize,
    device_features: u64,
    device_features_select: u32,
    device_id: u32,
    driver_features: u64,
    driver_features_select: u32,
    interrupt_status: u32,
    notified: u32,
    queue_select: u32,
    queues: [Virtqueue; QUEUES],
    queue_count: usize,
    reset: bool,
    status: u32,
}

impl VirtioTransport {
    pub fn interrupt_pending(&self) -> bool {
        self.interrupt_status != 0
    }

    pub fn new(
        device_id: u32,
        device_features: u64,
        queue_count: usize,
        configuration: &[u8],
    ) -> VirtioTransport {
        let mut transport = VirtioTransport {
            configuration: [0; CONFIGURATION_BYTES],
            configuration_length: 0,
            device_features,
            device_features_select: 0,
            device_id,
            driver_features: 0,
            driver_features_select: 0,
            interrupt_status: 0,
            notified: 0,
            queue_select: 0,
            queues: [Virtqueue::EMPTY; QUEUES],
            queue_count: if queue_count > QUEUES {
                QUEUES
            } else {
                queue_count
            },
            reset: false,
            status: 0,
        };
        while transport.configuration_length < configuration.len()
            && transport.configuration_length < CONFIGURATION_BYTES
        {
            transport.configuration[transport.configuration_length] =
                configuration[transport.configuration_length];
            transport.configuration_length += 1;
        }
        transport
    }

    pub fn queue(&mut self, index: u16) -> Option<&mut Virtqueue> {
        if (index as usize) < self.queue_count {
            Some(&mut self.queues[index as usize])
        } else {
            None
        }
    }

    pub fn raise_used(&mut self) {
        self.interrupt_status |= USED_BUFFER;
    }

    pub fn read(&mut self, offset: u64, length: u64) -> u64 {
        if offset >= CONFIGURATION {
            let start = (offset - CONFIGURATION) as usize;
            let mut value = 0u64;
            let mut index = 0;
            while index < length as usize {
                if start + index < self.configuration_length {
                    value |= (self.configuration[start + index] as u64) << (8 * index);
                }
                index += 1;
            }
            return value;
        }
        let selected = self.queue_select as usize;
        let has_selected = selected < self.queue_count;
        let value = match offset {
            DEVICE_FEATURES => match self.device_features_select {
                0 => self.device_features as u32,
                1 => (self.device_features >> 32) as u32,
                _ => 0,
            },
            DEVICE_ID => self.device_id,
            INTERRUPT_STATUS => self.interrupt_status,
            MAGIC_VALUE => MAGIC,
            QUEUE_NUMBER_MAXIMUM => {
                if has_selected {
                    QUEUE_SIZE
                } else {
                    0
                }
            }
            QUEUE_READY => {
                if has_selected && self.queues[selected].ready {
                    1
                } else {
                    0
                }
            }
            SHARED_MEMORY_BASE_HIGH
            | SHARED_MEMORY_BASE_LOW
            | SHARED_MEMORY_LENGTH_HIGH
            | SHARED_MEMORY_LENGTH_LOW => u32::MAX,
            STATUS => self.status,
            VENDOR_ID => VENDOR,
            VERSION_REGISTER => VERSION,
            _ => 0,
        };
        value as u64
    }

    pub fn take_notified(&mut self, index: u16) -> bool {
        if index >= 32 {
            return false;
        }
        let bit = 1u32 << index;
        let was = self.notified & bit != 0;
        self.notified &= !bit;
        was
    }

    pub fn take_reset(&mut self) -> bool {
        let was = self.reset;
        self.reset = false;
        was
    }

    pub fn write(&mut self, offset: u64, _length: u64, value: u64) {
        let value = value as u32;
        let selected = self.queue_select as usize;
        let has_selected = selected < self.queue_count;
        match offset {
            DEVICE_FEATURES_SELECT => self.device_features_select = value,
            DRIVER_FEATURES => match self.driver_features_select {
                0 => self.driver_features = (self.driver_features & !0xffff_ffff) | value as u64,
                1 => {
                    self.driver_features =
                        (self.driver_features & 0xffff_ffff) | ((value as u64) << 32)
                }
                _ => {}
            },
            DRIVER_FEATURES_SELECT => self.driver_features_select = value,
            INTERRUPT_ACKNOWLEDGE => self.interrupt_status &= !value,
            QUEUE_DESCRIPTOR_HIGH if has_selected => {
                set_half(&mut self.queues[selected].descriptor_area, true, value)
            }
            QUEUE_DESCRIPTOR_LOW if has_selected => {
                set_half(&mut self.queues[selected].descriptor_area, false, value)
            }
            QUEUE_DEVICE_HIGH if has_selected => {
                set_half(&mut self.queues[selected].device_area, true, value)
            }
            QUEUE_DEVICE_LOW if has_selected => {
                set_half(&mut self.queues[selected].device_area, false, value)
            }
            QUEUE_DRIVER_HIGH if has_selected => {
                set_half(&mut self.queues[selected].driver_area, true, value)
            }
            QUEUE_DRIVER_LOW if has_selected => {
                set_half(&mut self.queues[selected].driver_area, false, value)
            }
            QUEUE_NOTIFY => {
                if (value as usize) < self.queue_count {
                    self.notified |= 1 << value;
                }
            }
            QUEUE_NUMBER if has_selected => {
                self.queues[selected].size = if value < QUEUE_SIZE {
                    value
                } else {
                    QUEUE_SIZE
                };
            }
            QUEUE_READY if has_selected => self.queues[selected].ready = value & 1 != 0,
            QUEUE_SELECT => self.queue_select = value,
            STATUS => {
                if value == 0 {
                    let configuration = self.configuration;
                    let length = self.configuration_length;
                    *self = VirtioTransport::new(
                        self.device_id,
                        self.device_features,
                        self.queue_count,
                        &configuration[..length],
                    );
                    self.reset = true;
                } else if value & FEATURES_OK != 0
                    && self.driver_features & !self.device_features != 0
                {
                    self.status = value & !FEATURES_OK;
                } else {
                    self.status = value;
                }
            }
            _ => {}
        }
    }
}

fn set_half(target: &mut u64, high: bool, value: u32) {
    *target = if high {
        (*target & 0xffff_ffff) | ((value as u64) << 32)
    } else {
        (*target & !0xffff_ffff) | value as u64
    };
}
