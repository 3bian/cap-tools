// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::transport::Outbox;
use crate::transport::Transport;

const ETHERNET: u32 = 1;
const MAGIC_MICROSECONDS: u32 = 0xa1b2_c3d4;
const MAJOR_VERSION: u16 = 2;
const MINOR_VERSION: u16 = 4;
const SNAPSHOT_LENGTH: u32 = 0x0004_0000;

fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at] = value as u8;
    bytes[at + 1] = (value >> 8) as u8;
    bytes[at + 2] = (value >> 16) as u8;
    bytes[at + 3] = (value >> 24) as u8;
}

pub fn header() -> [u8; 24] {
    let mut bytes = [0u8; 24];
    put32(&mut bytes, 0, MAGIC_MICROSECONDS);
    bytes[4] = MAJOR_VERSION as u8;
    bytes[5] = (MAJOR_VERSION >> 8) as u8;
    bytes[6] = MINOR_VERSION as u8;
    bytes[7] = (MINOR_VERSION >> 8) as u8;
    put32(&mut bytes, 16, SNAPSHOT_LENGTH);
    put32(&mut bytes, 20, ETHERNET);
    bytes
}

pub fn record(
    cycle: u64,
    clock: u64,
    slot: u16,
    name: &[u8],
    transport: &Transport,
    outbox: &mut Outbox,
) {
    let length = match outbox.messages.length_of(slot, name) {
        Some(length) => length,
        None => return,
    };
    let clock = u128::from(if clock == 0 { 1 } else { clock });
    let microseconds = u128::from(cycle) * 1_000_000 / clock;
    let mut head = [0u8; 16];
    put32(&mut head, 0, (microseconds / 1_000_000) as u32);
    put32(&mut head, 4, (microseconds % 1_000_000) as u32);
    put32(&mut head, 8, length as u32);
    put32(&mut head, 12, length as u32);
    transport.write(outbox, &head);
    transport.write_field(outbox, slot, name);
}
