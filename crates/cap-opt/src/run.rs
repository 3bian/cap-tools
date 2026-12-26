// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::filter::Filter;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::window::output::Output;
use cap_lisp::emit::rules::Rules;

use crate::assembly::Assembly;
use crate::kind::InputKind;
use crate::rules::Names;
use crate::source::SourceOpt;
use crate::trace::{Provenance, Trace};
use crate::tree::{self, Short};

pub struct Settings<'a> {
    pub directory: &'a [u8],
    pub input: File,
    pub spill: Option<File>,
    pub output: File,
    pub facts: Option<File>,
    pub unit: u64,
    pub pages: u32,
    pub path: &'a [u8],
    pub libraries: &'a [File],
    pub bisect_limit: Option<u64>,
    pub compress: bool,
    pub compartment: Option<Short>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub kind: InputKind,
    pub fired: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Lisp(Error),
    Table,
}

impl Failure {
    pub fn code(self) -> &'static [u8] {
        match self {
            Failure::Lisp(e) => e.code().as_bytes(),
            Failure::Table => b"C006",
        }
    }
}

fn lisp(e: Error) -> Failure {
    Failure::Lisp(e)
}

pub fn run(system: &mut System, settings: &Settings, target: &Target) -> Result<Summary, Failure> {
    let directory = settings.directory;
    let mut filter = Filter::new(
        system,
        directory,
        settings.input,
        settings.spill,
        settings.output,
        settings.pages,
    )
    .map_err(lisp)?;
    let mut trace = match settings.facts {
        Some(f) => {
            let out = match Output::new(system, f, 4) {
                Ok(o) => o,
                Err(e) => return Err(Failure::Lisp(Error::Window(e))),
            };
            Some(Trace::new(system, directory, out, settings.unit).map_err(lisp)?)
        }
        None => None,
    };
    let mut names = Names { rules: None };
    let mut summary = Summary {
        kind: InputKind::Source,
        fired: 0,
    };
    let more = filter.next(system).map_err(lisp)?;
    if more {
        summary.kind = InputKind::detect(system, &mut filter.nodes).map_err(lisp)?;
    }
    if let Some(t) = &mut trace {
        t.start(summary.kind);
    }
    let result = if !more {
        filter.write(system).map_err(lisp)
    } else if summary.kind == InputKind::Assembly {
        assembly(
            system,
            settings,
            target,
            &mut filter,
            &mut trace,
            &mut names,
            &mut summary,
        )
    } else {
        forms(
            system,
            settings,
            &mut filter,
            &mut trace,
            &mut names,
            &mut summary,
        )
    };
    if let Some(t) = &mut trace {
        let length = filter.reader.position.offset;
        let hash = filter.reader.digest.finish();
        t.end(system, settings.path, length, hash).map_err(lisp)?;
        t.finish(system).map_err(lisp)?;
    }
    if let Some(r) = &mut names.rules {
        r.finish(system);
    }
    filter.finish(system).map_err(lisp)?;
    result?;
    Ok(summary)
}

fn forms(
    system: &mut System,
    settings: &Settings,
    filter: &mut Filter,
    trace: &mut Option<Trace>,
    names: &mut Names,
    summary: &mut Summary,
) -> Result<(), Failure> {
    let directory = settings.directory;
    let mut provenance = Provenance::new(system, directory).map_err(lisp)?;
    let mut source = if summary.kind == InputKind::Source {
        let mut so = SourceOpt::new(system, directory).map_err(lisp)?;
        so.bisect_limit = settings.bisect_limit;
        so.compartment = settings.compartment;
        Some(so)
    } else {
        None
    };
    if let Some(s) = &mut source {
        let mut l = 0;
        while l < settings.libraries.len() {
            s.library(system, settings.libraries[l]).map_err(lisp)?;
            l += 1;
        }
    }
    loop {
        if let Some(t) = trace {
            t.input(system, &mut filter.nodes).map_err(lisp)?;
        }
        provenance.clear();
        let changed = match &mut source {
            Some(s) => s
                .form(system, &mut filter.nodes, &mut provenance)
                .map_err(lisp)?,
            None => false,
        };
        if changed {
            let root = tree::get(system, &mut filter.nodes, 0).map_err(lisp)?;
            let lead = root.start.offset - filter.nodes.origin;
            let mut at = 0;
            let mut buffer = [0u8; 512];
            while at < lead {
                let want = if lead - at > 512 {
                    512
                } else {
                    (lead - at) as usize
                };
                let n = match filter.nodes.source.copy(system, at, &mut buffer[..want]) {
                    Ok(n) => n,
                    Err(e) => return Err(Failure::Lisp(Error::Window(e))),
                };
                if n == 0 {
                    break;
                }
                if let Err(e) = filter.output.write(system, &buffer[..n]) {
                    return Err(Failure::Lisp(Error::Window(e)));
                }
                at += n as u64;
            }
            filter
                .printer
                .datum(system, &mut filter.nodes, 0, &mut filter.output)
                .map_err(lisp)?;
        } else {
            filter.write(system).map_err(lisp)?;
        }
        if let Some(t) = trace {
            t.output(system, &mut filter.nodes, &mut provenance, 0, names)
                .map_err(lisp)?;
        }
        if !filter.next(system).map_err(lisp)? {
            break;
        }
    }
    filter.write(system).map_err(lisp)?;
    if let Some(s) = &mut source {
        summary.fired = s.fired;
        s.finish(system);
    }
    provenance.finish(system);
    Ok(())
}

fn assembly(
    system: &mut System,
    settings: &Settings,
    target: &Target,
    filter: &mut Filter,
    trace: &mut Option<Trace>,
    names: &mut Names,
    summary: &mut Summary,
) -> Result<(), Failure> {
    let directory = settings.directory;
    let mut rules = Rules::new(system, directory).map_err(lisp)?;
    if rules
        .read(system, directory, target)
        .map_err(lisp)?
        .is_some()
    {
        rules.finish(system);
        return Err(Failure::Table);
    }
    names.rules = Some(rules);
    let mut program = Assembly::new(system, directory, settings.pages).map_err(lisp)?;
    program.bisect_limit = settings.bisect_limit;
    loop {
        if let Some(t) = trace {
            t.input(system, &mut filter.nodes).map_err(lisp)?;
        }
        program.add(system, &mut filter.nodes).map_err(lisp)?;
        if !filter.next(system).map_err(lisp)? {
            break;
        }
    }
    program.tail(system, &mut filter.nodes).map_err(lisp)?;
    let r = match &mut names.rules {
        Some(r) => r,
        None => return Err(Failure::Table),
    };
    program.peephole(system).map_err(lisp)?;
    program.combine(system, r).map_err(lisp)?;
    program.peephole(system).map_err(lisp)?;
    program.tidy(system).map_err(lisp)?;
    program.merge_rodata_constants(system, target).map_err(lisp)?;
    if settings.compress {
        program.compress(system, target).map_err(lisp)?;
    }
    program
        .write(
            system,
            &mut filter.output,
            &mut filter.printer,
            trace,
            names,
        )
        .map_err(lisp)?;
    summary.fired = program.fired;
    program.finish(system);
    Ok(())
}
