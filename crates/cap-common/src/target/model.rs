// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// The code model (`--code-model`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Model {
    Medany,
    Medlow,
}

impl Model {
    pub fn parse(text: &[u8]) -> Option<Model> {
        match text {
            b"medlow" => Some(Model::Medlow),
            b"medany" => Some(Model::Medany),
            _ => None,
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            Model::Medany => b"medany",
            Model::Medlow => b"medlow",
        }
    }
}
