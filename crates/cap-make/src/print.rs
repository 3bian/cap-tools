// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::value::{NONE, Shape, Store};
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;

const BUFFER: usize = 1 << 16;

pub struct Out {
    pub file: File,
    buffer: [u8; BUFFER],
    length: usize,
    pub failed: bool,
}

impl Out {
    pub fn new(file: File) -> Out {
        Out {
            file,
            buffer: [0; BUFFER],
            length: 0,
            failed: false,
        }
    }

    pub fn put(&mut self, system: &mut System, bytes: &[u8]) {
        if bytes.len() > BUFFER - self.length {
            self.flush(system);
            if bytes.len() > BUFFER {
                if system.write(self.file, bytes).is_err() {
                    self.failed = true;
                }
                return;
            }
        }
        self.buffer[self.length..self.length + bytes.len()].copy_from_slice(bytes);
        self.length += bytes.len();
    }

    pub fn number(&mut self, system: &mut System, value: u64) {
        let mut d = [0u8; 20];
        let n = decimal(value, &mut d);
        self.put(system, &d[..n]);
    }

    pub fn string(&mut self, system: &mut System, bytes: &[u8]) {
        self.put(system, b"\"");
        let mut i = 0;
        let mut start = 0;
        while i < bytes.len() {
            let c = bytes[i];
            if c == b'"' || c == b'\\' || c == b'\n' {
                self.put(system, &bytes[start..i]);
                self.put(
                    system,
                    if c == b'\n' {
                        b"\\n"
                    } else if c == b'"' {
                        b"\\\""
                    } else {
                        b"\\\\"
                    },
                );
                start = i + 1;
            }
            i += 1;
        }
        self.put(system, &bytes[start..]);
        self.put(system, b"\"");
    }

    pub fn flush(&mut self, system: &mut System) {
        if self.length > 0
            && !self.failed
            && system
                .write(self.file, &self.buffer[..self.length])
                .is_err()
        {
            self.failed = true;
        }
        self.length = 0;
    }

    pub fn value(&mut self, system: &mut System, store: &Store, v: u32) {
        if v == NONE {
            return;
        }
        let item = store.get(v);
        match item.shape {
            Shape::Integer => {
                if item.negative {
                    self.put(system, b"-");
                }
                self.number(system, item.value);
            }
            Shape::Boolean => self.put(system, if item.value == 1 { b"true" } else { b"false" }),
            Shape::Text => self.string(system, store.text(v)),
            Shape::Symbol | Shape::Keyword => self.put(system, store.text(v)),
            Shape::List | Shape::Vector | Shape::Map => {
                let (open, close): (&[u8], &[u8]) = match item.shape {
                    Shape::List => (b"(", b")"),
                    Shape::Vector => (b"[", b"]"),
                    _ => (b"{", b"}"),
                };
                self.put(system, open);
                let mut c = item.first;
                let mut i = 0u32;
                while c != NONE {
                    if i > 0 {
                        self.put(
                            system,
                            if item.shape == Shape::Map && i.is_multiple_of(2) {
                                b", "
                            } else {
                                b" "
                            },
                        );
                    }
                    self.value(system, store, c);
                    c = store.next(c);
                    i += 1;
                }
                self.put(system, close);
            }
        }
    }

    pub fn form(&mut self, system: &mut System, store: &Store, form: u32) {
        let body = store.child(form, 2);
        if store.count(form) != 3 || store.shape(body) != Shape::Map {
            self.value(system, store, form);
            self.put(system, b"\n");
            return;
        }
        self.put(system, b"(");
        self.value(system, store, store.child(form, 0));
        self.put(system, b" ");
        self.value(system, store, store.child(form, 1));
        self.put(system, b"\n  {");
        let mut k = store.first(body);
        let mut first = true;
        while k != NONE {
            let v = store.next(k);
            if !first {
                self.put(system, b"\n   ");
            }
            first = false;
            self.value(system, store, k);
            self.put(system, b" ");
            self.value(system, store, v);
            k = if v == NONE { NONE } else { store.next(v) };
        }
        self.put(system, b"})\n");
    }
}
