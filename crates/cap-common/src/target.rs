// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(clippy::result_large_err)]

pub mod abi;
pub mod base;
pub mod capabilities;
pub mod environment;
pub mod extensions;
pub mod isa;
pub mod model;
pub mod problem;
pub mod profiles;
pub mod requirement;
#[allow(clippy::module_inception)]
pub mod target;
