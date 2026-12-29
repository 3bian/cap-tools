// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod address_kind;
pub mod transport_address;

pub use crate::transport::address::address_kind::AddressKind;
pub use crate::transport::address::transport_address::TransportAddress;

pub const ADDRESS_LIMIT: usize = 512;
pub const TRANSPORTS: &[u8] = b"the transports are a file path, `capture:`, `program:`, \
`stdio`, `tcp:`, `tcp-listen:`, `/dev/tty`, `unix:`, `unix-listen:`, `usbip-listen:`, \
`websocket:` and `websocket-listen:`";

pub fn find(text: &[u8], byte: u8) -> Option<usize> {
    let mut index = 0;
    while index < text.len() {
        if text[index] == byte {
            return Some(index);
        }
        index += 1;
    }
    None
}

pub fn find_last(text: &[u8], byte: u8) -> Option<usize> {
    let mut index = text.len();
    while index > 0 {
        index -= 1;
        if text[index] == byte {
            return Some(index);
        }
    }
    None
}
