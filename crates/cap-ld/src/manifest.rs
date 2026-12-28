// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::form_index::FormIndex;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;
use cap_common::text::path::{basename, concat, dirname};
use cap_common::text::sha1::Sha1;
use cap_common::window::input::Input;

use crate::linker::{Linker, NAME, NONE, Stop};
use crate::object::Object;
use crate::options::PATH;

fn strip_obj_suffix(path: &[u8]) -> &[u8] {
    let base = basename(path);
    let dir_len = path.len() - base.len();
    let suffixes: [&[u8]; 4] = [b".cap.o", b".obj", b".rlib", b".o"];
    let mut k = 0;
    while k < suffixes.len() {
        let s = suffixes[k];
        if base.len() > s.len() && &base[base.len() - s.len()..] == s {
            return &path[..dir_len + base.len() - s.len()];
        }
        k += 1;
    }
    path
}

fn sibling_path(path: &[u8], suffix: &[u8], out: &mut [u8; PATH]) -> usize {
    let stem = strip_obj_suffix(path);
    let n = stem.len() + suffix.len();
    if n > PATH {
        return 0;
    }
    out[..stem.len()].copy_from_slice(stem);
    out[stem.len()..n].copy_from_slice(suffix);
    n
}

fn mirror_path(dir: &[u8], key: &[u8], suffix: &[u8], out: &mut [u8; PATH]) -> usize {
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
    let trimmed = strip_obj_suffix(key);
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
    n + suffix.len()
}

fn find_companion(
    system: &mut System,
    obj: &[u8],
    lisp_dir: &[u8],
    suffix: &[u8],
    out: &mut [u8; PATH],
) -> usize {
    let n = sibling_path(obj, suffix, out);
    if n > 0 && system.size(&out[..n]).is_ok() {
        return n;
    }
    if !lisp_dir.is_empty() {
        let m = mirror_path(lisp_dir, obj, suffix, out);
        if m > 0 && system.size(&out[..m]).is_ok() {
            return m;
        }
    }
    0
}

fn file_sha1_hex(system: &mut System, path: &[u8], hex: &mut [u8; 40]) -> bool {
    let file = match system.open(path, Access::Read) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut h = Sha1::new();
    let mut buf = [0u8; 16384];
    loop {
        match system.read(file, &mut buf) {
            Ok(0) => break,
            Ok(n) => h.update(&buf[..n]),
            Err(_) => {
                system.close(file);
                return false;
            }
        }
    }
    system.close(file);
    let digest = h.finish();
    let digits = b"0123456789abcdef";
    let mut i = 0;
    while i < 20 {
        hex[i * 2] = digits[(digest[i] >> 4) as usize];
        hex[i * 2 + 1] = digits[(digest[i] & 0x0f) as usize];
        i += 1;
    }
    true
}

fn write_str(system: &mut System, f: File, s: &[u8]) -> bool {
    if system.write(f, b"\"").is_err() {
        return false;
    }
    let mut i = 0;
    while i < s.len() {
        let b = s[i];
        let res = if b == b'"' {
            system.write(f, b"\\\"")
        } else if b == b'\\' {
            system.write(f, b"\\\\")
        } else if b == b'\n' {
            system.write(f, b"\\n")
        } else if b == b'\r' {
            system.write(f, b"\\r")
        } else if b == b'\t' {
            system.write(f, b"\\t")
        } else {
            system.write(f, &s[i..i + 1])
        };
        if res.is_err() {
            return false;
        }
        i += 1;
    }
    system.write(f, b"\"").is_ok()
}

fn write_kv_str(system: &mut System, f: File, indent: &[u8], key: &[u8], val: &[u8]) -> bool {
    system.write(f, indent).is_ok()
        && system.write(f, key).is_ok()
        && system.write(f, b" ").is_ok()
        && write_str(system, f, val)
        && system.write(f, b"\n").is_ok()
}

fn inspect_cap_lisp(linker: &mut Linker, o: &Object) -> (bool, u64) {
    let reader = match linker.reader(o) {
        Ok(r) => r,
        Err(_) => return (false, 0),
    };
    let names = match linker.elf_section(o, &reader, o.names) {
        Ok(s) => s,
        Err(_) => return (false, 0),
    };
    let mut i = 1u32;
    while i < o.section_count {
        if let Ok(sec) = linker.elf_section(o, &reader, i) {
            let mut nb = [0u8; NAME];
            if let Ok(nl) = linker.elf_name(o, &reader, &names, sec.name, &mut nb)
                && &nb[..nl] == b".cap.lisp"
                && sec.size > 0
            {
                return (true, sec.size);
            }
        }
        i += 1;
    }
    (false, 0)
}

fn count_lisp_forms(system: &mut System, path: &[u8], dir: &[u8], pages: u32) -> Option<u64> {
    let fd = system.open(path, Access::Read).ok()?;
    let mut input = match Input::new(system, fd, None, pages) {
        Ok(i) => i,
        Err(_) => {
            system.close(fd);
            return None;
        }
    };
    let res = match FormIndex::build(system, &mut input, dir) {
        Ok(mut idx) => {
            let count = idx.count();
            idx.finish(system);
            Some(count)
        }
        Err(_) => None,
    };
    input.finish();
    system.close(fd);
    res
}

pub fn write_build_manifest(linker: &mut Linker, output: &[u8]) -> Result<(), Stop> {
    let mut ldir = [0u8; PATH];
    let llen = linker.options.lisp_dir_length;
    ldir[..llen].copy_from_slice(&linker.options.lisp_dir[..llen]);
    let lisp_dir = &ldir[..llen];

    let keys: [(&[u8], &[u8]); 5] = [
        (b":source-lisp", b".lisp"),
        (b":opt-lisp", b".opt.lisp"),
        (b":lowered-lisp", b".s.lisp"),
        (b":asm-opt-lisp", b".s.opt.lisp"),
        (b":facts", b".facts"),
    ];
    let obj_count = linker.objects.length() as u32;
    let mut mpath = [0u8; PATH];
    let mlen = if linker.options.build_manifest_length > 0 {
        let n = linker.options.build_manifest_length;
        mpath[..n].copy_from_slice(&linker.options.build_manifest[..n]);
        n
    } else if !linker.options.no_lisp
        && linker.options.image != crate::image::Image::Relocatable
        && dirname(output) != b"/dev"
    {
        let mut any_companion = false;
        let mut idx = 0u32;
        while idx < obj_count && !any_companion {
            let o = match linker.object(idx) {
                Ok(o) => o,
                Err(_) => {
                    idx += 1;
                    continue;
                }
            };
            idx += 1;
            if o.member == 0 {
                let mut obj = [0u8; PATH];
                let on = linker.options.input(&mut linker.system, o.file, &mut obj);
                if on > 0 {
                    let mut ki = 0;
                    while ki < keys.len() {
                        let mut cbuf = [0u8; PATH];
                        if find_companion(
                            &mut linker.system,
                            &obj[..on],
                            lisp_dir,
                            keys[ki].1,
                            &mut cbuf,
                        ) > 0
                        {
                            any_companion = true;
                            break;
                        }
                        ki += 1;
                    }
                }
            }
            if !any_companion {
                let (has_cap, _) = inspect_cap_lisp(linker, &o);
                if has_cap {
                    any_companion = true;
                }
            }
        }
        if !any_companion && linker.layout.needed_count > 0 {
            let mut si = 0usize;
            while si < linker.layout.needed_count && !any_companion {
                let file_idx = linker.layout.needed_files[si];
                si += 1;
                if file_idx != NONE {
                    let mut pbuf = [0u8; PATH];
                    let pn = linker.options.input(&mut linker.system, file_idx, &mut pbuf);
                    if pn > 0 {
                        let mut sm = [0u8; PATH];
                        if let Some(smn) = concat(&[&pbuf[..pn], b".build.lisp"], &mut sm)
                            && linker.system.size(&sm[..smn]).is_ok()
                        {
                            any_companion = true;
                        }
                    }
                }
            }
        }
        if !any_companion {
            return Ok(());
        }
        match concat(&[output, b".build.lisp"], &mut mpath) {
            Some(n) => n,
            None => return Ok(()),
        }
    } else {
        return Ok(());
    };
    let manifest_path = &mpath[..mlen];
    let parent = dirname(manifest_path);
    if !parent.is_empty() && parent != b"." {
        let _ = linker.system.make_directory(parent);
    }

    let mut entry = [0u8; 1024];
    let elen = linker.options.entry_length;
    entry[..elen].copy_from_slice(&linker.options.entry[..elen]);
    let mut caps = [0u8; crate::object::CAPABILITIES];
    let clen = linker.cheri_length;
    caps[..clen].copy_from_slice(&linker.cheri[..clen]);
    let bits = linker.bits;
    let dir_buf = linker.dir();
    let dir_len = linker.directory_length;
    let pages = linker.pages;

    let mut out_hex = [0u8; 40];
    let has_out_sha = file_sha1_hex(&mut linker.system, output, &mut out_hex);

    let f = match linker.system.open(manifest_path, Access::Write) {
        Ok(file) => file,
        Err(_) => {
            return Err(linker.error(b"C006", &[manifest_path, b": cannot be written"]));
        }
    };
    let mut ok = linker.system.write(f, b"(build-manifest\n  {:version 1\n").is_ok();
    ok = ok && write_kv_str(&mut linker.system, f, b"   ", b":output", output);
    ok = ok && write_kv_str(&mut linker.system, f, b"   ", b":entry", &entry[..elen]);
    if bits > 0 {
        let mut bb = [0u8; 20];
        let bn = decimal(bits as u64, &mut bb);
        ok = ok
            && linker.system.write(f, b"   :bits ").is_ok()
            && linker.system.write(f, &bb[..bn]).is_ok()
            && linker.system.write(f, b"\n").is_ok();
    }
    if clen > 0 {
        ok = ok && write_kv_str(&mut linker.system, f, b"   ", b":capabilities", &caps[..clen]);
    }
    if !lisp_dir.is_empty() {
        ok = ok && write_kv_str(&mut linker.system, f, b"   ", b":lisp-dir", lisp_dir);
    }
    if has_out_sha {
        ok = ok && write_kv_str(&mut linker.system, f, b"   ", b":sha1", &out_hex);
    }
    ok = ok && linker.system.write(f, b"   :units\n   [").is_ok();
    let mut idx = 0u32;
    let mut wrote_units = 0u32;
    while idx < obj_count && ok {
        let o = match linker.object(idx) {
            Ok(o) => o,
            Err(_) => {
                idx += 1;
                continue;
            }
        };
        idx += 1;
        let (has_cap_lisp, cap_lisp_size) = inspect_cap_lisp(linker, &o);
        if wrote_units > 0 {
            ok = ok && linker.system.write(f, b"\n    ").is_ok();
        }
        wrote_units += 1;
        if o.member != 0 {
            // Regular archive member (`!<arch>\n`) - record archive, member name, and `.cap.lisp` presence.
            let mut full = [0u8; NAME];
            let fl = linker.object_name(&o, &mut full);
            let mut ar = [0u8; PATH];
            let arl = linker.options.input(&mut linker.system, o.file, &mut ar);
            let mut mem = [0u8; NAME];
            let mut ml = 0usize;
            while ml < o.name_length as usize && ml < mem.len() {
                match linker.texts.get(&mut linker.system, o.name + ml as u64) {
                    Ok(b) => mem[ml] = b,
                    Err(_) => break,
                }
                ml += 1;
            }
            ok = ok && linker.system.write(f, b"{:object ").is_ok();
            ok = ok && write_str(&mut linker.system, f, &full[..fl]);
            ok = ok && linker.system.write(f, b"\n     :archive ").is_ok();
            ok = ok && write_str(&mut linker.system, f, &ar[..arl]);
            ok = ok && linker.system.write(f, b"\n     :archive-kind :regular").is_ok();
            ok = ok && linker.system.write(f, b"\n     :member ").is_ok();
            ok = ok && write_str(&mut linker.system, f, &mem[..ml]);
            ok = ok
                && linker
                    .system
                    .write(
                        f,
                        if has_cap_lisp {
                            b"\n     :has-cap-lisp true"
                        } else {
                            b"\n     :has-cap-lisp false"
                        },
                    )
                    .is_ok();
            if has_cap_lisp {
                let mut sb = [0u8; 20];
                let sn = decimal(cap_lisp_size, &mut sb);
                ok = ok
                    && linker.system.write(f, b"\n     :cap-lisp-size ").is_ok()
                    && linker.system.write(f, &sb[..sn]).is_ok();
            }
            ok = ok && linker.system.write(f, b"}").is_ok();
            continue;
        }
        // Direct `.o` or pulled thin (`!<thin>\n`) archive member
        let mut obj = [0u8; PATH];
        let on = linker.options.input(&mut linker.system, o.file, &mut obj);
        let obj_path = &obj[..on];
        ok = ok && linker.system.write(f, b"{:object ").is_ok();
        ok = ok && write_str(&mut linker.system, f, obj_path);
        if o.archive_file != NONE {
            let mut ar = [0u8; PATH];
            let arl = linker
                .options
                .input(&mut linker.system, o.archive_file, &mut ar);
            ok = ok && linker.system.write(f, b"\n     :archive ").is_ok();
            ok = ok && write_str(&mut linker.system, f, &ar[..arl]);
            ok = ok && linker.system.write(f, b"\n     :archive-kind :thin").is_ok();
        }
        let mut uhex = [0u8; 40];
        if file_sha1_hex(&mut linker.system, obj_path, &mut uhex) {
            ok = ok && linker.system.write(f, b"\n     :sha1 ").is_ok();
            ok = ok && write_str(&mut linker.system, f, &uhex);
        }
        let mut ki = 0;
        let mut source_lisp_path = [0u8; PATH];
        let mut source_lisp_len = 0usize;
        while ki < keys.len() && ok {
            let mut cbuf = [0u8; PATH];
            let cn = find_companion(&mut linker.system, obj_path, lisp_dir, keys[ki].1, &mut cbuf);
            if cn > 0 {
                ok = ok
                    && linker.system.write(f, b"\n     ").is_ok()
                    && linker.system.write(f, keys[ki].0).is_ok()
                    && linker.system.write(f, b" ").is_ok()
                    && write_str(&mut linker.system, f, &cbuf[..cn]);
                if ki == 0 {
                    source_lisp_path[..cn].copy_from_slice(&cbuf[..cn]);
                    source_lisp_len = cn;
                }
            }
            ki += 1;
        }
        if source_lisp_len > 0
            && let Some(forms) = count_lisp_forms(
                &mut linker.system,
                &source_lisp_path[..source_lisp_len],
                &dir_buf[..dir_len],
                pages,
            )
        {
            let mut fb = [0u8; 20];
            let fn_len = decimal(forms, &mut fb);
            ok = ok
                && linker.system.write(f, b"\n     :forms ").is_ok()
                && linker.system.write(f, &fb[..fn_len]).is_ok();
        }
        if has_cap_lisp {
            let mut sb = [0u8; 20];
            let sn = decimal(cap_lisp_size, &mut sb);
            ok = ok
                && linker.system.write(f, b"\n     :has-cap-lisp true\n     :cap-lisp-size ").is_ok()
                && linker.system.write(f, &sb[..sn]).is_ok();
        }
        ok = ok && linker.system.write(f, b"}").is_ok();
    }
    ok = ok && linker.system.write(f, b"]").is_ok();
    let needed_count = linker.layout.needed_count;
    if needed_count > 0 && ok {
        ok = ok && linker.system.write(f, b"\n   :shared-libs\n   [").is_ok();
        let mut si = 0usize;
        while si < needed_count && ok {
            if si > 0 {
                ok = ok && linker.system.write(f, b"\n    ").is_ok();
            }
            let slen = linker.layout.needed_lengths[si] as usize;
            let mut sname = [0u8; 128];
            sname[..slen].copy_from_slice(&linker.layout.needed_names[si][..slen]);
            let file_idx = linker.layout.needed_files[si];
            let mut lib_path = [0u8; PATH];
            let lpn = if file_idx != NONE {
                linker
                    .options
                    .input(&mut linker.system, file_idx, &mut lib_path)
            } else {
                0
            };
            ok = ok && linker.system.write(f, b"{:soname ").is_ok();
            ok = ok && write_str(&mut linker.system, f, &sname[..slen]);
            if lpn > 0 {
                ok = ok && linker.system.write(f, b"\n     :path ").is_ok();
                ok = ok && write_str(&mut linker.system, f, &lib_path[..lpn]);
                let mut shex = [0u8; 40];
                if file_sha1_hex(&mut linker.system, &lib_path[..lpn], &mut shex) {
                    ok = ok && linker.system.write(f, b"\n     :sha1 ").is_ok();
                    ok = ok && write_str(&mut linker.system, f, &shex);
                }
                let mut sm = [0u8; PATH];
                if let Some(smn) = concat(&[&lib_path[..lpn], b".build.lisp"], &mut sm)
                    && linker.system.size(&sm[..smn]).is_ok()
                {
                    ok = ok && linker.system.write(f, b"\n     :manifest ").is_ok();
                    ok = ok && write_str(&mut linker.system, f, &sm[..smn]);
                }
            }
            ok = ok && linker.system.write(f, b"}").is_ok();
            si += 1;
        }
        ok = ok && linker.system.write(f, b"]").is_ok();
    }
    ok = ok && linker.system.write(f, b"})\n").is_ok();
    linker.system.close(f);
    if !ok {
        let _ = linker.system.remove(manifest_path);
        return Err(linker.error(b"C006", &[manifest_path, b": cannot be written"]));
    }
    Ok(())
}
