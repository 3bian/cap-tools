// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod dap_stage;

use cap_common_json::frame::{HEADER_SEPARATOR, MAX_HEADER, MAX_HEADER_BYTES, format_header, parse_header};
use cap_common_json::header_status::HeaderStatus;
use cap_common_json::parse_error::ParseError;
use cap_common_json::reader::Reader;

pub use crate::debug::dap::dap_stage::DapStage;
use crate::debug::gdb::DebugListener;
use crate::debug::gdb::parse_hex;
use crate::devices::byte_queue::ByteQueue;
use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;

pub const CAP_REFERENCE_BASE: u64 = 1024;

const BODY: usize = 64 * 1024;
const CAP_REFERENCE_STRIDE: u64 = 64;
const INSTRUCTION_BREAKPOINTS: usize = 64;
const LISTEN: usize = 256;
const MAXIMUM_STEPS: u64 = 1_000_000;
const OUTPUT_PIECE: usize = 8 * 1024;
const PLACED: usize = 64;
const REGISTERS_REFERENCE: u64 = 1;
const REQUEST_MOST: usize = 2 * PLACED + 2;
const SOURCE_BREAKPOINTS: usize = 256;
const WRITER_BUF: usize = 80 * 1024;

fn address(reader: &Reader<'_>, at: usize) -> Option<u64> {
    let mut value = [0u8; 64];
    let length = reader.decode_string(at, &mut value)?;
    let mut start = 0;
    while start + 2 <= length && &value[start..start + 2] == b"0x" {
        start += 2;
    }
    parse_hex(&value[start..length])
}

fn argument(reader: &Reader<'_>, arguments: Option<usize>, key: &[u8]) -> Option<usize> {
    match reader.find_member(arguments?, key) {
        Some(span) => Some(span.start),
        None => None,
    }
}

fn argument_integer(reader: &Reader<'_>, arguments: Option<usize>, key: &[u8]) -> Option<u64> {
    clamp_u64(reader, argument(reader, arguments, key)?)
}

fn argument_path(reader: &Reader<'_>, arguments: Option<usize>, keys: &[&[u8]]) -> Option<usize> {
    match reader.find_path(arguments?, keys) {
        Some(span) => Some(span.start),
        None => None,
    }
}

fn clamp_u64(reader: &Reader<'_>, at: usize) -> Option<u64> {
    match reader.decode_i64(at)? {
        value if value >= 0 => Some(value as u64),
        _ => Some(0),
    }
}

fn contains(values: &[u64], value: u64) -> bool {
    let mut index = 0;
    while index < values.len() {
        if values[index] == value {
            return true;
        }
        index += 1;
    }
    false
}

fn damaged_json(err: ParseError) -> Error {
    Error::message(
        Phrase::of(&[
            b"the JSON is damaged at byte ",
            Number::of(err.position() as u64).bytes(),
            b": ",
            err.message(),
        ])
        .bytes(),
    )
}

fn encode_frame(content: &[u8], listener: &mut DebugListener) {
    let mut header = [0u8; MAX_HEADER_BYTES];
    if let Some(hlen) = format_header(content.len(), &mut header) {
        listener.write(&header[..hlen]);
        listener.write(content);
    }
}

fn insert_sorted(values: &mut [u64; PLACED], count: &mut usize, value: u64) {
    let mut at = 0;
    while at < *count && values[at] < value {
        at += 1;
    }
    if (at < *count && values[at] == value) || *count == PLACED {
        return;
    }
    let mut index = *count;
    while index > at {
        values[index] = values[index - 1];
        index -= 1;
    }
    values[at] = value;
    *count += 1;
}

fn numbered(prefix: u8, index: u64, out: &mut [u8; 8]) -> usize {
    out[0] = prefix;
    1 + cap_common::text::number::decimal(index, &mut out[1..])
}

fn take_frame(buffer: &mut ByteQueue, out: &mut [u8]) -> Result<Option<usize>, Error> {
    let mut header = [0u8; MAX_HEADER + HEADER_SEPARATOR.len()];
    let seen = buffer.peek(0, &mut header);
    let (header_end, body_len) = match parse_header(&header[..seen], MAX_HEADER) {
        HeaderStatus::Incomplete => return Ok(None),
        HeaderStatus::TooLong => {
            return Err(Error::message(
                b"a message's header is longer than 1024 bytes",
            ));
        }
        HeaderStatus::Malformed(end) => {
            return Err(Error::message(
                Phrase::of(&[
                    b"a message's header has no `Content-Length`: ",
                    &header[..end],
                ])
                .bytes(),
            ));
        }
        HeaderStatus::Ok {
            body_len,
            header_end,
        } => (header_end, body_len),
    };
    if body_len > out.len() {
        return Err(Error::message(
            b"a message is longer than this adapter reads",
        ));
    }
    if buffer.len() < header_end + body_len {
        return Ok(None);
    }
    buffer.skip(header_end);
    buffer.take(&mut out[..body_len]);
    Ok(Some(body_len))
}
