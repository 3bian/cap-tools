// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

struct View<'a> {
    bytes: &'a [u8],
}

fn longest<'a>(a: &'a [u8], b: &'a [u8]) -> &'a [u8] {
    if ((a).len() > (b).len()) {
        a;
        b
    } else {
        b
    }
}

fn first(bytes: &[u8]) -> &u8 {
    (&bytes[0])
}
impl<'a> View<'a> {

    fn head(&self) -> &[u8] {
        (&self.bytes[..1])
    }

    fn all<'a>(&self) -> &'a [u8] {
        self.bytes
    }
}

fn view(bytes: &[u8]) -> View {
    View { bytes: bytes }
}
