(table rv_zacas
  {:bases [rv32 rv64], :modules zacas, :status ratified, :source [riscv-opcodes "a97ddb2"]})
(insn amocas.w [rd rs1 rs2 aq rl] 0x2800202f 0xf800707f)
(insn amocas.d [rd rs1 rs2 aq rl] 0x2800302f 0xf800707f)
