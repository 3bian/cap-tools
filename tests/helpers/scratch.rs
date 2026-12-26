// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(dead_code)]

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct ThreadScratch {
    paths: Vec<PathBuf>,
}

impl Drop for ThreadScratch {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        for path in self.paths.drain(..) {
            let parent = path.parent().map(std::path::Path::to_path_buf);
            let _ = fs::remove_dir_all(&path);
            if let Some(p) = parent {
                let _ = fs::remove_dir(&p);
            }
        }
    }
}

thread_local! {
    static SCRATCH: RefCell<ThreadScratch> = const {
        RefCell::new(ThreadScratch { paths: Vec::new() })
    };
}

/// Allocate a per-test scratch directory under `/tmp/cap-test-scratch/<suite>-<pid>/`.
///
/// Directories are automatically deleted when the owning test thread exits cleanly,
/// while panicking/aborting tests preserve their scratch directories for debugging.
pub fn managed(suite: &str, label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir()
        .join("cap-test-scratch")
        .join(format!("{suite}-{}", std::process::id()));
    let dir = root.join(format!("{label}-{n}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    SCRATCH.with(|s| {
        s.borrow_mut().paths.push(dir.clone());
    });
    dir
}

/// Remove any empty per-process scratch root directories left under `/tmp/cap-test-scratch`.
pub fn prune_empty_roots() {
    let base = std::env::temp_dir().join("cap-test-scratch");
    let Ok(entries) = fs::read_dir(&base) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let _ = fs::remove_dir(&p);
        }
    }
}
