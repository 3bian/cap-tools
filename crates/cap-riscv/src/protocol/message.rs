// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod field;
pub mod input_item;
pub mod messages;
pub mod name;
pub mod stamp;
pub mod value;

pub use crate::protocol::message::field::Field;
pub use crate::protocol::message::input_item::InputItem;
pub use crate::protocol::message::messages::Messages;
pub use crate::protocol::message::name::Name;
pub use crate::protocol::message::stamp::Stamp;
pub use crate::protocol::message::value::Value;
use crate::protocol::sizes::MESSAGE_LIMIT;

pub const FIELDS: usize = 160;
pub const NAME_LIMIT: usize = 32;
pub const PAYLOAD: usize = MESSAGE_LIMIT + 4096;
pub const SCRATCH: u16 = SLOTS as u16;
pub const SLOTS: usize = 32;
pub const SLOT_BYTES: usize = PAYLOAD_AT + PAYLOAD;

const CHANNEL: usize = 16;
const FIELDS_AT: usize = HEADER;
const FIELD_BYTES: usize = 48;
const FIELD_COUNT: usize = 96;
const HEADER: usize = 128;
const KIND: usize = 56;
const NAME_LENGTH: usize = 32;
const PAYLOAD_AT: usize = HEADER + FIELDS * FIELD_BYTES;
const PAYLOAD_USED: usize = 104;
const STAMP_COUNT: usize = 8;
const STAMP_TAG: usize = 0;
const TAG: usize = 33;
const TAG_BOOLEAN: u8 = 1;
const TAG_BYTES: u8 = 4;
const TAG_INTEGER: u8 = 2;
const TAG_TEXT: u8 = 3;
const VALUE: usize = 40;

fn greater(a: &[u8], b: &[u8]) -> bool {
    let mut index = 0;
    while index < a.len() && index < b.len() {
        if a[index] != b[index] {
            return a[index] > b[index];
        }
        index += 1;
    }
    a.len() > b.len()
}
