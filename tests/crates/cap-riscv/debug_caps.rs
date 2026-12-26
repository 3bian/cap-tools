// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::capability::cheriot::Capability as CheriotCap;
use cap_common_riscv::capability::y::{Capability as Y128, Permissions as YPerms, PointerMode};
use cap_riscv::debug::capability::{
    CapKind, DecodedCapability, cap_reg_name, decode_from_message, message_cap_info,
    parse_cap_reg_name,
};
use cap_riscv::debug::dap::CAP_REFERENCE_BASE;
use cap_riscv::debug::gdb::{Buffer, FIRST_CAP_REGISTER, RemotePacket};
use cap_riscv::isa::Isa;
use cap_riscv::machine::core_timing::CoreTiming;
use cap_riscv::machine::{CapabilityKind, Machine, MachineOptions, Timing};
use cap_riscv::protocol::message::{Messages, Stamp};

#[test]
fn rvy_capability_fields_decode_losslessly() {
    let base = 0x8000_1000u64;
    let top = 0x8000_2000u128;
    let perms = YPerms {
        read: true,
        write: true,
        capability: true,
        execute: false,
        load_mutable: true,
        access_system_registers: false,
        store_local: true,
        load_global: true,
    };
    let cap = Y128::root()
        .with_permissions_and_mode(perms, PointerMode::Capability)
        .set_bounds(base, top)
        .capability
        .increment_address(0x40);
    let decoded = DecodedCapability::from_rvy(cap.tag, cap.address, cap.metadata);
    assert!(decoded.kind == CapKind::Rv64y);
    assert!(decoded.tag);
    assert_eq!(decoded.addr, base + 0x40);
    assert_eq!(decoded.base, base);
    assert_eq!(decoded.length, 0x1000);
    assert_eq!(decoded.otype, 0);
    assert!(!decoded.sealed);
    let p = std::str::from_utf8(decoded.perms_bytes()).unwrap();
    assert!(p.contains('R') && p.contains('W') && p.contains('C'), "{p}");

    let mut gdb_bytes = [0u8; 17];
    assert_eq!(decoded.encode_gdb_bytes(&mut gdb_bytes), 17);
    assert_eq!(
        u64::from_le_bytes(gdb_bytes[0..8].try_into().unwrap()),
        cap.address
    );
    assert_eq!(
        u64::from_le_bytes(gdb_bytes[8..16].try_into().unwrap()),
        cap.metadata
    );
    assert_eq!(gdb_bytes[16], 1, "tag bit must be preserved in GDB packet");

    // Sealed sentry RV64Y capability
    let sealed = cap.sealed();
    let d_sealed = DecodedCapability::from_rvy(sealed.tag, sealed.address, sealed.metadata);
    assert!(d_sealed.sealed);
    assert_eq!(d_sealed.otype, 1);

    let mut summary = [0u8; 256];
    let n = d_sealed.format_summary(&mut summary);
    let text = std::str::from_utf8(&summary[..n]).unwrap();
    assert!(text.contains("tag=1"), "{text}");
    assert!(text.contains("addr=0x80001040"), "{text}");
    assert!(text.contains("base=0x80001000"), "{text}");
    assert!(text.contains("length=0x1000"), "{text}");
    assert!(text.contains("perms="), "{text}");
    assert!(text.contains("otype=0x1"), "{text}");
    assert!(text.contains("sealed=true"), "{text}");
}

#[test]
fn cheriot_capability_fields_decode_losslessly() {
    let base = 0x8000_0400u32;
    let len = 0x200u32;
    let cap = CheriotCap::memory_root()
        .set_bounds(base, len)
        .capability
        .increment_address(0x18)
        .capability
        .sealed_as(9);
    let encoded = cap.encode();
    let decoded = DecodedCapability::from_cheriot(cap.tag, encoded);
    assert!(decoded.kind == CapKind::Cheriot);
    assert!(decoded.tag);
    assert_eq!(decoded.addr, u64::from(base + 0x18));
    assert_eq!(decoded.base, u64::from(base));
    assert_eq!(decoded.length, u128::from(len));
    assert_eq!(decoded.otype, 9);
    assert!(decoded.sealed);
    let p = std::str::from_utf8(decoded.perms_bytes()).unwrap();
    assert!(p.contains('R') && p.contains('W') && p.contains('c'), "{p}");

    let mut gdb_bytes = [0u8; 17];
    assert_eq!(decoded.encode_gdb_bytes(&mut gdb_bytes), 9);
    assert_eq!(
        u64::from_le_bytes(gdb_bytes[0..8].try_into().unwrap()),
        encoded
    );
    assert_eq!(gdb_bytes[8], 1, "CHERIoT tag bit must be preserved");

    // Untagged capability must report tag=0
    let untagged = DecodedCapability::from_cheriot(false, encoded);
    assert!(!untagged.tag);
    let mut gdb_bytes2 = [0u8; 17];
    assert_eq!(untagged.encode_gdb_bytes(&mut gdb_bytes2), 9);
    assert_eq!(gdb_bytes2[8], 0);
}

#[test]
fn gdb_target_xml_and_register_name_resolution_cover_rvy_and_cheriot() {
    // RV64Y target XML includes org.gnu.gdb.riscv.cheri with c0..c31, pcc, ddc
    let mut xml = Buffer::new();
    RemotePacket::target_description_with_caps(64, None, false, CapKind::Rv64y, &mut xml);
    let text = std::str::from_utf8(xml.bytes()).unwrap();
    assert!(text.contains("org.gnu.gdb.riscv.cheri"), "{text}");
    assert!(
        text.contains(&format!(
            "name=\"c1\" bitsize=\"136\" type=\"uint128\" regnum=\"{}\"",
            FIRST_CAP_REGISTER + 1
        )),
        "{text}"
    );
    assert!(text.contains("name=\"pcc\""), "{text}");
    assert!(text.contains("name=\"ddc\""), "{text}");

    // CHERIoT target XML includes c0..c15, pcc, mtcc, mtdc, mepcc, mscratchc
    let mut cxml = Buffer::new();
    RemotePacket::target_description_with_caps(32, None, true, CapKind::Cheriot, &mut cxml);
    let ctext = std::str::from_utf8(cxml.bytes()).unwrap();
    assert!(ctext.contains("org.gnu.gdb.riscv.cheri"), "{ctext}");
    assert!(
        ctext.contains(&format!(
            "name=\"c2\" bitsize=\"72\" type=\"uint128\" regnum=\"{}\"",
            FIRST_CAP_REGISTER + 2
        )),
        "{ctext}"
    );
    assert!(ctext.contains("name=\"mtcc\""), "{ctext}");
    assert!(ctext.contains("name=\"mtdc\""), "{ctext}");
    assert!(!ctext.contains("name=\"c16\""), "RV32E has 16 GPRs: {ctext}");

    // Alias lookup (cra -> 1, csp -> 2, pcc, ddc, mtcc)
    assert_eq!(parse_cap_reg_name(CapKind::Rv64y, false, b"cra"), Some(1));
    assert_eq!(parse_cap_reg_name(CapKind::Rv64y, false, b"csp"), Some(2));
    assert_eq!(parse_cap_reg_name(CapKind::Rv64y, false, b"pcc"), Some(32));
    assert_eq!(parse_cap_reg_name(CapKind::Rv64y, false, b"ddc"), Some(33));
    assert_eq!(parse_cap_reg_name(CapKind::Cheriot, true, b"cra"), Some(1));
    assert_eq!(parse_cap_reg_name(CapKind::Cheriot, true, b"pcc"), Some(16));
    assert_eq!(parse_cap_reg_name(CapKind::Cheriot, true, b"mtcc"), Some(17));
    assert_eq!(parse_cap_reg_name(CapKind::Cheriot, true, b"c16"), None);
    const { assert!(CAP_REFERENCE_BASE >= 1024) };
}

#[test]
fn message_cap_raw_roundtrips_for_rvy_and_cheriot() {
    let mut messages = Messages::create().ok().expect("ring");

    // RV64Y raw capability payload
    let ycap = Y128::root()
        .set_bounds(0x8000_0000, 0x8000_4000)
        .capability
        .increment_address(0x80);
    let mut raw = [0u8; 34];
    raw[0] = 0; // c0 null
    raw[17] = u8::from(ycap.tag);
    raw[18..26].copy_from_slice(&ycap.address.to_le_bytes());
    raw[26..34].copy_from_slice(&ycap.metadata.to_le_bytes());
    let slot = messages.allocate();
    messages.begin(slot, Stamp::Count(1), b"control", b"registers");
    messages.text(slot, b"cap-format", b"rvy");
    messages.bytes(slot, b"cap-raw", &raw);
    let (kind, count) = message_cap_info(&messages, slot);
    assert!(kind == CapKind::Rv64y && count == 2);
    let c1 = decode_from_message(&messages, slot, 1).expect("c1 decoded");
    assert!(c1.tag);
    assert_eq!(c1.addr, 0x8000_0080);
    assert_eq!(c1.base, 0x8000_0000);
    assert_eq!(c1.length, 0x4000);
    messages.free(slot);

    // CHERIoT raw capability payload + Machine hart sanity check
    let mut machine = Box::new(Machine::BLANK);
    let mut opts = MachineOptions::BLANK;
    opts.isa = Isa::parse_target(b"rv32emc_zicsr_xcheriot", b"m")
        .ok()
        .unwrap();
    opts.capabilities = CapabilityKind::Cheriot;
    opts.clock = 100_000_000;
    opts.core = CoreTiming::Plain;
    opts.harts = 1;
    opts.memory = 64 * 1024;
    opts.quantum = 1000;
    opts.timebase = 1_000_000;
    opts.timing = Timing::Exact;
    opts.uart_register_spacing = 1;
    machine.build(&opts).ok().unwrap();
    let hart = machine.hart(0);
    let pcc = hart.capability_registers.pcc;
    let mut craw = [0u8; 18];
    craw[0] = 0; // c0 null
    craw[9] = u8::from(pcc.tag);
    craw[10..18].copy_from_slice(&pcc.encode().to_le_bytes());
    let slot = messages.allocate();
    messages.begin(slot, Stamp::Count(2), b"control", b"registers");
    messages.text(slot, b"cap-format", b"cheriot");
    messages.bytes(slot, b"cap-raw", &craw);
    let (ckind, ccount) = message_cap_info(&messages, slot);
    assert!(ckind == CapKind::Cheriot && ccount == 2);
    let cpcc = decode_from_message(&messages, slot, 1).expect("pcc decoded");
    assert!(cpcc.tag);
    let mut name = [0u8; 12];
    let nl = cap_reg_name(CapKind::Cheriot, true, 16, &mut name);
    assert_eq!(&name[..nl], b"pcc");
    messages.free(slot);

    machine.release();
    messages.release();
}

fn dap_frame(body: &str) -> Vec<u8> {
    format!("Content-Length: {}\r\n\r\n{}", body.len(), body).into_bytes()
}

fn read_dap_message(reader: &mut std::io::BufReader<std::process::ChildStdout>) -> String {
    use std::io::{BufRead, Read};
    let mut content_len = 0usize;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap();
        assert!(n > 0, "unexpected EOF reading DAP header");
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
            content_len = rest.trim().parse::<usize>().unwrap();
        }
    }
    let mut buf = vec![0u8; content_len];
    reader.read_exact(&mut buf).unwrap();
    String::from_utf8(buf).unwrap()
}

fn run_dap_capability_session(elf_rel: &str, target: &str, expected_type: &str, pcc_idx: u64) {
    use std::io::Write;
    use std::path::Path;
    use std::process::{Command, Stdio};

    let elf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(elf_rel);
    assert!(elf.is_file(), "missing demo ELF: {}", elf.display());

    let mut child = Command::new(env!("CARGO_BIN_EXE_cap-riscv"))
        .args(["--target", target, "--dap-stdio", elf.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = std::io::BufReader::new(child.stdout.take().unwrap());

    let send_and_wait = |stdin: &mut std::process::ChildStdin,
                         reader: &mut std::io::BufReader<std::process::ChildStdout>,
                         seq: u64,
                         body: &str|
     -> String {
        stdin.write_all(&dap_frame(body)).unwrap();
        stdin.flush().unwrap();
        let needle = format!("\"request_seq\":{seq}");
        for _ in 0..16 {
            let msg = read_dap_message(reader);
            if msg.contains(&needle) {
                return msg;
            }
        }
        panic!("did not receive DAP response for seq {seq}");
    };

    let init = send_and_wait(
        &mut stdin,
        &mut reader,
        1,
        r#"{"seq":1,"type":"request","command":"initialize","arguments":{"adapterID":"cap"}}"#,
    );
    assert!(init.contains("\"success\":true"), "{init}");

    let launch = send_and_wait(
        &mut stdin,
        &mut reader,
        2,
        r#"{"seq":2,"type":"request","command":"launch","arguments":{"stopOnEntry":true}}"#,
    );
    assert!(launch.contains("\"success\":true"), "{launch}");

    let conf = send_and_wait(
        &mut stdin,
        &mut reader,
        3,
        r#"{"seq":3,"type":"request","command":"configurationDone"}"#,
    );
    assert!(conf.contains("\"success\":true"), "{conf}");

    // Query top-level Registers variables (variablesReference = 1)
    let vars = send_and_wait(
        &mut stdin,
        &mut reader,
        4,
        r#"{"seq":4,"type":"request","command":"variables","arguments":{"variablesReference":1}}"#,
    );
    assert!(vars.contains("\"success\":true"), "{vars}");
    assert!(vars.contains("\"name\":\"c1\""), "{vars}");
    assert!(vars.contains("\"name\":\"pcc\""), "{vars}");
    assert!(vars.contains(expected_type), "{vars}");
    assert!(vars.contains("tag=1"), "{vars}");
    assert!(vars.contains("base=0x"), "{vars}");
    assert!(vars.contains("length=0x"), "{vars}");
    assert!(vars.contains("perms="), "{vars}");
    assert!(vars.contains("otype=0x"), "{vars}");

    // Expand PCC child fields (variablesReference = CAP_REFERENCE_BASE + pcc_idx)
    let pcc_ref = CAP_REFERENCE_BASE + pcc_idx;
    let pcc_req = format!(
        "{{\"seq\":5,\"type\":\"request\",\"command\":\"variables\",\"arguments\":{{\"variablesReference\":{pcc_ref}}}}}"
    );
    let pcc_fields = send_and_wait(&mut stdin, &mut reader, 5, &pcc_req);
    assert!(pcc_fields.contains("\"success\":true"), "{pcc_fields}");
    for field in ["\"name\":\"tag\"", "\"name\":\"addr\"", "\"name\":\"base\"", "\"name\":\"length\"", "\"name\":\"perms\"", "\"name\":\"otype\"", "\"name\":\"sealed\"", "\"name\":\"raw\""] {
        assert!(pcc_fields.contains(field), "missing {field} in {pcc_fields}");
    }
    assert!(
        pcc_fields.contains("\"name\":\"tag\",\"value\":\"1\""),
        "pcc must be tagged: {pcc_fields}"
    );

    let disc = send_and_wait(
        &mut stdin,
        &mut reader,
        6,
        r#"{"seq":6,"type":"request","command":"disconnect"}"#,
    );
    assert!(disc.contains("\"success\":true"), "{disc}");
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success(), "cap-riscv --dap-stdio exited with {status:?}");
}

#[test]
fn dap_stdio_exposes_decoded_rvy_capability_registers() {
    run_dap_capability_session(
        "examples/cap-riscv/asm/memory-map-cheri/main.elf",
        "rv64imacy",
        "rv64y_capability",
        32, // pcc is index 32 for RV64Y (after c0..c31)
    );
}

#[test]
fn dap_stdio_exposes_decoded_cheriot_capability_registers() {
    run_dap_capability_session(
        "examples/cap-riscv/asm/memory-map-cheriot/main.elf",
        "rv32emc_zicsr_xcheriot",
        "cheriot_capability",
        16, // pcc is index 16 for CHERIoT RV32E (after c0..c15)
    );
}
