// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// What the code runs on (`--environment`): the `hosted`, `freestanding`
/// and `kernel` features of draft section 7.2.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Freestanding,
    Hosted,
    Kernel,
}

impl Environment {
    pub fn parse(text: &[u8]) -> Option<Environment> {
        match text {
            b"hosted" => Some(Environment::Hosted),
            b"freestanding" => Some(Environment::Freestanding),
            b"kernel" => Some(Environment::Kernel),
            _ => None,
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            Environment::Freestanding => b"freestanding",
            Environment::Hosted => b"hosted",
            Environment::Kernel => b"kernel",
        }
    }
}
