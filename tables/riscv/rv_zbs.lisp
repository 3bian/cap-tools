(table rv_zbs
  {:bases [rv32 rv64], :modules zbs, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn bclr [rd rs1 rs2] 0x48001033 0xfe00707f)
(insn bext [rd rs1 rs2] 0x48005033 0xfe00707f)
(insn binv [rd rs1 rs2] 0x68001033 0xfe00707f)
(insn bset [rd rs1 rs2] 0x28001033 0xfe00707f)
