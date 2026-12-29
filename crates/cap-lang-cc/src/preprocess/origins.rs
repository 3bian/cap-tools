// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::origin::Origin;
use cap_common::facts::source::Source;
use cap_common::facts::writer::Writer;
use cap_common::system::system::System;
use cap_common::text::names::Names;
use cap_common::window::output::Output;
use cap_common::window::store::Store;

use crate::error::Error;
use crate::lex::token::Token;

use super::definition::Definition;

pub const STAGE: u64 = cap_common::facts::stage::PREPROCESS << cap_common::facts::stage::SHIFT;
const WIDTH: usize = 24;

pub struct Origins {
    pub writer: Option<Writer>,
    deps: Option<Output>,
    pub unit: u64,
    kept: Store,
    written: Store,
    count: u64,
    parse_next: u64,
}

impl Origins {
    pub fn expansion(
        &mut self,
        system: &mut System,
        names: &mut Names,
        site: &Token,
        name: &[u8],
        d: &Definition,
    ) -> Result<u64, Error> {
        let _ = names;
        let mut origin = 0u64;
        let (site_file, defined_file) = (self.file_id(site.file), self.file_id(d.file));
        if let Some(w) = &mut self.writer {
            let parent = Origin::new(
                0,
                Source::Span,
                0,
                site_file,
                site.offset,
                site.offset + site.length as u64,
            );
            let p = match w.origin(system, self.unit, parent, b"") {
                Ok(p) => p,
                Err(e) => return Err(Error::facts(e)),
            };
            let o = Origin::new(
                0,
                Source::CMacro,
                p,
                defined_file,
                d.offset,
                d.offset + name.len() as u64,
            );
            origin = match w.origin(system, self.unit, o, name) {
                Ok(i) => i,
                Err(e) => return Err(Error::facts(e)),
            };
        }
        let mut k = [0u8; WIDTH];
        put(&mut k, 0, site.name);
        put(&mut k, 4, d.file);
        put(&mut k, 8, d.line);
        put(&mut k, 12, site.line);
        put(&mut k, 16, origin as u32);
        put(&mut k, 20, (origin >> 32) as u32);
        if let Err(e) = self.kept.add(system, &k) {
            return Err(Error::window(e));
        }
        self.count += 1;
        Ok(self.count)
    }

    pub fn file(&mut self, system: &mut System, names: &mut Names, file: u32) -> Result<(), Error> {
        if (self.writer.is_none() && self.deps.is_none()) || file == 0 {
            return Ok(());
        }
        let at = (file - 1) as u64;
        while self.written.length() <= at {
            if let Err(e) = self.written.add(system, &[0]) {
                return Err(Error::window(e));
            }
        }
        let mut b = [0u8; 1];
        if let Err(e) = self.written.get(system, at, &mut b) {
            return Err(Error::window(e));
        }
        if b[0] == 1 {
            return Ok(());
        }
        if let Err(e) = self.written.set(system, at, &[1]) {
            return Err(Error::window(e));
        }
        let mut path = [0u8; super::includes::PATH];
        let n = match names.get(
            system,
            cap_common::text::name::Name { index: file - 1 },
            &mut path,
        ) {
            Ok(n) => n,
            Err(e) => return Err(Error::window(e)),
        };
        if let Some(d) = &mut self.deps
            && n > 0
            && path[0] != b'<'
        {
            if let Err(e) = d.write(system, &path[..n]) {
                return Err(Error::window(e));
            }
            if let Err(e) = d.write(system, b"\n") {
                return Err(Error::window(e));
            }
        }
        if self.writer.is_some() {
            let (length, hash) = match cap_common::text::hash::of_file(system, &path[..n]) {
                Some(r) => r,
                None => (0, 0),
            };
            let id = self.file_id(file);
            if let Some(w) = &mut self.writer
                && let Err(e) = w.file(system, id, &path[..n], length, hash)
            {
                return Err(Error::facts(e));
            }
        }
        Ok(())
    }

    pub fn file_id(&self, file: u32) -> u64 {
        if file == 0 {
            return 0;
        }
        cap_common::facts::stage::nth_file(
            self.unit,
            cap_common::facts::stage::PREPROCESS,
            file as u64,
        )
    }

    pub fn finish(&mut self, system: &mut System) -> Result<(), Error> {
        self.kept.finish(system);
        self.written.finish(system);
        if let Some(d) = &mut self.deps
            && let Err(e) = d.finish(system)
        {
            return Err(Error::window(e));
        }
        if let Some(w) = &mut self.writer
            && let Err(e) = w.finish(system)
        {
            return Err(Error::facts(e));
        }
        Ok(())
    }

    pub fn include(
        &mut self,
        system: &mut System,
        names: &mut Names,
        file: u32,
        at: &Token,
    ) -> Result<(), Error> {
        self.file(system, names, file)?;
        let (site_file, entered) = (self.file_id(at.file), self.file_id(file));
        if let Some(w) = &mut self.writer {
            let parent = Origin::new(
                0,
                Source::Span,
                0,
                site_file,
                at.offset,
                at.offset + at.length as u64,
            );
            let p = match w.origin(system, self.unit, parent, b"") {
                Ok(p) => p,
                Err(e) => return Err(Error::facts(e)),
            };
            let o = Origin::new(0, Source::Include, p, entered, 0, 0);
            if let Err(e) = w.origin(system, self.unit, o, b"") {
                return Err(Error::facts(e));
            }
        }
        Ok(())
    }

    pub fn kept(
        &mut self,
        system: &mut System,
        id: u64,
    ) -> Result<Option<(u32, u32, u32, u32)>, Error> {
        if id == 0 || id > self.kept.length() {
            return Ok(None);
        }
        let mut k = [0u8; WIDTH];
        if let Err(e) = self.kept.get(system, id - 1, &mut k) {
            return Err(Error::window(e));
        }
        Ok(Some((get(&k, 0), get(&k, 4), get(&k, 8), get(&k, 12))))
    }

    pub fn new(
        system: &mut System,
        directory: &[u8],
        pages: u32,
        writer: Option<Writer>,
        deps: Option<Output>,
        unit: u64,
    ) -> Result<Origins, Error> {
        let kept = match Store::new(system, directory, WIDTH, pages) {
            Ok(s) => s,
            Err(e) => return Err(Error::window(e)),
        };
        let written = match Store::new(system, directory, 1, pages) {
            Ok(s) => s,
            Err(e) => return Err(Error::window(e)),
        };
        let mut writer = writer;
        if let Some(w) = &mut writer {
            w.next_origin = STAGE + 1;
        }
        Ok(Origins {
            writer,
            deps,
            unit,
            kept,
            written,
            count: 0,
            parse_next: cap_common::facts::stage::base(cap_common::facts::stage::PARSE) + 1,
        })
    }

    pub fn swap_stage(&mut self) {
        if let Some(w) = &mut self.writer {
            (w.next_origin, self.parse_next) = (self.parse_next, w.next_origin);
        }
    }
}

fn get(b: &[u8], at: usize) -> u32 {
    let mut v = 0u32;
    let mut i = 0;
    while i < 4 {
        v |= (b[at + i] as u32) << (8 * i);
        i += 1;
    }
    v
}

fn put(b: &mut [u8], at: usize, v: u32) {
    let mut i = 0;
    while i < 4 {
        b[at + i] = (v >> (8 * i)) as u8;
        i += 1;
    }
}
