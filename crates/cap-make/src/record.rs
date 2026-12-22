// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::load;
use crate::plan::Operation;
use crate::print::Out;
use crate::problem::Problems;
use crate::value::{NONE, Origin, Shape, Stop, Store};
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::sha1::Sha1;

pub const ENTRIES: usize = 2048;
const ID: usize = 128;

#[derive(Clone, Copy)]
struct Entry {
    id: [u8; ID],
    id_length: usize,
    digest: [u8; 20],
}

pub struct Record {
    entries: [Entry; ENTRIES],
    count: usize,
}

impl Record {
    pub const fn new() -> Record {
        Record {
            entries: [Entry {
                id: [0; ID],
                id_length: 0,
                digest: [0; 20],
            }; ENTRIES],
            count: 0,
        }
    }

    pub fn read(
        &mut self,
        system: &mut System,
        store: &mut Store,
        problems: &mut Problems,
        temp: &[u8],
        path: &[u8],
    ) -> Result<(), Stop> {
        if system.size(path).is_err() {
            return Ok(());
        }
        let forms = store.sequence(Shape::List, Origin::NOWHERE)?;
        if load::file(system, store, problems, temp, path, 0, forms).is_err() {
            return Ok(());
        }
        let mut f = store.first(forms);
        while f != NONE {
            let id = store.child(f, 1);
            let hex = store.child(f, 2);
            if store.head(f) == b"ran"
                && id != NONE
                && hex != NONE
                && store.shape(hex) == Shape::Text
            {
                let mut digest = [0u8; 20];
                if unhex(store.text(hex), &mut digest) {
                    self.set(store.text(id), digest);
                }
            }
            f = store.next(f);
        }
        Ok(())
    }

    pub fn get(&self, id: &[u8]) -> Option<[u8; 20]> {
        let mut i = 0;
        while i < self.count {
            if &self.entries[i].id[..self.entries[i].id_length] == id {
                return Some(self.entries[i].digest);
            }
            i += 1;
        }
        None
    }

    pub fn set(&mut self, id: &[u8], digest: [u8; 20]) {
        let mut i = 0;
        while i < self.count {
            if &self.entries[i].id[..self.entries[i].id_length] == id {
                self.entries[i].digest = digest;
                return;
            }
            i += 1;
        }
        if self.count == ENTRIES || id.len() > ID {
            return;
        }
        let e = &mut self.entries[self.count];
        e.id[..id.len()].copy_from_slice(id);
        e.id_length = id.len();
        e.digest = digest;
        self.count += 1;
    }

    pub fn write(&self, system: &mut System, path: &[u8]) -> bool {
        let file = match system.open(path, Access::Write) {
            Ok(f) => f,
            Err(_) => return false,
        };
        let mut out = Out::new(file);
        out.put(
            system,
            b";; cap-make's build record: what each operation last ran with.\n",
        );
        let mut i = 0;
        while i < self.count {
            let e = &self.entries[i];
            out.put(system, b"(ran ");
            out.string(system, &e.id[..e.id_length]);
            out.put(system, b" ");
            let mut h = [0u8; 40];
            hex(&e.digest, &mut h);
            out.string(system, &h);
            out.put(system, b")\n");
            i += 1;
        }
        out.flush(system);
        let failed = out.failed;
        system.close(file);
        !failed
    }
}

pub fn fingerprint(
    system: &mut System,
    operation: &Operation,
    arguments: &[&[u8]],
) -> Option<[u8; 20]> {
    let mut sha = Sha1::new();
    sha.update(operation.program());
    sha.update(&[0]);
    let mut i = 0;
    while i < arguments.len() {
        sha.update(arguments[i]);
        sha.update(&[0]);
        i += 1;
    }
    let mut k = 0;
    while k < operation.inputs.count() {
        let file = match system.open(operation.inputs.get(k), Access::Read) {
            Ok(f) => f,
            Err(_) => return None,
        };
        let mut buffer = [0u8; 8192];
        loop {
            match system.read(file, &mut buffer) {
                Ok(0) => break,
                Ok(n) => sha.update(&buffer[..n]),
                Err(_) => {
                    system.close(file);
                    return None;
                }
            }
        }
        system.close(file);
        sha.update(&[0]);
        k += 1;
    }
    Some(sha.finish())
}

fn hex(digest: &[u8; 20], out: &mut [u8; 40]) {
    let digits = b"0123456789abcdef";
    let mut i = 0;
    while i < 20 {
        out[2 * i] = digits[(digest[i] >> 4) as usize];
        out[2 * i + 1] = digits[(digest[i] & 15) as usize];
        i += 1;
    }
}

fn unhex(text: &[u8], out: &mut [u8; 20]) -> bool {
    if text.len() != 40 {
        return false;
    }
    let mut i = 0;
    while i < 40 {
        let c = text[i];
        let d = if c.is_ascii_digit() {
            c - b'0'
        } else if (b'a'..=b'f').contains(&c) {
            c - b'a' + 10
        } else {
            return false;
        };
        if i % 2 == 0 {
            out[i / 2] = d << 4;
        } else {
            out[i / 2] |= d;
        }
        i += 1;
    }
    true
}
