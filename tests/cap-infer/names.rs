// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_infer::codec::{NAME_WIDTH, put_name, take_name};
use cap_infer::text::{NAME, Name, ShortName};

#[test]
fn a_long_name_survives_a_record() {
    let text = vec![b'n'; NAME];
    let name = Name::from(&text).unwrap();
    assert!(Name::from(&vec![b'n'; NAME + 1]).is_none());
    let mut b = vec![0u8; NAME_WIDTH + 3];
    put_name(&mut b, 3, &name);
    let back = take_name(&b, 3);
    assert_eq!(back.length, NAME);
    assert!(back == name);
}

#[test]
fn short_names_convert_both_ways() {
    let long = Name::from(&[b'x'; 65]).unwrap();
    assert!(long.short().is_none());
    assert!(long.short_or_empty().is_empty());
    let fits = Name::from(b"struct.point").unwrap();
    let s = fits.short().unwrap();
    assert!(s.is(b"struct.point"));
    assert!(s.name() == fits);
    assert!(ShortName::from(&[b'y'; 64]).is_some());
}
