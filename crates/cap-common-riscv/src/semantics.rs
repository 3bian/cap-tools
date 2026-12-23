// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::capability::cheriot::Capability as CheriotCap;
use crate::capability::y::{
    Capability as YCap, POINTER_MODE_BIT, Permissions as YPermissions, PointerMode,
};
use crate::tables::name::{NAME, Name};

pub const SEMANTICS_TABLE: &[u8] = include_bytes!("../../../tables/semantics/riscv.lisp");

pub const MAX_RULES: usize = 256;
pub const MAX_NODES: usize = 2048;
pub const MAX_NAME: usize = NAME;
pub const MAX_OPS: usize = 6;
pub const MAX_ARGS: usize = 4;
pub const MAX_LOCALS: usize = 8;
pub const MEM_WINDOW: usize = 256;

const MAX_DEPTH: usize = 32;
const Y_ADDRESS_LIMIT: u128 = 1 << 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SemSection {
    Rv64Imc,
    Rvy,
    Cheriot,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SemError {
    UnexpectedEof,
    ExpectedChar(u8),
    UnexpectedForm,
    MissingSection,
    UnknownSection,
    UnknownOperator,
    UnknownKeyword,
    UnknownSymbol,
    NameTooLong,
    InvalidInteger,
    UnterminatedString,
    TooManyRules,
    TooManyNodes,
    TooManyOperands,
    TooManyArgs,
    TooManyLocals,
    BadLetBinding,
    BadArity,
    DepthExceeded,
}

impl SemError {
    pub fn message(self) -> &'static [u8] {
        match self {
            SemError::UnexpectedEof => b"unexpected end of semantics table",
            SemError::ExpectedChar(_) => b"unexpected character in semantics table",
            SemError::UnexpectedForm => b"expected (semantics ...) or (sem ...)",
            SemError::MissingSection => b"(sem ...) appeared before any (semantics ...) header",
            SemError::UnknownSection => b"unknown semantics section name",
            SemError::UnknownOperator => b"unknown semantics operator",
            SemError::UnknownKeyword => b"unknown semantics keyword",
            SemError::UnknownSymbol => b"unknown symbol in semantics expression",
            SemError::NameTooLong => b"name exceeds MAX_NAME bytes",
            SemError::InvalidInteger => b"invalid integer literal",
            SemError::UnterminatedString => b"unterminated string literal",
            SemError::TooManyRules => b"too many rules in semantics table",
            SemError::TooManyNodes => b"too many AST nodes in semantics table",
            SemError::TooManyOperands => b"too many operands in (sem ...) rule",
            SemError::TooManyArgs => b"too many arguments in expression",
            SemError::TooManyLocals => b"too many nested let bindings",
            SemError::BadLetBinding => b"malformed let binding vector",
            SemError::BadArity => b"wrong number of arguments in special form",
            SemError::DepthExceeded => b"expression nesting depth exceeded",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SemKeyword {
    Ecall,
    Ebreak,
    Cap,
    Int,
}

impl SemKeyword {
    pub fn parse(text: &[u8]) -> Option<SemKeyword> {
        match text {
            b":ecall" => Some(SemKeyword::Ecall),
            b":ebreak" => Some(SemKeyword::Ebreak),
            b":cap" => Some(SemKeyword::Cap),
            b":int" => Some(SemKeyword::Int),
            _ => None,
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            SemKeyword::Ecall => b":ecall",
            SemKeyword::Ebreak => b":ebreak",
            SemKeyword::Cap => b":cap",
            SemKeyword::Int => b":int",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SemOp {
    Reg,
    Set,
    Creg,
    Cset,
    SetPc,
    SetPcc,
    SetPtrMode,
    Nop,
    Fence,
    Trap,

    Add64,
    Sub64,
    Xor64,
    Or64,
    And64,
    Sll64,
    Srl64,
    Sra64,
    Add32,
    Sub32,
    And32,
    Sll32,
    Srl32,
    Sra32,
    Slt,
    Sltu,
    Eq64,
    Ne64,
    Lt64s,
    Ge64s,
    Lt64u,
    Ge64u,
    Sext8,
    Sext16,
    Sext32,
    Zext8,
    Zext16,
    Zext32,

    Mul64,
    Mulh64,
    Mulhsu64,
    Mulhu64,
    Div64s,
    Div64u,
    Rem64s,
    Rem64u,
    Mul32,
    Div32s,
    Div32u,
    Rem32s,
    Rem32u,

    Load8,
    Load16,
    Load32,
    Load64,
    Store8,
    Store16,
    Store32,
    Store64,

    CapIncAddr,
    CapSetAddr,
    CapAddr,
    CapSetBoundsExact,
    CapDecodeBndsUimm9,
    CapSetBoundsRound,
    CapSetBoundsRoundDown,
    CapReprMask,
    CapClearPerms,
    CapFromParts,
    CapSealEntry,
    CapUnsealSentry,
    CapBuild,
    CapSetMode,
    CapBase,
    CapPerms,
    CapTop,
    CapLen,
    CapTag,
    CapType,
    CapMode,
    CapHigh,
    CapEqExact,
    CapSubset,
    LoadCapY,
    StoreCapY,
    LrCapY,
    ScCapY,
    AmoswapCapY,
    CapJumpRel,
    CapJumpInd,

    CheriotPerms,
    CheriotOtype,
    CheriotBase,
    CheriotLen,
    CheriotTag,
    CheriotAddr,
    CheriotHigh,
    CheriotTop,
    CheriotSubset,
    CheriotEqExact,
    CheriotClearTag,
    CheriotSetAddr,
    CheriotIncAddr,
    CheriotSetHigh,
    CheriotSetBounds,
    CheriotSetBoundsExact,
    CheriotSetBoundsRoundDown,
    CheriotReprLen,
    CheriotReprMask,
    CheriotAndPerms,
    CheriotSeal,
    CheriotUnseal,
    CheriotScrRw,
    CheriotLink,
    CheriotJumpRel,
    CheriotJumpInd,
    LoadCapCheriot,
    StoreCapCheriot,
    LrCapCheriot,
    ScCapCheriot,
    AmoswapCapCheriot,
}

impl SemOp {
    pub fn parse(name: &[u8]) -> Option<SemOp> {
        if let Some(op) = SemOp::parse_core(name) {
            return Some(op);
        }
        if let Some(op) = SemOp::parse_cap_y(name) {
            return Some(op);
        }
        SemOp::parse_cheriot(name)
    }

    fn parse_core(name: &[u8]) -> Option<SemOp> {
        match name {
            b"reg" => Some(SemOp::Reg),
            b"set" => Some(SemOp::Set),
            b"creg" => Some(SemOp::Creg),
            b"cset" => Some(SemOp::Cset),
            b"set-pc" => Some(SemOp::SetPc),
            b"set-pcc" => Some(SemOp::SetPcc),
            b"set-ptr-mode" => Some(SemOp::SetPtrMode),
            b"nop" => Some(SemOp::Nop),
            b"fence" => Some(SemOp::Fence),
            b"trap" => Some(SemOp::Trap),
            b"add64" => Some(SemOp::Add64),
            b"sub64" => Some(SemOp::Sub64),
            b"xor64" => Some(SemOp::Xor64),
            b"or64" => Some(SemOp::Or64),
            b"and64" => Some(SemOp::And64),
            b"sll64" => Some(SemOp::Sll64),
            b"srl64" => Some(SemOp::Srl64),
            b"sra64" => Some(SemOp::Sra64),
            b"add32" => Some(SemOp::Add32),
            b"sub32" => Some(SemOp::Sub32),
            b"and32" => Some(SemOp::And32),
            b"sll32" => Some(SemOp::Sll32),
            b"srl32" => Some(SemOp::Srl32),
            b"sra32" => Some(SemOp::Sra32),
            b"slt" => Some(SemOp::Slt),
            b"sltu" => Some(SemOp::Sltu),
            b"eq64" => Some(SemOp::Eq64),
            b"ne64" => Some(SemOp::Ne64),
            b"lt64s" => Some(SemOp::Lt64s),
            b"ge64s" => Some(SemOp::Ge64s),
            b"lt64u" => Some(SemOp::Lt64u),
            b"ge64u" => Some(SemOp::Ge64u),
            b"sext8" => Some(SemOp::Sext8),
            b"sext16" => Some(SemOp::Sext16),
            b"sext32" => Some(SemOp::Sext32),
            b"zext8" => Some(SemOp::Zext8),
            b"zext16" => Some(SemOp::Zext16),
            b"zext32" => Some(SemOp::Zext32),
            b"mul64" => Some(SemOp::Mul64),
            b"mulh64" => Some(SemOp::Mulh64),
            b"mulhsu64" => Some(SemOp::Mulhsu64),
            b"mulhu64" => Some(SemOp::Mulhu64),
            b"div64s" => Some(SemOp::Div64s),
            b"div64u" => Some(SemOp::Div64u),
            b"rem64s" => Some(SemOp::Rem64s),
            b"rem64u" => Some(SemOp::Rem64u),
            b"mul32" => Some(SemOp::Mul32),
            b"div32s" => Some(SemOp::Div32s),
            b"div32u" => Some(SemOp::Div32u),
            b"rem32s" => Some(SemOp::Rem32s),
            b"rem32u" => Some(SemOp::Rem32u),
            b"load8" => Some(SemOp::Load8),
            b"load16" => Some(SemOp::Load16),
            b"load32" => Some(SemOp::Load32),
            b"load64" => Some(SemOp::Load64),
            b"store8" => Some(SemOp::Store8),
            b"store16" => Some(SemOp::Store16),
            b"store32" => Some(SemOp::Store32),
            b"store64" => Some(SemOp::Store64),
            _ => None,
        }
    }

    fn parse_cap_y(name: &[u8]) -> Option<SemOp> {
        match name {
            b"cap-inc-addr" => Some(SemOp::CapIncAddr),
            b"cap-set-addr" => Some(SemOp::CapSetAddr),
            b"cap-addr" => Some(SemOp::CapAddr),
            b"cap-set-bounds-exact" => Some(SemOp::CapSetBoundsExact),
            b"cap-decode-bnds-uimm9" => Some(SemOp::CapDecodeBndsUimm9),
            b"cap-set-bounds-round" => Some(SemOp::CapSetBoundsRound),
            b"cap-set-bounds-round-down" => Some(SemOp::CapSetBoundsRoundDown),
            b"cap-repr-mask" => Some(SemOp::CapReprMask),
            b"cap-clear-perms" => Some(SemOp::CapClearPerms),
            b"cap-from-parts" => Some(SemOp::CapFromParts),
            b"cap-seal-entry" => Some(SemOp::CapSealEntry),
            b"cap-unseal-sentry" => Some(SemOp::CapUnsealSentry),
            b"cap-build" => Some(SemOp::CapBuild),
            b"cap-set-mode" => Some(SemOp::CapSetMode),
            b"cap-base" => Some(SemOp::CapBase),
            b"cap-perms" => Some(SemOp::CapPerms),
            b"cap-top" => Some(SemOp::CapTop),
            b"cap-len" => Some(SemOp::CapLen),
            b"cap-tag" => Some(SemOp::CapTag),
            b"cap-type" => Some(SemOp::CapType),
            b"cap-mode" => Some(SemOp::CapMode),
            b"cap-high" => Some(SemOp::CapHigh),
            b"cap-eq-exact" => Some(SemOp::CapEqExact),
            b"cap-subset" => Some(SemOp::CapSubset),
            b"load-cap-y" => Some(SemOp::LoadCapY),
            b"store-cap-y" => Some(SemOp::StoreCapY),
            b"lr-cap-y" => Some(SemOp::LrCapY),
            b"sc-cap-y" => Some(SemOp::ScCapY),
            b"amoswap-cap-y" => Some(SemOp::AmoswapCapY),
            b"cap-jump-rel" => Some(SemOp::CapJumpRel),
            b"cap-jump-ind" => Some(SemOp::CapJumpInd),
            _ => None,
        }
    }

    fn parse_cheriot(name: &[u8]) -> Option<SemOp> {
        match name {
            b"cheriot-perms" => Some(SemOp::CheriotPerms),
            b"cheriot-otype" => Some(SemOp::CheriotOtype),
            b"cheriot-base" => Some(SemOp::CheriotBase),
            b"cheriot-len" => Some(SemOp::CheriotLen),
            b"cheriot-tag" => Some(SemOp::CheriotTag),
            b"cheriot-addr" => Some(SemOp::CheriotAddr),
            b"cheriot-high" => Some(SemOp::CheriotHigh),
            b"cheriot-top" => Some(SemOp::CheriotTop),
            b"cheriot-subset" => Some(SemOp::CheriotSubset),
            b"cheriot-eq-exact" => Some(SemOp::CheriotEqExact),
            b"cheriot-clear-tag" => Some(SemOp::CheriotClearTag),
            b"cheriot-set-addr" => Some(SemOp::CheriotSetAddr),
            b"cheriot-inc-addr" => Some(SemOp::CheriotIncAddr),
            b"cheriot-set-high" => Some(SemOp::CheriotSetHigh),
            b"cheriot-set-bounds" => Some(SemOp::CheriotSetBounds),
            b"cheriot-set-bounds-exact" => Some(SemOp::CheriotSetBoundsExact),
            b"cheriot-set-bounds-round-down" => Some(SemOp::CheriotSetBoundsRoundDown),
            b"cheriot-repr-len" => Some(SemOp::CheriotReprLen),
            b"cheriot-repr-mask" => Some(SemOp::CheriotReprMask),
            b"cheriot-and-perms" => Some(SemOp::CheriotAndPerms),
            b"cheriot-seal" => Some(SemOp::CheriotSeal),
            b"cheriot-unseal" => Some(SemOp::CheriotUnseal),
            b"cheriot-scr-rw" => Some(SemOp::CheriotScrRw),
            b"cheriot-link" => Some(SemOp::CheriotLink),
            b"cheriot-jump-rel" => Some(SemOp::CheriotJumpRel),
            b"cheriot-jump-ind" => Some(SemOp::CheriotJumpInd),
            b"load-cap-cheriot" => Some(SemOp::LoadCapCheriot),
            b"store-cap-cheriot" => Some(SemOp::StoreCapCheriot),
            b"lr-cap-cheriot" => Some(SemOp::LrCapCheriot),
            b"sc-cap-cheriot" => Some(SemOp::ScCapCheriot),
            b"amoswap-cap-cheriot" => Some(SemOp::AmoswapCapCheriot),
            _ => None,
        }
    }

    pub fn name(self) -> &'static [u8] {
        if let Some(s) = self.name_core() {
            return s;
        }
        if let Some(s) = self.name_cap_y() {
            return s;
        }
        self.name_cheriot()
    }

    fn name_core(self) -> Option<&'static [u8]> {
        match self {
            SemOp::Reg => Some(b"reg"),
            SemOp::Set => Some(b"set"),
            SemOp::Creg => Some(b"creg"),
            SemOp::Cset => Some(b"cset"),
            SemOp::SetPc => Some(b"set-pc"),
            SemOp::SetPcc => Some(b"set-pcc"),
            SemOp::SetPtrMode => Some(b"set-ptr-mode"),
            SemOp::Nop => Some(b"nop"),
            SemOp::Fence => Some(b"fence"),
            SemOp::Trap => Some(b"trap"),
            SemOp::Add64 => Some(b"add64"),
            SemOp::Sub64 => Some(b"sub64"),
            SemOp::Xor64 => Some(b"xor64"),
            SemOp::Or64 => Some(b"or64"),
            SemOp::And64 => Some(b"and64"),
            SemOp::Sll64 => Some(b"sll64"),
            SemOp::Srl64 => Some(b"srl64"),
            SemOp::Sra64 => Some(b"sra64"),
            SemOp::Add32 => Some(b"add32"),
            SemOp::Sub32 => Some(b"sub32"),
            SemOp::And32 => Some(b"and32"),
            SemOp::Sll32 => Some(b"sll32"),
            SemOp::Srl32 => Some(b"srl32"),
            SemOp::Sra32 => Some(b"sra32"),
            SemOp::Slt => Some(b"slt"),
            SemOp::Sltu => Some(b"sltu"),
            SemOp::Eq64 => Some(b"eq64"),
            SemOp::Ne64 => Some(b"ne64"),
            SemOp::Lt64s => Some(b"lt64s"),
            SemOp::Ge64s => Some(b"ge64s"),
            SemOp::Lt64u => Some(b"lt64u"),
            SemOp::Ge64u => Some(b"ge64u"),
            SemOp::Sext8 => Some(b"sext8"),
            SemOp::Sext16 => Some(b"sext16"),
            SemOp::Sext32 => Some(b"sext32"),
            SemOp::Zext8 => Some(b"zext8"),
            SemOp::Zext16 => Some(b"zext16"),
            SemOp::Zext32 => Some(b"zext32"),
            SemOp::Mul64 => Some(b"mul64"),
            SemOp::Mulh64 => Some(b"mulh64"),
            SemOp::Mulhsu64 => Some(b"mulhsu64"),
            SemOp::Mulhu64 => Some(b"mulhu64"),
            SemOp::Div64s => Some(b"div64s"),
            SemOp::Div64u => Some(b"div64u"),
            SemOp::Rem64s => Some(b"rem64s"),
            SemOp::Rem64u => Some(b"rem64u"),
            SemOp::Mul32 => Some(b"mul32"),
            SemOp::Div32s => Some(b"div32s"),
            SemOp::Div32u => Some(b"div32u"),
            SemOp::Rem32s => Some(b"rem32s"),
            SemOp::Rem32u => Some(b"rem32u"),
            SemOp::Load8 => Some(b"load8"),
            SemOp::Load16 => Some(b"load16"),
            SemOp::Load32 => Some(b"load32"),
            SemOp::Load64 => Some(b"load64"),
            SemOp::Store8 => Some(b"store8"),
            SemOp::Store16 => Some(b"store16"),
            SemOp::Store32 => Some(b"store32"),
            SemOp::Store64 => Some(b"store64"),
            _ => None,
        }
    }

    fn name_cap_y(self) -> Option<&'static [u8]> {
        match self {
            SemOp::CapIncAddr => Some(b"cap-inc-addr"),
            SemOp::CapSetAddr => Some(b"cap-set-addr"),
            SemOp::CapAddr => Some(b"cap-addr"),
            SemOp::CapSetBoundsExact => Some(b"cap-set-bounds-exact"),
            SemOp::CapDecodeBndsUimm9 => Some(b"cap-decode-bnds-uimm9"),
            SemOp::CapSetBoundsRound => Some(b"cap-set-bounds-round"),
            SemOp::CapSetBoundsRoundDown => Some(b"cap-set-bounds-round-down"),
            SemOp::CapReprMask => Some(b"cap-repr-mask"),
            SemOp::CapClearPerms => Some(b"cap-clear-perms"),
            SemOp::CapFromParts => Some(b"cap-from-parts"),
            SemOp::CapSealEntry => Some(b"cap-seal-entry"),
            SemOp::CapUnsealSentry => Some(b"cap-unseal-sentry"),
            SemOp::CapBuild => Some(b"cap-build"),
            SemOp::CapSetMode => Some(b"cap-set-mode"),
            SemOp::CapBase => Some(b"cap-base"),
            SemOp::CapPerms => Some(b"cap-perms"),
            SemOp::CapTop => Some(b"cap-top"),
            SemOp::CapLen => Some(b"cap-len"),
            SemOp::CapTag => Some(b"cap-tag"),
            SemOp::CapType => Some(b"cap-type"),
            SemOp::CapMode => Some(b"cap-mode"),
            SemOp::CapHigh => Some(b"cap-high"),
            SemOp::CapEqExact => Some(b"cap-eq-exact"),
            SemOp::CapSubset => Some(b"cap-subset"),
            SemOp::LoadCapY => Some(b"load-cap-y"),
            SemOp::StoreCapY => Some(b"store-cap-y"),
            SemOp::LrCapY => Some(b"lr-cap-y"),
            SemOp::ScCapY => Some(b"sc-cap-y"),
            SemOp::AmoswapCapY => Some(b"amoswap-cap-y"),
            SemOp::CapJumpRel => Some(b"cap-jump-rel"),
            SemOp::CapJumpInd => Some(b"cap-jump-ind"),
            _ => None,
        }
    }

    fn name_cheriot(self) -> &'static [u8] {
        match self {
            SemOp::CheriotPerms => b"cheriot-perms",
            SemOp::CheriotOtype => b"cheriot-otype",
            SemOp::CheriotBase => b"cheriot-base",
            SemOp::CheriotLen => b"cheriot-len",
            SemOp::CheriotTag => b"cheriot-tag",
            SemOp::CheriotAddr => b"cheriot-addr",
            SemOp::CheriotHigh => b"cheriot-high",
            SemOp::CheriotTop => b"cheriot-top",
            SemOp::CheriotSubset => b"cheriot-subset",
            SemOp::CheriotEqExact => b"cheriot-eq-exact",
            SemOp::CheriotClearTag => b"cheriot-clear-tag",
            SemOp::CheriotSetAddr => b"cheriot-set-addr",
            SemOp::CheriotIncAddr => b"cheriot-inc-addr",
            SemOp::CheriotSetHigh => b"cheriot-set-high",
            SemOp::CheriotSetBounds => b"cheriot-set-bounds",
            SemOp::CheriotSetBoundsExact => b"cheriot-set-bounds-exact",
            SemOp::CheriotSetBoundsRoundDown => b"cheriot-set-bounds-round-down",
            SemOp::CheriotReprLen => b"cheriot-repr-len",
            SemOp::CheriotReprMask => b"cheriot-repr-mask",
            SemOp::CheriotAndPerms => b"cheriot-and-perms",
            SemOp::CheriotSeal => b"cheriot-seal",
            SemOp::CheriotUnseal => b"cheriot-unseal",
            SemOp::CheriotScrRw => b"cheriot-scr-rw",
            SemOp::CheriotLink => b"cheriot-link",
            SemOp::CheriotJumpRel => b"cheriot-jump-rel",
            SemOp::CheriotJumpInd => b"cheriot-jump-ind",
            SemOp::LoadCapCheriot => b"load-cap-cheriot",
            SemOp::StoreCapCheriot => b"store-cap-cheriot",
            SemOp::LrCapCheriot => b"lr-cap-cheriot",
            SemOp::ScCapCheriot => b"sc-cap-cheriot",
            _ => b"amoswap-cap-cheriot",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SemNode {
    Int(u64),
    Bool(bool),
    Keyword(SemKeyword),
    Pc,
    Pcc,
    FixedReg(u8),
    Operand(u8),
    Local(u8),
    Let {
        slot: u8,
        value: u16,
        body: u16,
    },
    Seq {
        items: [u16; MAX_ARGS],
        count: u8,
    },
    When {
        cond: u16,
        body: u16,
    },
    Call {
        op: SemOp,
        args: [u16; MAX_ARGS],
        count: u8,
    },
}

pub type SemExpr = SemNode;

#[derive(Clone, Copy)]
pub struct SemRule {
    pub section: SemSection,
    pub name: Name,
    pub operands: [Name; MAX_OPS],
    pub operand_count: usize,
    pub body: u16,
}

impl SemRule {
    pub const fn empty() -> SemRule {
        SemRule {
            section: SemSection::Rv64Imc,
            name: Name::empty(),
            operands: [Name::empty(); MAX_OPS],
            operand_count: 0,
            body: 0,
        }
    }

    pub fn mnemonic(&self) -> &[u8] {
        self.name.get()
    }

    pub fn operand_name(&self, idx: usize) -> Option<&[u8]> {
        if idx < self.operand_count {
            Some(self.operands[idx].get())
        } else {
            None
        }
    }

    pub fn operand_index(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.operand_count {
            if self.operands[i].get() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }
}

pub struct SemanticsTable {
    rules: [SemRule; MAX_RULES],
    rule_count: usize,
    nodes: [SemNode; MAX_NODES],
    node_count: usize,
}

impl SemanticsTable {
    pub const fn empty() -> SemanticsTable {
        SemanticsTable {
            rules: [SemRule::empty(); MAX_RULES],
            rule_count: 0,
            nodes: [SemNode::Int(0); MAX_NODES],
            node_count: 0,
        }
    }

    pub fn load_builtin() -> Result<SemanticsTable, SemError> {
        SemanticsTable::parse(SEMANTICS_TABLE)
    }

    pub fn parse(src: &[u8]) -> Result<SemanticsTable, SemError> {
        let mut table = SemanticsTable::empty();
        let mut parser = Parser { src, pos: 0 };
        parser.parse_file(&mut table)?;
        Ok(table)
    }

    pub fn len(&self) -> usize {
        self.rule_count
    }

    pub fn node_count(&self) -> usize {
        self.node_count
    }

    pub fn section_count(&self, sec: SemSection) -> usize {
        let mut count = 0;
        let mut i = 0;
        while i < self.rule_count {
            if self.rules[i].section == sec {
                count += 1;
            }
            i += 1;
        }
        count
    }

    pub fn lookup(&self, sec: SemSection, mnemonic: &[u8]) -> Option<&SemRule> {
        let mut i = 0;
        while i < self.rule_count {
            let r = &self.rules[i];
            if r.section == sec && r.name.get() == mnemonic {
                return Some(r);
            }
            i += 1;
        }
        None
    }

    pub fn lookup_any(&self, mnemonic: &[u8], cap_sec: Option<SemSection>) -> Option<&SemRule> {
        if let Some(sec) = cap_sec
            && let Some(rule) = self.lookup(sec, mnemonic)
        {
            return Some(rule);
        }
        self.lookup(SemSection::Rv64Imc, mnemonic)
    }

    pub fn rule(&self, idx: usize) -> &SemRule {
        &self.rules[idx]
    }

    pub fn node(&self, idx: u16) -> &SemNode {
        &self.nodes[idx as usize]
    }

    fn alloc_node(&mut self, node: SemNode) -> Result<u16, SemError> {
        if self.node_count >= MAX_NODES {
            return Err(SemError::TooManyNodes);
        }
        let idx = self.node_count as u16;
        self.nodes[self.node_count] = node;
        self.node_count += 1;
        Ok(idx)
    }

    pub fn eval_rule(
        &self,
        rule: &SemRule,
        state: &mut RefState,
        operands: &[i64],
        insn_len: u64,
    ) -> Result<(), StepTrap> {
        let mut ctx = EvalCtx {
            section: rule.section,
            state,
            operands,
            locals: [Val::Unit; MAX_LOCALS],
            pc_written: false,
        };
        let _ = self.eval_node(rule.body, &mut ctx, 0)?;
        if !ctx.pc_written {
            let next = normalize_xlen(ctx.state.pc.wrapping_add(insn_len), ctx.state.xlen);
            ctx.state.pc = next;
            match rule.section {
                SemSection::Rvy => {
                    ctx.state.y_pcc = ctx.state.y_pcc.set_address_checked(next, false);
                }
                SemSection::Cheriot => {
                    ctx.state.ch_pcc = ctx.state.ch_pcc.set_address_checked(next as u32);
                }
                SemSection::Rv64Imc => {}
            }
        }
        Ok(())
    }
}

struct LocalScope {
    names: [Name; MAX_LOCALS],
    count: usize,
}

impl LocalScope {
    fn empty() -> LocalScope {
        LocalScope {
            names: [Name::empty(); MAX_LOCALS],
            count: 0,
        }
    }

    fn push(&mut self, name: Name) -> Result<u8, SemError> {
        if self.count >= MAX_LOCALS {
            return Err(SemError::TooManyLocals);
        }
        let slot = self.count as u8;
        self.names[self.count] = name;
        self.count += 1;
        Ok(slot)
    }

    fn find(&self, text: &[u8]) -> Option<u8> {
        let mut i = self.count;
        while i > 0 {
            i -= 1;
            if self.names[i].get() == text {
                return Some(i as u8);
            }
        }
        None
    }
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
}

fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == b','
}

fn is_delim(b: u8) -> bool {
    is_ws(b)
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b';'
        || b == b'"'
}

fn parse_hex_u64(digits: &[u8]) -> Result<u64, SemError> {
    if digits.is_empty() || digits.len() > 16 {
        return Err(SemError::InvalidInteger);
    }
    let mut val = 0u64;
    let mut i = 0;
    while i < digits.len() {
        let b = digits[i];
        let d = if b >= b'0' && b <= b'9' {
            (b - b'0') as u64
        } else if b >= b'a' && b <= b'f' {
            (b - b'a' + 10) as u64
        } else if b >= b'A' && b <= b'F' {
            (b - b'A' + 10) as u64
        } else {
            return Err(SemError::InvalidInteger);
        };
        val = (val << 4) | d;
        i += 1;
    }
    Ok(val)
}

fn parse_dec_u64(text: &[u8]) -> Result<u64, SemError> {
    if text.is_empty() {
        return Err(SemError::InvalidInteger);
    }
    let (neg, digits) = if text[0] == b'-' {
        (true, &text[1..])
    } else {
        (false, text)
    };
    if digits.is_empty() {
        return Err(SemError::InvalidInteger);
    }
    let mut val = 0u64;
    let mut i = 0;
    while i < digits.len() {
        let b = digits[i];
        if b < b'0' || b > b'9' {
            return Err(SemError::InvalidInteger);
        }
        let d = (b - b'0') as u64;
        val = match val.checked_mul(10) {
            Some(v) => match v.checked_add(d) {
                Some(sum) => sum,
                None => return Err(SemError::InvalidInteger),
            },
            None => return Err(SemError::InvalidInteger),
        };
        i += 1;
    }
    if neg { Ok(val.wrapping_neg()) } else { Ok(val) }
}

fn parse_fixed_reg(text: &[u8]) -> Option<u8> {
    if text.len() < 2 || text.len() > 3 {
        return None;
    }
    let prefix = text[0];
    if prefix != b'x' && prefix != b'c' {
        return None;
    }
    let digits = &text[1..];
    if digits.len() == 2 && digits[0] == b'0' {
        return None;
    }
    let mut val = 0u8;
    let mut i = 0;
    while i < digits.len() {
        let b = digits[i];
        if b < b'0' || b > b'9' {
            return None;
        }
        val = val * 10 + (b - b'0');
        i += 1;
    }
    if val < 32 { Some(val) } else { None }
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            if is_ws(b) {
                self.pos += 1;
            } else if b == b';' {
                while self.pos < self.src.len() && self.src[self.pos] != b'\n' {
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        if self.pos < self.src.len() {
            Some(self.src[self.pos])
        } else {
            None
        }
    }

    fn expect(&mut self, ch: u8) -> Result<(), SemError> {
        self.skip_ws();
        if self.pos >= self.src.len() {
            return Err(SemError::UnexpectedEof);
        }
        if self.src[self.pos] != ch {
            return Err(SemError::ExpectedChar(ch));
        }
        self.pos += 1;
        Ok(())
    }

    fn read_atom(&mut self) -> Result<&'a [u8], SemError> {
        self.skip_ws();
        if self.pos >= self.src.len() {
            return Err(SemError::UnexpectedEof);
        }
        let start = self.pos;
        while self.pos < self.src.len() && !is_delim(self.src[self.pos]) {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(SemError::ExpectedChar(self.src[self.pos]));
        }
        Ok(&self.src[start..self.pos])
    }

    fn skip_string(&mut self) -> Result<(), SemError> {
        self.expect(b'"')?;
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            self.pos += 1;
            if b == b'\\' && self.pos < self.src.len() {
                self.pos += 1;
            } else if b == b'"' {
                return Ok(());
            }
        }
        Err(SemError::UnterminatedString)
    }

    fn skip_form(&mut self, depth: usize) -> Result<(), SemError> {
        if depth >= MAX_DEPTH {
            return Err(SemError::DepthExceeded);
        }
        let b = match self.peek() {
            Some(b) => b,
            None => return Err(SemError::UnexpectedEof),
        };
        if b == b'"' {
            return self.skip_string();
        }
        let close = match b {
            b'(' => b')',
            b'[' => b']',
            b'{' => b'}',
            _ => {
                let _ = self.read_atom()?;
                return Ok(());
            }
        };
        self.pos += 1;
        loop {
            match self.peek() {
                None => return Err(SemError::UnexpectedEof),
                Some(c) if c == close => {
                    self.pos += 1;
                    return Ok(());
                }
                Some(_) => self.skip_form(depth + 1)?,
            }
        }
    }

    fn parse_file(&mut self, table: &mut SemanticsTable) -> Result<(), SemError> {
        let mut section: Option<SemSection> = None;
        while self.peek().is_some() {
            self.expect(b'(')?;
            let head = self.read_atom()?;
            if head == b"semantics" {
                let sec_atom = self.read_atom()?;
                let sec = match sec_atom {
                    b"rv64_imc" => SemSection::Rv64Imc,
                    b"rvy" => SemSection::Rvy,
                    b"cheriot" => SemSection::Cheriot,
                    _ => return Err(SemError::UnknownSection),
                };
                section = Some(sec);
                loop {
                    match self.peek() {
                        None => return Err(SemError::UnexpectedEof),
                        Some(b')') => {
                            self.pos += 1;
                            break;
                        }
                        Some(_) => self.skip_form(0)?,
                    }
                }
            } else if head == b"sem" {
                let sec = match section {
                    Some(s) => s,
                    None => return Err(SemError::MissingSection),
                };
                self.parse_sem_rule(table, sec)?;
            } else {
                return Err(SemError::UnexpectedForm);
            }
        }
        Ok(())
    }

    fn parse_sem_rule(
        &mut self,
        table: &mut SemanticsTable,
        section: SemSection,
    ) -> Result<(), SemError> {
        if table.rule_count >= MAX_RULES {
            return Err(SemError::TooManyRules);
        }
        let mnem_atom = self.read_atom()?;
        let name = match Name::new(mnem_atom) {
            Some(n) => n,
            None => return Err(SemError::NameTooLong),
        };
        let mut rule = SemRule::empty();
        rule.section = section;
        rule.name = name;

        self.expect(b'[')?;
        loop {
            match self.peek() {
                None => return Err(SemError::UnexpectedEof),
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                Some(_) => {
                    if rule.operand_count >= MAX_OPS {
                        return Err(SemError::TooManyOperands);
                    }
                    let op_atom = self.read_atom()?;
                    rule.operands[rule.operand_count] = match Name::new(op_atom) {
                        Some(n) => n,
                        None => return Err(SemError::NameTooLong),
                    };
                    rule.operand_count += 1;
                }
            }
        }

        let mut locals = LocalScope::empty();
        rule.body = self.parse_expr(table, &rule, &mut locals, 0)?;
        self.expect(b')')?;

        table.rules[table.rule_count] = rule;
        table.rule_count += 1;
        Ok(())
    }

    fn parse_expr(
        &mut self,
        table: &mut SemanticsTable,
        rule: &SemRule,
        locals: &mut LocalScope,
        depth: usize,
    ) -> Result<u16, SemError> {
        if depth >= MAX_DEPTH {
            return Err(SemError::DepthExceeded);
        }
        let b = match self.peek() {
            Some(b) => b,
            None => return Err(SemError::UnexpectedEof),
        };
        if b == b'(' {
            self.pos += 1;
            let head = self.read_atom()?;
            if head == b"let" {
                return self.parse_let(table, rule, locals, depth + 1);
            }
            if head == b"seq" {
                return self.parse_seq(table, rule, locals, depth + 1);
            }
            if head == b"when" {
                return self.parse_when(table, rule, locals, depth + 1);
            }
            let op = match SemOp::parse(head) {
                Some(o) => o,
                None => return Err(SemError::UnknownOperator),
            };
            let mut args = [0u16; MAX_ARGS];
            let mut count = 0usize;
            loop {
                match self.peek() {
                    None => return Err(SemError::UnexpectedEof),
                    Some(b')') => {
                        self.pos += 1;
                        break;
                    }
                    Some(_) => {
                        if count >= MAX_ARGS {
                            return Err(SemError::TooManyArgs);
                        }
                        args[count] = self.parse_expr(table, rule, locals, depth + 1)?;
                        count += 1;
                    }
                }
            }
            return table.alloc_node(SemNode::Call {
                op,
                args,
                count: count as u8,
            });
        }

        let atom = self.read_atom()?;
        let node = if atom.len() >= 2
            && (atom[0] == b'#' || atom[0] == b'0')
            && (atom[1] == b'x' || atom[1] == b'X')
        {
            let mut hex = &atom[2..];
            if !hex.is_empty() && hex[hex.len() - 1] == b'N' {
                hex = &hex[..hex.len() - 1];
            }
            SemNode::Int(parse_hex_u64(hex)?)
        } else if (atom[0] >= b'0' && atom[0] <= b'9')
            || (atom.len() >= 2 && atom[0] == b'-' && atom[1] >= b'0' && atom[1] <= b'9')
        {
            SemNode::Int(parse_dec_u64(atom)?)
        } else if atom == b"true" {
            SemNode::Bool(true)
        } else if atom == b"false" {
            SemNode::Bool(false)
        } else if atom[0] == b':' {
            match SemKeyword::parse(atom) {
                Some(kw) => SemNode::Keyword(kw),
                None => return Err(SemError::UnknownKeyword),
            }
        } else if atom == b"pc" {
            SemNode::Pc
        } else if atom == b"pcc" {
            SemNode::Pcc
        } else if let Some(slot) = locals.find(atom) {
            SemNode::Local(slot)
        } else if let Some(idx) = rule.operand_index(atom) {
            SemNode::Operand(idx as u8)
        } else if let Some(reg) = parse_fixed_reg(atom) {
            SemNode::FixedReg(reg)
        } else {
            return Err(SemError::UnknownSymbol);
        };
        table.alloc_node(node)
    }

    fn parse_let(
        &mut self,
        table: &mut SemanticsTable,
        rule: &SemRule,
        locals: &mut LocalScope,
        depth: usize,
    ) -> Result<u16, SemError> {
        self.expect(b'[')?;
        let saved_count = locals.count;
        let mut slots = [0u8; MAX_LOCALS];
        let mut vals = [0u16; MAX_LOCALS];
        let mut n = 0usize;
        loop {
            match self.peek() {
                None => return Err(SemError::UnexpectedEof),
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                Some(_) => {
                    if n >= MAX_LOCALS {
                        return Err(SemError::TooManyLocals);
                    }
                    let var_atom = self.read_atom()?;
                    let var_name = match Name::new(var_atom) {
                        Some(name) => name,
                        None => return Err(SemError::NameTooLong),
                    };
                    if self.peek() == Some(b']') {
                        return Err(SemError::BadLetBinding);
                    }
                    let val_node = self.parse_expr(table, rule, locals, depth + 1)?;
                    let slot = locals.push(var_name)?;
                    slots[n] = slot;
                    vals[n] = val_node;
                    n += 1;
                }
            }
        }
        let mut acc = self.parse_expr(table, rule, locals, depth + 1)?;
        self.expect(b')')?;
        locals.count = saved_count;

        let mut i = n;
        while i > 0 {
            i -= 1;
            acc = table.alloc_node(SemNode::Let {
                slot: slots[i],
                value: vals[i],
                body: acc,
            })?;
        }
        Ok(acc)
    }

    fn parse_seq(
        &mut self,
        table: &mut SemanticsTable,
        rule: &SemRule,
        locals: &mut LocalScope,
        depth: usize,
    ) -> Result<u16, SemError> {
        let mut items = [0u16; MAX_ARGS];
        let mut count = 0usize;
        loop {
            match self.peek() {
                None => return Err(SemError::UnexpectedEof),
                Some(b')') => {
                    self.pos += 1;
                    break;
                }
                Some(_) => {
                    if count >= MAX_ARGS {
                        return Err(SemError::TooManyArgs);
                    }
                    items[count] = self.parse_expr(table, rule, locals, depth + 1)?;
                    count += 1;
                }
            }
        }
        table.alloc_node(SemNode::Seq {
            items,
            count: count as u8,
        })
    }

    fn parse_when(
        &mut self,
        table: &mut SemanticsTable,
        rule: &SemRule,
        locals: &mut LocalScope,
        depth: usize,
    ) -> Result<u16, SemError> {
        let cond = self.parse_expr(table, rule, locals, depth + 1)?;
        let body = self.parse_expr(table, rule, locals, depth + 1)?;
        if self.peek() != Some(b')') {
            return Err(SemError::BadArity);
        }
        self.pos += 1;
        table.alloc_node(SemNode::When { cond, body })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StepTrap {
    Ecall,
    Ebreak,
    IllegalInstruction,
    Misaligned(u64),
    MemoryFault(u64),
    CapTag,
    CapSeal,
    CapPerm,
    CapBounds,
    TypeError,
    BadArity,
    DepthExceeded,
}

impl StepTrap {
    pub fn message(self) -> &'static [u8] {
        match self {
            StepTrap::Ecall => b"environment call",
            StepTrap::Ebreak => b"breakpoint",
            StepTrap::IllegalInstruction => b"illegal instruction",
            StepTrap::Misaligned(_) => b"misaligned address",
            StepTrap::MemoryFault(_) => b"address outside scratch memory window",
            StepTrap::CapTag => b"capability tag violation",
            StepTrap::CapSeal => b"capability seal violation",
            StepTrap::CapPerm => b"capability permission violation",
            StepTrap::CapBounds => b"capability bounds violation",
            StepTrap::TypeError => b"value type mismatch in semantics expression",
            StepTrap::BadArity => b"wrong argument count in semantics expression",
            StepTrap::DepthExceeded => b"evaluation depth exceeded",
        }
    }
}

#[derive(Clone, Copy)]
pub struct RefState {
    pub x: [u64; 32],
    pub pc: u64,
    pub xlen: u8,
    pub y_caps: [YCap; 32],
    pub ch_caps: [CheriotCap; 32],
    pub y_pcc: YCap,
    pub ch_pcc: CheriotCap,
    pub ch_scrs: [CheriotCap; 4],
    pub mem_base: u64,
    pub mem: [u8; MEM_WINDOW],
    pub mem_tags_y: [bool; MEM_WINDOW / 16],
    pub mem_tags_ch: [bool; MEM_WINDOW / 8],
    pub reservation: Option<u64>,
    pub mie: bool,
    pub zyhybrid: bool,
}

impl RefState {
    pub fn new_rv64(pc: u64, mem_base: u64) -> RefState {
        let mut y_pcc = YCap::root();
        y_pcc.address = pc;
        let mut ch_pcc = CheriotCap::executable_root();
        ch_pcc.address = pc as u32;
        RefState {
            x: [0; 32],
            pc,
            xlen: 64,
            y_caps: [YCap::null(); 32],
            ch_caps: [CheriotCap::null(); 32],
            y_pcc,
            ch_pcc,
            ch_scrs: [CheriotCap::null(); 4],
            mem_base,
            mem: [0; MEM_WINDOW],
            mem_tags_y: [false; MEM_WINDOW / 16],
            mem_tags_ch: [false; MEM_WINDOW / 8],
            reservation: None,
            mie: false,
            zyhybrid: false,
        }
    }

    pub fn new_rvy(pc: u64, mem_base: u64) -> RefState {
        RefState::new_rv64(pc, mem_base)
    }

    pub fn new_cheriot(pc: u64, mem_base: u64) -> RefState {
        let mut state = RefState::new_rv64(pc & 0xffff_ffff, mem_base & 0xffff_ffff);
        state.xlen = 32;
        state
    }

    fn mem_offset(&self, addr: u64, width: usize) -> Result<usize, StepTrap> {
        if addr < self.mem_base {
            return Err(StepTrap::MemoryFault(addr));
        }
        let off = addr - self.mem_base;
        if off > MEM_WINDOW as u64 || (off as usize) + width > MEM_WINDOW {
            return Err(StepTrap::MemoryFault(addr));
        }
        Ok(off as usize)
    }

    fn clear_tags_for_range(&mut self, off: usize, width: usize) {
        let end = off + width;
        let mut p = off;
        while p < end {
            self.mem_tags_y[p / 16] = false;
            self.mem_tags_ch[p / 8] = false;
            p += 1;
        }
    }

    pub fn read_mem_u8(&self, addr: u64) -> Result<u8, StepTrap> {
        let off = self.mem_offset(addr, 1)?;
        Ok(self.mem[off])
    }

    pub fn read_mem_u16(&self, addr: u64) -> Result<u16, StepTrap> {
        let off = self.mem_offset(addr, 2)?;
        Ok(u16::from_le_bytes([self.mem[off], self.mem[off + 1]]))
    }

    pub fn read_mem_u32(&self, addr: u64) -> Result<u32, StepTrap> {
        let off = self.mem_offset(addr, 4)?;
        Ok(u32::from_le_bytes([
            self.mem[off],
            self.mem[off + 1],
            self.mem[off + 2],
            self.mem[off + 3],
        ]))
    }

    pub fn read_mem_u64(&self, addr: u64) -> Result<u64, StepTrap> {
        let off = self.mem_offset(addr, 8)?;
        Ok(u64::from_le_bytes([
            self.mem[off],
            self.mem[off + 1],
            self.mem[off + 2],
            self.mem[off + 3],
            self.mem[off + 4],
            self.mem[off + 5],
            self.mem[off + 6],
            self.mem[off + 7],
        ]))
    }

    pub fn write_mem_u8(&mut self, addr: u64, val: u8) -> Result<(), StepTrap> {
        let off = self.mem_offset(addr, 1)?;
        self.mem[off] = val;
        self.clear_tags_for_range(off, 1);
        Ok(())
    }

    pub fn write_mem_u16(&mut self, addr: u64, val: u16) -> Result<(), StepTrap> {
        let off = self.mem_offset(addr, 2)?;
        let bytes = val.to_le_bytes();
        self.mem[off] = bytes[0];
        self.mem[off + 1] = bytes[1];
        self.clear_tags_for_range(off, 2);
        Ok(())
    }

    pub fn write_mem_u32(&mut self, addr: u64, val: u32) -> Result<(), StepTrap> {
        let off = self.mem_offset(addr, 4)?;
        let bytes = val.to_le_bytes();
        let mut i = 0;
        while i < 4 {
            self.mem[off + i] = bytes[i];
            i += 1;
        }
        self.clear_tags_for_range(off, 4);
        Ok(())
    }

    pub fn write_mem_u64(&mut self, addr: u64, val: u64) -> Result<(), StepTrap> {
        let off = self.mem_offset(addr, 8)?;
        let bytes = val.to_le_bytes();
        let mut i = 0;
        while i < 8 {
            self.mem[off + i] = bytes[i];
            i += 1;
        }
        self.clear_tags_for_range(off, 8);
        Ok(())
    }

    pub fn read_mem_y(&self, addr: u64) -> Result<YCap, StepTrap> {
        if addr & 15 != 0 {
            return Err(StepTrap::Misaligned(addr));
        }
        let off = self.mem_offset(addr, 16)?;
        let low = self.read_mem_u64(addr)?;
        let high = self.read_mem_u64(addr + 8)?;
        let tag = self.mem_tags_y[off / 16];
        Ok(YCap::from_parts(tag, high, low))
    }

    pub fn write_mem_y(&mut self, addr: u64, cap: YCap) -> Result<(), StepTrap> {
        if addr & 15 != 0 {
            return Err(StepTrap::Misaligned(addr));
        }
        let off = self.mem_offset(addr, 16)?;
        let lo = cap.address.to_le_bytes();
        let hi = cap.metadata.to_le_bytes();
        let mut i = 0;
        while i < 8 {
            self.mem[off + i] = lo[i];
            self.mem[off + 8 + i] = hi[i];
            i += 1;
        }
        self.mem_tags_y[off / 16] = cap.tag;
        self.mem_tags_ch[off / 8] = false;
        self.mem_tags_ch[off / 8 + 1] = false;
        Ok(())
    }

    pub fn read_mem_cheriot(&self, addr: u64) -> Result<CheriotCap, StepTrap> {
        if addr & 7 != 0 {
            return Err(StepTrap::Misaligned(addr));
        }
        let off = self.mem_offset(addr, 8)?;
        let bits = self.read_mem_u64(addr)?;
        let tag = self.mem_tags_ch[off / 8];
        Ok(CheriotCap::decode(tag, bits))
    }

    pub fn write_mem_cheriot(&mut self, addr: u64, cap: CheriotCap) -> Result<(), StepTrap> {
        if addr & 7 != 0 {
            return Err(StepTrap::Misaligned(addr));
        }
        let off = self.mem_offset(addr, 8)?;
        let bytes = cap.encode().to_le_bytes();
        let mut i = 0;
        while i < 8 {
            self.mem[off + i] = bytes[i];
            i += 1;
        }
        self.mem_tags_ch[off / 8] = cap.tag;
        self.mem_tags_y[off / 16] = false;
        Ok(())
    }

    fn read_x(&self, reg: usize) -> u64 {
        let idx = reg & 31;
        if idx == 0 {
            0
        } else {
            normalize_xlen(self.x[idx], self.xlen)
        }
    }

    fn write_x(&mut self, reg: usize, val: u64) {
        let idx = reg & 31;
        if idx == 0 {
            return;
        }
        let v = normalize_xlen(val, self.xlen);
        self.x[idx] = v;
        self.y_caps[idx] = YCap::from_parts(false, 0, v);
        self.ch_caps[idx] = CheriotCap::from_parts(false, 0, v);
    }

    fn read_y_reg(&self, reg: usize) -> YCap {
        let idx = reg & 31;
        if idx == 0 {
            YCap::null()
        } else {
            self.y_caps[idx]
        }
    }

    fn write_y_reg(&mut self, reg: usize, cap: YCap) {
        let idx = reg & 31;
        if idx == 0 {
            return;
        }
        self.y_caps[idx] = cap;
        self.x[idx] = cap.address;
    }

    fn read_ch_reg(&self, reg: usize) -> CheriotCap {
        let idx = reg & 31;
        if idx == 0 {
            CheriotCap::null()
        } else {
            self.ch_caps[idx]
        }
    }

    fn write_ch_reg(&mut self, reg: usize, cap: CheriotCap) {
        let idx = reg & 31;
        if idx == 0 {
            return;
        }
        self.ch_caps[idx] = cap;
        self.x[idx] = u64::from(cap.address);
    }

    fn current_y_pcc(&self) -> YCap {
        if self.y_pcc.address == self.pc {
            self.y_pcc
        } else {
            self.y_pcc.set_address_checked(self.pc, false)
        }
    }

    fn current_ch_pcc(&self) -> CheriotCap {
        let mut pcc = self.ch_pcc;
        pcc.address = self.pc as u32;
        pcc
    }
}

#[derive(Clone, Copy)]
enum Val {
    Unit,
    Int(u64),
    Bool(bool),
    Keyword(SemKeyword),
    YCap(YCap),
    ChCap(CheriotCap),
}

struct EvalCtx<'a> {
    section: SemSection,
    state: &'a mut RefState,
    operands: &'a [i64],
    locals: [Val; MAX_LOCALS],
    pc_written: bool,
}

fn normalize_xlen(val: u64, xlen: u8) -> u64 {
    if xlen == 32 { val & 0xffff_ffff } else { val }
}

fn expect_arity(count: u8, expected: u8) -> Result<(), StepTrap> {
    if count == expected {
        Ok(())
    } else {
        Err(StepTrap::BadArity)
    }
}

fn as_int(v: Val) -> Result<u64, StepTrap> {
    match v {
        Val::Int(n) => Ok(n),
        _ => Err(StepTrap::TypeError),
    }
}

fn as_bool(v: Val) -> Result<bool, StepTrap> {
    match v {
        Val::Bool(b) => Ok(b),
        Val::Int(n) => Ok(n != 0),
        _ => Err(StepTrap::TypeError),
    }
}

fn as_keyword(v: Val) -> Result<SemKeyword, StepTrap> {
    match v {
        Val::Keyword(k) => Ok(k),
        _ => Err(StepTrap::TypeError),
    }
}

fn as_y(v: Val) -> Result<YCap, StepTrap> {
    match v {
        Val::YCap(c) => Ok(c),
        _ => Err(StepTrap::TypeError),
    }
}

fn as_ch(v: Val) -> Result<CheriotCap, StepTrap> {
    match v {
        Val::ChCap(c) => Ok(c),
        _ => Err(StepTrap::TypeError),
    }
}

fn y_saturated(value: u128) -> u64 {
    if value >= Y_ADDRESS_LIMIT {
        u64::MAX
    } else {
        value as u64
    }
}

fn y_decode_bnds_uimm9(uimm9: u64) -> u64 {
    let immediate = (uimm9 as u32) & 0x1ff;
    let value = if immediate == 0 {
        0x1000
    } else if immediate >> 8 == 0 {
        immediate
    } else if immediate >> 5 == 0b1000 {
        (1 << 8) | ((immediate & 0xf) << 4) | (((immediate >> 4) & 1) << 3)
    } else {
        (((immediate >> 5) & 7) << 9) | ((immediate & 0x1f) << 4)
    };
    u64::from(value)
}

fn y_set_bounds(source: YCap, length: u64, exact: bool) -> YCap {
    let base = source.address;
    let top = u128::from(base) + u128::from(length);
    let inside = source.in_bounds_unwrapped(base, length);
    let result = source.set_bounds(base, top);
    let condition = !inside
        || (exact && !result.exact)
        || result.capability.is_malformed()
        || source.is_sealed();
    result.capability.cleared_if(condition)
}

fn y_set_bounds_round_down(source: YCap, length: u64) -> YCap {
    let base = source.address;
    let inside = source.in_bounds_unwrapped(base, length);
    let direct = source.set_bounds(base, u128::from(base) + u128::from(length));
    let changed = if direct.exact {
        direct.capability
    } else {
        let tz = base.trailing_zeros();
        let rounded_len: u64 = if tz < 3 {
            if length < 0x1000 { length } else { 0xfff }
        } else {
            let max_shift = tz.min(54);
            let leading = (length >> 13).leading_zeros() as i32 - 12;
            let exp = 52 - leading;
            let shift = if exp > 0 { (exp as u32) + 3 } else { 3 };
            if shift <= max_shift {
                let mask = !((1u64 << shift) - 1);
                length & mask
            } else {
                let max_len = 0x3ffu128 << max_shift;
                if max_len < u128::from(length) {
                    max_len as u64
                } else {
                    length
                }
            }
        };
        source
            .set_bounds(base, u128::from(base) + u128::from(rounded_len))
            .capability
    };
    let condition = !inside || changed.is_malformed() || source.is_sealed();
    changed.cleared_if(condition)
}

fn y_clear_perms(source: YCap, mask: u64) -> YCap {
    let unpacked = YPermissions::unpack(source.packed_permissions() & !mask);
    let changed = source
        .with_permissions(unpacked.permissions)
        .with_level(unpacked.level)
        .with_software_permissions(unpacked.software);
    let modified = changed.permission_bits() != source.permission_bits()
        || changed.software_permissions() != source.software_permissions();
    changed.cleared_if((source.is_sealed() && modified) || source.is_malformed())
}

fn y_check_auth(auth: YCap, addr: u64, need_read: bool, need_write: bool) -> Result<(), StepTrap> {
    if !auth.tag {
        return Err(StepTrap::CapTag);
    }
    if auth.is_malformed() || auth.is_sealed() {
        return Err(StepTrap::CapSeal);
    }
    let perms = auth.permissions();
    if (need_read && !perms.read) || (need_write && !perms.write) {
        return Err(StepTrap::CapPerm);
    }
    if !auth.in_bounds(addr, 16) {
        return Err(StepTrap::CapBounds);
    }
    if addr & 15 != 0 {
        return Err(StepTrap::Misaligned(addr));
    }
    Ok(())
}

fn y_loaded_strip(loaded: YCap, authority: YCap) -> YCap {
    let auth_perms = authority.permissions();
    let mut loaded = loaded.cleared_if(!auth_perms.capability);
    if loaded.tag && !auth_perms.load_global {
        loaded = loaded.with_level(0);
    }
    if loaded.permissions_malformed() {
        return loaded;
    }
    let unsealed = loaded.tag && !loaded.is_sealed();
    let clear_mutable = unsealed && !auth_perms.load_mutable;
    let clear_global = unsealed && !auth_perms.load_global;
    if clear_mutable || clear_global {
        let mut perms = loaded.permissions();
        perms.write &= !clear_mutable;
        perms.load_mutable &= !clear_mutable;
        perms.load_global &= !clear_global;
        loaded = loaded.with_permissions(perms);
    }
    loaded
}

fn y_stored_strip(value: YCap, authority: YCap) -> YCap {
    let perms = authority.permissions();
    let value = value.cleared_if(!perms.capability);
    value.cleared_if(!perms.store_local && value.level() == 0)
}

fn ch_check_auth(
    auth: CheriotCap,
    addr: u32,
    need_read: bool,
    need_write: bool,
    store_tag: bool,
) -> Result<(), StepTrap> {
    if !auth.tag {
        return Err(StepTrap::CapTag);
    }
    if auth.is_sealed() {
        return Err(StepTrap::CapSeal);
    }
    if (need_read && !auth.load)
        || (need_write && !auth.store)
        || (need_write && !auth.load_store_capability && store_tag)
    {
        return Err(StepTrap::CapPerm);
    }
    if !auth.in_bounds(addr, 8) {
        return Err(StepTrap::CapBounds);
    }
    if addr & 7 != 0 {
        return Err(StepTrap::Misaligned(u64::from(addr)));
    }
    Ok(())
}

fn ch_loaded_strip(mut loaded: CheriotCap, auth: CheriotCap) -> CheriotCap {
    if !auth.load_store_capability {
        loaded.tag = false;
    }
    if loaded.tag && !auth.load_global {
        loaded.global = false;
        if !loaded.is_sealed() {
            loaded.load_global = false;
        }
    }
    if loaded.tag && !auth.load_mutable && !loaded.is_sealed() {
        loaded.store = false;
        loaded.load_mutable = false;
    }
    loaded
}

fn ch_stored_strip(value: CheriotCap, auth: CheriotCap) -> CheriotCap {
    value.cleared_if(!auth.store_local && !value.global)
}

impl SemanticsTable {
    fn eval_arg(
        &self,
        args: &[u16; MAX_ARGS],
        idx: usize,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        self.eval_node(args[idx], ctx, depth + 1)
    }

    fn eval_arg_int(
        &self,
        args: &[u16; MAX_ARGS],
        idx: usize,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<u64, StepTrap> {
        as_int(self.eval_arg(args, idx, ctx, depth)?)
    }

    fn eval_arg_y(
        &self,
        args: &[u16; MAX_ARGS],
        idx: usize,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<YCap, StepTrap> {
        as_y(self.eval_arg(args, idx, ctx, depth)?)
    }

    fn eval_arg_ch(
        &self,
        args: &[u16; MAX_ARGS],
        idx: usize,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<CheriotCap, StepTrap> {
        as_ch(self.eval_arg(args, idx, ctx, depth)?)
    }

    fn eval_node(
        &self,
        node_idx: u16,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        if depth >= MAX_DEPTH {
            return Err(StepTrap::DepthExceeded);
        }
        let node = self.nodes[node_idx as usize];
        match node {
            SemNode::Int(v) => Ok(Val::Int(v)),
            SemNode::Bool(b) => Ok(Val::Bool(b)),
            SemNode::Keyword(kw) => Ok(Val::Keyword(kw)),
            SemNode::Pc => Ok(Val::Int(normalize_xlen(ctx.state.pc, ctx.state.xlen))),
            SemNode::Pcc => match ctx.section {
                SemSection::Rvy => Ok(Val::YCap(ctx.state.current_y_pcc())),
                SemSection::Cheriot => Ok(Val::ChCap(ctx.state.current_ch_pcc())),
                SemSection::Rv64Imc => Err(StepTrap::TypeError),
            },
            SemNode::FixedReg(r) => Ok(Val::Int(u64::from(r))),
            SemNode::Operand(i) => {
                let idx = i as usize;
                let v = if idx < ctx.operands.len() {
                    ctx.operands[idx] as u64
                } else {
                    0
                };
                Ok(Val::Int(v))
            }
            SemNode::Local(slot) => Ok(ctx.locals[slot as usize]),
            SemNode::Let { slot, value, body } => {
                let v = self.eval_node(value, ctx, depth + 1)?;
                let prev = ctx.locals[slot as usize];
                ctx.locals[slot as usize] = v;
                let res = self.eval_node(body, ctx, depth + 1);
                ctx.locals[slot as usize] = prev;
                res
            }
            SemNode::Seq { items, count } => {
                let mut last = Val::Unit;
                let mut i = 0;
                while i < count as usize {
                    last = self.eval_node(items[i], ctx, depth + 1)?;
                    i += 1;
                }
                Ok(last)
            }
            SemNode::When { cond, body } => {
                let c = as_bool(self.eval_node(cond, ctx, depth + 1)?)?;
                if c {
                    self.eval_node(body, ctx, depth + 1)
                } else {
                    Ok(Val::Unit)
                }
            }
            SemNode::Call { op, args, count } => self.eval_call(op, &args, count, ctx, depth),
        }
    }

    #[allow(clippy::manual_checked_ops)]
    fn eval_call(
        &self,
        op: SemOp,
        args: &[u16; MAX_ARGS],
        count: u8,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        match op {
            SemOp::Reg => {
                expect_arity(count, 1)?;
                let r = self.eval_arg_int(args, 0, ctx, depth)? as usize;
                Ok(Val::Int(ctx.state.read_x(r)))
            }
            SemOp::Set => {
                expect_arity(count, 2)?;
                let rd = self.eval_arg_int(args, 0, ctx, depth)? as usize;
                let v = self.eval_arg_int(args, 1, ctx, depth)?;
                ctx.state.write_x(rd, v);
                Ok(Val::Unit)
            }
            SemOp::Creg => {
                expect_arity(count, 1)?;
                let r = self.eval_arg_int(args, 0, ctx, depth)? as usize;
                match ctx.section {
                    SemSection::Rvy => Ok(Val::YCap(ctx.state.read_y_reg(r))),
                    SemSection::Cheriot => Ok(Val::ChCap(ctx.state.read_ch_reg(r))),
                    SemSection::Rv64Imc => Err(StepTrap::TypeError),
                }
            }
            SemOp::Cset => {
                expect_arity(count, 2)?;
                let cd = self.eval_arg_int(args, 0, ctx, depth)? as usize;
                let v = self.eval_arg(args, 1, ctx, depth)?;
                match v {
                    Val::YCap(cap) => ctx.state.write_y_reg(cd, cap),
                    Val::ChCap(cap) => ctx.state.write_ch_reg(cd, cap),
                    _ => return Err(StepTrap::TypeError),
                }
                Ok(Val::Unit)
            }
            SemOp::SetPc => {
                expect_arity(count, 1)?;
                let target = self.eval_arg_int(args, 0, ctx, depth)?;
                ctx.state.pc = normalize_xlen(target, ctx.state.xlen);
                ctx.pc_written = true;
                Ok(Val::Unit)
            }
            SemOp::SetPcc => {
                expect_arity(count, 1)?;
                let v = self.eval_arg(args, 0, ctx, depth)?;
                match v {
                    Val::YCap(cap) => {
                        ctx.state.y_pcc = cap;
                        ctx.state.pc = cap.address;
                        ctx.pc_written = true;
                        Ok(Val::Unit)
                    }
                    Val::ChCap(cap) => {
                        ctx.state.ch_pcc = cap;
                        ctx.state.pc = u64::from(cap.address);
                        ctx.pc_written = true;
                        Ok(Val::Unit)
                    }
                    _ => Err(StepTrap::TypeError),
                }
            }
            SemOp::SetPtrMode => {
                expect_arity(count, 1)?;
                let kw = as_keyword(self.eval_arg(args, 0, ctx, depth)?)?;
                let mode = match kw {
                    SemKeyword::Cap => PointerMode::Capability,
                    SemKeyword::Int => PointerMode::Integer,
                    _ => return Err(StepTrap::TypeError),
                };
                let pcc = ctx.state.current_y_pcc();
                if pcc.mode() != mode {
                    ctx.state.y_pcc = pcc.with_mode(mode);
                }
                Ok(Val::Unit)
            }
            SemOp::Nop => {
                expect_arity(count, 0)?;
                Ok(Val::Unit)
            }
            SemOp::Fence => {
                expect_arity(count, 3)?;
                let _ = self.eval_arg_int(args, 0, ctx, depth)?;
                let _ = self.eval_arg_int(args, 1, ctx, depth)?;
                let _ = self.eval_arg_int(args, 2, ctx, depth)?;
                Ok(Val::Unit)
            }
            SemOp::Trap => {
                expect_arity(count, 1)?;
                let kw = as_keyword(self.eval_arg(args, 0, ctx, depth)?)?;
                match kw {
                    SemKeyword::Ecall => Err(StepTrap::Ecall),
                    SemKeyword::Ebreak => Err(StepTrap::Ebreak),
                    _ => Err(StepTrap::IllegalInstruction),
                }
            }

            SemOp::Add64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a.wrapping_add(b)))
            }
            SemOp::Sub64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a.wrapping_sub(b)))
            }
            SemOp::Xor64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a ^ b))
            }
            SemOp::Or64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a | b))
            }
            SemOp::And64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a & b))
            }
            SemOp::Sll64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a.wrapping_shl((b & 0x3f) as u32)))
            }
            SemOp::Srl64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a.wrapping_shr((b & 0x3f) as u32)))
            }
            SemOp::Sra64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(
                    ((a as i64).wrapping_shr((b & 0x3f) as u32)) as u64,
                ))
            }
            SemOp::Add32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a.wrapping_add(b))))
            }
            SemOp::Sub32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a.wrapping_sub(b))))
            }
            SemOp::And32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a & b)))
            }
            SemOp::Sll32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a.wrapping_shl(b & 0x1f))))
            }
            SemOp::Srl32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a.wrapping_shr(b & 0x1f))))
            }
            SemOp::Sra32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as i32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a.wrapping_shr(b & 0x1f) as u32)))
            }
            SemOp::Slt => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as i64;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as i64;
                Ok(Val::Int(u64::from(a < b)))
            }
            SemOp::Sltu => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(u64::from(a < b)))
            }
            SemOp::Eq64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Bool(a == b))
            }
            SemOp::Ne64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Bool(a != b))
            }
            SemOp::Lt64s => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as i64;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as i64;
                Ok(Val::Bool(a < b))
            }
            SemOp::Ge64s => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as i64;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as i64;
                Ok(Val::Bool(a >= b))
            }
            SemOp::Lt64u => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Bool(a < b))
            }
            SemOp::Ge64u => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Bool(a >= b))
            }
            SemOp::Sext8 => {
                expect_arity(count, 1)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int((a as i8 as i64) as u64))
            }
            SemOp::Sext16 => {
                expect_arity(count, 1)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int((a as i16 as i64) as u64))
            }
            SemOp::Sext32 => {
                expect_arity(count, 1)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int((a as i32 as i64) as u64))
            }
            SemOp::Zext8 => {
                expect_arity(count, 1)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(a & 0xff))
            }
            SemOp::Zext16 => {
                expect_arity(count, 1)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(a & 0xffff))
            }
            SemOp::Zext32 => {
                expect_arity(count, 1)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(a & 0xffff_ffff))
            }

            _ => self.eval_call_mul_mem(op, args, count, ctx, depth),
        }
    }

    #[allow(clippy::manual_checked_ops)]
    fn eval_call_mul_mem(
        &self,
        op: SemOp,
        args: &[u16; MAX_ARGS],
        count: u8,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        match op {
            SemOp::Mul64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a.wrapping_mul(b)))
            }
            SemOp::Mulh64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as i64;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as i64;
                Ok(Val::Int(((i128::from(a) * i128::from(b)) >> 64) as u64))
            }
            SemOp::Mulhsu64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as i64;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(((i128::from(a) * i128::from(b)) >> 64) as u64))
            }
            SemOp::Mulhu64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(((u128::from(a) * u128::from(b)) >> 64) as u64))
            }
            SemOp::Div64s => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                let res = if b == 0 {
                    u64::MAX
                } else {
                    (a as i64).wrapping_div(b as i64) as u64
                };
                Ok(Val::Int(res))
            }
            SemOp::Div64u => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                let res = if b == 0 { u64::MAX } else { a / b };
                Ok(Val::Int(res))
            }
            SemOp::Rem64s => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                let res = if b == 0 {
                    a
                } else {
                    (a as i64).wrapping_rem(b as i64) as u64
                };
                Ok(Val::Int(res))
            }
            SemOp::Rem64u => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                let res = if b == 0 { a } else { a % b };
                Ok(Val::Int(res))
            }
            SemOp::Mul32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a.wrapping_mul(b))))
            }
            SemOp::Div32s => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let res = if b == 0 {
                    u32::MAX
                } else if a as i32 == i32::MIN && b as i32 == -1 {
                    i32::MIN as u32
                } else {
                    ((a as i32) / (b as i32)) as u32
                };
                Ok(Val::Int(u64::from(res)))
            }
            SemOp::Div32u => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let res = if b == 0 { u32::MAX } else { a / b };
                Ok(Val::Int(u64::from(res)))
            }
            SemOp::Rem32s => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let res = if b == 0 {
                    a
                } else if a as i32 == i32::MIN && b as i32 == -1 {
                    0u32
                } else {
                    ((a as i32) % (b as i32)) as u32
                };
                Ok(Val::Int(u64::from(res)))
            }
            SemOp::Rem32u => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let res = if b == 0 { a } else { a % b };
                Ok(Val::Int(u64::from(res)))
            }

            SemOp::Load8 => {
                expect_arity(count, 1)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(ctx.state.read_mem_u8(addr)?)))
            }
            SemOp::Load16 => {
                expect_arity(count, 1)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(ctx.state.read_mem_u16(addr)?)))
            }
            SemOp::Load32 => {
                expect_arity(count, 1)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(ctx.state.read_mem_u32(addr)?)))
            }
            SemOp::Load64 => {
                expect_arity(count, 1)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(ctx.state.read_mem_u64(addr)?))
            }
            SemOp::Store8 => {
                expect_arity(count, 2)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                let val = self.eval_arg_int(args, 1, ctx, depth)?;
                ctx.state.write_mem_u8(addr, val as u8)?;
                Ok(Val::Unit)
            }
            SemOp::Store16 => {
                expect_arity(count, 2)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                let val = self.eval_arg_int(args, 1, ctx, depth)?;
                ctx.state.write_mem_u16(addr, val as u16)?;
                Ok(Val::Unit)
            }
            SemOp::Store32 => {
                expect_arity(count, 2)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                let val = self.eval_arg_int(args, 1, ctx, depth)?;
                ctx.state.write_mem_u32(addr, val as u32)?;
                Ok(Val::Unit)
            }
            SemOp::Store64 => {
                expect_arity(count, 2)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                let val = self.eval_arg_int(args, 1, ctx, depth)?;
                ctx.state.write_mem_u64(addr, val)?;
                Ok(Val::Unit)
            }

            _ => self.eval_call_cap_y(op, args, count, ctx, depth),
        }
    }

    fn eval_call_cap_y(
        &self,
        op: SemOp,
        args: &[u16; MAX_ARGS],
        count: u8,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        match op {
            SemOp::CapIncAddr => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let delta = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::YCap(cap.increment_address(delta)))
            }
            SemOp::CapSetAddr => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let addr = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::YCap(cap.set_address_checked(addr, false)))
            }
            SemOp::CapAddr => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.address))
            }
            SemOp::CapSetBoundsExact => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let len = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::YCap(y_set_bounds(cap, len, true)))
            }
            SemOp::CapDecodeBndsUimm9 => {
                expect_arity(count, 1)?;
                let uimm9 = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(y_decode_bnds_uimm9(uimm9)))
            }
            SemOp::CapSetBoundsRound => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let len = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::YCap(y_set_bounds(cap, len, false)))
            }
            SemOp::CapSetBoundsRoundDown => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let len = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::YCap(y_set_bounds_round_down(cap, len)))
            }
            SemOp::CapReprMask => {
                expect_arity(count, 1)?;
                let len = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(YCap::representable_mask(len)))
            }
            SemOp::CapClearPerms => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let mask = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::YCap(y_clear_perms(cap, mask)))
            }
            SemOp::CapFromParts => {
                expect_arity(count, 3)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                let meta = self.eval_arg_int(args, 1, ctx, depth)?;
                let tag = as_bool(self.eval_arg(args, 2, ctx, depth)?)?;
                Ok(Val::YCap(YCap::from_parts(tag, meta, addr)))
            }
            SemOp::CapSealEntry => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let sealed = cap
                    .cleared_if(cap.is_sealed() || cap.is_malformed())
                    .sealed();
                Ok(Val::YCap(sealed))
            }
            SemOp::CapUnsealSentry => {
                expect_arity(count, 2)?;
                let authority = self.eval_arg_y(args, 0, ctx, depth)?;
                let source = self.eval_arg_y(args, 1, ctx, depth)?;
                let unsealed = source.unsealed();
                let tag = authority.tag
                    && unsealed.tag
                    && !authority.is_sealed()
                    && source.is_sealed()
                    && unsealed.is_subset_of(&authority);
                let mut result = unsealed;
                result.tag = tag;
                Ok(Val::YCap(result))
            }
            SemOp::CapBuild => {
                expect_arity(count, 2)?;
                let authority = self.eval_arg_y(args, 0, ctx, depth)?;
                let source = self.eval_arg_y(args, 1, ctx, depth)?;
                let reserved_mode = !ctx.state.zyhybrid && source.metadata & POINTER_MODE_BIT != 0;
                let tag = authority.tag
                    && !authority.is_sealed()
                    && source.is_subset_of(&authority)
                    && !reserved_mode;
                let mut result = source;
                result.tag = tag;
                Ok(Val::YCap(result))
            }
            SemOp::CapSetMode => {
                expect_arity(count, 2)?;
                let source = self.eval_arg_y(args, 0, ctx, depth)?;
                let mode_bit = self.eval_arg_int(args, 1, ctx, depth)?;
                let mode = if mode_bit & 1 == 1 {
                    PointerMode::Integer
                } else {
                    PointerMode::Capability
                };
                let condition = source.is_sealed() || source.is_malformed();
                let source = source.cleared_if(condition);
                let changed = if source.permissions().execute && !condition {
                    source.with_mode(mode)
                } else {
                    source
                };
                Ok(Val::YCap(changed))
            }
            _ => self.eval_call_cap_y_mem(op, args, count, ctx, depth),
        }
    }

    fn eval_call_cap_y_mem(
        &self,
        op: SemOp,
        args: &[u16; MAX_ARGS],
        count: u8,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        match op {
            SemOp::CapBase => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.base()))
            }
            SemOp::CapPerms => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.packed_permissions()))
            }
            SemOp::CapTop => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(y_saturated(cap.top())))
            }
            SemOp::CapLen => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(y_saturated(cap.length())))
            }
            SemOp::CapTag => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.tag)))
            }
            SemOp::CapType => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.is_sealed())))
            }
            SemOp::CapMode => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.mode() == PointerMode::Integer)))
            }
            SemOp::CapHigh => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.metadata))
            }
            SemOp::CapEqExact => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_y(args, 0, ctx, depth)?;
                let b = self.eval_arg_y(args, 1, ctx, depth)?;
                Ok(Val::Int(u64::from(a == b)))
            }
            SemOp::CapSubset => {
                expect_arity(count, 2)?;
                let first = self.eval_arg_y(args, 0, ctx, depth)?;
                let second = self.eval_arg_y(args, 1, ctx, depth)?;
                Ok(Val::Int(u64::from(
                    first.tag == second.tag && second.is_subset_of(&first),
                )))
            }
            SemOp::LoadCapY => {
                expect_arity(count, 2)?;
                let auth = self.eval_arg_y(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)?;
                let addr = auth.address.wrapping_add(imm);
                y_check_auth(auth, addr, true, false)?;
                let loaded = ctx.state.read_mem_y(addr)?;
                Ok(Val::YCap(y_loaded_strip(loaded, auth)))
            }
            SemOp::StoreCapY => {
                expect_arity(count, 3)?;
                let auth = self.eval_arg_y(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)?;
                let val = self.eval_arg_y(args, 2, ctx, depth)?;
                let addr = auth.address.wrapping_add(imm);
                y_check_auth(auth, addr, false, true)?;
                let stored = y_stored_strip(val, auth);
                ctx.state.write_mem_y(addr, stored)?;
                Ok(Val::Unit)
            }
            SemOp::LrCapY => {
                expect_arity(count, 3)?;
                let auth = self.eval_arg_y(args, 0, ctx, depth)?;
                let _aq = self.eval_arg_int(args, 1, ctx, depth)?;
                let _rl = self.eval_arg_int(args, 2, ctx, depth)?;
                let addr = auth.address;
                y_check_auth(auth, addr, true, false)?;
                let loaded = ctx.state.read_mem_y(addr)?;
                ctx.state.reservation = Some(addr >> 4);
                Ok(Val::YCap(y_loaded_strip(loaded, auth)))
            }
            SemOp::ScCapY => {
                expect_arity(count, 4)?;
                let auth = self.eval_arg_y(args, 0, ctx, depth)?;
                let val = self.eval_arg_y(args, 1, ctx, depth)?;
                let _aq = self.eval_arg_int(args, 2, ctx, depth)?;
                let _rl = self.eval_arg_int(args, 3, ctx, depth)?;
                let addr = auth.address;
                y_check_auth(auth, addr, false, true)?;
                let reserved = ctx.state.reservation == Some(addr >> 4);
                ctx.state.reservation = None;
                if !reserved {
                    return Ok(Val::Int(1));
                }
                let stored = y_stored_strip(val, auth);
                ctx.state.write_mem_y(addr, stored)?;
                Ok(Val::Int(0))
            }
            SemOp::AmoswapCapY => {
                expect_arity(count, 4)?;
                let auth = self.eval_arg_y(args, 0, ctx, depth)?;
                let val = self.eval_arg_y(args, 1, ctx, depth)?;
                let _aq = self.eval_arg_int(args, 2, ctx, depth)?;
                let _rl = self.eval_arg_int(args, 3, ctx, depth)?;
                let addr = auth.address;
                y_check_auth(auth, addr, true, true)?;
                let loaded = ctx.state.read_mem_y(addr)?;
                let stored = y_stored_strip(val, auth);
                ctx.state.write_mem_y(addr, stored)?;
                Ok(Val::YCap(y_loaded_strip(loaded, auth)))
            }
            SemOp::CapJumpRel => {
                expect_arity(count, 2)?;
                let pcc = self.eval_arg_y(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)?;
                let target = pcc.address.wrapping_add(imm);
                if target & 1 != 0 {
                    return Err(StepTrap::Misaligned(target));
                }
                Ok(Val::YCap(pcc.set_address_checked(target, false)))
            }
            SemOp::CapJumpInd => {
                expect_arity(count, 2)?;
                let target_cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)?;
                let target = target_cap.address.wrapping_add(imm) & !1;
                let next = if imm == 0 && target_cap.address & 1 == 0 {
                    target_cap.unsealed()
                } else {
                    target_cap
                };
                Ok(Val::YCap(next.set_address_checked(target, false)))
            }

            _ => self.eval_call_cheriot(op, args, count, ctx, depth),
        }
    }

    fn eval_call_cheriot(
        &self,
        op: SemOp,
        args: &[u16; MAX_ARGS],
        count: u8,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        match op {
            SemOp::CheriotPerms => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.permissions())))
            }
            SemOp::CheriotOtype => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.object_type)))
            }
            SemOp::CheriotBase => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.base()))
            }
            SemOp::CheriotLen => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.length().min(0xffff_ffff)))
            }
            SemOp::CheriotTag => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.tag)))
            }
            SemOp::CheriotAddr => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.address)))
            }
            SemOp::CheriotHigh => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.metadata()))
            }
            SemOp::CheriotTop => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.top().min(0xffff_ffff)))
            }
            SemOp::CheriotSubset => {
                expect_arity(count, 2)?;
                let outer = self.eval_arg_ch(args, 0, ctx, depth)?;
                let inner = self.eval_arg_ch(args, 1, ctx, depth)?;
                let outer_bounds = outer.bounds();
                let inner_bounds = inner.bounds();
                let subset = outer.tag == inner.tag
                    && inner_bounds.base >= outer_bounds.base
                    && inner_bounds.top <= outer_bounds.top
                    && inner.permissions() & outer.permissions() == inner.permissions();
                Ok(Val::Int(u64::from(subset)))
            }
            SemOp::CheriotEqExact => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_ch(args, 0, ctx, depth)?;
                let b = self.eval_arg_ch(args, 1, ctx, depth)?;
                Ok(Val::Int(u64::from(
                    a.tag == b.tag && a.encode() == b.encode(),
                )))
            }
            SemOp::CheriotClearTag => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::ChCap(cap.cleared_if(true)))
            }
            SemOp::CheriotSetAddr => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let addr = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let res = cap.cleared_if(cap.is_sealed()).set_address(addr);
                Ok(Val::ChCap(res.capability.cleared_if(!res.exact)))
            }
            SemOp::CheriotIncAddr => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let delta = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let addr = cap.address.wrapping_add(delta);
                let res = cap.cleared_if(cap.is_sealed()).set_address(addr);
                Ok(Val::ChCap(res.capability.cleared_if(!res.exact)))
            }
            SemOp::CheriotSetHigh => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let high = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::ChCap(CheriotCap::decode(
                    false,
                    (high << 32) | (cap.encode() & 0xffff_ffff),
                )))
            }
            SemOp::CheriotSetBounds => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let len = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let in_bounds = cap.in_bounds(cap.address, u64::from(len));
                let res = cap.cleared_if(cap.is_sealed()).set_bounds(cap.address, len);
                Ok(Val::ChCap(res.capability.cleared_if(!in_bounds)))
            }
            SemOp::CheriotSetBoundsExact => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let len = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let in_bounds = cap.in_bounds(cap.address, u64::from(len));
                let res = cap.cleared_if(cap.is_sealed()).set_bounds(cap.address, len);
                Ok(Val::ChCap(
                    res.capability.cleared_if(!(in_bounds && res.exact)),
                ))
            }
            SemOp::CheriotSetBoundsRoundDown => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let len = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let in_bounds = cap.in_bounds(cap.address, u64::from(len));
                let changed = cap
                    .cleared_if(cap.is_sealed())
                    .set_bounds_round_down(cap.address, len);
                Ok(Val::ChCap(changed.cleared_if(!in_bounds)))
            }
            SemOp::CheriotReprLen => {
                expect_arity(count, 1)?;
                let len = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(CheriotCap::representable_length(len))))
            }
            SemOp::CheriotReprMask => {
                expect_arity(count, 1)?;
                let len = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(CheriotCap::representable_mask(len))))
            }
            _ => self.eval_call_cheriot_mem(op, args, count, ctx, depth),
        }
    }

    fn eval_call_cheriot_mem(
        &self,
        op: SemOp,
        args: &[u16; MAX_ARGS],
        count: u8,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        match op {
            SemOp::CheriotAndPerms => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let mask = (self.eval_arg_int(args, 1, ctx, depth)? as u32) & 0xfff;
                let changed = cap
                    .cleared_if(cap.is_sealed() && (mask | 1) != 0xfff)
                    .with_permissions(cap.permissions() & mask);
                Ok(Val::ChCap(changed))
            }
            SemOp::CheriotSeal => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let auth = self.eval_arg_ch(args, 1, ctx, depth)?;
                let otype = auth.address;
                let bounds = auth.bounds();
                let permitted_type = if cap.execute {
                    otype >= 1 && otype <= 7
                } else {
                    otype >= 9 && otype <= 15
                };
                let permitted = auth.tag
                    && !auth.is_sealed()
                    && auth.seal
                    && u64::from(otype) >= bounds.base
                    && u64::from(otype) < bounds.top
                    && permitted_type;
                let changed = cap
                    .cleared_if(cap.is_sealed())
                    .sealed_as(otype & 0xf)
                    .cleared_if(!permitted);
                Ok(Val::ChCap(changed))
            }
            SemOp::CheriotUnseal => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let auth = self.eval_arg_ch(args, 1, ctx, depth)?;
                let permitted = auth.tag
                    && cap.is_sealed()
                    && !auth.is_sealed()
                    && auth.in_bounds(cap.object_type, 1)
                    && auth.unseal;
                let mut changed = cap.unsealed();
                changed.global = cap.global && auth.global;
                Ok(Val::ChCap(changed.cleared_if(!permitted)))
            }
            SemOp::CheriotScrRw => {
                expect_arity(count, 3)?;
                let scr = self.eval_arg_int(args, 0, ctx, depth)?;
                let cs1_idx = self.eval_arg_int(args, 1, ctx, depth)?;
                let mut val = self.eval_arg_ch(args, 2, ctx, depth)?;
                if scr < 28 || scr > 31 {
                    return Err(StepTrap::IllegalInstruction);
                }
                if !ctx.state.ch_pcc.access_system_registers {
                    return Err(StepTrap::CapPerm);
                }
                let slot = (scr - 28) as usize;
                let old = ctx.state.ch_scrs[slot];
                if cs1_idx != 0 {
                    match scr {
                        28 => {
                            let invalid = val.address & 3 != 0 || val.is_sealed() || !val.execute;
                            val.address &= !3;
                            ctx.state.ch_scrs[0] = val.cleared_if(invalid);
                        }
                        29 => ctx.state.ch_scrs[1] = val,
                        30 => ctx.state.ch_scrs[2] = val,
                        _ => {
                            let invalid = val.address & 1 != 0 || val.is_sealed() || !val.execute;
                            val.address &= !1;
                            ctx.state.ch_scrs[3] = val.cleared_if(invalid);
                        }
                    }
                }
                Ok(Val::ChCap(old))
            }
            SemOp::CheriotLink => {
                expect_arity(count, 3)?;
                let pcc = self.eval_arg_ch(args, 0, ctx, depth)?;
                let cd_idx = self.eval_arg_int(args, 1, ctx, depth)?;
                let offset = self.eval_arg_int(args, 2, ctx, depth)? as u32;
                let next_addr = pcc.address.wrapping_add(offset);
                let link = pcc.set_address(next_addr).capability;
                if cd_idx == 1 {
                    let otype = if ctx.state.mie { 5 } else { 4 };
                    Ok(Val::ChCap(link.sealed_as(otype)))
                } else {
                    Ok(Val::ChCap(link))
                }
            }
            SemOp::CheriotJumpRel => {
                expect_arity(count, 2)?;
                let pcc = self.eval_arg_ch(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let target = pcc.address.wrapping_add(imm);
                if target & 1 != 0 {
                    return Err(StepTrap::Misaligned(u64::from(target)));
                }
                let mut next = pcc;
                next.address = target;
                Ok(Val::ChCap(next))
            }
            SemOp::CheriotJumpInd => {
                expect_arity(count, 4)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let cd_idx = self.eval_arg_int(args, 1, ctx, depth)?;
                let cs1_idx = self.eval_arg_int(args, 2, ctx, depth)?;
                let imm = self.eval_arg_int(args, 3, ctx, depth)?;
                let allowed = if cd_idx == 0 && cs1_idx == 1 {
                    cap.backward_sentry()
                } else if cd_idx == 1 {
                    !cap.is_sealed() || cap.forward_sentry()
                } else {
                    !cap.is_sealed() || cap.forward_inherit_sentry()
                };
                if !cap.tag {
                    return Err(StepTrap::CapTag);
                }
                if (cap.is_sealed() && imm != 0) || !allowed {
                    return Err(StepTrap::CapSeal);
                }
                if !cap.execute {
                    return Err(StepTrap::CapPerm);
                }
                match cap.object_type {
                    2 | 4 => ctx.state.mie = false,
                    3 | 5 => ctx.state.mie = true,
                    _ => {}
                }
                let target = cap.address.wrapping_add(imm as u32) & !1;
                let mut next = cap.unsealed();
                next.address = target;
                Ok(Val::ChCap(next))
            }
            SemOp::LoadCapCheriot => {
                expect_arity(count, 2)?;
                let auth = self.eval_arg_ch(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let addr = auth.address.wrapping_add(imm);
                ch_check_auth(auth, addr, true, false, false)?;
                let loaded = ctx.state.read_mem_cheriot(u64::from(addr))?;
                Ok(Val::ChCap(ch_loaded_strip(loaded, auth)))
            }
            SemOp::StoreCapCheriot => {
                expect_arity(count, 3)?;
                let auth = self.eval_arg_ch(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let val = self.eval_arg_ch(args, 2, ctx, depth)?;
                let addr = auth.address.wrapping_add(imm);
                ch_check_auth(auth, addr, false, true, val.tag)?;
                let stored = ch_stored_strip(val, auth);
                ctx.state.write_mem_cheriot(u64::from(addr), stored)?;
                Ok(Val::Unit)
            }
            SemOp::LrCapCheriot => {
                expect_arity(count, 3)?;
                let auth = self.eval_arg_ch(args, 0, ctx, depth)?;
                let _aq = self.eval_arg_int(args, 1, ctx, depth)?;
                let _rl = self.eval_arg_int(args, 2, ctx, depth)?;
                let addr = auth.address;
                ch_check_auth(auth, addr, true, false, false)?;
                let loaded = ctx.state.read_mem_cheriot(u64::from(addr))?;
                ctx.state.reservation = Some(u64::from(addr) >> 3);
                Ok(Val::ChCap(ch_loaded_strip(loaded, auth)))
            }
            SemOp::ScCapCheriot => {
                expect_arity(count, 4)?;
                let auth = self.eval_arg_ch(args, 0, ctx, depth)?;
                let val = self.eval_arg_ch(args, 1, ctx, depth)?;
                let _aq = self.eval_arg_int(args, 2, ctx, depth)?;
                let _rl = self.eval_arg_int(args, 3, ctx, depth)?;
                let addr = auth.address;
                ch_check_auth(auth, addr, false, true, val.tag)?;
                let reserved = ctx.state.reservation == Some(u64::from(addr) >> 3);
                ctx.state.reservation = None;
                if !reserved {
                    return Ok(Val::Int(1));
                }
                let stored = ch_stored_strip(val, auth);
                ctx.state.write_mem_cheriot(u64::from(addr), stored)?;
                Ok(Val::Int(0))
            }
            SemOp::AmoswapCapCheriot => {
                expect_arity(count, 4)?;
                let auth = self.eval_arg_ch(args, 0, ctx, depth)?;
                let val = self.eval_arg_ch(args, 1, ctx, depth)?;
                let _aq = self.eval_arg_int(args, 2, ctx, depth)?;
                let _rl = self.eval_arg_int(args, 3, ctx, depth)?;
                let addr = auth.address;
                ch_check_auth(auth, addr, true, true, val.tag)?;
                let loaded = ctx.state.read_mem_cheriot(u64::from(addr))?;
                let stored = ch_stored_strip(val, auth);
                ctx.state.write_mem_cheriot(u64::from(addr), stored)?;
                Ok(Val::ChCap(ch_loaded_strip(loaded, auth)))
            }
            _ => Err(StepTrap::IllegalInstruction),
        }
    }
}
