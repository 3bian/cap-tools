// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::region;

use crate::cli::ExitStatus;
use crate::error::Error;
use crate::error::Number;
use crate::error::codes;
use crate::protocol::sizes::MESSAGE_LIMIT;

pub const SLOTS: usize = 32;
pub const SCRATCH: u16 = SLOTS as u16;
pub const FIELDS: usize = 160;
pub const NAME_LIMIT: usize = 32;
pub const PAYLOAD: usize = MESSAGE_LIMIT + 4096;

const HEADER: usize = 128;
const FIELD_BYTES: usize = 48;
const FIELDS_AT: usize = HEADER;
const PAYLOAD_AT: usize = HEADER + FIELDS * FIELD_BYTES;
pub const SLOT_BYTES: usize = PAYLOAD_AT + PAYLOAD;

const STAMP_TAG: usize = 0;
const STAMP_COUNT: usize = 8;
const CHANNEL: usize = 16;
const KIND: usize = 56;
const FIELD_COUNT: usize = 96;
const PAYLOAD_USED: usize = 104;

const NAME_LENGTH: usize = 32;
const TAG: usize = 33;
const VALUE: usize = 40;

const TAG_BOOLEAN: u8 = 1;
const TAG_INTEGER: u8 = 2;
const TAG_TEXT: u8 = 3;
const TAG_BYTES: u8 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Name {
    pub bytes: [u8; NAME_LIMIT],
    pub length: u8,
}

impl Name {
    pub const EMPTY: Name = Name {
        bytes: [0; NAME_LIMIT],
        length: 0,
    };

    pub fn new(text: &[u8]) -> Name {
        let mut name = Name {
            bytes: [0; NAME_LIMIT],
            length: 0,
        };
        let mut index = 0;
        while index < text.len() && index < NAME_LIMIT {
            name.bytes[index] = text[index];
            index += 1;
        }
        name.length = index as u8;
        name
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length as usize]
    }

    pub fn is(&self, text: &[u8]) -> bool {
        self.as_bytes() == text
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Boolean(bool),
    Integer(u64),
    Text { start: u32, length: u32 },
    Bytes { start: u32, length: u32 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub name: Name,
    pub value: Value,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Stamp {
    At(u64),
    Count(u64),
    Next,
}

impl Stamp {
    pub fn count(&self) -> Option<u64> {
        match self {
            Stamp::At(count) => Some(*count),
            Stamp::Count(count) => Some(*count),
            Stamp::Next => None,
        }
    }

    pub fn is_to_center(&self) -> bool {
        match self {
            Stamp::Count(_) => false,
            Stamp::At(_) => true,
            Stamp::Next => true,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum InputItem {
    Ended,
    Message(u16),
    Transport { chunk: u16, length: u16 },
    Mark,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Messages {
    region: u32,
    free: [u16; SLOTS],
    free_count: usize,
    pub overflowed: bool,
}

impl Messages {
    pub fn create() -> Result<Messages, Error> {
        let region = match region::create((SLOTS + 1) * SLOT_BYTES) {
            Some(region) => region,
            None => {
                return Err(Error::internal(b"the message ring could not be made"));
            }
        };
        let mut messages = Messages {
            region,
            free: [0; SLOTS],
            free_count: SLOTS,
            overflowed: false,
        };
        let mut index = 0;
        while index < SLOTS {
            messages.free[index] = (SLOTS - 1 - index) as u16;
            index += 1;
        }
        Ok(messages)
    }

    pub fn release(&mut self) {
        region::free(self.region);
    }

    pub fn free_count(&self) -> usize {
        self.free_count
    }

    pub fn allocate(&mut self) -> u16 {
        if self.free_count == 0 {
            self.overflowed = true;
            self.clear(SCRATCH);
            return SCRATCH;
        }
        self.free_count -= 1;
        let slot = self.free[self.free_count];
        self.clear(slot);
        slot
    }

    pub fn free(&mut self, slot: u16) {
        if slot == SCRATCH || self.free_count >= SLOTS {
            return;
        }
        self.free[self.free_count] = slot;
        self.free_count += 1;
    }

    fn at(slot: u16) -> usize {
        usize::from(slot) * SLOT_BYTES
    }

    fn clear(&mut self, slot: u16) {
        let base = Messages::at(slot);
        region::fill(self.region, base, HEADER, 0);
    }

    pub fn begin(&mut self, slot: u16, stamp: Stamp, channel: &[u8], kind: &[u8]) {
        self.clear(slot);
        self.set_stamp(slot, stamp);
        self.set_channel(slot, channel);
        self.put_name(Messages::at(slot) + KIND, kind);
    }

    pub fn set_stamp(&mut self, slot: u16, stamp: Stamp) {
        let base = Messages::at(slot);
        let (tag, count) = match stamp {
            Stamp::Next => (0, 0),
            Stamp::Count(count) => (1, count),
            Stamp::At(count) => (2, count),
        };
        region::store(self.region, base + STAMP_TAG, 1, tag);
        region::store(self.region, base + STAMP_COUNT, 8, count);
    }

    pub fn set_channel(&mut self, slot: u16, channel: &[u8]) {
        self.put_name(Messages::at(slot) + CHANNEL, channel);
    }

    pub fn set_kind(&mut self, slot: u16, kind: &[u8]) {
        self.put_name(Messages::at(slot) + KIND, kind);
    }

    fn put_name(&mut self, at: usize, text: &[u8]) {
        if text.len() > NAME_LIMIT {
            self.overflowed = true;
        }
        let name = Name::new(text);
        region::write(self.region, at, &name.bytes);
        region::store(self.region, at + NAME_LIMIT, 1, u64::from(name.length));
    }

    fn get_name(&self, at: usize) -> Name {
        let mut name = Name {
            bytes: [0; NAME_LIMIT],
            length: 0,
        };
        region::read(self.region, at, &mut name.bytes);
        let length = region::byte(self.region, at + NAME_LIMIT);
        name.length = if usize::from(length) > NAME_LIMIT {
            NAME_LIMIT as u8
        } else {
            length
        };
        name
    }

    pub fn integer(&mut self, slot: u16, name: &[u8], value: u64) {
        self.insert(slot, name, TAG_INTEGER, value);
    }

    pub fn boolean(&mut self, slot: u16, name: &[u8], value: bool) {
        self.insert(slot, name, TAG_BOOLEAN, if value { 1 } else { 0 });
    }

    pub fn text(&mut self, slot: u16, name: &[u8], text: &[u8]) {
        let start = self.append_payload(slot, text);
        self.insert(slot, name, TAG_TEXT, start | ((text.len() as u64) << 32));
    }

    pub fn bytes(&mut self, slot: u16, name: &[u8], bytes: &[u8]) {
        let start = self.append_payload(slot, bytes);
        self.insert(slot, name, TAG_BYTES, start | ((bytes.len() as u64) << 32));
    }

    pub fn reserve_bytes(&mut self, slot: u16, name: &[u8], length: usize) -> usize {
        let base = Messages::at(slot);
        let used = region::load(self.region, base + PAYLOAD_USED, 4) as usize;
        if used + length > PAYLOAD {
            self.overflowed = true;
            self.insert(slot, name, TAG_BYTES, used as u64);
            return used;
        }
        region::store(self.region, base + PAYLOAD_USED, 4, (used + length) as u64);
        self.insert(slot, name, TAG_BYTES, used as u64 | ((length as u64) << 32));
        used
    }

    pub fn put_bytes(&mut self, slot: u16, offset: usize, bytes: &[u8]) {
        if offset + bytes.len() > PAYLOAD {
            self.overflowed = true;
            return;
        }
        region::write(self.region, Messages::at(slot) + PAYLOAD_AT + offset, bytes);
    }

    pub fn payload_used(&self, slot: u16) -> usize {
        region::load(self.region, Messages::at(slot) + PAYLOAD_USED, 4) as usize
    }

    pub fn push_payload(&mut self, slot: u16, bytes: &[u8]) -> bool {
        let used = self.payload_used(slot);
        if used + bytes.len() > PAYLOAD {
            return false;
        }
        let base = Messages::at(slot);
        region::write(self.region, base + PAYLOAD_AT + used, bytes);
        region::store(
            self.region,
            base + PAYLOAD_USED,
            4,
            (used + bytes.len()) as u64,
        );
        true
    }

    pub fn close_text(&mut self, slot: u16, name: &[u8], start: usize) {
        let length = self.payload_used(slot) - start;
        self.insert(slot, name, TAG_TEXT, start as u64 | ((length as u64) << 32));
    }

    pub fn close_bytes(&mut self, slot: u16, name: &[u8], start: usize) {
        let length = self.payload_used(slot) - start;
        self.insert(
            slot,
            name,
            TAG_BYTES,
            start as u64 | ((length as u64) << 32),
        );
    }

    fn append_payload(&mut self, slot: u16, bytes: &[u8]) -> u64 {
        let base = Messages::at(slot);
        let used = region::load(self.region, base + PAYLOAD_USED, 4) as usize;
        if used + bytes.len() > PAYLOAD {
            self.overflowed = true;
            return used as u64;
        }
        region::write(self.region, base + PAYLOAD_AT + used, bytes);
        region::store(
            self.region,
            base + PAYLOAD_USED,
            4,
            (used + bytes.len()) as u64,
        );
        used as u64
    }

    fn insert(&mut self, slot: u16, name: &[u8], tag: u8, value: u64) {
        if name.len() > NAME_LIMIT {
            self.overflowed = true;
            return;
        }
        let base = Messages::at(slot);
        let count = self.count(slot);
        let mut index = 0;
        while index < count {
            let found = self.get_name(base + FIELDS_AT + index * FIELD_BYTES);
            let here = found.as_bytes();
            if here == name {
                self.put_record(slot, index, name, tag, value);
                return;
            }
            if greater(here, name) {
                break;
            }
            index += 1;
        }
        if count >= FIELDS {
            self.overflowed = true;
            return;
        }
        let from = base + FIELDS_AT + index * FIELD_BYTES;
        region::copy_within(
            self.region,
            from,
            from + FIELD_BYTES,
            (count - index) * FIELD_BYTES,
        );
        self.put_record(slot, index, name, tag, value);
        region::store(self.region, base + FIELD_COUNT, 2, (count + 1) as u64);
    }

    fn put_record(&mut self, slot: u16, index: usize, name: &[u8], tag: u8, value: u64) {
        let at = Messages::at(slot) + FIELDS_AT + index * FIELD_BYTES;
        let name = Name::new(name);
        region::write(self.region, at, &name.bytes);
        region::store(self.region, at + NAME_LENGTH, 1, u64::from(name.length));
        region::store(self.region, at + TAG, 1, u64::from(tag));
        region::store(self.region, at + VALUE, 8, value);
    }

    pub fn copy(&mut self, from: u16, to: u16) {
        let used = region::load(self.region, Messages::at(from) + PAYLOAD_USED, 4) as usize;
        let mut buffer = [0u8; 4096];
        let head = PAYLOAD_AT + used;
        let mut done = 0;
        while done < head {
            let mut length = head - done;
            if length > buffer.len() {
                length = buffer.len();
            }
            region::read(
                self.region,
                Messages::at(from) + done,
                &mut buffer[..length],
            );
            region::write(self.region, Messages::at(to) + done, &buffer[..length]);
            done += length;
        }
    }

    pub fn copy_field(&mut self, from: u16, index: usize, to: u16) {
        let field = self.field(from, index);
        let name = field.name;
        match field.value {
            Value::Boolean(value) => self.boolean(to, name.as_bytes(), value),
            Value::Integer(value) => self.integer(to, name.as_bytes(), value),
            Value::Text { start, length } => {
                let begin = self.payload_used(to);
                self.copy_payload(from, start, length, to);
                self.close_text(to, name.as_bytes(), begin);
            }
            Value::Bytes { start, length } => {
                let begin = self.payload_used(to);
                self.copy_payload(from, start, length, to);
                self.close_bytes(to, name.as_bytes(), begin);
            }
        }
    }

    fn copy_payload(&mut self, from: u16, start: u32, length: u32, to: u16) {
        let mut buffer = [0u8; 1024];
        let mut done = 0;
        while done < length as usize {
            let got = self.payload(from, start, length, done, &mut buffer);
            if got == 0 || !self.push_payload(to, &buffer[..got]) {
                self.overflowed = true;
                return;
            }
            done += got;
        }
    }

    pub fn stamp(&self, slot: u16) -> Stamp {
        let base = Messages::at(slot);
        let count = region::load(self.region, base + STAMP_COUNT, 8);
        match region::byte(self.region, base + STAMP_TAG) {
            1 => Stamp::Count(count),
            2 => Stamp::At(count),
            _ => Stamp::Next,
        }
    }

    pub fn channel(&self, slot: u16) -> Name {
        self.get_name(Messages::at(slot) + CHANNEL)
    }

    pub fn kind(&self, slot: u16) -> Name {
        self.get_name(Messages::at(slot) + KIND)
    }

    pub fn is(&self, slot: u16, channel: &[u8], kind: &[u8]) -> bool {
        self.channel(slot).is(channel) && self.kind(slot).is(kind)
    }

    pub fn count(&self, slot: u16) -> usize {
        let count = region::load(self.region, Messages::at(slot) + FIELD_COUNT, 2) as usize;
        if count > FIELDS { FIELDS } else { count }
    }

    pub fn field(&self, slot: u16, index: usize) -> Field {
        let at = Messages::at(slot) + FIELDS_AT + index * FIELD_BYTES;
        let name = self.get_name(at);
        let raw = region::load(self.region, at + VALUE, 8);
        let start = (raw & 0xffff_ffff) as u32;
        let length = (raw >> 32) as u32;
        let value = match region::byte(self.region, at + TAG) {
            TAG_BOOLEAN => Value::Boolean(raw != 0),
            TAG_TEXT => Value::Text { start, length },
            TAG_BYTES => Value::Bytes { start, length },
            _ => Value::Integer(raw),
        };
        Field { name, value }
    }

    pub fn find(&self, slot: u16, name: &[u8]) -> Option<Value> {
        let count = self.count(slot);
        let mut index = 0;
        while index < count {
            let field = self.field(slot, index);
            if field.name.is(name) {
                return Some(field.value);
            }
            index += 1;
        }
        None
    }

    pub fn integer_of(&self, slot: u16, name: &[u8]) -> Option<u64> {
        match self.find(slot, name) {
            Some(Value::Integer(value)) => Some(value),
            _ => None,
        }
    }

    pub fn boolean_of(&self, slot: u16, name: &[u8]) -> Option<bool> {
        match self.find(slot, name) {
            Some(Value::Boolean(value)) => Some(value),
            _ => None,
        }
    }

    pub fn length_of(&self, slot: u16, name: &[u8]) -> Option<usize> {
        match self.find(slot, name) {
            Some(Value::Text { length, .. }) => Some(length as usize),
            Some(Value::Bytes { length, .. }) => Some(length as usize),
            _ => None,
        }
    }

    pub fn text_of(&self, slot: u16, name: &[u8], out: &mut [u8]) -> Option<usize> {
        match self.find(slot, name) {
            Some(Value::Text { start, length }) => Some(self.payload(slot, start, length, 0, out)),
            _ => None,
        }
    }

    pub fn bytes_of(&self, slot: u16, name: &[u8], out: &mut [u8]) -> Option<usize> {
        match self.find(slot, name) {
            Some(Value::Bytes { start, length }) => Some(self.payload(slot, start, length, 0, out)),
            _ => None,
        }
    }

    pub fn payload(
        &self,
        slot: u16,
        start: u32,
        length: u32,
        offset: usize,
        out: &mut [u8],
    ) -> usize {
        let length = length as usize;
        if offset >= length {
            return 0;
        }
        let mut count = length - offset;
        if count > out.len() {
            count = out.len();
        }
        let at = Messages::at(slot) + PAYLOAD_AT + start as usize + offset;
        region::read(self.region, at, &mut out[..count])
    }

    pub fn text_is(&self, slot: u16, name: &[u8], text: &[u8]) -> bool {
        match self.find(slot, name) {
            Some(Value::Text { start, length }) => self.payload_is(slot, start, length, text),
            _ => false,
        }
    }

    fn payload_is(&self, slot: u16, start: u32, length: u32, text: &[u8]) -> bool {
        if length as usize != text.len() {
            return false;
        }
        let mut buffer = [0u8; 256];
        let mut done = 0;
        while done < text.len() {
            let count = self.payload(slot, start, length, done, &mut buffer);
            if count == 0 || buffer[..count] != text[done..done + count] {
                return false;
            }
            done += count;
        }
        true
    }

    pub fn required_integer(&self, slot: u16, name: &[u8]) -> Result<u64, Error> {
        match self.integer_of(slot, name) {
            Some(value) => Ok(value),
            None => Err(self.missing(slot, name, b"an integer")),
        }
    }

    pub fn required_text(&self, slot: u16, name: &[u8], out: &mut [u8]) -> Result<usize, Error> {
        match self.text_of(slot, name, out) {
            Some(length) => Ok(length),
            None => Err(self.missing(slot, name, b"text")),
        }
    }

    pub fn required_bytes(&self, slot: u16, name: &[u8], out: &mut [u8]) -> Result<usize, Error> {
        match self.bytes_of(slot, name, out) {
            Some(length) => Ok(length),
            None => Err(self.missing(slot, name, b"bytes")),
        }
    }

    fn missing(&self, slot: u16, name: &[u8], what: &[u8]) -> Error {
        let channel = self.channel(slot);
        let kind = self.kind(slot);
        Error::of(
            ExitStatus::InputOutputFailed,
            &[
                b"`",
                channel.as_bytes(),
                b" ",
                kind.as_bytes(),
                b"` needs `",
                name,
                b"`, ",
                what,
            ],
        )
        .with_code(codes::MESSAGE)
    }

    pub fn over_limit(what: &[u8], limit: usize) -> Error {
        Error::of(
            ExitStatus::InputOutputFailed,
            &[
                what,
                b" is over the limit of ",
                Number::of(limit as u64).bytes(),
            ],
        )
        .with_code(codes::MESSAGE)
    }
}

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
