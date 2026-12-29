// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::text_buf::TextBuf;

use crate::tys::{count, element, put};

pub fn elide(params: &[u8]) -> Option<(usize, usize)> {
    let n = count(params);
    let mut found: Option<(usize, usize)> = None;
    let mut leases = 0;
    let mut k = 0;
    while k + 1 < n {
        let name = match element(params, k) {
            Some(p) => p,
            None => break,
        };
        let ty = match element(params, k + 1) {
            Some(p) => p,
            None => break,
        };
        let t = &params[ty.0..ty.1];
        if &params[name.0..name.1] == b"self" && head_is(t, b"lease") {
            return Some(name);
        }
        if holds_lease(t) {
            leases += 1;
            found = Some(name);
        }
        k += 2;
    }
    if leases == 1 { found } else { None }
}

pub fn head_is(text: &[u8], word: &[u8]) -> bool {
    !text.is_empty() && text[0] == b'(' && starts(&text[1..], word)
}

pub fn holds_lease(text: &[u8]) -> bool {
    if text == b"str" {
        return true;
    }
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if rest.starts_with(b"(lease")
            || rest.starts_with(b"(slice")
            || rest.starts_with(b"(str ")
            || rest.starts_with(b":region ")
            || rest.starts_with(b":from ")
        {
            return true;
        }
        i += 1;
    }
    false
}

pub fn lease_count(params: &[u8]) -> usize {
    let n = count(params);
    let mut leases = 0;
    let mut k = 0;
    while k + 1 < n {
        if let Some(ty) = element(params, k + 1)
            && holds_lease(&params[ty.0..ty.1])
        {
            leases += 1;
        }
        k += 2;
    }
    leases
}

pub fn region(text: &[u8], from: &[u8], include_slices: bool, w: &mut TextBuf) {
    if include_slices && text == b"str" && !from.is_empty() {
        put(w, b"(str :from ");
        put(w, from);
        put(w, b")");
        return;
    }
    if text.is_empty() || text[0] != b'(' && text[0] != b'[' {
        put(w, text);
        return;
    }
    let open = text[0];
    let close = if open == b'(' { b')' } else { b']' };
    let lease = open == b'('
        && (starts(&text[1..], b"lease")
            || (include_slices
                && (starts(&text[1..], b"slice")
                    || starts(&text[1..], b"slice-mut")
                    || starts(&text[1..], b"str"))));
    let mut named = false;
    put(w, &[open]);
    let n = count(text);
    let mut k = 0;
    let mut wrote = 0;
    while k < n {
        let (a, b) = match element(text, k) {
            Some(p) => p,
            None => break,
        };
        let part = &text[a..b];
        if part == b":region"
            && k + 1 < n
            && let Some((na, nb)) = element(text, k + 1)
            && &text[na..nb] == b"_"
        {
            if !from.is_empty() {
                if wrote > 0 {
                    put(w, b" ");
                }
                put(w, b":from ");
                put(w, from);
                wrote += 2;
                named = true;
            }
            k += 2;
            continue;
        }
        if wrote > 0 {
            put(w, b" ");
        }
        if part == b":region" || part == b":from" {
            named = true;
        }
        region(part, from, include_slices, w);
        wrote += 1;
        k += 1;
    }
    if lease && !named && !from.is_empty() {
        put(w, b" :from ");
        put(w, from);
    }
    put(w, &[close]);
}

fn starts(text: &[u8], word: &[u8]) -> bool {
    text.len() > word.len() && &text[..word.len()] == word && text[word.len()] == b' '
}
