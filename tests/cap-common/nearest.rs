// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::nearest::{distance, nearest};

#[test]
fn near_names_are_suggested() {
    let names: [&[u8]; 3] = [b"steps", b"cycles", b"timeout"];
    assert_eq!(nearest(b"step", &names), Some(0));
    assert_eq!(nearest(b"cycels", &names), Some(1));
    assert_eq!(nearest(b"zzz", &names), None);
    assert_eq!(distance(b"same", b"same"), 0);
    assert_eq!(distance(b"softcap", b"softcaps"), 1);
}
