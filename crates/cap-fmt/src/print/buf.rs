// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::region;
use cap_common::system::system::System;
use cap_common::window::arena::NO_REGION;

const BUFFER: usize = 65536;

pub(super) struct Buf {
    handle: u32,
    len: usize,
    cap: usize,
}

impl Buf {
    pub(super) fn byte(&self, at: usize) -> u8 {
        region::byte(self.handle, at)
    }

    pub(super) fn clear(&mut self) {
        self.len = 0;
    }

    pub(super) fn eq_range(
        &self,
        a_start: usize,
        a_end: usize,
        b_start: usize,
        b_end: usize,
    ) -> bool {
        let a_len = a_end - a_start;
        let b_len = b_end - b_start;
        if a_len != b_len {
            return false;
        }
        let mut i = 0;
        while i < a_len {
            if self.byte(a_start + i) != self.byte(b_start + i) {
                return false;
            }
            i += 1;
        }
        true
    }

    pub(super) fn equal_to(&self, other: &Buf) -> bool {
        if self.len != other.len {
            return false;
        }
        let mut pos = 0;
        let mut a = [0u8; 4096];
        let mut b = [0u8; 4096];
        while pos < self.len {
            let take = if self.len - pos < a.len() {
                self.len - pos
            } else {
                a.len()
            };
            region::read(self.handle, pos, &mut a[..take]);
            region::read(other.handle, pos, &mut b[..take]);
            if a[..take] != b[..take] {
                return false;
            }
            pos += take;
        }
        true
    }

    pub(super) fn extend(&mut self, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return true;
        }
        if !self.reserve(bytes.len()) {
            return false;
        }
        region::write(self.handle, self.len, bytes);
        self.len += bytes.len();
        true
    }

    pub(super) fn extend_from(&mut self, src: &Buf, start: usize, end: usize) -> bool {
        if start >= end || end > src.len {
            return true;
        }
        let mut pos = start;
        let mut chunk = [0u8; 4096];
        while pos < end {
            let take = if end - pos < chunk.len() {
                end - pos
            } else {
                chunk.len()
            };
            let n = region::read(src.handle, pos, &mut chunk[..take]);
            if n == 0 {
                return false;
            }
            if !self.extend(&chunk[..n]) {
                return false;
            }
            pos += n;
        }
        true
    }

    pub(super) fn free(&mut self) {
        if self.handle != NO_REGION {
            region::free(self.handle);
            self.handle = NO_REGION;
            self.len = 0;
            self.cap = 0;
        }
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    pub(super) fn new(initial: usize) -> Option<Buf> {
        let cap = if initial < 4096 { 4096 } else { initial };
        let handle = region::create(cap)?;
        Some(Buf {
            handle,
            len: 0,
            cap,
        })
    }

    pub(super) fn push(&mut self, b: u8) -> bool {
        if !self.reserve(1) {
            return false;
        }
        region::set_byte(self.handle, self.len, b);
        self.len += 1;
        true
    }

    pub(super) fn read_file(system: &mut System, input: File) -> Option<Buf> {
        let mut buf = Buf::new(BUFFER)?;
        let mut chunk = [0u8; BUFFER];
        loop {
            let n = match system.read(input, &mut chunk) {
                Ok(n) => n,
                Err(_) => {
                    buf.free();
                    return None;
                }
            };
            if n == 0 {
                break;
            }
            if !buf.extend(&chunk[..n]) {
                buf.free();
                return None;
            }
        }
        Some(buf)
    }

    fn reserve(&mut self, add: usize) -> bool {
        let need = match self.len.checked_add(add) {
            Some(n) => n,
            None => return false,
        };
        if need <= self.cap {
            return true;
        }
        let mut next = self.cap;
        while next < need {
            next = match next.checked_mul(2) {
                Some(v) => v,
                None => return false,
            };
        }
        if !region::grow(self.handle, next) {
            return false;
        }
        self.cap = next;
        true
    }

    pub(super) fn starts_with_at(&self, at: usize, prefix: &[u8]) -> bool {
        if at + prefix.len() > self.len {
            return false;
        }
        let mut i = 0;
        while i < prefix.len() {
            if self.byte(at + i) != prefix[i] {
                return false;
            }
            i += 1;
        }
        true
    }

    pub(super) fn write_file(&self, system: &mut System, file: File) -> bool {
        let mut pos = 0;
        let mut chunk = [0u8; BUFFER];
        while pos < self.len {
            let take = if self.len - pos < chunk.len() {
                self.len - pos
            } else {
                chunk.len()
            };
            let n = region::read(self.handle, pos, &mut chunk[..take]);
            if n == 0 || system.write(file, &chunk[..n]).is_err() {
                return false;
            }
            pos += n;
        }
        true
    }
}
