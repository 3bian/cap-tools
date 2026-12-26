// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

pub struct TempDir {
    pub path: PathBuf,
}

impl TempDir {
    pub fn new(label: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("cap-taxonomy-{label}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    pub fn write(&self, rel: &str, content: &str) -> PathBuf {
        let full = self.path.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&full, content).unwrap();
        full
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

pub fn find_binary(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(deps_dir) = exe.parent()
    {
        let candidate = deps_dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        if let Some(profile_dir) = deps_dir.parent() {
            let candidate = profile_dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let root = workspace_root();
    for profile in ["debug", "release"] {
        let candidate = root.join("target").join(profile).join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn run_bin(name: &str, args: &[&str]) -> Option<(i32, String, String)> {
    let bin = find_binary(name)?;
    let out = Command::new(bin).args(args).output().ok()?;
    Some((
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

pub struct SeededRng {
    state: u64,
}

impl SeededRng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9e37_79b9_7f4a_7c15
            } else {
                seed
            },
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    pub fn next_range(&mut self, upper: u64) -> u64 {
        if upper == 0 {
            0
        } else {
            self.next_u64() % upper
        }
    }

    pub fn mutate_bytes(&mut self, input: &[u8]) -> Vec<u8> {
        let mut out = input.to_vec();
        if out.is_empty() {
            out.push((self.next_u64() & 0xff) as u8);
            return out;
        }
        let ops = 1 + (self.next_range(4) as usize);
        for _ in 0..ops {
            match self.next_range(3) {
                0 => {
                    let idx = self.next_range(out.len() as u64) as usize;
                    out[idx] ^= 1u8 << (self.next_range(8) as u8);
                }
                1 => {
                    let idx = self.next_range(out.len() as u64) as usize;
                    out[idx] = (self.next_u64() & 0xff) as u8;
                }
                _ => {
                    if out.len() > 1 {
                        let idx = self.next_range(out.len() as u64) as usize;
                        out.remove(idx);
                    }
                }
            }
        }
        out
    }
}

pub fn shrink_u64<F: Fn(u64) -> bool>(mut failing: u64, fails: F) -> u64 {
    if !fails(failing) {
        return failing;
    }
    let mut lo = 0u64;
    if fails(0) {
        return 0;
    }
    while lo + 1 < failing {
        let mid = lo + (failing - lo) / 2;
        if fails(mid) {
            failing = mid;
        } else {
            lo = mid;
        }
    }
    failing
}

pub fn median_us(samples: &mut [u128]) -> u128 {
    assert!(!samples.is_empty());
    samples.sort_unstable();
    samples[samples.len() / 2]
}
