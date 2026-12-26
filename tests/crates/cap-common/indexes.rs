// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::hash_index::{HashIndex, hash_bytes, hash_u32, hash_u64};
use cap_common::window::input::Input;
use cap_common::window::line_index::LineIndex;
use cap_common::window::page::Page;
use cap_common::window::worklist::Worklist;

use crate::child::spawn_child;
use crate::scratch_dir;

#[test]
fn hash_index_rehash_over_25000_entries_with_bounded_pages() {
    let dir = scratch_dir("hash-index-25k");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let mut system = System::new();

    let mut idx = HashIndex::new(&mut system, dir_bytes, 4).ok().unwrap();
    assert!(idx.is_empty());
    assert_eq!(idx.len(), 0);
    assert_eq!(idx.capacity(), 256);

    let total: u64 = 25_000;
    for k in 0..total {
        let prev = idx.insert_u64(&mut system, k, k * 3 + 7).ok().unwrap();
        assert_eq!(prev, None, "key {k} was new");
    }
    assert_eq!(idx.len(), total);
    assert!(!idx.is_empty());
    assert!(idx.capacity().is_power_of_two());
    assert!(idx.capacity() >= 32_768);

    // Overwrite a subset and confirm old value returned and length unchanged.
    for k in (0..total).step_by(97) {
        let prev = idx.insert_u64(&mut system, k, k * 5 + 11).ok().unwrap();
        assert_eq!(prev, Some(k * 3 + 7));
    }
    assert_eq!(idx.len(), total);

    // Verify all 25,000 entries and missing keys.
    for k in 0..total {
        let expected = if k % 97 == 0 { k * 5 + 11 } else { k * 3 + 7 };
        assert_eq!(idx.get_u64(&mut system, k).ok().unwrap(), Some(expected));
    }
    assert_eq!(idx.get_u64(&mut system, total).ok().unwrap(), None);
    assert_eq!(idx.get_u64(&mut system, u64::MAX).ok().unwrap(), None);

    // u32 helper smoke check.
    assert_eq!(idx.insert_u32(&mut system, 42, 999).ok().unwrap(), Some(42 * 3 + 7));
    assert_eq!(idx.get_u32(&mut system, 42).ok().unwrap(), Some(999));
    assert_eq!(idx.remove_u32(&mut system, 42).ok().unwrap(), Some(999));
    assert_eq!(idx.get_u32(&mut system, 42).ok().unwrap(), None);
    assert_eq!(idx.len(), total - 1);

    idx.clear(&mut system).ok().unwrap();
    assert!(idx.is_empty());
    assert_eq!(idx.len(), 0);
    assert_eq!(idx.get_u64(&mut system, 0).ok().unwrap(), None);
    assert_eq!(idx.get_u64(&mut system, 12_345).ok().unwrap(), None);

    // Re-insert after clear works cleanly.
    assert_eq!(idx.insert_u64(&mut system, 7, 77).ok().unwrap(), None);
    assert_eq!(idx.get_u64(&mut system, 7).ok().unwrap(), Some(77));

    idx.finish(&mut system);
}

#[test]
fn hash_index_tombstone_probing_and_collision_chains() {
    let dir = scratch_dir("hash-index-tombstone");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let mut system = System::new();

    let mut idx = HashIndex::new(&mut system, dir_bytes, 4).ok().unwrap();
    let shared_hash = hash_bytes(b"colliding-bucket");

    // Insert 32 entries sharing the exact same key_hash with distinct tags.
    for tag in 0..32u64 {
        assert_eq!(
            idx.insert(&mut system, shared_hash, tag, tag * 100 + 1)
                .ok()
                .unwrap(),
            None
        );
    }
    assert_eq!(idx.len(), 32);

    // Remove every odd tag in the middle of the probe chain.
    for tag in (1..32u64).step_by(2) {
        assert_eq!(
            idx.remove(&mut system, shared_hash, tag).ok().unwrap(),
            Some(tag * 100 + 1)
        );
        // Removing a second time returns None.
        assert_eq!(idx.remove(&mut system, shared_hash, tag).ok().unwrap(), None);
    }
    assert_eq!(idx.len(), 16);

    // Every remaining even tag must still be found past the tombstones.
    for tag in 0..32u64 {
        let got = idx.get(&mut system, shared_hash, tag).ok().unwrap();
        if tag % 2 == 0 {
            assert_eq!(got, Some(tag * 100 + 1), "even tag {tag} must survive tombstones");
        } else {
            assert_eq!(got, None, "odd tag {tag} was deleted");
        }
    }

    // Probe iterator yields exactly the 16 surviving entries for shared_hash.
    let mut probe = idx.probe(shared_hash);
    let mut found = Vec::new();
    while let Some((tag, val)) = idx.probe_next(&mut system, shared_hash, &mut probe).ok().unwrap() {
        found.push((tag, val));
    }
    found.sort_unstable();
    let expected: Vec<(u64, u64)> = (0..32u64)
        .filter(|t| t % 2 == 0)
        .map(|t| (t, t * 100 + 1))
        .collect();
    assert_eq!(found, expected);

    // Churn insert+remove 1,000 times keeping len <= 32: table compacts tombstones without growing.
    let cap_before = idx.capacity();
    for round in 0..1000u64 {
        let key = 10_000 + round;
        assert_eq!(idx.insert_u64(&mut system, key, round).ok().unwrap(), None);
        assert_eq!(idx.get_u64(&mut system, key).ok().unwrap(), Some(round));
        assert_eq!(idx.remove_u64(&mut system, key).ok().unwrap(), Some(round));
    }
    assert_eq!(idx.len(), 16);
    assert_eq!(
        idx.capacity(),
        cap_before,
        "tombstone compaction prevents unbounded capacity growth"
    );
    for tag in (0..32u64).step_by(2) {
        assert_eq!(
            idx.get(&mut system, shared_hash, tag).ok().unwrap(),
            Some(tag * 100 + 1)
        );
    }

    // Sanity-check deterministic hashing helpers.
    assert_eq!(hash_bytes(b"alpha"), hash_bytes(b"alpha"));
    assert_ne!(hash_bytes(b"alpha"), hash_bytes(b"alphb"));
    assert_ne!(hash_u32(1), hash_u32(2));
    assert_ne!(hash_u64(1), hash_u64(2));

    idx.finish(&mut system);
}

#[test]
fn worklist_fifo_dedup_sparse_ids_and_bounded_pages() {
    let dir = scratch_dir("worklist-fifo");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let mut system = System::new();

    let mut wl = Worklist::new(&mut system, dir_bytes, 4).ok().unwrap();
    assert!(wl.is_empty());
    assert_eq!(wl.len(), 0);
    assert_eq!(wl.pop(&mut system).ok().unwrap(), None);

    // Push 12,000 distinct IDs plus interspersed duplicates and sparse bitset-boundary IDs.
    let mut expected_order = Vec::new();
    let sparse = [0u32, 7, 8, 32_767, 32_768, 65_535, 65_536, 200_000];
    for &id in &sparse {
        assert!(wl.push_if_new(&mut system, id).ok().unwrap());
        assert!(!wl.push_if_new(&mut system, id).ok().unwrap());
        assert!(wl.is_visited(&mut system, id).ok().unwrap());
        expected_order.push(id);
    }
    assert!(!wl.is_visited(&mut system, 199_999).ok().unwrap());
    assert!(!wl.is_visited(&mut system, 500_000).ok().unwrap());

    for id in 1..=12_000u32 {
        let added = wl.push_if_new(&mut system, id).ok().unwrap();
        if id == 7 || id == 8 {
            assert!(!added, "duplicate id {id} must be rejected");
        } else {
            assert!(added);
            expected_order.push(id);
        }
    }
    assert_eq!(wl.len(), expected_order.len() as u64);
    assert_eq!(wl.visited_count(), expected_order.len() as u64);

    // Drain FIFO and verify strict order + post-pop deduplication.
    let mut popped = Vec::with_capacity(expected_order.len());
    while let Some(id) = wl.pop(&mut system).ok().unwrap() {
        popped.push(id);
    }
    assert_eq!(popped, expected_order);
    assert!(wl.is_empty());
    assert_eq!(wl.len(), 0);
    assert_eq!(wl.pop(&mut system).ok().unwrap(), None);

    // Already-popped items remain visited and are not re-queued until clear().
    assert!(!wl.push_if_new(&mut system, 200_000).ok().unwrap());
    assert!(!wl.push_if_new(&mut system, 42).ok().unwrap());
    assert!(wl.is_empty());

    // After clear(), previously visited items can be enqueued again.
    wl.clear(&mut system).ok().unwrap();
    assert_eq!(wl.visited_count(), 0);
    assert!(!wl.is_visited(&mut system, 200_000).ok().unwrap());
    assert!(wl.push_if_new(&mut system, 200_000).ok().unwrap());
    assert_eq!(wl.pop(&mut system).ok().unwrap(), Some(200_000));

    wl.finish(&mut system);
}

#[test]
fn line_index_edge_cases_empty_crlf_lf_eof_and_position_bijection() {
    let dir = scratch_dir("line-index-edges");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let mut system = System::new();

    let samples: &[&[u8]] = &[
        b"",
        b"a",
        b"\n",
        b"\r\n",
        b"abc",
        b"abc\n",
        b"abc\r\n",
        b"first\nsecond\nthird",
        b"first\r\nsecond\r\nthird\r\n",
        b"\n\n\r\nline4\n",
    ];

    for &sample in samples {
        let mut idx = LineIndex::from_bytes(&mut system, dir_bytes, sample, 4)
            .ok()
            .unwrap();
        assert_eq!(idx.total_bytes(), sample.len() as u64);

        // Compare against CAP's canonical Position::next at every byte offset 0..=len.
        let mut pos = Position::new();
        for (off, &b) in sample.iter().enumerate() {
            let off = off as u64;
            let lc = idx.line_col(&mut system, off).ok().unwrap();
            assert_eq!(lc, (pos.line, pos.column), "offset {off} in {sample:?}");
            assert_eq!(
                idx.offset_of(&mut system, lc.0, lc.1).ok().unwrap(),
                Some(off),
                "round-trip at offset {off} in {sample:?}"
            );
            let z = idx.line_col_zero(&mut system, off).ok().unwrap();
            assert_eq!(z, (pos.line - 1, pos.column - 1));
            assert_eq!(
                idx.offset_of_zero(&mut system, z.0, z.1).ok().unwrap(),
                Some(off)
            );
            pos = pos.next(b);
        }
        // EOF offset check.
        let eof = sample.len() as u64;
        let eof_lc = idx.line_col(&mut system, eof).ok().unwrap();
        assert_eq!(eof_lc, (pos.line, pos.column), "EOF in {sample:?}");
        assert_eq!(
            idx.offset_of(&mut system, eof_lc.0, eof_lc.1).ok().unwrap(),
            Some(eof)
        );
        // Past EOF clamps to EOF.
        assert_eq!(
            idx.line_col(&mut system, eof + 500).ok().unwrap(),
            eof_lc
        );
        // Out-of-bounds line/col returns None.
        assert_eq!(idx.offset_of(&mut system, 0, 1).ok().unwrap(), None);
        assert_eq!(idx.offset_of(&mut system, 1, 0).ok().unwrap(), None);
        assert_eq!(
            idx.offset_of(&mut system, idx.line_count() + 1, 1)
                .ok()
                .unwrap(),
            None
        );
        assert_eq!(
            idx.offset_of(&mut system, eof_lc.0, eof_lc.1 + 1)
                .ok()
                .unwrap(),
            None
        );
        idx.finish(&mut system);
    }

    // Empty-file specific assertions.
    let mut empty = LineIndex::from_bytes(&mut system, dir_bytes, b"", 4)
        .ok()
        .unwrap();
    assert_eq!(empty.line_count(), 1);
    assert_eq!(empty.line_col(&mut system, 0).ok().unwrap(), (1, 1));
    assert_eq!(empty.offset_of(&mut system, 1, 1).ok().unwrap(), Some(0));
    assert_eq!(empty.offset_of(&mut system, 1, 2).ok().unwrap(), None);
    empty.finish(&mut system);
}

#[test]
fn line_index_100k_lines_streaming_input_and_bounded_pages() {
    let dir = scratch_dir("line-index-100k");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let path = dir.join("lines.txt");

    // 100,000 lines of fixed width "line-000000\n" (12 bytes each) = 1.2 MB.
    let line_count: usize = 100_000;
    let mut content = Vec::with_capacity(line_count * 12);
    for i in 0..line_count {
        content.extend_from_slice(format!("line-{i:06}\n").as_bytes());
    }
    std::fs::write(&path, &content).unwrap();

    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let mut input = Input::new(&mut system, file, None, 4).ok().unwrap();
    input.replay(77); // Verify from_input restores cursor position.

    let mut idx = LineIndex::from_input(&mut system, dir_bytes, &mut input, 4)
        .ok()
        .unwrap();
    assert_eq!(input.position(), 77, "from_input preserves Input cursor");
    // 100,000 newlines -> 100,001 line starts (line 100,001 is EOF).
    assert_eq!(idx.line_count(), (line_count + 1) as u32);
    assert_eq!(idx.total_bytes(), (line_count * 12) as u64);

    // Binary search checks across beginning, middle, and end.
    for &line_idx in &[0usize, 1, 2, 511, 512, 49_999, 50_000, 99_998, 99_999] {
        let start = (line_idx * 12) as u64;
        let line_no = (line_idx + 1) as u32;
        assert_eq!(idx.line_start(&mut system, line_no).ok().unwrap(), Some(start));
        assert_eq!(idx.line_col(&mut system, start).ok().unwrap(), (line_no, 1));
        assert_eq!(
            idx.line_col(&mut system, start + 5).ok().unwrap(),
            (line_no, 6)
        );
        assert_eq!(
            idx.line_col(&mut system, start + 11).ok().unwrap(),
            (line_no, 12)
        );
        assert_eq!(
            idx.offset_of(&mut system, line_no, 6).ok().unwrap(),
            Some(start + 5)
        );
        // Column 13 is past '\n' on a non-final line -> None.
        assert_eq!(idx.offset_of(&mut system, line_no, 13).ok().unwrap(), None);
    }
    // EOF at line 100,001, col 1.
    assert_eq!(
        idx.line_col(&mut system, (line_count * 12) as u64)
            .ok()
            .unwrap(),
        ((line_count + 1) as u32, 1)
    );
    assert_eq!(
        idx.offset_of(&mut system, (line_count + 1) as u32, 1)
            .ok()
            .unwrap(),
        Some((line_count * 12) as u64)
    );

    idx.finish(&mut system);
    input.finish();
    system.close(file);
}

#[test]
fn bounded_memory_in_isolated_child() {
    let dir = scratch_dir("index-memory-child");
    let child = spawn_child(&["index-memory", dir.to_str().unwrap()], b"", 0);
    assert_eq!(
        child.status,
        0,
        "isolated bounded-memory child failed: {}",
        String::from_utf8_lossy(&child.stderr)
    );
}

pub fn index_memory_child(system: &mut System, dir: &[u8]) {
    use cap_common::lisp::form_index::FormIndex;

    // 1. HashIndex across 25,000 entries with 4-page ring: peak <= 8 (old + new during rehash).
    Page::reset_peak();
    let mut h = HashIndex::new(system, dir, 4).ok().unwrap();
    for k in 0..25_000u64 {
        h.insert_u64(system, k, k ^ 0x55aa).ok().unwrap();
    }
    assert!(Page::peak() <= 8, "HashIndex peak {} > 8", Page::peak());
    assert_eq!(Page::in_use(), 4);
    h.finish(system);
    assert_eq!(Page::in_use(), 0);

    // 2. Worklist across 25,000 items with 4-page rings: peak <= 8 (queue + visited).
    Page::reset_peak();
    let mut wl = Worklist::new(system, dir, 4).ok().unwrap();
    for id in 0..25_000u32 {
        assert!(wl.push_if_new(system, id).ok().unwrap());
    }
    while wl.pop(system).ok().unwrap().is_some() {}
    assert!(Page::peak() <= 8, "Worklist peak {} > 8", Page::peak());
    assert_eq!(Page::in_use(), 8);
    wl.finish(system);
    assert_eq!(Page::in_use(), 0);

    // 3. LineIndex across 100,000 lines with 4-page ring: peak <= 4.
    Page::reset_peak();
    let mut li = LineIndex::new(system, dir, 4).ok().unwrap();
    let chunk = b"abcdefghijk\n";
    for _ in 0..100_000 {
        li.feed(system, chunk).ok().unwrap();
    }
    assert!(Page::peak() <= 4, "LineIndex peak {} > 4", Page::peak());
    assert_eq!(Page::in_use(), 4);
    li.finish(system);
    assert_eq!(Page::in_use(), 0);

    // 4. FormIndex across 2,000 forms with 4-page rings: peak <= 20 (Input + entries + names + HashIndex rehash).
    let path_str = format!("{}/forms.lisp", std::str::from_utf8(dir).unwrap());
    let mut src = Vec::with_capacity(2000 * 40);
    for i in 0..2000usize {
        src.extend_from_slice(format!("(defn f_{i} [x i32] i32 (add.wrap x {i}))\n").as_bytes());
    }
    std::fs::write(&path_str, &src).unwrap();
    Page::reset_peak();
    let file = system.open(path_str.as_bytes(), Access::Read).ok().unwrap();
    let mut input = Input::new(system, file, None, 4).ok().unwrap();
    let mut fi = FormIndex::build_with_pages(system, &mut input, dir, 4)
        .ok()
        .unwrap();
    assert_eq!(fi.count(), 2000);
    let e = fi.lookup(system, b"f_1999").ok().unwrap().unwrap();
    let mut buf = [0u8; 64];
    let n = FormIndex::read_form_bytes(system, &mut input, &e, &mut buf)
        .ok()
        .unwrap();
    assert_eq!(&buf[..n], b"(defn f_1999 [x i32] i32 (add.wrap x 1999))");
    assert!(Page::peak() <= 20, "FormIndex peak {} > 20", Page::peak());
    fi.finish(system);
    input.finish();
    system.close(file);
    assert_eq!(Page::in_use(), 0);
}
