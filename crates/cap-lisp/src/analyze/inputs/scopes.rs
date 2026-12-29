// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::system::system::System;
use cap_common::text::names::Names;

use crate::types::types::Types;

use super::DEPTH;
use super::INTERFACES;
use super::PATH;
use super::window;

pub struct Scopes {
    pub(super) names: Names,
    pub(super) indexed: [u64; INTERFACES / 64],
    pub(super) loading: [u32; DEPTH],
    pub(super) loading_scopes: [u32; DEPTH],
    pub(super) depth: usize,
    pub(super) directory: [u8; PATH],
    pub(super) directory_length: usize,
}

impl Scopes {
    pub(super) fn add(&mut self, system: &mut System, scope: u32, name: &[u8]) -> Result<(), Error> {
        let mut key = [0u8; crate::types::types::SCOPED];
        let kl = Types::scoped(scope, name, &mut key);
        let d = self.directory;
        self.names
            .add(system, &d[..self.directory_length], &key[..kl])
            .map_err(window)?;
        Ok(())
    }

    pub fn finish(&mut self, system: &mut System) {
        self.names.finish(system);
    }

    pub(super) fn has(&mut self, system: &mut System, scope: u32, name: &[u8]) -> Result<bool, Error> {
        let mut key = [0u8; crate::types::types::SCOPED];
        let kl = Types::scoped(scope, name, &mut key);
        Ok(self
            .names
            .find(system, &key[..kl])
            .map_err(window)?
            .is_some())
    }

    pub(super) fn is_loading(&mut self, system: &mut System, scope: u32, name: &[u8]) -> Result<bool, Error> {
        let id = match self.names.find(system, name).map_err(window)? {
            Some(n) => n.index,
            None => return Ok(false),
        };
        let mut i = 0;
        while i < self.depth {
            if self.loading_scopes[i] == scope && self.loading[i] == id {
                return Ok(true);
            }
            i += 1;
        }
        Ok(false)
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<Scopes, Error> {
        let n = directory.len().min(PATH);
        let mut d = [0u8; PATH];
        d[..n].copy_from_slice(&directory[..n]);
        Ok(Scopes {
            names: Names::new(system, directory, 2).map_err(window)?,
            indexed: [0; INTERFACES / 64],
            loading: [0; DEPTH],
            loading_scopes: [0; DEPTH],
            depth: 0,
            directory: d,
            directory_length: n,
        })
    }

    pub(super) fn pop(&mut self) {
        self.depth -= 1;
    }

    pub(super) fn push(&mut self, system: &mut System, scope: u32, name: &[u8]) -> Result<bool, Error> {
        if self.depth == DEPTH {
            return Ok(false);
        }
        let d = self.directory;
        let id = self
            .names
            .add(system, &d[..self.directory_length], name)
            .map_err(window)?
            .index;
        self.loading[self.depth] = id;
        self.loading_scopes[self.depth] = scope;
        self.depth += 1;
        Ok(true)
    }
}
