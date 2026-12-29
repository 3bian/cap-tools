// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::value::{Origin, PATH};
use super::ID;
use super::stage::Stage;
use super::tool::Tool;
use super::words::Words;

#[derive(Clone, Copy)]
pub struct Operation {
    pub(super) id: [u8; ID],
    pub(super) id_length: usize,
    pub stage: Stage,
    pub tool: Tool,
    pub(super) program: [u8; PATH],
    pub(super) program_length: usize,
    pub arguments: Words,
    pub inputs: Words,
    pub outputs: Words,
    pub origin: Origin,
}

impl Operation {
    pub(super) const BLANK: Operation = Operation {
        id: [0; ID],
        id_length: 0,
        stage: Stage::Generate,
        tool: Tool::Internal,
        program: [0; PATH],
        program_length: 0,
        arguments: Words::BLANK,
        inputs: Words::BLANK,
        outputs: Words::BLANK,
        origin: Origin::NOWHERE,
    };

    pub fn id(&self) -> &[u8] {
        &self.id[..self.id_length]
    }

    pub fn program(&self) -> &[u8] {
        &self.program[..self.program_length]
    }
}
