// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;
use crate::text::number::signed_wide;
use crate::window::output::Output;

use super::error::Error;

pub const DEPTH: usize = 64;

pub struct Emitter {
    depth: usize,
    spaced: bool,
    marked: usize,
    closers: [u8; DEPTH],
}

impl Emitter {
    pub fn atom(
        &mut self,
        system: &mut System,
        out: &mut Output,
        text: &[u8],
    ) -> Result<(), Error> {
        self.space(system, out)?;
        out.write(system, text).map_err(window)?;
        self.spaced = true;
        Ok(())
    }

    pub fn close(&mut self, system: &mut System, out: &mut Output) -> Result<(), Error> {
        if self.depth == 0 {
            return Err(Error::BadToken);
        }
        self.depth -= 1;
        out.write(system, &[self.closers[self.depth]])
            .map_err(window)?;
        self.spaced = true;
        if self.depth == 0 {
            out.write(system, b"\n").map_err(window)?;
            self.spaced = false;
        }
        Ok(())
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn finish(&mut self, system: &mut System, out: &mut Output) -> Result<(), Error> {
        while self.depth > self.marked {
            self.close(system, out)?;
        }
        Ok(())
    }

    pub fn loc(
        &mut self,
        system: &mut System,
        out: &mut Output,
        file: &[u8],
        line: u64,
        column: u64,
    ) -> Result<(), Error> {
        self.open(system, out)?;
        self.atom(system, out, b"loc")?;
        self.text(system, out, file)?;
        self.number(system, out, line as i128)?;
        self.number(system, out, column as i128)?;
        self.close(system, out)
    }

    pub fn mark(&mut self) -> usize {
        self.marked = self.depth;
        self.depth
    }

    pub fn new() -> Emitter {
        Emitter {
            depth: 0,
            spaced: false,
            marked: 0,
            closers: [b')'; DEPTH],
        }
    }

    pub fn number(
        &mut self,
        system: &mut System,
        out: &mut Output,
        value: i128,
    ) -> Result<(), Error> {
        let mut digits = [0u8; 40];
        let n = signed_wide(value, &mut digits);
        self.atom(system, out, &digits[..n])
    }

    pub fn open(&mut self, system: &mut System, out: &mut Output) -> Result<(), Error> {
        self.open_with(system, out, b'(', b')')
    }

    pub fn open_map(&mut self, system: &mut System, out: &mut Output) -> Result<(), Error> {
        self.open_with(system, out, b'{', b'}')
    }

    pub fn open_vector(&mut self, system: &mut System, out: &mut Output) -> Result<(), Error> {
        self.open_with(system, out, b'[', b']')
    }

    pub fn text(
        &mut self,
        system: &mut System,
        out: &mut Output,
        text: &[u8],
    ) -> Result<(), Error> {
        self.space(system, out)?;
        out.write(system, b"\"").map_err(window)?;
        let mut i = 0;
        while i < text.len() {
            if text[i] == b'"' || text[i] == b'\\' {
                out.write(system, b"\\").map_err(window)?;
            }
            out.write(system, &text[i..i + 1]).map_err(window)?;
            i += 1;
        }
        out.write(system, b"\"").map_err(window)?;
        self.spaced = true;
        Ok(())
    }

    pub fn wrap(
        &mut self,
        system: &mut System,
        out: &mut Output,
        bytes: &[u8],
    ) -> Result<(), Error> {
        self.atom(system, out, bytes)
    }

    fn open_with(
        &mut self,
        system: &mut System,
        out: &mut Output,
        open: u8,
        close: u8,
    ) -> Result<(), Error> {
        if self.depth == DEPTH {
            return Err(Error::BadToken);
        }
        self.space(system, out)?;
        out.write(system, &[open]).map_err(window)?;
        self.closers[self.depth] = close;
        self.depth += 1;
        self.spaced = false;
        Ok(())
    }

    fn space(&mut self, system: &mut System, out: &mut Output) -> Result<(), Error> {
        if self.spaced {
            out.write(system, b" ").map_err(window)?;
        }
        Ok(())
    }
}

fn window(e: crate::window::error::Error) -> Error {
    Error::Window(e)
}
