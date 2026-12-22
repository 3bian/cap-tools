// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::origin::Origin;
use cap_common::facts::role::Role;
use cap_common::facts::source::Source;
use cap_common::facts::writer::Writer;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader as Lisp;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::output::Output;

use crate::problem::{Problem, facts, window};
use crate::query::Query;
use crate::sources::PATH;

const REGIONS: usize = 256;
const NAME: usize = 1024;
const PAGES: u32 = 4;

impl Query {
    pub fn write_facts(&mut self, system: &mut System, path: &[u8]) -> Result<(), Problem> {
        let file = match system.open(path, Access::Write) {
            Ok(f) => f,
            Err(_) => return Err(Problem::new(b"C006", &[b"cannot write `", path, b"`"])),
        };
        let output = match Output::new(system, file, PAGES) {
            Ok(o) => o,
            Err(e) => {
                system.close(file);
                return Err(window(e));
            }
        };
        let mut writer = match Writer::new(system, self.facts.directory(), output) {
            Ok(w) => w,
            Err(e) => {
                system.close(file);
                return Err(facts(e));
            }
        };
        let mut result = Ok(());
        let mut unit = 0;
        while unit < self.sources.count && result.is_ok() {
            if self.sources.parsed(unit) {
                result = self.unit_facts(system, &mut writer, unit);
            }
            unit += 1;
        }
        if result.is_ok()
            && let Err(e) = writer.finish(system)
        {
            result = Err(facts(e));
        }
        system.close(file);
        result
    }

    fn unit_facts(
        &mut self,
        system: &mut System,
        writer: &mut Writer,
        unit: usize,
    ) -> Result<(), Problem> {
        let mut regions = [(0u64, 0u64, 0u64); REGIONS];
        let mut count = 0;
        let mut name = [0u8; NAME];
        let name_length = if self.text_length > NAME {
            NAME
        } else {
            self.text_length
        };
        name[..name_length].copy_from_slice(&self.text[..name_length]);
        let mut r = 0;
        while r < self.editor.regions.length() && count < REGIONS {
            let (u, start, end) = self.editor.region(system, r)?;
            if u == unit as u64 {
                let span = match writer.origin(
                    system,
                    unit as u64,
                    Origin::new(0, Source::Span, 0, unit as u64, start, end),
                    b"",
                ) {
                    Ok(id) => id,
                    Err(e) => return Err(facts(e)),
                };
                let id = match writer.origin(
                    system,
                    unit as u64,
                    Origin::new(0, Source::Edit, span, unit as u64, start, end),
                    &name[..name_length],
                ) {
                    Ok(id) => id,
                    Err(e) => return Err(facts(e)),
                };
                regions[count] = (start, end, id);
                count += 1;
            }
            r += 1;
        }
        let file = self.sources.open(system, unit)?;
        let input = match Input::new(system, file, None, PAGES) {
            Ok(i) => i,
            Err(e) => {
                system.close(file);
                return Err(window(e));
            }
        };
        let mut reader = Lisp::new(input, unit as u32, Limits::new());
        let mut nodes = match Nodes::new(system, self.facts.directory(), PAGES) {
            Ok(n) => n,
            Err(e) => {
                reader.input.finish();
                system.close(file);
                return Err(Problem::lisp(e));
            }
        };
        let result = forms(
            system,
            writer,
            &mut reader,
            &mut nodes,
            unit,
            &regions[..count],
        );
        nodes.finish(system);
        reader.input.finish();
        system.close(file);
        result?;
        let mut path = [0u8; PATH];
        let p = self.sources.path(unit).len();
        path[..p].copy_from_slice(self.sources.path(unit));
        match writer.file(
            system,
            unit as u64,
            &path[..p],
            reader.position.offset,
            reader.digest.finish(),
        ) {
            Ok(()) => Ok(()),
            Err(e) => Err(facts(e)),
        }
    }
}

fn forms(
    system: &mut System,
    writer: &mut Writer,
    reader: &mut Lisp,
    nodes: &mut Nodes,
    unit: usize,
    regions: &[(u64, u64, u64)],
) -> Result<(), Problem> {
    loop {
        let more = match reader.run(system, nodes) {
            Ok(m) => m,
            Err(e) => return Err(Problem::lisp(e)),
        };
        if let Err(e) = writer.form(system, nodes, unit as u64, unit as u64) {
            return Err(facts(e));
        }
        let mut i = 0;
        while i < nodes.length() {
            let node = match nodes.get(system, i) {
                Ok(n) => n,
                Err(e) => return Err(Problem::lisp(e)),
            };
            let (start, end) = (node.start.offset, node.start.offset + node.length);
            let mut k = 0;
            while k < regions.len() && !node.synthetic {
                if start >= regions[k].0
                    && end <= regions[k].1
                    && let Err(e) = writer.node_origin(
                        system,
                        unit as u64,
                        node.id,
                        regions[k].2,
                        Role::Contributing,
                    )
                {
                    return Err(facts(e));
                }
                k += 1;
            }
            i += 1;
        }
        if !more {
            return Ok(());
        }
    }
}
