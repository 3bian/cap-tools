// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind as Datum;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::reader::Reader as Lisp;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;

use crate::problem::{Problem, get, window};
use crate::sources::Sources;

use super::captures::Captures;
use super::{ATOM, PAGES, variable};

pub struct Matcher {
    reader: Option<Lisp>,
    file: Option<File>,
    unit: usize,
    pub nodes: Nodes,
}

impl Matcher {
    pub fn bytes(
        &mut self,
        system: &mut System,
        sources: &Sources,
        unit: usize,
        start: u64,
        out: &mut [u8],
    ) -> Result<usize, Problem> {
        self.open(system, sources, unit)?;
        let reader = match self.reader.as_mut() {
            Some(r) => r,
            None => return Err(Problem::system()),
        };
        match reader
            .input
            .history(system, start, start + out.len() as u64, out)
        {
            Ok(n) => Ok(n),
            Err(e) => Err(window(e)),
        }
    }

    fn close(&mut self, system: &mut System) {
        if let Some(mut r) = self.reader.take() {
            r.input.finish();
        }
        if let Some(f) = self.file.take() {
            system.close(f);
        }
        self.unit = usize::MAX;
    }

    pub fn finish(&mut self, system: &mut System) {
        self.close(system);
        self.nodes.finish(system);
    }

    pub fn forget(&mut self, system: &mut System) {
        self.close(system);
    }

    pub fn matches(
        &mut self,
        system: &mut System,
        pattern: &mut Nodes,
        p: u32,
        t: u32,
        captures: &mut Captures,
    ) -> Result<bool, Problem> {
        let pn = get(system, pattern, p)?;
        let tn = get(system, &mut self.nodes, t)?;
        match variable(system, pattern, &pn)? {
            2 => return Ok(true),
            1 => {
                let mut name = [0u8; 32];
                let n = match pattern.text(system, &pn, &mut name) {
                    Ok(n) => n,
                    Err(e) => return Err(Problem::lisp(e)),
                };
                if !captures.bind(&name[..n], tn.start.offset, tn.length) {
                    return Err(Problem::new(b"Q001", &[b"too many captures (16)"]));
                }
                return Ok(true);
            }
            _ => {}
        }
        if pn.kind != tn.kind || pn.quote != tn.quote {
            return Ok(false);
        }
        match pn.kind {
            Datum::List => {
                if pn.children != tn.children {
                    return Ok(false);
                }
                let mut a = pn.first;
                let mut b = tn.first;
                while a != NO_NODE && b != NO_NODE {
                    if !self.matches(system, pattern, a, b, captures)? {
                        return Ok(false);
                    }
                    a = get(system, pattern, a)?.next;
                    b = get(system, &mut self.nodes, b)?.next;
                }
                Ok(true)
            }
            Datum::Integer | Datum::Character | Datum::Boolean => {
                Ok(pn.value == tn.value && pn.negative == tn.negative)
            }
            _ => {
                if pn.text_length != tn.text_length {
                    return Ok(false);
                }
                let mut x = [0u8; ATOM];
                let mut y = [0u8; ATOM];
                let n = match pattern.text(system, &pn, &mut x) {
                    Ok(n) => n,
                    Err(e) => return Err(Problem::lisp(e)),
                };
                let m = match self.nodes.text(system, &tn, &mut y) {
                    Ok(n) => n,
                    Err(e) => return Err(Problem::lisp(e)),
                };
                let n = if n > ATOM { ATOM } else { n };
                let m = if m > ATOM { ATOM } else { m };
                Ok(x[..n] == y[..m])
            }
        }
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<Matcher, Problem> {
        let nodes = match Nodes::new(system, directory, PAGES) {
            Ok(n) => n,
            Err(e) => return Err(Problem::lisp(e)),
        };
        Ok(Matcher {
            reader: None,
            file: None,
            unit: usize::MAX,
            nodes,
        })
    }

    fn open(&mut self, system: &mut System, sources: &Sources, unit: usize) -> Result<(), Problem> {
        if self.unit != unit {
            self.close(system);
            let file = sources.open(system, unit)?;
            let input = match Input::new(system, file, None, PAGES) {
                Ok(i) => i,
                Err(e) => {
                    system.close(file);
                    return Err(window(e));
                }
            };
            self.reader = Some(Lisp::new(input, unit as u32, Limits::new()));
            self.file = Some(file);
            self.unit = unit;
        }
        Ok(())
    }

    pub fn read(
        &mut self,
        system: &mut System,
        sources: &Sources,
        unit: usize,
        start: u64,
    ) -> Result<(), Problem> {
        self.open(system, sources, unit)?;
        let reader = match self.reader.as_mut() {
            Some(r) => r,
            None => return Err(Problem::system()),
        };
        reader.input.replay(start);
        reader.position = Position {
            offset: start,
            line: 1,
            column: 1,
        };
        match reader.run(system, &mut self.nodes) {
            Ok(true) => Ok(()),
            Ok(false) => Err(Problem::new(
                b"Q004",
                &[b"a node's source has changed since it was read"],
            )),
            Err(e) => {
                self.close(system);
                Err(Problem::lisp(e))
            }
        }
    }
}
