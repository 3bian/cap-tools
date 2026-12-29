// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::target::capabilities::Format;
use cap_common::target::target::Target;

use crate::error::Error;
use crate::field::Field;
use crate::section::Section;
use crate::segment::Segment;

pub const MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];

const ENTRY: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub bits: u32,
    pub entry: u64,
    pub flags: u32,
    pub kind: u16,
    pub machine: u16,
    pub names: u32,
    pub osabi: u8,
    pub section_count: u32,
    pub sections: u64,
    pub segment_count: u32,
    pub segments: u64,
}

impl Header {
    pub const CAP_MODE: u32 = 0x0002_0000;
    pub const CHERIABI: u32 = 0x0001_0000;
    pub const CHERIOT: u32 = 0x0004_0000;
    pub const EXECUTABLE: u16 = 2;
    pub const EXTENDED: u32 = 0xff00;
    pub const FLOAT_DOUBLE: u32 = 0x4;
    pub const FLOAT_QUAD: u32 = 0x6;
    pub const FLOAT_SINGLE: u32 = 0x2;
    pub const PN_XNUM: u32 = 0xffff;
    pub const RELOCATABLE: u16 = 1;
    pub const RISCV: u16 = 243;
    pub const RVC: u32 = 0x1;
    pub const RVE: u32 = 0x8;
    pub const SHARED: u16 = 3;
    pub const TSO: u32 = 0x10;
    pub const XINDEX: u32 = 0xffff;

    pub fn new(bits: u32, kind: u16) -> Header {
        Header {
            bits,
            entry: 0,
            flags: 0,
            kind,
            machine: Header::RISCV,
            names: 0,
            osabi: 0,
            section_count: 0,
            sections: 0,
            segment_count: 0,
            segments: 0,
        }
    }

    pub fn read(bytes: &[u8]) -> Result<Header, Error> {
        if bytes.len() < 52 || bytes[0..4] != MAGIC {
            return Err(Error::Format);
        }
        let bits = match bytes[4] {
            1 => 32,
            2 => 64,
            _ => return Err(Error::Format),
        };
        if bytes[5] != 1 || bytes[6] != 1 || Field::get(bytes, 20, 4) != 1 {
            return Err(Error::Format);
        }
        if bytes.len() < Header::size(bits) {
            return Err(Error::Truncated);
        }
        let w = if bits == 64 { 8 } else { 4 };
        let tail = ENTRY + 3 * w + 4;
        let segment_count = Field::get(bytes, tail + 4, 2) as u32;
        let section_count = Field::get(bytes, tail + 8, 2) as u32;
        if segment_count != 0 && Field::get(bytes, tail + 2, 2) as usize != Segment::size(bits) {
            return Err(Error::Format);
        }
        if section_count != 0 && Field::get(bytes, tail + 6, 2) as usize != Section::size(bits) {
            return Err(Error::Format);
        }
        Ok(Header {
            bits,
            entry: Field::get(bytes, ENTRY, w),
            flags: Field::get(bytes, ENTRY + 3 * w, 4) as u32,
            kind: Field::get(bytes, 16, 2) as u16,
            machine: Field::get(bytes, 18, 2) as u16,
            names: Field::get(bytes, tail + 10, 2) as u32,
            osabi: bytes[7],
            section_count,
            sections: Field::get(bytes, ENTRY + 2 * w, w),
            segment_count,
            segments: Field::get(bytes, ENTRY + w, w),
        })
    }

    pub fn size(bits: u32) -> usize {
        if bits == 64 { 64 } else { 52 }
    }

    pub fn target_flags(target: &Target) -> u32 {
        let mut flags = 0;
        if target.isa.extensions.has(b"c") || target.isa.extensions.has(b"zca") {
            flags |= Header::RVC;
        }
        if let Some(abi) = target.abi {
            match abi.float() {
                Some(b"d") => flags |= Header::FLOAT_DOUBLE,
                Some(b"f") => flags |= Header::FLOAT_SINGLE,
                _ => {}
            }
        }
        if target.isa.embedded {
            flags |= Header::RVE;
        }
        if target.capabilities.hardware() && target.capabilities.purecap() {
            flags |= Header::CHERIABI | Header::CAP_MODE;
            if target.capabilities.format == Format::Cheriot {
                flags |= Header::CHERIOT;
            }
        }
        flags
    }

    pub fn write(&self, out: &mut [u8]) -> Result<usize, Error> {
        let size = Header::size(self.bits);
        if out.len() < size {
            return Err(Error::Limit);
        }
        let w = if self.bits == 64 { 8 } else { 4 };
        if !Field::fits(self.entry, w)
            || !Field::fits(self.segments, w)
            || !Field::fits(self.sections, w)
        {
            return Err(Error::Layout);
        }
        let mut i = 0;
        while i < size {
            out[i] = 0;
            i += 1;
        }
        out[0..4].copy_from_slice(&MAGIC);
        out[4] = if self.bits == 64 { 2 } else { 1 };
        out[5] = 1;
        out[6] = 1;
        out[7] = self.osabi;
        Field::set(out, 16, 2, self.kind as u64);
        Field::set(out, 18, 2, self.machine as u64);
        Field::set(out, 20, 4, 1);
        Field::set(out, ENTRY, w, self.entry);
        Field::set(out, ENTRY + w, w, self.segments);
        Field::set(out, ENTRY + 2 * w, w, self.sections);
        Field::set(out, ENTRY + 3 * w, 4, self.flags as u64);
        let tail = ENTRY + 3 * w + 4;
        Field::set(out, tail, 2, size as u64);
        let segment_count = if self.segment_count >= Header::PN_XNUM {
            Header::PN_XNUM
        } else {
            self.segment_count
        };
        let section_count = if self.section_count >= Header::EXTENDED {
            0
        } else {
            self.section_count
        };
        let names = if self.names >= Header::EXTENDED {
            Header::XINDEX
        } else {
            self.names
        };
        if segment_count != 0 {
            Field::set(out, tail + 2, 2, Segment::size(self.bits) as u64);
        }
        Field::set(out, tail + 4, 2, segment_count as u64);
        if self.section_count != 0 {
            Field::set(out, tail + 6, 2, Section::size(self.bits) as u64);
        }
        Field::set(out, tail + 8, 2, section_count as u64);
        Field::set(out, tail + 10, 2, names as u64);
        Ok(size)
    }
}
