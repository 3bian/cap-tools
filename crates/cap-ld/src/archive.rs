// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_elf::archive::Archive as ArFile;
use cap_common_elf::member::Member;

use crate::linker::{Linker, NAME, Stop};

pub struct Archive {
    pub file: u32,
    pub index: ArFile,
}

impl Archive {
    pub fn read(linker: &mut Linker, file: u32) -> Result<Archive, Stop> {
        linker.open_file(file)?;
        let result = match linker.input.as_mut() {
            Some(input) => ArFile::read(&mut linker.system, input),
            None => return Err(linker.window()),
        };
        match result {
            Ok(index) => Ok(Archive { file, index }),
            Err(e) => {
                let mut path = [0u8; 1024];
                let n = linker.options.input(&mut linker.system, file, &mut path);
                Err(linker.failed(e, &path[..n]))
            }
        }
    }

    pub fn find(&self, linker: &mut Linker) -> Result<u32, Stop> {
        let mut pulled = 0;
        let mut at = self.index.strings;
        let mut i = 0;
        while i < self.index.symbols {
            let mut text = [0u8; NAME];
            linker.open_file(self.file)?;
            let result = match linker.input.as_mut() {
                Some(input) => self
                    .index
                    .symbol(&mut linker.system, input, i, at, &mut text),
                None => return Err(linker.window()),
            };
            let (n, header) = match result {
                Ok(r) => r,
                Err(e) => return Err(self.bad(linker, e)),
            };
            at += n as u64 + 1;
            i += 1;
            let wanted = match linker.symbols.find(&mut linker.system, &text[..n]) {
                Some(id) => linker.symbols.undefined(&mut linker.system, id),
                None => false,
            };
            if !wanted || self.loaded(linker, header)? {
                continue;
            }
            self.pull(linker, header)?;
            pulled += 1;
        }
        Ok(pulled)
    }

    pub fn load_all(&self, linker: &mut Linker) -> Result<(), Stop> {
        let mut at = self.index.first;
        loop {
            linker.open_file(self.file)?;
            let result = match linker.input.as_mut() {
                Some(input) => self.index.member(&mut linker.system, input, at),
                None => return Err(linker.window()),
            };
            let member = match result {
                Ok(Some(m)) => m,
                Ok(None) => return Ok(()),
                Err(e) => return Err(self.bad(linker, e)),
            };
            at = member.next;
            if member.special() || self.loaded(linker, member.header)? {
                continue;
            }
            self.pull(linker, member.header)?;
        }
    }

    fn pull(&self, linker: &mut Linker, header: u64) -> Result<(), Stop> {
        let member = self.member(linker, header)?;
        if !self.index.thin {
            linker.read_object(self.file, member.data, header, member.name())?;
            return Ok(());
        }
        let mut archive = [0u8; 1024];
        let an = linker
            .options
            .input(&mut linker.system, self.file, &mut archive);
        let mut path = [0u8; 2048];
        let name = member.name();
        let mut n = 0;
        if name.is_empty() || name[0] != b'/' {
            let mut end = 0;
            let mut i = 0;
            while i < an {
                if archive[i] == b'/' {
                    end = i + 1;
                }
                i += 1;
            }
            path[..end].copy_from_slice(&archive[..end]);
            n = end;
        }
        if n + name.len() > path.len() {
            return Err(self.bad(linker, cap_common_elf::error::Error::Limit));
        }
        path[n..n + name.len()].copy_from_slice(name);
        n += name.len();
        let file = match linker
            .options
            .add_input(&mut linker.system, &path[..n], false)
        {
            Some(f) => f,
            None => return Err(linker.window()),
        };
        let obj_idx = linker.read_object(file, 0, 0, b"")?;
        if obj_idx != crate::linker::NONE {
            let mut obj = linker.object(obj_idx)?;
            obj.archive_file = self.file;
            linker.set_object(obj_idx, &obj)?;
        }
        Ok(())
    }

    fn loaded(&self, linker: &mut Linker, header: u64) -> Result<bool, Stop> {
        let mut key = [0u8; 12];
        cap_common_elf::field::Field::set(&mut key, 0, 4, self.file as u64);
        cap_common_elf::field::Field::set(&mut key, 4, 8, header);
        let before = linker.members.length();
        let dir = linker.dir();
        if linker
            .members
            .add(&mut linker.system, &dir[..linker.directory_length], &key)
            .is_err()
        {
            return Err(linker.window());
        }
        Ok(linker.members.length() == before)
    }

    fn member(&self, linker: &mut Linker, header: u64) -> Result<Member, Stop> {
        linker.open_file(self.file)?;
        let result = match linker.input.as_mut() {
            Some(input) => self.index.member(&mut linker.system, input, header),
            None => return Err(linker.window()),
        };
        match result {
            Ok(Some(m)) => Ok(m),
            Ok(None) => Err(self.bad(linker, cap_common_elf::error::Error::Archive)),
            Err(e) => Err(self.bad(linker, e)),
        }
    }

    fn bad(&self, linker: &mut Linker, e: cap_common_elf::error::Error) -> Stop {
        let mut path = [0u8; 1024];
        let n = linker
            .options
            .input(&mut linker.system, self.file, &mut path);
        linker.failed(e, &path[..n])
    }
}

impl Linker {
    pub fn load(&mut self) -> Result<(), Stop> {
        let count = self.options.inputs.length() as u32;
        let mut file = 0;
        let mut stopped = false;
        while file < count {
            let mut magic = [0u8; 8];
            self.open_file(file)?;
            let got = match self.input.as_mut() {
                Some(input) => {
                    cap_common_elf::reader::Reader::copy(&mut self.system, input, 0, &mut magic)
                }
                None => return Err(self.window()),
            };
            let n = match got {
                Ok(n) => n,
                Err(e) => {
                    let mut path = [0u8; 1024];
                    let l = self.options.input(&mut self.system, file, &mut path);
                    return Err(self.failed(e, &path[..l]));
                }
            };
            if n == 8 && cap_common_elf::archive::is_archive(&magic) {
                let archive = Archive::read(self, file)?;
                if self.options.whole_archive(&mut self.system, file) {
                    archive.load_all(self)?;
                }
            } else if n >= 4 && magic[..4] == cap_common_elf::header::MAGIC {
                if self.read_object(file, 0, 0, b"").is_err() {
                    stopped = true;
                }
            } else {
                let mut path = [0u8; 1024];
                let l = self.options.input(&mut self.system, file, &mut path);
                return Err(self.error(
                    b"C006",
                    &[&path[..l], b": neither an ELF object nor an archive"],
                ));
            }
            file += 1;
        }
        if stopped {
            return Err(Stop);
        }
        loop {
            let mut pulled = 0;
            file = 0;
            while file < count {
                let mut magic = [0u8; 8];
                self.open_file(file)?;
                let got = match self.input.as_mut() {
                    Some(input) => {
                        cap_common_elf::reader::Reader::copy(&mut self.system, input, 0, &mut magic)
                    }
                    None => return Err(self.window()),
                };
                if let Ok(8) = got
                    && cap_common_elf::archive::is_archive(&magic)
                {
                    let archive = Archive::read(self, file)?;
                    pulled += archive.find(self)?;
                }
                file += 1;
            }
            if pulled == 0 {
                break;
            }
        }
        if self.objects.length() == 0 {
            return Err(self.error(b"C002", &[b"no object to link"]));
        }
        Ok(())
    }
}
