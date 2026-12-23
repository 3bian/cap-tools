// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

unsafe extern "C" {
    fn cheriot_random_byte() -> u8;
    fn cheriot_print_result(input: i32, len: u32, sum: u32);
}

#[unsafe(no_mangle)]
pub extern "C" fn do_it(input: i32) -> u32 {
    let mut n: u32 = 0;
    if input < 0 {
        let mut seed: u32 = 0;
        let mut k: u32 = 0;
        while k < 4 {
            let b = unsafe { cheriot_random_byte() } as u32;
            seed = seed.wrapping_mul(31).wrapping_add(b);
            k = k + 1;
        }
        n = (seed % 32) + 1;
    } else if input > 32 {
        n = 32;
    } else {
        n = input as u32;
    }

    let mut squares: [u32; 32] = [0; 32];
    let mut i: usize = 0;
    while i < n as usize {
        let v = (i as u32) + 1;
        squares[i] = v.wrapping_mul(v);
        i = i + 1;
    }

    let mut sum: u32 = 0;
    let mut j: usize = 0;
    while j < n as usize {
        sum = sum.wrapping_add(squares[j]);
        j = j + 1;
    }

    unsafe {
        cheriot_print_result(input, n, sum);
    }
    sum % 1000
}
