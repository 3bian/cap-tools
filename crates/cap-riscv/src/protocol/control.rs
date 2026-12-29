// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod control_request;

pub use crate::protocol::control::control_request::ControlRequest;

pub const MAXIMUM_MEMORY_LENGTH: u64 = 48 * 1024;
