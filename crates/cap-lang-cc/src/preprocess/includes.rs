// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;
use crate::lex::lexer::Lexer;
use crate::lex::source::Source;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::names::Names;
use cap_common::window::input::Input;
use cap_common::window::store::Store;

pub const DEPTH: usize = 64;
pub const DIRECTORIES: usize = 32;
pub const PATH: usize = 1024;
pub const NOT_FOUND: usize = usize::MAX;

const NO_LEXER: Option<Lexer> = None;

pub struct Includes {
    pub lexers: [Option<Lexer>; DEPTH],
    pub found: [usize; DEPTH],
    pub conditions: [usize; DEPTH],
    pub files: [u32; DEPTH],
    pub depth: usize,
    pub keep_comments: bool,
    pub assembly: bool,
    directories: [[u8; 256]; DIRECTORIES],
    lengths: [usize; DIRECTORIES],
    pub count: usize,
    once: Store,
    directory: [u8; PATH],
    directory_length: usize,
}

impl Includes {
    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<Includes, Error> {
        let once = match Store::new(system, directory, 1, pages) {
            Ok(s) => s,
            Err(e) => return Err(Error::window(e)),
        };
        let mut dir = [0u8; PATH];
        let dir_len = if directory.len() <= PATH {
            directory.len()
        } else {
            0
        };
        dir[..dir_len].copy_from_slice(&directory[..dir_len]);
        Ok(Includes {
            lexers: [NO_LEXER; DEPTH],
            found: [NOT_FOUND; DEPTH],
            conditions: [0; DEPTH],
            files: [0; DEPTH],
            depth: 0,
            keep_comments: false,
            assembly: false,
            directories: [[0; 256]; DIRECTORIES],
            lengths: [0; DIRECTORIES],
            count: 0,
            once,
            directory: dir,
            directory_length: dir_len,
        })
    }

    pub fn directory(&mut self, path: &[u8]) -> bool {
        if self.count == DIRECTORIES || path.len() >= 256 {
            return false;
        }
        self.directories[self.count][..path.len()].copy_from_slice(path);
        self.lengths[self.count] = path.len();
        self.count += 1;
        true
    }

    pub fn take_comments(&mut self, out: &mut [u8]) -> usize {
        let mut n = 0;
        let mut d = 0;
        while d < self.depth {
            if let Some(l) = &mut self.lexers[d] {
                let k = l.kept_length.min(out.len() - n);
                out[n..n + k].copy_from_slice(&l.kept[..k]);
                n += k;
                l.kept_length = 0;
            }
            d += 1;
        }
        n
    }

    pub fn top(&mut self) -> Option<&mut Lexer> {
        if self.depth == 0 {
            return None;
        }
        match &mut self.lexers[self.depth - 1] {
            Some(l) => Some(l),
            None => None,
        }
    }

    pub fn enter(
        &mut self,
        system: &mut System,
        path: &[u8],
        file: u32,
        found: usize,
        conditions: usize,
        pages: u32,
    ) -> Result<bool, Error> {
        let handle = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Ok(false),
        };
        self.enter_file(system, handle, file, found, conditions, pages)
    }

    pub fn enter_file(
        &mut self,
        system: &mut System,
        handle: cap_common::system::file::File,
        file: u32,
        found: usize,
        conditions: usize,
        pages: u32,
    ) -> Result<bool, Error> {
        if self.depth == DEPTH {
            return Err(Error::new(b"X007", &[b"#include nested too deeply"]));
        }
        let handle = if self.assembly {
            handle
        } else {
            self.translate_trigraphs(system, handle)?
        };
        let input = match Input::new(system, handle, None, pages) {
            Ok(i) => i,
            Err(e) => return Err(Error::window(e)),
        };
        let mut lexer = Lexer::new(Source::new(Some(input), file));
        lexer.keep = self.keep_comments;
        lexer.assembly = self.assembly;
        self.lexers[self.depth] = Some(lexer);
        self.found[self.depth] = found;
        self.conditions[self.depth] = conditions;
        self.files[self.depth] = file;
        self.depth += 1;
        Ok(true)
    }

    fn translate_trigraphs(
        &self,
        system: &mut System,
        handle: cap_common::system::file::File,
    ) -> Result<cap_common::system::file::File, Error> {
        let seekable = system.seek(handle, 0).is_ok();
        let mut buf = [0u8; 4096];
        if seekable {
            let mut found = false;
            let mut qcount: u8 = 0;
            loop {
                let n = match system.read(handle, &mut buf) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) => {
                        return Err(Error::window(cap_common::window::error::Error::System(e)));
                    }
                };
                let mut i = 0;
                while i < n {
                    let b = buf[i];
                    if qcount == 2 && trigraph(b).is_some() {
                        found = true;
                        break;
                    } else if b == b'?' {
                        if qcount < 2 {
                            qcount += 1;
                        }
                    } else {
                        qcount = 0;
                    }
                    i += 1;
                }
                if found {
                    break;
                }
            }
            if let Err(e) = system.seek(handle, 0) {
                return Err(Error::window(cap_common::window::error::Error::System(e)));
            }
            if !found {
                return Ok(handle);
            }
        }
        let tmp = match system.open(&self.directory[..self.directory_length], Access::Temporary) {
            Ok(f) => f,
            Err(e) => return Err(Error::window(cap_common::window::error::Error::System(e))),
        };
        let mut out = [0u8; 4096];
        let mut out_len = 0;
        let mut qcount: u8 = 0;
        loop {
            let n = match system.read(handle, &mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) => {
                    system.close(tmp);
                    return Err(Error::window(cap_common::window::error::Error::System(e)));
                }
            };
            let mut i = 0;
            while i < n {
                if out_len + 3 > out.len() {
                    if let Err(e) = system.write(tmp, &out[..out_len]) {
                        system.close(tmp);
                        return Err(Error::window(cap_common::window::error::Error::System(e)));
                    }
                    out_len = 0;
                }
                let b = buf[i];
                if qcount == 2 {
                    if let Some(r) = trigraph(b) {
                        out[out_len] = r;
                        out_len += 1;
                        qcount = 0;
                    } else if b == b'?' {
                        out[out_len] = b'?';
                        out_len += 1;
                    } else {
                        out[out_len] = b'?';
                        out[out_len + 1] = b'?';
                        out[out_len + 2] = b;
                        out_len += 3;
                        qcount = 0;
                    }
                } else if b == b'?' {
                    qcount += 1;
                } else {
                    if qcount == 1 {
                        out[out_len] = b'?';
                        out_len += 1;
                        qcount = 0;
                    }
                    out[out_len] = b;
                    out_len += 1;
                }
                i += 1;
            }
        }
        while qcount > 0 {
            if out_len + 1 > out.len() {
                if let Err(e) = system.write(tmp, &out[..out_len]) {
                    system.close(tmp);
                    return Err(Error::window(cap_common::window::error::Error::System(e)));
                }
                out_len = 0;
            }
            out[out_len] = b'?';
            out_len += 1;
            qcount -= 1;
        }
        if out_len > 0
            && let Err(e) = system.write(tmp, &out[..out_len])
        {
            system.close(tmp);
            return Err(Error::window(cap_common::window::error::Error::System(e)));
        }
        if handle.index > 2 {
            system.close(handle);
        }
        if let Err(e) = system.seek(tmp, 0) {
            system.close(tmp);
            return Err(Error::window(cap_common::window::error::Error::System(e)));
        }
        Ok(tmp)
    }

    pub fn leave(&mut self, system: &mut System) {
        if self.depth == 0 {
            return;
        }
        self.depth -= 1;
        if let Some(lexer) = &mut self.lexers[self.depth] {
            lexer.source.finish();
            if let Some(input) = &lexer.source.input {
                let handle = input.source();
                if handle.index > 2 {
                    system.close(handle);
                }
            }
        }
        self.lexers[self.depth] = None;
    }

    pub fn is_once(&mut self, system: &mut System, file: u32) -> Result<bool, Error> {
        if (file as u64) >= self.once.length() {
            return Ok(false);
        }
        let mut b = [0u8; 1];
        match self.once.get(system, file as u64, &mut b) {
            Ok(()) => Ok(b[0] == 1),
            Err(e) => Err(Error::window(e)),
        }
    }

    pub fn set_once(&mut self, system: &mut System, file: u32) -> Result<(), Error> {
        while self.once.length() <= file as u64 {
            if let Err(e) = self.once.add(system, &[0]) {
                return Err(Error::window(e));
            }
        }
        match self.once.set(system, file as u64, &[1]) {
            Ok(()) => Ok(()),
            Err(e) => Err(Error::window(e)),
        }
    }

    pub fn find(
        &mut self,
        system: &mut System,
        names: &mut Names,
        name: &[u8],
        quoted: bool,
        from: usize,
        out: &mut [u8; PATH],
    ) -> Result<Option<(usize, usize)>, Error> {
        if name.is_empty() {
            return Ok(None);
        }
        if name[0] == b'/' {
            if name.len() < PATH && Includes::exists(system, name) {
                out[..name.len()].copy_from_slice(name);
                return Ok(Some((name.len(), NOT_FOUND)));
            }
            return Ok(None);
        }
        if quoted && from == 0 && self.depth > 0 {
            let file = self.files[self.depth - 1];
            let mut here = [0u8; PATH];
            let n = if file > 0 {
                match names.get(
                    system,
                    cap_common::text::name::Name { index: file - 1 },
                    &mut here,
                ) {
                    Ok(n) => n,
                    Err(e) => return Err(Error::window(e)),
                }
            } else {
                0
            };
            let mut slash = n;
            while slash > 0 && here[slash - 1] != b'/' {
                slash -= 1;
            }
            if slash + name.len() < PATH {
                out[..slash].copy_from_slice(&here[..slash]);
                out[slash..slash + name.len()].copy_from_slice(name);
                if Includes::exists(system, &out[..slash + name.len()]) {
                    return Ok(Some((slash + name.len(), NOT_FOUND)));
                }
            }
        }
        let mut i = from;
        while i < self.count {
            let d = self.lengths[i];
            if d + 1 + name.len() < PATH {
                out[..d].copy_from_slice(&self.directories[i][..d]);
                let mut n = d;
                if n > 0 && out[n - 1] != b'/' {
                    out[n] = b'/';
                    n += 1;
                }
                out[n..n + name.len()].copy_from_slice(name);
                n += name.len();
                if Includes::exists(system, &out[..n]) {
                    return Ok(Some((n, i)));
                }
            }
            i += 1;
        }
        Ok(None)
    }

    fn exists(system: &mut System, path: &[u8]) -> bool {
        match system.open(path, Access::Read) {
            Ok(f) => {
                let mut b = [0u8; 1];
                let ok = system.read(f, &mut b).is_ok();
                system.close(f);
                ok
            }
            Err(_) => false,
        }
    }

    pub fn finish(&mut self, system: &mut System) {
        while self.depth > 0 {
            self.leave(system);
        }
        self.once.finish(system);
    }
}

fn trigraph(b: u8) -> Option<u8> {
    match b {
        b'=' => Some(b'#'),
        b'/' => Some(b'\\'),
        b'\'' => Some(b'^'),
        b'(' => Some(b'['),
        b')' => Some(b']'),
        b'!' => Some(b'|'),
        b'<' => Some(b'{'),
        b'>' => Some(b'}'),
        b'-' => Some(b'~'),
        _ => None,
    }
}
