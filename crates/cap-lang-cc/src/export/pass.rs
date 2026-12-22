// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::writer::Writer;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::output::Output;

use crate::error::Error;
use crate::export::export::Export;
use crate::typing::fault::Fault;
use crate::typing::source::lisp;

#[allow(clippy::too_many_arguments)]
pub fn run(
    system: &mut System,
    directory: &[u8],
    pages: u32,
    source: File,
    sink: File,
    long: u64,
    facts: Option<File>,
    unit: u64,
    path: &[u8],
) -> Result<(), Error> {
    let out = match Output::new(system, sink, pages) {
        Ok(o) => o,
        Err(e) => return Err(Error::window(e)),
    };
    let mut export = Export::new(out, long);
    if let Some(f) = facts {
        let output = match Output::new(system, f, pages) {
            Ok(o) => o,
            Err(e) => return Err(Error::window(e)),
        };
        export.facts = match Writer::new(system, directory, output) {
            Ok(mut w) => match cap_common::export::lower::input_fact(
                system,
                &mut w,
                path,
                unit,
                cap_common::facts::stage::EXPORT,
            ) {
                Ok(_) => Some(w),
                Err(e) => return Err(Error::facts(e)),
            },
            Err(e) => return Err(Error::facts(e)),
        };
        export.unit = unit;
    }
    export.scanning = true;
    let mut r = reading(system, &mut export, directory, pages, source);
    export.scanning = false;
    if r.is_ok() {
        export.after_function = false;
        r = reading(system, &mut export, directory, pages, source);
    }
    if r.is_ok() {
        r = export.cpp_switch(system, b"");
    }
    if r.is_ok() {
        r = export.place_held(system, &cap_infer::text::Name::new(), 0);
    }
    if r.is_ok() {
        export.first = false;
        export.after_function = false;
        r = reading(system, &mut export, directory, pages, source);
    }
    if r.is_ok() {
        r = export.cpp_switch(system, b"");
    }
    let f = export.finish(system);
    if r.is_ok() {
        r = f;
    }
    if let Some(w) = &mut export.facts
        && w.finish(system).is_err()
        && r.is_ok()
    {
        r = Err(Fault::new(b"X000", b"cannot write the facts"));
    }
    match r {
        Ok(()) => Ok(()),
        Err(fault) => {
            let detail: &[u8] = if fault.detail.is_empty() {
                &export.message[..export.message_length]
            } else {
                fault.detail
            };
            Err(Error::new(fault.code, &[detail]))
        }
    }
}

fn reading(
    system: &mut System,
    export: &mut Export,
    directory: &[u8],
    pages: u32,
    source: File,
) -> Result<(), Fault> {
    if let Err(e) = system.seek(source, 0) {
        return Err(Fault::window(cap_common::window::error::Error::System(e)));
    }
    let input = match Input::new(system, source, None, pages) {
        Ok(i) => i,
        Err(e) => return Err(Fault::window(e)),
    };
    let mut reader = Reader::new(input, 0, Limits::new());
    let mut nodes = match Nodes::new(system, directory, pages) {
        Ok(n) => n,
        Err(e) => {
            reader.input.finish();
            return Err(lisp(e));
        }
    };
    let mut result = Ok(());
    loop {
        match reader.run(system, &mut nodes) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                result = Err(lisp(e));
                break;
            }
        }
        result = export.form(system, &mut nodes);
        if result.is_err() {
            break;
        }
    }
    nodes.finish(system);
    reader.input.finish();
    result
}
