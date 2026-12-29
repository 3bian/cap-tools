// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::export::nodes::def_head;
use cap_common::lisp::access;
use cap_common::lisp::form_stream::FormStream;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;
use crate::tys::put;

use super::{NAME, Typing, nodes_error};

impl Typing {
    pub fn binding_name(&mut self, at: u32) -> Result<(u32, bool), Problem> {
        match cap_common::lisp::shape::binding_name(&mut self.system, &mut self.nodes, at) {
            Ok(b) => Ok(b),
            Err(e) => Err(nodes_error(e)),
        }
    }

    pub fn canon(&mut self, index: u32, w: &mut TextBuf) -> Result<(), Problem> {
        let n = self.node(index)?;
        if n.kind != Kind::List {
            let mut t = [0u8; NAME];
            let k = self.word(index, &mut t)?;
            if n.kind == Kind::Text {
                put(w, b"\"");
                put(w, &t[..k]);
                put(w, b"\"");
            } else {
                put(w, &t[..k]);
            }
            return Ok(());
        }
        put(w, &[n.bracket.open()]);
        let mut stream = FormStream::from_first(n.first);
        let mut first = true;
        while let Some(at) = self.stream_next(&mut stream)? {
            if !first {
                put(w, b" ");
            }
            first = false;
            self.canon(at, w)?;
        }
        put(w, &[n.bracket.close()]);
        Ok(())
    }

    pub fn child(&mut self, index: u32, k: u32) -> Result<u32, Problem> {
        match access::child(&mut self.system, &mut self.nodes, index, k) {
            Ok(c) => Ok(c),
            Err(e) => Err(nodes_error(e)),
        }
    }

    pub fn enter_stream(&mut self, parent: u32) -> Result<Option<FormStream>, Problem> {
        match FormStream::enter(&mut self.system, &mut self.nodes, parent) {
            Ok(s) => Ok(s),
            Err(e) => Err(nodes_error(e)),
        }
    }

    pub fn form_key(&mut self, at: u32, key: &[u8]) -> Result<u32, Problem> {
        match cap_common::lisp::shape::form_key(&mut self.system, &mut self.nodes, at, key) {
            Ok(v) => Ok(v),
            Err(e) => Err(nodes_error(e)),
        }
    }

    pub fn head(&mut self, index: u32, out: &mut [u8; NAME]) -> Result<usize, Problem> {
        if index == NO_NODE {
            return Ok(0);
        }
        let n = self.node(index)?;
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(0);
        }
        let f = self.node(n.first)?;
        if f.kind != Kind::Symbol {
            return Ok(0);
        }
        let l = self.word(n.first, out)?;
        if &out[..l] != b"def" {
            return Ok(l);
        }
        let label = match def_head(&mut self.system, &mut self.nodes, index) {
            Ok(h) => h,
            Err(e) => return Err(nodes_error(e)),
        };
        out[..label.len()].copy_from_slice(label);
        Ok(label.len())
    }

    pub fn is(&mut self, index: u32, word: &[u8]) -> Result<bool, Problem> {
        if index == NO_NODE {
            return Ok(false);
        }
        let n = self.node(index)?;
        if n.kind != Kind::Symbol {
            return Ok(false);
        }
        match self.nodes.is(&mut self.system, &n, word) {
            Ok(b) => Ok(b),
            Err(e) => Err(nodes_error(e)),
        }
    }

    pub fn next(&mut self, index: u32) -> Result<u32, Problem> {
        match access::next(&mut self.system, &mut self.nodes, index) {
            Ok(n) => Ok(n),
            Err(e) => Err(nodes_error(e)),
        }
    }

    pub fn node(&mut self, index: u32) -> Result<Node, Problem> {
        match self.nodes.get(&mut self.system, index) {
            Ok(n) => Ok(n),
            Err(e) => Err(nodes_error(e)),
        }
    }

    pub fn set_node(&mut self, index: u32, node: &Node) -> Result<(), Problem> {
        match self.nodes.set(&mut self.system, index, node) {
            Ok(()) => Ok(()),
            Err(e) => Err(nodes_error(e)),
        }
    }

    pub fn stream_next(&mut self, stream: &mut FormStream) -> Result<Option<u32>, Problem> {
        match stream.next_node(&mut self.system, &mut self.nodes) {
            Ok(n) => Ok(n),
            Err(e) => Err(nodes_error(e)),
        }
    }

    pub fn stream_pair(&mut self, stream: &mut FormStream) -> Result<Option<(u32, u32)>, Problem> {
        match stream.next_pair(&mut self.system, &mut self.nodes) {
            Ok(p) => Ok(p),
            Err(e) => Err(nodes_error(e)),
        }
    }

    pub fn word(&mut self, index: u32, out: &mut [u8; NAME]) -> Result<usize, Problem> {
        if index == NO_NODE {
            return Ok(0);
        }
        let n = self.node(index)?;
        if n.kind == Kind::List {
            return Ok(0);
        }
        match self.nodes.text(&mut self.system, &n, out) {
            Ok(k) => Ok(if k > NAME { NAME } else { k }),
            Err(e) => Err(nodes_error(e)),
        }
    }
}
