// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;
use crate::text::field::Field;
use crate::window::error::Error;
use crate::window::store::Store;

use super::bytes::Bytes;
use super::hash::Hash;
use super::name::Name;

const ENTRY: usize = 24;
const FIRST_BUCKETS: u64 = 4096;
const NO_ENTRY: u32 = u32::MAX;

pub struct Names {
    bytes: Bytes,
    entries: Store,
    heads: Store,
    buckets: u64,
    pages: u32,
}

impl Names {
    pub fn add(
        &mut self,
        system: &mut System,
        directory: &[u8],
        word: &[u8],
    ) -> Result<Name, Error> {
        if let Some(name) = self.find(system, word)? {
            return Ok(name);
        }
        if self.entries.length() >= self.buckets {
            self.grow(system, directory)?;
        }
        let hash = hash_of(word);
        let bucket = hash % self.buckets;
        let start = self.bytes.add(system, word)?;
        let mut e = [0u8; ENTRY];
        Field::put64(&mut e, 0, start);
        Field::put64(&mut e, 8, hash);
        Field::put32(&mut e, 16, word.len() as u32);
        let head = self.head(system, bucket)?;
        Field::put32(&mut e, 20, head);
        let index = self.entries.add(system, &e)? as u32;
        self.set_head(system, bucket, index)?;
        Ok(Name { index })
    }

    pub fn find(&mut self, system: &mut System, word: &[u8]) -> Result<Option<Name>, Error> {
        let hash = hash_of(word);
        let mut at = self.head(system, hash % self.buckets)?;
        while at != NO_ENTRY {
            let e = self.entry(system, at)?;
            if Field::get64(&e, 8) == hash && self.matches(system, &e, word)? {
                return Ok(Some(Name { index: at }));
            }
            at = Field::get32(&e, 20);
        }
        Ok(None)
    }

    pub fn finish(&mut self, system: &mut System) {
        self.bytes.finish(system);
        self.entries.finish(system);
        self.heads.finish(system);
    }

    pub fn get(&mut self, system: &mut System, name: Name, out: &mut [u8]) -> Result<usize, Error> {
        let e = self.entry(system, name.index)?;
        let length = Field::get32(&e, 16) as usize;
        let start = Field::get64(&e, 0);
        let take = if length < out.len() {
            length
        } else {
            out.len()
        };
        if take > 0 {
            self.bytes.copy(system, start, &mut out[..take])?;
        }
        Ok(length)
    }

    pub fn length(&self) -> u64 {
        self.entries.length()
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Names, Error> {
        let bytes = Bytes::new(system, directory, pages)?;
        let entries = Store::new(system, directory, ENTRY, pages)?;
        let heads = Names::empty_heads(system, directory, FIRST_BUCKETS, pages)?;
        Ok(Names {
            bytes,
            entries,
            heads,
            buckets: FIRST_BUCKETS,
            pages,
        })
    }

    fn empty_heads(
        system: &mut System,
        directory: &[u8],
        buckets: u64,
        pages: u32,
    ) -> Result<Store, Error> {
        let mut heads = Store::new(system, directory, 4, pages)?;
        let mut none = [0u8; 4];
        Field::put32(&mut none, 0, NO_ENTRY);
        let mut i = 0;
        while i < buckets {
            heads.add(system, &none)?;
            i += 1;
        }
        Ok(heads)
    }

    fn entry(&mut self, system: &mut System, index: u32) -> Result<[u8; ENTRY], Error> {
        let mut e = [0u8; ENTRY];
        self.entries.get(system, index as u64, &mut e)?;
        Ok(e)
    }

    fn grow(&mut self, system: &mut System, directory: &[u8]) -> Result<(), Error> {
        let buckets = self.buckets * 2;
        self.heads.finish(system);
        self.heads = Names::empty_heads(system, directory, buckets, self.pages)?;
        self.buckets = buckets;
        let mut index = 0u32;
        while (index as u64) < self.entries.length() {
            let mut e = self.entry(system, index)?;
            let bucket = Field::get64(&e, 8) % buckets;
            let head = self.head(system, bucket)?;
            Field::put32(&mut e, 20, head);
            self.entries.set(system, index as u64, &e)?;
            self.set_head(system, bucket, index)?;
            index += 1;
        }
        Ok(())
    }

    fn head(&mut self, system: &mut System, bucket: u64) -> Result<u32, Error> {
        let mut b = [0u8; 4];
        self.heads.get(system, bucket, &mut b)?;
        Ok(Field::get32(&b, 0))
    }

    fn matches(
        &mut self,
        system: &mut System,
        e: &[u8; ENTRY],
        word: &[u8],
    ) -> Result<bool, Error> {
        if Field::get32(e, 16) as usize != word.len() {
            return Ok(false);
        }
        let start = Field::get64(e, 0);
        let mut buf = [0u8; 64];
        let mut i = 0;
        while i < word.len() {
            let rem = word.len() - i;
            let chunk = if rem < buf.len() { rem } else { buf.len() };
            let got = self
                .bytes
                .copy(system, start + i as u64, &mut buf[..chunk])?;
            if got != chunk || buf[..chunk] != word[i..i + chunk] {
                return Ok(false);
            }
            i += chunk;
        }
        Ok(true)
    }

    fn set_head(&mut self, system: &mut System, bucket: u64, entry: u32) -> Result<(), Error> {
        let mut b = [0u8; 4];
        Field::put32(&mut b, 0, entry);
        self.heads.set(system, bucket, &b)
    }
}

fn hash_of(word: &[u8]) -> u64 {
    let mut h = Hash::new();
    h.add(word);
    h.finish()
}
