(table rv_zfhmin
  {:bases [rv32 rv64], :modules zfhmin, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn flh [fd rs1 imm12] 0x00001007 0x0000707f)
(insn fsh [imm12hi rs1 fs2 imm12lo] 0x00001027 0x0000707f)
(insn fcvt.s.h [fd fs1 rm] 0x40200053 0xfff0007f)
(insn fcvt.h.s [fd fs1 rm] 0x44000053 0xfff0007f)
(insn fmv.x.h [rd fs1] 0xe4000053 0xfff0707f)
(insn fmv.h.x [fd rs1] 0xf4000053 0xfff0707f)
