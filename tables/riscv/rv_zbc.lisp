(table rv_zbc
  {:bases [rv32 rv64], :modules zbc, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn clmul [rd rs1 rs2] 0x0a001033 0xfe00707f)
(insn clmulr [rd rs1 rs2] 0x0a002033 0xfe00707f)
(insn clmulh [rd rs1 rs2] 0x0a003033 0xfe00707f)
