// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_riscv::capability::cheriot::Capability as Cheriot;
use cap_common_riscv::capability::y::{Capability as Y, Permissions, PointerMode};
use cap_common_riscv::capability::{Format, Text};
use cap_common_riscv::flavour::Flavour;

use super::helpers::target;
use super::root;

fn b(x: bool) -> &'static str {
    if x { "true" } else { "false" }
}

fn hex(token: &str) -> u128 {
    let s = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0x"))
        .unwrap();
    u128::from_str_radix(s, 16).unwrap()
}

fn text(t: &Text) -> String {
    String::from_utf8(t.bytes().to_vec()).unwrap()
}

fn cheriot_describe(c: &Cheriot) -> String {
    let mut t = Text::new();
    c.describe(&mut t);
    text(&t)
}

fn y_describe(c: &Y) -> String {
    let mut t = Text::new();
    c.describe(&mut t);
    text(&t)
}

fn y_bounds(c: &Y) -> String {
    match c.bounds() {
        Some(bounds) => format!(":base 0x{:x} :top 0x{:x}", bounds.base, bounds.top),
        None => ":base malformed :top malformed".to_string(),
    }
}

fn recompute(line: &str) -> String {
    let words: Vec<&str> = line.trim_start_matches('(').split_whitespace().collect();
    let head = words[0];
    match head {
        "cheriot-bounds" => {
            let (base, length) = (hex(words[1]) as u32, hex(words[2]) as u32);
            let c = Cheriot::memory_root().set_bounds(base, length);
            let d = Cheriot::memory_root().set_bounds_round_down(base, length);
            format!(
                "(cheriot-bounds 0x{base:x} 0x{length:x} :exact {} :bits 0x{:x} :round-down 0x{:x})",
                b(c.exact),
                c.capability.encode(),
                d.encode()
            )
        }
        "cheriot-length" => {
            let l = hex(words[1]) as u32;
            format!(
                "(cheriot-length 0x{l:x} :mask 0x{:x} :length 0x{:x})",
                Cheriot::representable_mask(l),
                Cheriot::representable_length(l)
            )
        }
        "cheriot-address" => {
            let (bits, address) = (hex(words[1]) as u64, hex(words[2]) as u32);
            let n = Cheriot::decode(true, bits).set_address(address);
            format!(
                "(cheriot-address 0x{bits:x} 0x{address:x} :exact {} :tag {})",
                b(n.exact),
                b(n.capability.cleared_if(!n.exact).tag)
            )
        }
        "cheriot-decode" => {
            let bits = hex(words[1]) as u64;
            let c = Cheriot::decode(true, bits);
            format!(
                "(cheriot-decode 0x{bits:x} :bits 0x{:x} :permissions 0x{:x} :type {} :base 0x{:x} :top 0x{:x} :describe \"{}\")",
                c.encode(),
                c.permissions(),
                c.object_type,
                c.base(),
                c.top(),
                cheriot_describe(&c)
            )
        }
        "y-bounds" => {
            let (base, top) = (hex(words[1]) as u64, hex(words[2]));
            let c = Y::root().set_bounds(base, top);
            format!(
                "(y-bounds 0x{base:x} 0x{top:x} :exact {} :metadata 0x{:x} {})",
                b(c.exact),
                c.capability.metadata,
                y_bounds(&c.capability)
            )
        }
        "y-length" => {
            let l = hex(words[1]) as u64;
            format!(
                "(y-length 0x{l:x} :mask 0x{:x} :length 0x{:x})",
                Y::representable_mask(l),
                Y::representable_length(l)
            )
        }
        "y-address" => {
            let (metadata, address, to) = (
                hex(words[1]) as u64,
                hex(words[2]) as u64,
                hex(words[3]) as u64,
            );
            let allow = words[4] == "true";
            let c = Y::from_parts(true, metadata, address);
            let exact = c.set_address(to).exact;
            let n = c.set_address_checked(to, allow);
            format!(
                "(y-address 0x{metadata:x} 0x{address:x} 0x{to:x} {} :exact {} :tag {})",
                b(allow),
                b(exact),
                b(n.tag)
            )
        }
        "y-decode" => {
            let (metadata, address) = (hex(words[1]) as u64, hex(words[2]) as u64);
            let c = Y::from_parts(true, metadata, address);
            format!(
                "(y-decode 0x{metadata:x} 0x{address:x} :malformed {} :packed 0x{:x} :root {} :describe \"{}\")",
                b(c.is_malformed()),
                c.packed_permissions(),
                b(c.is_root()),
                y_describe(&c)
            )
        }
        "y-permissions" => {
            let bits = hex(words[1]) as u64;
            let valid = Permissions::decode(bits).is_some();
            let raw = Permissions {
                access_system_registers: bits & 32 != 0,
                capability: bits & 2 != 0,
                execute: bits & 16 != 0,
                load_global: bits & 128 != 0,
                load_mutable: bits & 64 != 0,
                read: bits & 8 != 0,
                store_local: bits & 256 != 0,
                write: bits & 4 != 0,
            };
            let mode = if bits & 1 != 0 {
                PointerMode::Integer
            } else {
                PointerMode::Capability
            };
            let legal = raw.legalized(mode);
            let packed = raw.pack(bits & 1, bits >> 5);
            let unpacked = Permissions::unpack(packed);
            format!(
                "(y-permissions 0x{bits:x} :valid {} :legal 0x{:x} :packed 0x{packed:x} :unpacked 0x{:x} {} {})",
                b(valid),
                legal.permissions.encode(legal.mode),
                unpacked.permissions.encode(PointerMode::Capability),
                unpacked.level,
                unpacked.software
            )
        }
        _ => panic!("unknown golden line {line}"),
    }
}

#[test]
fn capabilities_agree_with_the_simulator() {
    let path = root().join("tests/crates/cap-common-riscv/data/capabilities.lisp");
    let golden = std::fs::read_to_string(&path).unwrap();
    let mut differences = Vec::new();
    let mut count = 0;
    for line in golden.lines() {
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        count += 1;
        let ours = recompute(line);
        if ours != line {
            differences.push(format!("cap-riscv:   {line}\ncap-common-riscv: {ours}"));
        }
    }
    assert!(count > 1000, "{count} golden lines");
    assert!(
        differences.is_empty(),
        "{} of {count} differ:\n{}",
        differences.len(),
        differences[..differences.len().min(20)].join("\n")
    );
}

#[test]
fn format_from_target() {
    let mut system = System::new();
    let t = target(&mut system, &[("--target", "rv32emcxcheriot")]);
    assert!(Format::from_target(&t) == Some(Format::Cheriot));
    assert!(Flavour::from_target(&t) == Flavour::Cheriot);
    let t = target(&mut system, &[("--target", "rv64gc")]);
    assert!(Format::from_target(&t).is_none());
    assert!(Flavour::from_target(&t) == Flavour::Plain);
    assert_eq!(Format::Cheriot.granule_bytes(), 8);
    assert_eq!(Format::Y.granule_bytes(), 16);
}
