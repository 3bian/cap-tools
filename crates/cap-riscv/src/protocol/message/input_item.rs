// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum InputItem {
    Ended,
    Message(u16),
    Transport { chunk: u16, length: u16 },
    Mark,
}
