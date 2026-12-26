// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::command::commands::{Commands, quote};
use cap_common::command::words::Words;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common::window::output::Output;

use cap_common::facts::writer::Writer;

pub const LINE: usize = 65536;

pub fn command_line(system: &System, out: &mut [u8; LINE]) -> Option<usize> {
    let mut n = 3;
    out[..3].copy_from_slice(b"cap");
    let mut word = [0u8; LINE];
    let mut i = 1;
    while let Some(w) = system.arguments(i, &mut word) {
        if w > LINE || n + 1 > LINE {
            return None;
        }
        out[n] = b' ';
        n += 1;
        let q = quote(&word[..w], &mut out[n..])?;
        n += q;
        i += 1;
    }
    Some(n)
}

pub fn steps_line(c: &Commands, out: &mut [u8; LINE]) -> usize {
    let mut n = 0;
    let mut k = 0;
    while k < c.count() {
        if k > 0 {
            if n + 4 > LINE {
                return n;
            }
            out[n..n + 4].copy_from_slice(b" && ");
            n += 4;
        }
        let (start, end) = c.range(k);
        let mut i = start;
        while i < end {
            if i > start {
                if n + 1 > LINE {
                    return n;
                }
                out[n] = b' ';
                n += 1;
            }
            match quote(c.words.get(i), &mut out[n..]) {
                Some(q) => n += q,
                None => return n,
            }
            i += 1;
        }
        k += 1;
    }
    n
}

fn source_id(unit: u64) -> u64 {
    cap_common::facts::stage::file(unit, cap_common::facts::stage::SOURCE)
}

pub fn write(
    system: &mut System,
    directory: &[u8],
    path: &[u8],
    target: &Target,
    units: &Words,
    steps: &Words,
    sources: &Words,
) -> Option<()> {
    let mut line = [0u8; LINE];
    let ln = command_line(system, &mut line)?;
    let mut described = [0u8; 4096];
    let dn = target.write(&mut described);
    let file = system.open(path, Access::Write).ok()?;
    let output = Output::new(system, file, 4).ok()?;
    let mut writer = Writer::new(system, directory, output).ok()?;
    writer.row(system, b"compilation").ok()?;
    writer.u64(0).ok()?;
    writer.sym(b"cap").ok()?;
    writer.str(crate::VERSION).ok()?;
    writer.str(&described[..dn]).ok()?;
    writer.str(&line[..ln]).ok()?;
    writer.end(system).ok()?;
    let mut u = 0;
    while u < steps.count() && u < sources.count() {
        let unit = u as u64 + 1;
        writer.row(system, b"compilation").ok()?;
        writer.u64(unit).ok()?;
        writer.sym(b"cap").ok()?;
        writer.str(crate::VERSION).ok()?;
        writer.str(&described[..dn]).ok()?;
        writer.str(steps.get(u)).ok()?;
        writer.end(system).ok()?;
        let (length, hash) = cap_common::text::hash::of_file(system, sources.get(u))?;
        writer
            .file(system, source_id(unit), sources.get(u), length, hash)
            .ok()?;
        u += 1;
    }
    let mut k = 0;
    while k < units.count() {
        let unit = system.open(units.get(k), Access::Read).ok()?;
        let mut buffer = [0u8; 65536];
        loop {
            let n = system.read(unit, &mut buffer).ok()?;
            if n == 0 {
                break;
            }
            writer.output.write(system, &buffer[..n]).ok()?;
        }
        system.close(unit);
        k += 1;
    }
    writer.finish(system).ok()?;
    system.close(file);
    Some(())
}
