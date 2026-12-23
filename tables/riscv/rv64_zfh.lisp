(table rv64_zfh
  {:bases rv64, :modules zfh, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn fcvt.l.h [rd fs1 rm] 0xc4200053 0xfff0007f)
(insn fcvt.lu.h [rd fs1 rm] 0xc4300053 0xfff0007f)
(insn fcvt.h.l [fd rs1 rm] 0xd4200053 0xfff0007f)
(insn fcvt.h.lu [fd rs1 rm] 0xd4300053 0xfff0007f)
