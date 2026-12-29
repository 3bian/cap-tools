// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::access::Access;
use crate::system::system::System;
use crate::window::input::Input;

use super::error::Error;
use super::limits::Limits;
use super::reader::Reader;

pub struct Builtin {}

impl Builtin {
    pub fn open(system: &mut System, directory: &[u8], bytes: &[u8]) -> Result<Reader, Error> {
        let file = match system.open(directory, Access::Temporary) {
            Ok(f) => f,
            Err(e) => return Err(Error::Window(crate::window::error::Error::System(e))),
        };
        if let Err(e) = system.write(file, bytes) {
            return Err(Error::Window(crate::window::error::Error::System(e)));
        }
        if let Err(e) = system.seek(file, 0) {
            return Err(Error::Window(crate::window::error::Error::System(e)));
        }
        let input = match Input::new(system, file, None, 2) {
            Ok(i) => i,
            Err(e) => return Err(Error::Window(e)),
        };
        Ok(Reader::new(input, 0, Limits::new()))
    }
}
