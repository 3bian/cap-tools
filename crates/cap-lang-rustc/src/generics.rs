// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const BOUNDS: usize = 512;
pub const PARAMETERS: usize = 1024;

#[derive(Clone, Copy)]
pub struct Generics {
    pub own: [u8; PARAMETERS],
    pub own_length: usize,
    pub own_count: usize,
    pub outer: [u8; PARAMETERS],
    pub outer_length: usize,
    pub outer_count: usize,
    pub reading_impl: bool,
    pub instance: bool,
}

impl Generics {
    pub fn add_where(&mut self, name: &[u8], bounds: &[u8]) -> bool {
        let own = !self.reading_impl
            && add_where_in(&mut self.own, &mut self.own_length, name, bounds);
        own || add_where_in(&mut self.outer, &mut self.outer_length, name, bounds)
    }

    pub fn new() -> Generics {
        Generics {
            own: [0; PARAMETERS],
            own_length: 0,
            own_count: 0,
            outer: [0; PARAMETERS],
            outer_length: 0,
            outer_count: 0,
            reading_impl: false,
            instance: false,
        }
    }

    pub fn put(&mut self, text: &[u8]) -> bool {
        let (buffer, length) = if self.reading_impl {
            (&mut self.outer, &mut self.outer_length)
        } else {
            (&mut self.own, &mut self.own_length)
        };
        if *length + text.len() > PARAMETERS {
            return false;
        }
        buffer[*length..*length + text.len()].copy_from_slice(text);
        *length += text.len();
        true
    }
}

fn add_where_in(
    buffer: &mut [u8; PARAMETERS],
    length: &mut usize,
    name: &[u8],
    bounds: &[u8],
) -> bool {
    let element: &[u8] = b"(typename ";
    let n = *length;
    let mut i = 0;
    while i + element.len() + name.len() < n {
        let a = i + element.len();
        let b = a + name.len();
        if &buffer[i..a] == element
            && &buffer[a..b] == name
            && (buffer[b] == b' ' || buffer[b] == b')')
        {
            let (at, before, after): (usize, &[u8], &[u8]) = if buffer[b] == b')' {
                (b, b" {:rust/where ", b"}")
            } else {
                (b + 2, b":rust/where ", b", ")
            };
            let extra = before.len() + bounds.len() + after.len();
            if n + extra > PARAMETERS {
                return false;
            }
            buffer.copy_within(at..n, at + extra);
            buffer[at..at + before.len()].copy_from_slice(before);
            buffer[at + before.len()..at + before.len() + bounds.len()].copy_from_slice(bounds);
            buffer[at + before.len() + bounds.len()..at + extra].copy_from_slice(after);
            *length = n + extra;
            return true;
        }
        i += 1;
    }
    false
}
