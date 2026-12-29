// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::input::Input;

use super::Finding;
use super::Scanner;
use super::token;

pub struct Checker {
    pub scanner: Scanner,
    pub next: usize,
}

impl Checker {
    pub fn new() -> Checker {
        Checker {
            scanner: Scanner::new(),
            next: 0,
        }
    }

    pub fn step(
        &mut self,
        system: &mut System,
        input: &mut Input,
        out: &mut [Finding],
    ) -> Option<usize> {
        let i = self.next;
        self.scanner.get(system, input, i)?;
        let mut count = 0;
        token(&mut self.scanner, system, input, i, out, &mut count);
        self.next += 1;
        Some(count)
    }
}
