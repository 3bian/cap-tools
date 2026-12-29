// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::super::message::Message;

pub struct Bad {
    pub node: u32,
    pub message: Message,
}
