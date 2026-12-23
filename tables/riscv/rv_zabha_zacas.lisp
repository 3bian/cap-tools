(table rv_zabha_zacas
  {:bases [rv32 rv64], :modules [zabha zacas], :status ratified,
    :source [riscv-opcodes "a97ddb2"]})
(insn amocas.b [rd rs1 rs2 aq rl] 0x2800002f 0xf800707f)
(insn amocas.h [rd rs1 rs2 aq rl] 0x2800102f 0xf800707f)
