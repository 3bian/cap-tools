// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::region;

use crate::error::Error;
use crate::error::Number;
use crate::protocol::message::Messages;

use super::LINE_LIMIT;
use super::WINDOW;
use super::decode_into;
use super::refusal;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MessageDecoder {
    pub(super) region: u32,
    pub(super) capacity: usize,
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) lines: u64,
    pub(super) owned: bool,
}

impl MessageDecoder {
    pub fn between(region: u32, start: usize, end: usize) -> MessageDecoder {
        MessageDecoder {
            region,
            capacity: end,
            start,
            end,
            lines: 0,
            owned: false,
        }
    }

    pub fn create() -> Result<MessageDecoder, Error> {
        let capacity = 2 * LINE_LIMIT;
        match region::create(capacity) {
            Some(region) => Ok(MessageDecoder {
                region,
                capacity,
                start: 0,
                end: 0,
                lines: 0,
                owned: true,
            }),
            None => Err(Error::internal(b"a message decoder could not be made")),
        }
    }

    pub fn finish(&mut self, messages: &mut Messages) -> Result<Option<u16>, Error> {
        let start = self.start;
        let end = self.end;
        self.start = end;
        if start == end {
            return Ok(None);
        }
        self.take(start, end, messages)
    }

    pub fn is_pending(&self) -> bool {
        self.start < self.end
    }

    pub fn next(&mut self, messages: &mut Messages) -> Result<Option<u16>, Error> {
        loop {
            let found = self.newline();
            if found.is_none() {
                if self.end - self.start > LINE_LIMIT {
                    return Err(refusal(&[
                        b"line ",
                        Number::of(self.lines + 1).bytes(),
                        b" is over the limit of ",
                        Number::of(LINE_LIMIT as u64).bytes(),
                        b" bytes",
                    ]));
                }
                return Ok(None);
            }
            let end = match found {
                Some(end) => end,
                None => return Ok(None),
            };
            let start = self.start;
            self.start = end + 1;
            if let Some(slot) = self.take(start, end, messages)? {
                return Ok(Some(slot));
            }
        }
    }

    pub fn over(region: u32, length: usize) -> MessageDecoder {
        MessageDecoder {
            region,
            capacity: length,
            start: 0,
            end: length,
            lines: 0,
            owned: false,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if self.start > 0 {
            region::copy_within(self.region, self.start, 0, self.end - self.start);
            self.end -= self.start;
            self.start = 0;
        }
        if self.end + bytes.len() > self.capacity {
            return Err(refusal(&[
                b"line ",
                Number::of(self.lines + 1).bytes(),
                b" is over the limit of ",
                Number::of(LINE_LIMIT as u64).bytes(),
                b" bytes",
            ]));
        }
        region::write(self.region, self.end, bytes);
        self.end += bytes.len();
        Ok(())
    }

    pub fn release(&mut self) {
        if self.owned {
            region::free(self.region);
        }
    }

    pub fn restart(&mut self) {
        self.start = 0;
        self.end = 0;
        self.lines = 0;
    }

    pub(super) fn newline(&self) -> Option<usize> {
        let mut buffer = [0u8; WINDOW];
        let mut at = self.start;
        while at < self.end {
            let mut count = self.end - at;
            if count > WINDOW {
                count = WINDOW;
            }
            let got = region::read(self.region, at, &mut buffer[..count]);
            let mut index = 0;
            while index < got {
                if buffer[index] == b'\n' {
                    return Some(at + index);
                }
                index += 1;
            }
            if got == 0 {
                return None;
            }
            at += got;
        }
        None
    }

    pub(super) fn take(
        &mut self,
        start: usize,
        end: usize,
        messages: &mut Messages,
    ) -> Result<Option<u16>, Error> {
        self.lines += 1;
        let mut first = start;
        while first < end {
            let byte = region::byte(self.region, first);
            if byte != b' ' && byte != b'\t' && byte != b'\r' && byte != b',' {
                break;
            }
            first += 1;
        }
        if first == end || region::byte(self.region, first) == b';' {
            return Ok(None);
        }
        let slot = messages.allocate();
        match decode_into(self.region, start, end, messages, slot) {
            Ok(()) => Ok(Some(slot)),
            Err(error) => {
                messages.free(slot);
                Err(refusal(&[
                    b"line ",
                    Number::of(self.lines).bytes(),
                    b": ",
                    error.text(),
                ]))
            }
        }
    }
}
