// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT
//
// Base Rust spatial bounds & borrowing safety demo on CHERIoT-RTOS (OS-012).

fn sum_bounded(buf: &[u32; 8], count: usize) -> u32 {
    let limit = if count > buf.len() { buf.len() } else { count };
    let mut total: u32 = 0;
    let mut i: usize = 0;
    while i < limit {
        total = total.wrapping_add(buf[i]);
        i = i + 1;
    }
    total
}

fn fill_bounded(buf: &mut [u32; 8], base: u32) {
    let mut i: usize = 0;
    while i < buf.len() {
        buf[i] = base.wrapping_add(i as u32);
        i = i + 1;
    }
}

#[compartment = "rust_safety"]
#[entry]
#[unsafe(no_mangle)]
pub extern "C" fn run() -> i32 {
    let mut data: [u32; 8] = [0; 8];
    fill_bounded(&mut data, 10);
    let total = sum_bounded(&data, 16);
    if total == 108 { 0 } else { 1 }
}
