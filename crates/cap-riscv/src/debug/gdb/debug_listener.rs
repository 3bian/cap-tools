// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::socket::Socket;
use cap_common::text::number;

use crate::cli::Status;
use crate::devices::byte_queue::ByteQueue;
use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;
use crate::error::codes;
use crate::transport::CHUNK_BYTES;
use crate::transport::Io;
use crate::transport::Marks;
use crate::transport::Outbox;

use super::{ESCAPE, hex_pair, position};

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct DebugListener {
    file: File,
    pending: ByteQueue,
    pub port: u16,
    sum: u8,
}

impl DebugListener {
    pub fn begin_packet(&mut self) {
        self.pending.push_byte(b'$');
        self.sum = 0;
    }

    pub fn end_packet(&mut self) {
        let pair = hex_pair(self.sum);
        self.pending.push_byte(b'#');
        self.pending.push(&pair);
    }

    pub fn flush(&mut self, outbox: &mut Outbox) {
        let mut piece = [0u8; CHUNK_BYTES];
        while !self.pending.is_empty() {
            let count = self.pending.take(&mut piece);
            outbox.write(self.file, &piece[..count]);
        }
    }

    pub fn open(
        address: &[u8],
        protocol: &[u8],
        io: &mut Io<'_>,
        printer: &Status,
    ) -> Result<DebugListener, Error> {
        let mut full = Phrase::new();
        if position(address, b':').is_none() {
            full.add(b"127.0.0.1:");
        }
        full.add(address);
        let file = match io.system.listen(full.bytes(), Socket::Tcp) {
            Ok(file) => file,
            Err(code) => {
                let mut number = Number::new();
                number.signed(i64::from(code));
                return Err(Error::refused(
                    Phrase::of(&[
                        b"`",
                        full.bytes(),
                        b"` could not be listened on (error ",
                        number.bytes(),
                        b")",
                    ])
                    .bytes(),
                )
                .with_code(codes::FILE));
            }
        };
        io.opened(file);
        let port = match io.system.local_port(file) {
            Ok(port) => port,
            Err(code) => {
                let mut number = Number::new();
                number.signed(i64::from(code));
                return Err(Error::refused(
                    Phrase::of(&[b"the port is not known (error ", number.bytes(), b")"]).bytes(),
                ));
            }
        };
        let text = full.bytes();
        let mut colon = text.len();
        while colon > 0 && text[colon - 1] != b':' {
            colon -= 1;
        }
        let host = if colon > 0 { &text[..colon - 1] } else { text };
        let mut shown = Phrase::of(&[protocol, b" on ", host, b":"]);
        shown.decimal(u64::from(port));
        printer.status(io.system, b"Serving", shown.bytes());
        io.listen(file, Marks::OnEnd)?;
        Ok(DebugListener {
            file,
            pending: ByteQueue::EMPTY,
            port,
            sum: 0,
        })
    }

    pub fn packet(&mut self, data: &[u8]) {
        self.begin_packet();
        self.packet_bytes(data);
        self.end_packet();
    }

    pub fn packet_bytes(&mut self, data: &[u8]) {
        let mut index = 0;
        while index < data.len() {
            let byte = data[index];
            match byte {
                b'#' | b'$' | b'*' | ESCAPE => {
                    self.pending.push_byte(ESCAPE);
                    self.pending.push_byte(byte ^ 0x20);
                    self.sum = self.sum.wrapping_add(ESCAPE).wrapping_add(byte ^ 0x20);
                }
                _ => {
                    self.pending.push_byte(byte);
                    self.sum = self.sum.wrapping_add(byte);
                }
            }
            index += 1;
        }
    }

    pub fn packet_hex(&mut self, bytes: &[u8]) {
        let mut index = 0;
        while index < bytes.len() {
            let pair = hex_pair(bytes[index]);
            self.packet_bytes(&pair);
            index += 1;
        }
    }

    pub fn packet_number(&mut self, value: u64) {
        let mut digits = [0u8; 16];
        let count = number::hex(value, b"", &mut digits);
        self.packet_bytes(&digits[..count]);
    }

    pub fn release(&mut self) {
        self.pending.release();
    }

    pub fn stdio(io: &mut Io<'_>) -> Result<DebugListener, Error> {
        io.watch(File::INPUT, true)?;
        Ok(DebugListener {
            file: File::OUTPUT,
            pending: ByteQueue::EMPTY,
            port: 0,
            sum: 0,
        })
    }

    pub fn write(&mut self, bytes: &[u8]) {
        self.pending.push(bytes);
    }
}
