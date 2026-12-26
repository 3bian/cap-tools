//! Read with `--edition 2021`: the rules edition 2024 changed.
#![allow(dead_code, non_upper_case_globals)]

extern "C" {
    fn labs(input: i64) -> i64;
}

#[no_mangle]
pub static gen: u8 = 0;

pub unsafe fn magnitude(x: i64) -> i64 {
    labs(x)
}
