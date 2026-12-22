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
