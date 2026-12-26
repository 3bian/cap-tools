// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// Safe Base Rust IPv4 header checksum invoked by the CHERIoT networking compartment (OS-012).

#[unsafe(no_mangle)]
pub extern "C" fn rust_ipv4_checksum(words: &[u16; 10]) -> u16 {
    let mut sum: u32 = 0;
    let mut i: usize = 0;
    while i < 10 {
        let w = words[i] as u32;
        sum = sum.wrapping_add(w);
        i = i + 1;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFFu32) + (sum >> 16);
    }
    !(sum as u16)
}
