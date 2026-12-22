// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;

use cap_query::problem::{Problem, window};

const PAGES: u32 = 4;

pub struct Data {
    reader: Reader,
    pub nodes: Nodes,
    file: File,
}

impl Data {
    pub fn open(system: &mut System, path: &[u8], directory: &[u8]) -> Result<Data, Problem> {
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(Problem::new(b"C006", &[b"cannot open `", path, b"`"])),
        };
        let input = match Input::new(system, file, None, PAGES) {
            Ok(i) => i,
            Err(e) => {
                system.close(file);
                return Err(window(e));
            }
        };
        let nodes = match Nodes::new(system, directory, PAGES) {
            Ok(n) => n,
            Err(e) => {
                system.close(file);
                return Err(Problem::lisp(e));
            }
        };
        Ok(Data {
            reader: Reader::new(input, 0, Limits::new()),
            nodes,
            file,
        })
    }

    pub fn next(&mut self, system: &mut System) -> Result<bool, Problem> {
        match self.reader.run(system, &mut self.nodes) {
            Ok(more) => Ok(more),
            Err(e) => Err(Problem::lisp(e)),
        }
    }

    pub fn close(&mut self, system: &mut System) {
        self.nodes.finish(system);
        self.reader.input.finish();
        system.close(self.file);
    }

    pub fn get(&mut self, system: &mut System, index: u32) -> Result<Node, Problem> {
        match self.nodes.get(system, index) {
            Ok(n) => Ok(n),
            Err(e) => Err(Problem::lisp(e)),
        }
    }

    pub fn child(
        &mut self,
        system: &mut System,
        index: u32,
        n: u32,
    ) -> Result<Option<Node>, Problem> {
        let node = self.get(system, index)?;
        if node.kind != Kind::List {
            return Ok(None);
        }
        let mut at = node.first;
        let mut i = 0;
        while at != NO_NODE {
            let c = self.get(system, at)?;
            if i == n {
                return Ok(Some(c));
            }
            at = c.next;
            i += 1;
        }
        Ok(None)
    }

    pub fn text(
        &mut self,
        system: &mut System,
        node: &Node,
        out: &mut [u8],
    ) -> Result<Option<usize>, Problem> {
        if (node.kind != Kind::Symbol && node.kind != Kind::Text)
            || node.text_length as usize > out.len()
        {
            return Ok(None);
        }
        match self.nodes.text(system, node, out) {
            Ok(n) => Ok(Some(n)),
            Err(e) => Err(Problem::lisp(e)),
        }
    }

    pub fn head(
        &mut self,
        system: &mut System,
        index: u32,
        out: &mut [u8; 32],
    ) -> Result<usize, Problem> {
        match self.child(system, index, 0)? {
            Some(h) if h.kind == Kind::Symbol => match self.text(system, &h, out)? {
                Some(n) => Ok(n),
                None => Ok(0),
            },
            _ => Ok(0),
        }
    }
}
