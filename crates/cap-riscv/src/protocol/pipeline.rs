// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::protocol::message::Stamp;
use crate::transport::Outbox;

pub const PROJECT: &[u8] = b"rve";
pub const VERSION: u64 = 1;

pub fn begin(outbox: &mut Outbox, channel: &[u8]) -> u16 {
    outbox.send(Stamp::Count(0), channel, b"begin")
}

pub fn bye(outbox: &mut Outbox, channel: &[u8], cycle: u64) -> u16 {
    outbox.send(Stamp::Count(cycle), channel, b"bye")
}

pub fn end(
    outbox: &mut Outbox,
    channel: &[u8],
    cycle: u64,
    reason: &[u8],
    code: u64,
    instructions: u64,
) -> u16 {
    let slot = outbox.send(Stamp::Count(cycle), channel, b"end");
    outbox.integer(slot, b"code", code);
    outbox.integer(slot, b"cycle", cycle);
    outbox.integer(slot, b"instructions", instructions);
    outbox.text(slot, b"reason", reason);
    slot
}

pub fn error(outbox: &mut Outbox, text: &[u8]) -> u16 {
    let slot = outbox.send(Stamp::Next, b"*", b"error");
    outbox.text(slot, b"text", text);
    slot
}

pub fn stage(outbox: &mut Outbox, channel: &[u8], program: &[u8]) -> u16 {
    let slot = outbox.send(Stamp::Next, channel, b"stage");
    outbox.text(slot, b"program", program);
    slot
}

pub fn start(outbox: &mut Outbox, channel: &[u8], timing: &[u8]) -> u16 {
    let slot = outbox.send(Stamp::Count(0), channel, b"start");
    outbox.text(slot, b"timing", timing);
    slot
}

pub fn version(outbox: &mut Outbox, channel: &[u8]) -> u16 {
    let slot = outbox.send(Stamp::Count(0), channel, b"version");
    outbox.text(slot, b"project", PROJECT);
    outbox.integer(slot, b"version", VERSION);
    slot
}
