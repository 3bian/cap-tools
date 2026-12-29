// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::file::File;
use crate::system::system::System;
use crate::window::input::Input;
use crate::window::output::Output;

use super::error::Error;
use super::limits::Limits;
use super::nodes::Nodes;
use super::printer::Printer;
use super::reader::Reader;

pub struct Filter {
    pub reader: Reader,
    pub nodes: Nodes,
    pub output: Output,
    pub printer: Printer,
    pub forms: u64,
}

impl Filter {
    pub fn finish(&mut self, system: &mut System) -> Result<(), Error> {
        self.nodes.finish(system);
        self.reader.input.finish();
        match self.output.finish(system) {
            Ok(_) => Ok(()),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub fn new(
        system: &mut System,
        directory: &[u8],
        input: File,
        spill: Option<File>,
        output: File,
        pages: u32,
    ) -> Result<Filter, Error> {
        let input = match Input::new(system, input, spill, pages) {
            Ok(i) => i,
            Err(e) => return Err(Error::Window(e)),
        };
        let output = match Output::new(system, output, pages) {
            Ok(o) => o,
            Err(e) => return Err(Error::Window(e)),
        };
        let nodes = Nodes::new(system, directory, pages)?;
        Ok(Filter {
            reader: Reader::new(input, 0, Limits::new()),
            nodes,
            output,
            printer: Printer::new(),
            forms: 0,
        })
    }

    pub fn next(&mut self, system: &mut System) -> Result<bool, Error> {
        let more = self.reader.run(system, &mut self.nodes)?;
        if more {
            self.forms += 1;
        }
        Ok(more)
    }

    pub fn run(&mut self, system: &mut System) -> Result<(), Error> {
        while self.next(system)? {
            self.write(system)?;
        }
        self.write(system)
    }

    pub fn write(&mut self, system: &mut System) -> Result<(), Error> {
        self.printer
            .source(system, &mut self.nodes, &mut self.output)
    }
}
