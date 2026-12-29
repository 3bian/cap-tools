// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::shape::message::Message;

pub struct Fault {
    pub code: &'static [u8],
    pub node: u32,
    pub message: Message,
}
