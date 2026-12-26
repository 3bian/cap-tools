// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::target::abi::Abi;
use cap_common::window::hash_index::{DEFAULT_INDEX_PAGES, HashIndex};
use cap_common::window::input::Input;
use cap_common::window::output::Output;

use crate::error::Error;
use crate::typing::fault::Fault;
use crate::typing::source::lisp;
use crate::typing::types::Target;
use crate::typing::typing::{Flags, Place, Typing};

pub fn target(
    t: &cap_common::target::target::Target,
    signed_char: bool,
    short_wchar: bool,
) -> Target {
    let abi = match t.abi {
        Some(a) => a,
        None => Abi::Lp64,
    };
    let long = if abi.bits() == 64 { 8 } else { 4 };
    let caps = t.capabilities;
    let cheriot = caps.format == cap_common::target::capabilities::Format::Cheriot;
    let pointer = if caps.hardware() && caps.purecap() {
        if cheriot { 8 } else { 16 }
    } else {
        long
    };
    Target {
        long,
        pointer,
        char_signed: signed_char,
        short_wchar,
        cheriot,
    }
}

pub fn rewindable(system: &mut System, source: File, directory: &[u8]) -> Result<File, Error> {
    if system.seek(source, 0).is_ok() {
        return Ok(source);
    }
    let copy = match system.open(directory, Access::Temporary) {
        Ok(f) => f,
        Err(e) => return Err(Error::window(cap_common::window::error::Error::System(e))),
    };
    let mut buffer = [0u8; 4096];
    loop {
        let n = match system.read(source, &mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => return Err(Error::window(cap_common::window::error::Error::System(e))),
        };
        if let Err(e) = system.write(copy, &buffer[..n]) {
            return Err(Error::window(cap_common::window::error::Error::System(e)));
        }
    }
    if let Err(e) = system.seek(copy, 0) {
        return Err(Error::window(cap_common::window::error::Error::System(e)));
    }
    Ok(copy)
}

pub fn run(
    system: &mut System,
    directory: &[u8],
    pages: u32,
    source: File,
    sink: File,
    target: Target,
    flags: Flags,
    main: &[u8],
    notes: &mut [crate::typing::typing::Note; crate::typing::typing::NOTES],
) -> (Result<(), Error>, Option<Place>, usize) {
    let mut out = match Output::new(system, sink, pages) {
        Ok(o) => o,
        Err(e) => return (Err(Error::window(e)), None, 0),
    };
    let mut decls = match crate::typing::declarations::Declarations::new(system, directory, pages) {
        Ok(d) => d,
        Err(f) => {
            let _ = out.finish(system);
            return (Err(Error::new(f.code, &[f.detail])), None, 0);
        }
    };
    let index_pages = if pages == cap_common::window::window::DEFAULT_PAGES {
        DEFAULT_INDEX_PAGES
    } else {
        pages
    };
    let mut record_index = match HashIndex::new(system, directory, index_pages) {
        Ok(i) => i,
        Err(e) => {
            decls.finish(system);
            let _ = out.finish(system);
            return (Err(Error::window(e)), None, 0);
        }
    };
    let named_record_index = match HashIndex::new(system, directory, index_pages) {
        Ok(i) => i,
        Err(e) => {
            record_index.finish(system);
            decls.finish(system);
            let _ = out.finish(system);
            return (Err(Error::window(e)), None, 0);
        }
    };
    let mut typing = Typing::new(decls, out, record_index, named_record_index, target, flags);
    typing.types.init(target);
    if main.len() <= typing.main_file.len() {
        typing.main_file[..main.len()].copy_from_slice(main);
        typing.main_length = main.len();
    }
    let mut r = reading(system, &mut typing, directory, pages, source);
    if r.is_ok() {
        r = typing.settle_tags(system);
    }
    if r.is_ok() {
        r = typing.settle_reach(system, directory, pages);
    }
    if r.is_ok() {
        r = typing.build_record_index(system);
    }
    if r.is_ok() {
        typing.quiet = false;
        typing.strings = 0;
        r = reading(system, &mut typing, directory, pages, source);
        if r.is_ok() {
            r = typing.flush_deferred_aliases(system);
        }
    }
    let place = typing.location();
    let note_count = typing.note_count;
    notes[..note_count].copy_from_slice(&typing.notes[..note_count]);
    let f = typing.finish(system);
    if r.is_ok() {
        r = f;
    }
    match r {
        Ok(()) => (Ok(()), Some(place), note_count),
        Err(fault) => {
            let detail: &[u8] = if fault.detail.is_empty() {
                &typing.message[..typing.message_length]
            } else {
                fault.detail
            };
            let mut e = Error::new(fault.code, &[detail]);
            if fault.code == b"X005" || fault.code == b"X006" {
                e.line = place.line;
                e.column = place.column;
            }
            (Err(e), Some(place), note_count)
        }
    }
}

fn reading(
    system: &mut System,
    typing: &mut Typing,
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
    let node_pages = if pages == cap_common::window::window::DEFAULT_PAGES {
        64
    } else {
        pages
    };
    let mut nodes = match Nodes::new(system, directory, node_pages) {
        Ok(n) => n,
        Err(e) => {
            reader.input.finish();
            return Err(lisp(e));
        }
    };
    let mut result = Ok(());
    loop {
        typing.form_pos = reader.input.position();
        match reader.run(system, &mut nodes) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                result = Err(lisp(e));
                break;
            }
        }
        result = typing.form(system, &mut nodes);
        if result.is_err() {
            break;
        }
    }
    if result.is_ok() && !typing.quiet {
        let mut spec_i = 0usize;
        while spec_i < typing.spec_count {
            let tmpl = typing.specs[spec_i].template as usize;
            let pos = typing.inline_templates[tmpl].pos;
            reader.restart();
            reader.input.replay(pos);
            match reader.run(system, &mut nodes) {
                Ok(true) => {
                    typing.active_spec = spec_i as u16;
                    result = typing.defun(system, &mut nodes);
                    typing.active_spec = u16::MAX;
                    if result.is_ok() {
                        result = typing.flush(system);
                    }
                    if result.is_err() {
                        break;
                    }
                }
                Ok(false) => break,
                Err(e) => {
                    result = Err(lisp(e));
                    break;
                }
            }
            spec_i += 1;
        }
    }
    nodes.finish(system);
    reader.input.finish();
    result
}
