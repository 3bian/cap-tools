// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::reader::Reader as FactReader;
use cap_common::lisp::form_stream::FormStream;
use cap_common::lisp::kind::Kind as Datum;
use cap_common::system::system::System;

use crate::problem::{Problem, facts, get};
use crate::word::Word;

use super::table::Table;
use super::{Facts, TEXT, WIDTH};

impl Facts {
    fn rows(&mut self, system: &mut System, reader: &mut FactReader) -> Result<(), Problem> {
        let mut form = match FormStream::enter(system, &mut reader.nodes, 0).map_err(Problem::lisp)?
        {
            Some(s) => s,
            None => return Err(Problem::new(b"Q001", &[b"expected a fact list form"])),
        };
        let _ = form
            .next_node(system, &mut reader.nodes)
            .map_err(Problem::lisp)?;
        let name_idx = match form
            .next_node(system, &mut reader.nodes)
            .map_err(Problem::lisp)?
        {
            Some(i) => i,
            None => return Err(Problem::new(b"Q001", &[b"missing relation name"])),
        };
        let name_node = get(system, &mut reader.nodes, name_idx)?;
        let mut name = [0u8; 32];
        let n = match reader.nodes.text(system, &name_node, &mut name) {
            Ok(n) => n,
            Err(e) => return Err(Problem::lisp(e)),
        };
        let n = if n > 32 { 32 } else { n };
        let table = match self.table(&name[..n]) {
            Some(t) => t,
            None => {
                return Err(Problem::new(
                    b"Q002",
                    &[b"unknown relation `", &name[..n], b"`"],
                ));
            }
        };
        let mut text = [0u8; TEXT];
        while let Some(at) = form
            .next_node(system, &mut reader.nodes)
            .map_err(Problem::lisp)?
        {
            let mut values = [0u64; WIDTH];
            let mut i = 0;
            if let Some(mut cells) =
                FormStream::enter(system, &mut reader.nodes, at).map_err(Problem::lisp)?
            {
                while i < WIDTH {
                    let v = match cells
                        .next_node(system, &mut reader.nodes)
                        .map_err(Problem::lisp)?
                    {
                        Some(v) => v,
                        None => break,
                    };
                    let value = get(system, &mut reader.nodes, v)?;
                    values[i] = match value.kind {
                        Datum::Text | Datum::Symbol => {
                            let length = match reader.nodes.text(system, &value, &mut text) {
                                Ok(l) => l,
                                Err(e) => return Err(Problem::lisp(e)),
                            };
                            if length > TEXT {
                                return Err(Problem::new(
                                    b"R010",
                                    &[b"a fact string is longer than 16384 bytes"],
                                ));
                            }
                            self.intern(system, &text[..length])?
                        }
                        Datum::Boolean => value.value as u64,
                        _ => {
                            if value.negative {
                                (-(value.value as i128)) as i64 as u64
                            } else {
                                value.value as u64
                            }
                        }
                    };
                    i += 1;
                }
            }
            self.insert(system, table, &values[..self.tables[table].count])?;
        }
        Ok(())
    }

    pub(super) fn stream(
        &mut self,
        system: &mut System,
        reader: &mut FactReader,
    ) -> Result<(), Problem> {
        loop {
            let schema = match reader.facts(system) {
                Ok(Some(s)) => s,
                Ok(None) => return Ok(()),
                Err(e) => return Err(facts(e)),
            };
            if schema {
                let r = match reader.relations.get(reader.relations.length() - 1) {
                    Some(r) => r,
                    None => continue,
                };
                if self.table(r.name()).is_none() {
                    let mut t = match Word::new(r.name()) {
                        Some(w) => Table::new(w),
                        None => return Err(Problem::new(b"Q001", &[b"relation name too long"])),
                    };
                    let mut i = 0;
                    while i < r.count {
                        t.add(r.columns[i].name(), r.columns[i].kind);
                        i += 1;
                    }
                    self.create(t)?;
                }
                continue;
            }
            self.rows(system, reader)?;
        }
    }
}
