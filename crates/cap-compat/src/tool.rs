// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::path::basename;

pub static NAMES: [(&[u8], Tool); 26] = [
    (b"ar", Tool::Ar),
    (b"as", Tool::As),
    (b"c++", Tool::Gxx),
    (b"cargo", Tool::Cargo),
    (b"cc", Tool::Gcc),
    (b"clang", Tool::Clang),
    (b"clang++", Tool::Clangxx),
    (b"g++", Tool::Gxx),
    (b"gcc", Tool::Gcc),
    (b"ld", Tool::Ld),
    (b"ld.bfd", Tool::Ld),
    (b"ld.lld", Tool::Ld),
    (b"llvm-ar", Tool::Ar),
    (b"llvm-nm", Tool::Nm),
    (b"llvm-objcopy", Tool::Objcopy),
    (b"llvm-objdump", Tool::Objdump),
    (b"llvm-ranlib", Tool::Ranlib),
    (b"llvm-readelf", Tool::Readelf),
    (b"llvm-strip", Tool::Strip),
    (b"nm", Tool::Nm),
    (b"objcopy", Tool::Objcopy),
    (b"objdump", Tool::Objdump),
    (b"ranlib", Tool::Ranlib),
    (b"readelf", Tool::Readelf),
    (b"rustc", Tool::Rustc),
    (b"strip", Tool::Strip),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Ar,
    As,
    Cargo,
    Gcc,
    Gxx,
    Clang,
    Clangxx,
    Ld,
    Nm,
    Objcopy,
    Objdump,
    Ranlib,
    Readelf,
    Rustc,
    Strip,
}

impl Tool {
    pub fn display_name(self, invoked: &[u8]) -> &'static [u8] {
        let base = basename(invoked);
        if base == b"cap-cc" {
            return b"cap-cc";
        }
        if base == b"cap-c++" {
            return b"cap-c++";
        }
        if base == b"cap-rustc" {
            return b"cap-rustc";
        }
        self.name()
    }

    pub fn from_name(name: &[u8]) -> Option<Tool> {
        let base = basename(name);
        let bare = if base.len() > 11 && &base[..11] == b"cap-compat-" {
            &base[11..]
        } else if base == b"cap-cc" {
            b"cc"
        } else if base == b"cap-c++" {
            b"c++"
        } else if base == b"cap-rustc" {
            b"rustc"
        } else {
            base
        };
        let mut k = 0;
        while k < NAMES.len() {
            if NAMES[k].0 == bare {
                return Some(NAMES[k].1);
            }
            k += 1;
        }
        if has_cross_prefix(bare) {
            let mut best_len = 0usize;
            let mut best: Option<Tool> = None;
            let mut j = 0;
            while j < NAMES.len() {
                let tool_name = NAMES[j].0;
                let n = tool_name.len();
                if bare.len() > n + 1
                    && bare[bare.len() - n - 1] == b'-'
                    && &bare[bare.len() - n..] == tool_name
                    && n > best_len
                {
                    best_len = n;
                    best = Some(NAMES[j].1);
                }
                j += 1;
            }
            return best;
        }
        None
    }

    pub fn is_clang(self) -> bool {
        match self {
            Tool::Clang | Tool::Clangxx => true,
            _ => false,
        }
    }

    pub fn is_compiler(self) -> bool {
        match self {
            Tool::Gcc | Tool::Gxx | Tool::Clang | Tool::Clangxx => true,
            _ => false,
        }
    }

    pub fn is_cxx(self) -> bool {
        match self {
            Tool::Gxx | Tool::Clangxx => true,
            _ => false,
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            Tool::Ar => b"cap-compat-ar",
            Tool::As => b"cap-compat-as",
            Tool::Cargo => b"cap-compat-cargo",
            Tool::Gcc => b"cap-compat-gcc",
            Tool::Gxx => b"cap-compat-g++",
            Tool::Clang => b"cap-compat-clang",
            Tool::Clangxx => b"cap-compat-clang++",
            Tool::Ld => b"cap-compat-ld",
            Tool::Nm => b"cap-compat-nm",
            Tool::Objcopy => b"cap-compat-objcopy",
            Tool::Objdump => b"cap-compat-objdump",
            Tool::Ranlib => b"cap-compat-ranlib",
            Tool::Readelf => b"cap-compat-readelf",
            Tool::Rustc => b"cap-compat-rustc",
            Tool::Strip => b"cap-compat-strip",
        }
    }
}

fn has_cross_prefix(name: &[u8]) -> bool {
    name.starts_with(b"riscv64-")
        || name.starts_with(b"riscv64c-")
        || name.starts_with(b"riscv64y-")
        || name.starts_with(b"riscv32-")
        || name.starts_with(b"riscv32c-")
        || name.starts_with(b"cheriot-")
}
