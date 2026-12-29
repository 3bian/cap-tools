// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::text::name_buf::NameBuf;
use cap_common::text::text_buf::TextBuf;
use cap_common::window::input::Input;
use cap_common_elf::header::Header;
use cap_common_elf::reader::Reader;

#[derive(Clone, Copy)]
pub struct ElfSummary {
    pub cap_lisp_size: Option<u64>,
    pub capability_sections: u64,
    pub header: Header,
    pub symbol_count: u64,
    pub target_note: NameBuf,
}

impl ElfSummary {
    pub fn format_flags(flags: u32, out: &mut [u8]) -> usize {
        let mut buf = TextBuf::new(out);
        let _ = buf.hex(b"0x", flags as u64);
        let mut desc_bytes = [0u8; 128];
        let mut desc = TextBuf::new(&mut desc_bytes);
        if flags & Header::RVC != 0 {
            append_flag(&mut desc, b"RVC");
        }
        if flags & Header::RVE != 0 {
            append_flag(&mut desc, b"RVE");
        }
        if flags & Header::CHERIABI != 0 {
            append_flag(&mut desc, b"CHERIABI");
        }
        if flags & Header::CAP_MODE != 0 {
            append_flag(&mut desc, b"CAP_MODE");
        }
        if flags & Header::CHERIOT != 0 {
            append_flag(&mut desc, b"CHERIOT");
        }
        if !desc.is_empty() && desc.len() + 3 <= buf.remaining() {
            let _ = buf.append(b" (");
            let _ = buf.append(desc.as_slice());
            let _ = buf.push(b')');
        }
        buf.len()
    }

    pub fn is_capability_section(name: &[u8]) -> bool {
        name == b".compartment_export_table"
            || name == b".compartment_imports"
            || name == b".cheri_sealed"
            || name == b"__cap_relocs"
            || name == b".cap_relocs"
    }

    pub fn machine_name(machine: u16) -> &'static [u8] {
        if machine == Header::RISCV {
            b"RISC-V (EM_RISCV)"
        } else {
            b"other"
        }
    }

    pub fn new(header: Header) -> ElfSummary {
        ElfSummary {
            cap_lisp_size: None,
            capability_sections: 0,
            header,
            symbol_count: 0,
            target_note: NameBuf::new(),
        }
    }

    pub fn probe_cap_lisp(system: &mut System, input: &mut Input, base: u64) -> Option<Option<u64>> {
        let reader = match Reader::new(system, input, base) {
            Ok(r) => r,
            Err(_) => return None,
        };
        match reader.find(system, input, b".cap.lisp") {
            Ok(Some(idx)) => match reader.section(system, input, idx) {
                Ok(sec) => Some(Some(sec.size)),
                Err(_) => Some(None),
            },
            _ => Some(None),
        }
    }

    pub fn probe_file_cap_lisp(system: &mut System, path: &[u8]) -> Option<Option<u64>> {
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return None,
        };
        let mut input = match Input::new(system, file, None, 2) {
            Ok(i) => i,
            Err(_) => {
                system.close(file);
                return None;
            }
        };
        let result = ElfSummary::probe_cap_lisp(system, &mut input, 0);
        input.finish();
        system.close(file);
        result
    }

    pub fn type_name(kind: u16) -> &'static [u8] {
        match kind {
            Header::RELOCATABLE => b"relocatable (ET_REL)",
            Header::EXECUTABLE => b"executable (ET_EXEC)",
            Header::SHARED => b"shared (ET_DYN)",
            4 => b"core (ET_CORE)",
            _ => b"unknown",
        }
    }
}

fn append_flag<'a>(buf: &mut TextBuf<'a>, name: &[u8]) {
    if !buf.is_empty() {
        let _ = buf.push(b' ');
    }
    let _ = buf.append(name);
}
