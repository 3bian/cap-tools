// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod early_inputs;

use cap_common::system::region;

use crate::error::Error;
pub use crate::runtime::early::early_inputs::EarlyInputs;

const ENTRY: usize = 24;
const FIRST: usize = 64 * 1024;
const PIECE: usize = 4096;

fn grow(old: u32, capacity: usize, used: usize, needed: usize) -> Result<(u32, usize), Error> {
    let mut size = if capacity < FIRST {
        FIRST
    } else {
        capacity * 2
    };
    while size < needed {
        size *= 2;
    }
    let new = match region::create(size) {
        Some(new) => new,
        None => {
            return Err(Error::internal(
                b"the region for inputs before cycle 0 could not grow",
            ));
        }
    };
    if capacity > 0 {
        let mut piece = [0u8; PIECE];
        let mut at = 0;
        while at < used {
            let mut count = used - at;
            if count > PIECE {
                count = PIECE;
            }
            let got = region::read(old, at, &mut piece[..count]);
            region::write(new, at, &piece[..got]);
            if got == 0 {
                break;
            }
            at += got;
        }
        region::free(old);
    }
    Ok((new, size))
}
