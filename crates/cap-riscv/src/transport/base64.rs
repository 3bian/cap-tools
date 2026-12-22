// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::ExitStatus;
use crate::error::Error;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encoded_length(length: usize) -> usize {
    length.div_ceil(3) * 4
}

fn refused(text: &[u8], why: &[u8]) -> Error {
    Error::of(
        ExitStatus::InputOutputFailed,
        &[b"`", text, b"` is not base64: ", why],
    )
}

fn position(character: u8) -> Option<u32> {
    let mut index = 0;
    while index < ALPHABET.len() {
        if ALPHABET[index] == character {
            return Some(index as u32);
        }
        index += 1;
    }
    None
}

pub fn decode(text: &[u8], out: &mut [u8]) -> Result<usize, Error> {
    if !text.len().is_multiple_of(4) {
        return Err(refused(text, b"its length is not a multiple of 4"));
    }
    let mut written = 0;
    let mut start = 0;
    while start < text.len() {
        let mut values = [0u32; 4];
        let mut padding = 0;
        let mut index = 0;
        while index < 4 {
            let character = text[start + index];
            if character == b'=' {
                if index < 2 {
                    return Err(refused(text, b"padding too early"));
                }
                padding += 1;
            } else {
                if padding > 0 {
                    return Err(refused(text, b"data after padding"));
                }
                match position(character) {
                    Some(value) => values[index] = value,
                    None => return Err(refused(text, b"a character is not in its alphabet")),
                }
            }
            index += 1;
        }
        let combined = (values[0] << 18) | (values[1] << 12) | (values[2] << 6) | values[3];
        let count = 3 - padding;
        if written + count > out.len() {
            return Err(refused(text, b"it decodes to more than fits"));
        }
        out[written] = (combined >> 16) as u8;
        if padding < 2 {
            out[written + 1] = (combined >> 8) as u8;
        }
        if padding < 1 {
            out[written + 2] = combined as u8;
        }
        written += count;
        start += 4;
    }
    Ok(written)
}

pub fn encode(bytes: &[u8], out: &mut [u8]) -> usize {
    let mut written = 0;
    let mut start = 0;
    while start < bytes.len() && written + 4 <= out.len() {
        let left = bytes.len() - start;
        let first = u32::from(bytes[start]);
        let second = if left > 1 {
            u32::from(bytes[start + 1])
        } else {
            0
        };
        let third = if left > 2 {
            u32::from(bytes[start + 2])
        } else {
            0
        };
        let combined = (first << 16) | (second << 8) | third;
        out[written] = ALPHABET[(combined >> 18) as usize & 63];
        out[written + 1] = ALPHABET[(combined >> 12) as usize & 63];
        out[written + 2] = if left > 1 {
            ALPHABET[(combined >> 6) as usize & 63]
        } else {
            b'='
        };
        out[written + 3] = if left > 2 {
            ALPHABET[combined as usize & 63]
        } else {
            b'='
        };
        written += 4;
        start += 3;
    }
    written
}
