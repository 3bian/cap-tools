// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::capability::cheriot::Capability as CheriotCap;
use cap_common_riscv::capability::y::Capability as Y128;
use cap_common_riscv::encoding::pack;
use cap_riscv::devices::platform;
use cap_riscv::isa::Isa;
use cap_riscv::machine::CapabilityKind;
use cap_riscv::machine::EndReason;
use cap_riscv::machine::Machine;
use cap_riscv::machine::MachineOptions;
use cap_riscv::machine::Timing;
use cap_riscv::machine::addresses;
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
    match Isa::parse_target(text, b"m") {
        Ok(isa) => isa,
        Err(error) => panic!("{}", String::from_utf8_lossy(error.text())),
    }
}

fn build_with(machine: &mut Machine, text: &[u8], caps: CapabilityKind, vlen: u32) {
    let mut options = MachineOptions::BLANK;
    options.capabilities = caps;
    options.clock = 100_000_000;
    options.core = CoreTiming::Plain;
    options.harts = 1;
    options.isa = isa(text);
    options.memory = 64 << 20;
    options.quantum = 1000;
    options.timebase = if caps == CapabilityKind::Cheriot {
        1_000_000
    } else {
        10_000_000
    };
    options.timing = Timing::Exact;
    options.uart_register_spacing = if caps == CapabilityKind::Cheriot {
        4
    } else {
        1
    };
    options.vlen = vlen;
    if let Err(error) = machine.build(&options) {
        panic!("{}", String::from_utf8_lossy(error.text()));
    }
}

fn encode_words(words: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for &w in words {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    bytes
}

fn load_words(machine: &mut Machine, addr: u64, words: &[u32]) {
    if let Err(error) = machine.load_memory(addr, &encode_words(words)) {
        panic!("{}", String::from_utf8_lossy(error.text()));
    }
}

fn jal(rd: u32, offset: u64) -> u32 {
    pack::JAL | ((rd & 31) << 7) | pack::j(offset)
}

fn csrr(rd: u32, csr: u16) -> u32 {
    0x0000_2073 | (u32::from(csr) << 20) | ((rd & 31) << 7)
}

fn csrw(csr: u16, rs1: u32) -> u32 {
    0x0000_1073 | (u32::from(csr) << 20) | ((rs1 & 31) << 15)
}

fn vsetivli(rd: u32, uimm5: u32, zimm10: u32) -> u32 {
    0xc000_7057 | ((zimm10 & 0x3ff) << 20) | ((uimm5 & 31) << 15) | ((rd & 31) << 7)
}

fn vsetvli(rd: u32, rs1: u32, zimm11: u32) -> u32 {
    0x0000_7057 | ((zimm11 & 0x7ff) << 20) | ((rs1 & 31) << 15) | ((rd & 31) << 7)
}

fn vsetvl(rd: u32, rs1: u32, rs2: u32) -> u32 {
    0x8000_7057 | ((rs2 & 31) << 20) | ((rs1 & 31) << 15) | ((rd & 31) << 7)
}

fn v_op(base: u32, vm: u32, vs2: u32, vs1: u32, vd: u32) -> u32 {
    base | ((vm & 1) << 25) | ((vs2 & 31) << 20) | ((vs1 & 31) << 15) | ((vd & 31) << 7)
}

fn exit_pass_words() -> [u32; 4] {
    [
        pack::u_word(pack::LUI, 30, 0x100),
        pack::u_word(pack::LUI, 31, 0x5),
        pack::i_word(pack::OP_IMM, 0, 31, 31, 0x555),
        pack::s_word(pack::STORE, 2, 30, 31, 0),
    ]
}

#[test]
fn vector_csrs_and_vlen_configurations() {
    on_a_large_stack(|| {
        for vlen in [128u32, 256, 512] {
            let mut machine = Machine::BLANK;
            build_with(&mut machine, b"rv64imafdv", CapabilityKind::None, vlen);

            let mut words = vec![
                vsetivli(1, 16, 0x10),
                csrr(2, addresses::VL),
                csrr(3, addresses::VTYPE),
                csrr(4, addresses::VLENB),
                pack::i_word(pack::OP_IMM, 0, 5, 0, 5),
                csrw(addresses::VCSR, 5),
                csrr(6, addresses::VXSAT),
                csrr(7, addresses::VXRM),
                csrr(8, addresses::VCSR),
                pack::i_word(pack::OP_IMM, 0, 9, 0, 2),
                vsetvli(10, 9, 0x10),
                pack::i_word(pack::OP_IMM, 0, 11, 0, 0x18),
                vsetvl(12, 0, 11),
            ];
            words.extend_from_slice(&exit_pass_words());
            words.push(jal(0, 0));

            load_words(&mut machine, platform::RAM, &words);
            let mut outbox = Outbox::create().ok().expect("outbox");
            machine.run(1_000, &mut outbox);

            assert!(machine.end == Some(EndReason::Firmware(0)));
            let expected_e32_vlmax = u64::from(vlen / 32);
            let expected_e64_vlmax = u64::from(vlen / 64);
            let h = machine.hart(0);
            assert_eq!(h.registers[1], expected_e32_vlmax);
            assert_eq!(h.registers[2], expected_e32_vlmax);
            assert_eq!(h.registers[3], 0x10);
            assert_eq!(h.registers[4], u64::from(vlen / 8));
            assert_eq!(h.registers[6], 1);
            assert_eq!(h.registers[7], 2);
            assert_eq!(h.registers[8], 5);
            assert_eq!(h.registers[10], 2);
            assert_eq!(h.registers[12], expected_e64_vlmax);

            outbox.release();
            machine.release();
        }
    });
}

#[test]
fn vector_integer_memory_alu_and_reduction() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build_with(&mut machine, b"rv64imafdv", CapabilityKind::None, 128);

        let data_a = platform::RAM + 0x1000;
        let data_b = platform::RAM + 0x1100;
        let data_out = platform::RAM + 0x1200;
        let data_stride = platform::RAM + 0x1300;
        let data_idx = platform::RAM + 0x1400;

        let a_vals: [u32; 4] = [10, 20, 30, 40];
        let b_vals: [u32; 4] = [1, 2, 3, 4];
        let idx_vals: [u32; 4] = [12, 8, 4, 0];
        load_words(&mut machine, data_a, &a_vals);
        load_words(&mut machine, data_b, &b_vals);
        load_words(&mut machine, data_idx, &idx_vals);

        let mut words = vec![
            vsetivli(0, 4, 0x10),
            v_op(0x0000_6007, 1, 0, 1, 1),
            v_op(0x0000_6007, 1, 0, 2, 2),
            v_op(0x0000_0057, 1, 1, 2, 3),
            v_op(0x9400_2057, 1, 3, 2, 4),
            v_op(0x0000_6027, 1, 0, 3, 4),
            v_op(0x0800_6027, 1, 6, 4, 3),
            v_op(0x0000_6007, 1, 0, 5, 5),
            v_op(0x0400_6007, 1, 5, 1, 6),
            0x5e00_3057 | (7 << 7),
            v_op(0x0000_2057, 1, 4, 7, 8),
            0x4200_2057 | (8 << 20) | (10 << 7),
        ];
        words.extend_from_slice(&exit_pass_words());
        words.push(jal(0, 0));

        load_words(&mut machine, platform::RAM, &words);
        machine.hart_mut(0).registers[1] = data_a;
        machine.hart_mut(0).registers[2] = data_b;
        machine.hart_mut(0).registers[3] = data_out;
        machine.hart_mut(0).registers[4] = data_stride;
        machine.hart_mut(0).registers[5] = data_idx;
        machine.hart_mut(0).registers[6] = 8;

        let mut outbox = Outbox::create().ok().expect("outbox");
        machine.run(1_000, &mut outbox);

        assert!(machine.end == Some(EndReason::Firmware(0)));
        assert_eq!(machine.bus.memory.read_word(data_out), 11);
        assert_eq!(machine.bus.memory.read_word(data_out + 4), 44);
        assert_eq!(machine.bus.memory.read_word(data_out + 8), 99);
        assert_eq!(machine.bus.memory.read_word(data_out + 12), 176);

        assert_eq!(machine.bus.memory.read_word(data_stride), 11);
        assert_eq!(machine.bus.memory.read_word(data_stride + 8), 22);
        assert_eq!(machine.bus.memory.read_word(data_stride + 16), 33);
        assert_eq!(machine.bus.memory.read_word(data_stride + 24), 44);

        assert_eq!(machine.hart(0).vector_state.read_element(6, 4, 0), 40);
        assert_eq!(machine.hart(0).vector_state.read_element(6, 4, 1), 30);
        assert_eq!(machine.hart(0).vector_state.read_element(6, 4, 2), 20);
        assert_eq!(machine.hart(0).vector_state.read_element(6, 4, 3), 10);

        assert_eq!(machine.hart(0).registers[10], 330);

        outbox.release();
        machine.release();
    });
}

#[test]
fn vector_floating_point_arithmetic_and_reduction() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build_with(&mut machine, b"rv64imafdv", CapabilityKind::None, 128);

        let data_a = platform::RAM + 0x1000;
        let data_b = platform::RAM + 0x1100;
        let data_out = platform::RAM + 0x1200;

        let fa: [u32; 4] = [
            1.0f32.to_bits(),
            4.0f32.to_bits(),
            9.0f32.to_bits(),
            16.0f32.to_bits(),
        ];
        let fb: [u32; 4] = [
            2.0f32.to_bits(),
            2.0f32.to_bits(),
            3.0f32.to_bits(),
            4.0f32.to_bits(),
        ];
        load_words(&mut machine, data_a, &fa);
        load_words(&mut machine, data_b, &fb);

        let mut words = vec![
            vsetivli(0, 4, 0x10),
            v_op(0x0000_6007, 1, 0, 1, 1),
            v_op(0x0000_6007, 1, 0, 2, 2),
            v_op(0x4c00_1057, 1, 1, 0, 3),
            v_op(0x0000_1057, 1, 3, 2, 4),
            v_op(0xb000_1057, 1, 3, 2, 4),
            v_op(0x0000_6027, 1, 0, 3, 4),
            0x5e00_3057 | (5 << 7),
            v_op(0x0400_1057, 1, 4, 5, 6),
            0x4200_1057 | (6 << 20) | (1 << 7),
        ];
        words.extend_from_slice(&exit_pass_words());
        words.push(jal(0, 0));

        load_words(&mut machine, platform::RAM, &words);
        machine.hart_mut(0).registers[1] = data_a;
        machine.hart_mut(0).registers[2] = data_b;
        machine.hart_mut(0).registers[3] = data_out;

        let mut outbox = Outbox::create().ok().expect("outbox");
        machine.run(1_000, &mut outbox);

        assert!(machine.end == Some(EndReason::Firmware(0)));
        assert_eq!(f32::from_bits(machine.bus.memory.read_word(data_out)), 5.0);
        assert_eq!(
            f32::from_bits(machine.bus.memory.read_word(data_out + 4)),
            8.0
        );
        assert_eq!(
            f32::from_bits(machine.bus.memory.read_word(data_out + 8)),
            15.0
        );
        assert_eq!(
            f32::from_bits(machine.bus.memory.read_word(data_out + 12)),
            24.0
        );
        assert_eq!(
            f32::from_bits((machine.hart(0).float_registers[1] & 0xffff_ffff) as u32),
            52.0
        );

        outbox.release();
        machine.release();
    });
}

#[test]
fn rvy_ysh1add_through_ysh4add_execute_with_capability_semantics() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build_with(&mut machine, b"rv64imacy_zba", CapabilityKind::Y, 128);

        let ysh = |op: u32, cd: u32, rs1: u32, cs2: u32| -> u32 {
            op | ((cs2 & 31) << 20) | ((rs1 & 31) << 15) | ((cd & 31) << 7)
        };
        let words = vec![
            ysh(0x0a00_007b, 3, 1, 2),
            ysh(0x1a00_007b, 4, 1, 2),
            ysh(0x2a00_007b, 5, 1, 2),
            ysh(0x3a00_007b, 6, 1, 2),
            0x2e00_007b | (2 << 20) | (7 << 7),
            ysh(0x1a00_007b, 8, 1, 7),
            ysh(0x1a00_007b, 12, 13, 11),
            0xf440_007b | (4 << 15) | (9 << 7),
            0xf440_007b | (8 << 15) | (10 << 7),
            0xf440_007b | (12 << 15) | (14 << 7),
            pack::u_word(pack::LUI, 31, 0x5),
            pack::i_word(pack::OP_IMM, 0, 31, 31, 0x555),
            pack::s_word(pack::STORE, 2, 30, 31, 0),
            jal(0, 0),
        ];

        load_words(&mut machine, platform::RAM, &words);
        let base_cap = Y128::root().set_address(0x8000_1000).capability;
        let small_cap = base_cap.set_bounds(0x8000_1000, 0x8000_1010).capability;
        let test_cap = Y128::root().set_address(platform::TEST).capability;
        let hart = machine.hart_mut(0);
        hart.registers[1] = 3;
        hart.registers[2] = base_cap.address;
        hart.metadata[2] = base_cap.metadata;
        hart.tags |= 1 << 2;
        hart.registers[11] = small_cap.address;
        hart.metadata[11] = small_cap.metadata;
        hart.tags |= 1 << 11;
        hart.registers[13] = 0x10_0000;
        hart.registers[30] = test_cap.address;
        hart.metadata[30] = test_cap.metadata;
        hart.tags |= 1 << 30;

        let mut outbox = Outbox::create().ok().expect("outbox");
        machine.run(1_000, &mut outbox);

        assert!(machine.end == Some(EndReason::Firmware(0)));
        let h = machine.hart(0);
        assert_eq!(h.registers[3], 0x8000_1000 + (3 << 1));
        assert_eq!(h.registers[4], 0x8000_1000 + (3 << 2));
        assert_eq!(h.registers[5], 0x8000_1000 + (3 << 3));
        assert_eq!(h.registers[6], 0x8000_1000 + (3 << 4));
        assert_eq!(h.registers[8], 0x8000_1000 + (3 << 2));
        assert_eq!(h.registers[9], 1);
        assert_eq!(h.registers[10], 0);
        assert_eq!(h.registers[14], 0);

        outbox.release();
        machine.release();
    });
}

#[test]
fn cheriot_memory_tags_and_revocation_shadow_work() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build_with(
            &mut machine,
            b"rv32emc_zicsr_xcheriot",
            CapabilityKind::Cheriot,
            128,
        );

        let slot = platform::RAM + 0x2000;
        let cap = CheriotCap::memory_root()
            .set_address(slot as u32)
            .capability;
        assert!(machine.bus.write_cheriot(slot, cap));
        let loaded = machine.bus.read_cheriot(slot).expect("cheriot granule");
        assert!(loaded.tag, "CHERIoT RAM preserves capability tags");
        assert_eq!(loaded.address, slot as u32);

        assert!(machine.bus.write(slot, 4, 0xdead_beef));
        let cleared = machine.bus.read_cheriot(slot).expect("cheriot granule");
        assert!(!cleared.tag, "data write clears CHERIoT tag");

        machine.release();
    });
}
