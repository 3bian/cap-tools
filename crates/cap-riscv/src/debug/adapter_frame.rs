// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number;

use crate::debug::gdb::DebugListener;
use crate::devices::byte_queue::ByteQueue;
use crate::error::Error;
use crate::error::Phrase;

const HEADER_END: &[u8] = b"\r\n\r\n";
const LENGTH_FIELD: &[u8] = b"content-length:";
const HEADER: usize = 1024;

pub fn encode(content: &[u8], listener: &mut DebugListener) {
    let mut digits = [0u8; 20];
    let count = number::decimal(content.len() as u64, &mut digits);
    listener.write(b"Content-Length: ");
    listener.write(&digits[..count]);
    listener.write(HEADER_END);
    listener.write(content);
}

pub fn take(buffer: &mut ByteQueue, out: &mut [u8]) -> Result<Option<usize>, Error> {
    let mut header = [0u8; HEADER + 4];
    let seen = buffer.peek(0, &mut header);
    let mut end = 0;
    let mut found = false;
    while end + HEADER_END.len() <= seen {
        if &header[end..end + HEADER_END.len()] == HEADER_END {
            found = true;
            break;
        }
        end += 1;
    }
    if !found {
        if seen == header.len() {
            return Err(Error::message(
                b"a message's header is longer than 1024 bytes",
            ));
        }
        return Ok(None);
    }
    let length = match content_length(&header[..end]) {
        Some(length) => length,
        None => {
            return Err(Error::message(
                Phrase::of(&[
                    b"a message's header has no `Content-Length`: ",
                    &header[..end],
                ])
                .bytes(),
            ));
        }
    };
    if length > out.len() {
        return Err(Error::message(
            b"a message is longer than this adapter reads",
        ));
    }
    let start = end + HEADER_END.len();
    if buffer.len() < start + length {
        return Ok(None);
    }
    buffer.skip(start);
    buffer.take(&mut out[..length]);
    Ok(Some(length))
}

fn content_length(header: &[u8]) -> Option<usize> {
    let mut line = 0;
    while line <= header.len() {
        let mut end = line;
        while end + 1 < header.len() && !(header[end] == b'\r' && header[end + 1] == b'\n') {
            end += 1;
        }
        if end + 1 >= header.len() {
            end = header.len();
        }
        let text = &header[line..end];
        if text.len() >= LENGTH_FIELD.len() && is_field(&text[..LENGTH_FIELD.len()]) {
            let value = cap_common::text::words::trim(&text[LENGTH_FIELD.len()..]);
            return match number::parse_decimal(value, usize::MAX as u64) {
                Some(length) => Some(length as usize),
                None => None,
            };
        }
        line = end + 2;
    }
    None
}

fn is_field(text: &[u8]) -> bool {
    let mut index = 0;
    while index < text.len() {
        if text[index].to_ascii_lowercase() != LENGTH_FIELD[index] {
            return false;
        }
        index += 1;
    }
    true
}
