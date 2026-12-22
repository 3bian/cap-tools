// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;

use crate::words::Words;

pub const SIZE: usize = 65536;
pub const DEPTH: u32 = 8;

pub struct Response {
    text: [u8; SIZE],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Full,
    Deep,
}

impl Response {
    pub fn new() -> Response {
        Response { text: [0; SIZE] }
    }

    pub fn add(
        &mut self,
        system: &mut System,
        argument: &[u8],
        words: &mut Words,
    ) -> Result<(), Problem> {
        self.expand(system, argument, words, 0)
    }

    fn expand(
        &mut self,
        system: &mut System,
        argument: &[u8],
        words: &mut Words,
        depth: u32,
    ) -> Result<(), Problem> {
        if argument.len() < 2 || argument[0] != b'@' {
            return if words.add(argument) {
                Ok(())
            } else {
                Err(Problem::Full)
            };
        }
        if depth == DEPTH {
            return Err(Problem::Deep);
        }
        let n = match self.read(system, &argument[1..]) {
            Some(n) => n,
            None => {
                return if words.add(argument) {
                    Ok(())
                } else {
                    Err(Problem::Full)
                };
            }
        };
        if n > SIZE {
            return Err(Problem::Full);
        }
        let mut inner = Words::new();
        let mut word = [0u8; 4096];
        let mut length = 0;
        let mut have = false;
        let mut quote = 0u8;
        let mut i = 0;
        while i < n {
            let c = self.text[i];
            i += 1;
            if quote != 0 {
                if c == quote {
                    quote = 0;
                } else if c == b'\\' && quote == b'"' && i < n {
                    if length == word.len() {
                        return Err(Problem::Full);
                    }
                    word[length] = self.text[i];
                    length += 1;
                    i += 1;
                } else {
                    if length == word.len() {
                        return Err(Problem::Full);
                    }
                    word[length] = c;
                    length += 1;
                }
                continue;
            }
            if c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' || c == 0x0b || c == 0x0c {
                if have {
                    if !inner.add(&word[..length]) {
                        return Err(Problem::Full);
                    }
                    length = 0;
                    have = false;
                }
                continue;
            }
            have = true;
            if c == b'\'' || c == b'"' {
                quote = c;
                continue;
            }
            let b = if c == b'\\' && i < n {
                i += 1;
                self.text[i - 1]
            } else {
                c
            };
            if length == word.len() {
                return Err(Problem::Full);
            }
            word[length] = b;
            length += 1;
        }
        if have && !inner.add(&word[..length]) {
            return Err(Problem::Full);
        }
        let mut k = 0;
        while k < inner.count() {
            let w = inner.get(k);
            let mut copy = [0u8; 4096];
            copy[..w.len()].copy_from_slice(w);
            self.expand(system, &copy[..w.len()], words, depth + 1)?;
            k += 1;
        }
        Ok(())
    }

    pub fn read(&mut self, system: &mut System, path: &[u8]) -> Option<usize> {
        let file = system.open(path, Access::Read).ok()?;
        let mut n = 0;
        loop {
            if n == SIZE {
                let mut probe = [0u8; 1];
                let more = system.read(file, &mut probe).unwrap_or(0);
                system.close(file);
                return Some(if more > 0 { SIZE + 1 } else { SIZE });
            }
            match system.read(file, &mut self.text[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(_) => {
                    system.close(file);
                    return None;
                }
            }
        }
        system.close(file);
        Some(n)
    }

    pub fn text(&self, length: usize) -> &[u8] {
        &self.text[..length]
    }
}
