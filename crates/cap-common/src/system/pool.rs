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

const NO_SLOT: u32 = u32::MAX;
const NO_MAP: u32 = u32::MAX;

struct Slot {
    bytes: Option<Box<[u8; SIZE]>>,
    number: u64,
    length: u16,
    dirty: bool,
    held: bool,
    referenced: bool,
    index_id: u32,
}

thread_local! {
    static SLOTS: RefCell<Vec<Slot>> = const { RefCell::new(Vec::new()) };
    static MAPS: RefCell<Vec<Vec<u32>>> = const { RefCell::new(Vec::new()) };
    static FREE_MAPS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

#[inline]
fn hash_page(number: u64, mask: usize) -> usize {
    (number.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) as usize & mask
}

fn map_remove(map: &mut [u32], slots: &[Slot], slot: u32, old_number: u64) {
    let mask = map.len() - 1;
    let mut i = hash_page(old_number, mask);
    loop {
        let cur = map[i];
        if cur == NO_SLOT {
            return;
        }
        if cur == slot {
            break;
        }
        i = (i + 1) & mask;
    }
    let mut hole = i;
    let mut j = (hole + 1) & mask;
    loop {
        let cur = map[j];
        if cur == NO_SLOT {
            map[hole] = NO_SLOT;
            return;
        }
        let home = hash_page(slots[cur as usize].number, mask);
        let dist_j = j.wrapping_sub(home) & mask;
        let dist_hole = hole.wrapping_sub(home) & mask;
        if dist_hole < dist_j {
            map[hole] = cur;
            hole = j;
        }
        j = (j + 1) & mask;
    }
}

fn map_insert(map: &mut [u32], slot: u32, number: u64) {
    let mask = map.len() - 1;
    let mut i = hash_page(number, mask);
    loop {
        let cur = map[i];
        if cur == NO_SLOT || cur == slot {
            map[i] = slot;
            return;
        }
        i = (i + 1) & mask;
    }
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
            let index_id = if count >= 16 {
                let cap = (count * 2).next_power_of_two();
                let reused = FREE_MAPS.with_borrow_mut(|f| f.pop());
                MAPS.with_borrow_mut(|maps| match reused {
                    Some(id) => {
                        let m = &mut maps[id as usize];
                        m.clear();
                        m.resize(cap, NO_SLOT);
                        id
                    }
                    None => {
                        let id = maps.len() as u32;
                        maps.push(vec![NO_SLOT; cap]);
                        id
                    }
                })
            } else {
                NO_MAP
            };
            SLOTS.with_borrow_mut(|slots| {
                while slots.len() < start + count {
                    slots.push(Slot {
                        bytes: None,
                        number: NONE,
                        length: 0,
                        dirty: false,
                        held: false,
                        referenced: false,
                        index_id: NO_MAP,
                    });
                }
                for s in &mut slots[start..start + count] {
                    s.number = NONE;
                    s.length = 0;
                    s.dirty = false;
                    s.held = true;
                    s.referenced = false;
                    s.index_id = index_id;
                }
            });
            return Some(start as u32);
        }
        start += free + 1;
    }
    None
}

pub fn release(slot: u32, count: usize) {
    let index_id = SLOTS.with_borrow_mut(|slots| {
        let id = if count > 0 {
            held_slot(slots, slot).index_id
        } else {
            NO_MAP
        };
        let mut i = 0;
        while i < count {
            let s = held_slot(slots, slot + i as u32);
            s.held = false;
            s.number = NONE;
            s.referenced = false;
            s.index_id = NO_MAP;
            i += 1;
        }
        id
    });
    if index_id != NO_MAP {
        FREE_MAPS.with_borrow_mut(|f| f.push(index_id));
    }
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

pub fn write_dirty(slot: u32, at: usize, from: &[u8]) -> usize {
    with(slot, |s| {
        let n = from.len().min(SIZE - at);
        bytes(s)[at..at + n].copy_from_slice(&from[..n]);
        s.dirty = true;
        n
    })
}

pub fn fill(slot: u32, at: usize, count: usize, value: u8) {
    with(slot, |s| bytes(s)[at..at + count].fill(value));
}

pub fn find(first: u32, count: u32, number: u64) -> Option<u32> {
    SLOTS.with_borrow_mut(|slots| {
        let from = first as usize;
        let end = from + count as usize;
        if end > slots.len() {
            panic!("page slots from {first} used on a thread that did not claim them");
        }
        let index_id = slots[from].index_id;
        if index_id != NO_MAP {
            let found = MAPS.with_borrow(|maps| {
                let map = &maps[index_id as usize];
                let mask = map.len() - 1;
                let mut i = hash_page(number, mask);
                loop {
                    let cur = map[i];
                    if cur == NO_SLOT {
                        return None;
                    }
                    if slots[cur as usize].number == number {
                        return Some(cur);
                    }
                    i = (i + 1) & mask;
                }
            });
            if let Some(cur) = found {
                if !slots[cur as usize].held {
                    panic!("page slot {cur} used on a thread that did not claim it");
                }
                slots[cur as usize].referenced = true;
            }
            return found;
        }
        let run = &mut slots[from..end];
        let mut i = 0;
        while i < run.len() {
            if run[i].number == number {
                if !run[i].held {
                    panic!(
                        "page slot {} used on a thread that did not claim it",
                        from + i
                    );
                }
                run[i].referenced = true;
                return Some(first + i as u32);
            }
            i += 1;
        }
        None
    })
}

pub fn pick_victim(first: u32, count: u32, start: u32) -> (u32, u32) {
    SLOTS.with_borrow_mut(|slots| {
        let from = first as usize;
        let c = count as usize;
        let mut idx = (start % count) as usize;
        let mut steps = 0;
        while steps < c {
            let s = &mut slots[from + idx];
            if s.number == NONE || !s.referenced {
                let next = ((idx + 1) % c) as u32;
                return (idx as u32, next);
            }
            s.referenced = false;
            idx = (idx + 1) % c;
            steps += 1;
        }
        let chosen = start % count;
        (chosen, (chosen + 1) % count)
    })
}

pub fn number(slot: u32) -> u64 {
    look(slot, |s| s.number)
}

pub fn set_number(slot: u32, number: u64) {
    SLOTS.with_borrow_mut(|slots| {
        let (old, index_id) = {
            let s = held_slot(slots, slot);
            (s.number, s.index_id)
        };
        if old == number {
            if number != NONE {
                slots[slot as usize].referenced = true;
            }
            return;
        }
        if index_id != NO_MAP {
            MAPS.with_borrow_mut(|maps| {
                let map = &mut maps[index_id as usize];
                if old != NONE {
                    map_remove(map, slots, slot, old);
                }
                slots[slot as usize].number = number;
                slots[slot as usize].referenced = number != NONE;
                if number != NONE {
                    map_insert(map, slot, number);
                }
            });
        } else {
            let s = &mut slots[slot as usize];
            s.number = number;
            s.referenced = number != NONE;
        }
    });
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
