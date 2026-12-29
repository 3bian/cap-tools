// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::field::Field;

#[derive(Clone, Copy)]
pub struct BinStream<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> BinStream<'a> {
    pub fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        if n > self.bytes.len() - self.at {
            return None;
        }
        let start = self.at;
        self.at += n;
        Some(&self.bytes[start..self.at])
    }

    pub fn cstr(&mut self) -> Option<&'a [u8]> {
        let start = self.at;
        let mut i = start;
        while i < self.bytes.len() {
            if self.bytes[i] == 0 {
                self.at = i + 1;
                return Some(&self.bytes[start..i]);
            }
            i += 1;
        }
        None
    }

    pub fn i16_be(&mut self) -> Option<i16> {
        Some(self.u16_be()? as i16)
    }

    pub fn i16_le(&mut self) -> Option<i16> {
        Some(self.u16_le()? as i16)
    }

    pub fn i32_be(&mut self) -> Option<i32> {
        Some(self.u32_be()? as i32)
    }

    pub fn i32_le(&mut self) -> Option<i32> {
        Some(self.u32_le()? as i32)
    }

    pub fn i64_be(&mut self) -> Option<i64> {
        Some(self.u64_be()? as i64)
    }

    pub fn i64_le(&mut self) -> Option<i64> {
        Some(self.u64_le()? as i64)
    }

    pub fn is_empty(&self) -> bool {
        self.at >= self.bytes.len()
    }

    pub fn new(bytes: &'a [u8]) -> BinStream<'a> {
        BinStream { bytes, at: 0 }
    }

    pub fn offset(&self) -> usize {
        self.at
    }

    pub fn peek_u8(&self) -> Option<u8> {
        if self.at < self.bytes.len() {
            Some(self.bytes[self.at])
        } else {
            None
        }
    }

    pub fn remaining(&self) -> &'a [u8] {
        &self.bytes[self.at..]
    }

    pub fn remaining_len(&self) -> usize {
        self.bytes.len() - self.at
    }

    pub fn seek(&mut self, offset: usize) -> bool {
        if offset <= self.bytes.len() {
            self.at = offset;
            return true;
        }
        false
    }

    pub fn skip(&mut self, n: usize) -> bool {
        if n > self.bytes.len() - self.at {
            return false;
        }
        self.at += n;
        true
    }

    pub fn sleb128(&mut self) -> Option<i64> {
        let start = self.at;
        let mut result = 0u64;
        let mut shift = 0u32;
        loop {
            if self.at >= self.bytes.len() {
                self.at = start;
                return None;
            }
            let b = self.bytes[self.at];
            self.at += 1;
            if shift == 63 {
                if b != 0x00 && b != 0x7f {
                    self.at = start;
                    return None;
                }
                result |= ((b & 1) as u64) << 63;
                return Some(result as i64);
            }
            result |= ((b & 0x7f) as u64) << shift;
            shift += 7;
            if b & 0x80 == 0 {
                if shift < 64 && (b & 0x40) != 0 {
                    result |= (!0u64) << shift;
                }
                return Some(result as i64);
            }
        }
    }

    pub fn u16_be(&mut self) -> Option<u16> {
        if self.bytes.len() - self.at < 2 {
            return None;
        }
        let v = Field::big(self.bytes, self.at, 2) as u16;
        self.at += 2;
        Some(v)
    }

    pub fn u16_le(&mut self) -> Option<u16> {
        if self.bytes.len() - self.at < 2 {
            return None;
        }
        let v = Field::get(self.bytes, self.at, 2) as u16;
        self.at += 2;
        Some(v)
    }

    pub fn u32_be(&mut self) -> Option<u32> {
        if self.bytes.len() - self.at < 4 {
            return None;
        }
        let v = Field::big(self.bytes, self.at, 4) as u32;
        self.at += 4;
        Some(v)
    }

    pub fn u32_le(&mut self) -> Option<u32> {
        if self.bytes.len() - self.at < 4 {
            return None;
        }
        let v = Field::get(self.bytes, self.at, 4) as u32;
        self.at += 4;
        Some(v)
    }

    pub fn u64_be(&mut self) -> Option<u64> {
        if self.bytes.len() - self.at < 8 {
            return None;
        }
        let v = Field::big(self.bytes, self.at, 8);
        self.at += 8;
        Some(v)
    }

    pub fn u64_le(&mut self) -> Option<u64> {
        if self.bytes.len() - self.at < 8 {
            return None;
        }
        let v = Field::get(self.bytes, self.at, 8);
        self.at += 8;
        Some(v)
    }

    pub fn u8(&mut self) -> Option<u8> {
        if self.at >= self.bytes.len() {
            return None;
        }
        let b = self.bytes[self.at];
        self.at += 1;
        Some(b)
    }

    pub fn uleb128(&mut self) -> Option<u64> {
        let start = self.at;
        let mut result = 0u64;
        let mut shift = 0u32;
        loop {
            if self.at >= self.bytes.len() {
                self.at = start;
                return None;
            }
            let b = self.bytes[self.at];
            self.at += 1;
            if shift == 63 {
                if b > 1 {
                    self.at = start;
                    return None;
                }
                result |= (b as u64) << 63;
                return Some(result);
            }
            result |= ((b & 0x7f) as u64) << shift;
            if b & 0x80 == 0 {
                return Some(result);
            }
            shift += 7;
        }
    }
}
