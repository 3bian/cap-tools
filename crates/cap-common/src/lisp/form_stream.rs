// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;

use super::error::Error;
use super::kind::Kind;
use super::node::{Bracket, NO_NODE, Node};
use super::nodes::Nodes;
use super::shape::{is_map, is_vector};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FormStream {
    at: u32,
}

impl FormStream {
    pub fn at_head(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &[u8],
    ) -> Result<bool, Error> {
        if self.at == NO_NODE {
            return Ok(false);
        }
        let node = nodes.get(system, self.at)?;
        if node.kind != Kind::Symbol {
            return Ok(false);
        }
        nodes.is(system, &node, head)
    }

    pub fn at_kind(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        kind: Kind,
    ) -> Result<bool, Error> {
        if self.at == NO_NODE {
            return Ok(false);
        }
        Ok(nodes.get(system, self.at)?.kind == kind)
    }

    pub fn at_list(&self, system: &mut System, nodes: &mut Nodes) -> Result<bool, Error> {
        if self.at == NO_NODE {
            return Ok(false);
        }
        let node = nodes.get(system, self.at)?;
        Ok(node.kind == Kind::List && node.bracket == Bracket::Round)
    }

    pub fn at_map(&self, system: &mut System, nodes: &mut Nodes) -> Result<bool, Error> {
        if self.at == NO_NODE {
            return Ok(false);
        }
        Ok(is_map(&nodes.get(system, self.at)?))
    }

    pub fn at_vector(&self, system: &mut System, nodes: &mut Nodes) -> Result<bool, Error> {
        if self.at == NO_NODE {
            return Ok(false);
        }
        Ok(is_vector(&nodes.get(system, self.at)?))
    }

    pub fn current(&self) -> u32 {
        self.at
    }

    pub fn eat_head(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        head: &[u8],
    ) -> Result<bool, Error> {
        if self.at == NO_NODE {
            return Ok(false);
        }
        let node = nodes.get(system, self.at)?;
        if node.kind != Kind::Symbol || !nodes.is(system, &node, head)? {
            return Ok(false);
        }
        self.at = node.next;
        Ok(true)
    }

    pub fn eat_map(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<Option<u32>, Error> {
        if self.at == NO_NODE {
            return Ok(None);
        }
        let node = nodes.get(system, self.at)?;
        if !is_map(&node) {
            return Ok(None);
        }
        let idx = self.at;
        self.at = node.next;
        Ok(Some(idx))
    }

    pub fn enter(
        system: &mut System,
        nodes: &mut Nodes,
        parent: u32,
    ) -> Result<Option<FormStream>, Error> {
        if parent == NO_NODE {
            return Ok(None);
        }
        let node = nodes.get(system, parent)?;
        if node.kind != Kind::List {
            return Ok(None);
        }
        Ok(Some(FormStream { at: node.first }))
    }

    pub fn enter_form(
        system: &mut System,
        nodes: &mut Nodes,
        form: u32,
        head: &[u8],
    ) -> Result<Option<FormStream>, Error> {
        let mut stream = match FormStream::enter_list(system, nodes, form)? {
            Some(s) => s,
            None => return Ok(None),
        };
        if !stream.eat_head(system, nodes, head)? {
            return Ok(None);
        }
        Ok(Some(stream))
    }

    pub fn enter_list(
        system: &mut System,
        nodes: &mut Nodes,
        form: u32,
    ) -> Result<Option<FormStream>, Error> {
        if form == NO_NODE {
            return Ok(None);
        }
        let node = nodes.get(system, form)?;
        if node.kind != Kind::List || node.bracket != Bracket::Round {
            return Ok(None);
        }
        Ok(Some(FormStream { at: node.first }))
    }

    pub fn enter_map(
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
    ) -> Result<Option<FormStream>, Error> {
        if map == NO_NODE {
            return Ok(None);
        }
        let node = nodes.get(system, map)?;
        if !is_map(&node) {
            return Ok(None);
        }
        Ok(Some(FormStream { at: node.first }))
    }

    pub fn enter_vector(
        system: &mut System,
        nodes: &mut Nodes,
        vector: u32,
    ) -> Result<Option<FormStream>, Error> {
        if vector == NO_NODE {
            return Ok(None);
        }
        let node = nodes.get(system, vector)?;
        if !is_vector(&node) {
            return Ok(None);
        }
        Ok(Some(FormStream { at: node.first }))
    }

    pub fn from_first(first: u32) -> FormStream {
        FormStream { at: first }
    }

    pub fn is_empty(&self) -> bool {
        self.at == NO_NODE
    }

    pub fn next_bool_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<bool>, Error> {
        if self.at == NO_NODE {
            return Ok(None);
        }
        let node = nodes.get(system, self.at)?;
        if node.kind != Kind::Boolean {
            return Ok(None);
        }
        self.at = node.next;
        Ok(Some(node.value != 0))
    }

    pub fn next_boolean(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<u32>, Error> {
        self.next_of_kind(system, nodes, Kind::Boolean)
    }

    pub fn next_integer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<u32>, Error> {
        self.next_of_kind(system, nodes, Kind::Integer)
    }

    pub fn next_list(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<u32>, Error> {
        if self.at == NO_NODE {
            return Ok(None);
        }
        let node = nodes.get(system, self.at)?;
        if node.kind != Kind::List || node.bracket != Bracket::Round {
            return Ok(None);
        }
        let idx = self.at;
        self.at = node.next;
        Ok(Some(idx))
    }

    pub fn next_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<u32>, Error> {
        if self.at == NO_NODE {
            return Ok(None);
        }
        let idx = self.at;
        let node = nodes.get(system, idx)?;
        self.at = node.next;
        Ok(Some(idx))
    }

    pub fn next_pair(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<(u32, u32)>, Error> {
        if self.at == NO_NODE {
            return Ok(None);
        }
        let key_idx = self.at;
        let key = nodes.get(system, key_idx)?;
        if key.next == NO_NODE {
            return Ok(None);
        }
        let val_idx = key.next;
        let val = nodes.get(system, val_idx)?;
        self.at = val.next;
        Ok(Some((key_idx, val_idx)))
    }

    pub fn next_symbol(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<u32>, Error> {
        self.next_of_kind(system, nodes, Kind::Symbol)
    }

    pub fn next_text(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<u32>, Error> {
        self.next_of_kind(system, nodes, Kind::Text)
    }

    pub fn next_u64_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<u64>, Error> {
        if self.at == NO_NODE {
            return Ok(None);
        }
        let node = nodes.get(system, self.at)?;
        if node.kind != Kind::Integer || node.negative || node.value > u64::MAX as u128 {
            return Ok(None);
        }
        self.at = node.next;
        Ok(Some(node.value as u64))
    }

    pub fn next_vector(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<u32>, Error> {
        if self.at == NO_NODE {
            return Ok(None);
        }
        let node = nodes.get(system, self.at)?;
        if !is_vector(&node) {
            return Ok(None);
        }
        let idx = self.at;
        self.at = node.next;
        Ok(Some(idx))
    }

    pub fn peek(&self) -> Option<u32> {
        if self.at == NO_NODE {
            None
        } else {
            Some(self.at)
        }
    }

    pub fn peek_node(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<Node>, Error> {
        if self.at == NO_NODE {
            return Ok(None);
        }
        Ok(Some(nodes.get(system, self.at)?))
    }

    pub fn skip(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<bool, Error> {
        if self.at == NO_NODE {
            return Ok(false);
        }
        let node = nodes.get(system, self.at)?;
        self.at = node.next;
        Ok(true)
    }

    pub fn skip_all(&mut self) {
        self.at = NO_NODE;
    }

    fn next_of_kind(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        kind: Kind,
    ) -> Result<Option<u32>, Error> {
        if self.at == NO_NODE {
            return Ok(None);
        }
        let node = nodes.get(system, self.at)?;
        if node.kind != kind {
            return Ok(None);
        }
        let idx = self.at;
        self.at = node.next;
        Ok(Some(idx))
    }
}
