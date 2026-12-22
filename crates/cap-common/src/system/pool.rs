// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::cell::RefCell;
use std::sync::Mutex;

use crate::window::page::{NONE, POOL, SIZE};

struct Table {
    used: Vec<bool>,
    in_use: usize,
    peak: usize,
}

static TABLE: Mutex<Table> = Mutex::new(Table {
    used: Vec::new(),
    in_use: 0,
    peak: 0,
});

struct Slot {
    bytes: Option<Box<[u8; SIZE]>>,
    number: u64,
    length: u16,
    dirty: bool,
    held: bool,
}

thread_local! {
    static SLOTS: RefCell<Vec<Slot>> = const { RefCell::new(Vec::new()) };
}

fn table() -> std::sync::MutexGuard<'static, Table> {
    match TABLE.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn held_slot(slots: &mut [Slot], slot: u32) -> &mut Slot {
    match slots.get_mut(slot as usize) {
        Some(s) if s.held => s,
        _ => panic!("page slot {slot} used on a thread that did not claim it"),
    }
}

fn with<R>(slot: u32, f: impl FnOnce(&mut Slot) -> R) -> R {
    SLOTS.with_borrow_mut(|slots| f(held_slot(slots, slot)))
}

fn look<R>(slot: u32, f: impl FnOnce(&Slot) -> R) -> R {
    SLOTS.with_borrow(|slots| match slots.get(slot as usize) {
        Some(s) if s.held => f(s),
        _ => panic!("page slot {slot} used on a thread that did not claim it"),
    })
}

pub fn claim(count: usize) -> Option<u32> {
    let mut t = table();
    if t.used.is_empty() {
        t.used = vec![false; POOL];
    }
    let mut start = 0;
    while start + count <= POOL {
        let mut free = 0;
        while free < count && !t.used[start + free] {
            free += 1;
        }
        if free == count {
            t.used[start..start + count].fill(true);
            t.in_use += count;
            if t.in_use > t.peak {
                t.peak = t.in_use;
            }
            drop(t);
            SLOTS.with_borrow_mut(|slots| {
                while slots.len() < start + count {
                    slots.push(Slot {
                        bytes: None,
                        number: NONE,
                        length: 0,
                        dirty: false,
                        held: false,
                    });
                }
                for s in &mut slots[start..start + count] {
                    s.number = NONE;
                    s.length = 0;
                    s.dirty = false;
                    s.held = true;
                }
            });
            return Some(start as u32);
        }
        start += free + 1;
    }
    None
}

pub fn release(slot: u32, count: usize) {
    SLOTS.with_borrow_mut(|slots| {
        let mut i = 0;
        while i < count {
            held_slot(slots, slot + i as u32).held = false;
            i += 1;
        }
    });
    let mut t = table();
    let at = slot as usize;
    t.used[at..at + count].fill(false);
    t.in_use -= count;
}

pub fn in_use() -> usize {
    table().in_use
}

pub fn peak() -> usize {
    table().peak
}

pub fn reset_peak() {
    let mut t = table();
    t.peak = t.in_use;
}

fn bytes(s: &mut Slot) -> &mut [u8; SIZE] {
    s.bytes.get_or_insert_with(|| Box::new([0; SIZE]))
}

pub fn byte(slot: u32, at: usize) -> u8 {
    look(slot, |s| match &s.bytes {
        Some(bytes) => bytes[at],
        None => 0,
    })
}

pub fn set_byte(slot: u32, at: usize, value: u8) {
    with(slot, |s| bytes(s)[at] = value);
}

pub fn read(slot: u32, at: usize, into: &mut [u8]) -> usize {
    look(slot, |s| {
        let n = into.len().min(SIZE - at);
        match &s.bytes {
            Some(bytes) => into[..n].copy_from_slice(&bytes[at..at + n]),
            None => into[..n].fill(0),
        }
        n
    })
}

pub fn write(slot: u32, at: usize, from: &[u8]) -> usize {
    with(slot, |s| {
        let n = from.len().min(SIZE - at);
        bytes(s)[at..at + n].copy_from_slice(&from[..n]);
        n
    })
}

pub fn fill(slot: u32, at: usize, count: usize, value: u8) {
    with(slot, |s| bytes(s)[at..at + count].fill(value));
}

pub fn find(first: u32, count: u32, number: u64) -> Option<u32> {
    SLOTS.with_borrow(|slots| {
        let from = first as usize;
        let run = match slots.get(from..from + count as usize) {
            Some(run) => run,
            None => panic!("page slots from {first} used on a thread that did not claim them"),
        };
        let mut i = 0;
        while i < run.len() {
            if run[i].number == number {
                if !run[i].held {
                    panic!(
                        "page slot {} used on a thread that did not claim it",
                        from + i
                    );
                }
                return Some(first + i as u32);
            }
            i += 1;
        }
        None
    })
}

pub fn number(slot: u32) -> u64 {
    look(slot, |s| s.number)
}

pub fn set_number(slot: u32, number: u64) {
    with(slot, |s| s.number = number);
}

pub fn length(slot: u32) -> usize {
    look(slot, |s| s.length as usize)
}

pub fn set_length(slot: u32, length: usize) {
    with(slot, |s| s.length = length as u16);
}

pub fn dirty(slot: u32) -> bool {
    look(slot, |s| s.dirty)
}

pub fn set_dirty(slot: u32, dirty: bool) {
    with(slot, |s| s.dirty = dirty);
}
