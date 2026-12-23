(table rv_zicond
  {:bases [rv32 rv64], :modules zicond, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn czero.eqz [rd rs1 rs2] 0x0e005033 0xfe00707f)
(insn czero.nez [rd rs1 rs2] 0x0e007033 0xfe00707f)
