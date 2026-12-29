// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;
use crate::window::error::Error;

use super::bytes::Bytes;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Text {
    pub start: u64,
    pub length: u64,
}

impl Text {
    pub fn add(
        &mut self,
        system: &mut System,
        bytes: &mut Bytes,
        piece: &[u8],
    ) -> Result<(), Error> {
        if self.length == 0 {
            self.start = bytes.length();
        }
        bytes.add(system, piece)?;
        self.length += piece.len() as u64;
        Ok(())
    }

    pub fn equals(
        self,
        system: &mut System,
        bytes: &mut Bytes,
        other: &[u8],
    ) -> Result<bool, Error> {
        if self.length != other.len() as u64 {
            return Ok(false);
        }
        let mut i = 0;
        while i < other.len() {
            if bytes.get(system, self.start + i as u64)? != other[i] {
                return Ok(false);
            }
            i += 1;
        }
        Ok(true)
    }

    pub fn length(self) -> u64 {
        self.length
    }

    pub fn new(start: u64, length: u64) -> Text {
        Text { start, length }
    }
}
