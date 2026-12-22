// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::sha1::{Sha1, digest};

fn hex(bytes: &[u8; 20]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn known_digests() {
    assert_eq!(
        hex(&digest(b"")),
        "da39a3ee5e6b4b0d3255bfef95601890afd80709"
    );
    assert_eq!(
        hex(&digest(b"abc")),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(
        hex(&digest(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
    );
}

#[test]
fn pieces_give_the_same_digest() {
    let mut sha = Sha1::new();
    let chunk = [b'a'; 1000];
    for _ in 0..1000 {
        sha.update(&chunk);
    }
    assert_eq!(
        hex(&sha.finish()),
        "34aa973cd4c4daa4f61eeb2bdbad27316534016f"
    );
}
