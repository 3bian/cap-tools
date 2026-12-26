// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::words::Words;
use cap_common::system::system::System;
use cap_common::text::hash::of_file;
use cap_common::text::number::decimal;

use crate::build::status;
use crate::cache::Key;
use crate::options::Options;
use crate::tool::Tool;

const POLL_NS: u64 = 200_000_000;

pub fn collect_files(system: &mut System, o: &Options, tool: &Tool, out: &mut Words) {
    if o.crate_type_length > 0 {
        crate::rust_crate::list_files(system, o, tool, out);
    } else {
        let mut i = 0;
        while i < o.inputs.count() {
            let _ = out.add(o.inputs.get(i));
            i += 1;
        }
    }
    let mut ci = 1;
    while ci < o.contracts.count() {
        let _ = out.add(o.contracts.get(ci));
        ci += 2;
    }
}

pub fn fingerprint(system: &mut System, files: &Words) -> (u64, u64) {
    let mut k = Key::new(b"watch");
    k.add_u64(files.count() as u64);
    let mut i = 0;
    while i < files.count() {
        let p = files.get(i);
        k.add_bytes(b"p", p);
        match of_file(system, p) {
            Some((len, hash)) => {
                k.add_u64(1);
                k.add_u64(len);
                k.add_u64(hash);
            }
            None => {
                k.add_u64(0);
            }
        }
        i += 1;
    }
    let mut hex = [0u8; 32];
    k.hex(&mut hex);
    (parse_hex64(&hex[..16]), parse_hex64(&hex[16..]))
}

fn parse_hex64(bytes: &[u8]) -> u64 {
    let mut v = 0u64;
    let mut i = 0;
    while i < bytes.len() {
        let d = match bytes[i] {
            b'0'..=b'9' => (bytes[i] - b'0') as u64,
            b'a'..=b'f' => (bytes[i] - b'a' + 10) as u64,
            _ => 0,
        };
        v = (v << 4) | d;
        i += 1;
    }
    v
}

fn run_once(system: &mut System, o: &Options, tool: &Tool, link: bool) -> i32 {
    if o.crate_type_length > 0 {
        crate::rust_crate::run(system, o, tool, link)
    } else {
        crate::build::run(system, o, tool, link)
    }
}

pub fn run(system: &mut System, o: &Options, tool: &Tool, link: bool) -> i32 {
    if link && o.only_length > 0 {
        crate::error::report(
            system,
            &o.common,
            b"C002",
            b"--only is only valid with cap check",
        );
        return 2;
    }
    let _ = run_once(system, o, tool, link);
    let mut files = Words::new();
    collect_files(system, o, tool, &mut files);
    let mut prev = fingerprint(system, &files);
    let mut num = [0u8; 20];
    let nn = decimal(files.count() as u64, &mut num);
    let noun: &[u8] = if files.count() == 1 {
        b" file"
    } else {
        b" files"
    };
    status(system, o, b"Watching", &[&num[..nn], noun]);
    loop {
        system.sleep(POLL_NS);
        let cur = fingerprint(system, &files);
        if cur != prev {
            status(system, o, b"Changed", &[b"re-running"]);
            let _ = run_once(system, o, tool, link);
            files = Words::new();
            collect_files(system, o, tool, &mut files);
            prev = fingerprint(system, &files);
        }
    }
}
