// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::ExitStatus;
use crate::error::Error;

pub const TRANSPORTS: &[u8] = b"the transports are a file path, `capture:`, `program:`, \
`stdio`, `tcp:`, `tcp-listen:`, `/dev/tty`, `unix:`, `unix-listen:`, `usbip-listen:`, \
`websocket:` and `websocket-listen:`";

pub const ADDRESS_LIMIT: usize = 512;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum AddressKind {
    Capture,
    Device,
    File,
    Program,
    Stdio,
    Tcp,
    TcpListen,
    Terminal,
    Unix,
    UnixListen,
    UsbipListen,
    Websocket,
    WebsocketListen,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct TransportAddress {
    pub kind: AddressKind,
    text: [u8; ADDRESS_LIMIT],
    length: usize,
}

impl TransportAddress {
    fn of(kind: AddressKind, text: &[u8]) -> Result<TransportAddress, Error> {
        if text.len() > ADDRESS_LIMIT {
            return Err(Error::refused(b"a transport address is over 512 bytes"));
        }
        let mut address = TransportAddress {
            kind,
            text: [0; ADDRESS_LIMIT],
            length: text.len(),
        };
        address.text[..text.len()].copy_from_slice(text);
        Ok(address)
    }

    pub fn text(&self) -> &[u8] {
        &self.text[..self.length]
    }

    pub fn carries_messages(&self) -> bool {
        match self.kind {
            AddressKind::Program => true,
            AddressKind::Tcp => true,
            AddressKind::TcpListen => true,
            AddressKind::Unix => true,
            AddressKind::UnixListen => true,
            AddressKind::Websocket => true,
            AddressKind::WebsocketListen => true,
            _ => false,
        }
    }

    pub fn is_host_device(&self) -> bool {
        self.kind == AddressKind::Capture || self.kind == AddressKind::UsbipListen
    }

    pub fn is_live(&self) -> bool {
        match self.kind {
            AddressKind::Device => true,
            AddressKind::Terminal => true,
            AddressKind::UsbipListen => true,
            AddressKind::Websocket => true,
            AddressKind::WebsocketListen => true,
            _ => false,
        }
    }

    pub fn parse(text: &[u8]) -> Result<TransportAddress, Error> {
        if text == b"/dev/tty" {
            return TransportAddress::of(AddressKind::Terminal, b"");
        }
        if text == b"stdio" || text == b"-" {
            return TransportAddress::of(AddressKind::Stdio, b"");
        }
        let colon = match find(text, b':') {
            Some(colon) => colon,
            None => return TransportAddress::of(AddressKind::File, text),
        };
        let kind = &text[..colon];
        let rest = &text[colon + 1..];
        if kind == b"capture" {
            return TransportAddress::of(AddressKind::Capture, rest);
        }
        if kind == b"device" {
            return TransportAddress::of(AddressKind::Device, rest);
        }
        if kind == b"gpio-chip" || kind == b"i2c-bus" || kind == b"spi-device" || kind == b"tap" {
            return Err(
                Error::of(ExitStatus::Refused, &[b"`", kind, b":` is not a transport"])
                    .with_help(TRANSPORTS),
            );
        }
        if kind == b"program" {
            return TransportAddress::of(AddressKind::Program, rest);
        }
        if kind == b"tcp" {
            return TransportAddress::of(AddressKind::Tcp, rest);
        }
        if kind == b"tcp-listen" {
            return listen_host(AddressKind::TcpListen, text, rest);
        }
        if kind == b"unix" {
            return TransportAddress::of(AddressKind::Unix, rest);
        }
        if kind == b"unix-listen" {
            return TransportAddress::of(AddressKind::UnixListen, rest);
        }
        if kind == b"usbip-listen" {
            return listen_host(AddressKind::UsbipListen, text, rest);
        }
        if kind == b"websocket" {
            return TransportAddress::of(AddressKind::Websocket, rest);
        }
        if kind == b"websocket-listen" {
            return listen_host(AddressKind::WebsocketListen, text, rest);
        }
        TransportAddress::of(AddressKind::File, text)
    }
}

pub fn find(text: &[u8], byte: u8) -> Option<usize> {
    let mut index = 0;
    while index < text.len() {
        if text[index] == byte {
            return Some(index);
        }
        index += 1;
    }
    None
}

pub fn find_last(text: &[u8], byte: u8) -> Option<usize> {
    let mut index = text.len();
    while index > 0 {
        index -= 1;
        if text[index] == byte {
            return Some(index);
        }
    }
    None
}

fn listen_host(kind: AddressKind, whole: &[u8], rest: &[u8]) -> Result<TransportAddress, Error> {
    let mut buffer = [0u8; ADDRESS_LIMIT];
    let mut length = 0;
    if find(rest, b':').is_none() {
        let prefix = b"127.0.0.1:";
        buffer[..prefix.len()].copy_from_slice(prefix);
        length = prefix.len();
    }
    if length + rest.len() > ADDRESS_LIMIT {
        return Err(Error::refused(b"a transport address is over 512 bytes"));
    }
    buffer[length..length + rest.len()].copy_from_slice(rest);
    length += rest.len();
    let address = &buffer[..length];
    let host = match find_last(address, b':') {
        Some(colon) => &address[..colon],
        None => b"" as &[u8],
    };
    if host != b"127.0.0.1" && host != b"localhost" && host != b"[::1]" {
        return Err(Error::of(
            ExitStatus::Refused,
            &[
                b"`",
                whole,
                b"` listens on `",
                host,
                b"`, which is not a loopback address",
            ],
        )
        .with_help(b"a `-listen` transport accepts loopback connections only"));
    }
    TransportAddress::of(kind, address)
}
