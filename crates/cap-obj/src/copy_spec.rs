// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const MAX_NAMES: usize = 64;
const POOL: usize = 16384;

pub struct CopySpec {
    pub binary: bool,
    pub gap_fill: u8,
    keep_global: [(u16, u16); MAX_NAMES],
    keep_global_count: usize,
    only: [(u16, u16); MAX_NAMES],
    only_count: usize,
    pub pad_to: Option<u64>,
    pool: [u8; POOL],
    pool_used: usize,
    prefix_alloc_sections: Option<(u16, u16)>,
    prefix_symbols: Option<(u16, u16)>,
    remove: [(u16, u16); MAX_NAMES],
    remove_count: usize,
    pub strip_all: bool,
    pub strip_debug: bool,
}

impl CopySpec {
    pub fn add_keep_global(&mut self, pattern: &[u8]) -> bool {
        if self.keep_global_count == MAX_NAMES {
            return false;
        }
        let range = match self.store(pattern) {
            Some(r) => r,
            None => return false,
        };
        self.keep_global[self.keep_global_count] = range;
        self.keep_global_count += 1;
        true
    }

    pub fn add_only(&mut self, pattern: &[u8]) -> bool {
        if self.only_count == MAX_NAMES {
            return false;
        }
        let range = match self.store(pattern) {
            Some(r) => r,
            None => return false,
        };
        self.only[self.only_count] = range;
        self.only_count += 1;
        true
    }

    pub fn add_remove(&mut self, pattern: &[u8]) -> bool {
        if self.remove_count == MAX_NAMES {
            return false;
        }
        let range = match self.store(pattern) {
            Some(r) => r,
            None => return false,
        };
        self.remove[self.remove_count] = range;
        self.remove_count += 1;
        true
    }

    pub fn has_keep_global(&self) -> bool {
        self.keep_global_count > 0
    }

    pub fn has_only(&self) -> bool {
        self.only_count > 0
    }

    pub fn is_keep_global(&self, name: &[u8]) -> bool {
        self.listed(&self.keep_global[..self.keep_global_count], name)
    }

    pub fn is_only(&self, name: &[u8]) -> bool {
        self.listed(&self.only[..self.only_count], name)
    }

    pub fn is_removed(&self, name: &[u8]) -> bool {
        self.listed(&self.remove[..self.remove_count], name)
    }

    pub fn new() -> CopySpec {
        CopySpec {
            binary: false,
            gap_fill: 0,
            keep_global: [(0, 0); MAX_NAMES],
            keep_global_count: 0,
            only: [(0, 0); MAX_NAMES],
            only_count: 0,
            pad_to: None,
            pool: [0; POOL],
            pool_used: 0,
            prefix_alloc_sections: None,
            prefix_symbols: None,
            remove: [(0, 0); MAX_NAMES],
            remove_count: 0,
            strip_all: false,
            strip_debug: false,
        }
    }

    pub fn prefix_alloc_sections(&self) -> Option<&[u8]> {
        match self.prefix_alloc_sections {
            Some(r) => Some(self.get(r)),
            None => None,
        }
    }

    pub fn prefix_symbols(&self) -> Option<&[u8]> {
        match self.prefix_symbols {
            Some(r) => Some(self.get(r)),
            None => None,
        }
    }

    pub fn set_prefix_alloc_sections(&mut self, prefix: &[u8]) -> bool {
        match self.store(prefix) {
            Some(r) => {
                self.prefix_alloc_sections = Some(r);
                true
            }
            None => false,
        }
    }

    pub fn set_prefix_symbols(&mut self, prefix: &[u8]) -> bool {
        match self.store(prefix) {
            Some(r) => {
                self.prefix_symbols = Some(r);
                true
            }
            None => false,
        }
    }

    fn get(&self, range: (u16, u16)) -> &[u8] {
        &self.pool[range.0 as usize..range.1 as usize]
    }

    fn listed(&self, list: &[(u16, u16)], name: &[u8]) -> bool {
        let mut matched = false;
        let mut k = 0;
        while k < list.len() {
            let pat = self.get(list[k]);
            if let Some(rest) = pat.strip_prefix(b"!") {
                if matches_glob(rest, name) {
                    matched = false;
                }
            } else if matches_glob(pat, name) {
                matched = true;
            }
            k += 1;
        }
        matched
    }

    fn store(&mut self, text: &[u8]) -> Option<(u16, u16)> {
        if text.len() > POOL - self.pool_used {
            return None;
        }
        let start = self.pool_used;
        let end = start + text.len();
        self.pool[start..end].copy_from_slice(text);
        self.pool_used = end;
        Some((start as u16, end as u16))
    }
}

pub fn matches_glob(pattern: &[u8], name: &[u8]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == b'?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some((p, n));
            p += 1;
        } else if let Some((sp, sn)) = star {
            p = sp + 1;
            n = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }
    p == pattern.len()
}
