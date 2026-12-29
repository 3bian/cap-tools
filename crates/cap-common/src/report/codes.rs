// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod code;

use crate::lisp::builtin::Builtin;
use crate::lisp::error::Error;
use crate::lisp::kind::Kind;
use crate::lisp::node::NO_NODE;
use crate::lisp::nodes::Nodes;
use crate::lisp::reader::Reader;
pub use crate::report::codes::code::Code;
use crate::system::system::System;

pub const MESSAGE: usize = 128;

const MAXIMUM: usize = 256;
const TABLE: &[u8] = include_bytes!("../../../../tables/codes.lisp");

pub struct Codes {
    codes: [Code; MAXIMUM],
    count: usize,
}

impl Codes {
    pub fn explain(
        &self,
        system: &mut System,
        directory: &[u8],
        name: &[u8],
        out: &mut [u8],
    ) -> Result<Option<usize>, Error> {
        if self.find(name).is_none() {
            return Ok(None);
        }
        let table: &[u8] = match name[0] {
            b'A' => include_bytes!("../../../../tables/explain/A.lisp"),
            b'B' => include_bytes!("../../../../tables/explain/B.lisp"),
            b'C' => include_bytes!("../../../../tables/explain/C.lisp"),
            b'E' => include_bytes!("../../../../tables/explain/E.lisp"),
            b'F' => include_bytes!("../../../../tables/explain/F.lisp"),
            b'K' => include_bytes!("../../../../tables/explain/K.lisp"),
            b'L' => include_bytes!("../../../../tables/explain/L.lisp"),
            b'M' => include_bytes!("../../../../tables/explain/M.lisp"),
            b'P' => include_bytes!("../../../../tables/explain/P.lisp"),
            b'Q' => include_bytes!("../../../../tables/explain/Q.lisp"),
            b'R' => include_bytes!("../../../../tables/explain/R.lisp"),
            b'S' => include_bytes!("../../../../tables/explain/S.lisp"),
            b'T' => include_bytes!("../../../../tables/explain/T.lisp"),
            b'V' => include_bytes!("../../../../tables/explain/V.lisp"),
            b'W' => include_bytes!("../../../../tables/explain/W.lisp"),
            b'X' => include_bytes!("../../../../tables/explain/X.lisp"),
            _ => return Ok(None),
        };
        let mut reader = Builtin::open(system, directory, table)?;
        let mut nodes = Nodes::new(system, directory, 2)?;
        let mut result = None;
        let mut text = [0u8; 4096];
        loop {
            let mut code = [0u8; 4];
            let found = entry(
                system,
                &mut reader,
                &mut nodes,
                b"explain",
                &mut code,
                &mut text,
            )?;
            let (n, t) = match found {
                Some(lengths) => lengths,
                None => break,
            };
            if &code[..n] == name {
                let mut k = t;
                if k > out.len() {
                    k = out.len();
                }
                out[..k].copy_from_slice(&text[..k]);
                result = Some(t);
                break;
            }
        }
        nodes.finish(system);
        reader.input.finish();
        Ok(result)
    }

    pub fn find(&self, name: &[u8]) -> Option<Code> {
        let mut i = 0;
        while i < self.count {
            let c = self.codes[i];
            if &c.name[..c.name_length] == name {
                return Some(c);
            }
            i += 1;
        }
        None
    }

    pub fn get(&self, index: usize) -> Code {
        self.codes[index]
    }

    pub fn length(&self) -> usize {
        self.count
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<Codes, Error> {
        let mut reader = Builtin::open(system, directory, TABLE)?;
        let mut nodes = Nodes::new(system, directory, 2)?;
        let mut codes = Codes {
            codes: [Code {
                name: [0; 4],
                name_length: 0,
                message: [0; MESSAGE],
                message_length: 0,
            }; MAXIMUM],
            count: 0,
        };
        loop {
            let mut name = [0u8; 4];
            let mut message = [0u8; MESSAGE];
            let found = entry(
                system,
                &mut reader,
                &mut nodes,
                b"code",
                &mut name,
                &mut message,
            )?;
            let (n, m) = match found {
                Some(lengths) => lengths,
                None => break,
            };
            if codes.count == MAXIMUM || codes.find(&name[..n]).is_some() {
                return Err(Error::Limit);
            }
            codes.codes[codes.count] = Code {
                name,
                name_length: n,
                message,
                message_length: m,
            };
            codes.count += 1;
        }
        nodes.finish(system);
        reader.input.finish();
        Ok(codes)
    }
}

fn entry(
    system: &mut System,
    reader: &mut Reader,
    nodes: &mut Nodes,
    head: &[u8],
    name: &mut [u8],
    text: &mut [u8],
) -> Result<Option<(usize, usize)>, Error> {
    if !reader.run(system, nodes)? {
        return Ok(None);
    }
    let root = nodes.get(system, 0)?;
    if root.kind != Kind::List || root.children != 3 {
        return Err(Error::BadToken);
    }
    let mut word = [0u8; 16];
    let first = nodes.child(system, 0, 0)?;
    let w = text_of(
        system,
        nodes,
        first.unwrap_or(NO_NODE),
        Kind::Symbol,
        &mut word,
    )?;
    if w != Some(head.len()) || &word[..head.len()] != head {
        return Err(Error::BadToken);
    }
    let second = nodes.child(system, 0, 1)?.unwrap_or(NO_NODE);
    let third = nodes.child(system, 0, 2)?.unwrap_or(NO_NODE);
    let n = text_of(system, nodes, second, Kind::Symbol, name)?;
    let t = text_of(system, nodes, third, Kind::Text, text)?;
    match (n, t) {
        (Some(n), Some(t)) => Ok(Some((n, t))),
        _ => Err(Error::BadToken),
    }
}

fn text_of(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    kind: Kind,
    out: &mut [u8],
) -> Result<Option<usize>, Error> {
    if index == NO_NODE {
        return Ok(None);
    }
    let node = nodes.get(system, index)?;
    if node.kind != kind || node.text_length as usize > out.len() {
        return Ok(None);
    }
    Ok(Some(nodes.text(system, &node, out)?))
}
