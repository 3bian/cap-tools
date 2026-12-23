// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#include <compartment.h>
#include <debug.hh>
#include <fail-simulator-on-error.h>
#include <stdint.h>

using Debug = ConditionalDebug<true, "CHERIoT Rust">;

extern "C" uint32_t do_it(int32_t input);

static uint16_t lfsr = 0xACE1u;

extern "C" uint8_t cheriot_random_byte()
{
	uint16_t bit = ((lfsr >> 0) ^ (lfsr >> 2) ^ (lfsr >> 3) ^ (lfsr >> 5)) & 1u;
	lfsr = static_cast<uint16_t>((lfsr >> 1) | (bit << 15));
	return static_cast<uint8_t>(lfsr & 0xFFu);
}

extern "C" void cheriot_print_result(int32_t input, uint32_t len, uint32_t sum)
{
	Debug::log("Rust: received {}, built array of length {}, sum of squares = {}",
	           input,
	           len,
	           sum);
}

int __cheri_compartment("hello_rust") run()
{
	uint32_t res = do_it(-10);
	Debug::log("CHERIoT Rust compartment returned {}", res);
	return 0;
}
