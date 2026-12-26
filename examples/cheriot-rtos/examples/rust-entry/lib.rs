// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// Pure-Rust CHERIoT-RTOS compartment entry point (OS-012).

#[compartment = "rust_entry"]
#[entry]
#[unsafe(no_mangle)]
pub extern "C" fn run() -> i32 {
    let mut acc: u32 = 0;
    let mut i: u32 = 1;
    while i <= 10 {
        acc = acc.wrapping_add(i.wrapping_mul(i));
        i = i + 1;
    }
    if acc == 385 { 0 } else { 1 }
}
