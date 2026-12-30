// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common_riscv::capability::cheriot::Capability as CheriotCap;
use cap_common_riscv::capability::y::Capability as Y128;
use cap_common_riscv::capability::y::PointerMode;
use cap_common_riscv::encoding::order::SLOTS;
use cap_common_riscv::encoding::word::encode;
use cap_common_riscv::flavour::Flavour;
use cap_common_riscv::tables::Tables;
use cap_common_riscv::tables::set::Set;
use cap_riscv::devices::platform;
use cap_riscv::isa::Isa;
use cap_riscv::machine::CapabilityKind;
use cap_riscv::machine::Machine;
use cap_riscv::machine::MachineOptions;
use cap_riscv::machine::Timing;
use cap_riscv::machine::core_timing::CoreTiming;
use cap_riscv::machine::status;
use cap_riscv::machine::trap::CapabilityException;
use cap_riscv::machine::trap::ExceptionCause;
use cap_riscv::transport::Outbox;

const REVOCATION_BITS: u64 = 0x8300_0000;

fn on_a_large_stack(test: fn()) {
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(test)
        .expect("a thread")
        .join()
        .expect("the test passes");
}

fn load_set(flavour: Flavour, triple: &[u8]) -> Box<Set> {
    let mut system = System::new();
    let dir = std::env::temp_dir().to_string_lossy().into_owned();
    let mut set = Box::new(Set::new());
    if let Err(problem) = Tables::load(&mut system, dir.as_bytes(), flavour, &mut set) {
        panic!("Tables::load: {}", String::from_utf8_lossy(problem.text()));
    }
    let mut target = Target::new();
    if let Err(problem) = target.parse(b"--target", triple) {
        panic!("Target::parse: {}", String::from_utf8_lossy(problem.text()));
    }
    if let Err(problem) = target.check(&mut system, dir.as_bytes()) {
        panic!("Target::check: {}", String::from_utf8_lossy(problem.text()));
    }
    if flavour == Flavour::Y {
        for t in 0..set.table_count {
            if set.tables[t].y() {
                let mut allowed = b"y=".to_vec();
                allowed.extend_from_slice(set.tables[t].version());
                if let Err(problem) = target.parse(b"--allow-draft", &allowed) {
                    panic!(
                        "Target::parse(--allow-draft): {}",
                        String::from_utf8_lossy(problem.text())
                    );
                }
                break;
            }
        }
    }
    if let Err(problem) = set.select(&target) {
        panic!("Set::select: {}", String::from_utf8_lossy(problem.text()));
    }
    set
}

fn enc(set: &Set, mnemonic: &[u8], vals: &[i64]) -> u32 {
    let row = (0..set.row_count)
        .find(|&r| set.rows[r].usable && !set.rows[r].alias && set.rows[r].name.get() == mnemonic)
        .unwrap_or_else(|| panic!("row not found: {}", String::from_utf8_lossy(mnemonic)));
    let mut slots = [0i64; SLOTS];
    for (i, &v) in vals.iter().enumerate() {
        slots[i] = v;
    }
    match encode(set, row, &slots) {
        Ok(w) => w,
        Err(_) => panic!(
            "encode {} {:?} failed",
            String::from_utf8_lossy(mnemonic),
            vals
        ),
    }
}

fn build_machine(machine: &mut Machine, isa_text: &[u8], caps: CapabilityKind, memory: u64) {
    let mut options = MachineOptions::BLANK;
    options.capabilities = caps;
    options.clock = 100_000_000;
    options.core = CoreTiming::Plain;
    options.harts = 1;
    options.isa = Isa::parse_target(isa_text, b"m")
        .unwrap_or_else(|e| panic!("{}", String::from_utf8_lossy(e.text())));
    options.memory = memory;
    options.quantum = 1000;
    options.timebase = 10_000_000;
    options.timing = Timing::Exact;
    options.uart_register_spacing = 1;
    if let Err(e) = machine.build(&options) {
        panic!("{}", String::from_utf8_lossy(e.text()));
    }
}

fn load_words(machine: &mut Machine, addr: u64, words: &[u32]) {
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for &w in words {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    if let Err(e) = machine.load_memory(addr, &bytes) {
        panic!("load_memory: {}", String::from_utf8_lossy(e.text()));
    }
}

fn set_cheriot_reg(machine: &mut Machine, reg: usize, cap: CheriotCap) {
    let hart = machine.hart_mut(0);
    hart.registers[reg] = u64::from(cap.address);
    hart.metadata[reg] = cap.metadata();
    if cap.tag {
        hart.tags |= 1u32 << reg;
    } else {
        hart.tags &= !(1u32 << reg);
    }
}

fn get_cheriot_reg(machine: &Machine, reg: usize) -> CheriotCap {
    let hart = machine.hart(0);
    CheriotCap::from_parts(
        hart.tags & (1u32 << reg) != 0,
        hart.metadata[reg],
        hart.registers[reg],
    )
}

fn set_y_reg(machine: &mut Machine, reg: usize, cap: Y128) {
    let hart = machine.hart_mut(0);
    hart.registers[reg] = cap.address;
    hart.metadata[reg] = cap.metadata;
    if cap.tag {
        hart.tags |= 1u32 << reg;
    } else {
        hart.tags &= !(1u32 << reg);
    }
}

fn get_y_reg(machine: &Machine, reg: usize) -> Y128 {
    let hart = machine.hart(0);
    Y128::from_parts(
        hart.tags & (1u32 << reg) != 0,
        hart.metadata[reg],
        hart.registers[reg],
    )
}

fn y_cap_root() -> Y128 {
    Y128::root().with_mode(PointerMode::Capability)
}

fn step_n(machine: &mut Machine, outbox: &mut Outbox, count: usize) {
    for _ in 0..count {
        machine.step(outbox);
    }
}

fn revoke_granule(machine: &mut Machine, granule: u64) {
    let byte_addr = REVOCATION_BITS + ((granule - platform::RAM) >> 6);
    let bit = 1u64 << ((granule >> 3) & 7);
    let cur = machine.bus.memory.read(byte_addr, 1);
    machine.bus.memory.write(byte_addr, 1, cur | bit);
}

#[test]
fn cheriot_overlapping_non_cap_stores_clear_tags() {
    on_a_large_stack(|| {
        let set = load_set(Flavour::Cheriot, b"rv32emc_xcheriot");
        let mut machine = Machine::BLANK;
        build_machine(
            &mut machine,
            b"rv32emc_zicsr_xcheriot",
            CapabilityKind::Cheriot,
            4 << 20,
        );
        let mut outbox = Outbox::create().ok().expect("outbox");

        let code = platform::RAM;
        let slot = platform::RAM + 0x4000;
        let auth = CheriotCap::memory_root()
            .set_bounds(slot as u32, 32)
            .capability;
        let payload = CheriotCap::memory_root()
            .set_bounds((slot + 0x100) as u32, 64)
            .capability;

        let cases: &[(&[u8], i64, bool)] = &[
            (b"sb", 0, false),
            (b"sb", 1, false),
            (b"sb", 3, false),
            (b"sb", 4, false),
            (b"sb", 7, false),
            (b"sh", 0, false),
            (b"sh", 2, false),
            (b"sh", 4, false),
            (b"sh", 6, false),
            (b"sw", 0, false),
            (b"sw", 4, false),
            (b"sh", 7, true),
        ];

        for &(op, off, clears_second) in cases {
            assert!(machine.bus.write_cheriot(slot, payload));
            assert!(machine.bus.write_cheriot(slot + 8, payload));
            assert!(machine.bus.read_cheriot(slot).unwrap().tag);
            assert!(machine.bus.read_cheriot(slot + 8).unwrap().tag);

            let insn = enc(&set, op, &[11, 10, off]);
            load_words(&mut machine, code, &[insn]);
            machine.hart_mut(0).pc = code;
            machine.hart_mut(0).capability_registers.pcc = CheriotCap::executable_root()
                .set_address(code as u32)
                .capability;
            set_cheriot_reg(&mut machine, 10, auth);
            machine.hart_mut(0).registers[11] = 0x1234_5678;

            step_n(&mut machine, &mut outbox, 1);

            let first = machine.bus.read_cheriot(slot).unwrap();
            let second = machine.bus.read_cheriot(slot + 8).unwrap();
            assert!(
                !first.tag,
                "CHERIoT {} at +{} must clear tag on granule 0",
                String::from_utf8_lossy(op),
                off
            );
            assert_eq!(
                second.tag,
                !clears_second,
                "CHERIoT {} at +{} adjacent granule tag mismatch",
                String::from_utf8_lossy(op),
                off
            );
        }

        outbox.release();
        machine.release();
    });
}

#[test]
fn rvy_overlapping_non_cap_stores_clear_tags() {
    on_a_large_stack(|| {
        let set = load_set(Flavour::Y, b"rv64imacy");
        let mut machine = Machine::BLANK;
        build_machine(&mut machine, b"rv64imacy_zicsr", CapabilityKind::Y, 4 << 20);
        let mut outbox = Outbox::create().ok().expect("outbox");

        let code = platform::RAM;
        let slot = platform::RAM + 0x4000;
        let auth = Y128::root()
            .set_bounds(slot, u128::from(slot + 64))
            .capability;
        let payload = Y128::root()
            .set_bounds(slot + 0x100, u128::from(slot + 0x180))
            .capability;

        let cases: &[(&[u8], i64, bool)] = &[
            (b"sb", 0, false),
            (b"sb", 7, false),
            (b"sb", 8, false),
            (b"sb", 15, false),
            (b"sh", 0, false),
            (b"sh", 14, false),
            (b"sw", 0, false),
            (b"sw", 12, false),
            (b"sd", 0, false),
            (b"sd", 8, false),
            (b"sh", 15, true),
        ];

        for &(op, off, clears_second) in cases {
            assert!(machine.bus.write_y(slot, payload));
            assert!(machine.bus.write_y(slot + 16, payload));
            assert!(machine.bus.read_y(slot).unwrap().tag);
            assert!(machine.bus.read_y(slot + 16).unwrap().tag);

            let insn = enc(&set, op, &[11, 10, off]);
            load_words(&mut machine, code, &[insn]);
            machine.hart_mut(0).pc = code;
            machine.hart_mut(0).y_registers.pcc = y_cap_root().set_address(code).capability;
            machine.hart_mut(0).y_registers.fetch_window = None;
            set_y_reg(&mut machine, 10, auth);
            machine.hart_mut(0).registers[11] = 0xdead_beef_cafe_babe;

            step_n(&mut machine, &mut outbox, 1);

            let first = machine.bus.read_y(slot).unwrap();
            let second = machine.bus.read_y(slot + 16).unwrap();
            assert!(
                !first.tag,
                "RV64Y {} at +{} must clear tag on granule 0",
                String::from_utf8_lossy(op),
                off
            );
            assert_eq!(
                second.tag,
                !clears_second,
                "RV64Y {} at +{} adjacent granule tag mismatch",
                String::from_utf8_lossy(op),
                off
            );
        }

        outbox.release();
        machine.release();
    });
}

#[test]
fn cheriot_sealed_caps_trap_on_mem_clear_on_arith_and_sentries_unseal_only_into_pcc() {
    on_a_large_stack(|| {
        let set = load_set(Flavour::Cheriot, b"rv32emc_xcheriot");
        let mut machine = Machine::BLANK;
        build_machine(
            &mut machine,
            b"rv32emc_zicsr_xcheriot",
            CapabilityKind::Cheriot,
            4 << 20,
        );
        let mut outbox = Outbox::create().ok().expect("outbox");

        let code = platform::RAM;
        let trap_pc = platform::RAM + 0x1000;
        let target_pc = platform::RAM + 0x2000;
        let data_addr = platform::RAM + 0x4000;

        let sealed_data = CheriotCap::memory_root()
            .set_bounds(data_addr as u32, 64)
            .capability
            .sealed_as(9);

        for &(op, vals) in &[
            (&b"lw"[..], [11i64, 10, 0]),
            (&b"sw"[..], [11, 10, 0]),
            (&b"lc"[..], [11, 10, 0]),
            (&b"sc"[..], [11, 10, 0]),
        ] {
            load_words(&mut machine, code, &[enc(&set, op, &vals)]);
            let hart = machine.hart_mut(0);
            hart.pc = code;
            hart.capability_registers.pcc = CheriotCap::executable_root()
                .set_address(code as u32)
                .capability;
            hart.capability_registers.mtcc = CheriotCap::executable_root()
                .set_address(trap_pc as u32)
                .capability;
            hart.csrs.mcause = 0;
            hart.csrs.mtval = 0;
            set_cheriot_reg(&mut machine, 10, sealed_data);

            step_n(&mut machine, &mut outbox, 1);

            assert_eq!(
                machine.hart(0).pc,
                trap_pc,
                "CHERIoT {} on sealed cap must trap",
                String::from_utf8_lossy(op)
            );
            assert_eq!(machine.hart(0).csrs.mcause, ExceptionCause::Cheri.code());
            assert_eq!(
                machine.hart(0).csrs.mtval,
                CapabilityException::Seal.value(10)
            );
        }

        load_words(
            &mut machine,
            code,
            &[
                enc(&set, b"cincaddrimm", &[11, 10, 4]),
                enc(&set, b"csetaddr", &[12, 10, 13]),
                enc(&set, b"csetbounds", &[14, 10, 15]),
            ],
        );
        machine.hart_mut(0).pc = code;
        machine.hart_mut(0).capability_registers.pcc = CheriotCap::executable_root()
            .set_address(code as u32)
            .capability;
        set_cheriot_reg(&mut machine, 10, sealed_data);
        machine.hart_mut(0).registers[13] = data_addr;
        machine.hart_mut(0).registers[15] = 16;
        step_n(&mut machine, &mut outbox, 3);
        assert!(!get_cheriot_reg(&machine, 11).tag, "cincaddrimm sealed");
        assert!(!get_cheriot_reg(&machine, 12).tag, "csetaddr sealed");
        assert!(!get_cheriot_reg(&machine, 14).tag, "csetbounds sealed");

        let forward_sentry = CheriotCap::executable_root()
            .set_address(target_pc as u32)
            .capability
            .sealed_as(2);
        load_words(
            &mut machine,
            code,
            &[
                enc(&set, b"cjalr", &[1, 10, 0]),
                enc(&set, b"addi", &[12, 0, 77]),
            ],
        );
        load_words(&mut machine, target_pc, &[enc(&set, b"cjalr", &[0, 1, 0])]);
        {
            let hart = machine.hart_mut(0);
            hart.pc = code;
            hart.csrs.mstatus |= status::MIE;
            hart.capability_registers.pcc = CheriotCap::executable_root()
                .set_address(code as u32)
                .capability;
            hart.capability_registers.mtcc = CheriotCap::executable_root()
                .set_address(trap_pc as u32)
                .capability;
        }
        set_cheriot_reg(&mut machine, 10, forward_sentry);

        step_n(&mut machine, &mut outbox, 1);
        assert_eq!(machine.hart(0).pc, target_pc);
        assert!(!machine.hart(0).capability_registers.pcc.is_sealed());
        assert!(machine.hart(0).capability_registers.pcc.tag);
        assert!(
            get_cheriot_reg(&machine, 10).is_sealed(),
            "source sentry register c10 must remain sealed"
        );
        assert_eq!(machine.hart(0).csrs.mstatus & status::MIE, 0);
        let ra = get_cheriot_reg(&machine, 1);
        assert!(ra.tag && ra.backward_sentry() && ra.object_type == 5);

        step_n(&mut machine, &mut outbox, 1);
        assert_eq!(machine.hart(0).pc, code + 4);
        assert!(!machine.hart(0).capability_registers.pcc.is_sealed());
        assert!(
            get_cheriot_reg(&machine, 1).is_sealed(),
            "ra backward sentry must remain sealed in register"
        );
        assert_ne!(machine.hart(0).csrs.mstatus & status::MIE, 0);

        let bad_cases: &[(u32, u32, i64, CheriotCap, &str)] = &[
            (1, 10, 4, forward_sentry, "sentry with non-zero offset"),
            (1, 10, 0, sealed_data, "sealed data otype=9"),
            (
                0,
                1,
                0,
                CheriotCap::executable_root()
                    .set_address(target_pc as u32)
                    .capability,
                "unsealed ra on cret",
            ),
        ];
        for &(cd, cs1, imm, cap, label) in bad_cases {
            load_words(
                &mut machine,
                code,
                &[enc(&set, b"cjalr", &[i64::from(cd), i64::from(cs1), imm])],
            );
            let hart = machine.hart_mut(0);
            hart.pc = code;
            hart.capability_registers.pcc = CheriotCap::executable_root()
                .set_address(code as u32)
                .capability;
            hart.capability_registers.mtcc = CheriotCap::executable_root()
                .set_address(trap_pc as u32)
                .capability;
            hart.csrs.mcause = 0;
            hart.csrs.mtval = 0;
            set_cheriot_reg(&mut machine, cs1 as usize, cap);

            step_n(&mut machine, &mut outbox, 1);
            assert_eq!(machine.hart(0).pc, trap_pc, "expected trap for {label}");
            assert_eq!(machine.hart(0).csrs.mcause, ExceptionCause::Cheri.code());
            assert_eq!(
                machine.hart(0).csrs.mtval,
                CapabilityException::Seal.value(cs1)
            );
        }

        outbox.release();
        machine.release();
    });
}

#[test]
fn rvy_sealed_caps_trap_on_mem_clear_on_arith_and_sentries_unseal_only_into_pcc() {
    on_a_large_stack(|| {
        let set = load_set(Flavour::Y, b"rv64imacy");
        let mut machine = Machine::BLANK;
        build_machine(&mut machine, b"rv64imacy_zicsr", CapabilityKind::Y, 4 << 20);
        let mut outbox = Outbox::create().ok().expect("outbox");

        let code = platform::RAM;
        let trap_pc = platform::RAM + 0x1000;
        let target_pc = platform::RAM + 0x2000;
        let data_addr = platform::RAM + 0x4000;

        let sealed_data = Y128::root()
            .set_bounds(data_addr, u128::from(data_addr + 64))
            .capability
            .sealed();

        for &(op, vals, expect_cause) in &[
            (&b"ld"[..], [11i64, 10, 0], ExceptionCause::CheriLoadAccess),
            (&b"sd"[..], [11, 10, 0], ExceptionCause::CheriStoreAccess),
            (&b"ly"[..], [11, 10, 0], ExceptionCause::CheriLoadAccess),
            (&b"sy"[..], [11, 10, 0], ExceptionCause::CheriStoreAccess),
        ] {
            load_words(&mut machine, code, &[enc(&set, op, &vals)]);
            let hart = machine.hart_mut(0);
            hart.pc = code;
            hart.y_registers.pcc = y_cap_root().set_address(code).capability;
            hart.y_registers.fetch_window = None;
            hart.y_registers.mtvec = y_cap_root().set_address(trap_pc).capability;
            hart.csrs.mtvec = trap_pc;
            hart.csrs.mcause = 0;
            set_y_reg(&mut machine, 10, sealed_data);

            step_n(&mut machine, &mut outbox, 1);
            assert_eq!(
                machine.hart(0).pc,
                trap_pc,
                "RV64Y {} on sealed cap must trap",
                String::from_utf8_lossy(op)
            );
            assert_eq!(machine.hart(0).csrs.mcause, expect_cause.code());
        }

        load_words(
            &mut machine,
            code,
            &[
                enc(&set, b"yaddi", &[11, 10, 8]),
                enc(&set, b"yaddrw", &[12, 10, 13]),
                enc(&set, b"ybndsw", &[14, 10, 15]),
            ],
        );
        {
            let hart = machine.hart_mut(0);
            hart.pc = code;
            hart.y_registers.pcc = y_cap_root().set_address(code).capability;
            hart.y_registers.fetch_window = None;
            hart.registers[13] = data_addr;
            hart.registers[15] = 16;
        }
        set_y_reg(&mut machine, 10, sealed_data);
        step_n(&mut machine, &mut outbox, 3);
        assert!(!get_y_reg(&machine, 11).tag, "yaddi sealed");
        assert!(!get_y_reg(&machine, 12).tag, "yaddrw sealed");
        assert!(!get_y_reg(&machine, 14).tag, "ybndsw sealed");

        let sentry = y_cap_root().set_address(target_pc).capability.sealed();
        load_words(&mut machine, code, &[enc(&set, b"jalr", &[1, 10, 0])]);
        load_words(&mut machine, target_pc, &[enc(&set, b"addi", &[12, 0, 99])]);
        {
            let hart = machine.hart_mut(0);
            hart.pc = code;
            hart.y_registers.pcc = y_cap_root().set_address(code).capability;
            hart.y_registers.fetch_window = None;
            hart.y_registers.mtvec = y_cap_root().set_address(trap_pc).capability;
            hart.csrs.mtvec = trap_pc;
        }
        set_y_reg(&mut machine, 10, sentry);
        step_n(&mut machine, &mut outbox, 1);
        assert_eq!(machine.hart(0).pc, target_pc);
        assert!(machine.hart(0).y_registers.pcc.tag);
        assert!(!machine.hart(0).y_registers.pcc.is_sealed());
        assert!(
            get_y_reg(&machine, 10).is_sealed(),
            "source sentry c10 must remain sealed"
        );
        let link = get_y_reg(&machine, 1);
        assert!(link.tag && link.is_sealed() && link.address == code + 4);
        step_n(&mut machine, &mut outbox, 1);
        assert_eq!(machine.hart(0).registers[12], 99);

        load_words(&mut machine, code, &[enc(&set, b"jalr", &[0, 10, 4])]);
        {
            let hart = machine.hart_mut(0);
            hart.pc = code;
            hart.y_registers.pcc = y_cap_root().set_address(code).capability;
            hart.y_registers.fetch_window = None;
            hart.y_registers.mtvec = y_cap_root().set_address(trap_pc).capability;
            hart.csrs.mtvec = trap_pc;
            hart.csrs.mcause = 0;
        }
        set_y_reg(&mut machine, 10, sentry);
        step_n(&mut machine, &mut outbox, 2);
        assert_eq!(machine.hart(0).pc, trap_pc);
        assert_eq!(
            machine.hart(0).csrs.mcause,
            ExceptionCause::CheriInstructionAccess.code()
        );

        outbox.release();
        machine.release();
    });
}

#[test]
fn cheriot_revocation_shadow_filters_loads_and_across_traps() {
    on_a_large_stack(|| {
        let set = load_set(Flavour::Cheriot, b"rv32emac_xcheriot");
        let mut machine = Machine::BLANK;
        build_machine(
            &mut machine,
            b"rv32emac_zicsr_xcheriot",
            CapabilityKind::Cheriot,
            64 << 20,
        );
        let mut outbox = Outbox::create().ok().expect("outbox");

        let code = platform::RAM;
        let handler = platform::RAM + 0x1000;
        let slot_rev = platform::RAM + 0x4000;
        let slot_adj = platform::RAM + 0x4008;
        let slot_seal = platform::RAM + 0x4010;
        let target_rev = platform::RAM + 0x8000;
        let target_adj = platform::RAM + 0x8008;

        let auth = CheriotCap::memory_root()
            .set_bounds(slot_rev as u32, 64)
            .capability;
        let cap_rev = CheriotCap::memory_root()
            .set_bounds(target_rev as u32, 8)
            .capability;
        let cap_adj = CheriotCap::memory_root()
            .set_bounds(target_adj as u32, 8)
            .capability;
        let cap_seal = CheriotCap::sealing_root()
            .set_bounds(target_rev as u32, 16)
            .capability;

        assert!(machine.bus.write_cheriot(slot_rev, cap_rev));
        assert!(machine.bus.write_cheriot(slot_adj, cap_adj));
        assert!(machine.bus.write_cheriot(slot_seal, cap_seal));

        load_words(
            &mut machine,
            code,
            &[
                enc(&set, b"lc", &[11, 10, 0]),
                enc(&set, b"clr.c", &[12, 10]),
                enc(&set, b"camoswap.c", &[13, 11, 10]),
            ],
        );
        machine.hart_mut(0).pc = code;
        machine.hart_mut(0).capability_registers.pcc = CheriotCap::executable_root()
            .set_address(code as u32)
            .capability;
        set_cheriot_reg(&mut machine, 10, auth);
        step_n(&mut machine, &mut outbox, 3);
        assert!(get_cheriot_reg(&machine, 11).tag, "lc before revoke");
        assert!(get_cheriot_reg(&machine, 12).tag, "clr.c before revoke");
        assert!(
            get_cheriot_reg(&machine, 13).tag,
            "camoswap.c before revoke"
        );

        revoke_granule(&mut machine, target_rev);
        assert!(machine.bus.write_cheriot(slot_rev, cap_rev));

        load_words(
            &mut machine,
            code,
            &[
                enc(&set, b"lc", &[11, 10, 0]),
                enc(&set, b"clr.c", &[12, 10]),
                enc(&set, b"camoswap.c", &[13, 14, 10]),
                enc(&set, b"lc", &[14, 10, 8]),
                enc(&set, b"lc", &[15, 10, 16]),
            ],
        );
        machine.hart_mut(0).pc = code;
        machine.hart_mut(0).capability_registers.pcc = CheriotCap::executable_root()
            .set_address(code as u32)
            .capability;
        set_cheriot_reg(&mut machine, 10, auth);
        set_cheriot_reg(&mut machine, 14, cap_rev);
        step_n(&mut machine, &mut outbox, 5);
        assert!(
            !get_cheriot_reg(&machine, 11).tag,
            "lc must strip revoked cap"
        );
        assert!(
            !get_cheriot_reg(&machine, 12).tag,
            "clr.c must strip revoked cap"
        );
        assert!(
            !get_cheriot_reg(&machine, 13).tag,
            "camoswap.c must strip revoked cap"
        );
        assert!(
            get_cheriot_reg(&machine, 14).tag,
            "adjacent unrevoked granule must keep tag"
        );
        assert!(
            get_cheriot_reg(&machine, 15).tag,
            "sealing capability must not be stripped by revocation shadow"
        );

        let shadow_byte_adj = REVOCATION_BITS + ((target_adj - platform::RAM) >> 6);
        let shadow_bit_adj = 1i64 << ((target_adj >> 3) & 7);
        let shadow_auth = CheriotCap::memory_root()
            .set_bounds(shadow_byte_adj as u32, 8)
            .capability;

        load_words(
            &mut machine,
            code,
            &[
                enc(&set, b"sc", &[11, 10, 8]),
                enc(&set, b"ecall", &[]),
                enc(&set, b"lc", &[12, 10, 8]),
            ],
        );
        load_words(
            &mut machine,
            handler,
            &[
                enc(&set, b"addi", &[7, 0, shadow_bit_adj]),
                enc(&set, b"sb", &[7, 6, 0]),
                enc(&set, b"cspecialrw", &[7, 31, 0]),
                enc(&set, b"cincaddrimm", &[7, 7, 4]),
                enc(&set, b"cspecialrw", &[0, 31, 7]),
                enc(&set, b"mret", &[]),
            ],
        );
        {
            let hart = machine.hart_mut(0);
            hart.pc = code;
            hart.capability_registers.pcc = CheriotCap::executable_root()
                .set_address(code as u32)
                .capability;
            hart.capability_registers.mtcc = CheriotCap::executable_root()
                .set_address(handler as u32)
                .capability;
        }
        set_cheriot_reg(&mut machine, 10, auth);
        set_cheriot_reg(&mut machine, 11, cap_adj);
        set_cheriot_reg(&mut machine, 6, shadow_auth);

        step_n(&mut machine, &mut outbox, 9);
        assert_eq!(machine.hart(0).pc, code + 12);
        assert!(
            !get_cheriot_reg(&machine, 12).tag,
            "capability reloaded after trap-driven revocation + mret must have tag cleared"
        );

        outbox.release();
        machine.release();
    });
}

#[test]
fn store_local_enforcement_on_cheriot_and_rvy() {
    on_a_large_stack(|| {
        let ch_set = load_set(Flavour::Cheriot, b"rv32emac_xcheriot");
        let mut ch = Machine::BLANK;
        build_machine(
            &mut ch,
            b"rv32emac_zicsr_xcheriot",
            CapabilityKind::Cheriot,
            4 << 20,
        );
        let mut outbox = Outbox::create().ok().expect("outbox");

        let code = platform::RAM;
        let slot_no_sl = platform::RAM + 0x4000;
        let slot_with_sl = platform::RAM + 0x4100;

        let mut auth_no_sl = CheriotCap::memory_root()
            .set_bounds(slot_no_sl as u32, 32)
            .capability;
        auth_no_sl.store_local = false;

        let auth_with_sl = CheriotCap::memory_root()
            .set_bounds(slot_with_sl as u32, 32)
            .capability;
        assert!(auth_with_sl.store_local);

        let mut local_stack_cap = CheriotCap::memory_root()
            .set_bounds((platform::RAM + 0x6000) as u32, 64)
            .capability;
        local_stack_cap.global = false;

        let global_cap = CheriotCap::memory_root()
            .set_bounds((platform::RAM + 0x7000) as u32, 64)
            .capability;
        assert!(global_cap.global);

        load_words(
            &mut ch,
            code,
            &[
                enc(&ch_set, b"sc", &[12, 10, 0]),
                enc(&ch_set, b"sc", &[13, 10, 8]),
                enc(&ch_set, b"sc", &[12, 11, 0]),
                enc(&ch_set, b"cincaddrimm", &[14, 10, 16]),
                enc(&ch_set, b"clr.c", &[15, 14]),
                enc(&ch_set, b"csc.c", &[15, 12, 14]),
                enc(&ch_set, b"cincaddrimm", &[14, 10, 24]),
                enc(&ch_set, b"camoswap.c", &[15, 12, 14]),
            ],
        );
        ch.hart_mut(0).pc = code;
        ch.hart_mut(0).capability_registers.pcc = CheriotCap::executable_root()
            .set_address(code as u32)
            .capability;
        set_cheriot_reg(&mut ch, 10, auth_no_sl);
        set_cheriot_reg(&mut ch, 11, auth_with_sl);
        set_cheriot_reg(&mut ch, 12, local_stack_cap);
        set_cheriot_reg(&mut ch, 13, global_cap);

        step_n(&mut ch, &mut outbox, 8);
        assert!(
            !ch.bus.read_cheriot(slot_no_sl).unwrap().tag,
            "CHERIoT sc of local cap through authority without StoreLocal must clear tag"
        );
        assert!(
            ch.bus.read_cheriot(slot_no_sl + 8).unwrap().tag,
            "CHERIoT sc of global cap through authority without StoreLocal must keep tag"
        );
        assert!(
            ch.bus.read_cheriot(slot_with_sl).unwrap().tag,
            "CHERIoT sc of local cap through authority with StoreLocal must keep tag"
        );
        assert!(
            !ch.bus.read_cheriot(slot_no_sl + 16).unwrap().tag,
            "CHERIoT csc.c of local cap without StoreLocal must clear tag"
        );
        assert!(
            !ch.bus.read_cheriot(slot_no_sl + 24).unwrap().tag,
            "CHERIoT camoswap.c of local cap without StoreLocal must clear tag"
        );
        ch.release();

        let y_set = load_set(Flavour::Y, b"rv64imacy");
        let mut ym = Machine::BLANK;
        build_machine(&mut ym, b"rv64imacy_zicsr", CapabilityKind::Y, 4 << 20);

        let mut no_sl_perms = Y128::root().permissions();
        no_sl_perms.store_local = false;
        let y_auth_no_sl = Y128::root()
            .set_bounds(slot_no_sl, u128::from(slot_no_sl + 64))
            .capability
            .with_permissions(no_sl_perms);
        let y_auth_with_sl = Y128::root()
            .set_bounds(slot_with_sl, u128::from(slot_with_sl + 64))
            .capability;
        let y_local_cap = Y128::root()
            .set_bounds(platform::RAM + 0x6000, u128::from(platform::RAM + 0x6040))
            .capability
            .with_level(0);
        let y_global_cap = Y128::root()
            .set_bounds(platform::RAM + 0x7000, u128::from(platform::RAM + 0x7040))
            .capability
            .with_level(1);

        load_words(
            &mut ym,
            code,
            &[
                enc(&y_set, b"sy", &[12, 10, 0]),
                enc(&y_set, b"sy", &[13, 10, 16]),
                enc(&y_set, b"sy", &[12, 11, 0]),
                enc(&y_set, b"yaddi", &[14, 10, 32]),
                enc(&y_set, b"lr.y", &[15, 14]),
                enc(&y_set, b"sc.y", &[15, 12, 14]),
                enc(&y_set, b"yaddi", &[14, 10, 48]),
                enc(&y_set, b"amoswap.y", &[15, 12, 14]),
            ],
        );
        ym.hart_mut(0).pc = code;
        ym.hart_mut(0).y_registers.pcc = y_cap_root().set_address(code).capability;
        ym.hart_mut(0).y_registers.fetch_window = None;
        set_y_reg(&mut ym, 10, y_auth_no_sl);
        set_y_reg(&mut ym, 11, y_auth_with_sl);
        set_y_reg(&mut ym, 12, y_local_cap);
        set_y_reg(&mut ym, 13, y_global_cap);

        step_n(&mut ym, &mut outbox, 8);
        assert!(
            !ym.bus.read_y(slot_no_sl).unwrap().tag,
            "RV64Y sy of local cap without StoreLocal must clear tag"
        );
        assert!(
            ym.bus.read_y(slot_no_sl + 16).unwrap().tag,
            "RV64Y sy of global cap without StoreLocal must keep tag"
        );
        assert!(
            ym.bus.read_y(slot_with_sl).unwrap().tag,
            "RV64Y sy of local cap with StoreLocal must keep tag"
        );
        assert!(
            !ym.bus.read_y(slot_no_sl + 32).unwrap().tag,
            "RV64Y sc.y of local cap without StoreLocal must clear tag"
        );
        assert!(
            !ym.bus.read_y(slot_no_sl + 48).unwrap().tag,
            "RV64Y amoswap.y of local cap without StoreLocal must clear tag"
        );

        outbox.release();
        ym.release();
    });
}

#[test]
fn five_class_negative_capability_security_and_representable_padding_suite() {
    on_a_large_stack(|| {
        // Class 2: Compressed-bounds representability & padding disjointness (CAP-012)
        // RV64Y: 4,097 B is unrepresentable -> exact set_bounds reports !exact; rounded length = 4,104 B.
        let y_base = platform::RAM + 0x1_0000;
        let y_req = 4097u64;
        let y_round_len = Y128::representable_length(y_req);
        let y_align_mask = Y128::representable_mask(y_req);
        assert_eq!(y_round_len, 4104, "RV64Y 4,097 B must round to 4,104 B");
        let y_inexact = Y128::root().set_bounds(y_base, u128::from(y_base + y_req));
        assert!(!y_inexact.exact, "RV64Y 4,097 B must not be exact");
        let y_adj_base = (y_base + y_round_len + !y_align_mask) & y_align_mask;
        let y_first = Y128::root()
            .set_bounds(y_base, u128::from(y_base + y_round_len))
            .capability;
        let y_second = Y128::root()
            .set_bounds(y_adj_base, u128::from(y_adj_base + 64))
            .capability;
        assert!(
            y_first.bounds().unwrap().top <= u128::from(y_second.bounds().unwrap().base),
            "RV64Y padded adjacent objects must remain disjoint"
        );

        // CHERIoT v1.0: >511-unit window (513 B -> exponent 1 -> 514 B) must round cleanly and stay disjoint.
        let c_base = (platform::RAM + 0x1_0000) as u32;
        let c_req = 513u32;
        let c_round_len = CheriotCap::representable_length(c_req);
        assert!(c_round_len >= c_req && c_round_len.is_multiple_of(2));
        let c_inexact = CheriotCap::memory_root().set_bounds(c_base, c_req);
        assert!(!c_inexact.exact, "CHERIoT 513 B must not be exact");
        let c_first = CheriotCap::memory_root()
            .set_bounds(c_base, c_round_len)
            .capability;
        let c_second = CheriotCap::memory_root()
            .set_bounds(c_base + c_round_len, 64)
            .capability;
        assert!(
            c_first.bounds().top <= c_second.bounds().base,
            "CHERIoT padded adjacent objects must remain disjoint"
        );

        // Class 1, 2 (YBNDSW tag-clear), 3 (narrow store tag-clear & monotonicity) on live cap-riscv RV64Y
        let y_set = load_set(Flavour::Y, b"rv64imacy_zba");
        let mut ym = Machine::BLANK;
        build_machine(&mut ym, b"rv64imacy_zba_zicsr", CapabilityKind::Y, 4 << 20);
        let code = platform::RAM + 0x1000;
        let data = platform::RAM + 0x4000;
        let trap_handler = platform::RAM + 0x2000;
        let mut outbox = Outbox::create().ok().expect("outbox");

        // Class 1a: +1 byte spatial overwrite & subobject-safe field overflow trap (T01 Bounds)
        let subobj_cap = Y128::root()
            .set_bounds(data, u128::from(data + 8))
            .capability;
        load_words(
            &mut ym,
            code,
            &[
                enc(&y_set, b"sb", &[11, 10, 8]), // +1 byte past 8-byte subobject -> must trap!
            ],
        );
        // Trap handler simply marks x28 = 42 to prove controlled recovery (OPT-021/SIM-TST-003)
        load_words(&mut ym, trap_handler, &[enc(&y_set, b"addi", &[28, 0, 42])]);
        ym.hart_mut(0).pc = code;
        ym.hart_mut(0).y_registers.pcc = y_cap_root().set_address(code).capability;
        ym.hart_mut(0).y_registers.mtvec = y_cap_root().set_address(trap_handler).capability;
        ym.hart_mut(0).csrs.mtvec = trap_handler;
        ym.hart_mut(0).y_registers.fetch_window = None;
        set_y_reg(&mut ym, 10, subobj_cap);
        ym.hart_mut(0).registers[11] = 0x55;
        step_n(&mut ym, &mut outbox, 1);
        assert_eq!(
            ym.hart(0).csrs.mcause,
            ExceptionCause::CheriStoreAccess.code(),
            "Class 1: +1 B subobject overflow must trap with CheriStoreAccess"
        );
        assert_eq!(ym.hart(0).pc, trap_handler);
        step_n(&mut ym, &mut outbox, 1);
        assert_eq!(
            ym.hart(0).registers[28],
            42,
            "Controlled fault handler must execute cleanly after CHERI trap"
        );

        // Class 3: Narrow scalar byte store over a stored capability clears memory tag -> Tag fault on ly + deref
        let cap_slot = data + 0x100;
        let full_auth = Y128::root()
            .set_bounds(cap_slot, u128::from(cap_slot + 64))
            .capability;
        let victim_cap = Y128::root()
            .set_bounds(data + 0x200, u128::from(data + 0x240))
            .capability;
        load_words(
            &mut ym,
            code + 0x100,
            &[
                enc(&y_set, b"sy", &[12, 10, 0]), // store valid cap at cap_slot
                enc(&y_set, b"sb", &[11, 10, 0]), // narrow 1-byte overwrite clears tag
                enc(&y_set, b"ly", &[13, 10, 0]), // reload corrupted cap into x13 (tag must be 0)
                enc(&y_set, b"lb", &[14, 13, 0]), // dereference untagged cap -> must trap
            ],
        );
        ym.hart_mut(0).pc = code + 0x100;
        ym.hart_mut(0).y_registers.pcc = y_cap_root().set_address(code + 0x100).capability;
        ym.hart_mut(0).y_registers.fetch_window = None;
        ym.hart_mut(0).csrs.mcause = 0;
        set_y_reg(&mut ym, 10, full_auth);
        set_y_reg(&mut ym, 12, victim_cap);
        ym.hart_mut(0).registers[11] = 0xAA;
        step_n(&mut ym, &mut outbox, 3);
        assert!(
            !get_y_reg(&ym, 13).tag,
            "Class 3: narrow scalar overwrite must clear stored capability tag"
        );
        step_n(&mut ym, &mut outbox, 1);
        assert_eq!(
            ym.hart(0).csrs.mcause,
            ExceptionCause::CheriLoadAccess.code(),
            "Class 3: dereferencing untagged capability must trap"
        );

        // Class 4: Post-free CHERIoT revocation load filter clears stale capability tag (SIM-TST-003)
        let ch_set = load_set(Flavour::Cheriot, b"rv32emc_xcheriot");
        let mut ch = Machine::BLANK;
        build_machine(
            &mut ch,
            b"rv32emc_zicsr_xcheriot",
            CapabilityKind::Cheriot,
            64 << 20,
        );
        let stale_target = platform::RAM + 0x8000;
        let stale_slot = platform::RAM + 0x6000;
        let stale_cap = CheriotCap::memory_root()
            .set_bounds(stale_target as u32, 32)
            .capability;
        assert!(ch.bus.write_cheriot(stale_slot, stale_cap));
        revoke_granule(&mut ch, stale_target);
        load_words(
            &mut ch,
            code,
            &[enc(&ch_set, b"lc", &[11, 10, 0])], // load revoked cap -> hardware load filter clears tag
        );
        ch.hart_mut(0).pc = code;
        ch.hart_mut(0).capability_registers.pcc = CheriotCap::executable_root()
            .set_address(code as u32)
            .capability;
        set_cheriot_reg(
            &mut ch,
            10,
            CheriotCap::memory_root()
                .set_bounds(stale_slot as u32, 32)
                .capability,
        );
        step_n(&mut ch, &mut outbox, 1);
        assert!(
            !get_cheriot_reg(&ch, 11).tag,
            "Class 4: CHERIoT revocation load filter must clear tag of freed capability"
        );

        // Class 5: CHERIoT hardware Stack High-Water Mark (mshwm) tracks downward stack stores (CAP-013)
        let stack_base = platform::RAM + 0x9000;
        let stack_top = stack_base + 0x400;
        let stack_write = stack_base + 0x100;
        ch.hart_mut(0).capability_registers.mshwmb = stack_base;
        ch.hart_mut(0).capability_registers.mshwm = stack_top;
        load_words(&mut ch, code + 0x40, &[enc(&ch_set, b"sw", &[12, 10, 0])]);
        ch.hart_mut(0).pc = code + 0x40;
        ch.hart_mut(0).capability_registers.pcc = CheriotCap::executable_root()
            .set_address((code + 0x40) as u32)
            .capability;
        set_cheriot_reg(
            &mut ch,
            10,
            CheriotCap::memory_root()
                .set_bounds(stack_write as u32, 16)
                .capability,
        );
        ch.hart_mut(0).registers[12] = 0xCAFE_BABE;
        step_n(&mut ch, &mut outbox, 1);
        assert_eq!(
            ch.hart(0).capability_registers.mshwm,
            stack_write & !0xf,
            "Class 5: CHERIoT mshwm must move downward to 16-byte aligned store address"
        );

        outbox.release();
        ch.release();
        ym.release();
    });
}

#[test]
fn rv64y_capability_atomics_lr_sc_and_yeq_preserve_tag_bit() {
    on_a_large_stack(|| {
        let y_set = load_set(Flavour::Y, b"rv64imafdc_y");
        let mut ym = Machine::BLANK;
        let mut outbox = Outbox::create().ok().expect("outbox");
        build_machine(&mut ym, b"rv64imafdc_y", CapabilityKind::Y, 64 << 20);

        let code = platform::RAM + 0x1000;
        let slot_addr = platform::RAM + 0x4000;
        let buf_a = platform::RAM + 0x5000;
        let buf_b = platform::RAM + 0x6000;
        let buf_c = platform::RAM + 0x7000;

        let cap_slot = Y128::root()
            .set_bounds(slot_addr, u128::from(slot_addr + 64))
            .capability;
        let cap_a = Y128::root()
            .set_bounds(buf_a, u128::from(buf_a + 32))
            .capability;
        let cap_b = Y128::root()
            .set_bounds(buf_b, u128::from(buf_b + 48))
            .capability;
        let cap_c = Y128::root()
            .set_bounds(buf_c, u128::from(buf_c + 64))
            .capability;
        let mut untagged_b = cap_b;
        untagged_b.tag = false;

        // Seed slot with tagged cap_a
        assert!(ym.bus.write_y(slot_addr, cap_a));

        // 1) Tag-preserving CAS: lr.y + yeq + beq + sc.y (matches cap_a -> stores cap_b)
        // 2) Tag-mismatch CAS: lr.y + yeq + beq (untagged_b has same addr as cap_b -> yeq == 0, skips sc.y)
        // 3) amoswap.y: atomically swaps cap_b out and cap_c in
        load_words(
            &mut ym,
            code,
            &[
                // CAS 1: expected c11 (cap_a), desired c12 (cap_b)
                enc(&y_set, b"lr.y", &[15, 10, 1, 1]),
                enc(&y_set, b"yeq", &[16, 15, 11]),
                enc(&y_set, b"beq", &[16, 0, 8]),
                enc(&y_set, b"sc.y", &[17, 12, 10, 0, 1]),
                // CAS 2: expected c13 (untagged_b), desired c14 (cap_c) -> must NOT match
                enc(&y_set, b"lr.y", &[18, 10, 1, 1]),
                enc(&y_set, b"yeq", &[19, 18, 13]),
                enc(&y_set, b"beq", &[19, 0, 8]),
                enc(&y_set, b"sc.y", &[20, 14, 10, 0, 1]),
                // amoswap.y: swap c14 (cap_c) into slot, old into c21
                enc(&y_set, b"amoswap.y", &[21, 14, 10, 1, 1]),
            ],
        );
        ym.hart_mut(0).pc = code;
        ym.hart_mut(0).y_registers.pcc = y_cap_root().set_address(code).capability;
        ym.hart_mut(0).y_registers.fetch_window = None;
        set_y_reg(&mut ym, 10, cap_slot);
        set_y_reg(&mut ym, 11, cap_a);
        set_y_reg(&mut ym, 12, cap_b);
        set_y_reg(&mut ym, 13, untagged_b);
        set_y_reg(&mut ym, 14, cap_c);
        ym.hart_mut(0).registers[17] = 99;
        ym.hart_mut(0).registers[20] = 99;

        // Step CAS 1 (4 insns)
        step_n(&mut ym, &mut outbox, 4);
        assert_eq!(ym.hart(0).registers[16], 1, "yeq must match identical tagged cap_a");
        assert_eq!(ym.hart(0).registers[17], 0, "sc.y must succeed");
        let after_cas1 = ym.bus.read_y(slot_addr).unwrap();
        assert!(after_cas1.tag, "sc.y must preserve 129th tag bit");
        assert!(after_cas1 == cap_b, "slot must hold cap_b with intact bounds");

        // Step CAS 2 (3 insns: lr.y, yeq == 0, beq skips sc.y)
        step_n(&mut ym, &mut outbox, 3);
        assert_eq!(
            ym.hart(0).registers[19], 0,
            "yeq must distinguish tagged cap_b from untagged cap_b with identical address"
        );
        assert_eq!(
            ym.hart(0).registers[20], 99,
            "sc.y must be skipped when tag mismatches"
        );
        assert!(
            ym.bus.read_y(slot_addr).unwrap() == cap_b,
            "slot must still hold tagged cap_b"
        );

        // Step amoswap.y (1 insn)
        step_n(&mut ym, &mut outbox, 1);
        let swapped_old = get_y_reg(&ym, 21);
        assert!(swapped_old.tag, "amoswap.y result must keep tag bit");
        assert!(swapped_old == cap_b, "amoswap.y must return old cap_b");
        let swapped_new = ym.bus.read_y(slot_addr).unwrap();
        assert!(swapped_new.tag, "amoswap.y stored cap must keep tag bit");
        assert!(swapped_new == cap_c, "amoswap.y must store new cap_c");

        outbox.release();
        ym.release();
    });
}

#[test]
fn cheri_linux_71_purecap_uabi_boundaries() {
    on_a_large_stack(|| {
        let y_set = load_set(Flavour::Y, b"rv64imafdc_y");
        let mut ym = Machine::BLANK;
        let mut outbox = Outbox::create().ok().expect("outbox");
        let mut options = MachineOptions::BLANK;
        options.capabilities = CapabilityKind::Y;
        options.clock = 100_000_000;
        options.core = CoreTiming::Plain;
        options.harts = 1;
        options.isa = Isa::parse_target(b"rv64imafdc_y", b"msu")
            .unwrap_or_else(|e| panic!("{}", String::from_utf8_lossy(e.text())));
        options.memory = 64 << 20;
        options.quantum = 1000;
        options.timebase = 10_000_000;
        options.timing = Timing::Exact;
        options.uart_register_spacing = 1;
        ym.build(&options)
            .unwrap_or_else(|e| panic!("{}", String::from_utf8_lossy(e.text())));

        // 1. 32-byte Elf64_auxv_t with AT_CHERI_EXEC_RW_CAP (60) and AT_CHERI_EXEC_RX_CAP (61)
        const AT_CHERI_EXEC_RW_CAP: u64 = 60;
        const AT_CHERI_EXEC_RX_CAP: u64 = 61;
        let code = platform::RAM + 0x1000;
        let auxv_addr = platform::RAM + 0x4000;
        let epoll_addr = platform::RAM + 0x4100;
        let sigctx_addr = platform::RAM + 0x4200; // 34 * 16 = 544 bytes
        let fprog_addr = platform::RAM + 0x4500; // 32 bytes
        let bpf_addr = platform::RAM + 0x4600;
        let payload_addr = platform::RAM + 0x4700;

        let mut rw_perms = Y128::root().permissions();
        rw_perms.execute = false;
        let rw_root = Y128::root()
            .set_bounds(platform::RAM, u128::from(platform::RAM + 0x10_0000))
            .capability
            .with_permissions(rw_perms);

        let mut rx_perms = Y128::root().permissions();
        rx_perms.write = false;
        let rx_root = Y128::root()
            .set_bounds(platform::RAM, u128::from(platform::RAM + 0x10_0000))
            .capability
            .with_permissions(rx_perms);

        // Populate 32-byte auxv entries: { a_type: u64, pad: u64, a_val: Y128 }
        assert!(ym.bus.write(auxv_addr, 8, AT_CHERI_EXEC_RW_CAP));
        assert!(ym.bus.write(auxv_addr + 8, 8, 0));
        assert!(ym.bus.write_y(auxv_addr + 16, rw_root));
        assert!(ym.bus.write(auxv_addr + 32, 8, AT_CHERI_EXEC_RX_CAP));
        assert!(ym.bus.write(auxv_addr + 40, 8, 0));
        assert!(ym.bus.write_y(auxv_addr + 48, rx_root));
        assert!(ym.bus.write(auxv_addr + 64, 8, 0)); // AT_NULL

        let auxv_cap = Y128::root()
            .set_bounds(auxv_addr, u128::from(auxv_addr + 96))
            .capability;
        let epoll_cap = Y128::root()
            .set_bounds(epoll_addr, u128::from(epoll_addr + 32))
            .capability;
        let sigctx_cap = Y128::root()
            .set_bounds(sigctx_addr, u128::from(sigctx_addr + 34 * 16))
            .capability;
        let fprog_cap = Y128::root()
            .set_bounds(fprog_addr, u128::from(fprog_addr + 32))
            .capability;
        let bpf_cap = Y128::root()
            .set_bounds(bpf_addr, u128::from(bpf_addr + 32))
            .capability;
        let payload_cap = Y128::root()
            .set_bounds(payload_addr, u128::from(payload_addr + 64))
            .capability;

        // Guest code verifying auxv, epoll_event, sigcontext (34x16B), and sock_fprog (32B)
        load_words(
            &mut ym,
            code,
            &[
                // Read 32-byte auxv entries 0 and 1
                enc(&y_set, b"ld", &[11, 10, 0]),   // x11 = AT_CHERI_EXEC_RW_CAP
                enc(&y_set, b"ly", &[12, 10, 16]),  // c12 = rw_root
                enc(&y_set, b"ld", &[13, 10, 32]),  // x13 = AT_CHERI_EXEC_RX_CAP
                enc(&y_set, b"ly", &[14, 10, 48]),  // c14 = rx_root
                // Write and read 16-byte epoll_event.data.ptr at offset 16 (events u32 at 0)
                enc(&y_set, b"addi", &[15, 0, 1]),  // EPOLLIN = 1
                enc(&y_set, b"sw", &[15, 16, 0]),   // epoll_event.events = 1
                enc(&y_set, b"sy", &[17, 16, 16]),  // epoll_event.data.ptr = payload_cap
                enc(&y_set, b"lw", &[18, 16, 0]),   // read back events
                enc(&y_set, b"ly", &[19, 16, 16]),  // read back data.ptr
                // Save and restore boundary slots of 34x16-byte (544 B) sigcontext
                enc(&y_set, b"sy", &[12, 20, 0]),   // slot 0 (pc)
                enc(&y_set, b"sy", &[14, 20, 16]),  // slot 1 (ra)
                enc(&y_set, b"sy", &[17, 20, 160]), // slot 10 (a0)
                enc(&y_set, b"sy", &[21, 20, 528]), // slot 33 (last 16-byte slot: 33*16 = 528..544)
                enc(&y_set, b"ly", &[22, 20, 528]), // restore slot 33
                // Write and read 32-byte sock_fprog { u16 len; pad[14]; Y128 filter; }
                enc(&y_set, b"addi", &[23, 0, 4]),  // len = 4
                enc(&y_set, b"sh", &[23, 24, 0]),   // sock_fprog.len = 4
                enc(&y_set, b"sy", &[25, 24, 16]),  // sock_fprog.filter = bpf_cap
                enc(&y_set, b"lhu", &[26, 24, 0]),  // read back len
                enc(&y_set, b"ly", &[27, 24, 16]),  // read back filter cap
            ],
        );
        ym.hart_mut(0).pc = code;
        ym.hart_mut(0).y_registers.pcc = y_cap_root().set_address(code).capability;
        ym.hart_mut(0).y_registers.fetch_window = None;
        set_y_reg(&mut ym, 10, auxv_cap);
        set_y_reg(&mut ym, 16, epoll_cap);
        set_y_reg(&mut ym, 17, payload_cap);
        set_y_reg(&mut ym, 20, sigctx_cap);
        set_y_reg(&mut ym, 21, bpf_cap);
        set_y_reg(&mut ym, 24, fprog_cap);
        set_y_reg(&mut ym, 25, bpf_cap);

        step_n(&mut ym, &mut outbox, 19);

        // Verify auxv
        assert_eq!(ym.hart(0).registers[11], AT_CHERI_EXEC_RW_CAP);
        let got_rw = get_y_reg(&ym, 12);
        assert!(got_rw.tag && got_rw.permissions().read && got_rw.permissions().write);
        assert!(!got_rw.permissions().execute);
        assert_eq!(ym.hart(0).registers[13], AT_CHERI_EXEC_RX_CAP);
        let got_rx = get_y_reg(&ym, 14);
        assert!(got_rx.tag && got_rx.permissions().read && got_rx.permissions().execute);
        assert!(!got_rx.permissions().write);

        // Verify epoll_event.data.ptr
        assert_eq!(ym.hart(0).registers[18], 1);
        let got_epoll = get_y_reg(&ym, 19);
        assert!(got_epoll.tag);
        assert!(got_epoll == payload_cap, "epoll_event.data.ptr mismatch");

        // Verify 34x16-byte sigcontext boundary slot
        let got_sigctx_last = get_y_reg(&ym, 22);
        assert!(got_sigctx_last.tag);
        assert!(got_sigctx_last == bpf_cap, "sigcontext slot 33 mismatch");

        // Verify 32-byte sock_fprog
        assert_eq!(ym.hart(0).registers[26], 4);
        let got_fprog = get_y_reg(&ym, 27);
        assert!(got_fprog.tag);
        assert!(got_fprog == bpf_cap, "sock_fprog.filter mismatch");

        // 2. Capability-preserving syscall() registers across U-mode -> S-mode ecall / sret
        let u_code = platform::RAM + 0x2000;
        let s_handler = platform::RAM + 0x3000;
        // Delegate U-mode ecall (cause 8) to S-mode, enable PMP for U-mode
        ym.hart_mut(0)
            .csrs
            .physical_memory_protection
            .write_address(0, (1u64 << 54) - 1);
        ym.hart_mut(0)
            .csrs
            .physical_memory_protection
            .write_configuration(0, 0x1f);
        ym.hart_mut(0).csrs.medeleg = 1u64 << 8;
        ym.hart_mut(0).csrs.stvec = s_handler;
        ym.hart_mut(0).y_registers.stvec = y_cap_root().set_address(s_handler).capability;
        // U-mode: ecall; then nop
        load_words(
            &mut ym,
            u_code,
            &[
                enc(&y_set, b"ecall", &[]),
                enc(&y_set, b"addi", &[0, 0, 0]),
            ],
        );
        // S-mode handler: advance sepcc by 4, return bounded ca1 + 8 in ca0 via yaddi, then sret
        load_words(
            &mut ym,
            s_handler,
            &[
                enc(&y_set, b"yaddi", &[10, 11, 8]), // ca0 = yaddi(ca1, 8) preserving tag & bounds
                enc(&y_set, b"sret", &[]),
            ],
        );
        // Drop to U-mode at u_code with syscall args: a7 = 64, ca1 = payload_cap, a2 = 16
        ym.hart_mut(0).privilege = cap_riscv::isa::Privilege::User;
        ym.hart_mut(0).pc = u_code;
        ym.hart_mut(0).y_registers.pcc = y_cap_root().set_address(u_code).capability;
        ym.hart_mut(0).y_registers.fetch_window = None;
        ym.hart_mut(0).registers[17] = 64; // SYS_write
        set_y_reg(&mut ym, 11, payload_cap);
        ym.hart_mut(0).registers[12] = 16;

        // Execute ecall (traps to S-mode)
        step_n(&mut ym, &mut outbox, 1);
        assert!(
            ym.hart(0).privilege == cap_riscv::isa::Privilege::Supervisor,
            "ecall must trap into supervisor mode"
        );
        assert_eq!(ym.hart(0).registers[17], 64, "syscall number in a7 preserved");
        assert!(
            get_y_reg(&ym, 11) == payload_cap,
            "capability arg ca1 must preserve tag and bounds across ecall"
        );
        // Advance sepc past ecall (4 bytes) as Linux kernel does, then execute handler + sret
        let epc = ym.hart(0).csrs.sepc + 4;
        ym.hart_mut(0).csrs.sepc = epc;
        ym.hart_mut(0).y_registers.sepc = ym.hart(0).y_registers.sepc.set_address(epc).capability;
        step_n(&mut ym, &mut outbox, 2);

        assert!(
            ym.hart(0).privilege == cap_riscv::isa::Privilege::User,
            "sret must return to user mode"
        );
        let ret_cap = get_y_reg(&ym, 10);
        assert!(ret_cap.tag, "syscall return capability in ca0 must retain tag");
        assert_eq!(ret_cap.address, payload_addr + 8);
        assert_eq!(ret_cap.base(), payload_cap.base());
        assert_eq!(ret_cap.length(), payload_cap.length());

        outbox.release();
        ym.release();
    });
}
