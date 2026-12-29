// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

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
