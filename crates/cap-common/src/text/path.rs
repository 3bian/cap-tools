// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub fn concat(parts: &[&[u8]], out: &mut [u8]) -> Option<usize> {
    let mut n = 0;
    let mut k = 0;
    while k < parts.len() {
        let p = parts[k];
        if n + p.len() > out.len() {
            return None;
        }
        out[n..n + p.len()].copy_from_slice(p);
        n += p.len();
        k += 1;
    }
    Some(n)
}

pub fn join(directory: &[u8], name: &[u8], out: &mut [u8]) -> Option<usize> {
    if directory.is_empty() {
        return concat(&[name], out);
    }
    if directory.ends_with(b"/") {
        return concat(&[directory, name], out);
    }
    concat(&[directory, b"/", name], out)
}

pub fn basename(path: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut i = 0;
    while i < path.len() {
        if path[i] == b'/' {
            start = i + 1;
        }
        i += 1;
    }
    &path[start..]
}

pub fn dirname(path: &[u8]) -> &[u8] {
    let mut end = 0;
    let mut found = false;
    let mut i = 0;
    while i < path.len() {
        if path[i] == b'/' {
            end = i;
            found = true;
        }
        i += 1;
    }
    if !found {
        return b".";
    }
    if end == 0 {
        return b"/";
    }
    &path[..end]
}

pub fn common_segments(a: &[u8], b: &[u8]) -> (u32, usize) {
    let mut common = 0u32;
    let mut end = 0;
    let mut i = 0;
    if a.is_empty() || b.is_empty() {
        return (0, 0);
    }
    loop {
        let a_end = i == a.len() || a[i] == b'.';
        let b_end = i == b.len() || b[i] == b'.';
        if a_end && b_end {
            if a[end..i] != b[end..i] {
                break;
            }
            common += 1;
            end = i + 1;
            if i == a.len() || i == b.len() {
                break;
            }
        } else if a_end || b_end || a[i] != b[i] {
            break;
        }
        i += 1;
    }
    (common, end)
}

pub fn segments(name: &[u8]) -> u32 {
    if name.is_empty() {
        return 0;
    }
    let mut n = 1;
    let mut i = 0;
    while i < name.len() {
        if name[i] == b'.' {
            n += 1;
        }
        i += 1;
    }
    n
}
