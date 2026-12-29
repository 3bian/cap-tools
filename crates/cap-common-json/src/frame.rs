// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::byte_stream::ByteStream;
use cap_common::text::number::parse_decimal;
use cap_common::text::text_buf::TextBuf;

use crate::frame_status::FrameStatus;
use crate::header_status::HeaderStatus;

pub const HEADER_SEPARATOR: &[u8] = b"\r\n\r\n";
pub const MAX_FRAME: usize = 131_072;
pub const MAX_HEADER: usize = 1024;
pub const MAX_HEADER_BYTES: usize = 40;

const CONTENT_LENGTH_KEY: &[u8] = b"content-length";
const MAX_HEADERS: usize = 32;
const MAX_LINE: usize = 512;

pub fn format_header(payload_len: usize, out: &mut [u8]) -> Option<usize> {
    let mut buf = TextBuf::new(out);
    if !buf.append(b"Content-Length: ") {
        return None;
    }
    if !buf.decimal(payload_len as u64) {
        return None;
    }
    if !buf.append(HEADER_SEPARATOR) {
        return None;
    }
    Some(buf.len())
}

pub fn parse_content_length(header_block: &[u8], max_len: usize) -> Option<usize> {
    let mut stream = ByteStream::new(header_block);
    let mut found: Option<usize> = None;
    let mut headers = 0usize;
    while !stream.is_empty() {
        if headers >= MAX_HEADERS {
            return None;
        }
        let line = stream.take_while(is_line_byte);
        let _ = stream.eat(b"\r\n") || stream.eat_byte(b'\n') || stream.eat_byte(b'\r');
        if line.is_empty() {
            continue;
        }
        headers += 1;
        match parse_header_line(line, max_len) {
            Ok(Some(value)) => found = Some(value),
            Ok(None) => {}
            Err(()) => return None,
        }
    }
    found
}

pub fn parse_header(bytes: &[u8], max_header: usize) -> HeaderStatus {
    match find_separator(bytes) {
        Some(end) => {
            if end > max_header {
                return HeaderStatus::TooLong;
            }
            match parse_content_length(&bytes[..end], usize::MAX) {
                Some(body_len) => HeaderStatus::Ok {
                    body_len,
                    header_end: end + HEADER_SEPARATOR.len(),
                },
                None => HeaderStatus::Malformed(end),
            }
        }
        None => {
            if bytes.len() >= max_header + HEADER_SEPARATOR.len() {
                HeaderStatus::TooLong
            } else {
                HeaderStatus::Incomplete
            }
        }
    }
}

pub fn read_frame(system: &mut System, file: File, out: &mut [u8]) -> FrameStatus {
    let mut content_len: Option<usize> = None;
    let mut saw_any_header = false;
    let mut line = [0u8; MAX_LINE];
    let mut headers = 0usize;
    loop {
        if headers > MAX_HEADERS {
            return FrameStatus::Malformed;
        }
        let n = match read_line(system, file, &mut line) {
            Some(n) => n,
            None => {
                return if saw_any_header {
                    FrameStatus::Malformed
                } else {
                    FrameStatus::Eof
                };
            }
        };
        if n == 0 {
            if saw_any_header {
                break;
            }
            headers += 1;
            continue;
        }
        saw_any_header = true;
        headers += 1;
        match parse_header_line(&line[..n], MAX_FRAME) {
            Ok(Some(value)) => content_len = Some(value),
            Ok(None) => {}
            Err(()) => return FrameStatus::Malformed,
        }
    }

    let want = match content_len {
        Some(w) if w > 0 && w <= out.len() && w <= MAX_FRAME => w,
        _ => return FrameStatus::Malformed,
    };

    let mut got = 0usize;
    while got < want {
        match system.read(file, &mut out[got..want]) {
            Ok(0) => return FrameStatus::Malformed,
            Ok(k) => got += k,
            Err(_) => return FrameStatus::Malformed,
        }
    }
    FrameStatus::Ok(got)
}

pub fn write_frame(system: &mut System, file: File, payload: &[u8]) -> bool {
    let mut header = [0u8; MAX_HEADER_BYTES];
    let hlen = match format_header(payload.len(), &mut header) {
        Some(n) => n,
        None => return false,
    };
    if system.write(file, &header[..hlen]).is_err() {
        return false;
    }
    system.write(file, payload).is_ok()
}

fn eq_ascii_icase(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if !a[i].eq_ignore_ascii_case(&b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

fn find_separator(bytes: &[u8]) -> Option<usize> {
    let mut i = 0usize;
    while i + HEADER_SEPARATOR.len() <= bytes.len() {
        if &bytes[i..i + HEADER_SEPARATOR.len()] == HEADER_SEPARATOR {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn is_line_byte(b: u8) -> bool {
    b != b'\r' && b != b'\n'
}

fn parse_header_line(line: &[u8], max_len: usize) -> Result<Option<usize>, ()> {
    let mut colon = 0usize;
    while colon < line.len() && line[colon] != b':' {
        colon += 1;
    }
    if colon == line.len() {
        return Err(());
    }
    let key = trim_ows(&line[..colon]);
    let value = trim_ows(&line[colon + 1..]);
    if eq_ascii_icase(key, CONTENT_LENGTH_KEY) {
        match parse_decimal(value, max_len as u64) {
            Some(v) => Ok(Some(v as usize)),
            None => Err(()),
        }
    } else {
        Ok(None)
    }
}

fn read_byte(system: &mut System, file: File) -> Option<u8> {
    let mut b = [0u8; 1];
    match system.read(file, &mut b) {
        Ok(1) => Some(b[0]),
        _ => None,
    }
}

fn read_line(system: &mut System, file: File, out: &mut [u8]) -> Option<usize> {
    let mut len = 0usize;
    loop {
        let b = match read_byte(system, file) {
            Some(c) => c,
            None => {
                if len == 0 {
                    return None;
                }
                return Some(len);
            }
        };
        if b == b'\n' {
            if len > 0 && out[len - 1] == b'\r' {
                len -= 1;
            }
            return Some(len);
        }
        if len >= out.len() {
            return None;
        }
        out[len] = b;
        len += 1;
    }
}

fn trim_ows(bytes: &[u8]) -> &[u8] {
    let mut start = 0usize;
    while start < bytes.len() && (bytes[start] == b' ' || bytes[start] == b'\t') {
        start += 1;
    }
    let mut end = bytes.len();
    while end > start && (bytes[end - 1] == b' ' || bytes[end - 1] == b'\t') {
        end -= 1;
    }
    &bytes[start..end]
}
