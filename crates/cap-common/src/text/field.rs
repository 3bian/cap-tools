// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub struct Field {}

impl Field {
    pub fn big(bytes: &[u8], at: usize, width: usize) -> u64 {
        let mut value = 0u64;
        let mut i = 0;
        while i < width {
            value = (value << 8) | bytes[at + i] as u64;
            i += 1;
        }
        value
    }

    pub fn fits(value: u64, width: usize) -> bool {
        width >= 8 || value >> (8 * width) == 0
    }

    pub fn get(bytes: &[u8], at: usize, width: usize) -> u64 {
        let mut value = 0u64;
        let mut i = width;
        while i > 0 {
            i -= 1;
            value = (value << 8) | bytes[at + i] as u64;
        }
        value
    }

    pub fn set(bytes: &mut [u8], at: usize, width: usize, value: u64) {
        let mut i = 0;
        while i < width {
            bytes[at + i] = (value >> (8 * i)) as u8;
            i += 1;
        }
    }

    pub fn get32(bytes: &[u8], at: usize) -> u32 {
        Field::get(bytes, at, 4) as u32
    }

    pub fn get64(bytes: &[u8], at: usize) -> u64 {
        Field::get(bytes, at, 8)
    }

    pub fn put32(bytes: &mut [u8], at: usize, value: u32) {
        Field::set(bytes, at, 4, value as u64);
    }

    pub fn put64(bytes: &mut [u8], at: usize, value: u64) {
        Field::set(bytes, at, 8, value);
    }

    pub fn set_big(bytes: &mut [u8], at: usize, width: usize, value: u64) {
        let mut i = 0;
        while i < width {
            bytes[at + i] = (value >> (8 * (width - 1 - i))) as u8;
            i += 1;
        }
    }
}
