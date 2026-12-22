// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::language::Language;

pub fn string_byte(target: Language, b: u8, out: &mut [u8; 4]) -> usize {
    match target {
        Language::Rust => {
            let named = match b {
                b'"' => b'"',
                b'\\' => b'\\',
                b'\n' => b'n',
                b'\t' => b't',
                b'\r' => b'r',
                0x20..=0x7e => {
                    out[0] = b;
                    return 1;
                }
                _ => {
                    let h = b"0123456789abcdef";
                    out[0] = b'\\';
                    out[1] = b'x';
                    out[2] = h[(b >> 4) as usize];
                    out[3] = h[(b & 15) as usize];
                    return 4;
                }
            };
            out[0] = b'\\';
            out[1] = named;
            2
        }
        _ => match b {
            b'"' | b'\\' => {
                out[0] = b'\\';
                out[1] = b;
                2
            }
            0x20..=0x7e if b != b'?' => {
                out[0] = b;
                1
            }
            _ => {
                out[0] = b'\\';
                out[1] = b'0' + (b >> 6);
                out[2] = b'0' + ((b >> 3) & 7);
                out[3] = b'0' + (b & 7);
                4
            }
        },
    }
}
