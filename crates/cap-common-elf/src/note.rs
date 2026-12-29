// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::target::target::Target;

use crate::error::Error;
use crate::field::Field;

pub const DESCRIPTION: usize = 4096;
pub const NAME: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Note {
    description: [u8; DESCRIPTION],
    description_length: usize,
    pub kind: u32,
    name: [u8; NAME],
    name_length: usize,
}

impl Note {
    pub const CAP: &'static [u8] = b"Cap";
    pub const SECTION: &'static [u8] = b".note.cap.target";
    pub const TARGET: u32 = 1;

    pub fn description(&self) -> &[u8] {
        &self.description[..self.description_length]
    }

    pub fn is_target(&self) -> bool {
        self.name() == Note::CAP && self.kind == Note::TARGET
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }

    pub fn new(name: &[u8], kind: u32, description: &[u8]) -> Result<Note, Error> {
        if name.len() > NAME || description.len() > DESCRIPTION {
            return Err(Error::Limit);
        }
        let mut note = Note {
            description: [0; DESCRIPTION],
            description_length: description.len(),
            kind,
            name: [0; NAME],
            name_length: name.len(),
        };
        note.name[..name.len()].copy_from_slice(name);
        note.description[..description.len()].copy_from_slice(description);
        Ok(note)
    }

    pub fn read(bytes: &[u8]) -> Result<Note, Error> {
        if bytes.len() < 12 {
            return Err(Error::Format);
        }
        let name_size = Field::get(bytes, 0, 4) as usize;
        let description_size = Field::get(bytes, 4, 4) as usize;
        let kind = Field::get(bytes, 8, 4) as u32;
        if name_size > NAME + 1 || description_size > DESCRIPTION {
            return Err(Error::Limit);
        }
        if 12 + pad(name_size) + pad(description_size) > bytes.len() {
            return Err(Error::Format);
        }
        let name_length = if name_size == 0 {
            0
        } else {
            if bytes[12 + name_size - 1] != 0 {
                return Err(Error::Format);
            }
            name_size - 1
        };
        let at = 12 + pad(name_size);
        Note::new(
            &bytes[12..12 + name_length],
            kind,
            &bytes[at..at + description_size],
        )
    }

    pub fn size(&self) -> usize {
        let name_size = if self.name_length == 0 {
            0
        } else {
            self.name_length + 1
        };
        12 + pad(name_size) + pad(self.description_length)
    }

    pub fn target(target: &Target) -> Result<Note, Error> {
        let mut text = [0u8; DESCRIPTION];
        let n = target.write(&mut text);
        if n >= DESCRIPTION {
            return Err(Error::Limit);
        }
        Note::new(Note::CAP, Note::TARGET, &text[..n])
    }

    pub fn write(&self, out: &mut [u8]) -> Result<usize, Error> {
        let size = self.size();
        if out.len() < size {
            return Err(Error::Limit);
        }
        let mut i = 0;
        while i < size {
            out[i] = 0;
            i += 1;
        }
        let name_size = if self.name_length == 0 {
            0
        } else {
            self.name_length + 1
        };
        Field::set(out, 0, 4, name_size as u64);
        Field::set(out, 4, 4, self.description_length as u64);
        Field::set(out, 8, 4, self.kind as u64);
        out[12..12 + self.name_length].copy_from_slice(self.name());
        let at = 12 + pad(name_size);
        out[at..at + self.description_length].copy_from_slice(self.description());
        Ok(size)
    }
}

fn pad(n: usize) -> usize {
    (n + 3) & !3
}
