// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_elf::header::Header;
use cap_common_elf::segment::Segment;
use cap_common_riscv::capability::y::Capability as Y128;
use cap_common_riscv::encoding::pack;
use cap_riscv::cli::CommandLine;
use cap_riscv::debug::elf::ElfFile;
use cap_riscv::devices::DeviceModel;
use cap_riscv::devices::MappedDevice;
use cap_riscv::devices::platform;
use cap_riscv::devices::virtio_block::VirtioBlock;
use cap_riscv::isa::Isa;
use cap_riscv::isa::Privilege;
use cap_riscv::machine::CapabilityKind;
use cap_riscv::machine::EndReason;
use cap_riscv::machine::Machine;
use cap_riscv::machine::MachineOptions;
use cap_riscv::machine::Timing;
use cap_riscv::machine::addresses as csr;
use cap_riscv::machine::core_timing::CoreTiming;
use cap_riscv::machine::csr::ENVIRONMENT_ADUE;
use cap_riscv::machine::csr::ENVIRONMENT_PBMTE;
use cap_riscv::machine::csr::ENVIRONMENT_STCE;
use cap_riscv::machine::fdt;
use cap_riscv::machine::fdt::FdtBlob;
use cap_riscv::machine::fdt::FdtConfig;
use cap_riscv::machine::processor::AccessKind;
use cap_riscv::machine::sbi;
use cap_riscv::machine::status;
use cap_riscv::machine::translation;
use cap_riscv::machine::translation::CapabilityLoadPolicy;
use cap_riscv::machine::translation::PTE_CRG;
use cap_riscv::machine::translation::PTE_CW;
use cap_riscv::machine::translation::PTE_Y;
use cap_riscv::machine::translation::PTE_YD;
use cap_riscv::machine::translation::PTE_YR;
use cap_riscv::machine::translation::PTE_YRG;
use cap_riscv::machine::translation::PTE_YW;
use cap_riscv::machine::trap::ExceptionCause;
use cap_riscv::machine::trap::Trap;
use cap_riscv::machine::trap::TrapCause;
use cap_riscv::machines::MachineChoice;
use cap_riscv::runtime::machine_stage::MachineStage;
use cap_riscv::transport::Outbox;

const PTE_V: u64 = 1 << 0;
const PTE_R: u64 = 1 << 1;
const PTE_W: u64 = 1 << 2;
const PTE_U: u64 = 1 << 4;
const PTE_A: u64 = 1 << 6;
const PTE_D: u64 = 1 << 7;
const PTE_PBMT_NC: u64 = 1 << 61;
const PTE_PBMT_IO: u64 = 2 << 61;
const PTE_PBMT_RSVD: u64 = 3 << 61;

fn on_a_large_stack(test: fn()) {
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(test)
        .expect("spawn thread")
        .join()
        .expect("test passed");
}

fn build_rv64(machine: &mut Machine, isa_str: &[u8], harts: usize, memory: u64, sbi_enabled: bool) {
    let isa = Isa::parse(isa_str, b"msu").ok().expect("valid msu ISA");
    let mut options = MachineOptions::BLANK;
    options.capabilities = if isa_str.contains(&b'y') {
        CapabilityKind::Y
    } else {
        CapabilityKind::None
    };
    options.clock = 100_000_000;
    options.core = CoreTiming::Plain;
    options.harts = harts;
    options.isa = isa;
    options.memory = memory;
    options.quantum = 1000;
    options.sbi = sbi_enabled;
    options.timebase = 10_000_000;
    options.timing = Timing::Exact;
    options.uart_register_spacing = 1;
    machine.build(&options).ok().expect("machine build");
}

fn enable_all_pmp(machine: &mut Machine) {
    let hart = machine.hart_mut(0);
    hart.csrs
        .physical_memory_protection
        .write_address(0, (1u64 << 54) - 1);
    hart.csrs
        .physical_memory_protection
        .write_configuration(0, 0x1f);
}

fn write_pte(machine: &mut Machine, addr: u64, pte: u64) {
    assert!(machine.bus.write(addr, 8, pte));
}

fn xlate(
    machine: &mut Machine,
    privilege: Privilege,
    va: u64,
    access: AccessKind,
) -> Result<u64, Trap> {
    let csrs = machine.hart(0).csrs.clone();
    translation::translate(&mut machine.bus, &csrs, privilege, va, access)
}

fn xlate_cap(
    machine: &mut Machine,
    privilege: Privilege,
    va: u64,
    access: AccessKind,
    store_tagged: bool,
) -> Result<translation::Translation, Trap> {
    let csrs = machine.hart(0).csrs.clone();
    translation::translate_capability(&mut machine.bus, &csrs, privilege, va, access, store_tagged)
}

fn ecall_word() -> u32 {
    0x0000_0073
}

fn words_to_bytes(words: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(words.len() * 4);
    for &w in words {
        out.extend_from_slice(&w.to_le_bytes());
    }
    out
}

fn drain_uart_text(outbox: &mut Outbox) -> Vec<u8> {
    let mut out = Vec::new();
    let count = outbox.outgoing_count();
    for i in 0..count {
        let slot = outbox.outgoing(i);
        if outbox.messages.channel(slot).is(b"uart0")
            && outbox.messages.kind(slot).is(b"data")
            && let Some(cap_riscv::protocol::message::Value::Bytes { start, length }) =
                outbox.messages.find(slot, b"bytes")
        {
            let mut buf = vec![0u8; length as usize];
            let got = outbox.messages.payload(slot, start, length, 0, &mut buf);
            out.extend_from_slice(&buf[..got]);
        }
    }
    outbox.discard();
    out
}

#[test]
fn sv39_sv48_sv57_walks_and_superpages() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build_rv64(
            &mut machine,
            b"rv64imafdc_zicsr_zifencei",
            1,
            8 << 20,
            false,
        );
        enable_all_pmp(&mut machine);

        let csrs = &mut machine.hart_mut(0).csrs;
        for mode in [8u64, 9, 10, 0] {
            assert!(csrs.write(csr::SATP, mode << 60, Privilege::Supervisor));
            assert_eq!(csrs.satp >> 60, mode);
        }
        assert!(csrs.write(csr::SATP, 8u64 << 60, Privilege::Supervisor));
        assert!(csrs.write(csr::SATP, 11u64 << 60, Privilege::Supervisor));
        assert_eq!(csrs.satp >> 60, 8, "unsupported satp mode must be ignored");

        let pt_l2 = platform::RAM + 0x1000;
        let pt_l1 = platform::RAM + 0x2000;
        let pt_l0 = platform::RAM + 0x3000;
        let target_pa = platform::RAM + 0x0040_0000;
        let va_4k: u64 = 0xffff_ffff_8000_1234;
        let vpn2 = (va_4k >> 30) & 0x1ff;
        let vpn1 = (va_4k >> 21) & 0x1ff;
        let vpn0 = (va_4k >> 12) & 0x1ff;
        write_pte(
            &mut machine,
            pt_l2 + vpn2 * 8,
            ((pt_l1 >> 12) << 10) | PTE_V,
        );
        write_pte(
            &mut machine,
            pt_l1 + vpn1 * 8,
            ((pt_l0 >> 12) << 10) | PTE_V,
        );
        write_pte(
            &mut machine,
            pt_l0 + vpn0 * 8,
            ((target_pa >> 12) << 10) | PTE_V | PTE_R | PTE_W | PTE_A | PTE_D,
        );
        write_pte(
            &mut machine,
            pt_l1 + 8,
            ((target_pa >> 12) << 10) | PTE_V | PTE_R | PTE_W | PTE_A | PTE_D,
        );
        write_pte(
            &mut machine,
            pt_l1 + 16,
            (((target_pa + 0x1000) >> 12) << 10) | PTE_V | PTE_R | PTE_A,
        );

        machine.hart_mut(0).csrs.satp = (8u64 << 60) | (pt_l2 >> 12);
        assert_eq!(
            xlate(&mut machine, Privilege::Supervisor, va_4k, AccessKind::Load).ok(),
            Some(target_pa + 0x234)
        );
        assert_eq!(
            xlate(
                &mut machine,
                Privilege::Supervisor,
                0xffff_ffff_8020_5678,
                AccessKind::Store,
            )
            .ok(),
            Some(target_pa + 0x5678)
        );
        assert!(
            xlate(
                &mut machine,
                Privilege::Supervisor,
                0xffff_ffff_8040_0000,
                AccessKind::Load,
            )
            .is_err()
        );
        assert!(
            xlate(
                &mut machine,
                Privilege::Supervisor,
                1u64 << 38,
                AccessKind::Load
            )
            .is_err()
        );

        let pt4_l3 = platform::RAM + 0x4000;
        let pt4_l2 = platform::RAM + 0x5000;
        let pt4_l1 = platform::RAM + 0x6000;
        let pt4_l0 = platform::RAM + 0x7000;
        let va48: u64 = 0xffff_8000_0000_3456;
        let v3 = (va48 >> 39) & 0x1ff;
        let v2 = (va48 >> 30) & 0x1ff;
        let v1 = (va48 >> 21) & 0x1ff;
        let v0 = (va48 >> 12) & 0x1ff;
        write_pte(
            &mut machine,
            pt4_l3 + v3 * 8,
            ((pt4_l2 >> 12) << 10) | PTE_V,
        );
        write_pte(
            &mut machine,
            pt4_l2 + v2 * 8,
            ((pt4_l1 >> 12) << 10) | PTE_V,
        );
        write_pte(
            &mut machine,
            pt4_l1 + v1 * 8,
            ((pt4_l0 >> 12) << 10) | PTE_V,
        );
        write_pte(
            &mut machine,
            pt4_l0 + v0 * 8,
            ((target_pa >> 12) << 10) | PTE_V | PTE_R | PTE_A,
        );
        machine.hart_mut(0).csrs.satp = (9u64 << 60) | (pt4_l3 >> 12);
        assert_eq!(
            xlate(&mut machine, Privilege::Supervisor, va48, AccessKind::Load).ok(),
            Some(target_pa + 0x456)
        );
        assert!(
            xlate(
                &mut machine,
                Privilege::Supervisor,
                1u64 << 47,
                AccessKind::Load
            )
            .is_err()
        );

        let pt5_l4 = platform::RAM + 0x8000;
        let pt5_l3 = platform::RAM + 0x9000;
        let pt5_l2 = platform::RAM + 0xa000;
        let pt5_l1 = platform::RAM + 0xb000;
        let pt5_l0 = platform::RAM + 0xc000;
        let va57: u64 = 0xff00_0000_0000_2789;
        let w4 = (va57 >> 48) & 0x1ff;
        let w0 = (va57 >> 12) & 0x1ff;
        write_pte(
            &mut machine,
            pt5_l4 + w4 * 8,
            ((pt5_l3 >> 12) << 10) | PTE_V,
        );
        write_pte(&mut machine, pt5_l3, ((pt5_l2 >> 12) << 10) | PTE_V);
        write_pte(&mut machine, pt5_l2, ((pt5_l1 >> 12) << 10) | PTE_V);
        write_pte(&mut machine, pt5_l1, ((pt5_l0 >> 12) << 10) | PTE_V);
        write_pte(
            &mut machine,
            pt5_l0 + w0 * 8,
            ((target_pa >> 12) << 10) | PTE_V | PTE_R | PTE_W | PTE_A | PTE_D,
        );
        machine.hart_mut(0).csrs.satp = (10u64 << 60) | (pt5_l4 >> 12);
        assert_eq!(
            xlate(&mut machine, Privilege::Supervisor, va57, AccessKind::Store).ok(),
            Some(target_pa + 0x789)
        );
        assert!(
            xlate(
                &mut machine,
                Privilege::Supervisor,
                1u64 << 56,
                AccessKind::Load
            )
            .is_err()
        );

        let pte_addr = pt5_l0 + w0 * 8;
        write_pte(
            &mut machine,
            pte_addr,
            ((target_pa >> 12) << 10) | PTE_V | PTE_R | PTE_W | PTE_A | PTE_D | PTE_PBMT_NC,
        );
        assert!(xlate(&mut machine, Privilege::Supervisor, va57, AccessKind::Load).is_err());
        machine.hart_mut(0).csrs.menvcfg |= ENVIRONMENT_PBMTE;
        assert_eq!(
            xlate(&mut machine, Privilege::Supervisor, va57, AccessKind::Load).ok(),
            Some(target_pa + 0x789)
        );
        write_pte(
            &mut machine,
            pte_addr,
            ((target_pa >> 12) << 10) | PTE_V | PTE_R | PTE_A | PTE_PBMT_IO,
        );
        assert_eq!(
            xlate(&mut machine, Privilege::Supervisor, va57, AccessKind::Load).ok(),
            Some(target_pa + 0x789)
        );
        write_pte(
            &mut machine,
            pte_addr,
            ((target_pa >> 12) << 10) | PTE_V | PTE_R | PTE_A | PTE_PBMT_RSVD,
        );
        assert!(xlate(&mut machine, Privilege::Supervisor, va57, AccessKind::Load).is_err());

        write_pte(
            &mut machine,
            pte_addr,
            ((target_pa >> 12) << 10) | PTE_V | PTE_R | PTE_W,
        );
        assert!(xlate(&mut machine, Privilege::Supervisor, va57, AccessKind::Store).is_err());
        machine.hart_mut(0).csrs.menvcfg |= ENVIRONMENT_ADUE;
        assert_eq!(
            xlate(&mut machine, Privilege::Supervisor, va57, AccessKind::Store).ok(),
            Some(target_pa + 0x789)
        );
        let updated = machine.bus.read(pte_addr, 8).expect("read pte");
        assert_ne!(updated & PTE_A, 0);
        assert_ne!(updated & PTE_D, 0);

        machine.release();
    });
}

#[test]
fn rv64y_cheri_pte_enforcement_both_modes() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build_rv64(
            &mut machine,
            b"rv64imafdcy_zicsr_zifencei",
            1,
            4 << 20,
            false,
        );
        enable_all_pmp(&mut machine);

        let pt_l2 = platform::RAM + 0x1000;
        let pt_l1 = platform::RAM + 0x2000;
        let pt_l0 = platform::RAM + 0x3000;
        let data_pa = platform::RAM + 0x4000;
        let va: u64 = 0x1000;
        let pte_addr = pt_l0 + 8;

        write_pte(&mut machine, pt_l2, ((pt_l1 >> 12) << 10) | PTE_V);
        write_pte(&mut machine, pt_l1, ((pt_l0 >> 12) << 10) | PTE_V);
        machine.hart_mut(0).csrs.satp = (8u64 << 60) | (pt_l2 >> 12);

        let base_leaf = ((data_pa >> 12) << 10) | PTE_V | PTE_R | PTE_W | PTE_A | PTE_D;

        write_pte(&mut machine, pte_addr, base_leaf);
        let err = xlate_cap(
            &mut machine,
            Privilege::Supervisor,
            va,
            AccessKind::Store,
            true,
        )
        .err()
        .expect("tagged cap store must fault");
        assert!(err.cause == TrapCause::Exception(ExceptionCause::CheriStorePageFault));
        assert_eq!(err.cause.code(), 36);

        assert!(
            xlate_cap(
                &mut machine,
                Privilege::Supervisor,
                va,
                AccessKind::Store,
                false,
            )
            .is_ok()
        );
        let load_res = xlate_cap(
            &mut machine,
            Privilege::Supervisor,
            va,
            AccessKind::Load,
            false,
        )
        .ok()
        .expect("load translation");
        assert!(load_res.capability_load == CapabilityLoadPolicy::ClearTag);

        write_pte(&mut machine, pte_addr, base_leaf | PTE_Y);
        let st_res = xlate_cap(
            &mut machine,
            Privilege::Supervisor,
            va,
            AccessKind::Store,
            true,
        )
        .ok()
        .expect("store with PTE_Y");
        assert_eq!(st_res.physical, data_pa);
        let ld_res = xlate_cap(
            &mut machine,
            Privilege::Supervisor,
            va,
            AccessKind::Load,
            false,
        )
        .ok()
        .expect("load with PTE_Y");
        assert!(ld_res.capability_load == CapabilityLoadPolicy::Normal);

        write_pte(&mut machine, pte_addr, base_leaf | PTE_U | PTE_CW | PTE_CRG);
        let ld_crg = xlate_cap(&mut machine, Privilege::User, va, AccessKind::Load, false)
            .ok()
            .expect("load with CW+CRG");
        assert!(ld_crg.capability_load == CapabilityLoadPolicy::TrapIfTagged);
        assert!(
            machine
                .hart_mut(0)
                .csrs
                .write(csr::SSTATUS, status::UYRG, Privilege::Supervisor)
        );
        let ld_crg_ok = xlate_cap(&mut machine, Privilege::User, va, AccessKind::Load, false)
            .ok()
            .expect("load with matching UYRG");
        assert!(ld_crg_ok.capability_load == CapabilityLoadPolicy::Normal);

        assert!(
            machine
                .hart_mut(0)
                .csrs
                .write(csr::SSTATUS, status::YRGE, Privilege::Supervisor)
        );
        write_pte(&mut machine, pte_addr, base_leaf | PTE_YR);
        let err = xlate_cap(
            &mut machine,
            Privilege::Supervisor,
            va,
            AccessKind::Store,
            true,
        )
        .err()
        .expect("YW=0 must fault");
        assert!(err.cause == TrapCause::Exception(ExceptionCause::CheriStorePageFault));

        write_pte(&mut machine, pte_addr, base_leaf | PTE_YW | PTE_YR);
        let err = xlate_cap(
            &mut machine,
            Privilege::Supervisor,
            va,
            AccessKind::Store,
            true,
        )
        .err()
        .expect("YD=0 under Svade must fault");
        assert!(err.cause == TrapCause::Exception(ExceptionCause::CheriStorePageFault));

        machine.hart_mut(0).csrs.menvcfg |= ENVIRONMENT_ADUE;
        assert!(
            xlate_cap(
                &mut machine,
                Privilege::Supervisor,
                va,
                AccessKind::Store,
                true
            )
            .is_ok()
        );
        assert_ne!(machine.bus.read(pte_addr, 8).expect("read pte") & PTE_YD, 0);

        write_pte(&mut machine, pte_addr, base_leaf);
        assert!(
            xlate_cap(
                &mut machine,
                Privilege::Supervisor,
                va,
                AccessKind::Load,
                false
            )
            .ok()
            .expect("load")
            .capability_load
                == CapabilityLoadPolicy::ClearTag
        );
        write_pte(&mut machine, pte_addr, base_leaf | PTE_YRG);
        assert!(
            xlate_cap(
                &mut machine,
                Privilege::Supervisor,
                va,
                AccessKind::Load,
                false
            )
            .ok()
            .expect("load")
            .capability_load
                == CapabilityLoadPolicy::Normal
        );

        write_pte(&mut machine, pte_addr, base_leaf | PTE_YR | PTE_YRG);
        assert!(
            xlate_cap(
                &mut machine,
                Privilege::Supervisor,
                va,
                AccessKind::Load,
                false
            )
            .ok()
            .expect("load")
            .capability_load
                == CapabilityLoadPolicy::TrapIfTagged
        );
        assert!(machine.hart_mut(0).csrs.write(
            csr::SSTATUS,
            status::YRGE | status::SYRG,
            Privilege::Supervisor,
        ));
        assert!(
            xlate_cap(
                &mut machine,
                Privilege::Supervisor,
                va,
                AccessKind::Load,
                false
            )
            .ok()
            .expect("load")
            .capability_load
                == CapabilityLoadPolicy::Normal
        );

        let cheri_mask = (1u64 << 32) | (1u64 << 33) | (1u64 << 34) | (1u64 << 35) | (1u64 << 36);
        assert!(
            machine
                .hart_mut(0)
                .csrs
                .write(csr::MEDELEG, cheri_mask, Privilege::Machine)
        );
        assert_eq!(machine.hart(0).csrs.medeleg & cheri_mask, cheri_mask);

        let root_cap = Y128::root();
        let data_cap = root_cap.set_address_checked(va, false);
        assert!(machine.bus.write_y(data_pa, data_cap));
        let mut hart = machine.hart(0).clone();
        hart.privilege = Privilege::Supervisor;
        hart.registers[10] = data_cap.address;
        hart.metadata[10] = data_cap.metadata;
        hart.tags |= 1 << 10;
        hart.registers[11] = data_cap.address;
        hart.metadata[11] = data_cap.metadata;
        hart.tags |= 1 << 11;
        assert!(hart.csrs.write(csr::SSTATUS, 0, Privilege::Supervisor));
        write_pte(&mut machine, pte_addr, base_leaf);
        {
            let mut rec = cap_riscv::machine::hart::RetireRecord::BLANK;
            let mut proc = cap_riscv::machine::processor::Processor::new(
                &mut machine.bus,
                &mut hart,
                &mut rec,
                0,
                4,
            );
            let loaded = proc
                .load_y(10, 0)
                .ok()
                .expect("load_y succeeds with cleared tag");
            assert!(!loaded.tag, "PTE_Y=0 must clear loaded capability tag");
            let err = proc.store_y(10, 0, 11).expect_err("store_y must fault");
            assert!(err.cause == TrapCause::Exception(ExceptionCause::CheriStorePageFault));
        }
        assert!(
            hart.csrs
                .write(csr::SSTATUS, status::YRGE, Privilege::Supervisor)
        );
        write_pte(&mut machine, pte_addr, base_leaf | PTE_YR | PTE_YRG);
        {
            let mut rec = cap_riscv::machine::hart::RetireRecord::BLANK;
            let mut proc = cap_riscv::machine::processor::Processor::new(
                &mut machine.bus,
                &mut hart,
                &mut rec,
                0,
                4,
            );
            let err = proc
                .load_y(10, 0)
                .err()
                .expect("load_y must trap on gen mismatch");
            assert!(err.cause == TrapCause::Exception(ExceptionCause::CheriLoadPageFault));
        }

        machine.release();
    });
}

#[test]
fn sstc_stimecmp_and_plic_supervisor_context_deliver_interrupts() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build_rv64(&mut machine, b"rv64imafdc_zicsr_zifencei", 1, 4 << 20, true);
        let _ = machine
            .prepare_sbi_boot(b"", None)
            .ok()
            .expect("prepare_sbi_boot");

        assert_ne!(machine.hart(0).csrs.menvcfg & ENVIRONMENT_STCE, 0);
        assert!(
            machine
                .hart_mut(0)
                .csrs
                .write(csr::STIMECMP, 5, Privilege::Supervisor)
        );
        assert_eq!(
            machine
                .hart(0)
                .csrs
                .read(csr::STIMECMP, Privilege::Supervisor),
            Some(5)
        );
        assert_eq!(machine.hart(0).csrs.pending_interrupts() & (1 << 5), 0);
        machine.hart_mut(0).csrs.cycle = 60;
        assert_ne!(machine.hart(0).csrs.pending_interrupts() & (1 << 5), 0);
        assert!(
            machine
                .hart_mut(0)
                .csrs
                .write(csr::STIMECMP, 100, Privilege::Supervisor)
        );
        assert_eq!(machine.hart(0).csrs.pending_interrupts() & (1 << 5), 0);

        assert!(machine.bus.write(platform::PLIC + 10 * 4, 4, 1));
        assert!(machine.bus.write(platform::PLIC + 0x2080, 4, 1 << 10));
        assert!(machine.bus.write(platform::PLIC + 0x20_1000, 4, 0));
        assert!(machine.bus.write(platform::UART + 1, 1, 2));
        assert!(machine.bus.write(platform::UART, 1, u64::from(b'A')));
        machine.bus.tick(0);
        let pending = machine.bus.hardware_interrupts(0);
        assert_ne!(pending & (1 << 9), 0, "PLIC context 1 must raise SEIP");
        let claimed = machine
            .bus
            .read(platform::PLIC + 0x20_1004, 4)
            .expect("claim");
        assert_eq!(claimed, 10);

        machine.release();
    });
}

fn read_be32(bytes: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn read_be64(bytes: &[u8], off: usize) -> u64 {
    u64::from_be_bytes([
        bytes[off],
        bytes[off + 1],
        bytes[off + 2],
        bytes[off + 3],
        bytes[off + 4],
        bytes[off + 5],
        bytes[off + 6],
        bytes[off + 7],
    ])
}

struct ParsedFdt {
    nodes: Vec<String>,
    props: Vec<(String, String, Vec<u8>)>,
}

fn parse_fdt(dtb: &[u8]) -> ParsedFdt {
    assert!(dtb.len() >= 40);
    assert_eq!(read_be32(dtb, 0), fdt::FDT_MAGIC);
    let totalsize = read_be32(dtb, 4) as usize;
    assert_eq!(totalsize, dtb.len());
    let off_struct = read_be32(dtb, 8) as usize;
    let off_strings = read_be32(dtb, 12) as usize;
    let off_rsvmap = read_be32(dtb, 16) as usize;
    assert_eq!(read_be32(dtb, 20), fdt::FDT_VERSION);
    assert_eq!(read_be32(dtb, 24), fdt::FDT_LAST_COMP_VERSION);
    let size_strings = read_be32(dtb, 32) as usize;
    let size_struct = read_be32(dtb, 36) as usize;
    assert_eq!(off_rsvmap % 8, 0);
    assert_eq!(read_be64(dtb, off_rsvmap), 0);
    assert_eq!(read_be64(dtb, off_rsvmap + 8), 0);
    assert_eq!(off_strings + size_strings, totalsize);

    let mut nodes = Vec::new();
    let mut props = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut pos = off_struct;
    let end = off_struct + size_struct;
    let mut saw_end = false;

    while pos < end {
        let token = read_be32(dtb, pos);
        pos += 4;
        match token {
            fdt::FDT_BEGIN_NODE => {
                let start = pos;
                while dtb[pos] != 0 {
                    pos += 1;
                }
                let name = String::from_utf8(dtb[start..pos].to_vec()).expect("utf8 node");
                pos = (pos + 4) & !3;
                let path = if stack.is_empty() {
                    "/".to_string()
                } else if stack.len() == 1 {
                    format!("/{name}")
                } else {
                    format!("{}/{name}", stack.last().expect("parent"))
                };
                nodes.push(path.clone());
                stack.push(path);
            }
            fdt::FDT_END_NODE => {
                stack.pop().expect("balanced end node");
            }
            fdt::FDT_PROP => {
                let len = read_be32(dtb, pos) as usize;
                let nameoff = read_be32(dtb, pos + 4) as usize;
                pos += 8;
                let val = dtb[pos..pos + len].to_vec();
                pos = (pos + len + 3) & !3;
                let mut nend = off_strings + nameoff;
                while dtb[nend] != 0 {
                    nend += 1;
                }
                let pname =
                    String::from_utf8(dtb[off_strings + nameoff..nend].to_vec()).expect("utf8");
                props.push((stack.last().expect("node").clone(), pname, val));
            }
            fdt::FDT_END => {
                saw_end = true;
                break;
            }
            other => panic!("unexpected FDT token {other:#x}"),
        }
    }
    assert!(saw_end);
    assert!(stack.is_empty());
    ParsedFdt { nodes, props }
}

#[test]
fn fdt_v17_generator_emits_complete_valid_tree() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build_rv64(
            &mut machine,
            b"rv64imafdcy_zicsr_zifencei",
            2,
            128 << 20,
            true,
        );
        let virtio_base = 0x1000_1000u64;
        machine
            .bus
            .attach(MappedDevice::new(
                virtio_base,
                b"block0",
                11,
                DeviceModel::VirtioBlock(VirtioBlock::new(100_000_000, 4096, false, 0, u64::MAX)),
            ))
            .ok()
            .expect("attach virtio-blk");

        let mut blob = FdtBlob::EMPTY;
        let cfg = FdtConfig {
            isa: machine.options.isa,
            harts: 2,
            memory_base: platform::RAM,
            memory_size: 128 << 20,
            timebase: 10_000_000,
            uart_register_spacing: 1,
            cmdline: b"console=ttyS0 root=/dev/vda",
            initrd: Some((0x8400_0000, 0x8410_0000)),
        };
        fdt::generate(&cfg, &machine.bus, &mut blob)
            .ok()
            .expect("fdt generate");
        let parsed = parse_fdt(blob.bytes());

        for required in [
            "/",
            "/chosen",
            "/memory@80000000",
            "/cpus",
            "/cpus/cpu@0",
            "/cpus/cpu@0/interrupt-controller",
            "/cpus/cpu@1",
            "/cpus/cpu@1/interrupt-controller",
            "/soc",
            "/soc/clint@2000000",
            "/soc/plic@c000000",
            "/soc/serial@10000000",
            "/soc/test@100000",
            "/soc/virtio_mmio@10001000",
        ] {
            assert!(
                parsed.nodes.iter().any(|n| n == required),
                "missing node {required}; got {:?}",
                parsed.nodes
            );
        }

        let prop = |node: &str, name: &str| -> &[u8] {
            &parsed
                .props
                .iter()
                .find(|(n, p, _)| n == node && p == name)
                .unwrap_or_else(|| panic!("missing prop {node}:{name}"))
                .2
        };

        assert_eq!(
            prop("/chosen", "bootargs"),
            b"console=ttyS0 root=/dev/vda\0"
        );
        assert_eq!(prop("/chosen", "stdout-path"), b"/soc/serial@10000000\0");
        assert_eq!(
            read_be64(prop("/chosen", "linux,initrd-start"), 0),
            0x8400_0000
        );
        assert_eq!(
            read_be64(prop("/chosen", "linux,initrd-end"), 0),
            0x8410_0000
        );
        assert_eq!(read_be64(prop("/memory@80000000", "reg"), 0), platform::RAM);
        assert_eq!(read_be64(prop("/memory@80000000", "reg"), 8), 128 << 20);
        assert_eq!(
            read_be32(prop("/cpus", "timebase-frequency"), 0),
            10_000_000
        );
        assert_eq!(prop("/cpus/cpu@0", "mmu-type"), b"riscv,sv48\0");
        let isa_str = String::from_utf8_lossy(prop("/cpus/cpu@0", "riscv,isa"));
        assert!(isa_str.contains("rv64imafdcy"), "unexpected isa: {isa_str}");
        assert!(isa_str.contains("sstc"), "missing sstc in isa: {isa_str}");
        assert_eq!(
            prop("/soc/virtio_mmio@10001000", "compatible"),
            b"virtio,mmio\0"
        );
        assert_eq!(
            read_be32(prop("/soc/virtio_mmio@10001000", "interrupts"), 0),
            11
        );

        machine.release();
    });
}

fn run_sbi_guest_check(isa_str: &[u8], raw_image: bool) {
    let mut machine = Machine::BLANK;
    build_rv64(&mut machine, isa_str, 2, 16 << 20, true);

    let msg_addr: u64 = platform::RAM + 0x0020_1000;
    let code_words: Vec<u32> = vec![
        pack::i_word(pack::OP_IMM, 0, 8, 10, 0),
        pack::i_word(pack::OP_IMM, 0, 9, 11, 0),
        pack::i_word(pack::LOAD, 2, 18, 11, 0),
        pack::i_word(pack::OP_IMM, 0, 17, 0, sbi::EID_BASE),
        pack::i_word(pack::OP_IMM, 0, 16, 0, 0),
        ecall_word(),
        pack::i_word(pack::OP_IMM, 0, 19, 11, 0),
        pack::i_word(pack::OP_IMM, 0, 17, 0, sbi::EID_BASE),
        pack::i_word(pack::OP_IMM, 0, 16, 0, 1),
        ecall_word(),
        pack::i_word(pack::OP_IMM, 0, 20, 11, 0),
        pack::u_word(pack::LUI, 10, 0x44424),
        pack::i_word(pack::OP_IMM, 0, 10, 10, 0x34e),
        pack::i_word(pack::OP_IMM, 0, 17, 0, sbi::EID_BASE),
        pack::i_word(pack::OP_IMM, 0, 16, 0, 3),
        ecall_word(),
        pack::i_word(pack::OP_IMM, 0, 21, 11, 0),
        pack::i_word(pack::OP_IMM, 0, 17, 0, sbi::EID_LEGACY_CONSOLE_PUTCHAR),
        pack::i_word(pack::OP_IMM, 0, 10, 0, u64::from(b'H')),
        ecall_word(),
        pack::u_word(pack::LUI, 17, 0x44424),
        pack::i_word(pack::OP_IMM, 0, 17, 17, 0x34e),
        pack::i_word(pack::OP_IMM, 0, 16, 0, 2),
        pack::i_word(pack::OP_IMM, 0, 10, 0, u64::from(b'i')),
        ecall_word(),
        pack::u_word(pack::LUI, 17, 0x44424),
        pack::i_word(pack::OP_IMM, 0, 17, 17, 0x34e),
        pack::i_word(pack::OP_IMM, 0, 16, 0, 0),
        pack::i_word(pack::OP_IMM, 0, 10, 0, 2),
        pack::u_word(pack::LUI, 11, 0x80201),
        pack::i_word(pack::OP_IMM, 1, 11, 11, 32),
        pack::i_word(pack::OP_IMM, 5, 11, 11, 32),
        pack::i_word(pack::OP_IMM, 0, 12, 0, 0),
        ecall_word(),
        pack::u_word(pack::LUI, 17, 0x54495),
        pack::i_word(pack::OP_IMM, 0, 17, 17, 0xffff_ffff_ffff_fd45u64),
        pack::i_word(pack::OP_IMM, 0, 16, 0, 0),
        pack::i_word(pack::OP_IMM, 0, 10, 0, 0x700),
        ecall_word(),
        pack::u_word(pack::LUI, 17, 0x52465),
        pack::i_word(pack::OP_IMM, 0, 17, 17, 0xffff_ffff_ffff_fe43u64),
        pack::i_word(pack::OP_IMM, 0, 16, 0, 1),
        ecall_word(),
        pack::i_word(pack::OP_IMM, 0, 22, 10, 0),
        pack::u_word(pack::LUI, 17, 0x00485),
        pack::i_word(pack::OP_IMM, 0, 17, 17, 0x34d),
        pack::i_word(pack::OP_IMM, 0, 16, 0, 2),
        pack::i_word(pack::OP_IMM, 0, 10, 0, 1),
        ecall_word(),
        pack::i_word(pack::OP_IMM, 0, 23, 11, 0),
        pack::u_word(pack::LUI, 17, 0x53525),
        pack::i_word(pack::OP_IMM, 0, 17, 17, 0x354),
        pack::i_word(pack::OP_IMM, 0, 16, 0, 0),
        pack::i_word(pack::OP_IMM, 0, 10, 0, 0),
        pack::i_word(pack::OP_IMM, 0, 11, 0, 0),
        ecall_word(),
    ];

    let code_bytes = words_to_bytes(&code_words);
    if raw_image {
        let mut image = vec![0u8; 64 + code_bytes.len()];
        let image_len = image.len() as u64;
        let jump_over_header = pack::JAL | pack::j(64);
        image[0..4].copy_from_slice(&jump_over_header.to_le_bytes());
        image[0x08..0x10].copy_from_slice(&0x20_0000u64.to_le_bytes());
        image[0x10..0x18].copy_from_slice(&image_len.to_le_bytes());
        image[0x30..0x38].copy_from_slice(b"RISCV\0\0\0");
        image[0x38..0x3c].copy_from_slice(b"RSC\x05");
        image[64..].copy_from_slice(&code_bytes);
        let entry = machine.load_linux_image(&image).ok().expect("load Image");
        assert_eq!(entry, platform::RAM + 0x20_0000);
    } else {
        let entry = platform::RAM + 0x20_0000;
        machine
            .load_memory(entry, &code_bytes)
            .ok()
            .expect("load code");
        machine.set_entry(entry);
        machine.kernel_end = entry + code_bytes.len() as u64;
    }
    machine
        .load_memory(msg_addr, b"!\n")
        .ok()
        .expect("load msg");

    let dtb_addr = machine
        .prepare_sbi_boot(b"earlycon=sbi console=ttyS0", None)
        .ok()
        .expect("prepare_sbi_boot");
    assert_eq!(dtb_addr % 4096, 0);
    if isa_str.contains(&b'y') {
        assert_ne!(machine.hart(0).tags & (1 << 11), 0);
        assert_eq!(machine.hart(0).registers[11], dtb_addr);
    }

    let mut outbox = Outbox::create().ok().expect("outbox");
    machine.run(10_000, &mut outbox);
    assert!(machine.end == Some(EndReason::Firmware(0)));

    let hart = machine.hart(0);
    assert!(hart.privilege == Privilege::Supervisor);
    assert_eq!(hart.registers[8], 0, "a0 hartid");
    assert_eq!(hart.registers[9], dtb_addr, "a1 dtb_addr");
    let expected_magic = u32::from_le_bytes(fdt::FDT_MAGIC.to_be_bytes()) as i32 as i64 as u64;
    assert_eq!(hart.registers[18], expected_magic, "FDT magic via a1");
    assert_eq!(hart.registers[19], sbi::SBI_SPEC_VERSION);
    assert_eq!(hart.registers[20], sbi::SBI_IMPL_ID);
    assert_eq!(hart.registers[21], 1, "DBCN probed supported");
    assert_eq!(hart.registers[22], 0, "RFNC success");
    assert_eq!(hart.registers[23], 1, "hart 1 initially STOPPED");
    assert_eq!(hart.csrs.stimecmp, 0x700, "TIME set_timer updated stimecmp");

    let console = drain_uart_text(&mut outbox);
    assert_eq!(console, b"Hi!\n");

    outbox.release();
    machine.release();
}

#[test]
fn sbi_v01_and_v20_boot_rv64_elf_and_linux_image() {
    on_a_large_stack(|| {
        run_sbi_guest_check(b"rv64imafdc_zicsr_zifencei", false);
        run_sbi_guest_check(b"rv64imafdc_zicsr_zifencei", true);
    });
}

#[test]
fn sbi_v01_and_v20_boot_rv64y_purecap_and_linux_image() {
    on_a_large_stack(|| {
        run_sbi_guest_check(b"rv64imafdcy_zicsr_zifencei", false);
        run_sbi_guest_check(b"rv64imafdcy_zicsr_zifencei", true);
    });
}

#[test]
fn elf_with_high_virtual_vaddr_and_physical_paddr_loads_cleanly() {
    on_a_large_stack(|| {
        let code = words_to_bytes(&[
            pack::i_word(pack::OP_IMM, 0, 17, 0, sbi::EID_LEGACY_SHUTDOWN),
            ecall_word(),
        ]);
        let phoff = 64u64;
        let data_off = 128u64;
        let mut hdr = Header::new(64, Header::EXECUTABLE);
        hdr.entry = 0xffff_ffff_8020_0000;
        hdr.segments = phoff;
        hdr.segment_count = 1;
        let mut seg = Segment::new(Segment::LOAD, Segment::READ | Segment::EXECUTE);
        seg.offset = data_off;
        seg.address = 0xffff_ffff_8020_0000;
        seg.physical = 0x8020_0000;
        seg.file_size = code.len() as u64;
        seg.memory_size = code.len() as u64;
        seg.align = 4096;

        let mut elf_bytes = vec![0u8; data_off as usize + code.len()];
        hdr.write(&mut elf_bytes[0..64]).ok().expect("write hdr");
        seg.write(64, &mut elf_bytes[64..120])
            .ok()
            .expect("write phdr");
        elf_bytes[data_off as usize..].copy_from_slice(&code);

        let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("cap-riscv-vaddr-test-{}.elf", std::process::id()));
        std::fs::write(&path, &elf_bytes).expect("write temp elf");

        let mut system = System::new();
        let mut elf = ElfFile::load(&mut system, path.as_os_str().as_encoded_bytes(), false)
            .ok()
            .expect("ElfFile::load");
        let _ = std::fs::remove_file(&path);

        let mut machine = Machine::BLANK;
        build_rv64(
            &mut machine,
            b"rv64imafdc_zicsr_zifencei",
            1,
            16 << 20,
            true,
        );
        machine.load_elf(&elf).ok().expect("load_elf via p_paddr");
        elf.release();
        assert_eq!(machine.hart(0).pc, 0x8020_0000);
        let _ = machine.prepare_sbi_boot(b"", None).ok().expect("sbi boot");

        let mut outbox = Outbox::create().ok().expect("outbox");
        machine.run(1000, &mut outbox);
        assert!(machine.end == Some(EndReason::Firmware(0)));

        outbox.release();
        machine.release();
    });
}

#[test]
fn sbi_hsm_starts_secondary_hart_and_ipi_wakes_it() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build_rv64(
            &mut machine,
            b"rv64imafdc_zicsr_zifencei",
            2,
            16 << 20,
            true,
        );

        let primary_pc = platform::RAM + 0x20_0000;
        let secondary_pc = platform::RAM + 0x20_1000;
        let primary = words_to_bytes(&[
            pack::u_word(pack::LUI, 17, 0x00485),
            pack::i_word(pack::OP_IMM, 0, 17, 17, 0x34d),
            pack::i_word(pack::OP_IMM, 0, 16, 0, 0),
            pack::i_word(pack::OP_IMM, 0, 10, 0, 1),
            pack::u_word(pack::LUI, 11, 0x80201),
            pack::i_word(pack::OP_IMM, 1, 11, 11, 32),
            pack::i_word(pack::OP_IMM, 5, 11, 11, 32),
            pack::i_word(pack::OP_IMM, 0, 12, 0, 0x42),
            ecall_word(),
            pack::JAL | pack::j(0),
        ]);
        let secondary = words_to_bytes(&[
            pack::i_word(pack::OP_IMM, 0, 8, 10, 0),
            pack::i_word(pack::OP_IMM, 0, 9, 11, 0),
            pack::i_word(pack::OP_IMM, 0, 17, 0, sbi::EID_LEGACY_CONSOLE_PUTCHAR),
            pack::i_word(pack::OP_IMM, 0, 10, 0, u64::from(b'2')),
            ecall_word(),
            pack::i_word(pack::OP_IMM, 0, 17, 0, sbi::EID_LEGACY_SHUTDOWN),
            ecall_word(),
        ]);
        machine
            .load_memory(primary_pc, &primary)
            .ok()
            .expect("load primary");
        machine
            .load_memory(secondary_pc, &secondary)
            .ok()
            .expect("load secondary");
        machine.set_entry(primary_pc);
        machine.kernel_end = secondary_pc + 4096;
        let _ = machine.prepare_sbi_boot(b"", None).ok().expect("sbi boot");
        assert!(!machine.hart(0).stopped);
        assert!(machine.hart(1).stopped);

        let mut outbox = Outbox::create().ok().expect("outbox");
        machine.run(5000, &mut outbox);
        assert!(machine.end == Some(EndReason::Firmware(0)));
        assert!(!machine.hart(1).stopped);
        assert_eq!(machine.hart(1).registers[8], 1);
        assert_eq!(machine.hart(1).registers[9], 0x42);
        assert_eq!(drain_uart_text(&mut outbox), b"2");

        outbox.release();
        machine.release();
    });
}

#[test]
fn sbi_cli_options_auto_enable_msu_and_validate() {
    let desc = MachineStage::describe(MachineChoice::Rv64);
    let cmd = CommandLine::parse(
        &desc,
        &[
            b"--target",
            b"rv64imafdc_zicsr_zifencei",
            b"--sbi",
            b"--cmdline",
            b"console=ttyS0",
            b"--dtb",
            b"board.dtb",
            b"--initrd",
            b"initrd.cpio",
        ],
    )
    .ok()
    .expect("parse sbi options");
    let opts = MachineStage::options(MachineChoice::Rv64, &cmd)
        .ok()
        .expect("sbi options valid");
    assert!(opts.sbi);
    assert!(opts.isa.has(cap_riscv::isa::Extension::S));
    assert!(opts.isa.has(cap_riscv::isa::Extension::U));

    let bad = CommandLine::parse(
        &desc,
        &[
            b"--target",
            b"rv64imafdc_zicsr_zifencei",
            b"--sbi",
            b"--privileges",
            b"m",
        ],
    )
    .ok()
    .expect("parses");
    assert!(MachineStage::options(MachineChoice::Rv64, &bad).is_err());
}

#[test]
fn decode_cache_matches_uncached_across_self_modifying_fence_i() {
    on_a_large_stack(|| {
        let run_once = |decode_cache: bool| -> (u64, u64) {
            let mut machine = Box::new(Machine::BLANK);
            build_rv64(&mut machine, b"rv64imac_zicsr_zifencei", 1, 16 << 20, false);
            machine.options.decode_cache = decode_cache;

            let base = platform::RAM;
            let words: [u32; 20] = [
                0x0000_0513, // 0x00: addi x10, x0, 0
                0x0000_0593, // 0x04: addi x11, x0, 0
                0x0000_0617, // 0x08: auipc x12, 0 -> base+0x08
                0x0186_0613, // 0x0c: addi x12, x12, 24 -> base+0x20
                0x00a5_06b7, // 0x10: lui x13, 0x00a50
                0x5136_8693, // 0x14: addi x13, x13, 0x513 -> 0x00a50513 (addi x10, x10, 10)
                0x0000_0013, // 0x18: nop
                0x0000_0013, // 0x1c: nop
                0x0015_0513, // 0x20: target: addi x10, x10, 1 (patched to +10)
                0x0015_8593, // 0x24: addi x11, x11, 1
                0x0020_0713, // 0x28: addi x14, x0, 2
                0x00e5_8863, // 0x2c: beq x11, x14, +16 -> 0x3c (done)
                0x00d6_2023, // 0x30: sw x13, 0(x12) (overwrite 0x20)
                0x0000_100f, // 0x34: fence.i
                0xfe9f_f06f, // 0x38: jal x0, -24 -> 0x20
                0x0010_07b7, // 0x3c: lui x15, 0x100 -> 0x100000 (SiFive test)
                0x0000_5837, // 0x40: lui x16, 0x5 -> 0x5000
                0x5558_0813, // 0x44: addi x16, x16, 0x555 -> 0x5555 (PASS)
                0x0107_a023, // 0x48: sw x16, 0(x15)
                0x0000_006f, // 0x4c: j .
            ];
            let mut code = Vec::with_capacity(words.len() * 4);
            for w in words {
                code.extend_from_slice(&w.to_le_bytes());
            }
            machine.load_memory(base, &code).ok().expect("load");
            machine.set_entry(base);

            let mut outbox = Outbox::create().ok().expect("outbox");
            machine.run(200, &mut outbox);
            assert!(machine.end == Some(EndReason::Firmware(0)));
            let res = (machine.hart(0).registers[10], machine.instructions);
            outbox.release();
            machine.release();
            res
        };

        let uncached = run_once(false);
        let cached = run_once(true);
        assert_eq!(uncached.0, 11, "expected 1 + 10 = 11");
        assert_eq!(cached, uncached, "cached execution must match --no-decode-cache");
    });
}

#[test]
fn virtio_block_advertises_bounded_size_max_and_seg_max() {
    let mut blk = VirtioBlock::new(100_000_000, 1024, false, 0, u64::MAX);
    blk.write(0x014, 4, 0);
    let feat_lo = blk.read(0x010, 4);
    assert_ne!(feat_lo & (1 << 1), 0, "VIRTIO_BLK_F_SIZE_MAX must be set");
    assert_ne!(feat_lo & (1 << 2), 0, "VIRTIO_BLK_F_SEG_MAX must be set");
    let size_max = blk.read(0x108, 4);
    let seg_max = blk.read(0x10c, 4);
    assert!(size_max > 0 && seg_max > 0);
    assert!(
        size_max * seg_max <= cap_riscv::protocol::sizes::CHUNK_SIZE as u64,
        "max transfer {} exceeds CHUNK_SIZE {}",
        size_max * seg_max,
        cap_riscv::protocol::sizes::CHUNK_SIZE
    );
    assert!(
        cap_riscv::devices::stage::backend::Backend::parse(b"blk")
            == cap_riscv::devices::stage::backend::Backend::parse(b"block"),
        "blk must alias block backend"
    );
}

#[test]
fn symbolizer_formats_capability_trap_with_bounds_delta() {
    on_a_large_stack(|| {
        let mut machine = Box::new(Machine::BLANK);
        build_rv64(&mut machine, b"rv64imacy_zicsr_zifencei", 1, 16 << 20, false);

        let base_cap = Y128::root().set_bounds(0x8000_1000, 0x8000_1010).capability;
        machine.hart_mut(0).registers[10] = 0x8000_1018;
        machine.hart_mut(0).metadata[10] = base_cap.metadata;
        machine.hart_mut(0).tags |= 1 << 10;

        let sym = cap_riscv::debug::symbolizer::Symbolizer::EMPTY;
        let mut out = [0u8; 512];
        let word = (10u32 << 15) | (3u32 << 12) | (5u32 << 7) | 0x03;
        let n = sym.format_trap(
            machine.hart(0),
            TrapCause::Exception(ExceptionCause::CheriLoadAccess),
            0x8000_0040,
            0x8000_1018,
            word,
            &mut out,
        );
        let text = core::str::from_utf8(&out[..n]).unwrap();
        assert!(text.contains("cheri-load-access"), "{text}");
        assert!(text.contains("c10=["), "{text}");
        assert!(text.contains("base=0x80001000"), "{text}");
        assert!(text.contains("top=0x80001010"), "{text}");
        assert!(text.contains("delta=+0x8"), "{text}");
        machine.release();
    });
}
