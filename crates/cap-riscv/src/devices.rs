// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod backends;
pub mod byte_queue;
pub mod clint;
pub mod descriptor_chain;
pub mod device_model;
pub mod gpio_block;
pub mod i2c_controller;
pub mod mapped_device;
pub mod platform;
pub mod plic;
pub mod revoker;
pub mod sd_card;
pub mod spi_controller;
pub mod stage;
pub mod test_device;
pub mod uart16550;
pub mod usb_device_controller;
pub mod usb_link_state;
pub mod virtio_block;
pub mod virtio_network;
pub mod virtio_transport;
pub mod virtqueue;
pub mod xhci_controller;

use crate::devices::byte_queue::ByteQueue;
pub use crate::devices::device_model::DeviceModel;
pub use crate::devices::mapped_device::MappedDevice;
use crate::protocol::message::Messages;
use crate::protocol::sizes::MESSAGE_LIMIT;
use crate::transport::Outbox;

pub fn bytes_into(messages: &Messages, slot: u16, name: &[u8], queue: &mut ByteQueue) -> bool {
    let (start, length) = match messages.find(slot, name) {
        Some(crate::protocol::message::Value::Bytes { start, length }) => (start, length),
        _ => return false,
    };
    let mut piece = [0u8; 4096];
    let mut offset = 0;
    while offset < length as usize {
        let count = messages.payload(slot, start, length, offset, &mut piece);
        if count == 0 {
            break;
        }
        if !queue.push(&piece[..count]) {
            return false;
        }
        offset += count;
    }
    true
}

pub fn hello(channel: &[u8], base: u64, kind: &[u8], outbox: &mut Outbox) -> u16 {
    let slot = outbox.send(crate::protocol::message::Stamp::Count(0), channel, b"hello");
    outbox.integer(slot, b"at", base);
    outbox.text(slot, b"model", kind);
    slot
}

pub fn queue_into(outbox: &mut Outbox, slot: u16, name: &[u8], queue: &mut ByteQueue) {
    let mut length = queue.len();
    if length > MESSAGE_LIMIT {
        length = MESSAGE_LIMIT;
    }
    let offset = outbox.messages.reserve_bytes(slot, name, length);
    let mut piece = [0u8; 4096];
    let mut done = 0;
    while done < length {
        let mut count = length - done;
        if count > piece.len() {
            count = piece.len();
        }
        let got = queue.take(&mut piece[..count]);
        if got == 0 {
            break;
        }
        outbox
            .messages
            .put_bytes(slot, offset + done, &piece[..got]);
        done += got;
    }
}
