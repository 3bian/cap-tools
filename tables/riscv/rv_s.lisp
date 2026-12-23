(table rv_s
  {:bases [rv32 rv64], :modules s, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn sfence.vma [rs1 rs2] 0x12000073 0xfe007fff)
(insn sret [] 0x10200073 0xffffffff)
