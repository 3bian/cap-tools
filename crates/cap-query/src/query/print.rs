// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::kind::Kind;
use cap_common::system::system::System;
use cap_common::window::output::Output;
use cap_common::window::store::Store;

use crate::facts::{NONE, TEXT};
use crate::problem::{Problem, window};
use crate::select::Select;
use crate::sort::{By, sort};
use crate::value::{Class, Value};

use super::Query;

impl Query {
    pub(super) fn print(
        &mut self,
        system: &mut System,
        t: usize,
        s: &Select,
        name: &[u8],
        out: &mut Output,
    ) -> Result<(), Problem> {
        let table = self.facts.tables[t];
        let mut line = [0u8; 4096];
        let mut n = put(&mut line, 0, b"(relation ");
        n = put(&mut line, n, name);
        n = put(&mut line, n, b" [");
        let mut c = 0;
        while c < table.count {
            if c > 0 {
                n = put(&mut line, n, b", ");
            }
            n = put(&mut line, n, table.columns[c].name());
            n = put(&mut line, n, b" ");
            n = put(&mut line, n, table.columns[c].kind.name());
            c += 1;
        }
        n = put(&mut line, n, b"])\n(facts ");
        n = put(&mut line, n, name);
        write(system, out, &line[..n])?;
        let mut items = match Store::new(system, self.facts.directory(), 8, 2) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        let result = self.print_rows(system, t, s, out, &mut items);
        items.finish(system);
        result?;
        write(system, out, b")\n")
    }

    fn print_rows(
        &mut self,
        system: &mut System,
        t: usize,
        s: &Select,
        out: &mut Output,
        items: &mut Store,
    ) -> Result<(), Problem> {
        let table = self.facts.tables[t];
        let mut at = table.first;
        while at != NONE {
            let mut b = [0u8; 8];
            let mut k = 0;
            while k < 8 {
                b[k] = (at >> (8 * k)) as u8;
                k += 1;
            }
            if let Err(e) = items.add(system, &b) {
                return Err(window(e));
            }
            at = self.facts.row(system, at)?.next;
        }
        if let Some(o) = s.order
            && let Some(c) = table.find(o.name.get())
        {
            let mut directory = [0u8; 1024];
            let dn = self.facts.directory().len();
            directory[..dn].copy_from_slice(self.facts.directory());
            let by = By::Row {
                column: c,
                kind: table.columns[c].kind,
                descending: o.descending,
            };
            sort(system, &mut self.facts, by, items, &directory[..dn])?;
        }
        let limit = match s.limit {
            Some(l) => l,
            None => u64::MAX,
        };
        let mut i = 0;
        while i < items.length() && i < limit {
            let mut b = [0u8; 8];
            if let Err(e) = items.get(system, i, &mut b) {
                return Err(window(e));
            }
            let mut index = 0u64;
            let mut k = 0;
            while k < 8 {
                index |= (b[k] as u64) << (8 * k);
                k += 1;
            }
            let r = self.facts.row(system, index)?;
            write(system, out, b"\n  [")?;
            let mut c = 0;
            while c < table.count {
                if c > 0 {
                    write(system, out, b" ")?;
                }
                self.print_value(
                    system,
                    Value::of(table.columns[c].kind, r.values[c]),
                    table.columns[c].kind,
                    out,
                )?;
                c += 1;
            }
            write(system, out, b"]")?;
            i += 1;
        }
        Ok(())
    }

    fn print_value(
        &mut self,
        system: &mut System,
        v: Value,
        kind: Kind,
        out: &mut Output,
    ) -> Result<(), Problem> {
        match v.class {
            Class::Bool => write(system, out, if v.number != 0 { b"true" } else { b"false" }),
            Class::Integer => {
                let mut digits = [0u8; 48];
                let mut n = 0;
                let negative = kind == Kind::I64 && v.number < 0;
                let mut x: u128 = if negative {
                    (-v.number) as u128
                } else {
                    v.number as u128
                };
                if x == 0 {
                    digits[0] = b'0';
                    n = 1;
                }
                while x > 0 {
                    digits[n] = b'0' + (x % 10) as u8;
                    x /= 10;
                    n += 1;
                }
                if negative {
                    write(system, out, b"-")?;
                }
                while n > 0 {
                    n -= 1;
                    write(system, out, &digits[n..n + 1])?;
                }
                Ok(())
            }
            Class::Symbol | Class::Text => {
                let length = self.facts.text(system, v.bits(), &mut self.scratch)?;
                let length = if length > TEXT { TEXT } else { length };
                if v.class == Class::Symbol {
                    let mut copy = [0u8; 256];
                    let l = if length > 256 { 256 } else { length };
                    copy[..l].copy_from_slice(&self.scratch[..l]);
                    return write(system, out, &copy[..l]);
                }
                write(system, out, b"\"")?;
                let mut i = 0;
                while i < length {
                    let b = self.scratch[i];
                    if b == b'"' || b == b'\\' {
                        write(system, out, &[b'\\', b])?;
                    } else if b == b'\n' {
                        write(system, out, b"\\n")?;
                    } else if b == b'\t' {
                        write(system, out, b"\\t")?;
                    } else if b < 0x20 || b == 0x7f {
                        let hex = b"0123456789abcdef";
                        write(
                            system,
                            out,
                            &[
                                b'\\',
                                b'x',
                                hex[(b >> 4) as usize],
                                hex[(b & 15) as usize],
                                b';',
                            ],
                        )?;
                    } else {
                        write(system, out, &[b])?;
                    }
                    i += 1;
                }
                write(system, out, b"\"")
            }
        }
    }
}

fn put(out: &mut [u8], at: usize, bytes: &[u8]) -> usize {
    let mut n = at;
    let mut i = 0;
    while i < bytes.len() && n < out.len() {
        out[n] = bytes[i];
        n += 1;
        i += 1;
    }
    n
}

fn write(system: &mut System, out: &mut Output, bytes: &[u8]) -> Result<(), Problem> {
    match out.write(system, bytes) {
        Ok(()) => Ok(()),
        Err(e) => Err(window(e)),
    }
}
