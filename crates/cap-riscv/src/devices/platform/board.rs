// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;
use crate::error::codes;

use super::IBEX_RAM;
use super::IBEX_SHADOW;
use super::RAM;
use super::SHADOW;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Board {
    Default,
    IbexSafeSimulator,
}

impl Board {
    pub fn parse(text: &[u8]) -> Result<Board, Error> {
        if text == b"default" || text == b"sail" {
            Ok(Board::Default)
        } else if text == b"ibex-safe-simulator" || text == b"ibex" {
            Ok(Board::IbexSafeSimulator)
        } else {
            Err(Error::refused(b"unknown `--board` value")
                .with_code(codes::FLAG_VALUE)
                .with_help(b"use `default` or `ibex-safe-simulator`"))
        }
    }

    pub fn ram_base(self) -> u64 {
        match self {
            Board::Default => RAM,
            Board::IbexSafeSimulator => IBEX_RAM,
        }
    }

    pub fn shadow_base(self) -> u64 {
        match self {
            Board::Default => SHADOW,
            Board::IbexSafeSimulator => IBEX_SHADOW,
        }
    }
}
