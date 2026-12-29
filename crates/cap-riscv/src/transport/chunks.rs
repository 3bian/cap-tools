// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::region;

use crate::error::Error;

use super::CHUNKS;
use super::CHUNK_BYTES;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Chunks {
    pub(super) region: u32,
    pub(super) free: [u16; CHUNKS],
    pub(super) free_count: usize,
}

impl Chunks {
    pub fn create() -> Result<Chunks, Error> {
        let region = match region::create(CHUNKS * CHUNK_BYTES) {
            Some(region) => region,
            None => return Err(Error::internal(b"the transport chunks could not be made")),
        };
        let mut chunks = Chunks {
            region,
            free: [0; CHUNKS],
            free_count: CHUNKS,
        };
        let mut index = 0;
        while index < CHUNKS {
            chunks.free[index] = (CHUNKS - 1 - index) as u16;
            index += 1;
        }
        Ok(chunks)
    }

    pub fn free(&mut self, chunk: u16) {
        if self.free_count < CHUNKS {
            self.free[self.free_count] = chunk;
            self.free_count += 1;
        }
    }

    pub fn free_count(&self) -> usize {
        self.free_count
    }

    pub fn read(&self, chunk: u16, length: u16, out: &mut [u8]) -> usize {
        let mut count = usize::from(length);
        if count > out.len() {
            count = out.len();
        }
        region::read(
            self.region,
            usize::from(chunk) * CHUNK_BYTES,
            &mut out[..count],
        )
    }

    pub fn release(&mut self) {
        region::free(self.region);
    }

    pub fn store(&mut self, bytes: &[u8]) -> Option<u16> {
        if self.free_count == 0 || bytes.len() > CHUNK_BYTES {
            return None;
        }
        self.free_count -= 1;
        let chunk = self.free[self.free_count];
        region::write(self.region, usize::from(chunk) * CHUNK_BYTES, bytes);
        Some(chunk)
    }
}
