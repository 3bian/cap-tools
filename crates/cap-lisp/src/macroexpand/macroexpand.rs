// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod fault;
pub mod macros;

use cap_common::lisp::error::Error;

pub use crate::macroexpand::macroexpand::fault::Fault;
pub use crate::macroexpand::macroexpand::macros::Macros;
use crate::shape::message::Message;
use crate::shape::shape::NAME_BYTES;
use crate::shape::word::WORD;
use crate::shape::word::Word;

pub const ARGS: usize = 256;
pub const ATOM: usize = 4096;
pub const PARAMS: usize = 16;

const BINDERS: usize = 32;
const EXPANSION: usize = 2 + NAME_BYTES + 16;
const FROM_TEMPLATE: u32 = 1 << 31;
const MACRO: usize = 16 + PARAMS * (1 + WORD);
const PLAIN: u8 = 0;
const RECORD: usize = 72;
const SPLICE: u8 = 2;
const UNQUOTE: u8 = 1;

struct Call {
    node: u32,
    args: [u32; ARGS],
    count: usize,
    id: u32,
}

struct Definition {
    first: u64,
    count: u32,
    params: [Word; PARAMS],
    param_count: usize,
    body: bool,
}

impl Definition {
    fn param(&self, word: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.param_count {
            if self.params[i].get() == word {
                return Some(i);
            }
            i += 1;
        }
        None
    }
}

fn fault(code: &'static [u8], node: u32, parts: &[&[u8]]) -> Option<Fault> {
    let mut message = Message::new();
    let mut i = 0;
    while i < parts.len() {
        message.put(parts[i]);
        i += 1;
    }
    Some(Fault {
        code,
        node,
        message,
    })
}

fn window(e: cap_common::window::error::Error) -> Error {
    Error::Window(e)
}
