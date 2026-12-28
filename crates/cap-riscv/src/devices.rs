// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod backends;
pub mod byte_queue;
pub mod clint;
pub mod descriptor_chain;
pub mod gpio_block;
pub mod i2c_controller;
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
use crate::devices::clint::Clint;
use crate::devices::gpio_block::GpioBlock;
use crate::devices::i2c_controller::I2cController;
use crate::devices::plic::Plic;
use crate::devices::revoker::Revoker;
use crate::devices::spi_controller::SpiController;
use crate::devices::test_device::TestDevice;
use crate::devices::uart16550::Uart16550;
use crate::devices::usb_device_controller::UsbDeviceController;
use crate::devices::virtio_block::VirtioBlock;
use crate::devices::virtio_network::VirtioNetwork;
use crate::devices::xhci_controller::XhciController;
use crate::machine::memory::Memory;
use crate::protocol::message::Messages;
use crate::protocol::message::Name;
use crate::protocol::sizes::MESSAGE_LIMIT;
use crate::transport::Outbox;

#[derive(Clone, Eq, PartialEq)]
pub enum DeviceModel {
    None,
    Clint(Clint),
    GpioBlock(GpioBlock),
    I2cController(I2cController),
    Plic(Plic),
    Revoker(Revoker),
    SpiController(SpiController),
    TestDevice(TestDevice),
    Uart16550(Uart16550),
    UsbDeviceController(UsbDeviceController),
    VirtioBlock(VirtioBlock),
    VirtioNetwork(VirtioNetwork),
    XhciController(XhciController),
}

impl DeviceModel {
    pub fn deadline(&self) -> Option<u64> {
        match self {
            DeviceModel::Clint(device) => device.deadline(),
            DeviceModel::GpioBlock(device) => device.deadline(),
            DeviceModel::I2cController(device) => device.deadline(),
            DeviceModel::Plic(device) => device.deadline(),
            DeviceModel::Revoker(device) => device.deadline(),
            DeviceModel::SpiController(device) => device.deadline(),
            DeviceModel::TestDevice(device) => device.deadline(),
            DeviceModel::Uart16550(device) => device.deadline(),
            DeviceModel::UsbDeviceController(device) => device.deadline(),
            DeviceModel::VirtioBlock(device) => device.deadline(),
            DeviceModel::VirtioNetwork(device) => device.deadline(),
            DeviceModel::XhciController(device) => device.deadline(),
            DeviceModel::None => None,
        }
    }
    pub fn drain(&mut self, channel: &[u8], cycle: u64, outbox: &mut Outbox) -> bool {
        match self {
            DeviceModel::Clint(device) => device.drain(channel, cycle, outbox),
            DeviceModel::GpioBlock(device) => device.drain(channel, cycle, outbox),
            DeviceModel::I2cController(device) => device.drain(channel, cycle, outbox),
            DeviceModel::Plic(device) => device.drain(channel, cycle, outbox),
            DeviceModel::Revoker(device) => device.drain(channel, cycle, outbox),
            DeviceModel::SpiController(device) => device.drain(channel, cycle, outbox),
            DeviceModel::TestDevice(device) => device.drain(channel, cycle, outbox),
            DeviceModel::Uart16550(device) => device.drain(channel, cycle, outbox),
            DeviceModel::UsbDeviceController(device) => device.drain(channel, cycle, outbox),
            DeviceModel::VirtioBlock(device) => device.drain(channel, cycle, outbox),
            DeviceModel::VirtioNetwork(device) => device.drain(channel, cycle, outbox),
            DeviceModel::XhciController(device) => device.drain(channel, cycle, outbox),
            DeviceModel::None => true,
        }
    }
    pub fn give_up(&mut self) {
        match self {
            DeviceModel::Clint(device) => device.give_up(),
            DeviceModel::GpioBlock(device) => device.give_up(),
            DeviceModel::I2cController(device) => device.give_up(),
            DeviceModel::Plic(device) => device.give_up(),
            DeviceModel::Revoker(device) => device.give_up(),
            DeviceModel::SpiController(device) => device.give_up(),
            DeviceModel::TestDevice(device) => device.give_up(),
            DeviceModel::Uart16550(device) => device.give_up(),
            DeviceModel::UsbDeviceController(device) => device.give_up(),
            DeviceModel::VirtioBlock(device) => device.give_up(),
            DeviceModel::VirtioNetwork(device) => device.give_up(),
            DeviceModel::XhciController(device) => device.give_up(),
            DeviceModel::None => {}
        }
    }
    pub fn hello_count(&self) -> usize {
        match self {
            DeviceModel::Clint(device) => device.hello_count(),
            DeviceModel::GpioBlock(device) => device.hello_count(),
            DeviceModel::I2cController(device) => device.hello_count(),
            DeviceModel::Plic(device) => device.hello_count(),
            DeviceModel::Revoker(device) => device.hello_count(),
            DeviceModel::SpiController(device) => device.hello_count(),
            DeviceModel::TestDevice(device) => device.hello_count(),
            DeviceModel::Uart16550(device) => device.hello_count(),
            DeviceModel::UsbDeviceController(device) => device.hello_count(),
            DeviceModel::VirtioBlock(device) => device.hello_count(),
            DeviceModel::VirtioNetwork(device) => device.hello_count(),
            DeviceModel::XhciController(device) => device.hello_count(),
            DeviceModel::None => 0,
        }
    }
    pub fn hello(
        &self,
        part: usize,
        channel: &[u8],
        base: u64,
        interrupt: u32,
        outbox: &mut Outbox,
    ) {
        match self {
            DeviceModel::Clint(device) => device.hello(part, channel, base, interrupt, outbox),
            DeviceModel::GpioBlock(device) => device.hello(part, channel, base, interrupt, outbox),
            DeviceModel::I2cController(device) => {
                device.hello(part, channel, base, interrupt, outbox)
            }
            DeviceModel::Plic(device) => device.hello(part, channel, base, interrupt, outbox),
            DeviceModel::Revoker(device) => device.hello(part, channel, base, interrupt, outbox),
            DeviceModel::SpiController(device) => {
                device.hello(part, channel, base, interrupt, outbox)
            }
            DeviceModel::TestDevice(device) => device.hello(part, channel, base, interrupt, outbox),
            DeviceModel::Uart16550(device) => device.hello(part, channel, base, interrupt, outbox),
            DeviceModel::UsbDeviceController(device) => {
                device.hello(part, channel, base, interrupt, outbox)
            }
            DeviceModel::VirtioBlock(device) => {
                device.hello(part, channel, base, interrupt, outbox)
            }
            DeviceModel::VirtioNetwork(device) => {
                device.hello(part, channel, base, interrupt, outbox)
            }
            DeviceModel::XhciController(device) => {
                device.hello(part, channel, base, interrupt, outbox)
            }
            DeviceModel::None => {}
        }
    }
    pub fn interrupt_pending(&self) -> bool {
        match self {
            DeviceModel::Clint(device) => device.interrupt_pending(),
            DeviceModel::GpioBlock(device) => device.interrupt_pending(),
            DeviceModel::I2cController(device) => device.interrupt_pending(),
            DeviceModel::Plic(device) => device.interrupt_pending(),
            DeviceModel::Revoker(device) => device.interrupt_pending(),
            DeviceModel::SpiController(device) => device.interrupt_pending(),
            DeviceModel::TestDevice(device) => device.interrupt_pending(),
            DeviceModel::Uart16550(device) => device.interrupt_pending(),
            DeviceModel::UsbDeviceController(device) => device.interrupt_pending(),
            DeviceModel::VirtioBlock(device) => device.interrupt_pending(),
            DeviceModel::VirtioNetwork(device) => device.interrupt_pending(),
            DeviceModel::XhciController(device) => device.interrupt_pending(),
            DeviceModel::None => false,
        }
    }
    pub fn kind(&self) -> &'static [u8] {
        match self {
            DeviceModel::Clint(_) => Clint::KIND,
            DeviceModel::GpioBlock(_) => GpioBlock::KIND,
            DeviceModel::I2cController(_) => I2cController::KIND,
            DeviceModel::Plic(_) => Plic::KIND,
            DeviceModel::Revoker(_) => Revoker::KIND,
            DeviceModel::SpiController(_) => SpiController::KIND,
            DeviceModel::TestDevice(_) => TestDevice::KIND,
            DeviceModel::Uart16550(_) => Uart16550::KIND,
            DeviceModel::UsbDeviceController(_) => UsbDeviceController::KIND,
            DeviceModel::VirtioBlock(_) => VirtioBlock::KIND,
            DeviceModel::VirtioNetwork(_) => VirtioNetwork::KIND,
            DeviceModel::XhciController(_) => XhciController::KIND,
            DeviceModel::None => b"",
        }
    }
    pub fn next_event(&self) -> Option<u64> {
        match self {
            DeviceModel::Clint(device) => device.next_event(),
            DeviceModel::GpioBlock(device) => device.next_event(),
            DeviceModel::I2cController(device) => device.next_event(),
            DeviceModel::Plic(device) => device.next_event(),
            DeviceModel::Revoker(device) => device.next_event(),
            DeviceModel::SpiController(device) => device.next_event(),
            DeviceModel::TestDevice(device) => device.next_event(),
            DeviceModel::Uart16550(device) => device.next_event(),
            DeviceModel::UsbDeviceController(device) => device.next_event(),
            DeviceModel::VirtioBlock(device) => device.next_event(),
            DeviceModel::VirtioNetwork(device) => device.next_event(),
            DeviceModel::XhciController(device) => device.next_event(),
            DeviceModel::None => None,
        }
    }
    pub fn read(&mut self, offset: u64, length: u64) -> u64 {
        match self {
            DeviceModel::Clint(device) => device.read(offset, length),
            DeviceModel::GpioBlock(device) => device.read(offset, length),
            DeviceModel::I2cController(device) => device.read(offset, length),
            DeviceModel::Plic(device) => device.read(offset, length),
            DeviceModel::Revoker(device) => device.read(offset, length),
            DeviceModel::SpiController(device) => device.read(offset, length),
            DeviceModel::TestDevice(device) => device.read(offset, length),
            DeviceModel::Uart16550(device) => device.read(offset, length),
            DeviceModel::UsbDeviceController(device) => device.read(offset, length),
            DeviceModel::VirtioBlock(device) => device.read(offset, length),
            DeviceModel::VirtioNetwork(device) => device.read(offset, length),
            DeviceModel::XhciController(device) => device.read(offset, length),
            DeviceModel::None => 0,
        }
    }
    pub fn receive(&mut self, messages: &Messages, slot: u16) {
        match self {
            DeviceModel::Clint(device) => device.receive(messages, slot),
            DeviceModel::GpioBlock(device) => device.receive(messages, slot),
            DeviceModel::I2cController(device) => device.receive(messages, slot),
            DeviceModel::Plic(device) => device.receive(messages, slot),
            DeviceModel::Revoker(device) => device.receive(messages, slot),
            DeviceModel::SpiController(device) => device.receive(messages, slot),
            DeviceModel::TestDevice(device) => device.receive(messages, slot),
            DeviceModel::Uart16550(device) => device.receive(messages, slot),
            DeviceModel::UsbDeviceController(device) => device.receive(messages, slot),
            DeviceModel::VirtioBlock(device) => device.receive(messages, slot),
            DeviceModel::VirtioNetwork(device) => device.receive(messages, slot),
            DeviceModel::XhciController(device) => device.receive(messages, slot),
            DeviceModel::None => {}
        }
    }
    pub fn release(&mut self) {
        match self {
            DeviceModel::Clint(device) => device.release(),
            DeviceModel::GpioBlock(device) => device.release(),
            DeviceModel::I2cController(device) => device.release(),
            DeviceModel::Plic(device) => device.release(),
            DeviceModel::Revoker(device) => device.release(),
            DeviceModel::SpiController(device) => device.release(),
            DeviceModel::TestDevice(device) => device.release(),
            DeviceModel::Uart16550(device) => device.release(),
            DeviceModel::UsbDeviceController(device) => device.release(),
            DeviceModel::VirtioBlock(device) => device.release(),
            DeviceModel::VirtioNetwork(device) => device.release(),
            DeviceModel::XhciController(device) => device.release(),
            DeviceModel::None => {}
        }
    }
    pub fn serve(&mut self, memory: &mut Memory, cycle: u64) {
        match self {
            DeviceModel::Clint(device) => device.serve(memory, cycle),
            DeviceModel::GpioBlock(device) => device.serve(memory, cycle),
            DeviceModel::I2cController(device) => device.serve(memory, cycle),
            DeviceModel::Plic(device) => device.serve(memory, cycle),
            DeviceModel::Revoker(device) => device.serve(memory, cycle),
            DeviceModel::SpiController(device) => device.serve(memory, cycle),
            DeviceModel::TestDevice(device) => device.serve(memory, cycle),
            DeviceModel::Uart16550(device) => device.serve(memory, cycle),
            DeviceModel::UsbDeviceController(device) => device.serve(memory, cycle),
            DeviceModel::VirtioBlock(device) => device.serve(memory, cycle),
            DeviceModel::VirtioNetwork(device) => device.serve(memory, cycle),
            DeviceModel::XhciController(device) => device.serve(memory, cycle),
            DeviceModel::None => {}
        }
    }
    pub fn size(&self) -> u64 {
        match self {
            DeviceModel::Clint(device) => device.size(),
            DeviceModel::GpioBlock(_) => GpioBlock::SIZE,
            DeviceModel::I2cController(_) => I2cController::SIZE,
            DeviceModel::Plic(_) => Plic::SIZE,
            DeviceModel::Revoker(_) => Revoker::SIZE,
            DeviceModel::SpiController(_) => SpiController::SIZE,
            DeviceModel::TestDevice(_) => TestDevice::SIZE,
            DeviceModel::Uart16550(_) => Uart16550::SIZE,
            DeviceModel::UsbDeviceController(_) => UsbDeviceController::SIZE,
            DeviceModel::VirtioBlock(_) => VirtioBlock::SIZE,
            DeviceModel::VirtioNetwork(_) => VirtioNetwork::SIZE,
            DeviceModel::XhciController(_) => XhciController::SIZE,
            DeviceModel::None => 0,
        }
    }
    pub fn tick(&mut self, cycle: u64) {
        match self {
            DeviceModel::Clint(device) => device.tick(cycle),
            DeviceModel::GpioBlock(device) => device.tick(cycle),
            DeviceModel::I2cController(device) => device.tick(cycle),
            DeviceModel::Plic(device) => device.tick(cycle),
            DeviceModel::Revoker(device) => device.tick(cycle),
            DeviceModel::SpiController(device) => device.tick(cycle),
            DeviceModel::TestDevice(device) => device.tick(cycle),
            DeviceModel::Uart16550(device) => device.tick(cycle),
            DeviceModel::UsbDeviceController(device) => device.tick(cycle),
            DeviceModel::VirtioBlock(device) => device.tick(cycle),
            DeviceModel::VirtioNetwork(device) => device.tick(cycle),
            DeviceModel::XhciController(device) => device.tick(cycle),
            DeviceModel::None => {}
        }
    }
    pub fn write(&mut self, offset: u64, length: u64, value: u64) {
        match self {
            DeviceModel::Clint(device) => device.write(offset, length, value),
            DeviceModel::GpioBlock(device) => device.write(offset, length, value),
            DeviceModel::I2cController(device) => device.write(offset, length, value),
            DeviceModel::Plic(device) => device.write(offset, length, value),
            DeviceModel::Revoker(device) => device.write(offset, length, value),
            DeviceModel::SpiController(device) => device.write(offset, length, value),
            DeviceModel::TestDevice(device) => device.write(offset, length, value),
            DeviceModel::Uart16550(device) => device.write(offset, length, value),
            DeviceModel::UsbDeviceController(device) => device.write(offset, length, value),
            DeviceModel::VirtioBlock(device) => device.write(offset, length, value),
            DeviceModel::VirtioNetwork(device) => device.write(offset, length, value),
            DeviceModel::XhciController(device) => device.write(offset, length, value),
            DeviceModel::None => {}
        }
    }
}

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

pub fn hello(channel: &[u8], base: u64, kind: &[u8], outbox: &mut Outbox) -> u16 {
    let slot = outbox.send(crate::protocol::message::Stamp::Count(0), channel, b"hello");
    outbox.integer(slot, b"at", base);
    outbox.text(slot, b"model", kind);
    slot
}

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
