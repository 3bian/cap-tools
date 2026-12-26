// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::process::Command;

use cap_common_riscv::capability::cheriot::Capability as CheriotCap;
use cap_common_riscv::capability::y::Capability as Y128;
use cap_common_riscv::capability::y::PointerMode;
use cap_common_riscv::encoding::pack;
use cap_riscv::cli::CommandLine;
use cap_riscv::cli::ExitStatus;
use cap_riscv::devices::platform;
use cap_riscv::isa::Isa;
use cap_riscv::machine::CapabilityKind;
use cap_riscv::machine::EndReason;
use cap_riscv::machine::Machine;
use cap_riscv::machine::MachineOptions;
use cap_riscv::machine::Timing;
use cap_riscv::machine::core_timing::CoreTiming;
use cap_riscv::machine::protection::GUARDS;
use cap_riscv::machine::protection::GuardPermission;
use cap_riscv::machine::protection::GuardRegion;
use cap_riscv::machines::MachineChoice;
use cap_riscv::runtime::machine_stage::MachineStage;
use cap_riscv::transport::Outbox;

const GUARD_ADDR: u64 = platform::RAM + 0x4000;
const GUARD_SIZE: u64 = 0x1000;
const TRAP_ADDR: u64 = platform::RAM + 0x8000;
const NOP: u32 = 0x0000_0013;

fn on_a_large_stack(test: fn()) {
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(test)
        .expect("a thread")
        .join()
        .expect("the test passes");
}

fn build_machine(
    machine: &mut Machine,
    target: &[u8],
    caps: CapabilityKind,
    guards: &[GuardRegion],
) {
    let mut options = MachineOptions::BLANK;
    options.capabilities = caps;
    options.clock = 100_000_000;
    options.core = CoreTiming::Plain;
    options.harts = 1;
    options.isa = Isa::parse_target(target, b"m")
        .unwrap_or_else(|e| panic!("{}", String::from_utf8_lossy(e.text())));
    options.memory = 4 << 20;
    options.quantum = 1000;
    options.timebase = 10_000_000;
    options.timing = Timing::Exact;
    options.uart_register_spacing = 1;
    for (i, &g) in guards.iter().enumerate() {
        options.guards[i] = g;
    }
    options.guard_count = guards.len();
    if let Err(e) = machine.build(&options) {
        panic!("{}", String::from_utf8_lossy(e.text()));
    }
}

fn load_words(machine: &mut Machine, addr: u64, words: &[u32]) {
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for &w in words {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    machine
        .load_memory(addr, &bytes)
        .unwrap_or_else(|e| panic!("{}", String::from_utf8_lossy(e.text())));
}

fn set_trap_vector(machine: &mut Machine, caps: CapabilityKind, addr: u64) {
    let hart = machine.hart_mut(0);
    hart.csrs.mtvec = addr;
    match caps {
        CapabilityKind::Cheriot => {
            hart.capability_registers.mtcc = CheriotCap::executable_root()
                .set_address(addr as u32)
                .capability;
        }
        CapabilityKind::Y => {
            hart.y_registers.mtvec = Y128::root()
                .with_mode(PointerMode::Capability)
                .set_address(addr)
                .capability;
        }
        CapabilityKind::None => {}
    }
}

fn set_data_base(machine: &mut Machine, caps: CapabilityKind, reg: usize, addr: u64) {
    let hart = machine.hart_mut(0);
    match caps {
        CapabilityKind::None => {
            hart.registers[reg] = addr;
        }
        CapabilityKind::Cheriot => {
            let cap = CheriotCap::memory_root()
                .set_address(addr as u32)
                .capability;
            hart.registers[reg] = u64::from(cap.address);
            hart.metadata[reg] = cap.metadata();
            hart.tags |= 1u32 << reg;
        }
        CapabilityKind::Y => {
            let cap = Y128::root()
                .with_mode(PointerMode::Capability)
                .set_address(addr)
                .capability;
            hart.registers[reg] = cap.address;
            hart.metadata[reg] = cap.metadata;
            hart.tags |= 1u32 << reg;
        }
    }
}

fn set_pc(machine: &mut Machine, caps: CapabilityKind, addr: u64) {
    let hart = machine.hart_mut(0);
    hart.pc = addr;
    match caps {
        CapabilityKind::Cheriot => {
            hart.capability_registers.pcc = CheriotCap::executable_root()
                .set_address(addr as u32)
                .capability;
        }
        CapabilityKind::Y => {
            hart.y_registers.pcc = Y128::root()
                .with_mode(PointerMode::Capability)
                .set_address(addr)
                .capability;
        }
        CapabilityKind::None => {}
    }
}

fn lw(rd: u32, rs1: u32, imm: i32) -> u32 {
    pack::i_word(pack::LOAD, 2, rd, rs1, imm as u64)
}

fn sw(rs1: u32, rs2: u32, imm: i32) -> u32 {
    pack::s_word(pack::STORE, 2, rs1, rs2, imm as u64)
}

fn addi(rd: u32, rs1: u32, imm: i32) -> u32 {
    pack::i_word(pack::OP_IMM, 0, rd, rs1, imm as u64)
}

fn lui(rd: u32, imm20: u32) -> u32 {
    pack::u_word(pack::LUI, rd, u64::from(imm20))
}

fn b_word(funct3: u32, rs1: u32, rs2: u32, offset: i32) -> u32 {
    pack::BRANCH | (funct3 << 12) | (rs1 << 15) | (rs2 << 20) | pack::b(offset as u64)
}

fn bgeu(rs1: u32, rs2: u32, offset: i32) -> u32 {
    b_word(7, rs1, rs2, offset)
}

fn bltu(rs1: u32, rs2: u32, offset: i32) -> u32 {
    b_word(6, rs1, rs2, offset)
}

fn jal(rd: u32, offset: i32) -> u32 {
    pack::JAL | (rd << 7) | pack::j(offset as u64)
}

fn check_single_access(
    target: &[u8],
    caps: CapabilityKind,
    permission: GuardPermission,
    access_addr: u64,
    kind: u8,
) -> (bool, u64, u64) {
    let guard = GuardRegion {
        base: GUARD_ADDR,
        size: GUARD_SIZE,
        permission,
    };
    let mut machine = Machine::BLANK;
    build_machine(&mut machine, target, caps, &[guard]);
    let mut outbox = Outbox::create().ok().expect("outbox");
    set_trap_vector(&mut machine, caps, TRAP_ADDR);
    load_words(&mut machine, TRAP_ADDR, &[NOP]);
    let code_addr = platform::RAM;
    if kind == 2 {
        load_words(&mut machine, access_addr, &[NOP]);
        set_pc(&mut machine, caps, access_addr);
    } else {
        let insn = if kind == 0 {
            lw(11, 10, 0)
        } else {
            sw(10, 11, 0)
        };
        load_words(&mut machine, code_addr, &[insn]);
        machine.bus.memory.write(access_addr, 4, 0x1234_5678);
        set_data_base(&mut machine, caps, 10, access_addr);
        machine.hart_mut(0).registers[11] = 0xdead_beef;
        set_pc(&mut machine, caps, code_addr);
    }
    machine.step(&mut outbox);
    let hart = machine.hart(0);
    let trapped = hart.pc == TRAP_ADDR;
    let mcause = hart.csrs.mcause;
    let mtval = hart.csrs.mtval;
    outbox.release();
    machine.release();
    (trapped, mcause, mtval)
}

#[test]
fn cli_guard_parsing_and_validation() {
    let desc = MachineStage::describe(MachineChoice::Rv64);
    let cmd = CommandLine::parse(
        &desc,
        &[
            b"--target",
            b"rv64imac_zicsr_zifencei",
            b"--guard",
            b"0x80002000,0x1000",
            b"--guard",
            b"0x8000_4000,4KiB,perm=r",
            b"--guard",
            b"2147516416,1MiB,perm=rx",
            b"--guard",
            b"0x80200000,4096,perm=none",
        ],
    )
    .ok()
    .expect("valid guards");
    let opts = MachineStage::options(MachineChoice::Rv64, &cmd)
        .ok()
        .expect("options");
    assert_eq!(opts.guard_count, 4);
    assert!(
        opts.guards[0]
            == GuardRegion {
                base: 0x8000_2000,
                size: 0x1000,
                permission: GuardPermission::None,
            }
    );
    assert!(
        opts.guards[1]
            == GuardRegion {
                base: 0x8000_4000,
                size: 4096,
                permission: GuardPermission::Read,
            }
    );
    assert!(
        opts.guards[2]
            == GuardRegion {
                base: 2_147_516_416,
                size: 1 << 20,
                permission: GuardPermission::ReadExecute,
            }
    );
    assert!(
        opts.guards[3]
            == GuardRegion {
                base: 0x8020_0000,
                size: 4096,
                permission: GuardPermission::None,
            }
    );

    let bad_specs: &[&[u8]] = &[
        b"",
        b"0x80002000",
        b"0x80002000,0",
        b"0x80002000,0x0,perm=none",
        b"notanaddr,0x1000",
        b"0x80002000,notsize",
        b"0x80002000,0x1000,perm=rw",
        b"0x80002000,0x1000,perm=w",
        b"0x80002000,0x1000,perm=x",
        b"0x80002000,0x1000,mode=none",
        b"0x80002000,0x1000,perm=none,extra",
        b"0x80002000,0x1000,",
    ];
    for &spec in bad_specs {
        let err = GuardRegion::parse(spec)
            .err()
            .unwrap_or_else(|| panic!("expected refusal for {}", String::from_utf8_lossy(spec)));
        assert!(err.status == ExitStatus::Refused);
        assert_eq!(err.code, b"C002");
    }

    let mut too_many: Vec<&[u8]> = vec![b"--target", b"rv32imc_zicsr_zifencei"];
    for _ in 0..=GUARDS {
        too_many.push(b"--guard");
        too_many.push(b"0x80002000,0x1000");
    }
    let cmd = CommandLine::parse(&desc, &too_many)
        .ok()
        .expect("parses args");
    let err = MachineStage::options(MachineChoice::Rv32, &cmd)
        .err()
        .expect("over 32 guards refused");
    assert!(err.status == ExitStatus::Refused);
    assert_eq!(err.code, b"C002");
}

#[test]
fn cli_dry_run_and_help_show_guard_option() {
    let out = Command::new(env!("CARGO_BIN_EXE_cap-riscv"))
        .args(["--help"])
        .output()
        .expect("run cap-riscv --help");
    assert!(out.status.success());
    let help = String::from_utf8_lossy(&out.stdout);
    assert!(help.contains("--guard"), "{help}");

    let out = Command::new(env!("CARGO_BIN_EXE_cap-riscv"))
        .args([
            "--dry-run",
            "--guard",
            "0x80002000,0x1000,perm=none",
            "--guard",
            "0x80004000,4KiB,perm=r",
            "firmware.elf",
        ])
        .output()
        .expect("run cap-riscv --dry-run");
    assert!(out.status.success());
    let plan = String::from_utf8_lossy(&out.stdout);
    assert!(
        plan.contains("--guard 0x80002000,0x1000,perm=none"),
        "{plan}"
    );
    assert!(plan.contains("--guard 0x80004000,4KiB,perm=r"), "{plan}");

    let bad = Command::new(env!("CARGO_BIN_EXE_cap-riscv"))
        .args(["--dry-run", "--guard", "0x80002000,0", "firmware.elf"])
        .output()
        .expect("run cap-riscv bad guard");
    assert_eq!(bad.status.code(), Some(2));
    let err = String::from_utf8_lossy(&bad.stderr);
    assert!(err.contains("C002"), "{err}");
}

#[test]
fn guard_perm_none_traps_load_store_and_fetch_across_isas() {
    on_a_large_stack(|| {
        let targets: &[(&[u8], CapabilityKind)] = &[
            (b"rv32imc_zicsr_zifencei", CapabilityKind::None),
            (b"rv64imac_zicsr_zifencei", CapabilityKind::None),
            (b"rv32emc_zicsr_xcheriot", CapabilityKind::Cheriot),
            (b"rv64imacy_zicsr_zifencei", CapabilityKind::Y),
        ];
        for &(target, caps) in targets {
            let label = String::from_utf8_lossy(target);
            let target_addr = GUARD_ADDR + 0x10;

            let (trapped, mcause, mtval) =
                check_single_access(target, caps, GuardPermission::None, target_addr, 0);
            assert!(trapped, "{label}: load must trap");
            assert_eq!(mcause, 5, "{label}: load mcause");
            assert_eq!(mtval, target_addr, "{label}: load mtval");

            let (trapped, mcause, mtval) =
                check_single_access(target, caps, GuardPermission::None, target_addr, 1);
            assert!(trapped, "{label}: store must trap");
            assert_eq!(mcause, 7, "{label}: store mcause");
            assert_eq!(mtval, target_addr, "{label}: store mtval");

            let (trapped, mcause, mtval) =
                check_single_access(target, caps, GuardPermission::None, target_addr, 2);
            assert!(trapped, "{label}: fetch must trap");
            assert_eq!(mcause, 1, "{label}: fetch mcause");
            assert_eq!(mtval, target_addr, "{label}: fetch mtval");
        }
    });
}

#[test]
fn guard_perm_r_and_rx_enforce_exact_permissions() {
    on_a_large_stack(|| {
        let target = b"rv64imac_zicsr_zifencei";
        let caps = CapabilityKind::None;
        let addr = GUARD_ADDR + 0x20;

        let (trapped, _, _) = check_single_access(target, caps, GuardPermission::Read, addr, 0);
        assert!(!trapped, "perm=r load must succeed");

        let (trapped, mcause, mtval) =
            check_single_access(target, caps, GuardPermission::Read, addr, 1);
        assert!(trapped, "perm=r store must trap");
        assert_eq!(mcause, 7);
        assert_eq!(mtval, addr);

        let (trapped, mcause, mtval) =
            check_single_access(target, caps, GuardPermission::Read, addr, 2);
        assert!(trapped, "perm=r fetch must trap");
        assert_eq!(mcause, 1);
        assert_eq!(mtval, addr);

        let (trapped, _, _) =
            check_single_access(target, caps, GuardPermission::ReadExecute, addr, 0);
        assert!(!trapped, "perm=rx load must succeed");

        let (trapped, _, _) =
            check_single_access(target, caps, GuardPermission::ReadExecute, addr, 2);
        assert!(!trapped, "perm=rx fetch must succeed");

        let (trapped, mcause, mtval) =
            check_single_access(target, caps, GuardPermission::ReadExecute, addr, 1);
        assert!(trapped, "perm=rx store must trap");
        assert_eq!(mcause, 7);
        assert_eq!(mtval, addr);
    });
}

#[test]
fn guard_boundaries_allow_adjacent_accesses() {
    on_a_large_stack(|| {
        let targets: &[(&[u8], CapabilityKind)] = &[
            (b"rv32imc_zicsr_zifencei", CapabilityKind::None),
            (b"rv64imac_zicsr_zifencei", CapabilityKind::None),
            (b"rv32emc_zicsr_xcheriot", CapabilityKind::Cheriot),
            (b"rv64imacy_zicsr_zifencei", CapabilityKind::Y),
        ];
        for &(target, caps) in targets {
            for &boundary in &[GUARD_ADDR - 4, GUARD_ADDR + GUARD_SIZE] {
                for kind in 0u8..3 {
                    let (trapped, mcause, _) =
                        check_single_access(target, caps, GuardPermission::None, boundary, kind);
                    assert!(
                        !trapped,
                        "adjacent access at {boundary:#x} kind {kind} unexpectedly trapped with mcause={mcause}"
                    );
                }
            }
            let (trapped, mcause, mtval) =
                check_single_access(target, caps, GuardPermission::None, GUARD_ADDR, 1);
            assert!(trapped);
            assert_eq!(mcause, 7);
            assert_eq!(mtval, GUARD_ADDR);

            let last_word = GUARD_ADDR + GUARD_SIZE - 4;
            let (trapped, mcause, mtval) =
                check_single_access(target, caps, GuardPermission::None, last_word, 0);
            assert!(trapped);
            assert_eq!(mcause, 5);
            assert_eq!(mtval, last_word);
        }
    });
}

fn fill_buffer_program(off_by_one: bool) -> Vec<u32> {
    let mut words = Vec::new();
    words.push(addi(12, 11, if off_by_one { 1 } else { 0 }));
    words.push(addi(11, 0, 0));
    words.push(addi(13, 0, 0x5a));
    words.push(bgeu(11, 12, 20));
    words.push(sw(10, 13, 0));
    words.push(addi(10, 10, 4));
    words.push(addi(11, 11, 1));
    words.push(bltu(11, 12, -12));
    words.push(lui(4, 0x100));
    words.push(lui(5, 0x5));
    words.push(addi(5, 5, 0x555));
    words.push(sw(4, 5, 0));
    words.push(jal(0, 0));
    words
}

fn run_buffer_crosscheck(mode: u8) -> (Option<EndReason>, u64, u64, u64) {
    let buf_addr = platform::RAM + 0x2000;
    let count = 16u32;
    let buf_bytes = u64::from(count) * 4;
    let leading_guard = GuardRegion {
        base: buf_addr - 0x1000,
        size: 0x1000,
        permission: GuardPermission::None,
    };
    let trailing_guard = GuardRegion {
        base: buf_addr + buf_bytes,
        size: 0x1000,
        permission: GuardPermission::None,
    };
    let mut machine = Machine::BLANK;
    build_machine(
        &mut machine,
        b"rv64imac_zicsr_zifencei",
        CapabilityKind::None,
        &[leading_guard, trailing_guard],
    );
    let mut outbox = Outbox::create().ok().expect("outbox");
    set_trap_vector(&mut machine, CapabilityKind::None, TRAP_ADDR);
    let trap_handler = [
        lui(4, 0x100),
        lui(5, 0x3),
        addi(5, 5, 0x333),
        lui(6, 0x10),
        pack::r_word(pack::OP, 6, 0, 5, 5, 6),
        sw(4, 5, 0),
        jal(0, 0),
    ];
    load_words(&mut machine, TRAP_ADDR, &trap_handler);
    let prog = match mode {
        0 => fill_buffer_program(false),
        1 => fill_buffer_program(true),
        2 => vec![
            lw(14, 10, buf_bytes as i32),
            lui(4, 0x100),
            lui(5, 0x5),
            addi(5, 5, 0x555),
            sw(4, 5, 0),
            jal(0, 0),
        ],
        _ => vec![
            addi(13, 0, 0x5a),
            sw(10, 13, -4),
            lui(4, 0x100),
            lui(5, 0x5),
            addi(5, 5, 0x555),
            sw(4, 5, 0),
            jal(0, 0),
        ],
    };
    load_words(&mut machine, platform::RAM, &prog);
    machine.hart_mut(0).registers[10] = buf_addr;
    machine.hart_mut(0).registers[11] = u64::from(count);
    set_pc(&mut machine, CapabilityKind::None, platform::RAM);
    machine.run(10_000, &mut outbox);
    let end = machine.end;
    let hart = machine.hart(0);
    let mcause = hart.csrs.mcause;
    let mtval = hart.csrs.mtval;
    let written = machine.bus.memory.read(buf_addr + buf_bytes - 4, 4);
    outbox.release();
    machine.release();
    (end, mcause, mtval, written)
}

#[test]
fn runtime_crosscheck_clean_bounded_passes_and_oob_traps_at_exact_boundary() {
    on_a_large_stack(|| {
        let buf_addr = platform::RAM + 0x2000;
        let buf_end = buf_addr + 64;

        let (end, mcause, mtval, written) = run_buffer_crosscheck(0);
        assert!(end == Some(EndReason::Firmware(0)));
        assert_eq!(mcause, 0);
        assert_eq!(mtval, 0);
        assert_eq!(written, 0x5a);

        let (end, mcause, mtval, written) = run_buffer_crosscheck(1);
        assert!(end == Some(EndReason::Firmware(1)));
        assert_eq!(mcause, 7);
        assert_eq!(mtval, buf_end);
        assert_eq!(written, 0x5a);

        let (end, mcause, mtval, _) = run_buffer_crosscheck(2);
        assert!(end == Some(EndReason::Firmware(1)));
        assert_eq!(mcause, 5);
        assert_eq!(mtval, buf_end);

        let (end, mcause, mtval, _) = run_buffer_crosscheck(3);
        assert!(end == Some(EndReason::Firmware(1)));
        assert_eq!(mcause, 7);
        assert_eq!(mtval, buf_addr - 4);
    });
}
