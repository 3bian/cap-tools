// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::export::adapt::{Strategy, strategy_for};
use crate::export::spelling::{keyword, spelling};
use crate::language::Language;
use crate::lisp::error::Error;
use crate::lisp::kind::Kind;
use crate::lisp::node::NO_NODE;
use crate::lisp::nodes::Nodes;
use crate::system::system::System;
use crate::window::output::Output;

use super::precedence;

pub struct ExportWalker {
    pub target: Language,
    pub emit_origins: bool,
    pub indent_level: usize,
    pub forms_seen: u64,
}

impl ExportWalker {
    #[allow(clippy::too_many_arguments)]
    pub fn emit_binary(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        head: &[u8],
        lhs: u32,
        rhs: u32,
        parent_prec: u8,
    ) -> Result<bool, Error> {
        let op = match self.op_spelling(head) {
            Some(s) => s,
            None => return Ok(false),
        };
        let prec = precedence(head);
        let wrap = prec < parent_prec;
        if wrap {
            out.write(system, b"(").map_err(Error::Window)?;
        }
        self.emit_atom(system, nodes, out, lhs)?;
        out.write(system, op).map_err(Error::Window)?;
        self.emit_atom(system, nodes, out, rhs)?;
        if wrap {
            out.write(system, b")").map_err(Error::Window)?;
        }
        Ok(true)
    }

    pub fn new(target: Language, emit_origins: bool) -> ExportWalker {
        ExportWalker {
            target,
            emit_origins,
            indent_level: 0,
            forms_seen: 0,
        }
    }

    pub fn op_spelling(&self, head: &[u8]) -> Option<&'static [u8]> {
        spelling(head, self.target)
    }

    pub fn role_keyword(&self, head: &'static [u8], role: &'static [u8]) -> &'static [u8] {
        keyword(head, role, self.target)
    }

    pub fn strategy(&self, head: &[u8]) -> Strategy {
        strategy_for(head, self.target)
    }

    pub fn write_indent(
        &self,
        system: &mut System,
        out: &mut Output,
    ) -> Result<(), crate::window::error::Error> {
        let mut i = 0usize;
        while i < self.indent_level {
            out.write(system, b"    ")?;
            i += 1;
        }
        Ok(())
    }

    pub fn write_origin_note(
        &self,
        system: &mut System,
        out: &mut Output,
        head: &[u8],
    ) -> Result<(), crate::window::error::Error> {
        if !self.emit_origins {
            return Ok(());
        }
        let lang_tag: &[u8] = match self.target {
            Language::C => b"c",
            Language::Cpp => b"cpp",
            Language::Rust => b"rust",
            _ => b"cap",
        };
        out.write(system, b"/* cap:origin ")?;
        out.write(system, lang_tag)?;
        out.write(system, b" ")?;
        out.write(system, head)?;
        out.write(system, b" */ ")
    }

    pub(super) fn emit_atom(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        at: u32,
    ) -> Result<(), Error> {
        if at == NO_NODE {
            return Ok(());
        }
        let n = nodes.get(system, at)?;
        if n.kind == Kind::List {
            return Ok(());
        }
        let mut buf = [0u8; 256];
        let len = nodes.text(system, &n, &mut buf)?.min(256);
        out.write(system, &buf[..len]).map_err(Error::Window)?;
        Ok(())
    }
}
