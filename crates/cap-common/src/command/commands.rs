// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::file::File;
use crate::system::system::System;

use super::words::{BYTES, Words};

pub const COMMANDS: usize = 64;
pub const PATH: usize = 4096;

const PIPE_STAGES: usize = 8;

pub struct Commands {
    pub words: Words,
    starts: [usize; COMMANDS],
    count: usize,
    full: bool,
    pub runner: &'static [u8],
}

impl Commands {
    pub fn add(&mut self, program: &[u8]) {
        if self.count == COMMANDS {
            self.full = true;
            return;
        }
        self.starts[self.count] = self.words.count();
        self.count += 1;
        self.arg(program);
    }

    pub fn arg(&mut self, word: &[u8]) {
        if !self.words.add(word) {
            self.full = true;
        }
    }

    pub fn arg_joined(&mut self, parts: &[&[u8]]) {
        if !self.words.add_joined(parts) {
            self.full = true;
        }
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn full(&self) -> bool {
        self.full
    }

    pub fn new() -> Commands {
        Commands {
            words: Words::new(),
            starts: [0; COMMANDS],
            count: 0,
            full: false,
            runner: b"cap-compat",
        }
    }

    pub fn range(&self, k: usize) -> (usize, usize) {
        (self.starts[k], self.end(k))
    }

    pub fn run(&self, system: &mut System, directory: &[u8]) -> i32 {
        let mut k = 0;
        while k < self.count {
            let status = self.run_one(system, directory, k);
            if status != 0 {
                return status;
            }
            k += 1;
        }
        0
    }

    pub fn run_one(&self, system: &mut System, directory: &[u8], k: usize) -> i32 {
        let start = self.starts[k];
        let end = self.end(k);
        let mut path = [0u8; PATH];
        let program = self.words.get(start);
        let n = directory.len() + 1 + program.len();
        if n > PATH {
            return 1;
        }
        path[..directory.len()].copy_from_slice(directory);
        path[directory.len()] = b'/';
        path[directory.len() + 1..n].copy_from_slice(program);
        let mut arguments: [&[u8]; 4096] = [b""; 4096];
        let mut a = 0;
        let mut i = start + 1;
        while i < end && a < arguments.len() {
            arguments[a] = self.words.get(i);
            a += 1;
            i += 1;
        }
        match system.spawn(&path[..n], &arguments[..a]) {
            Ok(status) => status,
            Err(_) => {
                let _ = system.write(File::ERROR, self.runner);
                let _ = system.write(File::ERROR, b": cannot run ");
                let _ = system.write(File::ERROR, &path[..n]);
                let _ = system.write(File::ERROR, b"\n");
                1
            }
        }
    }

    pub fn run_pipeline(&self, system: &mut System, directory: &[u8]) -> i32 {
        if self.count == 0 {
            return 0;
        }
        if self.count == 1 {
            return self.run_one(system, directory, 0);
        }
        if self.count > PIPE_STAGES {
            let _ = system.write(File::ERROR, self.runner);
            let _ = system.write(File::ERROR, b": too many pipeline stages\n");
            return 1;
        }
        let mut paths = [0u8; PIPE_STAGES * PATH];
        let mut path_ranges = [(0usize, 0usize); PIPE_STAGES];
        let mut path_pos = 0usize;
        let mut arguments: [&[u8]; 4096] = [b""; 4096];
        let mut ends = [0usize; PIPE_STAGES];
        let mut arg_pos = 0usize;
        let mut k = 0;
        while k < self.count {
            let start = self.starts[k];
            let end = self.end(k);
            let program = self.words.get(start);
            let n = directory.len() + 1 + program.len();
            if n > PATH || path_pos + n > paths.len() {
                return 1;
            }
            paths[path_pos..path_pos + directory.len()].copy_from_slice(directory);
            paths[path_pos + directory.len()] = b'/';
            paths[path_pos + directory.len() + 1..path_pos + n].copy_from_slice(program);
            path_ranges[k] = (path_pos, path_pos + n);
            path_pos += n;
            let mut i = start + 1;
            while i < end && arg_pos < arguments.len() {
                arguments[arg_pos] = self.words.get(i);
                arg_pos += 1;
                i += 1;
            }
            ends[k] = arg_pos;
            k += 1;
        }
        let mut programs: [&[u8]; PIPE_STAGES] = [b""; PIPE_STAGES];
        k = 0;
        while k < self.count {
            let (p0, p1) = path_ranges[k];
            programs[k] = &paths[p0..p1];
            k += 1;
        }
        match system.spawn_pipeline(
            &programs[..self.count],
            &arguments[..arg_pos],
            &ends[..self.count],
        ) {
            Ok(status) => status,
            Err(_) => {
                let _ = system.write(File::ERROR, self.runner);
                let _ = system.write(File::ERROR, b": cannot run pipeline\n");
                1
            }
        }
    }

    pub fn write(&self, system: &mut System) {
        let mut k = 0;
        while k < self.count {
            let mut i = self.starts[k];
            let end = self.end(k);
            while i < end {
                if i > self.starts[k] {
                    let _ = system.write(File::OUTPUT, b" ");
                }
                write_word(system, self.words.get(i));
                i += 1;
            }
            let _ = system.write(File::OUTPUT, b"\n");
            k += 1;
        }
    }

    fn end(&self, k: usize) -> usize {
        if k + 1 < self.count {
            self.starts[k + 1]
        } else {
            self.words.count()
        }
    }
}

pub fn quote(word: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut plain = !word.is_empty();
    let mut i = 0;
    while i < word.len() {
        let c = word[i];
        if c <= b' ' || c == b'\'' || c == b'"' || c == b'\\' || c == b'$' || c == b'`' {
            plain = false;
        }
        i += 1;
    }
    if plain {
        if word.len() > out.len() {
            return None;
        }
        out[..word.len()].copy_from_slice(word);
        return Some(word.len());
    }
    let mut n = 0;
    if n == out.len() {
        return None;
    }
    out[n] = b'\'';
    n += 1;
    i = 0;
    while i < word.len() {
        let part: &[u8] = if word[i] == b'\'' {
            b"'\\''"
        } else {
            &word[i..i + 1]
        };
        if n + part.len() > out.len() {
            return None;
        }
        out[n..n + part.len()].copy_from_slice(part);
        n += part.len();
        i += 1;
    }
    if n == out.len() {
        return None;
    }
    out[n] = b'\'';
    Some(n + 1)
}

fn write_word(system: &mut System, word: &[u8]) {
    let mut out = [0u8; 4 * BYTES + 2];
    match quote(word, &mut out) {
        Some(n) => {
            let _ = system.write(File::OUTPUT, &out[..n]);
        }
        None => {
            let _ = system.write(File::OUTPUT, word);
        }
    }
}
