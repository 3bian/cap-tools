// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::sealed_socket_cap::SealedSocketCap;

pub struct NetworkStackPolicy<'a> {
    pub tcpip_owner: &'a [u8],
    pub firewall_owner: &'a [u8],
    pub ethernet_mmio_owners: &'a [&'a [u8]],
    pub sockets: &'a [SealedSocketCap<'a>],
    pub allowed_ports: &'a [u16],
}
