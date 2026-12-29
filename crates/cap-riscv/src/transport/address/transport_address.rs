// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::byte_stream::ByteStream;

use crate::cli::ExitStatus;
use crate::error::Error;

use super::address_kind::AddressKind;
use super::{ADDRESS_LIMIT, TRANSPORTS, find, find_last};

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct TransportAddress {
    pub kind: AddressKind,
    text: [u8; ADDRESS_LIMIT],
    length: usize,
}

impl TransportAddress {
    pub fn carries_messages(&self) -> bool {
        match self.kind {
            AddressKind::Program
            | AddressKind::Tcp
            | AddressKind::TcpListen
            | AddressKind::Unix
            | AddressKind::UnixListen
            | AddressKind::Websocket
            | AddressKind::WebsocketListen => true,
            _ => false,
        }
    }

    pub fn is_host_device(&self) -> bool {
        self.kind == AddressKind::Capture || self.kind == AddressKind::UsbipListen
    }

    pub fn is_live(&self) -> bool {
        match self.kind {
            AddressKind::Device
            | AddressKind::Terminal
            | AddressKind::UsbipListen
            | AddressKind::Websocket
            | AddressKind::WebsocketListen => true,
            _ => false,
        }
    }

    pub fn parse(text: &[u8]) -> Result<TransportAddress, Error> {
        let mut stream = ByteStream::new(text);
        TransportAddress::parse_address(text, &mut stream)
    }

    pub fn text(&self) -> &[u8] {
        &self.text[..self.length]
    }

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

    fn parse_address(whole: &[u8], stream: &mut ByteStream<'_>) -> Result<TransportAddress, Error> {
        if let Some(addr) = TransportAddress::parse_terminal(stream)? {
            return Ok(addr);
        }
        if let Some(addr) = TransportAddress::parse_stdio(stream)? {
            return Ok(addr);
        }
        if let Some(addr) = TransportAddress::parse_prefixed_address(whole, stream)? {
            return Ok(addr);
        }
        TransportAddress::parse_file_path(whole, stream)
    }

    fn parse_file_path(
        whole: &[u8],
        stream: &mut ByteStream<'_>,
    ) -> Result<TransportAddress, Error> {
        let _ = stream.advance(stream.remaining_len());
        TransportAddress::of(AddressKind::File, whole)
    }

    fn parse_listen_endpoint(
        kind: AddressKind,
        whole: &[u8],
        stream: &mut ByteStream<'_>,
    ) -> Result<TransportAddress, Error> {
        let rest = stream.remaining();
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
        let mut host_stream = ByteStream::new(host);
        if !TransportAddress::parse_loopback_host(&mut host_stream) {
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
        let _ = stream.advance(rest.len());
        TransportAddress::of(kind, address)
    }

    fn parse_loopback_host(stream: &mut ByteStream<'_>) -> bool {
        let mark = *stream;
        if (stream.eat(b"127.0.0.1") || stream.eat(b"localhost") || stream.eat(b"[::1]"))
            && stream.is_empty()
        {
            return true;
        }
        *stream = mark;
        false
    }

    fn parse_payload(
        kind: AddressKind,
        whole: &[u8],
        stream: &mut ByteStream<'_>,
    ) -> Result<TransportAddress, Error> {
        match kind {
            AddressKind::TcpListen | AddressKind::UsbipListen | AddressKind::WebsocketListen => {
                TransportAddress::parse_listen_endpoint(kind, whole, stream)
            }
            _ => {
                let rest = stream.remaining();
                let _ = stream.advance(rest.len());
                TransportAddress::of(kind, rest)
            }
        }
    }

    fn parse_prefixed_address(
        whole: &[u8],
        stream: &mut ByteStream<'_>,
    ) -> Result<Option<TransportAddress>, Error> {
        let mark = *stream;
        let prefix = stream.take_while(is_not_colon);
        if !stream.eat_byte(b':') {
            *stream = mark;
            return Ok(None);
        }
        if prefix == b"gpio-chip"
            || prefix == b"i2c-bus"
            || prefix == b"spi-device"
            || prefix == b"tap"
        {
            return Err(
                Error::of(ExitStatus::Refused, &[b"`", prefix, b":` is not a transport"])
                    .with_help(TRANSPORTS),
            );
        }
        let mut scheme_stream = ByteStream::new(prefix);
        match TransportAddress::parse_scheme(&mut scheme_stream) {
            Some(kind) => Ok(Some(TransportAddress::parse_payload(kind, whole, stream)?)),
            None => {
                *stream = mark;
                Ok(None)
            }
        }
    }

    fn parse_scheme(stream: &mut ByteStream<'_>) -> Option<AddressKind> {
        let mark = *stream;
        let kind = if stream.eat(b"capture") {
            Some(AddressKind::Capture)
        } else if stream.eat(b"device") {
            Some(AddressKind::Device)
        } else if stream.eat(b"program") {
            Some(AddressKind::Program)
        } else if stream.eat(b"tcp-listen") {
            Some(AddressKind::TcpListen)
        } else if stream.eat(b"tcp") {
            Some(AddressKind::Tcp)
        } else if stream.eat(b"unix-listen") {
            Some(AddressKind::UnixListen)
        } else if stream.eat(b"unix") {
            Some(AddressKind::Unix)
        } else if stream.eat(b"usbip-listen") {
            Some(AddressKind::UsbipListen)
        } else if stream.eat(b"websocket-listen") {
            Some(AddressKind::WebsocketListen)
        } else if stream.eat(b"websocket") {
            Some(AddressKind::Websocket)
        } else {
            None
        };
        if let Some(k) = kind
            && stream.is_empty()
        {
            return Some(k);
        }
        *stream = mark;
        None
    }

    fn parse_stdio(stream: &mut ByteStream<'_>) -> Result<Option<TransportAddress>, Error> {
        let mark = *stream;
        if (stream.eat(b"stdio") || stream.eat(b"-")) && stream.is_empty() {
            return Ok(Some(TransportAddress::of(AddressKind::Stdio, b"")?));
        }
        *stream = mark;
        Ok(None)
    }

    fn parse_terminal(stream: &mut ByteStream<'_>) -> Result<Option<TransportAddress>, Error> {
        let mark = *stream;
        if stream.eat(b"/dev/tty") && stream.is_empty() {
            return Ok(Some(TransportAddress::of(AddressKind::Terminal, b"")?));
        }
        *stream = mark;
        Ok(None)
    }
}

fn is_not_colon(b: u8) -> bool {
    b != b':'
}
