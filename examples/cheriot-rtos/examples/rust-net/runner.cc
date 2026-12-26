// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// CHERIoT-RTOS networking compartment calling Base Rust packet checksum logic (OS-012).

#include <compartment.h>
#include <debug.hh>
#include <stdint.h>

using Debug = ConditionalDebug<true, "CHERIoT Rust Net">;

extern "C" uint16_t rust_ipv4_checksum(const uint16_t *words);

int __cheri_compartment("rust_net") run()
{
	static const uint16_t hdr[10] = {
	  0x4500u, 0x003cu, 0x1c46u, 0x4000u, 0x4006u,
	  0x0000u, 0xac10u, 0x0a63u, 0xac10u, 0x0a0cu,
	};
	uint16_t csum = rust_ipv4_checksum(hdr);
	Debug::log("Rust IPv4 header checksum = 0x{}", csum);
	return (csum == 0xb1e6u) ? 0 : 1;
}
