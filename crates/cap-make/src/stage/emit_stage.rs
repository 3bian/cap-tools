// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::tool::PATH;
use cap_common::system::system::System;
use cap_common::text::path::{basename, dirname};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EmitStage {
    All,
    AsmOpt,
    Default,
    Lowered,
    None,
    Opt,
    Source,
}

impl EmitStage {
    pub fn parse(v: &[u8]) -> Option<EmitStage> {
        match v {
            b"all" => Some(EmitStage::All),
            b"asm-opt" => Some(EmitStage::AsmOpt),
            b"lowered" => Some(EmitStage::Lowered),
            b"opt" => Some(EmitStage::Opt),
            b"source" => Some(EmitStage::Source),
            _ => None,
        }
    }
}

pub fn isa_has_compressed(isa: &[u8]) -> bool {
    if isa.is_empty() {
        return true;
    }
    let mut end = isa.len();
    let mut i = 0;
    while i < isa.len() {
        if isa[i] == b'-' {
            end = i;
            break;
        }
        i += 1;
    }
    let core = &isa[..end];
    let mut base_end = core.len();
    i = 0;
    while i < core.len() {
        if core[i] == b'_' {
            base_end = i;
            break;
        }
        i += 1;
    }
    let start = if base_end >= 4
        && (core[0] == b'r' || core[0] == b'R')
        && (core[1] == b'v' || core[1] == b'V')
    {
        4
    } else {
        0
    };
    i = start;
    while i < base_end {
        if core[i] == b'c' || core[i] == b'C' {
            return true;
        }
        i += 1;
    }
    let mut pos = base_end;
    while pos < core.len() {
        if core[pos] == b'_' {
            pos += 1;
            let s = pos;
            while pos < core.len() && core[pos] != b'_' {
                pos += 1;
            }
            let ext = &core[s..pos];
            if ext.len() >= 3
                && (ext[0] == b'z' || ext[0] == b'Z')
                && (ext[1] == b'c' || ext[1] == b'C')
                && (ext[2] == b'a' || ext[2] == b'A' || ext[2] == b'y' || ext[2] == b'Y')
            {
                return true;
            }
        } else {
            pos += 1;
        }
    }
    false
}

pub fn lisp_dir_path(
    system: &mut System,
    dir: &[u8],
    key: &[u8],
    suffix: &[u8],
    out: &mut [u8; PATH],
) -> usize {
    let mut dlen = dir.len();
    while dlen > 1 && dir[dlen - 1] == b'/' {
        dlen -= 1;
    }
    if dlen == 0 || dlen + 1 >= PATH {
        return 0;
    }
    out[..dlen].copy_from_slice(&dir[..dlen]);
    let mut n = dlen;
    if out[n - 1] != b'/' {
        out[n] = b'/';
        n += 1;
    }
    let trimmed = strip_known_suffix(key);
    let mut i = 0usize;
    while i < trimmed.len()
        && (trimmed[i] == b'/'
            || (trimmed[i] == b'.' && i + 1 < trimmed.len() && trimmed[i + 1] == b'/'))
    {
        if trimmed[i] == b'/' {
            i += 1;
        } else {
            i += 2;
        }
    }
    let start_n = n;
    let mut wrote_any = false;
    while i < trimmed.len() {
        while i < trimmed.len() && trimmed[i] == b'/' {
            i += 1;
        }
        if i >= trimmed.len() {
            break;
        }
        let seg_start = i;
        while i < trimmed.len() && trimmed[i] != b'/' {
            i += 1;
        }
        let seg = &trimmed[seg_start..i];
        if seg == b"." {
            continue;
        }
        if wrote_any {
            if n + 1 >= PATH {
                return 0;
            }
            out[n] = b'/';
            n += 1;
        }
        let piece: &[u8] = if seg == b".." { b"_" } else { seg };
        if n + piece.len() >= PATH {
            return 0;
        }
        out[n..n + piece.len()].copy_from_slice(piece);
        n += piece.len();
        wrote_any = true;
    }
    if n == start_n {
        if n + 4 >= PATH {
            return 0;
        }
        out[n..n + 4].copy_from_slice(b"unit");
        n += 4;
    }
    if n + suffix.len() > PATH {
        return 0;
    }
    out[n..n + suffix.len()].copy_from_slice(suffix);
    n += suffix.len();
    let parent = dirname(&out[..n]);
    if !parent.is_empty() && parent != b"." {
        let _ = system.make_directory(parent);
    }
    n
}

pub fn lisp_sibling_path(base: &[u8], suffix: &[u8], out: &mut [u8; PATH]) -> usize {
    let stem = strip_known_suffix(base);
    let n = stem.len() + suffix.len();
    if n > PATH {
        return 0;
    }
    out[..stem.len()].copy_from_slice(stem);
    out[stem.len()..n].copy_from_slice(suffix);
    n
}

pub fn replace_suffix(path: &[u8], suffix: &[u8], out: &mut [u8; PATH]) -> usize {
    let base = basename(path);
    let mut dot = base.len();
    let mut i = base.len();
    while i > 0 {
        i -= 1;
        if base[i] == b'.' {
            dot = i;
            break;
        }
    }
    let n = dot + suffix.len();
    if n > PATH {
        return 0;
    }
    out[..dot].copy_from_slice(&base[..dot]);
    out[dot..n].copy_from_slice(suffix);
    n
}

pub fn strip_known_suffix(path: &[u8]) -> &[u8] {
    let base = basename(path);
    let dir_len = path.len() - base.len();
    let suffixes: [&[u8]; 17] = [
        b".s.opt.lisp",
        b".opt.lisp",
        b".s.lisp",
        b".cap.o",
        b".lisp",
        b".rlib",
        b".obj",
        b".cpp",
        b".cxx",
        b".c++",
        b".cc",
        b".sx",
        b".o",
        b".s",
        b".S",
        b".c",
        b".i",
    ];
    let mut k = 0;
    while k < suffixes.len() {
        let s = suffixes[k];
        if base.len() > s.len() && &base[base.len() - s.len()..] == s {
            return &path[..dir_len + base.len() - s.len()];
        }
        k += 1;
    }
    if base.len() > 2 && (&base[base.len() - 2..] == b".h" || &base[base.len() - 2..] == b".C") {
        return &path[..dir_len + base.len() - 2];
    }
    path
}
