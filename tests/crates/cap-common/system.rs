// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;

use crate::child::spawn_child;
use crate::scratch_dir;

#[test]
fn temporary_file_round_trip_and_removal() {
    let dir = scratch_dir("system-temp");
    let mut system = System::new();
    let file = system
        .open(dir.to_str().unwrap().as_bytes(), Access::Temporary)
        .unwrap();
    system.write(file, b"hello, window").unwrap();
    system.seek(file, 7).unwrap();
    let mut buffer = [0u8; 32];
    let n = system.read(file, &mut buffer).unwrap();
    assert_eq!(&buffer[..n], b"window");
    let visible = if cfg!(unix) { 0 } else { 1 };
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), visible);
    system.close(file);
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        0,
        "temporary removed on close"
    );
}

#[test]
fn write_then_read_named_file() {
    let dir = scratch_dir("system-named");
    let path = dir.join("a.txt");
    let path = path.to_str().unwrap().as_bytes();
    let mut system = System::new();
    let file = system.open(path, Access::Write).unwrap();
    system.write(file, b"abc").unwrap();
    system.close(file);
    let file = system.open(path, Access::Read).unwrap();
    let mut buffer = [0u8; 8];
    assert_eq!(system.read(file, &mut buffer).unwrap(), 3);
    assert_eq!(system.read(file, &mut buffer).unwrap(), 0, "end of file");
    system.close(file);
    system.remove(path).unwrap();
    assert!(system.open(path, Access::Read).is_err());
}

#[test]
fn missing_file_gives_the_system_error_number() {
    let mut system = System::new();
    assert_eq!(
        system.open(b"/nonexistent/cap/file", Access::Read).err(),
        Some(2)
    );
}

#[test]
fn standard_streams_do_not_seek() {
    let mut system = System::new();
    assert!(system.seek(File::INPUT, 0).is_err());
    assert!(system.seek(File::OUTPUT, 0).is_err());
}

#[test]
fn arguments_and_clock() {
    let system = System::new();
    let mut buffer = [0u8; 4096];
    let n = system.arguments(0, &mut buffer).unwrap();
    assert!(n > 0, "argument 0 is the program");
    assert!(system.arguments(10_000, &mut buffer).is_none());
    let a = system.clock();
    let b = system.clock();
    assert!(b >= a);
}

#[test]
fn spawn_returns_child_exit_status() {
    let mut system = System::new();
    let exe = std::env::current_exe().unwrap();
    let exe = exe.to_str().unwrap().as_bytes();
    for status in [0, 3] {
        let code = status.to_string();
        let args: [&[u8]; 6] = [
            b"--exact",
            b"child::child",
            b"--test-threads=1",
            b"cap-child",
            b"exit",
            code.as_bytes(),
        ];
        assert_eq!(system.spawn(exe, &args).unwrap(), status);
    }
}

#[test]
fn spawn_child_helper_reports_status() {
    assert_eq!(spawn_child(&["exit", "3"], b"", 0).status, 3);
}

fn temporaries(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect()
}

#[test]
fn no_temporary_file_outlives_its_process() {
    for end in ["exit", "error", "return", "panic", "abort"] {
        let dir = scratch_dir(&format!("system-left-{end}"));
        let c = spawn_child(&["temporaries", dir.to_str().unwrap(), end], b"", 0);
        let want = match end {
            "error" => 1,
            "panic" => 101,
            "abort" => -1,
            _ => 0,
        };
        assert_eq!(
            c.status,
            want,
            "{end}: {}",
            String::from_utf8_lossy(&c.stderr)
        );
        assert_eq!(temporaries(&dir), Vec::<String>::new(), "{end}");
    }
}

#[test]
fn a_dropped_system_removes_its_temporary_files() {
    let dir = scratch_dir("system-drop");
    let path = dir.to_str().unwrap().as_bytes();
    let mut keeper = System::new();
    let kept = keeper.open(path, Access::Temporary).unwrap();
    {
        let mut system = System::new();
        let file = system.open(path, Access::Temporary).unwrap();
        system.write(file, b"open").unwrap();
        let codes = cap_common::report::codes::Codes::new(&mut system, path);
        assert!(codes.is_ok());
        if cfg!(unix) {
            assert_eq!(temporaries(&dir), Vec::<String>::new());
        }
    }
    if !cfg!(unix) {
        assert_eq!(
            temporaries(&dir).len(),
            1,
            "only the other System's is left"
        );
    }
    keeper.write(kept, b"still usable").unwrap();
    keeper.seek(kept, 6).unwrap();
    let mut buffer = [0u8; 16];
    let n = keeper.read(kept, &mut buffer).unwrap();
    assert_eq!(&buffer[..n], b"usable");
    keeper.close(kept);
    assert_eq!(temporaries(&dir), Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn symlink_creates_relative_link() {
    let dir = scratch_dir("system-symlink");
    let target = dir.join("real.txt");
    let link = dir.join("alias.txt");
    std::fs::write(&target, b"hello").unwrap();
    let mut system = System::new();
    system
        .symlink(b"real.txt", link.to_str().unwrap().as_bytes())
        .unwrap();
    assert_eq!(
        std::fs::read_link(&link).unwrap(),
        std::path::Path::new("real.txt")
    );
    assert_eq!(std::fs::read(&link).unwrap(), b"hello");
}

#[test]
fn scratch_stays_in_memory_below_threshold_and_spills_above_handle_limit() {
    use cap_common::system::system::SCRATCH_HANDLE_LIMIT;
    let dir = scratch_dir("system-scratch-spill");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let mut system = System::new();

    // Missing or non-directory temp path still fails immediately on open.
    assert!(
        system
            .open(b"/nonexistent/cap/scratch-dir", Access::Temporary)
            .is_err()
    );
    let plain = dir.join("not-a-dir");
    std::fs::write(&plain, b"x").unwrap();
    assert!(
        system
            .open(plain.to_str().unwrap().as_bytes(), Access::Temporary)
            .is_err()
    );
    std::fs::remove_file(&plain).unwrap();

    // Below threshold: stays strictly in memory with zero temp files created.
    let file = system.open(dir_bytes, Access::Temporary).unwrap();
    assert!(system.is_in_memory(file));
    assert_eq!(system.scratch_bytes(), 0);
    let prefix: Vec<u8> = (0..SCRATCH_HANDLE_LIMIT)
        .map(|i| ((i * 31 + 7) & 0xff) as u8)
        .collect();
    system.write(file, &prefix).unwrap();
    assert!(system.is_in_memory(file));
    assert_eq!(system.scratch_bytes(), SCRATCH_HANDLE_LIMIT);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

    // Seek + overwrite inside threshold keeps handle in memory.
    system.seek(file, 100).unwrap();
    system.write(file, b"PATCH").unwrap();
    assert!(system.is_in_memory(file));
    assert_eq!(system.scratch_bytes(), SCRATCH_HANDLE_LIMIT);

    // Crossing per-handle limit spills transparently to temp dir without data loss.
    let tail: Vec<u8> = (0..4096).map(|i| ((i * 13 + 3) & 0xff) as u8).collect();
    system.seek(file, SCRATCH_HANDLE_LIMIT as u64).unwrap();
    system.write(file, &tail).unwrap();
    assert!(!system.is_in_memory(file));
    assert_eq!(system.scratch_bytes(), 0);

    let mut expected = prefix;
    expected[100..105].copy_from_slice(b"PATCH");
    expected.extend_from_slice(&tail);

    system.seek(file, 0).unwrap();
    let mut actual = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = system.read(file, &mut chunk).unwrap();
        if n == 0 {
            break;
        }
        actual.extend_from_slice(&chunk[..n]);
    }
    assert_eq!(actual, expected);
    system.close(file);
    assert_eq!(temporaries(&dir), Vec::<String>::new());
}

#[test]
fn scratch_respects_total_budget_and_reclaims_on_close() {
    use cap_common::system::system::{SCRATCH_HANDLE_LIMIT, SCRATCH_TOTAL_LIMIT};
    let dir = scratch_dir("system-scratch-total");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let mut system = System::new();

    let count = SCRATCH_TOTAL_LIMIT / SCRATCH_HANDLE_LIMIT;
    let payload = vec![0x5au8; SCRATCH_HANDLE_LIMIT];
    let mut handles = Vec::new();
    for _ in 0..count {
        let f = system.open(dir_bytes, Access::Temporary).unwrap();
        system.write(f, &payload).unwrap();
        assert!(system.is_in_memory(f));
        handles.push(f);
    }
    assert_eq!(system.scratch_bytes(), SCRATCH_TOTAL_LIMIT);

    // Next handle exceeding total budget spills to disk while earlier handles stay in memory.
    let spilled = system.open(dir_bytes, Access::Temporary).unwrap();
    system.write(spilled, b"overflow").unwrap();
    assert!(!system.is_in_memory(spilled));
    assert_eq!(system.scratch_bytes(), SCRATCH_TOTAL_LIMIT);

    // Closing one in-memory handle frees its budget for a new in-memory scratch handle.
    let closed = handles.pop().unwrap();
    system.close(closed);
    assert_eq!(
        system.scratch_bytes(),
        SCRATCH_TOTAL_LIMIT - SCRATCH_HANDLE_LIMIT
    );
    let fresh = system.open(dir_bytes, Access::Temporary).unwrap();
    system.write(fresh, b"reclaimed").unwrap();
    assert!(system.is_in_memory(fresh));

    // Verify spilled handle data is intact.
    system.seek(spilled, 0).unwrap();
    let mut buf = [0u8; 16];
    let n = system.read(spilled, &mut buf).unwrap();
    assert_eq!(&buf[..n], b"overflow");

    system.close(fresh);
    system.close(spilled);
    for f in handles {
        system.close(f);
    }
    assert_eq!(system.scratch_bytes(), 0);
    assert_eq!(temporaries(&dir), Vec::<String>::new());
}

#[test]
fn store_matches_bit_for_bit_across_memory_and_spilled_thresholds() {
    use cap_common::system::system::SCRATCH_HANDLE_LIMIT;
    use cap_common::window::store::Store;

    let dir = scratch_dir("system-scratch-store");
    let dir_bytes = dir.to_str().unwrap().as_bytes();
    let mut system = System::new();

    // Small store: stays completely in memory.
    let mut small = Store::new(&mut system, dir_bytes, 64, 2).ok().unwrap();
    for i in 0u64..128 {
        let mut rec = [0u8; 64];
        rec[..8].copy_from_slice(&i.to_le_bytes());
        rec[56..64].copy_from_slice(&(!i).to_le_bytes());
        small.add(&mut system, &rec).ok().unwrap();
    }
    assert!(system.scratch_bytes() <= SCRATCH_HANDLE_LIMIT);
    for i in 0u64..128 {
        let mut out = [0u8; 64];
        small.get(&mut system, i, &mut out).ok().unwrap();
        assert_eq!(&out[..8], &i.to_le_bytes());
        assert_eq!(&out[56..64], &(!i).to_le_bytes());
    }
    small.finish(&mut system);
    assert_eq!(system.scratch_bytes(), 0);

    // Large store (> SCRATCH_HANDLE_LIMIT): spills cleanly and matches exact records.
    let records = (SCRATCH_HANDLE_LIMIT / 64) as u64 + 512;
    let mut large = Store::new(&mut system, dir_bytes, 64, 2).ok().unwrap();
    for i in 0..records {
        let mut rec = [0u8; 64];
        rec[..8].copy_from_slice(&i.to_le_bytes());
        rec[56..64].copy_from_slice(&(i.wrapping_mul(0x9e37_79b9_7f4a_7c15)).to_le_bytes());
        large.add(&mut system, &rec).ok().unwrap();
    }
    assert_eq!(system.scratch_bytes(), 0, "large store spilled to temp-dir");
    for i in [0u64, 1, 255, records / 2, records - 1] {
        let mut out = [0u8; 64];
        large.get(&mut system, i, &mut out).ok().unwrap();
        assert_eq!(&out[..8], &i.to_le_bytes());
        assert_eq!(
            &out[56..64],
            &(i.wrapping_mul(0x9e37_79b9_7f4a_7c15)).to_le_bytes()
        );
    }
    large.finish(&mut system);
    assert_eq!(temporaries(&dir), Vec::<String>::new());
}
