// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::problem::Problems;
use crate::value::{Origin, Shape, Stop, Store};
use cap_common::lisp::builtin::Builtin;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::{Reader, TOKEN_MAX};
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;

pub fn is_lisp(path: &[u8]) -> bool {
    path.len() > 5 && &path[path.len() - 5..] == b".lisp"
}

pub fn exists(system: &mut System, path: &[u8]) -> bool {
    match system.open(path, Access::Read) {
        Ok(f) => {
            system.close(f);
            true
        }
        Err(_) => false,
    }
}

pub fn file(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    temp: &[u8],
    path: &[u8],
    layer: u16,
    forms: u32,
) -> Result<(), Stop> {
    let number = store.file(path)?;
    let start = Origin {
        file: number,
        line: 1,
        column: 1,
        layer,
    };
    if !is_lisp(path) {
        problems.at(
            system,
            store,
            start,
            b"B001",
            b"project files are Cap LISP and end in `.lisp`",
        );
        return Err(Stop::Usage);
    }
    let handle = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => {
            problems.at(system, store, start, b"B001", b"the file cannot be opened");
            return Err(Stop::Usage);
        }
    };
    let input = match Input::new(system, handle, None, 2) {
        Ok(i) => i,
        Err(_) => {
            system.close(handle);
            problems.at(system, store, start, b"B001", b"the file cannot be read");
            return Err(Stop::Usage);
        }
    };
    let mut reader = Reader::new(input, number as u32, Limits::new());
    let result = forms_of(
        system,
        store,
        problems,
        temp,
        &mut reader,
        number,
        layer,
        forms,
    );
    reader.input.finish();
    system.close(handle);
    result
}

pub fn builtin(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    temp: &[u8],
    name: &[u8],
    bytes: &[u8],
    forms: u32,
) -> Result<(), Stop> {
    let number = store.file(name)?;
    let mut reader = match Builtin::open(system, temp, bytes) {
        Ok(r) => r,
        Err(_) => {
            problems.bare(system, b"B001", name);
            return Err(Stop::Usage);
        }
    };
    reader.file = number as u32;
    let result = forms_of(system, store, problems, temp, &mut reader, number, 0, forms);
    reader.input.finish();
    result
}

#[allow(clippy::too_many_arguments)]
fn forms_of(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    temp: &[u8],
    reader: &mut Reader,
    number: u16,
    layer: u16,
    forms: u32,
) -> Result<(), Stop> {
    let mut nodes = match Nodes::new(system, temp, 2) {
        Ok(n) => n,
        Err(_) => {
            problems.bare(system, b"B001", b"no room for the reader's node table");
            return Err(Stop::Usage);
        }
    };
    let mut result = Ok(());
    loop {
        match reader.run(system, &mut nodes) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                let at = Origin {
                    file: number,
                    line: reader.at.line,
                    column: reader.at.column,
                    layer,
                };
                problems.at(system, store, at, b"B001", e.message().as_bytes());
                result = Err(Stop::Content);
                break;
            }
        }
        match copy_node(system, store, problems, &mut nodes, 0, number, layer) {
            Ok(Some(item)) => store.push(forms, item),
            Ok(None) => result = Err(Stop::Content),
            Err(f) => {
                result = Err(f);
                break;
            }
        }
    }
    nodes.finish(system);
    result
}

fn copy_node(
    system: &mut System,
    store: &mut Store,
    problems: &mut Problems,
    nodes: &mut Nodes,
    index: u32,
    number: u16,
    layer: u16,
) -> Result<Option<u32>, Stop> {
    let node = match nodes.get(system, index) {
        Ok(n) => n,
        Err(_) => return Err(Stop::Content),
    };
    let origin = Origin {
        file: number,
        line: node.start.line,
        column: node.start.column,
        layer,
    };
    let mut text = [0u8; TOKEN_MAX];
    match node.kind {
        Kind::Integer => {
            if node.value > u64::MAX as u128 {
                problems.at(
                    system,
                    store,
                    origin,
                    b"B005",
                    b"the integer is wider than 64 bits",
                );
                return Ok(None);
            }
            Ok(Some(store.integer(
                node.value as u64,
                node.negative,
                origin,
            )?))
        }
        Kind::Boolean => Ok(Some(store.boolean(node.value != 0, origin)?)),
        Kind::Text | Kind::Symbol => {
            let n = match nodes.text(system, &node, &mut text) {
                Ok(n) => n,
                Err(_) => return Err(Stop::Content),
            };
            if n > TOKEN_MAX {
                problems.at(system, store, origin, b"B005", b"the word is too long");
                return Ok(None);
            }
            let shape = if node.kind == Kind::Text {
                Shape::Text
            } else if n > 1 && text[0] == b':' {
                Shape::Keyword
            } else {
                Shape::Symbol
            };
            Ok(Some(store.word(shape, &text[..n], origin)?))
        }
        Kind::List => {
            let shape = match node.bracket {
                Bracket::Round => Shape::List,
                Bracket::Square => Shape::Vector,
                Bracket::Curly => Shape::Map,
            };
            let list = store.sequence(shape, origin)?;
            let mut good = true;
            let mut c = node.first;
            while c != NO_NODE {
                match copy_node(system, store, problems, nodes, c, number, layer)? {
                    Some(item) => store.push(list, item),
                    None => good = false,
                }
                c = match nodes.get(system, c) {
                    Ok(n) => n.next,
                    Err(_) => return Err(Stop::Content),
                };
            }
            if shape == Shape::Map && !store.count(list).is_multiple_of(2) {
                problems.at(
                    system,
                    store,
                    origin,
                    b"B005",
                    b"a map needs a value for every key",
                );
                return Ok(None);
            }
            if good { Ok(Some(list)) } else { Ok(None) }
        }
        Kind::Decimal | Kind::Character | Kind::Bytes => {
            problems.at(
                system,
                store,
                origin,
                b"B005",
                b"project files hold integers, strings, symbols, keywords, booleans, vectors, maps and forms",
            );
            Ok(None)
        }
    }
}
