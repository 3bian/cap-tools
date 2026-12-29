// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::operation::Operation;
use super::place::Place;

pub struct Request {
    pub create_quietly: bool,
    pub full_paths: bool,
    pub index: Option<bool>,
    pub operation: Operation,
    pub place: Place,
    pub thin: bool,
    pub verbose: bool,
}
