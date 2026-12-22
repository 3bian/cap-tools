// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::lisp::error::Error;
use crate::lisp::node::{NO_NODE, Node};
use crate::lisp::nodes::Nodes;
use crate::system::system::System;

pub fn get(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Node, Error> {
    nodes.get(system, index)
}

pub fn child(system: &mut System, nodes: &mut Nodes, index: u32, n: u32) -> Result<u32, Error> {
    if index == NO_NODE {
        return Ok(NO_NODE);
    }
    match nodes.child(system, index, n)? {
        Some(c) => Ok(c),
        None => Ok(NO_NODE),
    }
}

pub fn next(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Error> {
    if index == NO_NODE {
        return Ok(NO_NODE);
    }
    Ok(nodes.get(system, index)?.next)
}

pub fn first(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Error> {
    if index == NO_NODE {
        return Ok(NO_NODE);
    }
    Ok(nodes.get(system, index)?.first)
}

pub fn children(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u32, Error> {
    if index == NO_NODE {
        return Ok(0);
    }
    Ok(nodes.get(system, index)?.children)
}

pub fn is_map(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Error> {
    if index == NO_NODE {
        return Ok(false);
    }
    Ok(crate::lisp::shape::is_map(&nodes.get(system, index)?))
}

pub fn is_vector(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Error> {
    if index == NO_NODE {
        return Ok(false);
    }
    Ok(crate::lisp::shape::is_vector(&nodes.get(system, index)?))
}

pub fn lookup(system: &mut System, nodes: &mut Nodes, map: u32, key: &[u8]) -> Result<u32, Error> {
    if map == NO_NODE {
        return Ok(NO_NODE);
    }
    match crate::lisp::shape::get(system, nodes, map, key)? {
        Some(v) => Ok(v),
        None => Ok(NO_NODE),
    }
}
