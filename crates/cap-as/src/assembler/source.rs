// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use crate::syntax::gnu::Gnu;
use crate::syntax::reader::Reader;

pub struct Source {
    pub lisp: Option<Reader>,
    pub gnu: Gnu,
    pub gnu_input: bool,
    pub replayable: bool,
    pub window: u64,
}

impl Source {
    pub fn finish(&mut self, system: &mut System) {
        if let Some(r) = &mut self.lisp {
            r.finish(system);
        }
        self.gnu.finish(system);
    }
}
