// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const CHUNK_SIZE: usize = 48 * 1024;
pub const ELF_MAGIC: &[u8; 4] = b"\x7fELF";
pub const MESSAGE_LIMIT: usize = 64 * 1024;
pub const PAGE_SIZE: u64 = 4096;
pub const MAXIMUM_WAIT_TIME: u64 = 10;
