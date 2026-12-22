// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RelocationType {
    Add16,
    Add32,
    Add64,
    Add8,
    Align,
    Branch,
    Call,
    CallPlt,
    Copy,
    Got32Pcrel,
    GotHi20,
    Hi20,
    Irelative,
    Jal,
    JumpSlot,
    Lo12I,
    Lo12S,
    None,
    Other(u32),
    Pcrel32,
    PcrelHi20,
    PcrelLo12I,
    PcrelLo12S,
    Plt32,
    Relative,
    Relax,
    RvcBranch,
    RvcJump,
    Set16,
    Set32,
    Set6,
    Set8,
    SetUleb128,
    Sub16,
    Sub32,
    Sub6,
    Sub64,
    Sub8,
    SubUleb128,
    TlsDtpmod32,
    TlsDtpmod64,
    TlsDtprel32,
    TlsDtprel64,
    TlsGdHi20,
    TlsGotHi20,
    TlsTprel32,
    TlsTprel64,
    Tlsdesc,
    TlsdescAddLo12,
    TlsdescCall,
    TlsdescHi20,
    TlsdescLoadLo12,
    TprelAdd,
    TprelHi20,
    TprelLo12I,
    TprelLo12S,
    Vendor,
    Word32,
    Word64,
}

pub struct Number {}

impl Number {
    pub const NONE: u32 = 0;
    pub const WORD32: u32 = 1;
    pub const WORD64: u32 = 2;
    pub const RELATIVE: u32 = 3;
    pub const COPY: u32 = 4;
    pub const JUMP_SLOT: u32 = 5;
    pub const TLS_DTPMOD32: u32 = 6;
    pub const TLS_DTPMOD64: u32 = 7;
    pub const TLS_DTPREL32: u32 = 8;
    pub const TLS_DTPREL64: u32 = 9;
    pub const TLS_TPREL32: u32 = 10;
    pub const TLS_TPREL64: u32 = 11;
    pub const TLSDESC: u32 = 12;
    pub const BRANCH: u32 = 16;
    pub const JAL: u32 = 17;
    pub const CALL: u32 = 18;
    pub const CALL_PLT: u32 = 19;
    pub const GOT_HI20: u32 = 20;
    pub const TLS_GOT_HI20: u32 = 21;
    pub const TLS_GD_HI20: u32 = 22;
    pub const PCREL_HI20: u32 = 23;
    pub const PCREL_LO12_I: u32 = 24;
    pub const PCREL_LO12_S: u32 = 25;
    pub const HI20: u32 = 26;
    pub const LO12_I: u32 = 27;
    pub const LO12_S: u32 = 28;
    pub const TPREL_HI20: u32 = 29;
    pub const TPREL_LO12_I: u32 = 30;
    pub const TPREL_LO12_S: u32 = 31;
    pub const TPREL_ADD: u32 = 32;
    pub const ADD8: u32 = 33;
    pub const ADD16: u32 = 34;
    pub const ADD32: u32 = 35;
    pub const ADD64: u32 = 36;
    pub const SUB8: u32 = 37;
    pub const SUB16: u32 = 38;
    pub const SUB32: u32 = 39;
    pub const SUB64: u32 = 40;
    pub const GOT32_PCREL: u32 = 41;
    pub const ALIGN: u32 = 43;
    pub const RVC_BRANCH: u32 = 44;
    pub const RVC_JUMP: u32 = 45;
    pub const RELAX: u32 = 51;
    pub const SUB6: u32 = 52;
    pub const SET6: u32 = 53;
    pub const SET8: u32 = 54;
    pub const SET16: u32 = 55;
    pub const SET32: u32 = 56;
    pub const PCREL32: u32 = 57;
    pub const IRELATIVE: u32 = 58;
    pub const PLT32: u32 = 59;
    pub const SET_ULEB128: u32 = 60;
    pub const SUB_ULEB128: u32 = 61;
    pub const TLSDESC_HI20: u32 = 62;
    pub const TLSDESC_LOAD_LO12: u32 = 63;
    pub const TLSDESC_ADD_LO12: u32 = 64;
    pub const TLSDESC_CALL: u32 = 65;
    pub const VENDOR: u32 = 191;

    pub const CHERIOT_COMPARTMENT_CODE_HI: u32 = 220;
    pub const CHERIOT_COMPARTMENT_LO_I: u32 = 221;
    pub const CHERIOT_COMPARTMENT_LO_S: u32 = 222;
    pub const CHERIOT_COMPARTMENT_SIZE: u32 = 223;
    pub const CHERIOT_COMPARTMENT_DATA_HI: u32 = 225;
    pub const CHERI_CAPABILITY: u32 = 67;
    pub const CHERI_CAPABILITY_CODE: u32 = 68;
    pub const CHERI_CAPABILITY_Y: u32 = 193;
    pub const CAP_CAPABILITY_READ_ONLY: u32 = 250;
}

impl RelocationType {
    pub fn find(name: &[u8]) -> Option<RelocationType> {
        let mut number = 0u32;
        while number < 256 {
            let kind = RelocationType::from_number(number);
            if kind.name() == name {
                return Some(kind);
            }
            number += 1;
        }
        None
    }

    pub fn from_number(number: u32) -> RelocationType {
        match number {
            Number::NONE => RelocationType::None,
            Number::WORD32 => RelocationType::Word32,
            Number::WORD64 => RelocationType::Word64,
            Number::RELATIVE => RelocationType::Relative,
            Number::COPY => RelocationType::Copy,
            Number::JUMP_SLOT => RelocationType::JumpSlot,
            Number::TLS_DTPMOD32 => RelocationType::TlsDtpmod32,
            Number::TLS_DTPMOD64 => RelocationType::TlsDtpmod64,
            Number::TLS_DTPREL32 => RelocationType::TlsDtprel32,
            Number::TLS_DTPREL64 => RelocationType::TlsDtprel64,
            Number::TLS_TPREL32 => RelocationType::TlsTprel32,
            Number::TLS_TPREL64 => RelocationType::TlsTprel64,
            Number::TLSDESC => RelocationType::Tlsdesc,
            Number::BRANCH => RelocationType::Branch,
            Number::JAL => RelocationType::Jal,
            Number::CALL => RelocationType::Call,
            Number::CALL_PLT => RelocationType::CallPlt,
            Number::GOT_HI20 => RelocationType::GotHi20,
            Number::TLS_GOT_HI20 => RelocationType::TlsGotHi20,
            Number::TLS_GD_HI20 => RelocationType::TlsGdHi20,
            Number::PCREL_HI20 => RelocationType::PcrelHi20,
            Number::PCREL_LO12_I => RelocationType::PcrelLo12I,
            Number::PCREL_LO12_S => RelocationType::PcrelLo12S,
            Number::HI20 => RelocationType::Hi20,
            Number::LO12_I => RelocationType::Lo12I,
            Number::LO12_S => RelocationType::Lo12S,
            Number::TPREL_HI20 => RelocationType::TprelHi20,
            Number::TPREL_LO12_I => RelocationType::TprelLo12I,
            Number::TPREL_LO12_S => RelocationType::TprelLo12S,
            Number::TPREL_ADD => RelocationType::TprelAdd,
            Number::ADD8 => RelocationType::Add8,
            Number::ADD16 => RelocationType::Add16,
            Number::ADD32 => RelocationType::Add32,
            Number::ADD64 => RelocationType::Add64,
            Number::SUB8 => RelocationType::Sub8,
            Number::SUB16 => RelocationType::Sub16,
            Number::SUB32 => RelocationType::Sub32,
            Number::SUB64 => RelocationType::Sub64,
            Number::GOT32_PCREL => RelocationType::Got32Pcrel,
            Number::ALIGN => RelocationType::Align,
            Number::RVC_BRANCH => RelocationType::RvcBranch,
            Number::RVC_JUMP => RelocationType::RvcJump,
            Number::RELAX => RelocationType::Relax,
            Number::SUB6 => RelocationType::Sub6,
            Number::SET6 => RelocationType::Set6,
            Number::SET8 => RelocationType::Set8,
            Number::SET16 => RelocationType::Set16,
            Number::SET32 => RelocationType::Set32,
            Number::PCREL32 => RelocationType::Pcrel32,
            Number::IRELATIVE => RelocationType::Irelative,
            Number::PLT32 => RelocationType::Plt32,
            Number::SET_ULEB128 => RelocationType::SetUleb128,
            Number::SUB_ULEB128 => RelocationType::SubUleb128,
            Number::TLSDESC_HI20 => RelocationType::TlsdescHi20,
            Number::TLSDESC_LOAD_LO12 => RelocationType::TlsdescLoadLo12,
            Number::TLSDESC_ADD_LO12 => RelocationType::TlsdescAddLo12,
            Number::TLSDESC_CALL => RelocationType::TlsdescCall,
            Number::VENDOR => RelocationType::Vendor,
            n => RelocationType::Other(n),
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            RelocationType::Add16 => b"ADD16",
            RelocationType::Add32 => b"ADD32",
            RelocationType::Add64 => b"ADD64",
            RelocationType::Add8 => b"ADD8",
            RelocationType::Align => b"ALIGN",
            RelocationType::Branch => b"BRANCH",
            RelocationType::Call => b"CALL",
            RelocationType::CallPlt => b"CALL_PLT",
            RelocationType::Copy => b"COPY",
            RelocationType::Got32Pcrel => b"GOT32_PCREL",
            RelocationType::GotHi20 => b"GOT_HI20",
            RelocationType::Hi20 => b"HI20",
            RelocationType::Irelative => b"IRELATIVE",
            RelocationType::Jal => b"JAL",
            RelocationType::JumpSlot => b"JUMP_SLOT",
            RelocationType::Lo12I => b"LO12_I",
            RelocationType::Lo12S => b"LO12_S",
            RelocationType::None => b"NONE",
            RelocationType::Other(_) => b"",
            RelocationType::Pcrel32 => b"32_PCREL",
            RelocationType::PcrelHi20 => b"PCREL_HI20",
            RelocationType::PcrelLo12I => b"PCREL_LO12_I",
            RelocationType::PcrelLo12S => b"PCREL_LO12_S",
            RelocationType::Plt32 => b"PLT32",
            RelocationType::Relative => b"RELATIVE",
            RelocationType::Relax => b"RELAX",
            RelocationType::RvcBranch => b"RVC_BRANCH",
            RelocationType::RvcJump => b"RVC_JUMP",
            RelocationType::Set16 => b"SET16",
            RelocationType::Set32 => b"SET32",
            RelocationType::Set6 => b"SET6",
            RelocationType::Set8 => b"SET8",
            RelocationType::SetUleb128 => b"SET_ULEB128",
            RelocationType::Sub16 => b"SUB16",
            RelocationType::Sub32 => b"SUB32",
            RelocationType::Sub6 => b"SUB6",
            RelocationType::Sub64 => b"SUB64",
            RelocationType::Sub8 => b"SUB8",
            RelocationType::SubUleb128 => b"SUB_ULEB128",
            RelocationType::TlsDtpmod32 => b"TLS_DTPMOD32",
            RelocationType::TlsDtpmod64 => b"TLS_DTPMOD64",
            RelocationType::TlsDtprel32 => b"TLS_DTPREL32",
            RelocationType::TlsDtprel64 => b"TLS_DTPREL64",
            RelocationType::TlsGdHi20 => b"TLS_GD_HI20",
            RelocationType::TlsGotHi20 => b"TLS_GOT_HI20",
            RelocationType::TlsTprel32 => b"TLS_TPREL32",
            RelocationType::TlsTprel64 => b"TLS_TPREL64",
            RelocationType::Tlsdesc => b"TLSDESC",
            RelocationType::TlsdescAddLo12 => b"TLSDESC_ADD_LO12",
            RelocationType::TlsdescCall => b"TLSDESC_CALL",
            RelocationType::TlsdescHi20 => b"TLSDESC_HI20",
            RelocationType::TlsdescLoadLo12 => b"TLSDESC_LOAD_LO12",
            RelocationType::TprelAdd => b"TPREL_ADD",
            RelocationType::TprelHi20 => b"TPREL_HI20",
            RelocationType::TprelLo12I => b"TPREL_LO12_I",
            RelocationType::TprelLo12S => b"TPREL_LO12_S",
            RelocationType::Vendor => b"VENDOR",
            RelocationType::Word32 => b"32",
            RelocationType::Word64 => b"64",
        }
    }

    pub fn number(self) -> u32 {
        match self {
            RelocationType::Add16 => Number::ADD16,
            RelocationType::Add32 => Number::ADD32,
            RelocationType::Add64 => Number::ADD64,
            RelocationType::Add8 => Number::ADD8,
            RelocationType::Align => Number::ALIGN,
            RelocationType::Branch => Number::BRANCH,
            RelocationType::Call => Number::CALL,
            RelocationType::CallPlt => Number::CALL_PLT,
            RelocationType::Copy => Number::COPY,
            RelocationType::Got32Pcrel => Number::GOT32_PCREL,
            RelocationType::GotHi20 => Number::GOT_HI20,
            RelocationType::Hi20 => Number::HI20,
            RelocationType::Irelative => Number::IRELATIVE,
            RelocationType::Jal => Number::JAL,
            RelocationType::JumpSlot => Number::JUMP_SLOT,
            RelocationType::Lo12I => Number::LO12_I,
            RelocationType::Lo12S => Number::LO12_S,
            RelocationType::None => Number::NONE,
            RelocationType::Other(n) => n,
            RelocationType::Pcrel32 => Number::PCREL32,
            RelocationType::PcrelHi20 => Number::PCREL_HI20,
            RelocationType::PcrelLo12I => Number::PCREL_LO12_I,
            RelocationType::PcrelLo12S => Number::PCREL_LO12_S,
            RelocationType::Plt32 => Number::PLT32,
            RelocationType::Relative => Number::RELATIVE,
            RelocationType::Relax => Number::RELAX,
            RelocationType::RvcBranch => Number::RVC_BRANCH,
            RelocationType::RvcJump => Number::RVC_JUMP,
            RelocationType::Set16 => Number::SET16,
            RelocationType::Set32 => Number::SET32,
            RelocationType::Set6 => Number::SET6,
            RelocationType::Set8 => Number::SET8,
            RelocationType::SetUleb128 => Number::SET_ULEB128,
            RelocationType::Sub16 => Number::SUB16,
            RelocationType::Sub32 => Number::SUB32,
            RelocationType::Sub6 => Number::SUB6,
            RelocationType::Sub64 => Number::SUB64,
            RelocationType::Sub8 => Number::SUB8,
            RelocationType::SubUleb128 => Number::SUB_ULEB128,
            RelocationType::TlsDtpmod32 => Number::TLS_DTPMOD32,
            RelocationType::TlsDtpmod64 => Number::TLS_DTPMOD64,
            RelocationType::TlsDtprel32 => Number::TLS_DTPREL32,
            RelocationType::TlsDtprel64 => Number::TLS_DTPREL64,
            RelocationType::TlsGdHi20 => Number::TLS_GD_HI20,
            RelocationType::TlsGotHi20 => Number::TLS_GOT_HI20,
            RelocationType::TlsTprel32 => Number::TLS_TPREL32,
            RelocationType::TlsTprel64 => Number::TLS_TPREL64,
            RelocationType::Tlsdesc => Number::TLSDESC,
            RelocationType::TlsdescAddLo12 => Number::TLSDESC_ADD_LO12,
            RelocationType::TlsdescCall => Number::TLSDESC_CALL,
            RelocationType::TlsdescHi20 => Number::TLSDESC_HI20,
            RelocationType::TlsdescLoadLo12 => Number::TLSDESC_LOAD_LO12,
            RelocationType::TprelAdd => Number::TPREL_ADD,
            RelocationType::TprelHi20 => Number::TPREL_HI20,
            RelocationType::TprelLo12I => Number::TPREL_LO12_I,
            RelocationType::TprelLo12S => Number::TPREL_LO12_S,
            RelocationType::Vendor => Number::VENDOR,
            RelocationType::Word32 => Number::WORD32,
            RelocationType::Word64 => Number::WORD64,
        }
    }
}
