// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common_riscv::capability::cheriot::Capability as CheriotCap;
use cap_common_riscv::capability::y::{Capability as YCap, PointerMode};
use cap_common_riscv::encoding::order::{SLOTS, SP};
use cap_common_riscv::encoding::word::{Decoded, Refusal, decode, encode};
use cap_common_riscv::flavour::Flavour;
use cap_common_riscv::semantics::{
    MAX_OPS, MEM_WINDOW, RefState, SemRule, SemSection, SemanticsTable,
};
use cap_common_riscv::tables::Tables;
use cap_common_riscv::tables::operand::Class;
use cap_common_riscv::tables::set::Set;
use cap_riscv::devices::platform;
use cap_riscv::isa::Isa;
use cap_riscv::machine::core_timing::CoreTiming;
use cap_riscv::machine::{CapabilityKind, Machine, MachineOptions, Timing};
use cap_riscv::transport::Outbox;

const CODE_PC: u64 = platform::RAM;
const DATA_BASE: u64 = platform::RAM + 0x1000;

fn on_a_large_stack(test: fn()) {
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(test)
        .expect("spawn test thread")
        .join()
        .expect("differential test failed");
}

fn scratch_dir(tag: &str) -> Vec<u8> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "cap-riscv-sail-diff-{tag}-{}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create scratch dir");
    dir.to_str().expect("utf-8 scratch dir").as_bytes().to_vec()
}

fn parse_isa(text: &[u8]) -> Isa {
    match Isa::parse(text, b"m") {
        Ok(isa) => isa,
        Err(error) => panic!(
            "Isa::parse({}): {}",
            String::from_utf8_lossy(text),
            String::from_utf8_lossy(error.text())
        ),
    }
}

fn build_machine(machine: &mut Machine, isa_text: &[u8], capabilities: CapabilityKind) {
    let mut options = MachineOptions::BLANK;
    options.capabilities = capabilities;
    options.clock = 100_000_000;
    options.core = CoreTiming::Plain;
    options.harts = 1;
    options.isa = parse_isa(isa_text);
    options.memory = 1 << 20;
    options.quantum = 1000;
    options.timebase = 10_000_000;
    options.timing = Timing::Exact;
    options.uart_register_spacing = 1;
    if let Err(error) = machine.build(&options) {
        panic!(
            "Machine::build({}): {}",
            String::from_utf8_lossy(isa_text),
            String::from_utf8_lossy(error.text())
        );
    }
}

fn load_set(flavour: Flavour, triple: &[u8], tag: &str) -> Box<Set> {
    let dir = scratch_dir(tag);
    let mut system = System::new();
    let mut set = Box::new(Set::new());
    if let Err(problem) = Tables::load(&mut system, &dir, flavour, &mut set) {
        panic!(
            "Tables::load({}): {}",
            String::from_utf8_lossy(triple),
            String::from_utf8_lossy(problem.text())
        );
    }
    let mut target = Target::new();
    if let Err(problem) = target.parse(b"--target", triple) {
        panic!(
            "Target::parse(--target {}): {}",
            String::from_utf8_lossy(triple),
            String::from_utf8_lossy(problem.text())
        );
    }
    if let Err(problem) = target.check(&mut system, &dir) {
        panic!(
            "Target::check({}): {}",
            String::from_utf8_lossy(triple),
            String::from_utf8_lossy(problem.text())
        );
    }
    if flavour == Flavour::Y {
        for t in 0..set.table_count {
            if set.tables[t].y() {
                let mut allowed = b"y=".to_vec();
                allowed.extend_from_slice(set.tables[t].version());
                if let Err(problem) = target.parse(b"--allow-draft", &allowed) {
                    panic!(
                        "Target::parse(--allow-draft {}): {}",
                        String::from_utf8_lossy(&allowed),
                        String::from_utf8_lossy(problem.text())
                    );
                }
                break;
            }
        }
    }
    if let Err(problem) = set.select(&target) {
        panic!(
            "Set::select({}): {}",
            String::from_utf8_lossy(triple),
            String::from_utf8_lossy(problem.text())
        );
    }
    set
}

fn load_semantics() -> Box<SemanticsTable> {
    match SemanticsTable::load_builtin() {
        Ok(table) => Box::new(table),
        Err(err) => panic!(
            "SemanticsTable::load_builtin: {}",
            String::from_utf8_lossy(err.message())
        ),
    }
}

fn find_insn_row(set: &Set, mnemonic: &[u8]) -> usize {
    for r in 0..set.row_count {
        let row = &set.rows[r];
        if row.usable && !row.alias && row.name.get() == mnemonic {
            return r;
        }
    }
    panic!(
        "usable non-alias row not found for `{}`",
        String::from_utf8_lossy(mnemonic)
    );
}

fn encode_insn(set: &Set, mnemonic: &[u8], asm_vals: &[i64]) -> (u32, u64, Vec<u8>) {
    let row = find_insn_row(set, mnemonic);
    let mut values = [0i64; SLOTS];
    for (i, &v) in asm_vals.iter().enumerate() {
        values[i] = v;
    }
    let word = match encode(set, row, &values) {
        Ok(w) => w,
        Err(Refusal::Register(k)) => panic!(
            "encode `{}` refused register at slot {k} (values={asm_vals:?})",
            String::from_utf8_lossy(mnemonic)
        ),
        Err(Refusal::Range(k)) => panic!(
            "encode `{}` refused range at slot {k} (values={asm_vals:?})",
            String::from_utf8_lossy(mnemonic)
        ),
        Err(Refusal::Same(a, b)) => panic!(
            "encode `{}` refused :same ({a}, {b}) (values={asm_vals:?})",
            String::from_utf8_lossy(mnemonic)
        ),
    };
    if set.rows[row].wide {
        (word, 4, word.to_le_bytes().to_vec())
    } else {
        (word, 2, (word as u16).to_le_bytes().to_vec())
    }
}

fn map_decoded_operands(set: &Set, decoded: &Decoded, rule: &SemRule) -> [i64; MAX_OPS] {
    let mut out = [0i64; MAX_OPS];
    for idx in 0..rule.operand_count {
        let target = rule.operand_name(idx).expect("rule operand name");
        let mut matched: Option<i64> = None;
        for k in 0..decoded.order.count {
            let slot = decoded.order.slots[k];
            if slot.operand == SP {
                continue;
            }
            let op = &set.operands[slot.operand as usize];
            let name = op.name.get();
            let val = decoded.values[k];
            let is_match = match target {
                b"rd" | b"cd" => name.starts_with(b"rd") || name.starts_with(b"cd"),
                b"rs1" | b"cs1" => matches!(
                    name,
                    b"rs1"
                        | b"rs1_p"
                        | b"rs1_n0"
                        | b"c_rs1_n0"
                        | b"cs1"
                        | b"cs1_n0"
                        | b"cs1_p"
                        | b"c_cs1_n0"
                ),
                b"rs2" | b"cs2" => matches!(
                    name,
                    b"rs2"
                        | b"rs2_p"
                        | b"rs2_n0"
                        | b"c_rs2"
                        | b"c_rs2_n0"
                        | b"cs2"
                        | b"cs2_p"
                        | b"c_cs2"
                ),
                b"imm" | b"shamt" | b"uimm9" => {
                    !op.class.register()
                        && op.class != Class::Csr
                        && op.class != Class::Special
                        && !matches!(name, b"aq" | b"rl" | b"aqrl" | b"fm" | b"pred" | b"succ")
                }
                _ => name == target,
            };
            if is_match {
                let converted = match name {
                    b"imm20" => ((val as u32) << 12) as i32 as i64,
                    b"c_nzimm18" => ((val as i32) << 12) as i64,
                    _ => val,
                };
                matched = Some(converted);
                break;
            }
        }
        out[idx] = matched.unwrap_or_else(|| {
            panic!(
                "could not map operand `{}` for rule `{}`",
                String::from_utf8_lossy(target),
                String::from_utf8_lossy(rule.mnemonic())
            )
        });
    }
    out
}

fn seed_memory() -> [u8; MEM_WINDOW] {
    let mut mem = [0u8; MEM_WINDOW];
    for (i, byte) in mem.iter_mut().enumerate() {
        *byte = ((i.wrapping_mul(73).wrapping_add(0x5a)) ^ 0xa5) as u8;
    }
    let pattern: [u8; 16] = [
        0x80, 0xff, 0x7f, 0x01, 0xde, 0xad, 0xbe, 0xef, 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xf0,
        0x81,
    ];
    mem[0x40..0x50].copy_from_slice(&pattern);
    mem
}

fn reset_machine_common(machine: &mut Machine, pc: u64) {
    machine.end = None;
    machine.instructions = 0;
    let hart = machine.hart_mut(0);
    hart.pc = pc;
    hart.registers = [0; 32];
    hart.metadata = [0; 32];
    hart.tags = 0;
    hart.reservation = None;
    hart.stall = 0;
    hart.waiting_until = None;
}

#[allow(clippy::too_many_arguments)]
fn diff_rv64_case(
    machine: &mut Machine,
    outbox: &mut Outbox,
    set: &Set,
    sem: &SemanticsTable,
    pc: u64,
    initial_x: &[u64; 32],
    initial_mem: &[u8; MEM_WINDOW],
    mnemonic: &[u8],
    asm_vals: &[i64],
    label: &str,
) {
    let (word, insn_len, bytes) = encode_insn(set, mnemonic, asm_vals);
    let decoded = decode(set, word).unwrap_or_else(|| {
        panic!(
            "[{label}] decode failed for `{}` word={word:#010x}",
            String::from_utf8_lossy(mnemonic)
        )
    });
    let decoded_name = set.rows[decoded.row].name.get();
    assert_eq!(
        decoded_name,
        mnemonic,
        "[{label}] decoded mnemonic `{}` != expected `{}`",
        String::from_utf8_lossy(decoded_name),
        String::from_utf8_lossy(mnemonic)
    );
    let rule = sem
        .lookup(SemSection::Rv64Imc, decoded_name)
        .unwrap_or_else(|| {
            panic!(
                "[{label}] missing Rv64Imc semantics rule for `{}`",
                String::from_utf8_lossy(decoded_name)
            )
        });
    let sem_ops = map_decoded_operands(set, &decoded, rule);

    reset_machine_common(machine, pc);
    {
        let hart = machine.hart_mut(0);
        hart.registers = *initial_x;
        hart.registers[0] = 0;
    }
    assert!(
        machine.load_memory(pc, &bytes).is_ok(),
        "[{label}] load instruction at {pc:#x}"
    );
    assert!(
        machine.load_memory(DATA_BASE, initial_mem).is_ok(),
        "[{label}] load data window"
    );

    let mut ref_state = RefState::new_rv64(pc, DATA_BASE);
    ref_state.x = *initial_x;
    ref_state.x[0] = 0;
    ref_state.mem = *initial_mem;

    machine.step(outbox);
    assert_eq!(
        machine.instructions, 1,
        "[{label}] simulator did not retire 1 instruction (trapped?)"
    );
    assert!(
        machine.end.is_none(),
        "[{label}] simulator ended unexpectedly"
    );

    if let Err(trap) = sem.eval_rule(
        rule,
        &mut ref_state,
        &sem_ops[..rule.operand_count],
        insn_len,
    ) {
        panic!(
            "[{label}] eval_rule trapped: {}",
            String::from_utf8_lossy(trap.message())
        );
    }

    let hart = machine.hart(0);
    assert_eq!(
        hart.pc, ref_state.pc,
        "[{label}] PC mismatch: sim={:#018x} ref={:#018x}",
        hart.pc, ref_state.pc
    );
    for r in 0..32 {
        assert_eq!(
            hart.registers[r], ref_state.x[r],
            "[{label}] x{r} mismatch: sim={:#018x} ref={:#018x}",
            hart.registers[r], ref_state.x[r]
        );
    }
    let mut sim_mem = [0u8; MEM_WINDOW];
    let got = machine.bus.memory.read_into(DATA_BASE, &mut sim_mem);
    assert_eq!(got, MEM_WINDOW, "[{label}] short RAM read");
    assert_eq!(sim_mem, ref_state.mem, "[{label}] data memory mismatch");
}

#[test]
fn sail_diff_rv64im_and_c_instructions() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build_machine(
            &mut machine,
            b"rv64imac_zicsr_zifencei",
            CapabilityKind::None,
        );
        let mut outbox = Outbox::create().ok().expect("create outbox");
        let set = load_set(Flavour::Plain, b"rv64imac_zicsr_zifencei", "rv64imac");
        let sem = load_semantics();

        let base_mem = seed_memory();
        let mut x = [0u64; 32];
        x[1] = 0x0123_4567_89ab_cdef;
        x[2] = DATA_BASE + 0x80;
        x[3] = 0xffff_ffff_ffff_fffb;
        x[4] = 0x0000_0000_7fff_ffff;
        x[5] = i64::MIN as u64;
        x[6] = u64::MAX;
        x[7] = 0;
        x[8] = DATA_BASE + 0x40;
        x[9] = 0xdead_beef_cafe_babe;
        x[10] = 0x0000_0000_8000_0000;
        x[11] = 7;
        x[12] = 0xffff_ffff_ffff_ff9c;
        x[13] = 0x0000_0000_0000_0025;
        x[14] = CODE_PC + 0x41;
        x[15] = 0x7fff_ffff_ffff_ffff;
        x[16] = 0x0000_0001_0000_0003;
        x[17] = 0xffff_ffff_8000_0000;
        x[18] = 42;
        x[19] = 42;

        let cases: &[(&[u8], &[i64], u64, &str)] = &[
            (b"addi", &[20, 1, 123], CODE_PC, "addi pos"),
            (b"addi", &[20, 1, -55], CODE_PC, "addi neg"),
            (b"addi", &[0, 1, 999], CODE_PC, "addi rd=x0 ignored"),
            (b"addi", &[1, 1, -1], CODE_PC, "addi rd==rs1"),
            (b"addiw", &[20, 4, 1], CODE_PC, "addiw i32 overflow sext"),
            (b"addiw", &[20, 10, -1], CODE_PC, "addiw i32 underflow"),
            (b"slti", &[20, 3, 10], CODE_PC, "slti signed true"),
            (b"slti", &[20, 11, -1], CODE_PC, "slti signed false"),
            (b"sltiu", &[20, 11, -1], CODE_PC, "sltiu unsigned true"),
            (b"sltiu", &[20, 6, 5], CODE_PC, "sltiu unsigned false"),
            (b"xori", &[20, 1, -1], CODE_PC, "xori bitwise not"),
            (b"ori", &[20, 10, 0x355], CODE_PC, "ori"),
            (b"andi", &[20, 9, -256], CODE_PC, "andi neg mask"),
            (b"slli", &[20, 1, 33], CODE_PC, "slli 33"),
            (b"srli", &[20, 5, 63], CODE_PC, "srli 63"),
            (b"srai", &[20, 5, 63], CODE_PC, "srai 63 sign-fill"),
            (b"slliw", &[20, 11, 31], CODE_PC, "slliw 31 sext"),
            (b"srliw", &[20, 17, 1], CODE_PC, "srliw logical"),
            (b"sraiw", &[20, 17, 4], CODE_PC, "sraiw arith"),
            (b"lui", &[20, 0x12345], CODE_PC, "lui pos"),
            (b"lui", &[20, 0x80001], CODE_PC, "lui sign-ext"),
            (b"auipc", &[20, 0x00012], CODE_PC + 0x20, "auipc pos"),
            (b"auipc", &[20, 0xfffff], CODE_PC + 0x20, "auipc neg"),
            (b"add", &[20, 1, 9], CODE_PC, "add"),
            (b"sub", &[20, 1, 9], CODE_PC, "sub"),
            (b"sll", &[20, 1, 13], CODE_PC, "sll"),
            (b"slt", &[20, 5, 15], CODE_PC, "slt signed"),
            (b"sltu", &[20, 15, 5], CODE_PC, "sltu unsigned"),
            (b"xor", &[20, 1, 9], CODE_PC, "xor"),
            (b"srl", &[20, 5, 13], CODE_PC, "srl"),
            (b"sra", &[20, 5, 13], CODE_PC, "sra"),
            (b"or", &[20, 1, 9], CODE_PC, "or"),
            (b"and", &[20, 1, 9], CODE_PC, "and"),
            (b"addw", &[20, 4, 11], CODE_PC, "addw"),
            (b"subw", &[20, 10, 11], CODE_PC, "subw"),
            (b"sllw", &[20, 9, 13], CODE_PC, "sllw mask 0x1f"),
            (b"srlw", &[20, 9, 13], CODE_PC, "srlw mask 0x1f"),
            (b"sraw", &[20, 9, 13], CODE_PC, "sraw mask 0x1f"),
            (b"mul", &[20, 1, 9], CODE_PC, "mul"),
            (b"mulh", &[20, 5, 6], CODE_PC, "mulh INT_MIN * -1"),
            (b"mulh", &[20, 12, 15], CODE_PC, "mulh neg * pos"),
            (b"mulhu", &[20, 6, 6], CODE_PC, "mulhu MAX * MAX"),
            (b"mulhu", &[20, 9, 1], CODE_PC, "mulhu large"),
            (b"mulhsu", &[20, 5, 6], CODE_PC, "mulhsu INT_MIN * MAX"),
            (b"mulhsu", &[20, 3, 9], CODE_PC, "mulhsu neg * large"),
            (b"div", &[20, 12, 11], CODE_PC, "div -100 / 7"),
            (b"div", &[20, 12, 7], CODE_PC, "div by zero"),
            (b"div", &[20, 5, 6], CODE_PC, "div INT_MIN / -1"),
            (b"divu", &[20, 6, 11], CODE_PC, "divu MAX / 7"),
            (b"divu", &[20, 1, 7], CODE_PC, "divu by zero"),
            (b"rem", &[20, 12, 11], CODE_PC, "rem -100 % 7"),
            (b"rem", &[20, 12, 7], CODE_PC, "rem by zero"),
            (b"rem", &[20, 5, 6], CODE_PC, "rem INT_MIN % -1"),
            (b"remu", &[20, 9, 11], CODE_PC, "remu"),
            (b"remu", &[20, 9, 7], CODE_PC, "remu by zero"),
            (b"mulw", &[20, 4, 16], CODE_PC, "mulw"),
            (b"divw", &[20, 12, 11], CODE_PC, "divw"),
            (b"divw", &[20, 12, 7], CODE_PC, "divw by zero"),
            (b"divw", &[20, 10, 6], CODE_PC, "divw INT32_MIN / -1"),
            (b"divuw", &[20, 9, 11], CODE_PC, "divuw"),
            (b"divuw", &[20, 9, 7], CODE_PC, "divuw by zero"),
            (b"remw", &[20, 12, 11], CODE_PC, "remw"),
            (b"remw", &[20, 9, 7], CODE_PC, "remw by zero"),
            (b"remw", &[20, 10, 6], CODE_PC, "remw INT32_MIN % -1"),
            (b"remuw", &[20, 9, 11], CODE_PC, "remuw"),
            (b"remuw", &[20, 9, 7], CODE_PC, "remuw by zero"),
            (b"beq", &[18, 19, 24], CODE_PC + 0x40, "beq taken"),
            (b"beq", &[18, 11, 24], CODE_PC + 0x40, "beq not taken"),
            (b"bne", &[18, 11, -16], CODE_PC + 0x40, "bne taken"),
            (b"bne", &[18, 19, -16], CODE_PC + 0x40, "bne not taken"),
            (b"blt", &[3, 11, 12], CODE_PC + 0x40, "blt taken"),
            (b"blt", &[11, 3, 12], CODE_PC + 0x40, "blt not taken"),
            (b"bge", &[11, 3, -8], CODE_PC + 0x40, "bge taken"),
            (b"bge", &[3, 11, -8], CODE_PC + 0x40, "bge not taken"),
            (b"bltu", &[11, 6, 32], CODE_PC + 0x40, "bltu taken"),
            (b"bltu", &[6, 11, 32], CODE_PC + 0x40, "bltu not taken"),
            (b"bgeu", &[6, 11, -20], CODE_PC + 0x40, "bgeu taken"),
            (b"bgeu", &[11, 6, -20], CODE_PC + 0x40, "bgeu not taken"),
            (b"jal", &[1, 32], CODE_PC + 0x40, "jal forward"),
            (b"jal", &[0, -16], CODE_PC + 0x40, "jal backward x0"),
            (b"jalr", &[1, 14, 4], CODE_PC + 0x20, "jalr clear lsb"),
            (b"jalr", &[14, 14, 0], CODE_PC + 0x20, "jalr rd==rs1 hazard"),
            (b"lb", &[20, 8, 0], CODE_PC, "lb sign-ext 0x80"),
            (b"lb", &[20, 8, 2], CODE_PC, "lb pos 0x7f"),
            (b"lh", &[20, 8, 0], CODE_PC, "lh sign-ext"),
            (b"lh", &[20, 8, -4], CODE_PC, "lh neg offset"),
            (b"lw", &[20, 8, 4], CODE_PC, "lw sign-ext 0xefbeadde"),
            (b"ld", &[20, 8, 8], CODE_PC, "ld 64-bit"),
            (b"lbu", &[20, 8, 0], CODE_PC, "lbu zero-ext 0x80"),
            (b"lhu", &[20, 8, 0], CODE_PC, "lhu zero-ext"),
            (b"lwu", &[20, 8, 4], CODE_PC, "lwu zero-ext"),
            (b"sb", &[9, 8, 3], CODE_PC, "sb"),
            (b"sh", &[9, 8, 6], CODE_PC, "sh"),
            (b"sw", &[9, 8, 12], CODE_PC, "sw"),
            (b"sd", &[1, 8, -16], CODE_PC, "sd neg offset"),
            (b"c.addi", &[10, 17], CODE_PC, "c.addi pos"),
            (b"c.addi", &[10, -9], CODE_PC, "c.addi neg"),
            (b"c.addiw", &[4, 1], CODE_PC, "c.addiw i32 overflow"),
            (b"c.addiw", &[10, -5], CODE_PC, "c.addiw neg"),
            (b"c.li", &[12, 23], CODE_PC, "c.li pos"),
            (b"c.li", &[12, -17], CODE_PC, "c.li neg"),
            (b"c.add", &[10, 11], CODE_PC, "c.add"),
            (b"c.sub", &[8, 9], CODE_PC, "c.sub"),
            (b"c.mv", &[13, 14], CODE_PC, "c.mv"),
            (b"c.slli", &[1, 5], CODE_PC, "c.slli 5"),
            (b"c.slli", &[1, 35], CODE_PC, "c.slli 35"),
            (b"c.and", &[8, 9], CODE_PC, "c.and"),
            (b"c.or", &[10, 11], CODE_PC, "c.or"),
            (b"c.xor", &[12, 13], CODE_PC, "c.xor"),
            (b"c.andi", &[9, -15], CODE_PC, "c.andi"),
            (b"c.srli", &[9, 7], CODE_PC, "c.srli"),
            (b"c.srai", &[9, 7], CODE_PC, "c.srai"),
            (b"c.addw", &[10, 11], CODE_PC, "c.addw"),
            (b"c.subw", &[10, 11], CODE_PC, "c.subw"),
            (b"c.lui", &[5, 7], CODE_PC, "c.lui pos"),
            (b"c.lui", &[5, -3], CODE_PC, "c.lui neg"),
            (b"c.addi4spn", &[8, 2, 32], CODE_PC, "c.addi4spn"),
            (b"c.addi16sp", &[2, -32], CODE_PC, "c.addi16sp"),
            (b"c.lw", &[10, 8, 4], CODE_PC, "c.lw"),
            (b"c.ld", &[10, 8, 8], CODE_PC, "c.ld"),
            (b"c.sw", &[9, 8, 12], CODE_PC, "c.sw"),
            (b"c.sd", &[15, 8, 16], CODE_PC, "c.sd"),
            (b"c.beqz", &[8, 16], CODE_PC + 0x40, "c.beqz not taken"),
            (b"c.bnez", &[8, -12], CODE_PC + 0x40, "c.bnez taken"),
            (b"c.j", &[20], CODE_PC + 0x40, "c.j"),
            (b"c.jr", &[14], CODE_PC + 0x20, "c.jr"),
            (b"c.jalr", &[14], CODE_PC + 0x20, "c.jalr"),
            (b"c.nop", &[], CODE_PC, "c.nop"),
        ];

        for &(mnemonic, asm_vals, pc, label) in cases {
            diff_rv64_case(
                &mut machine,
                &mut outbox,
                &set,
                &sem,
                pc,
                &x,
                &base_mem,
                mnemonic,
                asm_vals,
                label,
            );
        }

        let mut x_zero = x;
        x_zero[9] = 0;
        diff_rv64_case(
            &mut machine,
            &mut outbox,
            &set,
            &sem,
            CODE_PC + 0x40,
            &x_zero,
            &base_mem,
            b"c.beqz",
            &[9, 14],
            "c.beqz taken",
        );
        diff_rv64_case(
            &mut machine,
            &mut outbox,
            &set,
            &sem,
            CODE_PC + 0x40,
            &x_zero,
            &base_mem,
            b"c.bnez",
            &[9, 14],
            "c.bnez not taken",
        );

        outbox.release();
        machine.release();
    });
}

fn load_y_regs(machine: &mut Machine, ref_state: &mut RefState, caps: &[YCap; 32]) {
    let hart = machine.hart_mut(0);
    hart.registers = [0; 32];
    hart.metadata = [0; 32];
    hart.tags = 0;
    ref_state.x = [0; 32];
    ref_state.y_caps = [YCap::null(); 32];
    for r in 1..32 {
        let cap = caps[r];
        hart.registers[r] = cap.address;
        hart.metadata[r] = cap.metadata;
        if cap.tag {
            hart.tags |= 1 << r;
        }
        ref_state.y_caps[r] = cap;
        ref_state.x[r] = cap.address;
    }
}

fn read_sim_y_reg(machine: &Machine, r: usize) -> YCap {
    if r == 0 {
        return YCap::null();
    }
    let hart = machine.hart(0);
    YCap::from_parts(
        hart.tags & (1 << r) != 0,
        hart.metadata[r],
        hart.registers[r],
    )
}

#[allow(clippy::too_many_arguments)]
fn diff_rvy_case(
    machine: &mut Machine,
    outbox: &mut Outbox,
    set: &Set,
    sem: &SemanticsTable,
    initial_caps: &[YCap; 32],
    initial_mem: &[u8; MEM_WINDOW],
    mem_cap: Option<(u64, YCap)>,
    mnemonic: &[u8],
    asm_vals: &[i64],
    label: &str,
) {
    let (word, insn_len, bytes) = encode_insn(set, mnemonic, asm_vals);
    let decoded = decode(set, word).unwrap_or_else(|| {
        panic!(
            "[{label}] decode failed for `{}` word={word:#010x}",
            String::from_utf8_lossy(mnemonic)
        )
    });
    let decoded_name = set.rows[decoded.row].name.get();
    assert_eq!(
        decoded_name,
        mnemonic,
        "[{label}] decoded mnemonic `{}` != expected `{}`",
        String::from_utf8_lossy(decoded_name),
        String::from_utf8_lossy(mnemonic)
    );
    let rule = sem
        .lookup(SemSection::Rvy, decoded_name)
        .unwrap_or_else(|| {
            panic!(
                "[{label}] missing Rvy semantics rule for `{}`",
                String::from_utf8_lossy(decoded_name)
            )
        });
    let sem_ops = map_decoded_operands(set, &decoded, rule);

    reset_machine_common(machine, CODE_PC);
    let mut pcc = YCap::root().with_mode(PointerMode::Capability);
    pcc.address = CODE_PC;
    {
        let hart = machine.hart_mut(0);
        hart.y_registers.pcc = pcc;
        hart.y_registers.fetch_window = None;
    }
    assert!(
        machine.load_memory(CODE_PC, &bytes).is_ok(),
        "[{label}] load instruction"
    );
    assert!(
        machine.load_memory(DATA_BASE, initial_mem).is_ok(),
        "[{label}] load data window"
    );

    let mut ref_state = RefState::new_rvy(CODE_PC, DATA_BASE);
    ref_state.y_pcc = pcc;
    ref_state.mem = *initial_mem;

    if let Some((addr, cap)) = mem_cap {
        assert!(
            machine.bus.write_y(addr, cap),
            "[{label}] seed sim Y cap in RAM"
        );
        if let Err(trap) = ref_state.write_mem_y(addr, cap) {
            panic!(
                "[{label}] seed ref Y cap: {}",
                String::from_utf8_lossy(trap.message())
            );
        }
    }

    load_y_regs(machine, &mut ref_state, initial_caps);

    machine.step(outbox);
    assert_eq!(
        machine.instructions, 1,
        "[{label}] simulator did not retire 1 instruction (trapped?)"
    );
    assert!(
        machine.end.is_none(),
        "[{label}] simulator ended unexpectedly"
    );

    if let Err(trap) = sem.eval_rule(
        rule,
        &mut ref_state,
        &sem_ops[..rule.operand_count],
        insn_len,
    ) {
        panic!(
            "[{label}] eval_rule trapped: {}",
            String::from_utf8_lossy(trap.message())
        );
    }

    let hart = machine.hart(0);
    assert_eq!(
        hart.pc, ref_state.pc,
        "[{label}] PC mismatch: sim={:#018x} ref={:#018x}",
        hart.pc, ref_state.pc
    );
    for r in 0..32 {
        let sim_cap = read_sim_y_reg(machine, r);
        let ref_cap = ref_state.y_caps[r];
        assert_eq!(
            hart.registers[r], ref_state.x[r],
            "[{label}] x{r} integer mismatch: sim={:#018x} ref={:#018x}",
            hart.registers[r], ref_state.x[r]
        );
        assert_eq!(
            sim_cap.address, ref_cap.address,
            "[{label}] c{r}.address mismatch"
        );
        assert_eq!(
            sim_cap.base(),
            ref_cap.base(),
            "[{label}] c{r}.base() mismatch"
        );
        assert_eq!(
            sim_cap.top(),
            ref_cap.top(),
            "[{label}] c{r}.top() mismatch"
        );
        assert_eq!(sim_cap.tag, ref_cap.tag, "[{label}] c{r}.tag mismatch");
        assert_eq!(
            sim_cap.is_sealed(),
            ref_cap.is_sealed(),
            "[{label}] c{r}.is_sealed() mismatch"
        );
        assert_eq!(
            sim_cap.packed_permissions(),
            ref_cap.packed_permissions(),
            "[{label}] c{r}.packed_permissions() mismatch"
        );
        assert_eq!(
            sim_cap.metadata, ref_cap.metadata,
            "[{label}] c{r}.metadata mismatch: sim={:#018x} ref={:#018x}",
            sim_cap.metadata, ref_cap.metadata
        );
    }

    let mut sim_mem = [0u8; MEM_WINDOW];
    let got = machine.bus.memory.read_into(DATA_BASE, &mut sim_mem);
    assert_eq!(got, MEM_WINDOW, "[{label}] short RAM read");
    assert_eq!(sim_mem, ref_state.mem, "[{label}] data memory mismatch");
    for g in 0..(MEM_WINDOW / 16) {
        let addr = DATA_BASE + (g * 16) as u64;
        let sim_tag = machine.bus.memory.read_tag(addr);
        assert_eq!(
            sim_tag, ref_state.mem_tags_y[g],
            "[{label}] Y memory tag mismatch at granule {g} ({addr:#x})"
        );
    }
}

#[test]
fn sail_diff_rvy_capability_instructions() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build_machine(&mut machine, b"rv64imacy_zicsr_zifencei", CapabilityKind::Y);
        let mut outbox = Outbox::create().ok().expect("create outbox");
        let set = load_set(Flavour::Y, b"rv64imacy_zicsr_zifencei", "rv64imacy");
        let sem = load_semantics();

        let base_mem = seed_memory();

        let root_cap = YCap::root().with_mode(PointerMode::Capability);
        let root_at_data = root_cap.set_address_checked(DATA_BASE + 0x20, false);
        let narrowed = root_at_data
            .set_bounds(DATA_BASE + 0x20, u128::from(DATA_BASE + 0x60))
            .capability;
        let sealed_entry = narrowed.sealed();
        let untagged = narrowed.cleared_if(true);
        let mut ro_perms = narrowed.permissions();
        ro_perms.write = false;
        let read_only = narrowed.with_permissions(ro_perms);
        let local_cap = narrowed.with_level(0);

        let mut no_cap_perms = root_at_data.permissions();
        no_cap_perms.capability = false;
        let auth_no_cap = root_at_data.with_permissions(no_cap_perms);

        let mut no_lm_perms = root_at_data.permissions();
        no_lm_perms.load_mutable = false;
        let auth_no_lm = root_at_data.with_permissions(no_lm_perms);

        let mut no_sl_perms = root_at_data.permissions();
        no_sl_perms.store_local = false;
        let auth_no_sl = root_at_data.with_permissions(no_sl_perms);

        let mut caps = [YCap::null(); 32];
        caps[1] = root_cap;
        caps[2] = root_at_data;
        caps[3] = narrowed;
        caps[4] = sealed_entry;
        caps[5] = untagged;
        caps[6] = read_only;
        caps[7] = local_cap;
        caps[8] = auth_no_cap;
        caps[9] = auth_no_lm;
        caps[10] = auth_no_sl;
        caps[11] = narrowed;
        caps[12] = YCap::root();

        caps[16] = YCap::from_parts(false, 0, 16);
        caps[17] = YCap::from_parts(false, 0, 64);
        caps[18] = YCap::from_parts(false, 0, 0x5555);
        caps[19] = YCap::from_parts(false, 0, 128);
        caps[20] = YCap::from_parts(false, 0, 0x10_0000);
        caps[21] = YCap::from_parts(false, 0, 1 << 0);
        caps[22] = YCap::from_parts(false, 0, (1 << 0) | (1 << 17) | (1 << 18));
        caps[23] = YCap::from_parts(false, 0, DATA_BASE + 0x38);
        caps[24] = YCap::from_parts(false, 0, narrowed.metadata);

        type YDiffCase<'a> = (&'a [u8], &'a [i64], Option<(u64, YCap)>, &'a str);
        let cases: &[YDiffCase<'_>] = &[
            (b"yaddi", &[25, 2, 32], None, "yaddi root +32"),
            (b"yaddi", &[25, 2, -16], None, "yaddi root -16"),
            (b"yaddi", &[25, 3, 16], None, "yaddi narrowed in-bounds"),
            (b"yaddi", &[25, 4, 8], None, "yaddi sealed clears tag"),
            (b"yadd", &[25, 2, 16], None, "yadd root +16"),
            (b"yadd", &[25, 3, 16], None, "yadd narrowed +16"),
            (
                b"yadd",
                &[25, 3, 20],
                None,
                "yadd narrowed out-of-repr clears tag",
            ),
            (b"yadd", &[25, 4, 16], None, "yadd sealed clears tag"),
            (b"ymv", &[25, 1], None, "ymv root"),
            (b"ymv", &[25, 3], None, "ymv narrowed"),
            (b"ymv", &[25, 4], None, "ymv sealed"),
            (b"ymv", &[25, 5], None, "ymv untagged"),
            (b"yaddrw", &[25, 3, 23], None, "yaddrw narrowed"),
            (b"yaddrw", &[25, 4, 23], None, "yaddrw sealed clears tag"),
            (b"ybndsw", &[25, 2, 17], None, "ybndsw exact 64"),
            (b"ybndsw", &[25, 2, 18], None, "ybndsw inexact clears tag"),
            (
                b"ybndsw",
                &[25, 3, 19],
                None,
                "ybndsw out-of-bounds clears tag",
            ),
            (b"ybndsw", &[25, 4, 16], None, "ybndsw sealed clears tag"),
            (b"ybndswi", &[25, 2, 0], None, "ybndswi uimm9=0 -> 4096"),
            (b"ybndswi", &[25, 2, 64], None, "ybndswi uimm9=64 -> 64"),
            (
                b"ybndswi",
                &[25, 2, 0x105],
                None,
                "ybndswi uimm9=0x105 -> 336",
            ),
            (
                b"ybndswi",
                &[25, 2, 0x142],
                None,
                "ybndswi uimm9=0x142 -> 1056",
            ),
            (b"ybndsrw", &[25, 2, 17], None, "ybndsrw exact 64"),
            (
                b"ybndsrw",
                &[25, 2, 18],
                None,
                "ybndsrw inexact rounds outward",
            ),
            (
                b"ybndsrw",
                &[25, 3, 19],
                None,
                "ybndsrw out-of-bounds clears tag",
            ),
            (b"yamask", &[25, 18], None, "yamask 0x5555"),
            (b"ypermc", &[25, 2, 21], None, "ypermc clear write"),
            (b"ypermc", &[25, 2, 22], None, "ypermc clear W|X|R"),
            (b"ypermc", &[25, 4, 21], None, "ypermc sealed clears tag"),
            (b"yseale", &[25, 3], None, "yseale narrowed"),
            (
                b"yseale",
                &[25, 4],
                None,
                "yseale already sealed clears tag",
            ),
            (b"yunseals", &[25, 2, 4], None, "yunseals valid"),
            (
                b"yunseals",
                &[25, 6, 4],
                None,
                "yunseals insufficient authority",
            ),
            (b"ybld", &[25, 2, 5], None, "ybld rebuilds tag"),
            (b"yhiw", &[25, 23, 24], None, "yhiw untagged"),
            (b"ybaser", &[25, 1], None, "ybaser root"),
            (b"ybaser", &[25, 3], None, "ybaser narrowed"),
            (b"ytopr", &[25, 1], None, "ytopr root saturated"),
            (b"ytopr", &[25, 3], None, "ytopr narrowed"),
            (b"ylenr", &[25, 1], None, "ylenr root saturated"),
            (b"ylenr", &[25, 3], None, "ylenr narrowed"),
            (b"ypermr", &[25, 1], None, "ypermr root"),
            (b"ypermr", &[25, 6], None, "ypermr read-only"),
            (b"ypermr", &[25, 12], None, "ypermr YCap::root"),
            (b"ytagr", &[25, 3], None, "ytagr tagged"),
            (b"ytagr", &[25, 5], None, "ytagr untagged"),
            (b"ytyper", &[25, 3], None, "ytyper unsealed"),
            (b"ytyper", &[25, 4], None, "ytyper sealed"),
            (b"yhir", &[25, 3], None, "yhir narrowed"),
            (b"yeq", &[25, 3, 11], None, "yeq equal"),
            (b"yeq", &[25, 3, 5], None, "yeq tag differs"),
            (b"yeq", &[25, 3, 2], None, "yeq bounds differ"),
            (b"yss", &[25, 2, 3], None, "yss narrowed subset of root"),
            (b"yss", &[25, 3, 2], None, "yss root not subset of narrowed"),
            (
                b"yss",
                &[25, 3, 6],
                None,
                "yss read-only subset of narrowed",
            ),
            (b"yss", &[25, 3, 5], None, "yss tag mismatch"),
            (b"sy", &[3, 2, 0], None, "sy store tagged cap"),
            (b"sy", &[4, 2, 16], None, "sy store sealed cap at +16"),
            (
                b"sy",
                &[7, 10, 0],
                None,
                "sy local cap w/o store_local strips tag",
            ),
            (b"sy", &[3, 8, 0], None, "sy w/o cap perm strips tag"),
            (
                b"ly",
                &[25, 2, 0],
                Some((DATA_BASE + 0x20, narrowed)),
                "ly load tagged cap",
            ),
            (
                b"ly",
                &[25, 2, 16],
                Some((DATA_BASE + 0x30, sealed_entry)),
                "ly load sealed cap at +16",
            ),
            (
                b"ly",
                &[25, 8, 0],
                Some((DATA_BASE + 0x20, narrowed)),
                "ly w/o cap perm clears tag",
            ),
            (
                b"ly",
                &[25, 9, 0],
                Some((DATA_BASE + 0x20, narrowed)),
                "ly w/o load_mutable strips write",
            ),
        ];

        for &(mnemonic, asm_vals, mem_cap, label) in cases {
            diff_rvy_case(
                &mut machine,
                &mut outbox,
                &set,
                &sem,
                &caps,
                &base_mem,
                mem_cap,
                mnemonic,
                asm_vals,
                label,
            );
        }

        outbox.release();
        machine.release();
    });
}

fn load_cheriot_regs(machine: &mut Machine, ref_state: &mut RefState, caps: &[CheriotCap; 16]) {
    let hart = machine.hart_mut(0);
    hart.registers = [0; 32];
    hart.metadata = [0; 32];
    hart.tags = 0;
    ref_state.x = [0; 32];
    ref_state.ch_caps = [CheriotCap::null(); 32];
    for r in 1..16 {
        let cap = caps[r].normalized();
        hart.registers[r] = cap.address as i32 as i64 as u64;
        hart.metadata[r] = cap.metadata();
        if cap.tag {
            hart.tags |= 1 << r;
        }
        ref_state.ch_caps[r] = cap;
        ref_state.x[r] = u64::from(cap.address);
    }
}

fn read_sim_cheriot_reg(machine: &Machine, r: usize) -> CheriotCap {
    if r == 0 {
        return CheriotCap::null();
    }
    let hart = machine.hart(0);
    CheriotCap::from_parts(
        hart.tags & (1 << r) != 0,
        hart.metadata[r],
        hart.registers[r],
    )
}

#[allow(clippy::too_many_arguments)]
fn diff_cheriot_case(
    machine: &mut Machine,
    outbox: &mut Outbox,
    set: &Set,
    sem: &SemanticsTable,
    initial_caps: &[CheriotCap; 16],
    initial_mem: &[u8; MEM_WINDOW],
    mem_cap: Option<(u64, CheriotCap)>,
    mnemonic: &[u8],
    asm_vals: &[i64],
    label: &str,
) {
    let (word, insn_len, bytes) = encode_insn(set, mnemonic, asm_vals);
    let decoded = decode(set, word).unwrap_or_else(|| {
        panic!(
            "[{label}] decode failed for `{}` word={word:#010x}",
            String::from_utf8_lossy(mnemonic)
        )
    });
    let decoded_name = set.rows[decoded.row].name.get();
    assert_eq!(
        decoded_name,
        mnemonic,
        "[{label}] decoded mnemonic `{}` != expected `{}`",
        String::from_utf8_lossy(decoded_name),
        String::from_utf8_lossy(mnemonic)
    );
    let rule = sem
        .lookup(SemSection::Cheriot, decoded_name)
        .unwrap_or_else(|| {
            panic!(
                "[{label}] missing Cheriot semantics rule for `{}`",
                String::from_utf8_lossy(decoded_name)
            )
        });
    let sem_ops = map_decoded_operands(set, &decoded, rule);

    reset_machine_common(machine, CODE_PC);
    let pcc = CheriotCap::executable_root()
        .set_address(CODE_PC as u32)
        .capability;
    machine.hart_mut(0).capability_registers.pcc = pcc;
    assert!(
        machine.load_memory(CODE_PC, &bytes).is_ok(),
        "[{label}] load instruction"
    );
    assert!(
        machine.load_memory(DATA_BASE, initial_mem).is_ok(),
        "[{label}] load data window"
    );

    let mut ref_state = RefState::new_cheriot(CODE_PC, DATA_BASE);
    ref_state.ch_pcc = pcc;
    ref_state.mem = *initial_mem;

    if let Some((addr, cap)) = mem_cap {
        let cap = cap.normalized();
        assert!(
            machine.bus.write_cheriot(addr, cap),
            "[{label}] seed sim CHERIoT cap in RAM"
        );
        if let Err(trap) = ref_state.write_mem_cheriot(addr, cap) {
            panic!(
                "[{label}] seed ref CHERIoT cap: {}",
                String::from_utf8_lossy(trap.message())
            );
        }
    }

    load_cheriot_regs(machine, &mut ref_state, initial_caps);

    machine.step(outbox);
    assert_eq!(
        machine.instructions, 1,
        "[{label}] simulator did not retire 1 instruction (trapped?)"
    );
    assert!(
        machine.end.is_none(),
        "[{label}] simulator ended unexpectedly"
    );

    if let Err(trap) = sem.eval_rule(
        rule,
        &mut ref_state,
        &sem_ops[..rule.operand_count],
        insn_len,
    ) {
        panic!(
            "[{label}] eval_rule trapped: {}",
            String::from_utf8_lossy(trap.message())
        );
    }

    let hart = machine.hart(0);
    assert_eq!(
        hart.pc as u32, ref_state.pc as u32,
        "[{label}] PC mismatch: sim={:#010x} ref={:#010x}",
        hart.pc as u32, ref_state.pc as u32
    );
    for r in 0..16 {
        let sim_cap = read_sim_cheriot_reg(machine, r);
        let ref_cap = ref_state.ch_caps[r].normalized();
        assert_eq!(
            hart.registers[r] as u32, ref_state.x[r] as u32,
            "[{label}] x{r} integer mismatch: sim={:#010x} ref={:#010x}",
            hart.registers[r] as u32, ref_state.x[r] as u32
        );
        assert_eq!(
            sim_cap.address, ref_cap.address,
            "[{label}] c{r}.address mismatch"
        );
        assert_eq!(
            sim_cap.base(),
            ref_cap.base(),
            "[{label}] c{r}.base() mismatch"
        );
        assert_eq!(
            sim_cap.top(),
            ref_cap.top(),
            "[{label}] c{r}.top() mismatch"
        );
        assert_eq!(sim_cap.tag, ref_cap.tag, "[{label}] c{r}.tag mismatch");
        assert_eq!(
            sim_cap.object_type, ref_cap.object_type,
            "[{label}] c{r}.object_type mismatch"
        );
        assert_eq!(
            sim_cap.permissions(),
            ref_cap.permissions(),
            "[{label}] c{r}.permissions() mismatch"
        );
        assert_eq!(
            sim_cap.encode(),
            ref_cap.encode(),
            "[{label}] c{r}.encode() mismatch: sim={:#018x} ref={:#018x}",
            sim_cap.encode(),
            ref_cap.encode()
        );
    }

    let mut sim_mem = [0u8; MEM_WINDOW];
    let got = machine.bus.memory.read_into(DATA_BASE, &mut sim_mem);
    assert_eq!(got, MEM_WINDOW, "[{label}] short RAM read");
    assert_eq!(sim_mem, ref_state.mem, "[{label}] data memory mismatch");
    for g in 0..(MEM_WINDOW / 8) {
        let addr = DATA_BASE + (g * 8) as u64;
        let sim_tag = machine.bus.memory.read_tag(addr);
        assert_eq!(
            sim_tag, ref_state.mem_tags_ch[g],
            "[{label}] CHERIoT memory tag mismatch at granule {g} ({addr:#x})"
        );
    }
}

#[test]
fn sail_diff_cheriot_capability_instructions() {
    on_a_large_stack(|| {
        let mut machine = Machine::BLANK;
        build_machine(
            &mut machine,
            b"rv32emc_zicsr_xcheriot",
            CapabilityKind::Cheriot,
        );
        let mut outbox = Outbox::create().ok().expect("create outbox");
        let set = load_set(Flavour::Cheriot, b"rv32emc_zicsr_xcheriot", "cheriot");
        let sem = load_semantics();

        let base_mem = seed_memory();

        let mem_root = CheriotCap::memory_root()
            .set_address((DATA_BASE + 0x10) as u32)
            .capability;
        let exec_root = CheriotCap::executable_root()
            .set_address(CODE_PC as u32)
            .capability;
        let seal_data_auth = CheriotCap::sealing_root().set_address(9).capability;
        let seal_exec_auth = CheriotCap::sealing_root().set_address(1).capability;
        let narrowed = mem_root
            .set_bounds((DATA_BASE + 0x10) as u32, 64)
            .capability;
        let sealed_data = narrowed.sealed_as(9);
        let untagged = narrowed.cleared_if(true);
        let mut local_narrowed = narrowed;
        local_narrowed.global = false;

        let mut local_unseal_auth = CheriotCap::sealing_root().set_address(9).capability;
        local_unseal_auth.global = false;

        let oob_unseal_auth = CheriotCap::sealing_root().set_bounds(10, 6).capability;

        let mut auth_no_lsc = mem_root;
        auth_no_lsc.load_store_capability = false;
        auth_no_lsc = auth_no_lsc.normalized();

        let mut auth_no_lm = mem_root;
        auth_no_lm.load_mutable = false;
        auth_no_lm = auth_no_lm.normalized();

        let mut auth_no_sl = mem_root;
        auth_no_sl.store_local = false;
        auth_no_sl = auth_no_sl.normalized();

        let mut caps = [CheriotCap::null(); 16];
        caps[1] = mem_root;
        caps[2] = exec_root;
        caps[3] = seal_data_auth;
        caps[4] = narrowed;
        caps[5] = sealed_data;
        caps[6] = untagged;
        caps[7] = narrowed;
        caps[8] = seal_exec_auth;
        caps[9] = CheriotCap::from_parts(false, 0, 16);
        caps[10] = CheriotCap::from_parts(false, 0, 64);
        caps[11] = CheriotCap::from_parts(false, 0, 0x1235);
        caps[12] = CheriotCap::from_parts(false, 0, 0x10_0000);
        caps[13] = CheriotCap::from_parts(false, 0, u64::from(0xfffu32 & !(1u32 << 4)));
        caps[14] =
            CheriotCap::from_parts(false, 0, u64::from(0xfffu32 & !((1u32 << 2) | (1u32 << 4))));

        type CheriotDiffCase<'a> = (&'a [u8], &'a [i64], Option<(u64, CheriotCap)>, &'a str);
        let primary_cases: &[CheriotDiffCase<'_>] = &[
            (b"cincaddr", &[15, 1, 9], None, "cincaddr mem_root +16"),
            (b"cincaddr", &[15, 4, 9], None, "cincaddr narrowed +16"),
            (
                b"cincaddr",
                &[15, 4, 12],
                None,
                "cincaddr narrowed out-of-repr clears tag",
            ),
            (b"cincaddr", &[15, 5, 9], None, "cincaddr sealed clears tag"),
            (b"cincaddrimm", &[15, 1, 32], None, "cincaddrimm +32"),
            (b"cincaddrimm", &[15, 1, -16], None, "cincaddrimm -16"),
            (
                b"cincaddrimm",
                &[15, 5, 4],
                None,
                "cincaddrimm sealed clears tag",
            ),
            (b"cmove", &[15, 1], None, "cmove mem_root"),
            (b"cmove", &[15, 2], None, "cmove exec_root"),
            (b"cmove", &[15, 3], None, "cmove sealing_root"),
            (b"cmove", &[15, 5], None, "cmove sealed"),
            (b"ccleartag", &[15, 4], None, "ccleartag narrowed"),
            (b"ccleartag", &[15, 5], None, "ccleartag sealed"),
            (b"csetaddr", &[15, 4, 1], None, "csetaddr same addr"),
            (b"csub", &[15, 1, 2], None, "csub addr diff"),
            (b"cgethigh", &[15, 4], None, "cgethigh narrowed"),
            (b"csethigh", &[15, 4, 11], None, "csethigh clears tag"),
            (b"csetbounds", &[15, 1, 10], None, "csetbounds exact 64"),
            (
                b"csetbounds",
                &[15, 1, 11],
                None,
                "csetbounds inexact rounds outward",
            ),
            (
                b"csetbounds",
                &[15, 4, 12],
                None,
                "csetbounds out-of-bounds clears tag",
            ),
            (
                b"csetbounds",
                &[15, 5, 9],
                None,
                "csetbounds sealed clears tag",
            ),
            (
                b"csetboundsexact",
                &[15, 1, 10],
                None,
                "csetboundsexact exact 64",
            ),
            (
                b"csetboundsexact",
                &[15, 1, 11],
                None,
                "csetboundsexact inexact clears tag",
            ),
            (
                b"csetboundsexact",
                &[15, 4, 12],
                None,
                "csetboundsexact oob clears tag",
            ),
            (
                b"csetboundsrounddown",
                &[15, 1, 11],
                None,
                "csetboundsrounddown inexact",
            ),
            (b"crrl", &[15, 11], None, "crrl 0x1235"),
            (b"cram", &[15, 11], None, "cram 0x1235"),
            (
                b"candperm",
                &[15, 1, 13],
                None,
                "candperm clear store_local",
            ),
            (b"candperm", &[15, 1, 14], None, "candperm make read-only"),
            (
                b"candperm",
                &[15, 5, 13],
                None,
                "candperm sealed clears tag",
            ),
            (b"cgetbase", &[15, 1], None, "cgetbase mem_root"),
            (b"cgetbase", &[15, 4], None, "cgetbase narrowed"),
            (b"cgetlen", &[15, 1], None, "cgetlen mem_root saturated"),
            (b"cgetlen", &[15, 4], None, "cgetlen narrowed"),
            (b"cgettop", &[15, 1], None, "cgettop mem_root saturated"),
            (b"cgettop", &[15, 4], None, "cgettop narrowed"),
            (b"cgetaddr", &[15, 1], None, "cgetaddr mem_root"),
            (b"cgetaddr", &[15, 2], None, "cgetaddr exec_root"),
            (b"cgetperm", &[15, 1], None, "cgetperm mem_root"),
            (b"cgetperm", &[15, 2], None, "cgetperm exec_root"),
            (b"cgetperm", &[15, 3], None, "cgetperm sealing_root"),
            (b"cgettag", &[15, 4], None, "cgettag tagged"),
            (b"cgettag", &[15, 6], None, "cgettag untagged"),
            (b"cgettype", &[15, 4], None, "cgettype unsealed"),
            (b"cgettype", &[15, 5], None, "cgettype sealed data"),
            (
                b"ctestsubset",
                &[15, 1, 4],
                None,
                "ctestsubset narrowed in mem_root",
            ),
            (
                b"ctestsubset",
                &[15, 4, 1],
                None,
                "ctestsubset mem_root not in narrowed",
            ),
            (
                b"ctestsubset",
                &[15, 1, 2],
                None,
                "ctestsubset exec not in mem",
            ),
            (
                b"ctestsubset",
                &[15, 4, 6],
                None,
                "ctestsubset tag mismatch",
            ),
            (b"cseqx", &[15, 4, 7], None, "cseqx identical"),
            (b"cseqx", &[15, 4, 6], None, "cseqx tag differs"),
            (b"cseqx", &[15, 4, 1], None, "cseqx bounds differ"),
            (b"cseal", &[15, 4, 3], None, "cseal data cap otype=9"),
            (b"cseal", &[15, 2, 8], None, "cseal exec cap sentry otype=1"),
            (
                b"cseal",
                &[15, 5, 3],
                None,
                "cseal already sealed clears tag",
            ),
            (
                b"cseal",
                &[15, 4, 1],
                None,
                "cseal w/o seal perm clears tag",
            ),
            (b"cunseal", &[15, 5, 3], None, "cunseal valid"),
            (b"cunseal", &[15, 4, 3], None, "cunseal unsealed clears tag"),
            (b"sc", &[4, 1, 0], None, "sc store tagged cap"),
            (b"sc", &[5, 1, 8], None, "sc store sealed cap at +8"),
            (
                b"lc",
                &[15, 1, 0],
                Some((DATA_BASE + 0x10, narrowed)),
                "lc load tagged cap",
            ),
            (
                b"lc",
                &[15, 1, 8],
                Some((DATA_BASE + 0x18, sealed_data)),
                "lc load sealed cap at +8",
            ),
        ];

        for &(mnemonic, asm_vals, mem_cap, label) in primary_cases {
            diff_cheriot_case(
                &mut machine,
                &mut outbox,
                &set,
                &sem,
                &caps,
                &base_mem,
                mem_cap,
                mnemonic,
                asm_vals,
                label,
            );
        }

        let mut caps2 = [CheriotCap::null(); 16];
        caps2[1] = auth_no_lsc;
        caps2[2] = auth_no_lm;
        caps2[3] = auth_no_sl;
        caps2[4] = local_narrowed;
        caps2[5] = sealed_data;
        caps2[6] = local_unseal_auth;
        caps2[7] = oob_unseal_auth;

        let secondary_cases: &[CheriotDiffCase<'_>] = &[
            (
                b"lc",
                &[15, 1, 0],
                Some((DATA_BASE + 0x10, narrowed)),
                "lc w/o lsc perm clears tag",
            ),
            (
                b"lc",
                &[15, 2, 0],
                Some((DATA_BASE + 0x10, narrowed)),
                "lc w/o load_mutable strips store",
            ),
            (
                b"sc",
                &[4, 3, 0],
                None,
                "sc local cap w/o store_local strips tag",
            ),
            (
                b"cunseal",
                &[15, 5, 6],
                None,
                "cunseal local authority clears global",
            ),
            (
                b"cunseal",
                &[15, 5, 7],
                None,
                "cunseal oob authority clears tag",
            ),
        ];

        for &(mnemonic, asm_vals, mem_cap, label) in secondary_cases {
            diff_cheriot_case(
                &mut machine,
                &mut outbox,
                &set,
                &sem,
                &caps2,
                &base_mem,
                mem_cap,
                mnemonic,
                asm_vals,
                label,
            );
        }

        outbox.release();
        machine.release();
    });
}
