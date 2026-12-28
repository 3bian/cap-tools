// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::pack;
use cap_riscv::cli::ExitStatus;
use cap_riscv::devices::platform;
use cap_riscv::isa::Isa;
use cap_riscv::machine::CapabilityKind;
use cap_riscv::machine::EndReason;
use cap_riscv::machine::Machine;
use cap_riscv::machine::MachineOptions;
use cap_riscv::machine::Timing;
use cap_riscv::machine::core_timing::CoreTiming;
use cap_riscv::transport::Outbox;

fn on_a_large_stack(test: fn()) {
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(test)
        .expect("a thread")
        .join()
        .expect("the test passes");
}

fn isa(text: &[u8]) -> Isa {
    match Isa::parse(text, b"m") {
        Ok(isa) => isa,
        Err(error) => panic!("{}", String::from_utf8_lossy(error.text())),
    }
}

fn build(machine: &mut Machine, text: &[u8]) {
    let mut options = MachineOptions::BLANK;
    options.capabilities = CapabilityKind::None;
    options.clock = 100_000_000;
    options.core = CoreTiming::Plain;
    options.harts = 1;
    options.isa = isa(text);
    options.memory = 1 << 20;
    options.quantum = 1000;
    options.timebase = 10_000_000;
    options.timing = Timing::Exact;
    options.uart_register_spacing = 1;
    if let Err(error) = machine.build(&options) {
        panic!("{}", String::from_utf8_lossy(error.text()));
    }
}

fn jal(destination: u32, offset: u64) -> u32 {
    pack::JAL | (destination << 7) | pack::j(offset)
}

fn program() -> Vec<u8> {
    let words = [
        pack::i_word(pack::OP_IMM, 0, 1, 0, 5),
        pack::i_word(pack::OP_IMM, 0, 2, 0, 7),
        pack::r_word(pack::OP, 0, 0, 3, 1, 2),
        pack::i_word(pack::OP_IMM, 1, 5, 3, 16),
        pack::u_word(pack::LUI, 6, 0x3),
        pack::i_word(pack::OP_IMM, 0, 6, 6, 0x333),
        pack::r_word(pack::OP, 6, 0, 5, 5, 6),
        pack::u_word(pack::LUI, 4, 0x100),
        pack::s_word(pack::STORE, 2, 4, 5, 0),
        jal(0, 0),
    ];
    let mut bytes = Vec::new();
    for word in words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes
}

fn run_program(text: &[u8]) {
    let mut machine = Machine::BLANK;
    build(&mut machine, text);
    assert!(machine.load_memory(platform::RAM, &program()).is_ok());
    let mut outbox = Outbox::create().ok().expect("an outbox");
    machine.run(1_000, &mut outbox);
    assert!(machine.end == Some(EndReason::Firmware(12)));
    assert_eq!(machine.hart(0).registers[3], 12);
    outbox.release();
    machine.release();
}

#[test]
fn a_program_ends_through_the_test_device_on_rv32() {
    on_a_large_stack(|| run_program(b"rv32imc_zicsr_zifencei"));
}

#[test]
fn a_program_ends_through_the_test_device_on_rv64() {
    on_a_large_stack(|| run_program(b"rv64imafdc_zicsr_zifencei"));
}

#[test]
fn a_program_outside_ram_is_refused() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build(&mut machine, b"rv32imc_zicsr_zifencei");
        let Err(error) = machine.load_memory(platform::RAM - 4, &[0; 8]) else {
            panic!("the program is outside RAM");
        };
        assert!(error.status == ExitStatus::Refused);
        assert_eq!(error.code, b"S001");
        machine.release();
    });
}

#[test]
fn the_end_reasons_map_to_exit_statuses() {
    assert!(EndReason::Firmware(0).status() == ExitStatus::Success);
    assert_eq!(EndReason::Firmware(7).status().code(), 7);
    assert_eq!(EndReason::Firmware(500).status().code(), 120);
    assert_eq!(EndReason::Limit.status().code(), 121);
    assert_eq!(EndReason::TrapLoop.status().code(), 122);
    assert!(EndReason::Stopped.status() == ExitStatus::Success);
}

#[test]
fn cva6_charges_the_documented_latencies() {
    let cases: [(u32, u64); 12] = [
        (0x0000_0033, 1),
        (0x0000_0063, 1),
        (0x0000_0003, 2),
        (0x0000_3023, 2),
        (0x0000_3007, 2),
        (0x0000_302f, 2),
        (0x0000_107b, 2),
        (0x0200_0033, 2),
        (0x0200_003b, 2),
        (0x0200_4033, 64),
        (0x0200_703b, 64),
        (0x0600_007b, 1),
    ];
    for (word, cycles) in cases {
        assert_eq!(
            1 + CoreTiming::Cva6.stall(word, false, false, false),
            cycles,
            "{word:#010x}"
        );
    }
}

#[test]
fn cva6_is_refused_on_32_bit_and_cheriot_machines() {
    let rv32 = isa(b"rv32imc_zicsr_zifencei");
    let rv64 = isa(b"rv64imafdc_zicsr_zifencei");
    let cheriot = isa(b"rv32emc_zicsr_xcheriot");
    let refused = |isa: &Isa, kind: CapabilityKind| match CoreTiming::Cva6.check(isa, kind) {
        Ok(()) => panic!("cva6 is accepted"),
        Err(error) => error.status,
    };
    assert!(refused(&rv32, CapabilityKind::None) == ExitStatus::Refused);
    assert!(refused(&cheriot, CapabilityKind::Cheriot) == ExitStatus::Refused);
    assert!(CoreTiming::Cva6.check(&rv64, CapabilityKind::None).is_ok());
    assert!(CoreTiming::Cva6.check(&rv64, CapabilityKind::Y).is_ok());
}

#[test]
fn rvy_ddc_and_mtidc_csrs_read_and_write() {
    on_a_large_stack(|| {
        let ddc = cap_common_riscv::csr::find(b"ddc").expect("ddc csr");
        let mtidc = cap_common_riscv::csr::find(b"mtidc").expect("mtidc csr");
        assert_eq!(ddc, 0x03f);
        assert_eq!(mtidc, 0x37f);
        let csrrs = |rd: u32, csr: u16| 0x0000_2073 | (u32::from(csr) << 20) | ((rd & 31) << 7);
        let csrrw = |rd: u32, csr: u16, rs1: u32| {
            0x0000_1073 | (u32::from(csr) << 20) | ((rs1 & 31) << 15) | ((rd & 31) << 7)
        };
        let words = [
            csrrs(1, ddc),
            csrrw(2, mtidc, 1),
            csrrs(3, mtidc),
            jal(0, 0),
        ];
        let mut bytes = Vec::new();
        for w in words {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        let mut machine = Machine::BLANK;
        let mut options = MachineOptions::BLANK;
        options.capabilities = CapabilityKind::Y;
        options.clock = 100_000_000;
        options.core = CoreTiming::Plain;
        options.harts = 1;
        options.isa = isa(b"rv64imacy_zicsr_zifencei_zyhybrid");
        options.memory = 1 << 20;
        options.quantum = 1000;
        options.timebase = 10_000_000;
        options.timing = Timing::Exact;
        options.uart_register_spacing = 1;
        if let Err(error) = machine.build(&options) {
            panic!(
                "build rv64y hybrid: {}",
                String::from_utf8_lossy(error.text())
            );
        }
        assert!(machine.load_memory(platform::RAM, &bytes).is_ok());
        let mut outbox = Outbox::create().ok().expect("outbox");
        machine.run(20, &mut outbox);
        assert!(machine.hart(0).y_registers.mtidc.tag);
        assert_ne!(machine.hart(0).tags & (1 << 1), 0);
        assert_ne!(machine.hart(0).tags & (1 << 3), 0);
        outbox.release();
        machine.release();
    });
}

#[test]
fn simulator_error_codes_match_register() {
    assert_eq!(cap_riscv::error::codes::MESSAGE, b"S003");
    assert_eq!(cap_riscv::error::codes::INTERNAL, b"S004");
}

#[test]
fn wfi_with_armed_timer_skips_idle_cycles_until_deadline() {
    on_a_large_stack(|| {
        // wfi; j 0 (encoded as 0x10500073, 0x0000006f)
        let words: [u32; 2] = [0x1050_0073, 0x0000_006f];
        let mut bytes = Vec::new();
        for w in words {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        let mut machine = Machine::BLANK;
        let mut options = MachineOptions::BLANK;
        options.clock = 100_000_000;
        options.core = CoreTiming::Plain;
        options.harts = 1;
        options.isa = isa(b"rv64imac_zicsr_zifencei");
        options.memory = 1 << 20;
        options.quantum = 10_000;
        options.timebase = 10_000_000;
        options.timing = Timing::Exact;
        options.uart_register_spacing = 1;
        assert!(machine.build(&options).is_ok());
        assert!(machine.load_memory(platform::RAM, &bytes).is_ok());

        // Arm MTIE + CLINT mtimecmp 100_000 ticks (1_000_000 cycles) in the future.
        machine.bus.set_clint_time_compare(0, 100_000);
        machine.bus.tick(0);
        // Run with MTIE set via CSR write: enable MTIE (bit 7 = 0x80) before WFI.
        // csrsi mie, ... -> li t0, 0x80; csrw mie, t0; wfi; j 0
        let prog: [u32; 4] = [
            0x0800_0293, // addi t0, zero, 0x80
            0x3042_9073, // csrrw zero, mie, t0
            0x1050_0073, // wfi
            0x0000_006f, // j 0
        ];
        bytes.clear();
        for w in prog {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        assert!(machine.load_memory(platform::RAM, &bytes).is_ok());

        let mut outbox = Outbox::create().ok().expect("outbox");
        machine.run(500_000, &mut outbox);
        assert!(
            machine.all_waiting(),
            "hart should stay in WFI until armed timer deadline (cycle={})",
            machine.cycle
        );
        assert!(
            machine.instructions < 10,
            "WFI must not spin-wake every 10 ticks; retired {} instructions over {} cycles",
            machine.instructions,
            machine.cycle
        );
        assert!(machine.cycle >= 500_000);

        // Running past 1_000_000 cycles wakes the hart at the CLINT deadline.
        machine.run(600_000, &mut outbox);
        assert!(!machine.all_waiting(), "hart should wake at timer deadline");
        outbox.release();
        machine.release();
    });
}

#[test]
fn ibex_safe_simulator_board_maps_ram_revoker_and_uart_exit() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        let mut options = MachineOptions::BLANK;
        options.board = platform::Board::IbexSafeSimulator;
        options.capabilities = CapabilityKind::Cheriot;
        options.clock = 100_000;
        options.core = CoreTiming::Plain;
        options.harts = 1;
        options.isa = isa(b"rv32emc_xcheriot_zicsr_zifencei");
        options.memory = 0x10_0000;
        options.quantum = 1000;
        options.timebase = 100_000;
        options.timing = Timing::Exact;
        options.uart_register_spacing = 4;
        assert!(machine.build(&options).is_ok());

        // RAM starts at 0x2004_0000 and covers shadow at 0x200f_e000.
        assert!(machine.bus.memory.contains(platform::IBEX_RAM, 4));
        assert!(machine.bus.memory.contains(platform::IBEX_SHADOW, 4));
        assert_eq!(machine.bus.shadow_base, platform::IBEX_SHADOW);

        // Revoker control reports 0x5500 signature, kicks epoch 0 -> 1 -> 2, and raises IRQ 1.
        let ctrl = machine.bus.read(platform::IBEX_REVOKER + 0x08, 4).unwrap();
        assert_eq!(ctrl >> 16, 0x5500);
        assert_eq!(machine.bus.read(platform::IBEX_REVOKER + 0x0c, 4), Some(0));
        assert!(machine.bus.write(platform::IBEX_REVOKER + 0x14, 4, 1));
        assert!(machine.bus.write(platform::IBEX_REVOKER + 0x08, 4, 1));
        assert_eq!(machine.bus.read(platform::IBEX_REVOKER + 0x0c, 4), Some(1));
        machine.bus.tick(512);
        assert_eq!(machine.bus.read(platform::IBEX_REVOKER + 0x0c, 4), Some(2));
        assert_eq!(machine.bus.read(platform::IBEX_REVOKER + 0x10, 4), Some(1));
        // PLIC IRQ 1 was latched on the completion pulse; the next tick drops the line
        // so edge-triggered completion does not re-fire endlessly.
        assert_eq!(machine.bus.read(platform::IBEX_PLIC + 0x1000, 4), Some(1 << 1));
        machine.bus.tick(513);
        assert_eq!(machine.bus.read(platform::IBEX_REVOKER + 0x10, 4), Some(1));

        // SAFE UART exit on byte >= 0x80 sets end_code = byte - 0x80.
        assert!(machine.bus.write(platform::IBEX_UART, 4, 0x80));
        assert_eq!(machine.bus.end_code, Some(0));
        machine.release();
    });
}
