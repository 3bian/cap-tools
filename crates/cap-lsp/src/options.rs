// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod usage;

use cap_common::options::arguments::Arguments;
use cap_common::options::common::Common;
use cap_common::options::flag::Flag;
use cap_common::options::takes::Takes;
use cap_common::system::system::System;

pub use crate::options::usage::Usage;

pub static FLAGS: [Flag; 1] = [Flag::new(
    b"--stdio",
    Takes::Nothing,
    b"",
    b"serve JSON-RPC Language Server Protocol over stdio (default)",
)];

pub struct Options {
    pub common: Common,
    pub stdio: bool,
}

impl Options {
    pub fn new() -> Options {
        Options {
            common: Common::new(),
            stdio: true,
        }
    }

    #[allow(clippy::result_large_err)]
    pub fn parse(&mut self, system: &mut System, arguments: &mut Arguments) -> Result<(), Usage> {
        loop {
            match arguments.next(system) {
                Ok(false) => return Ok(()),
                Ok(true) => {}
                Err(code) => return Err(Usage::new(code, &[arguments.value()])),
            }
            match self.common.parse(arguments) {
                Ok(true) => continue,
                Ok(false) => {}
                Err(code) => return Err(Usage::new(code, &[arguments.value()])),
            }
            let flag: &[u8] = match arguments.flag() {
                Some(f) => f.name,
                None => b"",
            };
            let v = arguments.value();
            if flag == b"--stdio" {
                self.stdio = true;
            } else if flag.is_empty() {
                return Err(Usage::new(b"C002", &[v]));
            } else {
                return Err(Usage::new(b"C002", &[flag, b" ", v]));
            }
        }
    }
}
