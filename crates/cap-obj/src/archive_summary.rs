// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::path::dirname;
use cap_common::text::path_buf::PathBuf;
use cap_common::window::input::Input;
use cap_common_elf::archive::Archive;
use cap_common_elf::error::Error;
use cap_common_elf::member::Member;

use crate::elf_summary::ElfSummary;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ArchiveSummary {
    pub cap_lisp_members: u64,
    pub members: u64,
    pub symbols: u64,
    pub thin: bool,
}

impl ArchiveSummary {
    pub fn new(thin: bool, symbols: u64, members: u64) -> ArchiveSummary {
        ArchiveSummary {
            cap_lisp_members: 0,
            members,
            symbols,
            thin,
        }
    }

    pub fn probe_member(
        system: &mut System,
        input: &mut Input,
        archive_path: &[u8],
        thin: bool,
        member: &Member,
    ) -> (bool, Option<u64>) {
        if thin {
            let mname = member.name();
            let base_dir = dirname(archive_path);
            let mut resolved = PathBuf::new();
            let ok = if (!mname.is_empty() && mname[0] == b'/')
                || base_dir.is_empty()
                || base_dir == b"."
            {
                resolved.set(mname)
            } else {
                resolved.set(base_dir) && resolved.join(mname)
            };
            if ok && let Some(found) = ElfSummary::probe_file_cap_lisp(system, resolved.as_slice())
            {
                return (true, found);
            }
            return (false, None);
        }
        match ElfSummary::probe_cap_lisp(system, input, member.data) {
            Some(found) => (true, found),
            None => (false, None),
        }
    }

    pub fn validate(
        system: &mut System,
        input: &mut Input,
    ) -> Result<(Archive, ArchiveSummary), Error> {
        let archive = Archive::read(system, input)?;
        let mut offset = archive.first;
        let mut members = 0u64;
        loop {
            match archive.member(system, input, offset)? {
                None => break,
                Some(m) => {
                    if !m.special() {
                        members += 1;
                    }
                    if m.next <= offset {
                        return Err(Error::Archive);
                    }
                    offset = m.next;
                }
            }
        }
        let summary = ArchiveSummary::new(archive.thin, archive.symbols, members);
        Ok((archive, summary))
    }
}
