// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::cell::RefCell;

thread_local! {
    static REGIONS: RefCell<Vec<Option<Vec<u8>>>> = const { RefCell::new(Vec::new()) };
}

pub const LARGEST: usize = 1 << 34;

fn with<R>(region: u32, f: impl FnOnce(&mut Vec<u8>) -> R) -> R {
    REGIONS.with_borrow_mut(|regions| match regions.get_mut(region as usize) {
        Some(Some(bytes)) => f(bytes),
        _ => panic!("byte region {region} used where it does not exist"),
    })
}

pub fn create(size: usize) -> Option<u32> {
    if size > LARGEST {
        return None;
    }
    let mut bytes = Vec::new();
    if bytes.try_reserve_exact(size).is_err() {
        return None;
    }
    bytes.resize(size, 0);
    REGIONS.with_borrow_mut(|regions| {
        if let Some(index) = regions.iter().position(Option::is_none) {
            regions[index] = Some(bytes);
            return u32::try_from(index).ok();
        }
        regions.push(Some(bytes));
        u32::try_from(regions.len() - 1).ok()
    })
}

pub fn free(region: u32) {
    REGIONS.with_borrow_mut(|regions| {
        if let Some(slot) = regions.get_mut(region as usize) {
            *slot = None;
        }
    });
}

pub fn grow(region: u32, new_size: usize) -> bool {
    if new_size > LARGEST {
        return false;
    }
    with(region, |bytes| {
        if new_size <= bytes.len() {
            return true;
        }
        let add = new_size - bytes.len();
        if bytes.try_reserve(add).is_err() {
            return false;
        }
        bytes.resize(new_size, 0);
        true
    })
}

pub fn size(region: u32) -> usize {
    with(region, |bytes| bytes.len())
}

pub fn byte(region: u32, at: usize) -> u8 {
    with(region, |bytes| bytes.get(at).copied().unwrap_or(0))
}

pub fn set_byte(region: u32, at: usize, value: u8) {
    with(region, |bytes| {
        if let Some(slot) = bytes.get_mut(at) {
            *slot = value;
        }
    });
}

pub fn read(region: u32, at: usize, into: &mut [u8]) -> usize {
    with(region, |bytes| {
        if at >= bytes.len() {
            return 0;
        }
        let count = into.len().min(bytes.len() - at);
        into[..count].copy_from_slice(&bytes[at..at + count]);
        count
    })
}

pub fn write(region: u32, at: usize, from: &[u8]) -> usize {
    with(region, |bytes| {
        if at >= bytes.len() {
            return 0;
        }
        let count = from.len().min(bytes.len() - at);
        bytes[at..at + count].copy_from_slice(&from[..count]);
        count
    })
}

pub fn fill(region: u32, at: usize, count: usize, value: u8) {
    with(region, |bytes| {
        if at >= bytes.len() {
            return;
        }
        let end = at.saturating_add(count).min(bytes.len());
        bytes[at..end].fill(value);
    });
}

pub fn copy_within(region: u32, from: usize, to: usize, count: usize) {
    with(region, |bytes| {
        let fits = |start: usize| {
            start
                .checked_add(count)
                .is_some_and(|end| end <= bytes.len())
        };
        if fits(from) && fits(to) {
            bytes.copy_within(from..from + count, to);
        }
    });
}

pub fn load(region: u32, at: usize, width: usize) -> u64 {
    with(region, |bytes| {
        let Some(end) = at.checked_add(width) else {
            return 0;
        };
        if width > 8 || end > bytes.len() {
            return 0;
        }
        let mut value = 0u64;
        for (index, byte) in bytes[at..end].iter().enumerate() {
            value |= u64::from(*byte) << (8 * index);
        }
        value
    })
}

pub fn store(region: u32, at: usize, width: usize, value: u64) {
    with(region, |bytes| {
        let Some(end) = at.checked_add(width) else {
            return;
        };
        if width > 8 || end > bytes.len() {
            return;
        }
        for (index, byte) in bytes[at..end].iter_mut().enumerate() {
            *byte = (value >> (8 * index)) as u8;
        }
    });
}

pub fn live() -> usize {
    REGIONS.with_borrow(|regions| regions.iter().filter(|slot| slot.is_some()).count())
}
