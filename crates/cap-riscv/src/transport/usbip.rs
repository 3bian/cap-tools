// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod usb_transfer;
pub mod usb_transfer_stage;
pub mod usbip_server;

use crate::transport::CHUNK_BYTES;
pub use crate::transport::usbip::usb_transfer::UsbTransfer;
pub use crate::transport::usbip::usb_transfer_stage::UsbTransferStage;
pub use crate::transport::usbip::usbip_server::UsbipServer;

pub const TRANSFERS: usize = 16;
pub const TRANSFER_LIMIT: usize = 128 * 1024;

const BUS_IDENTIFIER: &[u8] = b"1-1";
const BUS_NUMBER: u64 = 1;
const CLEAR_FEATURE: u8 = 0x01;
const COMMAND_SUBMIT: u32 = 0x0001;
const COMMAND_UNLINK: u32 = 0x0002;
const CONFIGURATION_AT: usize = OUTGOING_AT + OUTGOING_LIMIT;
const CONFIGURATION_DESCRIPTOR: u8 = 0x02;
const CONFIGURATION_HEADER: usize = 9;
const CONFIGURATION_LIMIT: usize = 65536;
const CONNECTION_RESET: i32 = -104;
const DATA_AT: usize = CONFIGURATION_AT + CONFIGURATION_LIMIT;
const DEVICE_DESCRIPTOR: u8 = 0x01;
const DEVICE_DESCRIPTOR_LENGTH: usize = 18;
const DEVICE_FIELDS: usize = 256 + 32 + 12 + 6 + 3 + 2;
const DEVICE_LIMIT: usize = 64;
const DEVICE_NUMBER: u64 = 1;
const DIRECTION_IN: u8 = 0x80;
const ENDPOINT_DESCRIPTOR: u8 = 0x05;
const FIRST_PACKET: usize = 8;
const FULL_SPEED: u64 = 2;
const GET_DESCRIPTOR: u8 = 0x06;
const HEADER_LENGTH: usize = 48;
const IDLE: UsbTransfer = UsbTransfer {
    cancelled: false,
    endpoint: 0,
    errors: 0,
    filled: 0,
    inward: false,
    length: 0,
    packets: 0,
    sent: 0,
    sequence: None,
    setup: None,
    stage: UsbTransferStage::Data,
    start_frame: 0,
    toggle: 0,
};
const INCOMING_AT: usize = 0;
const INCOMING_LIMIT: usize = HEADER_LENGTH + TRANSFER_LIMIT + CHUNK_BYTES;
const INTERFACE_DESCRIPTOR: u8 = 0x04;
const MAXIMUM_ERRORS: u8 = 3;
const MESSAGE_TOO_LONG: i32 = -90;
const NO_MEMORY: i32 = -12;
const OPERATIONS: usize = 8;
const OPERATION_HEADER: usize = 8;
const OUTGOING_AT: usize = INCOMING_AT + INCOMING_LIMIT;
const OUTGOING_LIMIT: usize = HEADER_LENGTH + TRANSFER_LIMIT + 65536;
const PATH: &[u8] = b"/cap-riscv/usb0";
const PROTOCOL_ERROR: i32 = -71;
const REGION_SIZE: usize = DATA_AT + TRANSFERS * TRANSFER_LIMIT;
const REPLY_DEVICE_LIST: u16 = 0x0005;
const REPLY_IMPORT: u16 = 0x0003;
const REPLY_SUBMIT: u32 = 0x0003;
const REPLY_UNLINK: u32 = 0x0004;
const REQUEST_DEVICE_LIST: u16 = 0x8005;
const REQUEST_IMPORT: u16 = 0x8003;
const RETRY_CYCLES: u64 = 1000;
const SET_ADDRESS: u8 = 0x05;
const SET_CONFIGURATION: u8 = 0x09;
const SET_INTERFACE: u8 = 0x0b;
const STALLED: i32 = -32;
const VERSION: u64 = 0x0111;

fn data_at(index: u8) -> usize {
    DATA_AT + index as usize * TRANSFER_LIMIT
}

fn little16(low: u8, high: u8) -> usize {
    (low as usize) | ((high as usize) << 8)
}

fn smaller(a: usize, b: usize) -> usize {
    if a < b { a } else { b }
}
