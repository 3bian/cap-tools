// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::report::fix::Fix;
use crate::report::place::Place;
use crate::system::system::System;

use super::error::Error;
use super::kind::Kind;
use super::nodes::Nodes;
use super::position::Position;
use super::quote::Quote;
use super::span::Span;

pub struct Repair {}

impl Repair {
    pub fn fix(
        system: &mut System,
        nodes: &mut Nodes,
        error: Error,
        file: u32,
        at: Position,
    ) -> Result<Option<Fix>, Error> {
        let mut fix = Fix::new();
        let here = Place::Span(Span::new(file, at, 0));
        match error {
            Error::CloseWithoutOpen => {
                let start = Position {
                    offset: at.offset - 1,
                    line: at.line,
                    column: at.column - 1,
                };
                fix.delete(Place::Span(Span::new(file, start, 1)));
            }
            Error::EndInList | Error::EndInString | Error::EndInBlock => {
                let mut text = [b')'; 258];
                let mut n = 0;
                if error == Error::EndInString {
                    text[0] = b'"';
                    n = 1;
                } else if error == Error::EndInBlock {
                    text[0] = b'|';
                    text[1] = b'#';
                    n = 2;
                }
                let open = Repair::open_lists(system, nodes)?;
                let open = if open > 256 { 256 } else { open as usize };
                if n + open == 0 {
                    return Ok(None);
                }
                n += open;
                fix.insert(here, &text[..n]);
            }
            _ => return Ok(None),
        }
        Ok(Some(fix))
    }

    pub fn open_lists(system: &mut System, nodes: &mut Nodes) -> Result<u32, Error> {
        let mut open = 0;
        let mut i = 0;
        while i < nodes.length() {
            let node = nodes.get(system, i)?;
            if node.kind == Kind::List && node.quote == Quote::None && node.length == 0 {
                open += 1;
            }
            i += 1;
        }
        Ok(open)
    }
}
