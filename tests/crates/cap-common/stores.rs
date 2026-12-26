// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::text::hash::Hash;
use cap_common::text::names::Names;
use cap_common::text::text::Text;
use cap_common::window::error::Error;
use cap_common::window::page::Page;
use cap_common::window::store::Store;
use cap_common::window::window::DEFAULT_PAGES;

use crate::child::spawn_child;
use crate::{pattern, scratch_dir};

#[test]
fn sixteen_million_records_read_back_under_the_default_ring() {
    let dir = scratch_dir("stores-16m");
    let c = spawn_child(&["store-16m", dir.to_str().unwrap()], b"", 0);
    let stderr = String::from_utf8_lossy(&c.stderr);
    assert_eq!(c.status, 0, "{stderr}");
    assert!(
        stderr.contains(&format!("peak {DEFAULT_PAGES}\n")),
        "peak stays at the ring: {stderr}"
    );
}

pub fn sixteen_million(dir: &[u8]) -> usize {
    let mut system = System::new();
    Page::reset_peak();
    let base = Page::in_use();
    let mut store = Store::new(&mut system, dir, 4, DEFAULT_PAGES).ok().unwrap();
    let count: u32 = 16 * 1024 * 1024;
    let mut i: u32 = 0;
    while i < count {
        store
            .add(&mut system, &i.wrapping_mul(2654435761).to_le_bytes())
            .ok()
            .unwrap();
        i += 1;
    }
    assert_eq!(store.length(), count as u64);
    let mut out = [0u8; 4];
    i = 0;
    while i < count {
        store.get(&mut system, i as u64, &mut out).ok().unwrap();
        assert_eq!(
            u32::from_le_bytes(out),
            i.wrapping_mul(2654435761),
            "record {i}"
        );
        i += 1;
    }
    let peak = Page::peak() - base;
    store.finish(&mut system);
    peak
}

#[test]
fn records_can_be_overwritten_after_eviction() {
    let dir = scratch_dir("stores-set");
    let dir = dir.to_str().unwrap().as_bytes();
    let mut system = System::new();
    let mut store = Store::new(&mut system, dir, 100, 2).ok().unwrap();
    let mut i = 0u64;
    while i < 10_000 {
        store.add(&mut system, &i.to_le_bytes()).ok().unwrap();
        i += 1;
    }
    store.set(&mut system, 3, &[9; 100]).ok().unwrap();
    let mut out = [0u8; 100];
    store.get(&mut system, 9_999, &mut out).ok().unwrap();
    assert_eq!(u64::from_le_bytes(out[..8].try_into().unwrap()), 9_999);
    store.get(&mut system, 3, &mut out).ok().unwrap();
    assert_eq!(out, [9; 100]);
    store.finish(&mut system);
}

#[test]
fn a_page_far_past_the_end_is_refused() {
    let dir = scratch_dir("stores-beyond");
    let dir = dir.to_str().unwrap().as_bytes();
    let mut system = System::new();
    let mut store = Store::new(&mut system, dir, 42, 2).ok().unwrap();
    let per_page = (cap_common::window::page::SIZE / 42) as u64;
    let mut out = [0u8; 42];
    assert!(store.page(&mut system, 1, false).err() == Some(Error::Beyond));
    let far = u32::MAX as u64;
    assert!(store.get(&mut system, far, &mut out).err() == Some(Error::Beyond));
    assert!(store.set(&mut system, far, &[1]).err() == Some(Error::Beyond));
    assert_eq!(Error::Beyond.code(), "R010");
    let mut i = 0u64;
    while i < per_page * 5 + 3 {
        store.add(&mut system, &i.to_le_bytes()).ok().unwrap();
        i += 1;
    }
    i = 0;
    while i < per_page * 5 + 3 {
        store.get(&mut system, i, &mut out).ok().unwrap();
        assert_eq!(
            u64::from_le_bytes(out[..8].try_into().unwrap()),
            i,
            "record {i}"
        );
        i += 1;
    }
    assert!(store.page(&mut system, 6, false).is_ok());
    assert!(store.page(&mut system, 8, true).err() == Some(Error::Beyond));
    assert!(store.get(&mut system, far, &mut out).err() == Some(Error::Beyond));
    store.finish(&mut system);
}

#[test]
fn bytes_and_text() {
    let dir = scratch_dir("stores-bytes");
    let dir = dir.to_str().unwrap().as_bytes();
    let mut system = System::new();
    let mut bytes = Bytes::new(&mut system, dir, 2).ok().unwrap();
    let data = pattern(100_000);
    let start = bytes.add(&mut system, &data).ok().unwrap();
    assert_eq!(start, 0);
    assert_eq!(bytes.length(), 100_000);
    let mut out = vec![0u8; 100_000];
    assert_eq!(bytes.copy(&mut system, 0, &mut out).ok().unwrap(), 100_000);
    assert!(out == data);
    bytes.set(&mut system, 5, 0xAB).ok().unwrap();
    assert_eq!(bytes.get(&mut system, 5).ok().unwrap(), 0xAB);

    let mut text = Text::new(0, 0);
    text.add(&mut system, &mut bytes, b"hello, ").ok().unwrap();
    text.add(&mut system, &mut bytes, b"world").ok().unwrap();
    assert_eq!(text.length(), 12);
    assert!(
        text.equals(&mut system, &mut bytes, b"hello, world")
            .ok()
            .unwrap()
    );
    assert!(
        !text
            .equals(&mut system, &mut bytes, b"hello, World")
            .ok()
            .unwrap()
    );
    bytes.clear();
    assert_eq!(bytes.length(), 0);
    bytes.finish(&mut system);
}

#[test]
fn names_intern_each_word_once() {
    let dir = scratch_dir("stores-names");
    let dir = dir.to_str().unwrap().as_bytes();
    let mut system = System::new();
    let mut names = Names::new(&mut system, dir, 4).ok().unwrap();
    let count = 50_000;
    let mut first = Vec::new();
    for i in 0..count {
        let word = format!("word-{i}");
        first.push(names.add(&mut system, dir, word.as_bytes()).ok().unwrap());
    }
    assert_eq!(names.length(), count as u64);
    for (i, name) in first.iter().enumerate() {
        let word = format!("word-{i}");
        assert!(names.add(&mut system, dir, word.as_bytes()).ok().unwrap() == *name);
        assert!(names.find(&mut system, word.as_bytes()).ok().unwrap() == Some(*name));
        let mut out = [0u8; 32];
        let n = names.get(&mut system, *name, &mut out).ok().unwrap();
        assert_eq!(&out[..n], word.as_bytes());
    }
    assert!(names.find(&mut system, b"absent").ok().unwrap().is_none());
    names.finish(&mut system);
}

#[test]
fn hash_is_fnv1a() {
    let mut h = Hash::new();
    h.add(b"a");
    assert_eq!(h.finish(), 0xaf63dc4c8601ec8c);
}

#[test]
fn region_arena_and_byte_pool_grow_cleanly() {
    use cap_common::window::arena::{Arena, BytePool};
    let mut arena = Arena::new(8, 2).unwrap();
    for i in 0u64..128 {
        let idx = arena.push(&i.to_le_bytes()).unwrap();
        assert_eq!(idx, i as usize);
    }
    assert_eq!(arena.length(), 128);
    let mut buf = [0u8; 8];
    assert!(arena.get(99, &mut buf));
    assert_eq!(u64::from_le_bytes(buf), 99);
    arena.free();

    let mut pool = BytePool::new(4096).unwrap();
    let a = pool.append(b"hello-cap-lisp").unwrap();
    let b = pool.append(b"world-arena").unwrap();
    let mut out = [0u8; 32];
    let n = pool.read(a, 14, &mut out);
    assert_eq!(&out[..n], b"hello-cap-lisp");
    let m = pool.read(b, 11, &mut out);
    assert_eq!(&out[..m], b"world-arena");
    pool.free();
}
