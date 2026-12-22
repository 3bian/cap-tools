// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::kind::Kind;
use cap_common::system::system::System;
use cap_common::window::store::Store;

use crate::facts::Facts;
use crate::problem::{Problem, window};
use crate::value::Value;
use cap_common::text::field::Field;

#[derive(Clone, Copy)]
pub enum By {
    Keys(usize),
    Row {
        column: usize,
        kind: Kind,
        descending: bool,
    },
}

fn less(
    system: &mut System,
    facts: &mut Facts,
    by: By,
    a: &[u8],
    b: &[u8],
) -> Result<bool, Problem> {
    match by {
        By::Keys(count) => {
            let mut i = 0;
            while i < count {
                let x = Field::get64(a, 8 * i);
                let y = Field::get64(b, 8 * i);
                if x != y {
                    return Ok(x < y);
                }
                i += 1;
            }
            Ok(false)
        }
        By::Row {
            column,
            kind,
            descending,
        } => {
            let x = facts.row(system, Field::get64(a, 0))?;
            let y = facts.row(system, Field::get64(b, 0))?;
            let order = facts.compare(
                system,
                Value::of(kind, x.values[column]),
                Value::of(kind, y.values[column]),
            )?;
            let order = match order {
                Some(o) => o,
                None => 0,
            };
            Ok(if descending { order > 0 } else { order < 0 })
        }
    }
}

fn read(system: &mut System, store: &mut Store, index: u64, out: &mut [u8]) -> Result<(), Problem> {
    match store.get(system, index, out) {
        Ok(()) => Ok(()),
        Err(e) => Err(window(e)),
    }
}

fn write(system: &mut System, store: &mut Store, index: u64, record: &[u8]) -> Result<(), Problem> {
    match store.set(system, index, record) {
        Ok(()) => Ok(()),
        Err(e) => Err(window(e)),
    }
}

fn pass(
    system: &mut System,
    facts: &mut Facts,
    by: By,
    from: &mut Store,
    to: &mut Store,
    run: u64,
) -> Result<(), Problem> {
    let n = from.length();
    let w = from.width();
    let mut a = [0u8; 64];
    let mut b = [0u8; 64];
    let mut start = 0;
    let mut out = 0;
    while start < n {
        let middle = if start + run < n { start + run } else { n };
        let end = if middle + run < n { middle + run } else { n };
        let mut i = start;
        let mut j = middle;
        while i < middle || j < end {
            let take_right = if i >= middle {
                true
            } else if j >= end {
                false
            } else {
                read(system, from, i, &mut a[..w])?;
                read(system, from, j, &mut b[..w])?;
                less(system, facts, by, &b[..w], &a[..w])?
            };
            if take_right {
                read(system, from, j, &mut b[..w])?;
                write(system, to, out, &b[..w])?;
                j += 1;
            } else {
                read(system, from, i, &mut a[..w])?;
                write(system, to, out, &a[..w])?;
                i += 1;
            }
            out += 1;
        }
        start = end;
    }
    Ok(())
}

pub fn sort(
    system: &mut System,
    facts: &mut Facts,
    by: By,
    items: &mut Store,
    directory: &[u8],
) -> Result<(), Problem> {
    let n = items.length();
    if n < 2 {
        return Ok(());
    }
    let w = items.width();
    let mut temp = match Store::new(system, directory, w, 2) {
        Ok(s) => s,
        Err(e) => return Err(window(e)),
    };
    let zero = [0u8; 64];
    let mut i = 0;
    while i < n {
        if let Err(e) = temp.add(system, &zero[..w]) {
            temp.finish(system);
            return Err(window(e));
        }
        i += 1;
    }
    let mut run = 1;
    let mut in_items = true;
    let mut result = Ok(());
    while run < n && result.is_ok() {
        result = if in_items {
            pass(system, facts, by, items, &mut temp, run)
        } else {
            pass(system, facts, by, &mut temp, items, run)
        };
        in_items = !in_items;
        run *= 2;
    }
    if result.is_ok() && !in_items {
        let mut r = [0u8; 64];
        let mut k = 0;
        while k < n && result.is_ok() {
            result = read(system, &mut temp, k, &mut r[..w]);
            if result.is_ok() {
                result = write(system, items, k, &r[..w]);
            }
            k += 1;
        }
    }
    temp.finish(system);
    result
}
