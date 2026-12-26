// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::words::Words;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::hash::Hash;
use cap_common::text::path::concat;

use crate::options::PATH;

const SCHEME: &[u8] = b"cap-cache-v1";
const CHUNK: usize = 16384;

#[derive(Clone, Copy)]
pub struct Key {
    a: Hash,
    b: Hash,
}

impl Key {
    pub fn new(kind: &[u8]) -> Key {
        let mut a = Hash::new();
        let mut b = Hash::new();
        a.add(SCHEME);
        a.add(b"\0A\0");
        a.add(kind);
        a.add(b"\0");
        b.add(b"B\0");
        b.add(kind);
        b.add(b"\0");
        b.add(SCHEME);
        Key { a, b }
    }

    pub fn add_u64(&mut self, value: u64) {
        let bytes = value.to_le_bytes();
        self.a.add(&bytes);
        let rev = [
            bytes[7], bytes[6], bytes[5], bytes[4], bytes[3], bytes[2], bytes[1], bytes[0],
        ];
        self.b.add(&rev);
    }

    pub fn add_bytes(&mut self, tag: &[u8], bytes: &[u8]) {
        self.a.add(tag);
        self.a.add(b"=");
        self.add_u64(bytes.len() as u64);
        self.a.add(bytes);
        self.a.add(b"\0");
        self.b.add(bytes);
        self.b.add(b":");
        self.b.add(tag);
        self.b.add(b"\0");
    }

    pub fn add_words(&mut self, tag: &[u8], list: &Words) {
        self.add_bytes(tag, b"");
        self.add_u64(list.count() as u64);
        let mut i = 0;
        while i < list.count() {
            self.add_bytes(b"w", list.get(i));
            i += 1;
        }
    }

    pub fn add_file(&mut self, system: &mut System, tag: &[u8], path: &[u8]) -> bool {
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return false,
        };
        self.a.add(tag);
        self.a.add(b"@");
        self.b.add(tag);
        self.b.add(b"#");
        let mut buffer = [0u8; CHUNK];
        let mut total = 0u64;
        let mut ok = true;
        loop {
            match system.read(file, &mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    self.a.add(&buffer[..n]);
                    self.b.add(&buffer[..n]);
                    total += n as u64;
                }
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        system.close(file);
        self.add_u64(total);
        ok
    }

    pub fn hex(&self, out: &mut [u8; 32]) {
        put_hex(self.a.finish(), &mut out[..16]);
        put_hex(self.b.finish(), &mut out[16..]);
    }
}

fn put_hex(value: u64, out: &mut [u8]) {
    let digits = b"0123456789abcdef";
    let mut i = 0;
    while i < 16 {
        let shift = (15 - i) * 4;
        out[i] = digits[((value >> shift) & 0xf) as usize];
        i += 1;
    }
}

pub struct Cache {
    dir: [u8; PATH],
    dir_length: usize,
    tool_a: u64,
    tool_b: u64,
    pub active: bool,
}

impl Cache {
    pub fn inactive() -> Cache {
        Cache {
            dir: [0; PATH],
            dir_length: 0,
            tool_a: 0,
            tool_b: 0,
            active: false,
        }
    }

    pub fn open(system: &mut System, dir: &[u8]) -> Cache {
        if dir.is_empty() || dir.len() > PATH {
            return Cache::inactive();
        }
        let _ = system.make_directory(dir);
        let mut prog = [0u8; PATH];
        let mut tk = Key::new(b"tool");
        match system.program(&mut prog) {
            Some(n) if n <= PATH => {
                if !tk.add_file(system, b"cap", &prog[..n]) {
                    return Cache::inactive();
                }
            }
            _ => return Cache::inactive(),
        }
        let mut c = Cache {
            dir: [0; PATH],
            dir_length: dir.len(),
            tool_a: tk.a.finish(),
            tool_b: tk.b.finish(),
            active: true,
        };
        c.dir[..dir.len()].copy_from_slice(dir);
        c
    }

    pub fn key(&self, kind: &[u8]) -> Key {
        let mut k = Key::new(kind);
        k.add_u64(self.tool_a);
        k.add_u64(self.tool_b);
        k
    }

    fn entry_path(&self, key: &Key, ext: &[u8], out: &mut [u8; PATH]) -> usize {
        let mut hex = [0u8; 32];
        key.hex(&mut hex);
        concat(&[&self.dir[..self.dir_length], b"/", &hex, ext], out).unwrap_or(0)
    }

    pub fn has(&self, system: &mut System, key: &Key, ext: &[u8]) -> bool {
        if !self.active {
            return false;
        }
        let mut path = [0u8; PATH];
        let n = self.entry_path(key, ext, &mut path);
        n > 0 && system.size(&path[..n]).is_ok()
    }

    pub fn fetch(&self, system: &mut System, key: &Key, ext: &[u8], dest: &[u8]) -> bool {
        if !self.active {
            return false;
        }
        let mut path = [0u8; PATH];
        let n = self.entry_path(key, ext, &mut path);
        n > 0 && copy_file(system, &path[..n], dest)
    }

    pub fn store(&self, system: &mut System, key: &Key, ext: &[u8], src: &[u8]) -> bool {
        if !self.active {
            return false;
        }
        let mut path = [0u8; PATH];
        let n = self.entry_path(key, ext, &mut path);
        n > 0 && copy_file(system, src, &path[..n])
    }

    pub fn mark(&self, system: &mut System, key: &Key, ext: &[u8]) -> bool {
        if !self.active {
            return false;
        }
        let mut path = [0u8; PATH];
        let n = self.entry_path(key, ext, &mut path);
        if n == 0 {
            return false;
        }
        match system.open(&path[..n], Access::Write) {
            Ok(f) => {
                let ok = system.write(f, b"ok\n").is_ok();
                system.close(f);
                ok
            }
            Err(_) => false,
        }
    }
}

pub fn copy_file(system: &mut System, from: &[u8], to: &[u8]) -> bool {
    let input = match system.open(from, Access::Read) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let output = match system.open(to, Access::Write) {
        Ok(f) => f,
        Err(_) => {
            system.close(input);
            return false;
        }
    };
    let mut buffer = [0u8; CHUNK];
    let mut ok = true;
    loop {
        match system.read(input, &mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                if system.write(output, &buffer[..n]).is_err() {
                    ok = false;
                    break;
                }
            }
            Err(_) => {
                ok = false;
                break;
            }
        }
    }
    system.close(input);
    system.close(output);
    ok
}

pub fn file_contains(system: &mut System, path: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > 64 {
        return false;
    }
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return true,
    };
    let mut buf = [0u8; CHUNK + 64];
    let mut carry = 0usize;
    let mut found = false;
    loop {
        match system.read(file, &mut buf[carry..carry + CHUNK]) {
            Ok(0) => break,
            Ok(n) => {
                let total = carry + n;
                if total >= needle.len() {
                    let mut i = 0;
                    while i + needle.len() <= total {
                        if &buf[i..i + needle.len()] == needle {
                            found = true;
                            break;
                        }
                        i += 1;
                    }
                }
                if found {
                    break;
                }
                let keep = if total >= needle.len() - 1 {
                    needle.len() - 1
                } else {
                    total
                };
                if keep > 0 {
                    let start = total - keep;
                    let mut j = 0;
                    while j < keep {
                        buf[j] = buf[start + j];
                        j += 1;
                    }
                }
                carry = keep;
            }
            Err(_) => {
                found = true;
                break;
            }
        }
    }
    system.close(file);
    found
}
