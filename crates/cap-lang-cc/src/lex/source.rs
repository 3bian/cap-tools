// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::input::Input;

use crate::error::Error;

pub const MEMORY: usize = 1024;

pub struct Source {
    pub input: Option<Input>,
    memory: [u8; MEMORY],
    memory_length: usize,
    offset: u64,
    pub line: u32,
    pub column: u32,
    pub line_shift: i64,
    pub file: u32,
}

impl Source {
    pub fn finish(&mut self) {
        if let Some(input) = &mut self.input {
            input.finish();
        }
    }

    pub fn memory(text: &[u8], file: u32) -> Result<Source, Error> {
        if text.len() > MEMORY {
            return Err(Error::new(
                b"R010",
                &[b"text to re-read is over 1024 bytes"],
            ));
        }
        let mut s = Source::new(None, file);
        s.memory[..text.len()].copy_from_slice(text);
        s.memory_length = text.len();
        Ok(s)
    }

    pub fn new(input: Option<Input>, file: u32) -> Source {
        Source {
            input,
            memory: [0; MEMORY],
            memory_length: 0,
            offset: 0,
            line: 1,
            column: 1,
            line_shift: 0,
            file,
        }
    }

    pub fn next(&mut self, system: &mut System) -> Result<Option<u8>, Error> {
        let b = self.peek(system)?;
        if let Some(c) = b {
            self.offset += 1;
            if c == b'\n' {
                self.line += 1;
                self.column = 1;
            } else {
                self.column += 1;
            }
        }
        Ok(b)
    }

    pub fn offset(&self) -> u64 {
        self.offset
    }

    pub fn peek(&mut self, system: &mut System) -> Result<Option<u8>, Error> {
        self.splice(system)?;
        self.raw(system, self.offset)
    }

    pub fn presumed(&self) -> u32 {
        let l = self.line as i64 + self.line_shift;
        if l < 1 { 1 } else { l as u32 }
    }

    pub fn second(&mut self, system: &mut System) -> Result<Option<u8>, Error> {
        self.splice(system)?;
        self.raw(system, self.offset + 1)
    }

    fn raw(&mut self, system: &mut System, offset: u64) -> Result<Option<u8>, Error> {
        match &mut self.input {
            Some(input) => match input.byte(system, offset) {
                Ok(b) => Ok(b),
                Err(e) => Err(Error::window(e)),
            },
            None => {
                if offset < self.memory_length as u64 {
                    Ok(Some(self.memory[offset as usize]))
                } else {
                    Ok(None)
                }
            }
        }
    }

    fn splice(&mut self, system: &mut System) -> Result<(), Error> {
        loop {
            if self.raw(system, self.offset)? != Some(b'\\') {
                return Ok(());
            }
            let skip = match self.raw(system, self.offset + 1)? {
                Some(b'\n') => 2,
                Some(b'\r') if self.raw(system, self.offset + 2)? == Some(b'\n') => 3,
                _ => return Ok(()),
            };
            self.offset += skip;
            self.line += 1;
            self.column = 1;
        }
    }
}
