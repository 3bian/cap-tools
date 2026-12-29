// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod check;
pub mod kept;

use cap_common::lisp::error::Error;
use cap_common::lisp::node::Node;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

pub use crate::analyze::analyze::check::Check;
pub use crate::analyze::analyze::kept::Kept;
use crate::shape::shape::NAME_BYTES;

const DEFINING: [&[u8]; 13] = [
    b"defalias",
    b"defn",
    b"declare",
    b"defglobal",
    b"defconst",
    b"record",
    b"union",
    b"enum",
    b"deftype",
    b"defmacro",
    b"extern",
    b"mmio-import",
    b"asm-global",
];

const VALUE_NAMING: [&[u8]; 9] = [
    b"defalias",
    b"defn",
    b"declare",
    b"defglobal",
    b"defconst",
    b"defmacro",
    b"extern",
    b"mmio-import",
    b"asm-global",
];

fn raw(system: &mut System, out: &mut Output, bytes: &[u8]) -> Result<(), Error> {
    match out.write(system, bytes) {
        Ok(()) => Ok(()),
        Err(e) => Err(Error::Window(e)),
    }
}

pub(crate) fn text(
    system: &mut System,
    nodes: &mut Nodes,
    node: &Node,
    out: &mut [u8; NAME_BYTES],
) -> Result<usize, Error> {
    let n = nodes.text(system, node, out)?;
    Ok(if n > NAME_BYTES { NAME_BYTES } else { n })
}
