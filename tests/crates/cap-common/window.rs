// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::error::Error;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common::window::page::{Page, SIZE};
use cap_common::window::store::Store;
use cap_common::window::window::Window;

use crate::child::spawn_child;
use crate::{pattern, scratch_dir};

#[test]
fn pool_claims_from_several_threads_do_not_overlap() {
    let c = spawn_child(&["pool-hammer"], b"", 0);
    let stderr = String::from_utf8_lossy(&c.stderr);
    assert_eq!(c.status, 0, "{stderr}");
    assert!(
        stderr.contains("pages out 0\n"),
        "every claimed page came back: {stderr}"
    );
}

pub fn pool_hammer() -> usize {
    use std::sync::{Arc, Mutex};
    let base = Page::in_use();
    let holders = Arc::new(Mutex::new(vec![0u64; cap_common::window::page::POOL]));
    let threads: Vec<_> = (0..8u64)
        .map(|t| {
            let holders = Arc::clone(&holders);
            std::thread::spawn(move || {
                let mut round = 0u64;
                while round < 3000 {
                    let count = 1 + ((t + round) % 4) as usize;
                    let first = Page::new(count).expect("the pool has room");
                    let mark = (t << 32) | round;
                    let slot = first.slot as usize;
                    {
                        let mut h = holders.lock().unwrap();
                        for (i, holder) in h[slot..slot + count].iter_mut().enumerate() {
                            assert_eq!(
                                *holder,
                                0,
                                "thread {t} round {round}: slot {} held",
                                slot + i
                            );
                            *holder = t + 1;
                        }
                    }
                    let mut k = 0;
                    while k < count {
                        let page = first.at(k as u32);
                        page.set_number(mark);
                        page.write(0, &mark.to_le_bytes());
                        page.write(SIZE - 8, &mark.to_le_bytes());
                        k += 1;
                    }
                    std::thread::yield_now();
                    k = 0;
                    while k < count {
                        let page = first.at(k as u32);
                        assert_eq!(page.number(), mark, "thread {t} round {round}: slot taken");
                        let (mut head, mut tail) = ([0u8; 8], [0u8; 8]);
                        page.read(0, &mut head);
                        page.read(SIZE - 8, &mut tail);
                        assert_eq!(head, mark.to_le_bytes(), "thread {t} round {round}");
                        assert_eq!(tail, mark.to_le_bytes(), "thread {t} round {round}");
                        k += 1;
                    }
                    holders.lock().unwrap()[slot..slot + count].fill(0);
                    first.release(count);
                    round += 1;
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    Page::in_use() - base
}

#[test]
fn a_page_used_on_another_thread_panics() {
    let page = Page::new(1).expect("the pool has room");
    page.set_number(7);
    let other = std::thread::spawn(move || page.number()).join();
    assert!(other.is_err(), "the other thread panicked");
    assert_eq!(page.number(), 7, "the claimer still has it");
    page.release(1);
}

#[test]
fn ring_sizes() {
    assert!(!Window::valid(1));
    assert!(Window::valid(2));
    assert!(!Window::valid(3));
    assert!(Window::valid(16));
    assert!(!Window::valid(17));
    let mut system = System::new();
    assert!(Window::new(&mut system, None, 3).err() == Some(Error::Ring));
    assert!(Window::new(&mut system, None, 1).err() == Some(Error::Ring));
    let mut w = Window::new(&mut system, None, 16).ok().unwrap();
    assert_eq!(w.pages(), 16);
    w.discard();
}

#[test]
fn ring_claims_and_returns_pool_pages() {
    let mut system = System::new();
    let before = Page::in_use();
    let mut w = Window::new(&mut system, None, 16).ok().unwrap();
    assert_eq!(Page::in_use(), before + 16);
    w.discard();
    assert_eq!(Page::in_use(), before);
}

#[test]
fn dirty_page_written_before_its_slot_is_reused() {
    let dir = scratch_dir("window-dirty");
    let mut system = System::new();
    let mut store = Store::new(&mut system, dir.to_str().unwrap().as_bytes(), SIZE, 2)
        .ok()
        .unwrap();
    let mut page = [0u8; SIZE];
    page[0] = 42;
    store.add(&mut system, &page).ok().unwrap();
    store.add(&mut system, &[1]).ok().unwrap();
    store.add(&mut system, &[2]).ok().unwrap();
    let mut out = [0u8; SIZE];
    store.get(&mut system, 0, &mut out).ok().unwrap();
    assert_eq!(out[0], 42);
    store.finish(&mut system);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn ten_megabyte_file_reads_correctly_at_ring_2_and_16() {
    let dir = scratch_dir("window-10mb");
    let data = pattern(10 * 1024 * 1024 + 123);
    let path = dir.join("input");
    std::fs::write(&path, &data).unwrap();
    for pages in [2, 16] {
        let mut system = System::new();
        let file = system
            .open(path.to_str().unwrap().as_bytes(), Access::Read)
            .unwrap();
        let mut input = Input::new(&mut system, file, None, pages).ok().unwrap();
        let mut i = 0;
        while let Some(b) = input.next(&mut system).ok().unwrap() {
            assert_eq!(b, data[i], "byte {i} at ring {pages}");
            i += 1;
        }
        assert_eq!(i, data.len());
        input.replay(5);
        assert_eq!(input.next(&mut system).ok().unwrap(), Some(data[5]));
        input.finish();
        system.close(file);
    }
}

#[test]
fn pipe_reads_correctly_at_ring_2_and_16() {
    let data = pattern(3 * 1024 * 1024 + 7);
    for pages in ["2", "16"] {
        let child = spawn_child(&["copy", pages], &data, 0);
        assert_eq!(
            child.status,
            0,
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        assert!(child.stdout == data, "pipe copy at ring {pages}");
    }
}

#[test]
fn piped_input_replays_from_spill() {
    let dir = scratch_dir("window-spill");
    let spill = dir.join("s.tmp");
    let data = pattern(1024 * 1024);
    let child = spawn_child(&["replay", "2", spill.to_str().unwrap()], &data, 0);
    assert_eq!(
        child.status,
        0,
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
    assert!(child.stdout == data, "second pass sees the same bytes");
}

#[test]
fn evicted_page_without_spill_is_an_error() {
    let data = pattern(64 * 1024);
    let child = spawn_child(&["replay", "2"], &data, 0);
    assert_eq!(child.status, 1);
    assert_eq!(child.stderr, b"C003");
}

#[test]
fn output_larger_than_the_ring() {
    let dir = scratch_dir("window-output");
    let path = dir.join("out");
    let data = pattern(10 * 1024 * 1024);
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Write)
        .unwrap();
    let mut output = Output::new(&mut system, file, 2).ok().unwrap();
    for piece in data.chunks(1000) {
        output.write(&mut system, piece).ok().unwrap();
    }
    assert_eq!(output.finish(&mut system).ok().unwrap(), data.len() as u64);
    system.close(file);
    assert!(std::fs::read(&path).unwrap() == data);
}

#[test]
fn no_temporary_file_remains_after_a_forced_error() {
    for how in ["exit", "panic"] {
        let dir = scratch_dir(&format!("window-fail-{how}"));
        let child = spawn_child(&["store-fail", dir.to_str().unwrap(), how], b"", 0);
        assert_ne!(child.status, 0);
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            0,
            "temporary file left after {how}"
        );
    }
}

#[test]
fn chunking_and_ring_size_do_not_change_output() {
    let data = pattern(16 * SIZE + 1000);
    let page_count = data.len().div_ceil(SIZE);
    let mut pages = 2;
    while pages <= page_count {
        for chunk in [1, 2, 3, 7] {
            let p = pages.to_string();
            let child = spawn_child(&["copy", &p], &data, chunk);
            assert_eq!(child.status, 0);
            assert!(child.stdout == data, "chunk {chunk}, ring {pages}");
            let stderr = String::from_utf8(child.stderr).unwrap();
            let peak: usize = stderr
                .trim()
                .strip_prefix("peak ")
                .unwrap()
                .parse()
                .unwrap();
            assert!(
                peak <= 2 * pages,
                "peak {peak} pages exceeds the two rings of {pages}"
            );
        }
        pages *= 2;
    }
}

#[test]
fn window_error_formats_errno_operation_path_pool_and_hint() {
    let mut buf = [0u8; 320];
    let n = cap_common::window::error::Error::System(28).format_context(
        b"flush",
        b"/tmp/build/out.o",
        4,
        &mut buf,
    );
    let msg = std::str::from_utf8(&buf[..n]).unwrap();
    assert!(msg.contains("window flush failed: OS I/O error (errno 28)"), "{msg}");
    assert!(msg.contains("/tmp/build/out.o"), "{msg}");
    assert!(msg.contains("--window-pages=4"), "{msg}");
    assert!(msg.contains("pool="), "{msg}");
    assert!(msg.contains("--window-pages 2 --temp-dir /tmp"), "{msg}");

    let n2 = cap_common::window::error::Error::Pool.format_context(b"alloc", b"", 2, &mut buf);
    let msg2 = std::str::from_utf8(&buf[..n2]).unwrap();
    assert!(msg2.contains("page pool exhausted"), "{msg2}");
}
