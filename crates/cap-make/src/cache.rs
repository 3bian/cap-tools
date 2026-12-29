// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod key;

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::text::path::concat;
pub use key::Key;
use crate::driver::{Options, PATH, problem, report};
use crate::driver_build::status;

pub(super) const CHUNK: usize = 16384;
const INDEX_LIMIT: usize = 65536;
pub(super) const SCHEME: &[u8] = b"cap-cache-v1";

pub struct Cache {
    dir: [u8; PATH],
    dir_length: usize,
    tool_a: u64,
    tool_b: u64,
    pub active: bool,
}

impl Cache {
    fn entry_name(key: &Key, ext: &[u8], out: &mut [u8; 64]) -> usize {
        let mut hex = [0u8; 32];
        key.hex(&mut hex);
        let n = 32 + ext.len();
        if n > out.len() {
            return 0;
        }
        out[..32].copy_from_slice(&hex);
        out[32..n].copy_from_slice(ext);
        n
    }

    fn entry_path(&self, key: &Key, ext: &[u8], out: &mut [u8; PATH]) -> usize {
        let mut name = [0u8; 64];
        let nn = Cache::entry_name(key, ext, &mut name);
        if nn == 0 {
            return 0;
        }
        concat(&[&self.dir[..self.dir_length], b"/", &name[..nn]], out).unwrap_or(0)
    }

    pub fn fetch(&self, system: &mut System, key: &Key, ext: &[u8], dest: &[u8]) -> bool {
        if !self.active {
            return false;
        }
        let mut path = [0u8; PATH];
        let n = self.entry_path(key, ext, &mut path);
        n > 0 && copy_file(system, &path[..n], dest)
    }

    pub fn has(&self, system: &mut System, key: &Key, ext: &[u8]) -> bool {
        if !self.active {
            return false;
        }
        let mut path = [0u8; PATH];
        let n = self.entry_path(key, ext, &mut path);
        n > 0 && system.size(&path[..n]).is_ok()
    }

    pub fn inactive() -> Cache {
        Cache {
            dir: [0; PATH],
            dir_length: 0,
            tool_a: 0,
            tool_b: 0,
            active: false,
        }
    }

    pub fn key(&self, kind: &[u8]) -> Key {
        let mut k = Key::new(kind);
        k.add_u64(self.tool_a);
        k.add_u64(self.tool_b);
        k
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
                if ok {
                    self.record_index(system, key, ext);
                }
                ok
            }
            Err(_) => false,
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
                if !tk.add_file(system, b"cap-make", &prog[..n]) {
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

    fn record_index(&self, system: &mut System, key: &Key, ext: &[u8]) {
        let mut name = [0u8; 64];
        let nn = Cache::entry_name(key, ext, &mut name);
        if nn == 0 {
            return;
        }
        let mut ipath = [0u8; PATH];
        let ipn = match concat(&[&self.dir[..self.dir_length], b"/index"], &mut ipath) {
            Some(n) => n,
            None => return,
        };
        let mut buf = [0u8; INDEX_LIMIT];
        let mut len = 0usize;
        if let Ok(f) = system.open(&ipath[..ipn], Access::Read) {
            loop {
                if len == buf.len() {
                    break;
                }
                match system.read(f, &mut buf[len..]) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => len += n,
                }
            }
            system.close(f);
        }
        let entry = &name[..nn];
        let mut start = 0usize;
        while start < len {
            let mut end = start;
            while end < len && buf[end] != b'\n' {
                end += 1;
            }
            if &buf[start..end] == entry {
                return;
            }
            start = if end < len { end + 1 } else { end };
        }
        if len + nn + 1 > buf.len() {
            return;
        }
        buf[len..len + nn].copy_from_slice(entry);
        buf[len + nn] = b'\n';
        len += nn + 1;
        if let Ok(f) = system.open(&ipath[..ipn], Access::Write) {
            let _ = system.write(f, &buf[..len]);
            system.close(f);
        }
    }

    pub fn store(&self, system: &mut System, key: &Key, ext: &[u8], src: &[u8]) -> bool {
        if !self.active {
            return false;
        }
        let mut path = [0u8; PATH];
        let n = self.entry_path(key, ext, &mut path);
        if n > 0 && copy_file(system, src, &path[..n]) {
            self.record_index(system, key, ext);
            true
        } else {
            false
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

pub fn run_command(system: &mut System, o: &Options) -> i32 {
    if o.inputs.count() != 2 {
        report(
            system,
            &o.common,
            b"C002",
            b"cap cache takes ACTION (info|clear|prune) and DIR",
        );
        return 2;
    }
    let action = o.inputs.get(0);
    let dir = o.inputs.get(1);
    if action != b"info" && action != b"status" && action != b"clear" && action != b"prune" {
        problem(
            system,
            &o.common,
            b"C002",
            &[b"unknown cache action `", action, b"` (use info, clear, or prune)"],
        );
        return 2;
    }
    let mut ipath = [0u8; PATH];
    let ipn = match concat(&[dir, b"/index"], &mut ipath) {
        Some(n) => n,
        None => {
            report(system, &o.common, b"C002", b"cache path is too long");
            return 2;
        }
    };
    let mut buf = [0u8; INDEX_LIMIT];
    let mut len = 0usize;
    if let Ok(f) = system.open(&ipath[..ipn], Access::Read) {
        loop {
            if len == buf.len() {
                break;
            }
            match system.read(f, &mut buf[len..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => len += n,
            }
        }
        system.close(f);
    }
    let mut entries = 0u64;
    let mut bytes = 0u64;
    let mut removed = 0u64;
    let mut start = 0usize;
    while start < len {
        let mut end = start;
        while end < len && buf[end] != b'\n' {
            end += 1;
        }
        let line = &buf[start..end];
        start = if end < len { end + 1 } else { end };
        if line.is_empty() {
            continue;
        }
        let mut ep = [0u8; PATH];
        if let Some(en) = concat(&[dir, b"/", line], &mut ep)
            && let Ok(sz) = system.size(&ep[..en])
        {
            entries += 1;
            bytes += sz;
            if (action == b"clear" || action == b"prune") && system.remove(&ep[..en]).is_ok() {
                removed += 1;
            }
        }
    }
    if action == b"clear" || action == b"prune" {
        let _ = system.remove(&ipath[..ipn]);
        let mut nb = [0u8; 20];
        let nn = decimal(removed, &mut nb);
        status(
            system,
            o,
            b"Pruned",
            &[&nb[..nn], b" entries in ", dir],
        );
    } else {
        let mut nb = [0u8; 20];
        let nn = decimal(entries, &mut nb);
        let mut bb = [0u8; 20];
        let bn = decimal(bytes, &mut bb);
        let _ = system.write(File::OUTPUT, b"cache: ");
        let _ = system.write(File::OUTPUT, dir);
        let _ = system.write(File::OUTPUT, b" (");
        let _ = system.write(File::OUTPUT, &nb[..nn]);
        let _ = system.write(File::OUTPUT, b" entries, ");
        let _ = system.write(File::OUTPUT, &bb[..bn]);
        let _ = system.write(File::OUTPUT, b" bytes)\n");
    }
    0
}
