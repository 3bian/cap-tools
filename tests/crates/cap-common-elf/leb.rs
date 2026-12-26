// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::leb::{MOST, read_signed, read_unsigned, write_signed, write_unsigned};

fn unsigned_back(bytes: &[u8]) -> u64 {
    let (mut value, mut shift) = (0u64, 0u32);
    for (k, &b) in bytes.iter().enumerate() {
        if read_unsigned(&mut value, &mut shift, b) {
            assert_eq!(k + 1, bytes.len());
        }
    }
    value
}

fn signed_back(bytes: &[u8]) -> i64 {
    let (mut value, mut shift) = (0i64, 0u32);
    for (k, &b) in bytes.iter().enumerate() {
        if read_signed(&mut value, &mut shift, b) {
            assert_eq!(k + 1, bytes.len());
        }
    }
    value
}

#[test]
fn dwarf_examples() {
    let mut out = [0u8; MOST];
    let n = write_unsigned(624485, &mut out);
    assert_eq!(&out[..n], &[0xe5, 0x8e, 0x26]);
    let n = write_signed(-123456, &mut out);
    assert_eq!(&out[..n], &[0xc0, 0xbb, 0x78]);
    let n = write_signed(-1, &mut out);
    assert_eq!(&out[..n], &[0x7f]);
    let n = write_signed(64, &mut out);
    assert_eq!(&out[..n], &[0xc0, 0x00]);
}

#[test]
fn writes_read_back() {
    let values: [i64; 7] = [0, 1, 127, 128, -64, -65, i64::MIN];
    let mut out = [0u8; MOST];
    for v in values {
        let n = write_signed(v, &mut out);
        assert_eq!(signed_back(&out[..n]), v);
        let n = write_unsigned(v as u64, &mut out);
        assert_eq!(unsigned_back(&out[..n]), v as u64);
    }
}
